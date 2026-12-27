// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The keeper for what a copy or move writes over: the file that was there before.
//!
//! Replacing a file is the one way to lose one that nothing else keeps. A delete goes to the
//! Recycle Bin, and a delete for good goes to the quarantine bin (#35); a copy or move onto a name
//! that is taken is neither, so the file that was there is gone the moment the new one lands. This
//! is where it goes instead: a file the user chose to replace in the conflict dialog is moved into
//! a folder on its own drive, under the folder it was in, before the operation writes the new one.
//! It stays there for the setting's days and is emptied like the quarantine bin.
//!
//! The folder is `.atheer-replaced` at the root of each drive, beside the quarantine bin: it starts
//! with a dot, so "Hide dotfiles" keeps it out of the way, and it can be opened by typing its path.
//! What it holds is the folder it came from, so a file that was in `C:\work\reports\q4.docx` waits
//! in `C:\.atheer-replaced\<time>\work\reports\q4.docx`, and the way back is the same path with
//! the keeper's two parts taken off ([`back`]).
//!
//! What is here is the deciding: where a file goes, where it comes from again, which files are too
//! big to keep, and what is old enough to be emptied. Nothing here touches a disk, so the rules are
//! tested without one; the app's file operations move the files.
//!
//! A path with no drive of its own (a server's share, a phone, an archive, a folder made up by a
//! program) has no keeper: a copy onto one of those is replaced as it was before.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// The keeper's folder, at the root of each drive.
pub const FOLDER: &str = ".atheer-replaced";

/// How many days a replaced file waits before it is emptied: the default the setting starts at. A
/// week: long enough to notice a file that went over the wrong one, short enough that the drive
/// isn't held by it.
pub const DEFAULT_DAYS: u32 = 7;

/// The longest a setting may keep them. Past that the drive is only filling up.
pub const MOST_DAYS: u32 = 90;

/// The biggest file worth keeping. A replaced file is moved, not copied, so keeping one costs no
/// room at the moment it happens; it costs its own room until it is emptied, and a very big file
/// kept for a week is a drive the user needs back. Past this the replace is the one it was, and
/// the notice counts it out.
pub const MOST_BYTES: u64 = 4 * 1024 * 1024 * 1024;

/// Whether `name` is the keeper's own name.
#[must_use]
pub fn is_name(name: &str) -> bool {
    name.eq_ignore_ascii_case(FOLDER)
}

/// Whether `path` is the keeper or inside it: what a search leaves out, so a file that was written
/// over is not offered as one of its own results.
#[must_use]
pub fn is_replaced(path: &Path) -> bool {
    shown(path)
        .split('\\')
        .any(|part| part.eq_ignore_ascii_case(FOLDER))
}

/// The keeper's own folder on the drive `path` is on (`C:\.atheer-replaced`), which is what a
/// notice names and what a user types to open it.
#[must_use]
pub fn folder_of(path: &Path) -> Option<PathBuf> {
    Some(crate::quarantine::drive_root(path)?.join(FOLDER))
}

/// Where the file at `path` waits once a copy or move writes over it at `at`:
/// `<drive>\.atheer-replaced\<time>\<the folder it was in>\<its name>`. `None` for a path with no
/// drive of its own, which is replaced as it was before.
#[must_use]
pub fn place(path: &Path, at: SystemTime) -> Option<PathBuf> {
    let root = shown(&crate::quarantine::drive_root(path)?);
    let below = shown(&below(path)?);
    let stamp = crate::quarantine::stamp(at);
    Some(PathBuf::from(format!("{root}{FOLDER}\\{stamp}\\{below}")))
}

/// The path a kept file goes back to: [`place`] the other way round. `None` for a path that isn't
/// one the keeper made.
#[must_use]
pub fn back(kept: &Path) -> Option<PathBuf> {
    let root = shown(&crate::quarantine::drive_root(kept)?);
    let below = shown(&below(kept)?);
    let mut parts = below.split('\\');
    if !parts.next()?.eq_ignore_ascii_case(FOLDER) {
        return None;
    }
    // The time it went in: the batch it shares with what went in with it.
    parts.next()?;
    let rest: Vec<&str> = parts.filter(|part| !part.is_empty()).collect();
    if rest.is_empty() {
        return None;
    }
    Some(PathBuf::from(format!("{root}{}", rest.join("\\"))))
}

/// Whether a file of `size` bytes is one the keeper keeps: a file past [`MOST_BYTES`] is left to
/// be replaced as it was.
#[must_use]
pub const fn worth_keeping(size: u64) -> bool {
    size <= MOST_BYTES
}

/// The items of the keeper to empty now, from what it holds: each one's path and the time it went
/// in (the time in its batch's name, or the time the file system gives it), and how many days the
/// setting keeps them. An item whose time isn't known stays: emptying the keeper is not worth
/// losing something that was never timed.
#[must_use]
pub fn expired(items: &[(PathBuf, Option<SystemTime>)], now: SystemTime, days: u32) -> Vec<PathBuf> {
    crate::quarantine::expired(items, now, days.min(MOST_DAYS))
}

/// How long `days` is, held to [`MOST_DAYS`]: what a setting is read as.
#[must_use]
pub fn kept_for(days: u32) -> Duration {
    Duration::from_secs(u64::from(days.min(MOST_DAYS)) * 24 * 60 * 60)
}

