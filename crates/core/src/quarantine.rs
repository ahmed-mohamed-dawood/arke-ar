// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The quarantine bin: where a permanent delete goes before it is gone (#35).
//!
//! A delete for good (Shift+Delete, "Delete permanently") puts the item in a folder at the root of
//! its drive instead of removing it, and that folder is emptied once its items are old enough. The
//! dangerous path keeps a way back for as long as the setting says.
//!
//! The folder is hidden and, unlike every other hidden thing in the app, never shown: not with
//! "Show hidden items" on either, because a folder the user can see is a folder the user can
//! delete, and that would take the protection away with it. The listing leaves it out; the two
//! commands that reach it ("Open the quarantine bin", "Empty the quarantine bin") are the only way
//! in.
//!
//! What is here is the deciding: where an item goes, whether a path is inside the bin, which items
//! are old enough to go, and whether the drive has room for one more. Nothing here touches a disk,
//! so the rules are tested without one; the app's file operations move the items.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The folder the bin keeps its items in, at the root of each drive. Hidden, and left out of every
/// listing (`is_quarantine`).
pub const FOLDER: &str = ".atheer-quarantine";

/// How many days a deleted item stays before it is emptied: the default the setting starts at.
pub const DEFAULT_DAYS: u32 = 30;

/// The longest a setting may keep them: a year. Past that the drive is only filling up.
pub const MOST_DAYS: u32 = 365;

/// Whether a delete for good puts the item in the bin: the setting, on unless it was turned off.
#[must_use]
pub const fn on(setting: bool) -> bool {
    setting
}

/// Where the item at `path` goes when it is deleted for good at `at`: inside the bin of the drive
/// it is on, under the time it was deleted and its own name. `None` for a path with no drive
/// (`C:\` is a drive, `\\nas\share` and a relative path are not), which is deleted as it was
/// before.
#[must_use]
pub fn place(path: &Path, at: SystemTime) -> Option<PathBuf> {
    let root = drive_root(path)?;
    // A name that is only a drive, or nothing at all, is not an item.
    let shown = shown(path);
    let name = last_segment(&shown)?.to_owned();
    Some(root.join(FOLDER).join(format!("{}-{name}", stamp(at))))
}

/// The root of the drive `path` is on (`C:\`), when it has one: a drive with a letter, not a
/// server's share.
///
/// Read from the path as text, so the rule is the same on a system whose own paths don't start
/// with a drive letter: what the app deletes is a Windows path wherever the tests run.
#[must_use]
pub fn drive_root(path: &Path) -> Option<PathBuf> {
    let shown = shown(path);
    let mut chars = shown.chars();
    let letter = chars.next()?;
    if !letter.is_ascii_alphabetic() || chars.next()? != ':' {
        return None;
    }
    if !matches!(chars.next(), Some('\\' | '/')) {
        return None;
    }
    Some(PathBuf::from(format!("{letter}:\\")))
}

/// The path as text, with `/` written as `\\`.
fn shown(path: &Path) -> String {
    path.to_string_lossy().replace('/', "\\")
}

/// The last part of a Windows path: its name, or `None` when it is a drive or a root.
fn last_segment(path: &str) -> Option<&str> {
    path.rsplit('\\')
        .find(|part| !part.is_empty() && !part.ends_with(':'))
}

/// Whether `name` is the bin's own name: the one folder every listing leaves out and no file may
/// be given, so nothing the user makes can be mistaken for the bin or lost in it.
#[must_use]
pub fn is_name(name: &str) -> bool {
    name.eq_ignore_ascii_case(FOLDER)
}

/// The bin's own folder on the drive `path` is on (`C:\\.atheer-quarantine`).
#[must_use]
pub fn folder_of(path: &Path) -> Option<PathBuf> {
    Some(drive_root(path)?.join(FOLDER))
}

/// Whether `path` is the bin or inside it: what every listing leaves out, hidden items shown or
/// not.
#[must_use]
pub fn is_quarantine(path: &Path) -> bool {
    shown(path)
        .split('\\')
        .any(|part| part.eq_ignore_ascii_case(FOLDER))
}

