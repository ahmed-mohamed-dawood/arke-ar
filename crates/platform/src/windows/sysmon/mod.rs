// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! What the dock's system widgets show, as snapshots: the network, the volume, the track that is
//! playing, the processor's load, the battery and the screen's brightness.
//!
//! Every provider answers the same two questions and nothing else: what the value is now
//! ([`network::state`], [`audio::volume`] and the like), and a [`Subscription`] that is sent the
//! value each time Windows says it changed. Nothing here polls: the providers Windows can tell
//! about (the network, the volume, the media session, the battery) register for the system's own
//! notifications, and the two Windows has no event for (the processor's load and DDC/CI's
//! brightness) say so where they are.
//!
//! A provider's watch is a thread of its own, started by the first subscription and ended by the
//! last one. It unregisters what it registered and closes what it opened on the way out, so a
//! dock that stops showing a widget stops paying for it. A value this machine cannot have (a
//! desktop has no battery, a monitor without DDC/CI has no brightness) is `None`, never a panic.

pub mod audio;
pub mod battery;
pub mod brightness;
pub mod cpu;
pub mod media;
pub mod network;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use parking_lot::{Mutex, RwLock};
use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::System::Threading::{
    CreateEventW, INFINITE, ResetEvent, SetEvent, WaitForMultipleObjects, WaitForSingleObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, MSG, MsgWaitForMultipleObjects, PM_REMOVE, PeekMessageW, QS_ALLINPUT,
    TranslateMessage,
};
use windows::core::{Owned, PCWSTR};

/// What a subscription is told: the provider's new value, or that this machine no longer has one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change<T> {
    /// The value now.
    Value(T),
    /// The machine stopped having it (the battery was taken out, the player closed...).
    Gone,
}

/// The latest value of one provider, and the subscriptions it is sent to.
pub(crate) struct Feed<T> {
    latest: RwLock<Option<T>>,
    /// The subscriptions' ends; one whose subscription has gone is dropped on the next change.
    watchers: Mutex<Vec<flume::Sender<Change<T>>>>,
}

impl<T> Feed<T> {
    const fn new() -> Self {
        Self {
            latest: RwLock::new(None),
            watchers: Mutex::new(Vec::new()),
        }
    }

    fn latest(&self) -> Option<T>
    where
        T: Clone,
    {
        self.latest.read().clone()
    }
}

impl<T: Clone + PartialEq> Feed<T> {
    /// Keeps `value` as the latest and sends it to every subscription, when it is not what they
    /// were last sent. True when it changed.
    fn publish(&self, value: Option<T>) -> bool {
        {
            let mut latest = self.latest.write();
            if *latest == value {
                return false;
            }
            *latest = value.clone();
        }
        let change = value.map_or(Change::Gone, Change::Value);
        let mut watchers = self.watchers.lock();
        watchers.retain(|watcher| watcher.send(change.clone()).is_ok());
        true
    }
}

/// A manual-reset event: a watcher thread sleeps on it, and a callback Windows makes on another
/// thread sets it.
pub(crate) struct Event(Owned<HANDLE>);

// SAFETY: an event handle may be set, reset, waited on and closed from any thread.
unsafe impl Send for Event {}
// SAFETY: as above; none of those needs exclusive access.
unsafe impl Sync for Event {}

impl Event {
    /// A new event, not set.
    pub(crate) fn new() -> Option<Arc<Self>> {
        // SAFETY: an unnamed manual-reset event, not set; no attributes and no name.
        let event = unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.ok()?;
        // SAFETY: CreateEventW returned a handle only this owns; closed when the last share goes.
        Some(Arc::new(Self(unsafe { Owned::new(event) })))
    }

    pub(crate) fn handle(&self) -> HANDLE {
        *self.0
    }

    /// Wakes whoever waits on it. Logged, never returned: a watch that can't be woken ends with
    /// the process.
    pub(crate) fn set(&self) {
        // SAFETY: the handle is open as long as this exists.
        if let Err(err) = unsafe { SetEvent(*self.0) } {
            log::debug!("could not set a watcher's event: {err}");
        }
    }

    pub(crate) fn reset(&self) {
        // SAFETY: as above.
        if let Err(err) = unsafe { ResetEvent(*self.0) } {
            log::debug!("could not reset a watcher's event: {err}");
        }
    }
}

/// Why a watcher thread woke.
pub(crate) enum Woke {
    /// The last subscription has gone: unregister and end.
    Stop,
    /// A source said something changed: read again and publish.
    Changed,
    /// A message for this thread: dispatch it, which is how a single-threaded apartment gets its
    /// connection point callbacks.
    Message,
}

