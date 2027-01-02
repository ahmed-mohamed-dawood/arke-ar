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
use core::sync::atomic::{AtomicIsize, Ordering};

/// A zeroed `APPBARDATA` with its size set: the shape every appbar message expects.
fn empty() -> APPBARDATA {
    let mut data: APPBARDATA = unsafe { core::mem::zeroed() };
    data.cbSize = size_of::<APPBARDATA>() as u32;
    data
}

use windows::Win32::Foundation::{GetLastError, HWND, LPARAM};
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

/// The dock's own window, as the shell's appbar messages name it.
///
/// `ABM_SETSTATE` is a request the shell takes on behalf of an appbar window, and a request that
/// names no window is one it is free to refuse. The dock has a window of its own — the same handle
/// [`register`](crate::windows::dock::appbar::register) hands the shell — so it is kept here
/// instead of threaded through every call. Zero until the dock opens, which is also what a restore
/// in a fresh process has, and what the calls had before this existed.
static WINDOW: AtomicIsize = AtomicIsize::new(0);

/// Names the window the shell's appbar calls speak for: the dock's, once it is up.
pub fn set_window(hwnd: isize) {
    WINDOW.store(hwnd, Ordering::Relaxed);
}

/// The window above, as an `HWND`. A zero is the null handle, which is what these calls had.
fn window() -> HWND {
    HWND(WINDOW.load(Ordering::Relaxed) as *mut core::ffi::c_void)
}

/// The bits the shell reports, or the ones a taskbar has when the shell will not say.
///
/// A session whose shell answers 0 to `ABM_GETSTATE` — a fresh Windows Server one does — still has
/// a taskbar, and that taskbar sits on top of other windows, which is the shell's own default.
/// Reading that answer as "no bits at all" meant every write below cleared `ABS_ALWAYSONTOP` on
/// its way past, so the bar stopped staying on top while the dock was up.
fn reported() -> isize {
    let mut data = empty();
    // SAFETY: `data` is a live APPBARDATA with its size set, which is what the message reads.
    let answer = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data) };
    if answer == 0 {
        ABS_ALWAYSONTOP as isize
    } else {
        data.lParam.0
    }
}

/// How the taskbar is now, as the shell reports it. `None` when there is no taskbar to ask.
#[must_use]
pub fn state() -> Option<State> {
    // The taskbar's window says whether there is a taskbar; the shell's answer only says what its
    // bits are. A session whose shell answers 0 to `ABM_GETSTATE` still has a taskbar, and it is
    // on top of other windows as the shell's default is; [`reported`] reads that answer as the
    // default rather than as no bits at all, so a write back does not quietly clear it.
    let handle = bar()?;
    let flags = reported();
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

/// What the shell said to a request to move the taskbar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    /// Whether the shell took the request.
    pub took: bool,
    /// The bits that were sent: a refused request has to be read against what was asked for.
    pub flags: isize,
    /// `GetLastError` right after the shell answered, which is the reason when it gives one.
    pub error: u32,
}

/// Sets the taskbar's auto-hide and always-on-top bits, keeping every other bit the shell has,
/// on behalf of [`window`]. The answer carries what was sent and what the shell said about it.
pub fn set_autohide(autohide: bool, always_on_top: bool) -> Answer {
    if bar().is_none() {
        return Answer::default();
    }
    let mut flags = reported();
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
    let mut data = empty();
    data.hWnd = window();
    data.lParam = LPARAM(flags);
    // SAFETY: the struct carries the state to set and the window it is set for; the message reads
    // both. The block is a value here: without the parentheses it reads as a statement and the
    // `!= 0` is left as an expression of its own.
    let took = (unsafe { SHAppBarMessage(ABM_SETSTATE, &mut data) }) != 0;
    // SAFETY: GetLastError reads this thread's last error, which the call above set.
    let error = unsafe { GetLastError() }.0;
    Answer {
        took,
        flags,
        error,
    }
}

/// Shows the taskbar, or takes it off the screen. `false` when there is no taskbar to move, and
/// `false` when there is one and it is not in the state asked for afterwards.
///
/// The shell answers `ShowWindow` with the window's *previous* visibility, which says nothing about
/// what happened, so the visibility is read back instead. `IsWindowVisible` answers for the window
/// as a whole and not for how much of it a bar leaves on the screen, so this is a close reading of
/// "hidden" rather than an exact one — exact enough to tell a taskbar that went away from one that
/// never moved.
pub fn set_hidden(hidden: bool) -> bool {
    let Some(handle) = bar() else {
        return false;
    };
    // SAFETY: the handle is the taskbar's own window; ShowWindow only changes its visibility.
    let _ = unsafe { ShowWindow(handle, if hidden { SW_HIDE } else { SW_SHOW }) };
    // SAFETY: the same handle; IsWindowVisible only reads.
    let visible =
        unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(handle) }.as_bool();
    visible != hidden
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
