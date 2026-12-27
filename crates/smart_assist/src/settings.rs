// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! What the user chose on Settings › Smart Assist.
//!
//! The defaults are the cautious ones on purpose: Safe Actions, a manual agreement before a
//! folder is read, no file contents in Quick Look, and a chat that is gone when the window closes.
//! Quick Apply exists, and stays off until the user turns the advanced switch on.

use serde::{Deserialize, Serialize};

use crate::plan::ActionKind;
use crate::tools::ToolName;

/// The language the crate's own sentences come back in. The crate holds no locale system of its
/// own: the app says which language it is showing, and the same failure is worded in that one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lang {
    /// Arabic, the app's first language.
    #[default]
    Ar,
    /// English.
    En,
}

impl Lang {
    /// The sentence for this language, Arabic first: the English is what it would have been.
    pub fn pick<'a>(self, ar: &'a str, en: &'a str) -> &'a str {
        match self {
            Self::Ar => ar,
            Self::En => en,
        }
    }
}

/// The four modes, from the one that can do least to the one that can do most.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionMode {
    /// No tools are sent at all: the model cannot ask for a folder or a file even in principle.
    ChatOnly,
    /// The two reading tools, and answers that suggest changes in words.
    ReadOnly,
    /// The reading tools, `propose_changes` and `stage_to_shelf`: a change is shown as a card with
    /// checkboxes and nothing runs before the user ticks it.
    #[default]
    SafeActions,
    /// The same tools, executed without the card (except for what the mode refuses: permanent
    /// deletion, system folders and the ignore list). Advanced, and off unless enabled.
    QuickApply,
}

impl PermissionMode {
    /// The tools this mode sends to the model. Nothing else in the crate decides what the model
    /// may ask for.
    pub fn tools(self) -> &'static [ToolName] {
        match self {
            Self::ChatOnly => &[],
            Self::ReadOnly => &[ToolName::ListCurrentFolder, ToolName::SearchFiles],
            Self::SafeActions | Self::QuickApply => &[
                ToolName::ListCurrentFolder,
                ToolName::SearchFiles,
                ToolName::ProposeChanges,
                ToolName::StageToShelf,
            ],
        }
    }

    /// Whether the mode can propose changes at all.
    pub fn proposes(self) -> bool {
        matches!(self, Self::SafeActions | Self::QuickApply)
    }

    /// Whether a ticked plan runs without a second confirmation. Only Quick Apply, and only after
    /// the user turned it on.
    pub fn applies_without_preview(self) -> bool {
        matches!(self, Self::QuickApply)
    }
}

/// Which model the user picked. Auto is the default and the only one the settings page shows
/// without opening Advanced.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelChoice {
    /// Flash first, then Flash-Lite, as the spec's chain says.
    #[default]
    Auto,
    /// A name the user picked from the fetched list.
    Manual(String),
}

impl ModelChoice {
    /// The manual name, when there is one.
    pub fn manual(&self) -> Option<&str> {
        match self {
            Self::Auto => None,
            Self::Manual(name) => Some(name.as_str()),
        }
    }
}

/// Whether the folder's file names may go out with a message.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttachMode {
    /// Ask first: "the assistant needs to read 84 files — [Allow] [Refuse]".
    #[default]
    Ask,
    /// In folder mode, attach with a badge saying how many files were read.
    Auto,
}

/// What happens to the chat when the window closes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HistoryMode {
    /// Gone with the window: the default for a weak PC and for privacy.
    #[default]
    MemoryOnly,
    /// The last 50 messages, in a file capped at 256 KB.
    Keep,
}

/// The most messages [`HistoryMode::Keep`] keeps.
pub const KEPT_MESSAGES: usize = 50;
/// The most bytes that file may take.
pub const KEPT_BYTES: usize = 256 * 1024;
/// The smallest and largest requests-per-minute the limiter takes from the Advanced section.
pub const RPM_RANGE: (u32, u32) = (1, 60);
/// The shortest and longest wait for an answer the settings page offers, in seconds.
pub const TIMEOUT_RANGE: (u32, u32) = (15, 180);
/// How many of the newest messages a request carries (the spec's 6–10).
pub const SENT_MESSAGES: usize = 10;

/// Settings › Smart Assist, as stored in `sa_settings.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The file's version, so a later one can move things.
    pub version: u32,
    /// The mode. Safe Actions unless the user picked another.
    pub mode: PermissionMode,
    /// The advanced switch that lets Quick Apply be chosen at all. Off by default.
    pub quick_apply_enabled: bool,
    /// Auto, or a name the user chose in Advanced.
    pub model: ModelChoice,
    /// Requests per minute the limiter allows, function-calling rounds included.
    pub rpm: u32,
    /// How long one message may wait for an answer, in seconds. It is written in the settings
    /// page, not hidden: a slow line and a dead one look the same, and the user is the one who
    /// knows which they have.
    pub timeout_s: u32,
    /// Whether the assistant may talk to the model at all. Off by default: the local layer answers
    /// what it knows, and anything it does not know says so. The model's code stays in the tree
    /// and comes back with this switch, and nothing about it reaches the user while it is off.
    #[serde(default)]
    pub ai_enabled: bool,
    /// Nothing leaves this PC: every call to the model is refused before it is made. The tools
    /// that work on the folder are still there; the assistant that talks about them is not.
    pub offline: bool,
    /// The commands the user turned off inside Safe Actions (e.g. `move_to_trash`).
    pub disabled_actions: Vec<ActionKind>,
    /// Whether the folder's names may go out with a message.
    pub attach: AttachMode,
    /// Extra ignore-list lines on top of the built-in ones ([`crate::safety::DEFAULT_PATTERNS`]).
    pub ignore_extra: Vec<String>,
    /// Whether Quick Look may send a file's text or a shrunk picture. Off by default.
    pub quick_look_read: bool,
    /// The chat's life.
    pub history: HistoryMode,
    /// The language the user is reading the app in, for the sentences the crate writes itself.
    pub lang: Lang,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: 1,
            mode: PermissionMode::SafeActions,
            quick_apply_enabled: false,
            model: ModelChoice::Auto,
            rpm: 5,
            timeout_s: 45,
            ai_enabled: false,
            offline: false,
            disabled_actions: Vec::new(),
            attach: AttachMode::Ask,
            ignore_extra: Vec::new(),
            quick_look_read: false,
            history: HistoryMode::MemoryOnly,
            lang: Lang::Ar,
        }
    }
}

