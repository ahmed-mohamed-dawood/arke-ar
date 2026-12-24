// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The hot path, and the thread that keeps the year's numbers.
//!
//! Recording an event never blocks, never allocates and never touches the disk. The counters that
//! only go up (searches, the bytes a search or an operation moved) are plain atomics; everything
//! that has to be sorted into a month, a weekday, an hour or an extension travels down a bounded
//! channel to the aggregator thread. When that channel is full the event is dropped: a year's
//! statistics are never worth slowing a copy down for.
//!
//! The aggregator folds events into the year's numbers under one lock, sets the dirty flag, and
//! writes the file on a quiet timer, when asked, or when the program closes. It never writes once
//! per operation.

use parking_lot::Mutex;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::event::RecapEvent;
use crate::stats::YearStats;
use crate::store;

/// How many events may wait for the aggregator before new ones are dropped.
pub const CHANNEL_CAPACITY: usize = 4096;

/// How long the aggregator waits for an event before it writes what it has.
pub const QUIET_FLUSH: Duration = Duration::from_mins(5);

/// The year's numbers and the machinery that keeps them.
///
/// One of these lives for as long as the program does. Dropping it (or calling
/// [`Recorder::shutdown`]) writes what is left and stops the thread.
pub struct Recorder {
    dir: PathBuf,
    sender: SyncSender<RecapEvent>,
    stats: Arc<Mutex<YearStats>>,
    dirty: Arc<AtomicBool>,
    enabled: Arc<AtomicBool>,
    /// Searches and the milliseconds they took, kept as atomics: the commonest event by far.
    searches: Arc<AtomicU64>,
    search_millis: Arc<AtomicU64>,
    handle: Option<JoinHandle<()>>,
}

impl Recorder {
    /// Starts recording `year` into `dir`, with a thread of its own.
    ///
    /// The year's file is not read here: nothing touches the disk until the first write, so opening
    /// the program costs nothing for a feature the user may never open.
    #[must_use]
    pub fn start(dir: PathBuf, year: i32) -> Self {
        Self::start_with(dir, year, CHANNEL_CAPACITY, QUIET_FLUSH)
    }

    /// [`Recorder::start`] with the channel size and the quiet time given, for tests and for a
    /// build that wants a different cadence.
    #[must_use]
    pub fn start_with(dir: PathBuf, year: i32, capacity: usize, quiet: Duration) -> Self {
        let (sender, receiver) = mpsc::sync_channel(capacity.max(1));
        let stats = Arc::new(Mutex::new(YearStats::new(year)));
        let dirty = Arc::new(AtomicBool::new(false));
        let enabled = Arc::new(AtomicBool::new(true));
        let searches = Arc::new(AtomicU64::new(0));
        let search_millis = Arc::new(AtomicU64::new(0));

        let handle = {
            let stats = Arc::clone(&stats);
            let dirty = Arc::clone(&dirty);
            let enabled = Arc::clone(&enabled);
            let searches = Arc::clone(&searches);
            let search_millis = Arc::clone(&search_millis);
            let dir = dir.clone();
            thread::Builder::new()
                .name("recap-aggregator".to_owned())
                .spawn(move || {
                    aggregate(
                        &dir,
                        &stats,
                        &dirty,
                        &enabled,
                        &searches,
                        &search_millis,
                        &receiver,
                        quiet,
                    );
                })
                .ok()
        };

        Self {
            dir,
            sender,
            stats,
            dirty,
            enabled,
            searches,
            search_millis,
            handle,
        }
    }

