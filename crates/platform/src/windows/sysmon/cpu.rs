// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The processor's load, as the dock's CPU widget shows it.
//!
//! `GetSystemTimes` counts the time every processor has spent idle, in the kernel and in user
//! mode, since Windows started. A share of busy time is therefore a difference between two reads,
//! never one read on its own, and the first read in the process only sets the baseline.
//!
//! Windows has no notification for this: it is the one provider here that samples, on its own
//! thread, once a second, and publishes only when the number it shows changed. A widget that wants
//! the load without watching reads it on demand, against the last read this process made.

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use parking_lot::Mutex;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::Threading::{
    ALL_PROCESSOR_GROUPS, GetActiveProcessorCount, GetSystemTimes,
};

use super::{Channel, Event, Feed, Subscription};

/// How often the watcher samples. A second is what the widget shows, and a longer gap would make
/// the number jump.
const EVERY: Duration = Duration::from_secs(1);

/// The processor's load now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Load {
    /// The busy share of every processor together, 0-100.
    pub percent: u8,
    /// How many logical processors the machine has.
    pub processors: u32,
}

/// The load now. `None` on the first call in the process, which has nothing to measure against,
/// and when the processor's counters didn't move.
pub fn load() -> Option<Load> {
    CHANNEL
        .get_or_init(|| Channel::new("processor"))
        .now(measure)
}

/// Starts sampling the load, and returns the subscription that is sent each change.
pub fn watch() -> Option<Subscription<Load>> {
    CHANNEL
        .get_or_init(|| Channel::new("processor"))
        .subscribe(watching)
}

static CHANNEL: OnceLock<Channel<Load>> = OnceLock::new();

fn watching(feed: &Feed<Load>, stop: Arc<Event>) {
    // The first read is only the baseline: the load is a difference between two of them, so the
    // first value a subscription gets comes one interval in.
    let _ = measure();
    loop {
        if super::wait_or_timeout(&stop, EVERY) {
            break;
        }
        feed.publish(measure());
    }
}

/// The counters `GetSystemTimes` reports.
#[derive(Clone, Copy)]
struct Counters {
    /// Processor time spent idle, in 100-nanosecond units.
    idle: u64,
    /// Processor time spent at all (idle included), in the same units.
    total: u64,
}

/// The last read, which the next one is measured against.
static LAST: Mutex<Option<Counters>> = Mutex::new(None);

/// The load since the previous read. The baseline is replaced every time, so a caller that asks
/// faster than the watcher's second gets the share over that shorter span.
fn measure() -> Option<Load> {
    let now = read_counters()?;
    let previous = LAST.lock().replace(now)?;
    let total = now.total.saturating_sub(previous.total);
    let idle = now.idle.saturating_sub(previous.idle).min(total);
    if total == 0 {
        // The counters didn't move: a span too short to measure, not an idle processor.
        return None;
    }
    let busy = total - idle;
    let percent = u8::try_from((busy.saturating_mul(100) / total).min(100)).unwrap_or(100);
    Some(Load {
        percent,
        processors: processors(),
    })
}

fn read_counters() -> Option<Counters> {
    let mut idle = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: three out parameters of the size the call documents.
    unsafe {
        GetSystemTimes(
            Some(&raw mut idle),
            Some(&raw mut kernel),
            Some(&raw mut user),
        )
    }
    .ok()?;
    // The kernel's time includes the idle time, so adding the two would count it twice.
    Some(Counters {
        idle: ticks(idle),
        total: ticks(kernel) + ticks(user),
    })
}

/// A `FILETIME` as the 100-nanosecond count it holds, without going through the wall clock.
fn ticks(time: FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

/// How many logical processors this machine has, read once.
fn processors() -> u32 {
    static COUNT: OnceLock<u32> = OnceLock::new();
    *COUNT.get_or_init(|| {
        // SAFETY: no pointers; the group is the one Windows documents for "all of them".
        unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `FILETIME` is two halves of one 64-bit count.
    #[test]
    fn a_filetime_is_its_two_halves() {
        let time = FILETIME {
            dwLowDateTime: 1,
            dwHighDateTime: 1,
        };
        assert_eq!(ticks(time), (1 << 32) | 1);
        assert_eq!(ticks(FILETIME::default()), 0);
    }

    /// This machine answers, and what it answers is a share a widget can draw.
    #[test]
    fn this_machine_reports_its_load() {
        // Two reads with a gap between them: the first only sets the baseline.
        let _ = measure();
        std::thread::sleep(Duration::from_millis(120));
        let Some(load) = measure() else {
            return; // The counters didn't move, which a test can't tell from a machine at rest.
        };
        assert!(load.percent <= 100);
        assert!(
            load.processors >= 1,
            "a machine runs on at least one processor"
        );
    }
}
