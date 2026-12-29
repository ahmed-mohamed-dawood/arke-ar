// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! What the keyboard layout in use makes of a virtual key: the app asks here, so that nothing
//! outside this crate names `windows`.

/// The character `vkey` makes on the layout the person is using, if it makes one.
#[cfg(windows)]
pub fn layout_key(vkey: u32) -> Option<char> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{MAPVK_VK_TO_CHAR, MapVirtualKeyW};
    // SAFETY: no pointers: the call only reads the layout.
    let data = unsafe { MapVirtualKeyW(vkey, MAPVK_VK_TO_CHAR) };
    if data == 0 {
        return None;
    }
    char::from_u32(data & 0xFFFF)
}

/// Nothing to read the layout with off Windows: the keys are bound as written.
#[cfg(not(windows))]
pub fn layout_key(_: u32) -> Option<char> {
    None
}
