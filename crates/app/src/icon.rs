// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! A window's icon: the mark in the colour chosen in Settings.
//!
//! Two sources of truth, on purpose. The mark drawn *inside* Atheer follows Atheer's own theme
//! (`brand::shown`): what the reader sees in front of them. The window's icon follows Windows
//! (`system_dark`): the taskbar and Alt+Tab are drawn in Windows' mode, so a dark mark on a light
//! taskbar, or the other way round, would be the one that looks wrong.
//!
//! The exe's own icon in File Explorer is a PE resource: it can't change while the program runs.

use gpui::Window;

/// Sets `window`'s icon from the colour chosen in Settings, in the mode Windows is in.
pub(crate) fn apply(window: &Window) {
    let Some(handle) = crate::shell::window_ref(window) else {
        return;
    };
    let _ = crate::platform::sys::set_window_icon(handle, crate::brand::window_mark(), 256);
}
