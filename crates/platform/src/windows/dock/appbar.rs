// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The dock as an appbar, the shell's side: three messages and the notifications that come back.
//! The strip's arithmetic and the vocabulary are `crate::dock::appbar`, which is built and tested
//! on every system; this file only carries them to `SHAppBarMessage` and back.
//!
//! The order is the shell's own: `ABM_NEW` once, `ABM_QUERYPOS` to learn where the strip may go
//! without standing on another bar, then `ABM_SETPOS` to take it. `ABM_REMOVE` gives it back. A
//! reservation lives as long as the window: a process that dies leaves none behind, which is why
//! nothing here is written down the way the taskbar's state is (`taskbar.rs`).

use std::sync::OnceLock;

use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Shell::{
    ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS,
    ABN_FULLSCREENAPP, ABN_POSCHANGED, ABN_STATECHANGE, APPBARDATA, SHAppBarMessage,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetWindowThreadProcessId, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_APP, WM_NULL,
};
use windows::core::w;

use crate::dock::appbar::{self, Edge, Note};
use crate::dock::layout::Rect;

/// The message the shell sends this window when a bar moves or a full-screen application comes or
/// goes: `wParam` is the bar's window, `lParam` one of the `ABN_*` codes. In `WM_APP`'s range, so
/// nothing Windows itself sends is taken for it.
pub const CALLBACK: u32 = WM_APP + 0x40;

/// A zeroed `APPBARDATA` with its size set: the shape every appbar message expects.
fn empty() -> APPBARDATA {
    // SAFETY: an APPBARDATA is plain data, and the shell reads the size it is given.
    let mut data: APPBARDATA = unsafe { core::mem::zeroed() };
    data.cbSize = core::mem::size_of::<APPBARDATA>() as u32;
    data
}

fn hwnd_of(h: isize) -> HWND {
    HWND(h as *mut core::ffi::c_void)
}

fn edge_code(edge: Edge) -> u32 {
    match edge {
        Edge::Left => ABE_LEFT,
        Edge::Top => ABE_TOP,
        Edge::Right => ABE_RIGHT,
        Edge::Bottom => ABE_BOTTOM,
    }
}

