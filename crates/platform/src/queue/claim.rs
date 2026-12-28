// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! What a job holds while it runs, and what that makes wait.
//!
//! A job touches physical drives and items. Two jobs are in each other's way when one's items are
//! the other's, inside them, or hold them (a folder deleted while something is copied into it), or
//! when both are large transfers on one drive: they then run one after the other. Anything else
//! runs side by side, which is what keeps the queue from becoming a line of one (#1218).

use std::path::Path;

/// The separators a key may use: a local path's and a server's.
const SEPARATORS: [char; 2] = ['/', '\\'];

/// How hard a job works the drive it is on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Load {
    /// Little I/O: a delete, a rename, a move within one volume, a small copy. Never waits for a
    /// drive, so it starts beside a large transfer.
    #[default]
    Light,
    /// A large transfer: takes its drive while it runs.
    Heavy,
}

/// What a job holds while it runs: the drives it reads and writes, the items it touches, and how
/// hard it works them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Claim {
    drives: Vec<String>,
    items: Vec<String>,
    load: Load,
}

/// Why two jobs can't run at once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Conflict {
    /// One's item is the other's, inside it, or holds it (the key both share).
    Items(String),
    /// Both are large transfers on this drive.
    Drive(String),
}

impl Claim {
    /// A claim on `drives` and `items` (path keys, see [`atheer_core::path::key`]).
    pub fn new(drives: Vec<String>, items: Vec<String>, load: Load) -> Self {
        Self {
            drives,
            items,
            load,
        }
    }

    /// The claim of a job on the items at `paths`: each is keyed once, however often it is named.
    pub fn of_paths<'a>(
        drives: Vec<String>,
        paths: impl IntoIterator<Item = &'a Path>,
        load: Load,
    ) -> Self {
        let mut items: Vec<String> = Vec::new();
        for path in paths {
            let key = atheer_core::path::key(path);
            if !items.contains(&key) {
                items.push(key);
            }
        }
        Self {
            drives,
            items,
            load,
        }
    }

    /// The drives it reads and writes.
    pub fn drives(&self) -> &[String] {
        &self.drives
    }

    /// The items it touches, as path keys.
    pub fn items(&self) -> &[String] {
        &self.items
    }

    /// How hard it works them.
    pub const fn load(&self) -> Load {
        self.load
    }

    /// Whether it is a large transfer.
    pub const fn heavy(&self) -> bool {
        matches!(self.load, Load::Heavy)
    }

    /// Why `self` and `other` can't run at once, if they can't. Two large transfers on one drive
    /// take turns; items that touch each other wait whatever the load says, since running both
    /// at once could go wrong.
    pub fn conflict_with(&self, other: &Self) -> Option<Conflict> {
        for mine in &self.items {
            for theirs in &other.items {
                if touches(mine, theirs) {
                    return Some(Conflict::Items(shared(mine, theirs)));
                }
            }
        }
        if self.heavy() && other.heavy() {
            for drive in &self.drives {
                if other.drives.iter().any(|d| d.eq_ignore_ascii_case(drive)) {
                    return Some(Conflict::Drive(drive.clone()));
                }
            }
        }
        None
    }
}

/// Whether one key is the other, inside it, or holds it: `a`, `a\b` and `a\b\c` all touch.
fn touches(a: &str, b: &str) -> bool {
    holds(a, b) || holds(b, a)
}

/// Whether `outer` is `inner` or holds it.
fn holds(outer: &str, inner: &str) -> bool {
    let outer = outer.trim_end_matches(SEPARATORS);
    if outer.len() > inner.len() || !inner.is_char_boundary(outer.len()) {
        return false;
    }
    if !inner[..outer.len()].eq_ignore_ascii_case(outer) {
        return false;
    }
    inner[outer.len()..]
        .chars()
        .next()
        .is_none_or(|next| SEPARATORS.contains(&next))
}

/// The shorter of two keys that touch: the item that decides it.
fn shared(a: &str, b: &str) -> String {
    if a.len() <= b.len() {
        a.to_owned()
    } else {
        b.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn claim(drives: &[&str], items: &[&str], load: Load) -> Claim {
        Claim::new(
            drives.iter().map(|d| (*d).to_owned()).collect(),
            items.iter().map(|i| (*i).to_owned()).collect(),
            load,
        )
    }

    #[test]
    fn two_heavy_transfers_on_one_drive_take_turns() {
        let copy = claim(&["c:"], &["c:\\a\\one.txt"], Load::Heavy);
        let other = claim(&["c:"], &["c:\\b\\two.txt"], Load::Heavy);
        assert_eq!(
            copy.conflict_with(&other),
            Some(Conflict::Drive("c:".to_owned()))
        );
        assert_eq!(
            claim(&["d:"], &["d:\\x"], Load::Heavy).conflict_with(&other),
            None
        );
    }

    #[test]
    fn a_light_job_never_waits_for_a_drive() {
        let copy = claim(&["c:"], &["c:\\a\\one.txt"], Load::Heavy);
        let delete = claim(&["c:"], &["c:\\b\\two.txt"], Load::Light);
        assert_eq!(copy.conflict_with(&delete), None);
        assert_eq!(delete.conflict_with(&copy), None);
    }

    #[test]
    fn items_that_hold_each_other_wait_whatever_the_load() {
        let deleting = claim(&["c:"], &["c:\\photos"], Load::Light);
        let copying = claim(&["c:"], &["c:\\photos\\a.jpg"], Load::Heavy);
        assert_eq!(
            deleting.conflict_with(&copying),
            Some(Conflict::Items("c:\\photos".to_owned()))
        );
        assert_eq!(
            copying.conflict_with(&deleting),
            Some(Conflict::Items("c:\\photos".to_owned()))
        );
    }

    #[test]
    fn a_name_that_only_starts_the_same_does_not_touch() {
        let photos = claim(&["c:"], &["c:\\photos"], Load::Light);
        let alike = claim(&["c:"], &["c:\\photos2\\a.jpg"], Load::Light);
        assert_eq!(photos.conflict_with(&alike), None);
    }

    #[test]
    fn a_server_path_is_compared_the_same_way() {
        let one = claim(&["sftp://host"], &["sftp://host/docs"], Load::Light);
        let inside = claim(&["sftp://host"], &["sftp://host/docs/a.txt"], Load::Light);
        assert!(one.conflict_with(&inside).is_some());
        let beside = claim(&["sftp://host"], &["sftp://host/docs2/a.txt"], Load::Light);
        assert_eq!(one.conflict_with(&beside), None);
    }

    #[test]
    fn a_job_never_conflicts_with_itself() {
        let copy = claim(&["c:"], &["c:\\a"], Load::Heavy);
        assert!(copy.conflict_with(&copy).is_some());
    }

    #[test]
    fn paths_are_keyed_once() {
        let a = Path::new("C:\\Photos\\a.jpg");
        let claim = Claim::of_paths(vec!["c:".to_owned()], [a, a], Load::Light);
        assert_eq!(claim.items().len(), 1);
    }
}
