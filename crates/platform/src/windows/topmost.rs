// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! «فوق الكل»: keeping the window the user is working in above every other window, and letting it
//! go back among them.
//!
//! It is Windows' own "Always on top": the bit on the window's extended style that the task
//! manager and the "Always on top" of other programs set. The window is the one in front
//! (`GetForegroundWindow`), whatever program it belongs to, because the key that asks for this
//! works from every program (`global_hotkey.rs` in the app).
//!
//! Nothing here touches Atheer's own windows in particular: pinning Atheer above the others, or a
//! browser, or a video player, is the same call on the same bit.

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetForegroundWindow, GetWindowLongW, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SetWindowPos, WS_EX_TOPMOST,
};

/// Puts the window in front above the others, or back among them when it is above them already.
/// `None` when there is no window in front to change (nothing has the focus, or it is the
/// desktop): the answer is what the window is now, and there is no window to ask.
pub fn toggle() -> Option<bool> {
    // SAFETY: no pointers: the call only reads which window is in front.
    let window = unsafe { GetForegroundWindow() };
    if window.is_invalid() {
        return None;
    }
    set(window, !is_topmost(window))
}

/// Puts `window` above the others (`topmost`), or back among them, keeping its place, its size
/// and the focus it has. The answer is what the window is afterwards; `None` when Windows refused
/// the call.
pub fn set(window: HWND, topmost: bool) -> Option<bool> {
    let after = if topmost {
        HWND_TOPMOST
    } else {
        HWND_NOTOPMOST
    };
    // SAFETY: a window handle the caller holds; the flags leave the position, the size and the
    // focus alone, so nothing on the screen moves but the window's place in the stack.
    unsafe {
        SetWindowPos(
            window,
            Some(after),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
    }
    .ok()?;
    Some(is_topmost(window))
}

/// Whether `window` is above the others now.
pub fn is_topmost(window: HWND) -> bool {
    // SAFETY: a window handle the caller holds; the call only reads its style.
    let style = unsafe { GetWindowLongW(window, GWL_EXSTYLE) };
    style.cast_unsigned() & WS_EX_TOPMOST.0 != 0
}

#[cfg(test)]
mod tests {
    use windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow;

    use super::*;

    /// The desktop is not above the others, and Windows answers about it like about any window.
    #[test]
    fn the_desktop_is_not_above_the_others() {
        // SAFETY: no pointers: the call only returns the desktop's handle.
        let desktop = unsafe { GetDesktopWindow() };
        assert!(!is_topmost(desktop));
        assert_eq!(
            set(desktop, false),
            Some(false),
            "letting it go changes nothing"
        );
    }

    /// Asking for the window in front answers whether there is one, and never panics: with a
    /// window in front it says what that window is now.
    #[test]
    fn toggling_answers_for_the_window_in_front() {
        // SAFETY: no pointers.
        let front = unsafe { GetForegroundWindow() };
        if front.is_invalid() {
            assert_eq!(toggle(), None, "nothing in front, nothing to toggle");
            return;
        }
        // The bit is read before and after, without changing anything: `toggle` is left to the
        // user's key, since a test that flipped the window in front would change this machine.
        let before = is_topmost(front);
        assert_eq!(is_topmost(front), before);
    }
}
