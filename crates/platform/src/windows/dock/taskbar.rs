// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The Windows taskbar while the dock is up: put it out of the way, and put it back exactly as it
//! was. The dock stands where the taskbar is, so the two together read as one strip of two bars.
//!
//! Two ways to move it, and the difference matters when this process dies:
//!
//! - **Auto-hide** (`ABS_AUTOHIDE`, through the shell's own appbar message) leaves the taskbar
//!   running and reachable: it slides away and comes back when the pointer touches the edge. A
//!   crash here costs the user nothing, because Windows still has a taskbar.
//! - **Hidden** (`SW_HIDE` on `Shell_TrayWnd`) takes it off the screen entirely. Only a caller that
//!   has written the state down first should ask for it: nothing else brings it back.
//!
//! What the user had is [`State`], read before anything is changed and written where it survives
//! the process, so the next start can put it back when the last one did not.

use core::mem::size_of;

/// A zeroed `APPBARDATA` with its size set: the shape every appbar message expects.
fn empty() -> APPBARDATA {
    let mut data: APPBARDATA = unsafe { core::mem::zeroed() };
    data.cbSize = size_of::<APPBARDATA>() as u32;
    data
}

use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::Shell::{
    ABM_GETSTATE, ABM_SETSTATE, ABS_ALWAYSONTOP, ABS_AUTOHIDE, APPBARDATA, SHAppBarMessage,
};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, SW_HIDE, SW_SHOW, ShowWindow};
use windows::core::w;

/// How the taskbar was, before the dock touched it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// It hides itself and comes back at the screen's edge (`ABS_AUTOHIDE`).
    pub autohide: bool,
    /// It keeps itself above other windows (`ABS_ALWAYSONTOP`, the shell's default).
    pub always_on_top: bool,
    /// It is off the screen altogether, which the shell's own state cannot say: this is ours.
    pub hidden: bool,
}

/// The taskbar's window, or `None` on a session that has none (a server core, a broken shell).
fn bar() -> Option<HWND> {
    // SAFETY: FindWindowW takes two optional wide strings and returns a handle or null; nothing is
    // written and nothing is freed.
    let handle = unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.unwrap_or_default();
    (!handle.is_invalid()).then_some(handle)
}

/// How the taskbar is now, as the shell reports it. `None` when there is no taskbar to ask.
#[must_use]
pub fn state() -> Option<State> {
    // The taskbar's window says whether there is a taskbar; the shell's answer only says what its
    // bits are. A session whose shell answers 0 to `ABM_GETSTATE` — a fresh Windows Server one
    // does, and the dock ran over a taskbar there — still has a taskbar, and the dock still gets
    // it out of the way. The bits read as 0, which is what writing them back puts there.
    let handle = bar()?;
    let mut data = empty();
    // SAFETY: `data` is a live APPBARDATA with its size set, which is what the message reads.
    let answer = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data) };
    let flags = if answer == 0 { 0 } else { data.lParam.0 };
    Some(State {
        autohide: flags & (ABS_AUTOHIDE as isize) != 0,
        always_on_top: flags & (ABS_ALWAYSONTOP as isize) != 0,
        // The shell does not know about this one; a hidden taskbar is still hidden until shown.
        hidden: {
            // SAFETY: the handle is the taskbar's; IsWindowVisible only reads.
            !unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(handle) }.as_bool()
        },
    })
}

/// Sets the taskbar's auto-hide and always-on-top bits, keeping every other bit the shell has.
/// Returns whether the shell took it.
pub fn set_autohide(autohide: bool, always_on_top: bool) -> bool {
    if bar().is_none() {
        return false;
    }
    let mut data = empty();
    // SAFETY: as in [`state`]: a live APPBARDATA with its size set.
    let answer = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data) };
    let mut flags = if answer == 0 { 0 } else { data.lParam.0 };
    flags = if autohide {
        flags | (ABS_AUTOHIDE as isize)
    } else {
        flags & !(ABS_AUTOHIDE as isize)
    };
    flags = if always_on_top {
        flags | (ABS_ALWAYSONTOP as isize)
    } else {
        flags & !(ABS_ALWAYSONTOP as isize)
    };
    data.lParam = LPARAM(flags);
    // SAFETY: the same struct, now carrying the state to set; the message reads it.
    // The block is a value here: without the parentheses it reads as a statement and the `!= 0`
    // is left as an expression of its own.
    (unsafe { SHAppBarMessage(ABM_SETSTATE, &mut data) }) != 0
}

/// Shows the taskbar, or takes it off the screen. `false` when there is no taskbar to move.
pub fn set_hidden(hidden: bool) -> bool {
    let Some(handle) = bar() else {
        return false;
    };
    // SAFETY: the handle is the taskbar's own window; ShowWindow only changes its visibility.
    // The shell answers with the window's previous visibility, which is not what this says.
    let _ = unsafe { ShowWindow(handle, if hidden { SW_HIDE } else { SW_SHOW }) };
    true
}

/// Puts the taskbar back the way `state` says it was. Each part is set on its own, so a shell that
/// refuses one still gets the others.
pub fn restore(state: State) {
    let _ = set_autohide(state.autohide, state.always_on_top);
    if state.hidden {
        let _ = set_hidden(true);
    } else {
        let _ = set_hidden(false);
    }
}
