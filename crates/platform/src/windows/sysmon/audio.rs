// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The system's output volume: how loud it is, whether it is muted, and the changes Windows makes
//! to either.
//!
//! The value is the default output device's master volume (`IAudioEndpointVolume`), which is what
//! the volume keys and the taskbar's slider move. Changes arrive two ways, both registered on the
//! watcher's own single-threaded apartment: `RegisterControlChangeNotify` on the endpoint for the
//! level and the mute, and `IMMNotificationClient` on the device enumerator for a new default
//! device, after which the old endpoint is gone and the new one is opened instead.
//!
//! A machine with no output device (a server, a headless box) has no volume: the snapshot is
//! `None`, and nothing panics.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::{
    AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE, EDataFlow, ERole, IMMDeviceEnumerator,
    IMMNotificationClient, IMMNotificationClient_Impl, MMDeviceEnumerator, eConsole, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::core::{PCWSTR, implement};

use super::{Channel, Event, Feed, Subscription, Woke, wait};
use crate::windows::fileops::Com;

/// The output volume now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Volume {
    /// The master level, 0-100.
    pub level: u8,
    /// Whether the master volume is muted. A muted device keeps its level, as Windows does.
    pub muted: bool,
}

/// The volume now. `None` when this machine has no output device.
pub fn volume() -> Option<Volume> {
    let _com = Com::init().ok()?;
    // A one-shot read: no notifications are registered for it, so nothing is left behind.
    read(&endpoint()?)
}

/// Sets the master level, 0-100. False when there is no output device or Windows refused.
pub fn set_level(level: u8) -> bool {
    let Ok(_com) = Com::init() else {
        return false;
    };
    let Some(endpoint) = endpoint() else {
        return false;
    };
    // SAFETY: a COM call on an object made on this thread; Windows documents no event context for
    // a change Arke makes itself.
    unsafe { endpoint.SetMasterVolumeLevelScalar(share(level), std::ptr::null()) }.is_ok()
}

/// Mutes or unmutes the master volume. False when there is no output device or Windows refused.
pub fn set_muted(muted: bool) -> bool {
    let Ok(_com) = Com::init() else {
        return false;
    };
    let Some(endpoint) = endpoint() else {
        return false;
    };
    // SAFETY: as above.
    unsafe { endpoint.SetMute(muted, std::ptr::null()) }.is_ok()
}

/// Starts hearing about the volume, and returns the subscription that is sent each change.
pub fn watch() -> Option<Subscription<Volume>> {
    CHANNEL
        .get_or_init(|| Channel::new("volume"))
        .subscribe(watching)
}

static CHANNEL: OnceLock<Channel<Volume>> = OnceLock::new();

fn watching(feed: &Feed<Volume>, stop: Arc<Event>) {
    let Ok(_com) = Com::init() else {
        log::warn!("the volume watch has no COM; the widget won't follow the volume");
        return;
    };
    let Some(changed) = Event::new() else {
        return;
    };
    let mut device = Device::open(Arc::clone(&changed));
    feed.publish(device.as_ref().and_then(Device::read));
    loop {
        match wait(&stop, Some(&changed), true) {
            Some(Woke::Changed) => {
                changed.reset();
                if let Some(device) = &mut device {
                    // A new default device leaves the endpoint we hold for a device that may be
                    // gone: open the default one again before reading.
                    if device.stale.swap(false, Ordering::Relaxed) || device.endpoint.is_none() {
                        device.activate();
                    }
                }
                feed.publish(device.as_ref().and_then(Device::read));
            }
            Some(Woke::Message) => super::pump_messages(),
            // The last subscription has gone, or the wait itself failed.
            Some(Woke::Stop) | None => break,
        }
    }
}

