// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The blur behind the dock's bar, asked for once.
//!
//! A dock that is a strip of glass over the desktop wants two things at the same time: to be seen
//! through, and for what is behind it to be soft. On Windows 11 the window's own backdrop gives
//! both (the window is made with it, `WindowBackgroundAppearance`), and this asks for nothing. On
//! Windows 10 there is no such backdrop — the attribute arrived in build 22621 — and the route is
//! the accent policy that every app used before Mica: `SetWindowCompositionAttribute` with the
//! acrylic state, and the plain blur state when even that is refused.
//!
//! It is applied once, when the window is adopted, and never again: a window whose material
//! changes while it is up is a window Windows rebuilds, which is what made the dock flash white,
//! then black. The answer is logged, because whether a window with no redirection bitmap takes an
//! accent is a question only the machine answers.

use windows::Win32::Foundation::HWND;
use windows::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
use windows::core::BOOL;
use windows::core::PCSTR;

/// What the bar ended up with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backdrop {
    /// Windows 11's own backdrop, which the window was made with.
    Native,
    /// The acrylic accent: a blur with a grain to it, the Windows 10 route.
    Acrylic,
    /// The plain blur behind: the same idea, cheaper, and the one to keep when the acrylic makes
    /// the bar stutter while an icon grows.
    Blur,
    /// Neither was taken: the bar stays transparent, exactly as it is without this.
    None,
}

/// Asks for the bar's blur, once, on the thread that owns the window.
pub fn apply(hwnd: isize) -> Backdrop {
    let build = crate::windows::windows_version().map_or(0, |(_, _, build)| build);
    if build >= 22_621 {
        return Backdrop::Native;
    }
    let h = HWND(hwnd as *mut std::ffi::c_void);
    // The acrylic first: it is the one that looks like glass. The colour is left black and all but
    // clear — the bar's own fill is drawn by the app, and a tint here would be a second one.
    if accent(h, ACRYLIC, (0, 0, 0, 0)) {
        return Backdrop::Acrylic;
    }
    if accent(h, BLUR, (0, 0, 0, 0)) {
        return Backdrop::Blur;
    }
    Backdrop::None
}

/// `ACCENT_ENABLE_ACRYLICBLURBEHIND`: the acrylic blur, Windows 10 1803 and later.
const ACRYLIC: u32 = 4;
/// `ACCENT_ENABLE_BLURBEHIND`: the plain blur, every Windows 10.
const BLUR: u32 = 3;
/// `WCA_ACCENT_POLICY`: the attribute the accent is set through.
const ACCENT_POLICY: u32 = 0x13;

/// The accent policy, as `SetWindowCompositionAttribute` reads it.
#[repr(C)]
struct AccentPolicy {
    accent_state: u32,
    accent_flags: u32,
    gradient_color: u32,
    animation_id: u32,
}

/// The attribute and its value, as `SetWindowCompositionAttribute` reads it.
#[repr(C)]
struct WindowCompositionAttributeData {
    attribute: u32,
    data: *mut std::ffi::c_void,
    size: usize,
}

type SetWindowCompositionAttribute =
    unsafe extern "system" fn(HWND, *mut WindowCompositionAttributeData) -> BOOL;

/// Sets one accent state on `hwnd`, and says whether Windows took it. `None` when the call is not
/// there at all (a Windows older than 1809).
fn accent(hwnd: HWND, state: u32, colour: (u8, u8, u8, u8)) -> bool {
    // SAFETY: `user32.dll` is loaded in every process with a window, and the name is a static
    // string; the pointer is only used as the function it names, which is this signature.
    let call = unsafe {
        let module = GetModuleHandleA(PCSTR::from_raw(c"user32.dll".as_ptr().cast::<u8>()));
        let Ok(module) = module else {
            return false;
        };
        let name = PCSTR::from_raw(c"SetWindowCompositionAttribute".as_ptr().cast::<u8>());
        let Some(raw) = GetProcAddress(module, name) else {
            return false;
        };
        std::mem::transmute::<unsafe extern "system" fn() -> isize, SetWindowCompositionAttribute>(
            raw,
        )
    };
    let (r, g, b, a) = colour;
    // The acrylic reads a zero alpha as "no colour at all" and draws nothing, so it is given the
    // least it will take.
    let alpha = if state == ACRYLIC && a == 0 { 1 } else { a };
    let mut policy = AccentPolicy {
        accent_state: state,
        // The plain blur keeps its borders to itself; the acrylic asks for none.
        accent_flags: if state == ACRYLIC { 0 } else { 2 },
        gradient_color: u32::from(r)
            | (u32::from(g) << 8)
            | (u32::from(b) << 16)
            | (u32::from(alpha) << 24),
        animation_id: 0,
    };
    let mut data = WindowCompositionAttributeData {
        attribute: ACCENT_POLICY,
        data: (&raw mut policy).cast(),
        size: std::mem::size_of::<AccentPolicy>(),
    };
    // SAFETY: the window is this thread's, and both pointers live for the call.
    unsafe { call(hwnd, &raw mut data) }.as_bool()
}
