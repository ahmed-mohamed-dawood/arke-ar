// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The notification area icon of the resident Atheer (Windows: `windows/tray.rs`): what it can
//! ask of Atheer.

/// What the icon or its menu asks for; queued for the UI thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayCommand {
    /// Open a new window
    Open,
    /// Switch "Open folders in Atheer" (the setting) on or off
    ToggleTakeover,
    /// Quit Atheer
    Quit,
    /// Show the update that was found (its notes and Download)
    Update,
}