/// The default output device's volume control, with the notifications that keep it current. What
/// it registered is unregistered when it is dropped.
struct Device {
    enumerator: IMMDeviceEnumerator,
    endpoint: Option<IAudioEndpointVolume>,
    /// The object Windows calls on every change of the endpoint's level or mute.
    changes: Option<IAudioEndpointVolumeCallback>,
    /// The object Windows calls when the default device changes.
    devices: Option<IMMNotificationClient>,
    /// Set by a device notification, which means the endpoint must be opened again.
    stale: Arc<AtomicBool>,
    /// Set by any notification: the watcher reads and publishes.
    changed: Arc<Event>,
}

impl Device {
    /// Opens the default output device and registers for its changes and the devices'.
    fn open(changed: Arc<Event>) -> Option<Self> {
        // SAFETY: COM is initialized on this thread; the class id is a constant.
        let enumerator: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.ok()?;
        let mut device = Self {
            enumerator,
            endpoint: None,
            changes: None,
            devices: None,
            stale: Arc::new(AtomicBool::new(false)),
            changed,
        };
        let client: IMMNotificationClient = devices::Changes {
            changed: Arc::clone(&device.changed),
            stale: Arc::clone(&device.stale),
        }
        .into();
        // SAFETY: the client is kept in `devices` until it is unregistered in Drop.
        match unsafe {
            device
                .enumerator
                .RegisterEndpointNotificationCallback(&client)
        } {
            Ok(()) => device.devices = Some(client),
            Err(err) => log::debug!("could not hear the audio devices: {err}"),
        }
        device.activate();
        Some(device)
    }

    /// Opens the default output device's volume control, replacing the one held now.
    fn activate(&mut self) -> bool {
        self.close_endpoint();
        // SAFETY: a COM call on this thread's enumerator.
        let device = match unsafe { self.enumerator.GetDefaultAudioEndpoint(eRender, eConsole) } {
            Ok(device) => device,
            Err(err) => {
                log::debug!("no output device: {err}");
                return false;
            }
        };
        // SAFETY: as above; no activation parameters.
        let endpoint = match unsafe { device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) } {
            Ok(endpoint) => endpoint,
            Err(err) => {
                log::debug!("no volume control on the output device: {err}");
                return false;
            }
        };
        let changes: IAudioEndpointVolumeCallback = volume_changes::Changes {
            changed: Arc::clone(&self.changed),
        }
        .into();
        // SAFETY: the callback is kept in `changes` until it is unregistered below or in Drop.
        if let Err(err) = unsafe { endpoint.RegisterControlChangeNotify(&changes) } {
            log::debug!("could not hear the volume: {err}");
            return false;
        }
        self.changes = Some(changes);
        self.endpoint = Some(endpoint);
        true
    }

    /// The volume as the endpoint has it now.
    fn read(&self) -> Option<Volume> {
        read(self.endpoint.as_ref()?)
    }

    /// Unregisters the volume callback and lets go of the endpoint.
    fn close_endpoint(&mut self) {
        if let (Some(endpoint), Some(changes)) = (self.endpoint.take(), self.changes.take()) {
            // SAFETY: unregisters the callback that was registered on this endpoint.
            if let Err(err) = unsafe { endpoint.UnregisterControlChangeNotify(&changes) } {
                log::debug!("could not stop hearing the volume: {err}");
            }
        }
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        self.close_endpoint();
        if let Some(client) = self.devices.take() {
            // SAFETY: unregisters the client that was registered on this enumerator.
            if let Err(err) = unsafe {
                self.enumerator
                    .UnregisterEndpointNotificationCallback(&client)
            } {
                log::debug!("could not stop hearing the audio devices: {err}");
            }
        }
    }
}

/// One endpoint's level and mute.
fn read(endpoint: &IAudioEndpointVolume) -> Option<Volume> {
    // SAFETY: a COM call on an endpoint made on this thread.
    let level = unsafe { endpoint.GetMasterVolumeLevelScalar() }.ok()?;
    // SAFETY: as above.
    let muted = unsafe { endpoint.GetMute() }.is_ok_and(|muted| muted.as_bool());
    Some(Volume {
        level: percent(level),
        muted,
    })
}

