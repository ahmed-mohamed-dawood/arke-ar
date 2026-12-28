// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! «فوق الكل»: the window the user is working in, kept above every other window.
//!
//! One action, [`ToggleAlwaysOnTop`], and one command like the others (`commands.rs`): it has a
//! row in Settings › Keyboard shortcuts, its key can be changed or cleared there, and it is in the
//! command palette. Its key is a global one (`global_hotkey.rs`), so it works from every program
//! and pins whichever window is in front, not Atheer's.
//!
//! The system part is atheer-platform's (`windows/topmost.rs`): Windows' own "always on top" bit on
//! the window, set and cleared.

use gpui::{App, actions};

use crate::platform::topmost;

/// The command, as stored in the settings and named in the palette (`cmd.always_on_top` in the
/// locales).
pub(crate) const COMMAND_ID: &str = "always_on_top";

actions!(always_on_top, [ToggleAlwaysOnTop]);

/// Registers the action, once per process, on the UI thread.
pub(crate) fn init(cx: &mut App) {
    // The window it changes may be any program's, so the handler is the app's rather than a
    // view's: it runs whichever of Atheer's windows has the focus, and when the palette runs it.
    let _ = cx.on_action(|_: &ToggleAlwaysOnTop, _: &mut App| match toggle() {
        Some(true) => log::info!("always on top: the window in front is above the others"),
        Some(false) => log::info!("always on top: the window in front is back among them"),
        None => log::debug!("always on top: no window in front to change"),
    });
}

/// Puts the window in front above the others, or back among them when it is above them already.
/// `None` when there is no window in front to change.
pub(crate) fn toggle() -> Option<bool> {
    topmost::toggle()
}
