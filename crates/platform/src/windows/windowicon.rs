// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! A window's own icon: the one the title bar, the taskbar and Alt+Tab draw.
//!
//! Windows takes a window's icon from the exe's resources unless the program sets one, which is
//! what Atheer does so the mark can follow the colour chosen in Settings. The exe's own icon in
//! File Explorer is a PE resource and stays as it is: only a shortcut's icon can be pointed
//! elsewhere (`IShellLink::SetIconLocation`, as the jump list already does).

use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconFromResourceEx, DestroyIcon, HICON, ICON_BIG, ICON_SMALL, LR_DEFAULTCOLOR,
    SendMessageW, WM_SETICON,
};

use crate::types::WindowRef;

/// An `.ico` holding one PNG picture: the directory and its single entry, then the picture as it
/// is. Windows reads PNG inside an icon from Vista on, and `CreateIconFromResourceEx` wants the
/// icon's own data, not a bare PNG.
fn ico(png: &[u8], size: u16) -> Vec<u8> {
    let mut out = Vec::with_capacity(22 + png.len());
    // ICONDIR: reserved, type 1 (icon), one entry.
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    // ICONDIRENTRY: 256 is written as 0, which is what the format allows and means.
    let edge = if size >= 256 { 0 } else { size as u8 };
    out.push(edge);
    out.push(edge);
    out.push(0); // palette colours
    out.push(0); // reserved
    out.extend_from_slice(&1u16.to_le_bytes()); // planes
    out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
    out.extend_from_slice(&(png.len() as u32).to_le_bytes());
    out.extend_from_slice(&22u32.to_le_bytes()); // where the picture starts
    out.extend_from_slice(png);
    out
}

/// Sets `window`'s icon from `png`, a square picture with alpha, and returns whether Windows took
/// it. Both sizes are set: the taskbar and Alt+Tab take the big one, the title bar the small.
pub fn set(window: WindowRef, png: &[u8], size: u16) -> bool {
    let data = ico(png, size);
    // SAFETY: the bytes are ours and live for the call; Windows copies what it needs.
    let Ok(icon) = (unsafe {
        CreateIconFromResourceEx(
            &data,
            true,
            0x0003_0000, // version 3, the one Vista and later write
            i32::from(size),
            i32::from(size),
            LR_DEFAULTCOLOR,
        )
    }) else {
        return false;
    };
    let hwnd = windows::Win32::Foundation::HWND(window.raw() as *mut core::ffi::c_void);
    for which in [ICON_BIG, ICON_SMALL] {
        // SAFETY: the window belongs to this process, and the icon outlives the call: Windows
        // keeps its own copy for as long as the window lives, and `SendMessageW` returns the one
        // it replaced, which this program never owned.
        unsafe {
            SendMessageW(
                hwnd,
                WM_SETICON,
                Some(WPARAM(which as usize)),
                Some(LPARAM(icon.0 as isize)),
            );
        }
    }
    // The window has its own copy now; this handle would leak otherwise.
    // SAFETY: the handle came from `CreateIconFromResourceEx` and is not shared.
    let _ = unsafe { DestroyIcon(HICON(icon.0)) };
    // The taskbar keeps the icon it first drew for the button and does not read `WM_SETICON` again.
    // Taking the button off and putting it back makes it draw the new one.
    relist_on_taskbar(hwnd);
    true
}

/// The taskbar's button for `hwnd`, taken off and added again, so it takes the icon just set.
fn relist_on_taskbar(hwnd: windows::Win32::Foundation::HWND) {
    use windows::Win32::UI::Shell::{ITaskbarList, TaskbarList};
    // SAFETY: a COM call on the UI thread, which has COM; a failure leaves the icon set but the
    // button drawn as it was, which is no worse than before.
    unsafe {
        if let Ok(list) = CoCreateInstance::<_, ITaskbarList>(&TaskbarList, None, CLSCTX_ALL) {
            let _ = list.HrInit();
            let _ = list.DeleteTab(hwnd);
            let _ = list.AddTab(hwnd);
        }
    }
}
