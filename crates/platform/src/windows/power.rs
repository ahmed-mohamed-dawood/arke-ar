// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Whether Windows asks programs to save energy (battery saver, or Energy Saver on Windows 11
//! 24H2 and later, which also turns on while plugged in).
//!
//! Windows 10 1809 and later report an effective power mode
//! (`PowerRegisterForEffectivePowerModeNotifications`). Arke registers once and Windows calls back
//! on every change, so a check is one atomic load and always current. Older Windows, without that
//! export in powrprof.dll, fall back to the battery saver flag of `GetSystemPowerStatus`, read on
//! each check.

use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicI32, Ordering};

/// `EFFECTIVE_POWER_MODE_V2` (Windows 10 1903 and later) and `_V1`.
const VERSIONS: [u32; 2] = [2, 1];
/// `EffectivePowerModeBatterySaver`.
const BATTERY_SAVER: i32 = 0;
/// No mode reported yet.
const UNKNOWN: i32 = -1;

/// The last mode Windows reported.
static MODE: AtomicI32 = AtomicI32::new(UNKNOWN);

/// Whether Windows is saving energy now. Cheap; any thread.
pub(crate) fn saving_energy() -> bool {
    listen();
    decide(reported(), legacy_saver_on)
}

fn reported() -> Option<i32> {
    let mode = MODE.load(Ordering::Relaxed);
    (mode != UNKNOWN).then_some(mode)
}

/// The effective mode once Windows has reported one; until then (or on Windows without it) the
/// battery saver flag.
fn decide(mode: Option<i32>, legacy: impl FnOnce() -> bool) -> bool {
    mode.map_or_else(legacy, |mode| mode == BATTERY_SAVER)
}

/// Called by Windows right after registering and on every change, on a thread of its own.
unsafe extern "system" fn on_mode(mode: i32, _context: *const c_void) {
    if MODE.swap(mode, Ordering::Relaxed) != mode {
        log::info!("effective power mode: {mode}");
    }
}

/// Registers for mode changes once; false where Windows doesn't offer it.
fn listen() -> bool {
    static LISTENING: OnceLock<bool> = OnceLock::new();
    *LISTENING.get_or_init(register)
}

fn register() -> bool {
    use windows::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
    };
    use windows::core::{HRESULT, s, w};
    type Callback = unsafe extern "system" fn(i32, *const c_void);
    type Register =
        unsafe extern "system" fn(u32, Callback, *const c_void, *mut *mut c_void) -> HRESULT;
    // SAFETY: a DLL load restricted to System32; the module is never freed, since the
    // registration (and so the callback) lives for the rest of the process.
    let Ok(module) =
        (unsafe { LoadLibraryExW(w!("powrprof.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) })
    else {
        return false;
    };
    // SAFETY: the name is a NUL-terminated literal and the module is loaded.
    let Some(proc) = (unsafe {
        GetProcAddress(
            module,
            s!("PowerRegisterForEffectivePowerModeNotifications"),
        )
    }) else {
        log::info!("no effective power mode on this Windows; using the battery saver flag");
        return false;
    };
    // SAFETY: the signature is the one in powersetting.h.
    let register =
        unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, Register>(proc) };
    for version in VERSIONS {
        let mut handle = std::ptr::null_mut();
        // SAFETY: `on_mode` matches EFFECTIVE_POWER_MODE_CALLBACK and lives forever; the handle is
        // kept registered (never unregistered) for the life of the process.
        if unsafe { register(version, on_mode, std::ptr::null(), &raw mut handle) }.is_ok() {
            return true;
        }
    }
    log::info!("cannot follow the effective power mode; using the battery saver flag");
    false
}

/// Battery saver, as `GetSystemPowerStatus` reports it.
fn legacy_saver_on() -> bool {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut power = SYSTEM_POWER_STATUS::default();
    // SAFETY: power is a correctly sized out param.
    unsafe { GetSystemPowerStatus(&raw mut power) }.is_ok() && power.SystemStatusFlag == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_effective_mode_decides_once_reported() {
        assert!(
            decide(Some(BATTERY_SAVER), || false),
            "Energy Saver while plugged in"
        );
        assert!(
            !decide(Some(2), || true),
            "balanced: the old flag no longer decides"
        );
        assert!(
            !decide(Some(1), || false),
            "best power efficiency is not saver"
        );
        assert!(decide(None, || true), "nothing reported: the old flag");
        assert!(!decide(None, || false));
    }

    /// Each change Windows reports is what the next check sees, with no new query.
    #[test]
    fn checks_follow_reported_changes() {
        // SAFETY: called the way Windows calls it.
        unsafe { on_mode(BATTERY_SAVER, std::ptr::null()) };
        assert!(decide(reported(), || false));
        // SAFETY: as above.
        unsafe { on_mode(2, std::ptr::null()) };
        assert!(!decide(reported(), || true));
    }

    /// On this Windows the registration works and reports the current mode right away.
    #[test]
    fn registers_with_windows() {
        assert!(listen(), "PowerRegisterForEffectivePowerModeNotifications");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while reported().is_none() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(reported().is_some(), "a mode was reported");
    }
}

/// What the battery is doing, as the dock's battery widget shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatteryState {
    /// On the charger, and the charge is going up.
    Charging,
    /// On the charger, and the charge is not going up: a full battery, or one a laptop holds
    /// between two levels.
    PluggedIn,
    /// Running on the battery.
    Discharging,
}

/// The battery now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Battery {
    /// Charge left, 0-100. `None` for the moment after a wake in which Windows has no reading.
    pub percent: Option<u8>,
    pub state: BatteryState,
    /// Minutes of running time Windows estimates are left, when it has an estimate: on the
    /// battery, with a driver that reports a discharge rate.
    pub minutes_left: Option<u32>,
}

