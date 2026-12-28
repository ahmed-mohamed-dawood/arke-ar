// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The battery: the charge left, whether it is charging, and the estimate of running time left.
//!
//! The value comes from `windows/power.rs`, which reads `GetSystemPowerStatus`; the changes come
//! from Windows' power-setting notifications (`PowerSettingRegisterNotification` with a callback,
//! so no window is needed): the power source, the charge left, and the energy saver. A machine
//! without a battery, which is most desktops, has no snapshot at all rather than a zero.

use std::sync::{Arc, OnceLock};

use super::{Channel, Event, Feed, Subscription, Woke, wait};
use crate::windows::power;

pub use crate::windows::power::{Battery, BatteryState};

/// The battery now. `None` on a machine without one.
pub fn state() -> Option<Battery> {
    CHANNEL
        .get_or_init(|| Channel::new("battery"))
        .now(power::battery)
}

/// Starts hearing about the battery, and returns the subscription that is sent each change.
pub fn watch() -> Option<Subscription<Battery>> {
    CHANNEL
        .get_or_init(|| Channel::new("battery"))
        .subscribe(watching)
}

static CHANNEL: OnceLock<Channel<Battery>> = OnceLock::new();

fn watching(feed: &Feed<Battery>, stop: Arc<Event>) {
    let Some(changed) = Event::new() else {
        return;
    };
    // The registrations go before the event they wake: a registration outliving its context would
    // leave Windows calling into freed memory.
    let settings = power::watch_settings(&changed);
    feed.publish(power::battery());
    loop {
        match wait(&stop, Some(&changed), false) {
            Some(Woke::Changed) => {
                changed.reset();
                feed.publish(power::battery());
            }
            // The last subscription has gone, or the wait itself failed.
            Some(Woke::Stop) | Some(Woke::Message) | None => break,
        }
    }
    drop(settings);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// This machine answers, and the answer fits a widget: a charge in range, and an estimate only
    /// while it runs on the battery.
    #[test]
    fn this_machine_reports_its_battery() {
        let Some(battery) = state() else {
            return; // No battery here.
        };
        assert!(battery.percent.is_none_or(|percent| percent <= 100));
        if battery.state == BatteryState::Discharging {
            assert!(battery.minutes_left.is_none_or(|minutes| minutes < 100_000));
        } else {
            assert_eq!(
                battery.minutes_left, None,
                "no running time while plugged in"
            );
        }
    }

    /// The watch hears the machine's own report: the first value it publishes is the one a plain
    /// read gives.
    #[test]
    fn the_watch_starts_from_the_current_value() {
        let Some(subscription) = watch() else {
            return;
        };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while subscription.latest().is_none() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(subscription.latest(), state());
    }
}
