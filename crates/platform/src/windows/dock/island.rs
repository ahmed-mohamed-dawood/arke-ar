// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.
// Taken from rustyfiles (MIT), crates/rf-win/src/dock/island.rs, commit 6598638280356b5477dfdb42015b336fca84b72e

//! Turning a GPUI window into a dock island and placing it. Everything takes the window's `HWND`
//! as an `isize`, and none of it needs a message loop of its own: call it from the UI thread
//! after the window exists.
//!
//! What GPUI already gives the dock's window (`WindowKind::PopUp` on Windows): `WS_EX_TOOLWINDOW`
//! (no taskbar button, not in Alt+Tab), `WS_EX_TOPMOST`, `WS_EX_NOREDIRECTIONBITMAP` (its pixels
//! are DirectComposition's) and a style of 0, so it has no frame and its client area is the whole
//! window. What is added here is the rest of what rustyfiles' islands have: `WS_EX_NOACTIVATE`,
//! the reply that keeps a click from taking the keyboard, the DWM attributes, and a window
//! procedure in front of GPUI's for the three messages Windows would otherwise answer in a way
//! that breaks a small always-on-top window.

use std::sync::OnceLock;

use parking_lot::Mutex;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT as WinRect, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMNCRP_DISABLED, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_NCRENDERING_POLICY,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, DefWindowProcW, GCL_STYLE, GWL_EXSTYLE, GWLP_WNDPROC, GetClassLongPtrW,
    GetClientRect, GetWindowLongPtrW, GetWindowRect, HWND_TOPMOST, MINMAXINFO, SW_HIDE,
    SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER,
    SWP_NOSENDCHANGING, SWP_NOSIZE, SWP_NOZORDER, SetClassLongPtrW, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_GETMINMAXINFO, WM_MOUSEACTIVATE,
    WM_NCDESTROY, WM_SETTINGCHANGE, WM_WINDOWPOSCHANGING, WNDPROC, WS_EX_APPWINDOW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

use crate::dock::layout::Rect;

/// `CS_DROPSHADOW`: the window class asks for a shadow around its windows.
const CS_DROPSHADOW: usize = 0x0002_0000;

/// The reply to `WM_MOUSEACTIVATE` that keeps the click from activating the window but still
/// delivers it.
const MA_NOACTIVATE: isize = 3;

/// The extended style an island has: a tool window (no taskbar button, not in Alt+Tab) that a
/// click never activates.
pub const ISLAND_EX_ADD: u32 = WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0;

/// The extended style after the change: the island bits on, the "give me a taskbar button" bit
/// off. Pure.
pub fn island_ex_style(ex: u32) -> u32 {
    (ex | ISLAND_EX_ADD) & !WS_EX_APPWINDOW.0
}

/// The reply an island gives to a message itself, before its window's own procedure sees it.
/// GPUI answers `WM_MOUSEACTIVATE` with `MA_ACTIVATE` for every window, and an explicit reply
/// like that is not something `WS_EX_NOACTIVATE` is known to override: the island answers it
/// first, so a click on it never takes the keyboard from the app the user was typing in. Pure.
pub fn island_reply(msg: u32) -> Option<isize> {
    (msg == WM_MOUSEACTIVATE).then_some(MA_NOACTIVATE)
}

fn hwnd_of(h: isize) -> HWND {
    HWND(h as *mut core::ffi::c_void)
}

/// The procedures the island windows had before [`adopt`] put its own in front:
/// `(window, procedure)`.
static PREVIOUS: Mutex<Vec<(isize, isize)>> = Mutex::new(Vec::new());

fn previous_proc(hwnd: isize) -> Option<isize> {
    PREVIOUS
        .lock()
        .iter()
        .find(|(h, _)| *h == hwnd)
        .map(|(_, p)| *p)
}

/// The channel that tells the app the dock's place on the screen changed: a display was added,
/// removed or resized, the taskbar moved, or the window landed on a display with another scale.
static LAYOUT: OnceLock<(flume::Sender<()>, flume::Receiver<()>)> = OnceLock::new();