/// `BatteryFlag`: this machine has no system battery.
const NO_BATTERY: u8 = 128;
/// `BatteryFlag`: the battery is charging.
const CHARGING: u8 = 8;
/// `BatteryFlag`, `BatteryLifePercent` and `ACLineStatus`: Windows has no value.
const UNKNOWN_VALUE: u8 = 255;
/// `BatteryLifeTime`: Windows has no estimate.
const NO_ESTIMATE: u32 = u32::MAX;

/// The battery now; `None` on a machine without one, which is most desktops and some laptops
/// whose driver says so. Cheap: one system call, no handle.
pub fn battery() -> Option<Battery> {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: status is a correctly sized out parameter.
    unsafe { GetSystemPowerStatus(&raw mut status) }.ok()?;
    from_status(&status)
}

/// What Windows reported, as the snapshot. `None` when it has no battery, or can't say whether
/// the machine is plugged in (which happens for a moment around a wake).
fn from_status(status: &windows::Win32::System::Power::SYSTEM_POWER_STATUS) -> Option<Battery> {
    if status.BatteryFlag == UNKNOWN_VALUE || status.BatteryFlag & NO_BATTERY != 0 {
        return None;
    }
    let plugged = match status.ACLineStatus {
        0 => false,
        1 => true,
        _ => return None,
    };
    let state = match (plugged, status.BatteryFlag & CHARGING != 0) {
        (true, true) => BatteryState::Charging,
        (true, false) => BatteryState::PluggedIn,
        (false, _) => BatteryState::Discharging,
    };
    let percent =
        (status.BatteryLifePercent != UNKNOWN_VALUE).then_some(status.BatteryLifePercent.min(100));
    // An estimate while charging is Windows' guess at the fill time, not at the running time, so
    // it is left out.
    let minutes_left =
        (!plugged && status.BatteryLifeTime != NO_ESTIMATE).then(|| status.BatteryLifeTime / 60);
    Some(Battery {
        percent,
        state,
        minutes_left,
    })
}

/// The power settings a watcher hears about: the power source (plugged in or not), the charge
/// left, and the energy saver this module already follows.
const SETTINGS: [windows::core::GUID; 3] = [
    windows::Win32::System::SystemServices::GUID_ACDC_POWER_SOURCE,
    windows::Win32::System::SystemServices::GUID_BATTERY_PERCENTAGE_REMAINING,
    windows::Win32::System::SystemServices::GUID_POWER_SAVING_STATUS,
];

/// `DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS`: what `PowerSettingRegisterNotification` takes for
/// `DEVICE_NOTIFY_CALLBACK`, a callback instead of a window to post a message to. windows-rs has
/// no binding for it, since it is only ever used through that one call.
#[repr(C)]
struct SubscribeParameters {
    /// `PDEVICE_NOTIFY_CALLBACK_ROUTINE`.
    callback: Option<unsafe extern "system" fn(*const c_void, u32, *const c_void) -> u32>,
    context: *const c_void,
}

/// The registrations that wake a watcher when a power setting changes. Unregistered on drop, so a
/// dock that stops showing the battery stops hearing about it.
pub(crate) struct Settings {
    handles: Vec<windows::Win32::System::Power::HPOWERNOTIFY>,
}

impl Drop for Settings {
    fn drop(&mut self) {
        for handle in self.handles.drain(..) {
            use windows::Win32::System::Power::PowerSettingUnregisterNotification;
            // SAFETY: each handle came from PowerSettingRegisterNotification and is removed once.
            let result = unsafe { PowerSettingUnregisterNotification(handle) };
            if result != windows::Win32::Foundation::ERROR_SUCCESS {
                log::debug!("could not stop hearing a power setting: error {}", result.0);
            }
        }
    }
}

