// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.
// Taken from rustyfiles (MIT), crates/rf-win/src/dock/hit.rs, commit 6598638280356b5477dfdb42015b336fca84b72e

//! The one Win32 call that carries out what [`crate::dock::hit`] worked out: the window's region.
//!
//! The pieces are in the CLIENT area's coordinates (where the app draws); a window region is in
//! the WINDOW's, and the two differ by the frame's insets (nothing at all for the dock's window,
//! which GPUI makes without a frame, but a window that has one must not have its glass shifted).

use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, HRGN, OffsetRgn, RGN_OR,
    SetWindowRgn,
};

use crate::dock::hit::Part;
use crate::windows::dock::island::client_origin_in_window;

/// Makes `parts` the window's region (replacing the one it has): from now on the system shows
/// and hit tests only these pieces of the window. No pieces: an empty region, the window takes no
/// pointer at all. Call it on the thread that owns the window, from outside any update of the
/// app. Returns whether the system took it; a region it did not take is freed here.
pub fn set_region(hwnd: isize, parts: &[Part]) -> bool {
    if hwnd == 0 {
        return false;
    }
    let (dx, dy) = client_origin_in_window(hwnd);
    let mut acc: Option<HRGN> = None;
    for part in parts {
        let piece = piece_region(part);
        if piece.is_invalid() {
            continue;
        }
        match acc {
            None => acc = Some(piece),
            Some(all) => {
                // SAFETY: both regions are valid and the destination is one of the sources, which
                // CombineRgn allows.
                unsafe { CombineRgn(Some(all), Some(all), Some(piece), RGN_OR) };
                delete(piece);
            }
        }
    }
    let region = acc.unwrap_or_else(empty_region);
    if dx != 0 || dy != 0 {
        // SAFETY: region is a valid region of this thread.
        unsafe { OffsetRgn(region, dx, dy) };
    }
    let hwnd = windows::Win32::Foundation::HWND(hwnd as *mut core::ffi::c_void);
    // SAFETY: hwnd is a window of this thread and region is a valid region; the system owns it
    // from here on. `false`: no repaint of the window's old area, the next frame covers it.
    let taken = unsafe { SetWindowRgn(hwnd, Some(region), false) } != 0;
    if !taken {
        delete(region);
    }
    taken
}

/// One piece as a GDI region.
fn piece_region(part: &Part) -> HRGN {
    match part {
        // GDI's ellipse sizes are diameters, and a region does not include the right and bottom
        // edges, like a RECT
        // SAFETY: the coordinates are plain numbers and the region made is new.
        Part::Rect(r) => unsafe { CreateRectRgn(r.left, r.top, r.right, r.bottom) },
        // SAFETY: as above.
        Part::Round(rr) => unsafe {
            CreateRoundRectRgn(
                rr.rect.left,
                rr.rect.top,
                rr.rect.right + 1,
                rr.rect.bottom + 1,
                rr.radius * 2,
                rr.radius * 2,
            )
        },
    }
}

fn empty_region() -> HRGN {
    // SAFETY: an empty rectangle makes a valid, empty region.
    unsafe { CreateRectRgn(0, 0, 0, 0) }
}

fn delete(region: HRGN) {
    // SAFETY: region was made by GDI for this caller and is not the window's region.
    let _ = unsafe { DeleteObject(region.into()) };
}
