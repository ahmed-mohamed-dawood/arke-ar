//! The notification area icon of the resident Mova (Windows: `windows/tray.rs`): what it can
//! ask of Mova.

/// What the icon or its menu asks for; queued for the UI thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayCommand {
    /// Open a new window
    Open,
    /// Switch "Open folders in Mova" (the setting) on or off
    ToggleTakeover,
    /// Quit Mova
    Quit,
    /// Show the update that was found (its notes and Download)
    Update,
}
