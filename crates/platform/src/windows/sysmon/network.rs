// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The network the machine is on: whether it is connected, the name the dock's widget shows, what
//! kind of connection it is, and the Wi-Fi signal.
//!
//! Two sources, each with the system's own notifications:
//!
//! - Network List Manager says whether anything is connected and whether it reaches the internet,
//!   and names the connected network. Its changes come through a connection point, which a
//!   single-threaded apartment delivers as messages.
//! - The WLAN API says which Wi-Fi network is joined and how strong its signal is, and its MSM
//!   notifications arrive when the signal changes.
//!
//! Both callbacks only set one event; the watcher thread reads the system and publishes, so no
//! callback does COM work on a thread that isn't the watcher's.

use std::sync::{Arc, OnceLock};

use windows::Win32::Foundation::{ERROR_SUCCESS, HANDLE};
use windows::Win32::NetworkManagement::WiFi::{
    DOT11_SSID, L2_NOTIFICATION_DATA, WLAN_CONNECTION_ATTRIBUTES, WLAN_INTERFACE_INFO_LIST,
    WLAN_NOTIFICATION_SOURCE_MSM, WLAN_NOTIFICATION_SOURCE_NONE, WlanCloseHandle,
    WlanEnumInterfaces, WlanFreeMemory, WlanOpenHandle, WlanQueryInterface,
    WlanRegisterNotification, wlan_interface_state_connected, wlan_intf_opcode_current_connection,
};
use windows::Win32::Networking::NetworkListManager::{
    INetworkListManager, INetworkListManagerEvents, INetworkListManagerEvents_Impl,
    NLM_CONNECTIVITY, NLM_ENUM_NETWORK_CONNECTED, NetworkListManager,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, CoCreateInstance, IConnectionPoint, IConnectionPointContainer,
};
use windows::core::{GUID, Interface as _};

use super::{Channel, Event, Feed, Subscription, Woke, wait};
use crate::windows::fileops::Com;

/// The network now, as the dock's network widget shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Network {
    /// Whether Windows says a network is up.
    pub connected: bool,
    /// Whether that network reaches the internet, as Windows' own reachability test says.
    pub internet: bool,
    /// The name to show: the Wi-Fi network's SSID, or the name Windows has for the network.
    pub name: Option<String>,
    /// What the machine is connected through.
    pub kind: Kind,
    /// The Wi-Fi signal in percent (0-100), when the connection is Wi-Fi.
    pub signal: Option<u8>,
}

/// What the machine is connected through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Nothing is connected.
    None,
    /// A Wi-Fi network, which the WLAN service reports as joined.
    Wifi,
    /// Anything else Windows reports as connected: a cable, a mobile modem, a tunnel.
    Wired,
}

/// The network now. A machine with COM or the network service missing has `None`.
pub fn state() -> Option<Network> {
    let _com = Com::init().ok()?;
    read()
}

/// Starts hearing about the network, and returns the subscription that is sent each change.
pub fn watch() -> Option<Subscription<Network>> {
    CHANNEL
        .get_or_init(|| Channel::new("network"))
        .subscribe(watching)
}

static CHANNEL: OnceLock<Channel<Network>> = OnceLock::new();

fn watching(feed: &Feed<Network>, stop: Arc<Event>) {
    let Ok(_com) = Com::init() else {
        log::warn!("the network watch has no COM; the widget won't follow the network");
        return;
    };
    let Some(changed) = Event::new() else {
        return;
    };
    // Registered before the first read, so a change during it is heard too.
    let (point, sink, cookie) = listen(&changed);
    let wlan = Wlan::open();
    let registered = match &wlan {
        Some(wlan) => wlan.listen(&changed),
        None => false,
    };
    feed.publish(read());
    loop {
        match wait(&stop, Some(&changed), true) {
            Some(Woke::Changed) => {
                changed.reset();
                feed.publish(read());
            }
            Some(Woke::Message) => super::pump_messages(),
            // The last subscription has gone, or the wait itself failed.
            Some(Woke::Stop) | None => break,
        }
    }
    // Everything registered on the way in is removed on the way out, the WLAN callback first:
    // its context is the event that goes when this returns.
    if registered {
        if let Some(wlan) = &wlan {
            wlan.stop_listening();
        }
    }
    if let (Some(point), Some(cookie)) = (point, cookie) {
        // SAFETY: the point was advised with `cookie` on this thread and the sink is still alive.
        if let Err(err) = unsafe { point.Unadvise(cookie) } {
            log::debug!("could not stop hearing the network: {err}");
        }
    }
    drop(sink);
    drop(wlan);
}

