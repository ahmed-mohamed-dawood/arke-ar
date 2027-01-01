// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The actions the companion's right-click menu lists: what each one is, which of the six groups
//! it is read in, and the key it is named by.
//!
//! This is the shape of the list and nothing else. Nothing runs yet: the list is waiting for its
//! yes, and [`run`] answers that it is not wired. The allow below goes with the menu's first
//! caller, which is the right-click menu itself.
#![allow(dead_code)]

/// One of the six groups the menu is read in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Group {
    /// Clocks, timers and reminders.
    Time,
    /// Files and folders.
    Files,
    /// The machine: sound, light, power, disks.
    Device,
    /// The screen and the windows on it.
    Screen,
    /// Reading, prayer times and the habits worth keeping.
    Focus,
    /// Atheer itself and the machine's own switches.
    System,
}

impl Group {
    /// The groups, in the order the menu shows them.
    pub(crate) const ALL: [Group; 6] = [
        Group::Time,
        Group::Files,
        Group::Device,
        Group::Screen,
        Group::Focus,
        Group::System,
    ];

    /// The key its name and its heading are looked up by.
    pub(crate) const fn key(self) -> &'static str {
        match self {
            Group::Time => "time",
            Group::Files => "files",
            Group::Device => "device",
            Group::Screen => "screen",
            Group::Focus => "focus",
            Group::System => "system",
        }
    }
}

/// One action in the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Action {
    Timer,
    Alarm,
    Stopwatch,
    Pomodoro,
    Countdown,
    SleepTimer,
    RemindMe,
    StopTimers,
    Clock,
    OpenDownloads,
    LatestDownload,
    TidyDesktop,
    ArchiveFolder,
    BiggestFiles,
    FindByName,
    EmptyTrash,
    MergePdf,
    ToPdf,
    Volume,
    Mute,
    Brightness,
    NightLight,
    Battery,
    TopProcesses,
    DiskSpace,
    Bluetooth,
    EjectDrives,
    Screenshot,
    RecordScreen,
    SideBySide,
    CentreWindow,
    HalfScreen,
    AllWindows,
    NewDesktop,
    AlwaysOnTop,
    Verse,
    Hadith,
    Remembrance,
    PrayerTimes,
    BeforeAdhan,
    EyeRest,
    DrinkWater,
    QuickNote,
    Lock,
    Restart,
    ShutDown,
    TaskManager,
    CharacterSettings,
    CustomAction,
    HamsLog,
}

impl Action {
    /// Every action, in the order the menu shows them: nine, nine, nine, eight, eight, seven.
    pub(crate) const ALL: [Action; 50] = [
        Action::Timer,
        Action::Alarm,
        Action::Stopwatch,
        Action::Pomodoro,
        Action::Countdown,
        Action::SleepTimer,
        Action::RemindMe,
        Action::StopTimers,
        Action::Clock,
        Action::OpenDownloads,
        Action::LatestDownload,
        Action::TidyDesktop,
        Action::ArchiveFolder,
        Action::BiggestFiles,
        Action::FindByName,
        Action::EmptyTrash,
        Action::MergePdf,
        Action::ToPdf,
        Action::Volume,
        Action::Mute,
        Action::Brightness,
        Action::NightLight,
        Action::Battery,
        Action::TopProcesses,
        Action::DiskSpace,
        Action::Bluetooth,
        Action::EjectDrives,
        Action::Screenshot,
        Action::RecordScreen,
        Action::SideBySide,
        Action::CentreWindow,
        Action::HalfScreen,
        Action::AllWindows,
        Action::NewDesktop,
        Action::AlwaysOnTop,
        Action::Verse,
        Action::Hadith,
        Action::Remembrance,
        Action::PrayerTimes,
        Action::BeforeAdhan,
        Action::EyeRest,
        Action::DrinkWater,
        Action::QuickNote,
        Action::Lock,
        Action::Restart,
        Action::ShutDown,
        Action::TaskManager,
        Action::CharacterSettings,
        Action::CustomAction,
        Action::HamsLog,
    ];

    /// The group it is read in.
    pub(crate) const fn group(self) -> Group {
        match self {
            Action::Timer
            | Action::Alarm
            | Action::Stopwatch
            | Action::Pomodoro
            | Action::Countdown
            | Action::SleepTimer
            | Action::RemindMe
            | Action::StopTimers
            | Action::Clock => Group::Time,
            Action::OpenDownloads
            | Action::LatestDownload
            | Action::TidyDesktop
            | Action::ArchiveFolder
            | Action::BiggestFiles
            | Action::FindByName
            | Action::EmptyTrash
            | Action::MergePdf
            | Action::ToPdf => Group::Files,
            Action::Volume
            | Action::Mute
            | Action::Brightness
            | Action::NightLight
            | Action::Battery
            | Action::TopProcesses
            | Action::DiskSpace
            | Action::Bluetooth
            | Action::EjectDrives => Group::Device,
            Action::Screenshot
            | Action::RecordScreen
            | Action::SideBySide
            | Action::CentreWindow
            | Action::HalfScreen
            | Action::AllWindows
            | Action::NewDesktop
            | Action::AlwaysOnTop => Group::Screen,
            Action::Verse
            | Action::Hadith
            | Action::Remembrance
            | Action::PrayerTimes
            | Action::BeforeAdhan
            | Action::EyeRest
            | Action::DrinkWater
            | Action::QuickNote => Group::Focus,
            Action::Lock
            | Action::Restart
            | Action::ShutDown
            | Action::TaskManager
            | Action::CharacterSettings
            | Action::CustomAction
            | Action::HamsLog => Group::System,
        }
    }

