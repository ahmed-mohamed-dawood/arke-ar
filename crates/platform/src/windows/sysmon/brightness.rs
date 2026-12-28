// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The monitor's brightness, through DDC/CI: the setting the monitor's own menu calls brightness,
//! which a desktop's monitor has and a laptop's internal panel usually does not (that one is the
//! backlight, which Windows drives through the display driver instead).
//!
//! This is the one provider here without notifications: DDC/CI is a request to the monitor's
//! controller over its I2C bus, and Windows has no event for a change made with the monitor's
//! buttons. So the level is read when it is asked for, and remembered for a couple of seconds
//! because each request travels that bus and Windows asks programs to space them out. `set` is
//! what a widget's slider calls; it reads the monitor's range first, because monitors disagree on
//! what full brightness is (100, 255, sometimes something else).

use std::time::{Duration, Instant};

use parking_lot::Mutex;

use windows::Win32::Devices::Display::{
    DestroyPhysicalMonitors, GetNumberOfPhysicalMonitorsFromHMONITOR,
    GetPhysicalMonitorsFromHMONITOR, GetVCPFeatureAndVCPFeatureReply, PHYSICAL_MONITOR,
    SetVCPFeature,
};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromWindow};

/// VCP code 0x10: brightness, as the monitor data channel defines it.
const BRIGHTNESS: u8 = 0x10;

/// How long a reading is kept: Windows asks for at least two seconds between DDC/CI requests, and
/// a widget that draws every frame would otherwise send one per frame.
const KEPT: Duration = Duration::from_secs(2);

/// The primary monitor's brightness, 0-100. `None` when the monitor doesn't answer DDC/CI, has no
/// brightness control, or `dxva2.dll` is missing from this Windows.
pub fn level() -> Option<u8> {
    if let Some((level, at)) = *LAST.lock() {
        if at.elapsed() < KEPT {
            return Some(level);
        }
    }
    let monitors = Monitors::primary()?;
    let level = monitors.read()?;
    *LAST.lock() = Some((level, Instant::now()));
    Some(level)
}

/// Sets the primary monitor's brightness, 0-100, and returns the level the monitor reports after.
/// `None` when there is nothing to set it on or the monitor refused.
pub fn set(level: u8) -> Option<u8> {
    let monitors = Monitors::primary()?;
    let applied = monitors.write(level)?;
    *LAST.lock() = Some((applied, Instant::now()));
    Some(applied)
}

/// The last reading, and when it was taken.
static LAST: Mutex<Option<(u8, Instant)>> = Mutex::new(None);

/// The primary monitor's physical monitors, closed when this goes.
struct Monitors(Vec<PHYSICAL_MONITOR>);

impl Monitors {
    /// The monitors of the primary display. A display can be made of more than one (a laptop's
    /// panel and an external screen Windows treats as one desktop), so the first that answers is
    /// the one used.
    fn primary() -> Option<Self> {
        if !crate::windows::dll::system_dll("dxva2.dll") {
            return None;
        }
        // SAFETY: the primary monitor of this session; no window is involved.
        let display = unsafe { MonitorFromWindow(HWND::default(), MONITOR_DEFAULTTOPRIMARY) };
        if display.is_invalid() {
            return None;
        }
        let mut count = 0u32;
        // SAFETY: an out parameter of the documented size.
        if unsafe { GetNumberOfPhysicalMonitorsFromHMONITOR(display, &raw mut count) }.is_err() {
            return None;
        }
        let count = usize::try_from(count).unwrap_or(0);
        if count == 0 {
            return None;
        }
        let mut monitors = vec![PHYSICAL_MONITOR::default(); count];
        // SAFETY: room for `count` monitors, which is what the call fills in.
        if unsafe { GetPhysicalMonitorsFromHMONITOR(display, &mut monitors) }.is_err() {
            return None;
        }
        Some(Self(monitors))
    }

    /// The brightness the first monitor that answers reports, 0-100.
    fn read(&self) -> Option<u8> {
        for monitor in &self.0 {
            if let Some((current, max)) = range(monitor) {
                return Some(percent(current, max));
            }
        }
        None
    }

    /// Sets the brightness on the first monitor that answers, and returns what it reports after.
    fn write(&self, level: u8) -> Option<u8> {
        for monitor in &self.0 {
            let Some((_, max)) = range(monitor) else {
                continue;
            };
            let value = u32::from(level.min(100)) * max / 100;
            // SAFETY: a DDC/CI request on a monitor handle that is open.
            if unsafe { SetVCPFeature(monitor.hPhysicalMonitor, BRIGHTNESS, value) } != 0 {
                return Some(percent(value, max));
            }
        }
        None
    }
}

impl Drop for Monitors {
    fn drop(&mut self) {
        // SAFETY: the handles came from GetPhysicalMonitorsFromHMONITOR and are destroyed once.
        if let Err(err) = unsafe { DestroyPhysicalMonitors(&self.0) } {
            log::debug!("could not close the monitors' handles: {err}");
        }
    }
}

/// One monitor's brightness value and the maximum it counts to, when it answers DDC/CI.
fn range(monitor: &PHYSICAL_MONITOR) -> Option<(u32, u32)> {
    let mut current = 0u32;
    let mut max = 0u32;
    // SAFETY: a DDC/CI request on a monitor handle that is open; both out parameters are the ones
    // the call documents.
    let asked = unsafe {
        GetVCPFeatureAndVCPFeatureReply(
            monitor.hPhysicalMonitor,
            BRIGHTNESS,
            None,
            &raw mut current,
            Some(&raw mut max),
        )
    };
    (asked != 0 && max > 0).then_some((current.min(max), max))
}

/// A monitor's own value as 0-100.
fn percent(value: u32, max: u32) -> u8 {
    if max == 0 {
        return 0;
    }
    u8::try_from((u64::from(value) * 100 / u64::from(max)).min(100)).unwrap_or(100)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Monitors count their brightness differently, and the widget's share is the same either way.
    #[test]
    fn monitors_ranges_become_a_share() {
        assert_eq!(percent(50, 100), 50);
        assert_eq!(percent(128, 255), 50);
        assert_eq!(percent(255, 255), 100);
        assert_eq!(percent(0, 255), 0);
        assert_eq!(percent(300, 255), 100, "a monitor past its own maximum");
        assert_eq!(percent(5, 0), 0, "no maximum to divide by");
    }

    /// This machine answers if it can, and what it answers fits a widget.
    #[test]
    fn this_machine_reports_its_brightness() {
        let Some(read) = level() else {
            return; // No DDC/CI monitor here.
        };
        assert!(read <= 100);
        assert_eq!(
            level(),
            Some(read),
            "a second read within the two seconds is kept"
        );
    }
}