/// The default output device's volume control, without notifications: for the setters and the
/// one-shot read, which only need one call.
fn endpoint() -> Option<IAudioEndpointVolume> {
    // SAFETY: COM is initialized on this thread; the class id is a constant.
    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.ok()?;
    // SAFETY: a COM call on an object made on this thread.
    let device = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }.ok()?;
    // SAFETY: as above.
    unsafe { device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) }.ok()
}

/// A level Windows reports as 0.0-1.0, as the 0-100 the widget shows. Clamped, so a driver that
/// reports past the range can't wrap around.
fn percent(level: f32) -> u8 {
    let hundred = (level.clamp(0.0, 1.0) * 100.0).round();
    u8::try_from(hundred.clamp(0.0, 100.0) as i32).unwrap_or(100)
}

/// A level the widget shows, as the 0.0-1.0 Windows takes.
fn share(level: u8) -> f32 {
    f32::from(level.min(100)) / 100.0
}

#[expect(
    clippy::ref_as_ptr,
    clippy::inline_always,
    reason = "code generated by #[implement]"
)]
mod volume_changes {
    use super::*;

    /// Tells the watcher that the level or the mute changed. Windows makes the call on the
    /// watcher's own thread, inside its message loop.
    #[implement(IAudioEndpointVolumeCallback)]
    pub(super) struct Changes {
        pub(super) changed: Arc<Event>,
    }

    impl IAudioEndpointVolumeCallback_Impl for Changes_Impl {
        fn OnNotify(&self, _: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows::core::Result<()> {
            self.changed.set();
            Ok(())
        }
    }
}

#[expect(
    clippy::ref_as_ptr,
    clippy::inline_always,
    reason = "code generated by #[implement]"
)]
mod devices {
    use super::*;

    /// Tells the watcher when the default output device changed, which means the volume control
    /// it holds belongs to a device that is no longer the one to show.
    #[implement(IMMNotificationClient)]
    pub(super) struct Changes {
        pub(super) changed: Arc<Event>,
        pub(super) stale: Arc<AtomicBool>,
    }

    impl IMMNotificationClient_Impl for Changes_Impl {
        fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> windows::core::Result<()> {
            Ok(())
        }
        fn OnDeviceAdded(&self, _: &PCWSTR) -> windows::core::Result<()> {
            Ok(())
        }
        fn OnDeviceRemoved(&self, _: &PCWSTR) -> windows::core::Result<()> {
            Ok(())
        }
        fn OnDefaultDeviceChanged(
            &self,
            flow: EDataFlow,
            role: ERole,
            _: &PCWSTR,
        ) -> windows::core::Result<()> {
            // Only the output device the widget shows: the console role is the one the volume
            // keys and the taskbar's slider move.
            if flow == eRender && role == eConsole {
                self.stale.store(true, Ordering::Relaxed);
                self.changed.set();
            }
            Ok(())
        }
        fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> windows::core::Result<()> {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Windows' 0.0-1.0 to the widget's 0-100, clamped at both ends.
    #[test]
    fn levels_are_percentages() {
        assert_eq!(percent(0.0), 0);
        assert_eq!(percent(1.0), 100);
        assert_eq!(percent(0.5), 50);
        assert_eq!(percent(0.455), 46);
        assert_eq!(percent(-0.5), 0, "a driver below the range");
        assert_eq!(percent(1.5), 100, "a driver above it");
        assert_eq!(share(0), 0.0);
        assert_eq!(share(100), 1.0);
        assert_eq!(share(250), 1.0, "a slider past its end");
    }

    /// This machine answers, and the level it gives is one a widget can show.
    #[test]
    fn this_machine_reports_its_volume() {
        let Some(volume) = volume() else {
            return; // No output device here.
        };
        assert!(volume.level <= 100);
    }

    /// A machine without an output device answers nothing, and the setters say they failed
    /// rather than panicking.
    #[test]
    fn a_missing_device_is_not_a_panic() {
        if volume().is_some() {
            return;
        }
        assert!(!set_level(50));
        assert!(!set_muted(true));
    }
}