fn channel() -> &'static (flume::Sender<()>, flume::Receiver<()>) {
    LAYOUT.get_or_init(|| flume::bounded(8))
}

/// Tells the app the dock has to be laid out again (a display, the taskbar or the scale changed).
pub fn layout_changed() {
    let (tx, _) = channel();
    // Full: the app has a layout to do already, and a second one after it would be the same one
    let _ = tx.try_send(());
}

/// The changes of display, work area and scale that the dock has to follow: every `()` is one to
/// lay the dock out again. The window's own procedure sends them, so nothing polls.
pub fn layout_events() -> flume::Receiver<()> {
    channel().1.clone()
}

unsafe extern "system" fn island_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if let Some(reply) = island_reply(msg) {
        return LRESULT(reply);
    }
    if msg == super::appbar::CALLBACK {
        // The shell's appbar notification: `wParam` is the bar's window, `lParam` the code. The
        // app is told on a channel, so nothing here waits for it. Answered: it is ours.
        super::appbar::note(lp.0);
        return LRESULT(0);
    }
    if msg == WM_GETMINMAXINFO && lp.0 != 0 {
        // Islands can be shorter than Windows' default SM_CYMINTRACK (~39 px at 100 %): without
        // this, SetWindowPos clamps the window taller than its glass and the content is pushed
        // down into the bottom edge.
        // SAFETY: WM_GETMINMAXINFO delivers a valid, writable MINMAXINFO in lParam.
        let info = unsafe { &mut *(lp.0 as *mut MINMAXINFO) };
        info.ptMinTrackSize.x = 1;
        info.ptMinTrackSize.y = 1;
        return LRESULT(0);
    }
    if msg == WM_WINDOWPOSCHANGING {
        // `DefWindowProcW` clamps a window that still carries `WS_CAPTION` to `SM_CYMIN` even
        // when `WM_GETMINMAXINFO` allows 1 x 1; answering here keeps a short island its height.
        return LRESULT(0);
    }
    if msg == WM_DISPLAYCHANGE || msg == WM_SETTINGCHANGE || msg == WM_DPICHANGED {
        // The display, the taskbar's place or the scale: the app lays the dock out again from the
        // monitor it is on now. GPUI still gets the message (it keeps its own scale factor).
        layout_changed();
    }
    let key = hwnd.0 as isize;
    if msg == WM_NCDESTROY {
        // The window is going: a handle may be reused by another window later.
        PREVIOUS.lock().retain(|(h, _)| *h != key);
    }
    match previous_proc(key) {
        // SAFETY: `prev` is the procedure `SetWindowLongPtrW(GWLP_WNDPROC)` returned for this
        // very window, and it is still the one in front of it.
        Some(prev) => unsafe {
            CallWindowProcW(
                std::mem::transmute::<isize, WNDPROC>(prev),
                hwnd,
                msg,
                wp,
                lp,
            )
        },
        // SAFETY: a message for a window this procedure answers and nothing else does.
        None => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

/// Puts the island's own procedure in front of the window's (once per window). Must run on the
/// thread that owns the window.
fn answer_mouse_activation(h: HWND) {
    let key = h.0 as isize;
    if previous_proc(key).is_some() {
        return;
    }
    // SAFETY: h is a window of this thread, and island_proc is a valid window procedure.
    let old =
        unsafe { SetWindowLongPtrW(h, GWLP_WNDPROC, island_proc as *const () as usize as isize) };
    if old == 0 {
        log::warn!("dock: the mouse activation of {key:#x} could not be answered");
        return;
    }
    PREVIOUS.lock().push((key, old));
}

fn ex_style(h: HWND) -> u32 {
    // SAFETY: h is a window.
    unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 }
}