/// Registers for the network's changes: the connection point's cookie, the sink that must outlive
/// it, and the point itself to unadvise on.
fn listen(
    changed: &Arc<Event>,
) -> (
    Option<IConnectionPoint>,
    Option<INetworkListManagerEvents>,
    Option<u32>,
) {
    let Some(manager) = manager() else {
        return (None, None, None);
    };
    let Ok(container) = manager.cast::<IConnectionPointContainer>() else {
        return (None, None, None);
    };
    // SAFETY: a COM call on an object made on this thread, for a constant interface id.
    let point = match unsafe { container.FindConnectionPoint(&INetworkListManagerEvents::IID) } {
        Ok(point) => point,
        Err(err) => {
            log::debug!("no network events on this Windows: {err}");
            return (None, None, None);
        }
    };
    let sink: INetworkListManagerEvents = events::Sink {
        changed: Arc::clone(changed),
    }
    .into();
    // SAFETY: the sink is kept alive until the watch ends, where the point is unadvised.
    match unsafe { point.Advise(&sink) } {
        Ok(cookie) => (Some(point), Some(sink), Some(cookie)),
        Err(err) => {
            log::debug!("could not hear the network: {err}");
            (None, None, None)
        }
    }
}

/// The network as the system has it now. One COM call each for connectivity and for the network's
/// name, and one WLAN query when Wi-Fi is on.
fn read() -> Option<Network> {
    let manager = manager()?;
    // SAFETY: COM is initialized on this thread by the caller, and the manager is a COM object
    // made on it.
    let connected = unsafe { manager.IsConnected() }.is_ok_and(|up| up.as_bool());
    // SAFETY: as above.
    let internet =
        unsafe { manager.IsConnectedToInternet() }.is_ok_and(|reaches| reaches.as_bool());
    if !connected {
        return Some(Network {
            connected: false,
            internet: false,
            name: None,
            kind: Kind::None,
            signal: None,
        });
    }
    if let Some((name, signal)) = Wlan::open().and_then(|wlan| wlan.joined()) {
        return Some(Network {
            connected: true,
            internet,
            name: Some(name),
            kind: Kind::Wifi,
            signal: Some(signal),
        });
    }
    Some(Network {
        connected: true,
        internet,
        name: connected_name(&manager),
        kind: Kind::Wired,
        signal: None,
    })
}

fn manager() -> Option<INetworkListManager> {
    // SAFETY: COM is initialized on this thread by the caller; the class id is a constant.
    unsafe { CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL) }
        .inspect_err(|err| log::debug!("no network list manager: {err}"))
        .ok()
}

/// The name Windows has for the first connected network.
fn connected_name(manager: &INetworkListManager) -> Option<String> {
    // SAFETY: a COM call on an object made on this thread.
    let networks = unsafe { manager.GetNetworks(NLM_ENUM_NETWORK_CONNECTED) }.ok()?;
    let mut first: [Option<windows::Win32::Networking::NetworkListManager::INetwork>; 1] = [None];
    // SAFETY: room for one entry, which is what is asked for.
    unsafe { networks.Next(&mut first, None) }.ok()?;
    let network = first[0].as_ref()?;
    // SAFETY: a COM call on an object made on this thread.
    let name = unsafe { network.GetName() }.ok()?.to_string();
    (!name.is_empty()).then_some(name)
}

/// A WLAN client: one handle, closed when it goes.
struct Wlan(HANDLE);