/// Waits until the stop event, the change event, or (when `pump`) a message arrives. `None` when
/// the wait itself failed, which ends the watch as well.
pub(crate) fn wait(stop: &Event, changed: Option<&Event>, pump: bool) -> Option<Woke> {
    let mut handles = vec![stop.handle()];
    if let Some(changed) = changed {
        handles.push(changed.handle());
    }
    // SAFETY: every handle is an event that the caller keeps open for the whole wait.
    let woke = if pump {
        unsafe { MsgWaitForMultipleObjects(Some(&handles), false, INFINITE, QS_ALLINPUT) }
    } else {
        unsafe { WaitForMultipleObjects(&handles, false, INFINITE) }
    };
    match woke.0.wrapping_sub(WAIT_OBJECT_0.0) {
        0 => Some(Woke::Stop),
        1 if changed.is_some() => Some(Woke::Changed),
        index if pump && usize::try_from(index).is_ok_and(|index| index == handles.len()) => {
            Some(Woke::Message)
        }
        _ => None,
    }
}

/// Waits up to `timeout` for the stop event. True when the watch should end: the last
/// subscription has gone, or the wait itself failed.
pub(crate) fn wait_or_timeout(stop: &Event, timeout: Duration) -> bool {
    let millis = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX);
    // SAFETY: the event is open for as long as the caller holds it.
    let woke = unsafe { WaitForSingleObject(stop.handle(), millis) };
    woke != WAIT_TIMEOUT
}

/// Handles every message waiting for this thread. A single-threaded apartment's connection point
/// callbacks arrive as messages, so a thread that only waits would never see them.
pub(crate) fn pump_messages() {
    let mut message = MSG::default();
    // SAFETY: this thread's own queue; `message` is a valid out parameter, and each message taken
    // is dispatched to the window it was sent to.
    while unsafe { PeekMessageW(&raw mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
        // SAFETY: `message` holds a message that was just taken from the queue.
        let _ = unsafe { TranslateMessage(&raw const message) };
        // SAFETY: as above.
        unsafe { DispatchMessageW(&raw const message) };
    }
}

/// One provider: its latest value, its subscriptions, and the thread that hears Windows.
pub(crate) struct Channel<T> {
    inner: Arc<Inner<T>>,
}

struct Inner<T> {
    name: &'static str,
    feed: Feed<T>,
    watch: Mutex<Option<Watch>>,
    subscriptions: AtomicUsize,
}

impl<T: Clone + PartialEq + Send + Sync + 'static> Channel<T> {
    pub(crate) fn new(name: &'static str) -> Self {
        Self {
            inner: Arc::new(Inner {
                name,
                feed: Feed::new(),
                watch: Mutex::new(None),
                subscriptions: AtomicUsize::new(0),
            }),
        }
    }

    /// The value now: what the watcher last saw, or a fresh read when nothing is watching or
    /// nothing has been read yet.
    pub(crate) fn now(&self, read: impl FnOnce() -> Option<T>) -> Option<T> {
        let watched = self.inner.watch.lock().is_some();
        let latest = self.inner.feed.latest();
        if watched {
            if let Some(value) = latest {
                return Some(value);
            }
        }
        read()
    }

    /// Starts the watch when it isn't running, and returns a subscription that is sent every
    /// change. `run` is the provider's own work on the watcher's thread; it publishes the first
    /// value itself, so a subscriber that just asked has one before the first change.
    pub(crate) fn subscribe(
        &self,
        run: impl FnOnce(&Feed<T>, Arc<Event>) + Send + 'static,
    ) -> Option<Subscription<T>> {
        {
            let mut watch = self.inner.watch.lock();
            if watch.is_none() {
                let inner = Arc::clone(&self.inner);
                *watch = Some(Watch::spawn(self.inner.name, move |stop| {
                    run(&inner.feed, stop);
                })?);
            }
        }
        self.inner.subscriptions.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = flume::unbounded();
        self.inner.feed.watchers.lock().push(tx);
        Some(Subscription {
            rx,
            inner: Arc::clone(&self.inner),
        })
    }
}

/// One subscription: the value now, and the changes as Windows reports them.
pub struct Subscription<T> {
    rx: flume::Receiver<Change<T>>,
    inner: Arc<Inner<T>>,
}

impl<T: Clone> Subscription<T> {
    /// The value now, without waiting.
    pub fn latest(&self) -> Option<T> {
        self.inner.feed.latest()
    }

    /// The next change, waiting for it as long as Windows takes. `None` when the watch has ended.
    pub fn recv(&self) -> Option<Change<T>> {
        self.rx.recv().ok()
    }

    /// The next change, if one has already arrived.
    pub fn try_recv(&self) -> Option<Change<T>> {
        self.rx.try_recv().ok()
    }

    /// The next change within `timeout`.
    pub fn recv_timeout(&self, timeout: Duration) -> Option<Change<T>> {
        self.rx.recv_timeout(timeout).ok()
    }
}

