// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! A window's picture, for the dock's hover preview: `PrintWindow` draws the window into a 32-bit
//! bitmap this process owns, and the pixels come back as a [`Thumbnail`] the dock can draw. The
//! sizing and the pixel order are `crate::dock::preview`, which is built and tested everywhere;
//! this file is the capture.
//!
//! NOT EVERY WINDOW WILL DRAW. A window rendered by the GPU — Atheer's own are — answers
//! `PrintWindow` with a black rectangle, and some answer with nothing at all. Both come back as
//! `None`, and the preview shows the program's icon and the window's title instead, which is a
//! finished design and not a failure (`crate::dock::preview::is_blank`).

use core::mem::size_of;
use core::ptr::null_mut;

use atheer_core::thumbs::Thumbnail;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, GetDC, HGDIOBJ, ReleaseDC, SelectObject,
};
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;

use crate::dock::preview;

/// `PW_RENDERFULLCONTENT`: draw the window's whole content, not the frame it would draw for a
/// screenshot. Windows 8.1 and later; older Windows ignore the bit and draw what they can.
const RENDER_FULL_CONTENT: u32 = 2;

/// The largest side a window's picture is captured at, device pixels: a 4K window's bitmap is
/// 33 MB, and the preview is 220 design pixels wide whatever the window is.
const CAPTURE_SIDE: u32 = 1600;

/// A window's picture, no larger than `max_w` x `max_h`: the window as it is now, or `None` when
/// the window will not draw for this process or drew one flat colour. UI thread (it asks the
/// window to draw itself, which needs its own thread to answer).
pub fn window_shot(hwnd: isize, max_w: u32, max_h: u32) -> Option<Thumbnail> {
    if hwnd == 0 {
        return None;
    }
    let window = HWND(hwnd as *mut core::ffi::c_void);
    let mut rect = RECT::default();
    // SAFETY: the handle is a window and `rect` is a valid out pointer.
    unsafe { GetWindowRect(window, &raw mut rect) }.ok()?;
    let (wide, tall) = (rect.right - rect.left, rect.bottom - rect.top);
    if wide <= 0 || tall <= 0 {
        return None;
    }
    let (cap_w, cap_h) = preview::fit(
        u32::try_from(wide).ok()?,
        u32::try_from(tall).ok()?,
        CAPTURE_SIDE,
        CAPTURE_SIDE,
    );
    let (want_w, want_h) = preview::fit(cap_w, cap_h, max_w, max_h);
    if cap_w == 0 || cap_h == 0 || want_w == 0 || want_h == 0 {
        return None;
    }
    // A top-down 32-bit bitmap: the rows come back in the order the picture is drawn in.
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: cap_w as i32,
            biHeight: -(cap_h as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut pixels: *mut core::ffi::c_void = null_mut();
    // SAFETY: the screen's device context, released below; the bitmap is described by `info`, and
    // `pixels` receives the buffer Windows makes for it.
    let screen = unsafe { GetDC(None) };
    if screen.is_invalid() {
        return None;
    }
    // SAFETY: as above: a live DC, a bitmap header of the size it says, and an out pointer.
    let bitmap = match unsafe {
        CreateDIBSection(
            Some(screen),
            &info,
            DIB_RGB_COLORS,
            &raw mut pixels,
            None,
            0,
        )
    } {
        Ok(bitmap) => bitmap,
        Err(err) => {
            log::warn!("dock: the preview's bitmap could not be made: {err}");
            // SAFETY: the DC came from GetDC and is released once.
            unsafe { ReleaseDC(None, screen) };
            return None;
        }
    };
    // SAFETY: a memory DC to draw the window into, and the bitmap selected into it for the call.
    let memory = unsafe { CreateCompatibleDC(Some(screen)) };
    let previous = unsafe { SelectObject(memory, HGDIOBJ(bitmap.0)) };
    // SAFETY: the window draws itself into a DC of its own size; the flag is the documented one.
    let drawn =
        unsafe { PrintWindow(window, memory, PRINT_WINDOW_FLAGS(RENDER_FULL_CONTENT)) }.as_bool();
    // The pixels are read while the bitmap is still the DC's, then everything is put back.
    let shot = if drawn && !pixels.is_null() {
        let len = (cap_w as usize) * (cap_h as usize) * 4;
        // SAFETY: the bitmap holds exactly cap_w x cap_h 32-bit pixels, as `info` describes.
        let bytes = unsafe { core::slice::from_raw_parts(pixels as *const u8, len) };
        preview::bgra_to_rgba(bytes, cap_w, cap_h)
    } else {
        None
    };
    // SAFETY: each object is put back or freed once, in the order it was made.
    unsafe {
        SelectObject(memory, previous);
        let _ = DeleteObject(HGDIOBJ(bitmap.0));
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
    }
    let shot = shot.filter(|shot| !preview::is_blank(shot))?;
    if (want_w, want_h) == (cap_w, cap_h) {
        return Some(shot);
    }
    shrink(&shot, want_w, want_h)
}

/// The picture at the size the preview draws it: the window's own bitmap is as large as the window,
/// and the preview is a few hundred pixels wide. The `image` crate's own resize, the one every
/// other picture in Atheer goes through.
fn shrink(shot: &Thumbnail, width: u32, height: u32) -> Option<Thumbnail> {
    let source = image::RgbaImage::from_raw(shot.width, shot.height, shot.rgba.clone())?;
    let small = image::imageops::resize(
        &source,
        width,
        height,
        image::imageops::FilterType::Triangle,
    );
    Some(Thumbnail {
        width,
        height,
        rgba: small.into_raw(),
    })
}