    /// The key its name and its one-line description are looked up by.
    pub(crate) const fn key(self) -> &'static str {
        match self {
            Action::Timer => "timer",
            Action::Alarm => "alarm",
            Action::Stopwatch => "stopwatch",
            Action::Pomodoro => "pomodoro",
            Action::Countdown => "countdown",
            Action::SleepTimer => "sleep-timer",
            Action::RemindMe => "remind-me",
            Action::StopTimers => "stop-timers",
            Action::Clock => "clock",
            Action::OpenDownloads => "open-downloads",
            Action::LatestDownload => "latest-download",
            Action::TidyDesktop => "tidy-desktop",
            Action::ArchiveFolder => "archive-folder",
            Action::BiggestFiles => "biggest-files",
            Action::FindByName => "find-by-name",
            Action::EmptyTrash => "empty-trash",
            Action::MergePdf => "merge-pdf",
            Action::ToPdf => "to-pdf",
            Action::Volume => "volume",
            Action::Mute => "mute",
            Action::Brightness => "brightness",
            Action::NightLight => "night-light",
            Action::Battery => "battery",
            Action::TopProcesses => "top-processes",
            Action::DiskSpace => "disk-space",
            Action::Bluetooth => "bluetooth",
            Action::EjectDrives => "eject-drives",
            Action::Screenshot => "screenshot",
            Action::RecordScreen => "record-screen",
            Action::SideBySide => "side-by-side",
            Action::CentreWindow => "centre-window",
            Action::HalfScreen => "half-screen",
            Action::AllWindows => "all-windows",
            Action::NewDesktop => "new-desktop",
            Action::AlwaysOnTop => "always-on-top",
            Action::Verse => "verse",
            Action::Hadith => "hadith",
            Action::Remembrance => "remembrance",
            Action::PrayerTimes => "prayer-times",
            Action::BeforeAdhan => "before-adhan",
            Action::EyeRest => "eye-rest",
            Action::DrinkWater => "drink-water",
            Action::QuickNote => "quick-note",
            Action::Lock => "lock",
            Action::Restart => "restart",
            Action::ShutDown => "shut-down",
            Action::TaskManager => "task-manager",
            Action::CharacterSettings => "character-settings",
            Action::CustomAction => "custom-action",
            Action::HamsLog => "hams-log",
        }
    }

    /// Whether it has to be asked about before it happens: the ones that close, delete, restart or
    /// throw away something the user cannot get back in a click.
    pub(crate) const fn needs_confirm(self) -> bool {
        matches!(
            self,
            Action::EmptyTrash | Action::Restart | Action::ShutDown | Action::Lock
        )
    }

    /// The actions of one group, in menu order.
    pub(crate) fn in_group(group: Group) -> impl Iterator<Item = Action> {
        Self::ALL.into_iter().filter(move |a| a.group() == group)
    }
}

/// What running an action did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ran {
    /// The list is not agreed yet, so nothing is wired: this is the only answer for now.
    NotWired,
}

/// Runs an action. Nothing is wired until the list has its yes; the menu says so rather than
/// pretending an action worked.
pub(crate) fn run(_action: Action) -> Ran {
    Ran::NotWired
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn there_are_fifty_actions() {
        assert_eq!(Action::ALL.len(), 50);
    }

    #[test]
    fn the_six_groups_hold_them_all() {
        let counted: usize = Group::ALL
            .iter()
            .map(|g| Action::in_group(*g).count())
            .sum();
        assert_eq!(counted, 50);
        assert_eq!(Action::in_group(Group::Time).count(), 9);
        assert_eq!(Action::in_group(Group::Files).count(), 9);
        assert_eq!(Action::in_group(Group::Device).count(), 9);
        assert_eq!(Action::in_group(Group::Screen).count(), 8);
        assert_eq!(Action::in_group(Group::Focus).count(), 8);
        assert_eq!(Action::in_group(Group::System).count(), 7);
    }

    #[test]
    fn every_action_has_its_own_key() {
        let keys: HashSet<&'static str> = Action::ALL.iter().map(|a| a.key()).collect();
        assert_eq!(keys.len(), 50);
        let groups: HashSet<&'static str> = Group::ALL.iter().map(|g| g.key()).collect();
        assert_eq!(groups.len(), 6);
        // a group key is not an action key: both are looked up in the same table
        assert!(keys.is_disjoint(&groups));
    }

    #[test]
    fn the_ones_that_throw_something_away_ask_first() {
        let asking: Vec<&str> = Action::ALL
            .iter()
            .filter(|a| a.needs_confirm())
            .map(|a| a.key())
            .collect();
        assert_eq!(asking, ["empty-trash", "lock", "restart", "shut-down"]);
    }

    #[test]
    fn nothing_runs_yet() {
        assert_eq!(run(Action::Timer), Ran::NotWired);
    }
}