fn set_ex_style(h: HWND, style: u32) {
    // SAFETY: h is a window; the style bits are the ones Windows defines for GWL_EXSTYLE.
    unsafe { SetWindowLongPtrW(h, GWL_EXSTYLE, style as isize) };
}

fn is_visible(h: HWND) -> bool {
    // SAFETY: h is a window.
    unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(h).as_bool() }
}

fn exists(h: HWND) -> bool {
    // SAFETY: IsWindow answers for any handle, valid or not.
    unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(h)).as_bool() }
}

fn set_pos(
    h: HWND,
    after: Option<HWND>,
    rect: Option<Rect>,
    flags: windows::Win32::UI::WindowsAndMessaging::SET_WINDOW_POS_FLAGS,
) -> bool {
    // A call that only changes flags passes no size at all: `SWP_NOSIZE` and `SWP_NOMOVE` are
    // what make the rectangle ignored, so it must not be made 1 x 1 here. (The width and height
    // are not named `w` and `h`: `h` is the window, and shadowing it would hand the call a number.)
    let (x, y, width, height) = rect.map_or((0, 0, 0, 0), |r| {
        (r.left, r.top, r.width().max(1), r.height().max(1))
    });
    // SAFETY: h is a window; the size is at least 1 x 1 where it matters (see `place`).
    unsafe { SetWindowPos(h, after, x, y, width, height, flags) }.is_ok()
}

/// Makes the window an island: always on top, never activated by a click, no taskbar button, not
/// in Alt+Tab, no system corner rounding, no border colour, no non-client rendering and no
/// drop-shadow. Does not move or resize it and does not activate it, and can be called again (it
/// changes nothing the second time). False when the handle is not a window. UI thread.
pub fn adopt(hwnd: isize) -> bool {
    let h = hwnd_of(hwnd);
    if !exists(h) {
        return false;
    }
    let ex = ex_style(h);
    // Said once, in the log, so a question about what this window can be asked for is answered by
    // the machine rather than by what the API documents. A window with
    // `WS_EX_NOREDIRECTIONBITMAP` is the case the acrylic is meant for (its pixels are
    // DirectComposition's), so these two bits are what says which window we are actually on.
    log::info!(
        "dock: window styles ex={ex:#010x} no-redirection-bitmap={} layered={}",
        ex & 0x0020_0000 != 0,
        ex & 0x0008_0000 != 0
    );
    let want = island_ex_style(ex);
    if want != ex {
        // Windows only takes a changed TOOLWINDOW / APPWINDOW into account for the taskbar when
        // the window is hidden and shown again.
        let was_visible = is_visible(h);
        if was_visible {
            // SAFETY: h is a window of this thread.
            let _ = unsafe { ShowWindow(h, SW_HIDE) };
        }
        set_ex_style(h, want);
        set_pos(
            h,
            None,
            None,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
        if was_visible {
            // SAFETY: h is a window of this thread.
            let _ = unsafe { ShowWindow(h, SW_SHOWNOACTIVATE) };
        }
    }
    // The shadow: no drop-shadow class style, and no non-client rendering (DWM draws the frame
    // shadow as part of it).
    // SAFETY: h is a window; GCL_STYLE is a class style, readable for any window.
    let class_style = unsafe { GetClassLongPtrW(h, GCL_STYLE) };
    if class_style & CS_DROPSHADOW != 0 {
        // SAFETY: the class is shared by the windows of this process that use it, and only the
        // shadow bit is cleared.
        unsafe { SetClassLongPtrW(h, GCL_STYLE, (class_style & !CS_DROPSHADOW) as isize) };
    }
    dwm_u32(
        h,
        DWMWA_WINDOW_CORNER_PREFERENCE,
        DWMWCP_DONOTROUND.0 as u32,
    );
    dwm_u32(h, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE);
    dwm_u32(h, DWMWA_NCRENDERING_POLICY, DWMNCRP_DISABLED.0 as u32);
    // After the attributes above, not before: the non-client policy is one of the things a
    // backdrop is drawn under, and the bar's blur is asked for once, here, for good.
    let backdrop = super::backdrop::apply(hwnd);
    log::info!(
        "dock: backdrop {backdrop:?} (build {}, ex={ex:#010x})",
        crate::windows::windows_version().map_or(0, |(_, _, build)| build),
    );
    answer_mouse_activation(h);
    raise(hwnd);
    true
}

fn dwm_u32(h: HWND, attribute: windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE, value: u32) {
    // SAFETY: the value lives for the call, and its size is the one given.
    let set = unsafe {
        DwmSetWindowAttribute(
            h,
            attribute,
            (&raw const value).cast(),
            size_of::<u32>() as u32,
        )
    };
    if let Err(err) = set {
        // The attributes only exist on newer Windows: an older one answers with an error, and the
        // dock looks as it did before them.
        log::debug!("dock: DWM attribute {attribute:?} not set: {err}");
    }
}

/// Moves and sizes the island so that its CLIENT AREA is `client` (device px, screen
/// coordinates) and keeps it on top, without activating it and without changing whether it is
/// shown. Returns false when Windows refused. UI thread.
pub fn place(hwnd: isize, client: Rect) -> bool {
    let h = hwnd_of(hwnd);
    let outer = outer_for_client(client, frame_insets(hwnd));
    set_pos(
        h,
        Some(HWND_TOPMOST),
        Some(outer),
        SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOSENDCHANGING,
    )
}

/// Puts the island back above the other topmost windows (a full-screen application or another
/// always-on-top window may have taken the place) without moving it or activating it.
pub fn raise(hwnd: isize) {
    set_pos(
        hwnd_of(hwnd),
        Some(HWND_TOPMOST),
        None,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
    );
}

/// Shows or hides the island without activating anything.
pub fn set_visible(hwnd: isize, visible: bool) {
    let h = hwnd_of(hwnd);
    // SAFETY: h is a window of this thread.
    let _ = unsafe { ShowWindow(h, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE }) };
    if visible {
        raise(hwnd);
    }
}