    /// Turns recording on or off. Off means events are not taken at all and nothing is written:
    /// the setting is the user's, and it is respected before any work is done.
    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Relaxed);
    }

    /// Whether recording is on.
    #[must_use]
    pub fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    /// Records one event, without waiting: when the channel is full the event is dropped.
    ///
    /// Returns whether it was taken, which only a test cares about.
    pub fn record(&self, event: RecapEvent) -> bool {
        if !self.enabled.load(Ordering::Relaxed) {
            return false;
        }
        if let RecapEvent::Search { millis } = event {
            self.searches.fetch_add(1, Ordering::Relaxed);
            self.search_millis.fetch_add(millis, Ordering::Relaxed);
        }
        self.sender.try_send(event).is_ok()
    }

    /// The year's numbers as they stand, without the atomics: the aggregator's copy with the
    /// searches folded in.
    #[must_use]
    pub fn stats(&self) -> YearStats {
        let mut stats = self.stats.lock().clone();
        // Read, not taken: a search that has not been written yet is counted here, and one that
        // has is already in `stats` and no longer in the atomics.
        let millis = self.search_millis.load(Ordering::Relaxed);
        if millis > 0 {
            stats.saved_ms_est[0] =
                stats.saved_ms_est[0].saturating_add(crate::stats::estimated_search_saving(millis));
        }
        stats
    }

    /// The folder the years are written to.
    #[must_use]
    pub fn dir(&self) -> &std::path::Path {
        &self.dir
    }

    /// Writes the year now if anything changed since the last write.
    ///
    /// This is what opening the Recap screen calls, so the screen shows what is on disk.
    ///
    /// # Errors
    ///
    /// Fails when the file cannot be written.
    pub fn flush_if_dirty(&self) -> std::io::Result<Option<PathBuf>> {
        if !self.dirty.swap(false, Ordering::Relaxed) {
            return Ok(None);
        }
        let stats = self.stats();
        let path = store::save(&self.dir, &stats)?;
        let _ = store::prune(&self.dir);
        Ok(Some(path))
    }

    /// Stops the thread, writing what is left.
    ///
    /// # Errors
    ///
    /// Fails when the last write fails.
    pub fn shutdown(mut self) -> std::io::Result<()> {
        // Closing the channel is what stops the thread: it writes what it has and returns.
        self.close_channel();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
        self.flush_if_dirty().map(|_| ())
    }

    /// Replaces the sender with a closed channel, which the thread reads as "no more events".
    fn close_channel(&mut self) {
        let (sender, _receiver) = mpsc::sync_channel(1);
        drop(std::mem::replace(&mut self.sender, sender));
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.close_channel();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn aggregate(
    dir: &std::path::Path,
    stats: &Mutex<YearStats>,
    dirty: &AtomicBool,
    enabled: &AtomicBool,
    searches: &AtomicU64,
    search_millis: &AtomicU64,
    receiver: &Receiver<RecapEvent>,
    quiet: Duration,
) {
    loop {
        match receiver.recv_timeout(quiet) {
            Ok(event) => {
                if enabled.load(Ordering::Relaxed) {
                    {
                        let mut guard = stats.lock();
                        apply(&mut guard, event);
                    }
                    dirty.store(true, Ordering::Relaxed);
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                flush(dir, stats, dirty, searches, search_millis);
            }
            Err(RecvTimeoutError::Disconnected) => {
                flush(dir, stats, dirty, searches, search_millis);
                return;
            }
        }
    }
}

fn flush(
    dir: &std::path::Path,
    stats: &Mutex<YearStats>,
    dirty: &AtomicBool,
    searches: &AtomicU64,
    search_millis: &AtomicU64,
) {
    let count = searches.swap(0, Ordering::Relaxed);
    let millis = search_millis.swap(0, Ordering::Relaxed);
    let counted_search = {
        let mut guard = stats.lock();
        if count > 0 && millis > 0 {
            guard.saved_ms_est[0] =
                guard.saved_ms_est[0].saturating_add(crate::stats::estimated_search_saving(millis));
            true
        } else {
            false
        }
    };
    if counted_search {
        dirty.store(true, Ordering::Relaxed);
    }
    if !dirty.swap(false, Ordering::Relaxed) {
        return;
    }
    // Read under the lock, written outside it: the disk is not held behind the aggregator's lock.
    let snapshot = {
        let guard = stats.lock();
        let snapshot = guard.clone();
        drop(guard);
        snapshot
    };
    let _ = store::save(dir, &snapshot);
    let _ = store::prune(dir);
}

fn apply(stats: &mut YearStats, event: RecapEvent) {
    match event {
        RecapEvent::Files {
            kind,
            files,
            bytes,
            extension,
            month,
            hour,
            weekday,
        } => {
            stats.add_files(kind, files, bytes, extension, month, hour, weekday);
            stats.add_operation_saving(kind, bytes);
        }
        RecapEvent::Search { .. } => {
            // Searches are counted by the atomics on the hot path and folded in by `flush`.
        }
        RecapEvent::Assist { kind } => stats.add_assist(kind),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{AssistKind, OpKind};

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "recap-rec-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn files(kind: OpKind, count: u64) -> RecapEvent {
        RecapEvent::Files {
            kind,
            files: count,
            bytes: 1024,
            extension: None,
            month: 3,
            hour: 10,
            weekday: 2,
        }
    }

    #[test]
    fn what_is_recorded_is_what_is_counted() {
        let dir = scratch("count");
        let recorder = Recorder::start_with(dir.clone(), 2026, 64, Duration::from_secs(3600));
        recorder.record(files(OpKind::Copy, 3));
        recorder.record(RecapEvent::Assist {
            kind: AssistKind::Chat,
        });
        recorder.record(RecapEvent::Search { millis: 1_000 });
        // The aggregator is a thread: give it a moment to fold the two channel events in.
        for _ in 0..100 {
            if recorder.stats().ops[OpKind::Copy.index()] == 3 {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        let stats = recorder.stats();
        assert_eq!(stats.ops[OpKind::Copy.index()], 3);
        assert_eq!(stats.ai[AssistKind::Chat.index()], 1);
        assert_eq!(stats.saved_ms_est[0], 3_000);
        recorder.shutdown().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_full_channel_drops_events_instead_of_waiting() {
        let dir = scratch("full");
        // One slot, and nothing takes from it while the loop runs.
        let recorder = Recorder::start_with(dir.clone(), 2026, 1, Duration::from_secs(3600));
        let mut taken = 0;
        for _ in 0..1_000 {
            if recorder.record(files(OpKind::Move, 1)) {
                taken += 1;
            }
        }
        assert!(taken < 1_000, "the channel took every event");
        recorder.shutdown().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn turning_it_off_stops_both_the_counting_and_the_file() {
        let dir = scratch("off");
        let recorder = Recorder::start_with(dir.clone(), 2026, 64, Duration::from_secs(3600));
        recorder.set_enabled(false);
        assert!(!recorder.record(files(OpKind::Copy, 5)));
        assert_eq!(recorder.flush_if_dirty().unwrap(), None);
        assert!(!store::year_path(&dir, 2026).exists());
        recorder.shutdown().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn nothing_is_written_until_something_changed() {
        let dir = scratch("clean");
        let recorder = Recorder::start_with(dir.clone(), 2026, 64, Duration::from_secs(3600));
        assert_eq!(recorder.flush_if_dirty().unwrap(), None);
        recorder.record(files(OpKind::Trash, 1));
        for _ in 0..100 {
            if recorder.flush_if_dirty().unwrap().is_some() {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        assert!(store::year_path(&dir, 2026).exists());
        recorder.shutdown().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