/// The path as text, with `/` written as `\\`.
fn shown(path: &Path) -> String {
    path.to_string_lossy().replace('/', "\\")
}

/// The part of a Windows path below its drive's root (`work\reports\q4.docx`): the folder it was
/// in, kept whole so a file is found again where it was. `None` for a drive itself.
fn below(path: &Path) -> Option<PathBuf> {
    let root = shown(&crate::quarantine::drive_root(path)?);
    let below = shown(path)
        .strip_prefix(&root)?
        .trim_start_matches('\\')
        .to_owned();
    if below.is_empty() {
        return None;
    }
    Some(PathBuf::from(below))
}

#[cfg(test)]
mod tests {
    use super::{
        DEFAULT_DAYS, FOLDER, MOST_BYTES, MOST_DAYS, back, expired, is_name, is_replaced, kept_for,
        place, worth_keeping,
    };
    use std::path::{Path, PathBuf};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    fn at(seconds: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(seconds)
    }

    /// The path a file is kept at, as text the way Windows writes it.
    fn text(path: &Path) -> String {
        path.to_string_lossy().replace('/', "\\")
    }

    /// A replaced file waits under the folder it was in, on its own drive, in the batch of the
    /// moment it was written over.
    #[test]
    fn a_replaced_file_keeps_its_own_place() {
        let kept = place(Path::new(r"C:\work\reports\q4.docx"), at(1_798_000_000)).expect("a drive");
        assert_eq!(
            text(&kept),
            r"C:\.atheer-replaced\20261223-042640\work\reports\q4.docx"
        );
        // Its own drive, not the system drive.
        let other = place(Path::new(r"D:\photos\a.jpg"), at(1_798_000_000)).expect("a drive");
        assert_eq!(
            text(&other),
            r"D:\.atheer-replaced\20261223-042640\photos\a.jpg"
        );
    }

    /// The way back is the path it came from, for every file the keeper kept.
    #[test]
    fn the_way_back_is_the_place_it_came_from() {
        for path in [
            Path::new(r"C:\work\reports\q4.docx"),
            Path::new(r"C:\a.txt"),
            Path::new(r"D:\photos\2026\day one\a b.jpg"),
        ] {
            let kept = place(path, at(1_798_000_000)).expect("a drive");
            assert_eq!(back(&kept).as_deref(), Some(path));
        }
    }

    /// A share, a relative path and a drive itself have no keeper, and nothing is invented for
    /// them: they are replaced as they were before.
    #[test]
    fn only_a_drive_of_its_own_has_a_keeper() {
        assert_eq!(place(Path::new(r"\\nas\media\a.mkv"), at(0)), None);
        assert_eq!(place(Path::new(r"relative\a.txt"), at(0)), None);
        assert_eq!(place(Path::new(r"C:\"), at(0)), None);
        assert_eq!(back(Path::new(r"C:\work\a.txt")), None);
        assert_eq!(back(Path::new(r"C:\.atheer-replaced\20261223-042640")), None);
    }

    /// The keeper and what is inside it are the keeper; a folder that only has its name in part is
    /// not.
    #[test]
    fn the_keeper_is_told_from_a_lookalike() {
        assert!(is_replaced(Path::new(r"C:\.atheer-replaced")));
        assert!(is_replaced(Path::new(
            r"C:\.atheer-replaced\20261223-042640\work\a.txt"
        )));
        assert!(is_replaced(Path::new(r"c:\.ATHEER-REPLACED\a.txt")));
        assert!(!is_replaced(Path::new(r"C:\.atheer-replaced-old\a.txt")));
        assert!(!is_replaced(Path::new(r"C:\work\a.txt")));
        assert!(is_name(FOLDER));
        assert!(is_name(".ATHEER-REPLACED"));
        assert!(!is_name(".atheer-replaced-old"));
        assert!(!is_name(""));
    }

    /// A file is kept up to the size the keeper holds to, and one past it is replaced as it was.
    #[test]
    fn a_file_too_big_to_keep_is_left() {
        assert!(worth_keeping(0));
        assert!(worth_keeping(MOST_BYTES));
        assert!(!worth_keeping(MOST_BYTES + 1));
    }

    /// Only what is older than the setting is emptied; an item that was never timed stays, and a
    /// setting past the limit keeps what the limit keeps.
    #[test]
    fn only_the_old_ones_are_emptied() {
        let now = at(1_798_000_000);
        let day = 24 * 60 * 60;
        let batch = |name: &str, ago: u64| {
            (
                PathBuf::from(format!(r"C:\{FOLDER}\{name}")),
                Some(at(1_798_000_000 - ago * day)),
            )
        };
        let items = vec![
            batch("old", 8),
            batch("new", 6),
            (PathBuf::from(format!(r"C:\{FOLDER}\never")), None),
        ];
        assert_eq!(expired(&items, now, DEFAULT_DAYS), vec![items[0].0.clone()]);
        // A setting that keeps everything keeps everything, whatever it says.
        assert!(expired(&items, now, 400).is_empty());
        assert_eq!(kept_for(400), kept_for(MOST_DAYS));
        assert_eq!(kept_for(DEFAULT_DAYS), Duration::from_secs(7 * 86_400));
    }
}