/// The window's rectangle now, device px.
pub fn rect(hwnd: isize) -> Option<Rect> {
    let h = hwnd_of(hwnd);
    let mut r = WinRect::default();
    // SAFETY: h is a window and r is a valid out pointer.
    unsafe { GetWindowRect(h, &raw mut r) }.ok()?;
    Some(Rect::new(r.left, r.top, r.right, r.bottom))
}

/// The window's client area on the screen, device px: what the dock actually draws in, and what
/// `place` was asked for. A tool window carries Windows' invisible resize border, so the window's
/// own rectangle (`rect`) is a few pixels larger on every side but the top while this is exact.
pub fn client(hwnd: isize) -> Option<Rect> {
    let (_, client, origin) = geometry(hwnd)?;
    Some(Rect::from_xywh(
        origin.0,
        origin.1,
        client.width(),
        client.height(),
    ))
}

/// The window's rectangle, its client area's rectangle and where that client area starts, all
/// read at once. `None` when the window cannot be asked.
fn geometry(hwnd: isize) -> Option<(Rect, Rect, (i32, i32))> {
    let h = hwnd_of(hwnd);
    let mut w = WinRect::default();
    // SAFETY: h is a window and w is a valid out pointer.
    unsafe { GetWindowRect(h, &raw mut w) }.ok()?;
    let mut c = WinRect::default();
    // SAFETY: h is a window and c is a valid out pointer.
    unsafe { GetClientRect(h, &raw mut c) }.ok()?;
    let mut origin = POINT::default();
    // SAFETY: h is a window; the client area's top left corner is (0, 0) in its own coordinates.
    // (`BOOL::ok` is a `Result`, not an `Option`: this function answers with an `Option`.)
    if !unsafe { ClientToScreen(h, &raw mut origin) }.as_bool() {
        return None;
    }
    Some((
        Rect::new(w.left, w.top, w.right, w.bottom),
        Rect::new(c.left, c.top, c.right, c.bottom),
        (origin.x, origin.y),
    ))
}