/// Registers for the power settings, waking `changed` on each. `changed` must outlive the
/// returned registrations, which is what the watcher thread keeps true: it drops them before the
/// event.
pub(crate) fn watch_settings(changed: &std::sync::Arc<crate::windows::sysmon::Event>) -> Settings {
    use windows::Win32::Foundation::{ERROR_SUCCESS, HANDLE};
    use windows::Win32::System::Power::{HPOWERNOTIFY, PowerSettingRegisterNotification};
    use windows::Win32::UI::WindowsAndMessaging::DEVICE_NOTIFY_CALLBACK;
    let parameters = SubscribeParameters {
        callback: Some(on_setting),
        context: std::sync::Arc::as_ptr(changed).cast(),
    };
    let mut settings = Settings {
        handles: Vec::new(),
    };
    for setting in SETTINGS {
        let mut handle: *mut core::ffi::c_void = std::ptr::null_mut();
        // SAFETY: the settings structure lives for the length of the call, which is all Windows
        // needs; the context it carries is the watcher's event, kept alive by the caller.
        let registered = unsafe {
            PowerSettingRegisterNotification(
                &raw const setting,
                DEVICE_NOTIFY_CALLBACK,
                HANDLE(std::ptr::from_ref(&parameters).cast_mut().cast()),
                &raw mut handle,
            )
        };
        if registered != ERROR_SUCCESS {
            log::debug!("could not hear a power setting: error {}", registered.0);
            continue;
        }
        settings.handles.push(HPOWERNOTIFY(handle as isize));
    }
    if settings.handles.is_empty() {
        log::debug!("no power setting notifications on this machine");
    }
    settings
}

/// Called by Windows on a thread of its own when a watched setting changes. Only wakes the
/// watcher.
///
/// # Safety
///
/// `context` is the watcher's event, which stays alive until the registration is removed.
unsafe extern "system" fn on_setting(
    context: *const core::ffi::c_void,
    _kind: u32,
    _setting: *const core::ffi::c_void,
) -> u32 {
    if context.is_null() {
        return 0;
    }
    // SAFETY: the context is the watcher's event, alive until the registration is removed.
    let changed = unsafe { &*context.cast::<crate::windows::sysmon::Event>() };
    changed.set();
    0
}

#[cfg(test)]
mod battery_tests {
    use super::*;
    use windows::Win32::System::Power::SYSTEM_POWER_STATUS;

    fn status(line: u8, flag: u8, percent: u8, seconds: u32) -> SYSTEM_POWER_STATUS {
        SYSTEM_POWER_STATUS {
            ACLineStatus: line,
            BatteryFlag: flag,
            BatteryLifePercent: percent,
            SystemStatusFlag: 0,
            BatteryLifeTime: seconds,
            BatteryFullLifeTime: u32::MAX,
        }
    }

    /// A desktop, or a driver that says there is no battery, has no snapshot.
    #[test]
    fn a_machine_without_a_battery_has_none() {
        assert_eq!(from_status(&status(1, NO_BATTERY, 100, u32::MAX)), None);
        assert_eq!(from_status(&status(1, UNKNOWN_VALUE, 100, u32::MAX)), None);
        // Windows can't say whether it is plugged in: nothing to show yet.
        assert_eq!(from_status(&status(UNKNOWN_VALUE, 2, 50, 3600)), None);
    }

    /// The three states a widget draws, and the estimate only while it runs on the battery.
    #[test]
    fn the_state_and_the_estimate() {
        let charging = from_status(&status(1, CHARGING, 40, u32::MAX)).expect("a battery");
        assert_eq!(charging.state, BatteryState::Charging);
        assert_eq!(charging.percent, Some(40));
        assert_eq!(
            charging.minutes_left, None,
            "no running-time estimate while charging"
        );

        let plugged = from_status(&status(1, 2, 80, u32::MAX)).expect("a battery");
        assert_eq!(plugged.state, BatteryState::PluggedIn);

        let running = from_status(&status(0, 2, 55, 7_200)).expect("a battery");
        assert_eq!(running.state, BatteryState::Discharging);
        assert_eq!(running.minutes_left, Some(120));

        let no_reading = from_status(&status(0, 1, UNKNOWN_VALUE, NO_ESTIMATE)).expect("a battery");
        assert_eq!(no_reading.percent, None);
        assert_eq!(no_reading.minutes_left, None);
    }

    /// This machine answers if it has a battery, and what it answers fits a widget.
    #[test]
    fn this_machine_reports_its_battery() {
        let Some(battery) = battery() else {
            return; // No battery here.
        };
        assert!(battery.percent.is_none_or(|percent| percent <= 100));
    }
}