impl Settings {
    /// The mode actually in force: Quick Apply cannot be in force while its switch is off, and
    /// falls back to Safe Actions rather than to anything looser.
    pub fn effective_mode(&self) -> PermissionMode {
        match self.mode {
            PermissionMode::QuickApply if !self.quick_apply_enabled => PermissionMode::SafeActions,
            other => other,
        }
    }

    /// The tools a request carries.
    pub fn tools(&self) -> &'static [ToolName] {
        self.effective_mode().tools()
    }

    /// Whether a single command is allowed at all: the mode must offer it and the user must not
    /// have switched it off.
    pub fn allows_action(&self, action: ActionKind) -> bool {
        self.effective_mode().proposes() && !self.disabled_actions.contains(&action)
    }

    /// Puts the numbers back inside what the page can show, so a hand-edited file can't set a
    /// thousand requests a minute.
    pub fn clamp(&mut self) {
        self.rpm = self.rpm.clamp(RPM_RANGE.0, RPM_RANGE.1);
        self.timeout_s = self.timeout_s.clamp(TIMEOUT_RANGE.0, TIMEOUT_RANGE.1);
        self.disabled_actions.sort();
        self.disabled_actions.dedup();
        self.ignore_extra.retain(|line| !line.trim().is_empty());
        if let ModelChoice::Manual(name) = &self.model
            && name.trim().is_empty()
        {
            self.model = ModelChoice::Auto;
        }
    }
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    reason = "a test that cannot set up its own data should fail loudly, not return early"
)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_are_the_cautious_ones() {
        let settings = Settings::default();
        assert_eq!(settings.mode, PermissionMode::SafeActions);
        assert!(!settings.quick_apply_enabled);
        assert_eq!(settings.attach, AttachMode::Ask);
        assert!(!settings.quick_look_read);
        assert_eq!(settings.history, HistoryMode::MemoryOnly);
        // Five a minute: the free tier's own limit, so the limiter stops the app before Google
        // does. A 429 we caused is worse than a wait we scheduled.
        assert_eq!(settings.rpm, 5);
        assert_eq!(settings.model, ModelChoice::Auto);
    }

    #[test]
    fn chat_only_sends_no_tools() {
        assert!(PermissionMode::ChatOnly.tools().is_empty());
        assert_eq!(
            PermissionMode::ReadOnly.tools(),
            &[ToolName::ListCurrentFolder, ToolName::SearchFiles]
        );
    }

    #[test]
    fn quick_apply_is_not_in_force_until_it_is_enabled() {
        let mut settings = Settings {
            mode: PermissionMode::QuickApply,
            ..Settings::default()
        };
        assert_eq!(settings.effective_mode(), PermissionMode::SafeActions);
        settings.quick_apply_enabled = true;
        assert_eq!(settings.effective_mode(), PermissionMode::QuickApply);
    }

    #[test]
    fn only_quick_apply_runs_a_plan_without_the_card() {
        assert!(PermissionMode::QuickApply.applies_without_preview());
        assert!(!PermissionMode::SafeActions.applies_without_preview());
        assert!(!PermissionMode::ReadOnly.applies_without_preview());
        assert!(!PermissionMode::ChatOnly.applies_without_preview());
    }

    #[test]
    fn quick_apply_sends_the_same_tools_as_safe_actions() {
        assert_eq!(
            PermissionMode::QuickApply.tools(),
            PermissionMode::SafeActions.tools()
        );
    }

    #[test]
    fn a_switched_off_command_is_not_allowed() {
        let mut settings = Settings {
            disabled_actions: vec![ActionKind::MoveToTrash],
            ..Settings::default()
        };
        assert!(settings.allows_action(ActionKind::MoveFile));
        assert!(!settings.allows_action(ActionKind::MoveToTrash));
        settings.mode = PermissionMode::ReadOnly;
        assert!(!settings.allows_action(ActionKind::MoveFile));
    }

    #[test]
    fn a_hand_edited_file_is_clamped() {
        let mut settings = Settings {
            rpm: 5000,
            ..Settings::default()
        };
        settings.ignore_extra = vec!["  ".into(), "secret*".into()];
        settings.model = ModelChoice::Manual("   ".into());
        settings.clamp();
        assert_eq!(settings.rpm, RPM_RANGE.1);
        assert_eq!(settings.ignore_extra, vec!["secret*".to_owned()]);
        assert_eq!(settings.model, ModelChoice::Auto);
    }

    #[test]
    fn an_old_file_reads_with_the_new_defaults() {
        let settings: Settings = serde_json::from_str(r#"{"mode":"read_only","rpm":5}"#).unwrap();
        assert_eq!(settings.mode, PermissionMode::ReadOnly);
        assert_eq!(settings.rpm, 5);
        assert_eq!(settings.attach, AttachMode::Ask);
        assert_eq!(settings.history, HistoryMode::MemoryOnly);
    }
}