impl Wlan {
    /// Opens a client handle, version 2 (Windows Vista and later). `None` where `wlanapi.dll` is
    /// missing, the WLAN service is off, or Wi-Fi hardware isn't there.
    fn open() -> Option<Self> {
        if !crate::windows::dll::system_dll("wlanapi.dll") {
            return None;
        }
        let mut negotiated = 0u32;
        let mut handle = HANDLE::default();
        // SAFETY: out parameters of the sizes the call documents.
        let opened = unsafe { WlanOpenHandle(2, None, &raw mut negotiated, &raw mut handle) };
        (opened == ERROR_SUCCESS.0 && !handle.is_invalid()).then_some(Self(handle))
    }

    /// The joined Wi-Fi network's name and signal, if this machine is joined to one.
    fn joined(&self) -> Option<(String, u8)> {
        let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        // SAFETY: an open client handle; `list` receives a block that is freed below.
        let listed = unsafe { WlanEnumInterfaces(self.0, None, &raw mut list) };
        if listed != ERROR_SUCCESS.0 || list.is_null() {
            return None;
        }
        // SAFETY: Windows returned a header followed by `dwNumberOfItems` entries; the ids are
        // copied out and the block freed before it can be read again.
        let interfaces = unsafe {
            let count = usize::try_from((*list).dwNumberOfItems).unwrap_or(0);
            let entries = std::slice::from_raw_parts((*list).InterfaceInfo.as_ptr(), count);
            let ids: Vec<GUID> = entries.iter().map(|entry| entry.InterfaceGuid).collect();
            WlanFreeMemory(list.cast());
            ids
        };
        interfaces.iter().find_map(|id| self.connection(id))
    }

    /// One interface's current connection, when it is joined to a network.
    fn connection(&self, interface: &GUID) -> Option<(String, u8)> {
        let mut size = 0u32;
        let mut data: *mut core::ffi::c_void = std::ptr::null_mut();
        // SAFETY: an open client handle; `data` receives a block that is freed below.
        let queried = unsafe {
            WlanQueryInterface(
                self.0,
                interface,
                wlan_intf_opcode_current_connection,
                None,
                &raw mut size,
                &raw mut data,
                None,
            )
        };
        if queried != ERROR_SUCCESS.0 || data.is_null() {
            return None;
        }
        // SAFETY: for this opcode the block is a WLAN_CONNECTION_ATTRIBUTES; it is read here and
        // freed before it can be read again.
        unsafe {
            let attributes = &*data.cast::<WLAN_CONNECTION_ATTRIBUTES>();
            let joined = attributes.isState == wlan_interface_state_connected;
            let association = &attributes.wlanAssociationAttributes;
            let name = ssid_name(&association.dot11Ssid);
            let signal = u8::try_from(association.wlanSignalQuality.min(100)).unwrap_or(0);
            WlanFreeMemory(data);
            (joined && !name.is_empty()).then_some((name, signal))
        }
    }

    /// Asks the WLAN service to set `changed` on every MSM notification (the signal, above all).
    fn listen(&self, changed: &Arc<Event>) -> bool {
        let context = Arc::as_ptr(changed).cast::<core::ffi::c_void>();
        // SAFETY: the context is the event, which the watch keeps alive until it calls
        // `stop_listening`; Windows calls the callback on a thread of its own.
        let registered = unsafe {
            WlanRegisterNotification(
                self.0,
                WLAN_NOTIFICATION_SOURCE_MSM,
                true,
                Some(on_wlan),
                Some(context),
                None,
                None,
            )
        };
        if registered != ERROR_SUCCESS.0 {
            log::debug!("no WLAN notifications on this machine: error {registered}");
        }
        registered == ERROR_SUCCESS.0
    }

    fn stop_listening(&self) {
        // SAFETY: removes the callback registered above, and returns once none is running.
        let removed = unsafe {
            WlanRegisterNotification(
                self.0,
                WLAN_NOTIFICATION_SOURCE_NONE,
                true,
                None,
                None,
                None,
                None,
            )
        };
        if removed != ERROR_SUCCESS.0 {
            log::debug!("could not stop the WLAN notifications: error {removed}");
        }
    }
}

