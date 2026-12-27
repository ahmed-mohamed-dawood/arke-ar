// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.
// Taken from rustyfiles (MIT), crates/rf-win/src/dock/system.rs, commit 6598638280356b5477dfdb42015b336fca84b72e

//! What the app asks of the dock, in one place: the monitor it stands on, the row it shows, the
//! icons, and the events that say it has to be laid out again. Everything here is called from the
//! UI thread except [`running`] and [`pinned`], which read the system and are worth a thread of
//! their own (they open handles and read shortcuts, which can wait).

use std::path::Path;

use arke_core::thumbs::Thumbnail;
use windows::Win32::Foundation::{HWND, POINT, RECT};
// The monitors are GDI's in windows-rs, not the window manager's
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, MONITOR_FROM_FLAGS,
    MONITORINFO, MonitorFromWindow,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetForegroundWindow};

use crate::dock::layout::Rect;

pub use crate::dock::appbar::Note;
pub use super::appbar::{events as appbar_events, register, release, reserve};
pub use super::apps::{activate, aumid, covering, frameless, launch, minimize, running};
pub use super::hit::set_region;
pub use super::island::{
    adopt, client as window_client, layout_events, place, raise, rect as window_rect, set_visible,
};
pub use super::pins::pinned;
pub use super::shot::window_shot;

/// The screen the dock is on: the monitor's own rectangle, the work area the taskbar leaves, and
/// the scale its pixels are at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    /// The whole monitor.
    pub monitor: Rect,
    /// The part of it that is not the taskbar's: where the dock stands.
    pub work: Rect,
    /// Device pixels per design pixel on this monitor (1.0 at 100 %).
    pub scale: f32,
}

/// The screen `hwnd` is on, the one Windows would put it on (the nearest), and for a window that
/// does not exist yet the primary one. UI thread.
pub fn screen(hwnd: isize) -> Option<Screen> {
    let window = HWND(hwnd as *mut core::ffi::c_void);
    let flags = if hwnd == 0 {
        MONITOR_DEFAULTTOPRIMARY
    } else {
        MONITOR_DEFAULTTONEAREST
    };
    Some(monitor_screen(window, flags, hwnd))
}

/// The primary monitor's rectangles and scale: where the taskbar stands, and where the dock is
/// measured from before it has been placed anywhere. A window that has not been placed yet stands
/// at the desktop's top left corner, and the monitor nearest to that corner is the left-hand one on
/// a desktop with two side by side — measured from there the dock was centred on the wrong screen.
pub fn screen_primary(hwnd: isize) -> Option<Screen> {
    let window = HWND(hwnd as *mut core::ffi::c_void);
    Some(monitor_screen(window, MONITOR_DEFAULTTOPRIMARY, hwnd))
}

fn monitor_screen(window: HWND, flags: MONITOR_FROM_FLAGS, hwnd: isize) -> Screen {
    // SAFETY: MonitorFromWindow answers for any handle, valid or not, and never blocks.
    let monitor = unsafe { MonitorFromWindow(window, flags) };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: the monitor is one Windows knows and info is a valid out struct of the size it says.
    let read = unsafe { GetMonitorInfoW(monitor, &raw mut info) }.as_bool();
    if !read {
        log::warn!("dock: the monitor of {hwnd:#x} could not be read");
    }
    Screen {
        monitor: rect_of(info.rcMonitor),
        work: rect_of(info.rcWork),
        scale: scale_of(hwnd),
    }
}

fn rect_of(r: RECT) -> Rect {
    Rect::new(r.left, r.top, r.right, r.bottom)
}

/// The scale of the display a window is on, 1.0 when it cannot be asked (before it exists, say).
fn scale_of(hwnd: isize) -> f32 {
    if hwnd == 0 {
        return 1.0;
    }
    // SAFETY: hwnd is a window; the call reads its display's DPI and needs nothing else.
    let dpi = unsafe { GetDpiForWindow(HWND(hwnd as *mut core::ffi::c_void)) };
    if dpi == 0 {
        return 1.0;
    }
    dpi as f32 / 96.0
}

/// The window in front, `None` when nothing is (the desktop has no window of its own).
/// Where the pointer is, in screen coordinates, device px. `None` when Windows will not say.
pub fn pointer() -> Option<(i32, i32)> {
    let mut point = POINT::default();
    // SAFETY: GetCursorPos writes the point it is given and takes nothing else.
    unsafe { GetCursorPos(&raw mut point) }
        .ok()
        .map(|()| (point.x, point.y))
}

pub fn foreground() -> Option<isize> {
    // SAFETY: GetForegroundWindow takes nothing and answers 0 when nothing is in front.
    let front = unsafe { GetForegroundWindow() };
    (!front.0.is_null()).then_some(front.0 as isize)
}

/// An icon for a program, `px` pixels wide: the program's own, read from its file as data.
pub fn icon(exe: &Path, px: u32) -> Option<Thumbnail> {
    crate::windows::icons::resource_icon(exe, 0, px)
}

/// An icon for a window whose program's file gave none, `px` pixels wide: the packaged app's own
/// logo when the window carries an AppUserModelID (WhatsApp, Settings, Calendar), else the icon
/// Windows keeps for the window itself. `None` when the shell has neither.
pub fn window_icon(window: isize, aumid: Option<&str>, px: u32) -> Option<Thumbnail> {
    if let Some(id) = aumid {
        if let Some(icon) = crate::windows::icons::package_icon(id, px) {
            return Some(icon);
        }
    }
    crate::windows::icons::window_icon(window)
}