impl<T> Drop for Subscription<T> {
    fn drop(&mut self) {
        if self.inner.subscriptions.fetch_sub(1, Ordering::AcqRel) == 1 {
            // The last one: the watcher ends, and takes its registrations with it.
            let watch = self.inner.watch.lock().take();
            drop(watch);
        }
    }
}

/// A provider's watcher thread: told to stop, and waited for, when it is dropped.
struct Watch {
    stop: Arc<Event>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Watch {
    fn spawn(name: &str, run: impl FnOnce(Arc<Event>) + Send + 'static) -> Option<Self> {
        let stop = Event::new()?;
        let for_thread = Arc::clone(&stop);
        let thread = std::thread::Builder::new()
            .name(name.into())
            .spawn(move || run(for_thread))
            .ok()?;
        Some(Self {
            stop,
            thread: Some(thread),
        })
    }
}

/// How long a watcher is given to finish what it was doing before the thread that ended it moves
/// on. A watcher leaves its wait at once, but a system call it is in the middle of is not worth
/// freezing the caller for: a media call has ten seconds to answer.
const SHUTDOWN_GRACE: Duration = Duration::from_millis(200);

impl Drop for Watch {
    fn drop(&mut self) {
        self.stop.set();
        let Some(thread) = self.thread.take() else {
            return;
        };
        let deadline = std::time::Instant::now() + SHUTDOWN_GRACE;
        while !thread.is_finished() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
        if thread.is_finished() {
            if thread.join().is_err() {
                log::debug!("a watcher thread panicked");
            }
        } else {
            // Left to finish on its own: it still holds the registrations it made, which it
            // removes when its last call answers.
            log::debug!("a watcher is still finishing its last call");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize};

    /// A provider's thread that publishes what a test tells it to.
    #[test]
    fn a_subscription_is_sent_each_change_once() {
        static CHANNEL: std::sync::OnceLock<Channel<u8>> = std::sync::OnceLock::new();
        let channel = CHANNEL.get_or_init(|| Channel::new("test changes"));
        let subscription = channel
            .subscribe(|feed, _stop| {
                feed.publish(Some(1));
            })
            .expect("a subscription");
        // The watcher's first read reaches the subscriber.
        assert_eq!(
            subscription.recv_timeout(Duration::from_secs(5)),
            Some(Change::Value(1))
        );
        assert_eq!(subscription.latest(), Some(1));
        assert!(channel.now(|| Some(9)).is_some(), "the watched value");
    }

    /// The same value twice is told once, and a value that goes away is told as gone.
    #[test]
    fn only_changes_are_told() {
        let feed: Feed<u8> = Feed::new();
        let (tx, rx) = flume::unbounded();
        feed.watchers.lock().push(tx);
        assert!(feed.publish(Some(2)));
        assert!(!feed.publish(Some(2)));
        assert!(feed.publish(None));
        assert_eq!(rx.try_recv(), Ok(Change::Value(2)));
        assert_eq!(rx.try_recv(), Ok(Change::Gone));
        assert!(rx.try_recv().is_err());
        assert_eq!(feed.latest(), None);
    }

    /// The last subscription dropping ends the watcher thread, and its own work runs once.
    #[test]
    fn the_last_subscription_ends_the_watch() {
        static CHANNEL: std::sync::OnceLock<Channel<u8>> = std::sync::OnceLock::new();
        static STARTED: AtomicUsize = AtomicUsize::new(0);
        static ENDED: AtomicBool = AtomicBool::new(false);
        let channel = CHANNEL.get_or_init(|| Channel::new("test end"));
        let first = channel
            .subscribe(|_feed, stop| {
                STARTED.fetch_add(1, Ordering::Relaxed);
                // Ends when the last subscription goes, the way a provider's own loop does.
                loop {
                    if matches!(wait(&stop, None, false), Some(Woke::Stop) | None) {
                        break;
                    }
                }
                ENDED.store(true, Ordering::Relaxed);
            })
            .expect("a subscription");
        let second = channel
            .subscribe(|_feed, _stop| {})
            .expect("a subscription");
        assert_eq!(
            STARTED.load(Ordering::Relaxed),
            1,
            "one watch for two subscribers"
        );
        drop(first);
        assert!(
            !ENDED.load(Ordering::Relaxed),
            "the second one still wants it"
        );
        drop(second);
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !ENDED.load(Ordering::Relaxed) && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            ENDED.load(Ordering::Relaxed),
            "the last one ended the watch"
        );
    }

    /// A subscription that is asked after the watch ended reads the value afresh.
    #[test]
    fn reading_without_a_watch_asks_the_system() {
        let channel: Channel<u8> = Channel::new("test read");
        assert_eq!(channel.now(|| Some(7)), Some(7));
        assert_eq!(channel.now(|| None), None);
    }
}