/// The distances from the window's edges to its client area: left, top, right, bottom. All zero
/// for a window with no frame, which is what GPUI makes for a dock. UI thread.
pub fn frame_insets(hwnd: isize) -> [i32; 4] {
    match geometry(hwnd) {
        Some((window, client, origin)) => insets_of(window, client, origin),
        None => [0; 4],
    }
}

/// [`frame_insets`] from the three rectangles. Pure.
pub fn insets_of(window: Rect, client: Rect, origin: (i32, i32)) -> [i32; 4] {
    [
        origin.0 - window.left,
        origin.1 - window.top,
        window.right - (origin.0 + client.width()),
        window.bottom - (origin.1 + client.height()),
    ]
}

/// The window's rectangle for a client area of `client`: the client area plus the frame's
/// insets. Pure.
pub fn outer_for_client(client: Rect, insets: [i32; 4]) -> Rect {
    Rect::from_xywh(
        client.left - insets[0],
        client.top - insets[1],
        client.width() + insets[0] + insets[2],
        client.height() + insets[1] + insets[3],
    )
}

/// Where the client area's top-left corner is inside the window's own rectangle, device px:
/// what the region (which is in the window's coordinates) has to be shifted by. `(0, 0)` for a
/// window with no frame, and when the window cannot be asked. UI thread.
pub fn client_origin_in_window(hwnd: isize) -> (i32, i32) {
    let insets = frame_insets(hwnd);
    (insets[0], insets[1])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn island_style_adds_tool_window_and_no_activate_and_drops_app_window() {
        let ex = WS_EX_APPWINDOW.0 | 0x0000_0008 /* WS_EX_TOPMOST */ | 0x0020_0000 /* WS_EX_NOREDIRECTIONBITMAP */;
        let new = island_ex_style(ex);
        assert_ne!(new & WS_EX_TOOLWINDOW.0, 0);
        assert_ne!(new & WS_EX_NOACTIVATE.0, 0);
        assert_eq!(new & WS_EX_APPWINDOW.0, 0, "no taskbar button");
        assert_ne!(new & 0x0000_0008, 0, "unrelated bits stay");
        assert_ne!(new & 0x0020_0000, 0, "unrelated bits stay");
        assert_eq!(island_ex_style(new), new, "idempotent");
    }

    #[test]
    fn a_click_never_activates_an_island_and_nothing_else_is_answered_early() {
        assert_eq!(island_reply(WM_MOUSEACTIVATE), Some(MA_NOACTIVATE));
        assert_eq!(island_reply(0x0200 /* WM_MOUSEMOVE */), None);
        assert_eq!(island_reply(0x0201 /* WM_LBUTTONDOWN */), None);
        assert_eq!(island_reply(0), None);
    }

    #[test]
    fn a_client_area_is_turned_into_the_window_that_holds_it() {
        // a window with an 8 px frame on the left, the right and below, and a title bar on top
        let window = Rect::from_xywh(100, 100, 216, 148);
        let client = Rect::from_xywh(0, 0, 200, 100);
        let insets = insets_of(window, client, (108, 140));
        assert_eq!(insets, [8, 40, 8, 8]);
        assert_eq!(
            outer_for_client(Rect::from_xywh(640, 480, 200, 100), insets),
            Rect::from_xywh(632, 440, 216, 148)
        );
        // a window with no frame: the client area is the window
        assert_eq!(insets_of(window, window, (100, 100)), [0, 0, 0, 0]);
        assert_eq!(outer_for_client(window, [0; 4]), window);
    }

    #[test]
    fn a_handle_that_is_not_a_window_is_refused_without_a_crash() {
        assert!(!adopt(0));
        assert_eq!(frame_insets(0), [0; 4]);
        assert_eq!(client_origin_in_window(0), (0, 0));
        assert_eq!(rect(0), None);
    }
}