/// The items of the bin to empty now, from what the bin holds: each one's path and the time it was
/// deleted (the time in its name, or the time the file system gives it), and how many days the
/// setting keeps them. An item whose time isn't known stays: emptying the bin is not worth losing
/// something that was never timed.
#[must_use]
pub fn expired(
    items: &[(PathBuf, Option<SystemTime>)],
    now: SystemTime,
    days: u32,
) -> Vec<PathBuf> {
    let keep = Duration::from_secs(u64::from(days.min(MOST_DAYS)) * 24 * 60 * 60);
    items
        .iter()
        .filter(|(_, at)| match at {
            Some(at) => now.duration_since(*at).is_ok_and(|old| old >= keep),
            None => false,
        })
        .map(|(path, _)| path.clone())
        .collect()
}

/// Whether the drive has room for `needed` more bytes, `free` being what it says is free. A delete
/// into the bin that doesn't fit is refused rather than made by emptying older items: what is in
/// the bin is a way back for something else.
#[must_use]
pub const fn fits(free: u64, needed: u64) -> bool {
    free >= needed
}

/// The stamp an item's name is given: `20261225-160000`, the time it was deleted, in UTC.
#[must_use]
pub fn stamp(at: SystemTime) -> String {
    let since = at.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    // `civil_from_days` counts in i64 days. No file time reaches the end of that range, so the
    // conversion saturates instead of wrapping: a wrapped day would name a date in the past.
    let days = i64::try_from(since / 86_400).unwrap_or(i64::MAX);
    let (year, month, day) = crate::time::civil_from_days(days);
    let seconds = since % 86_400;
    format!(
        "{year:04}{month:02}{day:02}-{:02}{:02}{:02}",
        seconds / 3_600,
        (seconds % 3_600) / 60,
        seconds % 60
    )
}

/// The time a stamp names, the other way round from [`stamp`]: `20261225-160000` is the moment
/// the item went in the bin, which is what the bin ages it by. `None` for a name that isn't a
/// stamp (something put in the bin by hand, or by an older Atheer).
#[must_use]
pub fn time_of_name(name: &str) -> Option<SystemTime> {
    let (date, time) = name.split_once('-')?;
    if date.len() != 8 || time.len() != 6 {
        return None;
    }
    let number = |text: &str| text.parse::<u64>().ok();
    let (year, month, day) = (
        number(&date[0..4])?,
        number(&date[4..6])?,
        number(&date[6..8])?,
    );
    let (hour, minute, second) = (
        number(&time[0..2])?,
        number(&time[2..4])?,
        number(&time[4..6])?,
    );
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 59
    {
        return None;
    }
    // Every part was parsed as u64 and checked above (a year of four digits, a day of the month,
    // a clock inside one day), so each one fits an i64 with room to spare.
    let days = crate::time::days_from_civil(
        i64::try_from(year).ok()?,
        i64::try_from(month).ok()?,
        i64::try_from(day).ok()?,
    );
    let seconds = days * 86_400 + i64::try_from(hour * 3_600 + minute * 60 + second).ok()?;
    u64::try_from(seconds)
        .ok()
        .map(|seconds| UNIX_EPOCH + Duration::from_secs(seconds))
}

#[cfg(test)]
mod tests {
    use super::{
        DEFAULT_DAYS, FOLDER, expired, fits, is_name, is_quarantine, place, stamp, time_of_name,
    };
    use std::path::{Path, PathBuf};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    fn at(seconds: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(seconds)
    }