fn win_rect(r: Rect) -> RECT {
    RECT {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}

fn rect_of(r: RECT) -> Rect {
    Rect::new(r.left, r.top, r.right, r.bottom)
}

/// How long the shell is given to answer a probe before its strip is left alone, milliseconds.
/// `SHAppBarMessage` has no timeout of its own and blocks for the shell's own few seconds when
/// Explorer is hung or restarting; a dock that waited that long would be a dock that froze with
/// the desktop. The number is the one OpenTaskbar settled on (`opentaskbar-shell/src/appbar.rs`,
/// MIT), whose reservation these calls are built from.
const PROBE_MS: u32 = 250;

/// Explorer's own taskbar window, and not a window of that class belonging to this process: the
/// shell answers `SHAppBarMessage` on behalf of the window it finds, and a window of ours would be
/// found in its place. `None` when the shell is not there at all (it is restarting).
fn shell_tray() -> Option<HWND> {
    let found = unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.ok()?;
    let mut pid = 0u32;
    // SAFETY: the window came from `FindWindowW`; the call only writes the process into `pid`.
    unsafe { GetWindowThreadProcessId(found, Some(&raw mut pid)) };
    // SAFETY: plain call, no arguments.
    let ours = unsafe { GetCurrentProcessId() };
    (pid != 0 && pid != ours).then_some(found)
}

/// Whether the shell answers at all: a `WM_NULL` with a deadline, so a hung or restarting Explorer
/// costs this thread [`PROBE_MS`] instead of the seconds the appbar call itself would block for.
fn shell_answers() -> bool {
    let Some(tray) = shell_tray() else {
        return false;
    };
    let mut answer = 0usize;
    // SAFETY: `tray` is a window; the call sends it nothing and writes one number into `answer`.
    let sent = unsafe {
        SendMessageTimeoutW(
            tray,
            WM_NULL,
            WPARAM(0),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            PROBE_MS,
            Some(&raw mut answer),
        )
    };
    sent.0 != 0
}

/// One `SHAppBarMessage`, with the shell asked first whether it is there to answer. `None` when it
/// is not: the strip is then left exactly as it was, and the dock keeps drawing itself over the
/// desktop until the shell is back and the reservation is asked for again.
fn send(message: u32, data: &mut APPBARDATA) -> Option<usize> {
    if !shell_answers() {
        log::warn!("dock: appbar message {message} skipped, the shell is not answering");
        return None;
    }
    // SAFETY: `data` is a live APPBARDATA with its size set and this thread's window in it.
    Some(unsafe { SHAppBarMessage(message, data) })
}

/// Whether the shell knows this window as a bar now: the answer to the last `ABM_NEW` or
/// `ABM_REMOVE`. UI thread.
pub fn register(hwnd: isize) -> bool {
    if hwnd == 0 {
        return false;
    }
    let mut data = empty();
    data.hWnd = hwnd_of(hwnd);
    data.uCallbackMessage = CALLBACK;
    send(ABM_NEW, &mut data).is_some_and(|answer| answer != 0)
}

/// Gives the strip back and forgets the window as a bar. False when it was not one.
pub fn release(hwnd: isize) -> bool {
    if hwnd == 0 {
        return false;
    }
    let mut data = empty();
    data.hWnd = hwnd_of(hwnd);
    send(ABM_REMOVE, &mut data).is_some_and(|answer| answer != 0)
}

/// Asks the shell for `rect` and answers the strip it actually gave: slid clear of the other bars
/// on that edge (the taskbar among them), with the dock's own depth put back (`appbar::adjusted`).
/// `None` when the shell refused, which leaves the work area as it was. UI thread.
pub fn reserve(hwnd: isize, rect: Rect) -> Option<Rect> {
    if hwnd == 0 {
        return None;
    }
    let edge = Edge::Bottom;
    let thickness = rect.height();
    let mut data = empty();
    data.hWnd = hwnd_of(hwnd);
    data.uEdge = edge_code(edge);
    data.rc = win_rect(rect);
    // `ABM_QUERYPOS` writes the strip that is free into `rc`, and the shell's answer to
    // `ABM_SETPOS` is the strip it took. Both go through `send`, so a shell that is not answering
    // leaves the work area alone instead of holding this thread for seconds.
    send(ABM_QUERYPOS, &mut data)?;
    let asked = appbar::adjusted(rect_of(data.rc), edge, thickness);
    data.rc = win_rect(asked);
    let taken = send(ABM_SETPOS, &mut data)?;
    (taken != 0).then(|| rect_of(data.rc))
}

/// The channel the window's procedure sends the shell's notifications on.
static NOTES: OnceLock<(flume::Sender<Note>, flume::Receiver<Note>)> = OnceLock::new();

fn channel() -> &'static (flume::Sender<Note>, flume::Receiver<Note>) {
    NOTES.get_or_init(|| flume::bounded(8))
}

/// What a callback message's `lParam` says, or `None` for a notification nothing here follows.
pub fn note_of(code: isize) -> Option<Note> {
    match code as u32 {
        ABN_POSCHANGED => Some(Note::PosChanged),
        ABN_STATECHANGE => Some(Note::StateChanged),
        ABN_FULLSCREENAPP => Some(Note::Fullscreen),
        _ => None,
    }
}

/// Called from the window's procedure with the callback message's `lParam`: hands the note to the
/// app, which asks the shell again or steps out of the way. Never blocks: a full channel means the
/// app has one to work through, and a second copy of the same one would be the same work.
pub fn note(code: isize) {
    if let Some(note) = note_of(code) {
        let _ = channel().0.try_send(note);
    }
}

/// The shell's notifications for the dock's window, one `Note` each. The window's own procedure
/// sends them, so the app never polls the shell.
pub fn events() -> flume::Receiver<Note> {
    channel().1.clone()
}
