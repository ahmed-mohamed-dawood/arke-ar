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

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::Shell::{
    ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS,
    ABN_FULLSCREENAPP, ABN_POSCHANGED, ABN_STATECHANGE, APPBARDATA, SHAppBarMessage,
};
use windows::Win32::UI::WindowsAndMessaging::WM_APP;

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

/// Whether the shell knows this window as a bar now: the answer to the last `ABM_NEW` or
/// `ABM_REMOVE`. UI thread.
pub fn register(hwnd: isize) -> bool {
    if hwnd == 0 {
        return false;
    }
    let mut data = empty();
    data.hWnd = hwnd_of(hwnd);
    data.uCallbackMessage = CALLBACK;
    // SAFETY: `data` is a live APPBARDATA with its size set and this thread's window in it.
    (unsafe { SHAppBarMessage(ABM_NEW, &mut data) }) != 0
}

/// Gives the strip back and forgets the window as a bar. False when it was not one.
pub fn release(hwnd: isize) -> bool {
    if hwnd == 0 {
        return false;
    }
    let mut data = empty();
    data.hWnd = hwnd_of(hwnd);
    // SAFETY: as in [`register`]: the window is the bar being removed.
    (unsafe { SHAppBarMessage(ABM_REMOVE, &mut data) }) != 0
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
    // SAFETY: `data` carries this window, the edge and the strip asked for; the message writes the
    // strip that is free into `rc`.
    unsafe { SHAppBarMessage(ABM_QUERYPOS, &mut data) };
    let asked = appbar::adjusted(rect_of(data.rc), edge, thickness);
    data.rc = win_rect(asked);
    // SAFETY: the same struct, now carrying the strip to take; the shell answers with the one it
    // took, and zero when it would not take it.
    let taken = unsafe { SHAppBarMessage(ABM_SETPOS, &mut data) };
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