    /// An item deleted for good goes to its drive's bin, under the time it went and its own name.
    #[test]
    fn a_delete_goes_to_its_own_drive() {
        let deleted = place(Path::new(r"C:\work\report.docx"), at(1_798_000_000));
        let deleted = deleted.expect("a drive of its own");
        assert!(deleted.starts_with(r"C:\"));
        assert!(deleted.to_string_lossy().contains(FOLDER));
        assert!(deleted.to_string_lossy().ends_with("-report.docx"));
        let other = place(Path::new(r"D:\photos\a.jpg"), at(1_798_000_000)).expect("a drive");
        assert!(other.starts_with(r"D:\"));
    }

    /// A server's share, a relative path and a drive itself have nowhere to go: those are deleted
    /// as they were before, and nothing is invented for them.
    #[test]
    fn only_a_drive_of_its_own_has_a_bin() {
        assert_eq!(place(Path::new(r"\\nas\media\a.mkv"), at(0)), None);
        assert_eq!(place(Path::new(r"relative\a.txt"), at(0)), None);
        assert_eq!(place(Path::new(r"C:\"), at(0)), None);
    }

    /// The bin and what is inside it are the bin; a folder that only has its name in part is not.
    #[test]
    fn the_bin_is_told_from_a_lookalike() {
        assert!(is_quarantine(Path::new(r"C:\.atheer-quarantine")));
        assert!(is_quarantine(Path::new(
            r"C:\.atheer-quarantine\20261225-160000-a.txt"
        )));
        assert!(is_quarantine(Path::new(
            r"c:\.ATHEER-QUARANTINE\20261225-160000-a.txt"
        )));
        assert!(!is_quarantine(Path::new(
            r"C:\.atheer-quarantine-old\a.txt"
        )));
        assert!(!is_quarantine(Path::new(r"C:\work\a.txt")));
    }

    /// Only what is older than the setting is emptied; an item that was never timed stays, and a
    /// setting past the year it is held to empties what a year would.
    #[test]
    fn only_the_old_ones_are_emptied() {
        let now = at(1_798_000_000);
        let day = 24 * 60 * 60;
        let items = vec![
            (
                PathBuf::from(r"C:\.atheer-quarantine\old.txt"),
                Some(at(1_798_000_000 - 31 * day)),
            ),
            (
                PathBuf::from(r"C:\.atheer-quarantine\new.txt"),
                Some(at(1_798_000_000 - 29 * day)),
            ),
            (PathBuf::from(r"C:\.atheer-quarantine\never.txt"), None),
        ];
        let emptied = expired(&items, now, DEFAULT_DAYS);
        assert_eq!(
            emptied,
            vec![PathBuf::from(r"C:\.atheer-quarantine\old.txt")]
        );
        // Nothing is emptied while the setting keeps everything.
        assert!(expired(&items, now, 400).is_empty());
    }

    /// The bin is known by its name alone, wherever the entry is met, and a name that only looks
    /// like it is not the bin.
    #[test]
    fn the_bin_is_known_by_its_name() {
        assert!(is_name(FOLDER));
        assert!(is_name(".ATHEER-QUARANTINE"));
        assert!(!is_name(".atheer-quarantine-old"));
        assert!(!is_name("atheer-quarantine"));
        assert!(!is_name(""));
    }

    /// A stamp names the moment it was written, and anything that isn't one names nothing.
    #[test]
    fn a_stamp_is_read_back() {
        assert_eq!(
            time_of_name(&stamp(at(1_798_000_000))),
            Some(at(1_798_000_000))
        );
        assert_eq!(time_of_name("20261225-160000"), Some(at(1_798_214_400)));
        assert_eq!(time_of_name("20261225-1600000"), None);
        assert_eq!(time_of_name("20261325-160000"), None);
        assert_eq!(time_of_name("not-a-stamp"), None);
        assert_eq!(time_of_name(""), None);
    }

    /// A delete that doesn't fit the drive is refused, not made by emptying what the bin holds.
    #[test]
    fn a_delete_that_does_not_fit_is_refused() {
        assert!(fits(1_000, 1_000));
        assert!(fits(1_000, 1));
        assert!(!fits(1_000, 1_001));
    }

    /// The stamp is the time the item was deleted, written in the name: the same second gives the
    /// same name, a later one a later name.
    #[test]
    fn the_stamp_is_the_time() {
        assert_eq!(stamp(at(1_798_000_000)), "20261223-042640");
        assert_ne!(stamp(at(1_798_000_000)), stamp(at(1_798_000_001)));
        assert_eq!(stamp(UNIX_EPOCH), "19700101-000000");
    }
}