impl Drop for Wlan {
    fn drop(&mut self) {
        // SAFETY: the handle came from WlanOpenHandle and is closed once.
        let closed = unsafe { WlanCloseHandle(self.0, None) };
        if closed != ERROR_SUCCESS.0 {
            log::debug!("could not close the WLAN client: error {closed}");
        }
    }
}

/// The WLAN service's callback: it runs on a thread of its own, so it only wakes the watcher.
///
/// # Safety
///
/// `context` is the watcher's event, which the watch keeps alive until it has removed this
/// registration.
unsafe extern "system" fn on_wlan(
    _data: *mut L2_NOTIFICATION_DATA,
    context: *mut core::ffi::c_void,
) {
    if context.is_null() {
        return;
    }
    // SAFETY: the context is the watcher's event, alive until the registration is removed.
    let changed = unsafe { &*context.cast::<Event>() };
    changed.set();
}

/// The SSID as text: the bytes the network sends, read as UTF-8 and kept readable when they are
/// not (Windows treats an SSID as bytes, and Arabic or emoji SSIDs are not rare).
fn ssid_name(ssid: &DOT11_SSID) -> String {
    let length = usize::try_from(ssid.uSSIDLength)
        .unwrap_or(0)
        .min(ssid.ucSSID.len());
    String::from_utf8_lossy(&ssid.ucSSID[..length]).into_owned()
}

#[expect(
    clippy::ref_as_ptr,
    clippy::inline_always,
    reason = "code generated by #[implement]"
)]
mod events {
    use super::*;
    use windows::core::implement;

    /// Tells the watcher that the connectivity changed. Windows makes the call on the watcher's
    /// own thread, inside its message loop.
    #[implement(INetworkListManagerEvents)]
    pub(super) struct Sink {
        pub(super) changed: Arc<Event>,
    }

    impl INetworkListManagerEvents_Impl for Sink_Impl {
        fn ConnectivityChanged(&self, _: NLM_CONNECTIVITY) -> windows::core::Result<()> {
            self.changed.set();
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An SSID is bytes: the ones that are text read as text, the length is what counts, and a
    /// buffer longer than its length is not read past it.
    #[test]
    fn an_ssid_is_read_up_to_its_length() {
        let mut ssid = DOT11_SSID {
            uSSIDLength: 6,
            ucSSID: [0; 32],
        };
        ssid.ucSSID[..6].copy_from_slice(b"Home 1");
        ssid.ucSSID[6] = b'x';
        assert_eq!(ssid_name(&ssid), "Home 1");

        let mut arabic = DOT11_SSID {
            uSSIDLength: 0,
            ucSSID: [0; 32],
        };
        let bytes = "شبكة".as_bytes();
        arabic.uSSIDLength = u32::try_from(bytes.len()).unwrap_or(0);
        arabic.ucSSID[..bytes.len()].copy_from_slice(bytes);
        assert_eq!(ssid_name(&arabic), "شبكة");

        let empty = DOT11_SSID {
            uSSIDLength: 0,
            ucSSID: [0; 32],
        };
        assert_eq!(ssid_name(&empty), "");
    }

    /// A length longer than the buffer Windows gives is clamped instead of read past.
    #[test]
    fn a_length_past_the_buffer_is_clamped() {
        let ssid = DOT11_SSID {
            uSSIDLength: 99,
            ucSSID: [b'a'; 32],
        };
        assert_eq!(ssid_name(&ssid), "a".repeat(32));
    }

    /// This machine answers, whatever it is connected to, and the answer agrees with itself.
    #[test]
    fn this_machine_reports_its_network() {
        let Some(network) = state() else {
            return; // No COM or no network service here; the widget shows nothing.
        };
        assert_eq!(network.kind == Kind::None, !network.connected);
        if !network.connected {
            assert!(!network.internet);
            assert_eq!(network.signal, None);
            assert_eq!(network.name, None);
        }
        if network.kind == Kind::Wifi {
            assert!(network.signal.is_some_and(|signal| signal <= 100));
        }
    }
}
