// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Scheduled folder sync: when a job runs next, and what one run copies or removes.
//!
//! Pure: the schedule is integer arithmetic on the seconds since the epoch and the machine's
//! offset from UTC (the pair [`crate::time::clock_text`] takes), and a run's work is decided from
//! two listings, never from the file system. [`crate::compare`] holds the same rules for the two
//! panes' marks; this reads them the way a sync needs them: what to copy, what to remove.
//!
//! A sync is one way, source to target, always: the source is only ever read, so nothing it
//! holds can be lost by a run. A file on both sides is copied again when the source's is newer
//! (by more than [`TIME_TOLERANCE`], which FAT and exFAT's 2 second steps need) or a different
//! size. Something only the target has is left alone unless the job mirrors, and then it is
//! removed: mirroring is the one thing a run can take away, so the app asks for it job by job.

use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

use crate::compare::TIME_TOLERANCE;

/// Seconds in a day.
const DAY: i64 = 86_400;

/// When a job runs: at `hour`:`minute`, local time, every day or on one weekday.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Repeat {
    /// 1 is Monday and 7 is Sunday (ISO 8601); `None` for every day.
    pub weekday: Option<u8>,
    /// 0 to 23, local time.
    pub hour: u8,
    /// 0 to 59.
    pub minute: u8,
}

impl Default for Repeat {
    /// Every day at 23:00, the time his own example used ("كل يوم ١١ بالليل").
    fn default() -> Self {
        Self {
            weekday: None,
            hour: 23,
            minute: 0,
        }
    }
}

impl Repeat {
    /// Whether the rule names a time a day has, and a weekday a week has.
    #[must_use]
    pub const fn is_valid(self) -> bool {
        self.hour < 24 && self.minute < 60 && matches!(self.weekday, None | Some(1..=7))
    }

    /// The next time the rule is due, as seconds since the epoch, strictly after `now`; `now` and
    /// `utc_offset` are the machine's own (see [`crate::time::clock_text`]). `None` for a rule
    /// that names no time ([`Self::is_valid`]).
    ///
    /// A weekly rule is looked for over the next week and a day, so a clock that moved back over
    /// the change of a month still finds it.
    #[must_use]
    pub fn next_due(self, now: i64, utc_offset: i64) -> Option<i64> {
        if !self.is_valid() {
            return None;
        }
        let local = now.saturating_add(utc_offset);
        let today = local.div_euclid(DAY);
        for step in 0..8 {
            let day = today.saturating_add(step);
            if let Some(wanted) = self.weekday {
                // 1970-01-01 was a Thursday, so the day numbered 0 is Monday when (days + 3) is a
                // multiple of 7.
                let iso = (day.saturating_add(3)).rem_euclid(7) + 1;
                if iso != i64::from(wanted) {
                    continue;
                }
            }
            let at = day
                .saturating_mul(DAY)
                .saturating_add(i64::from(self.hour) * 3_600)
                .saturating_add(i64::from(self.minute) * 60);
            if at > local {
                return Some(at.saturating_sub(utc_offset));
            }
        }
        None
    }

    /// The rule as a sentence's middle: "كل يوم ١١:٠٠ م" or "كل جمعة ٨:٠٠ ص" is made from it in
    /// the app, where the words live. Here only what a caller compares: the weekday, if any.
    #[must_use]
    pub const fn day_of_week(self) -> Option<u8> {
        self.weekday
    }
}

/// One item of a folder, as a run sees it: the name it has there, whether it is a folder, its
/// size and when it was last written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// The file name only, as listed.
    pub name: String,
    /// Whether it is a folder rather than a file.
    pub is_dir: bool,
    /// Bytes; 0 for a folder.
    pub size: u64,
    /// Last write time, `None` when it can't be read.
    pub modified: Option<SystemTime>,
}

impl Item {
    /// The key two listings match by: the name folded to lower case, as Windows matches names.
    #[must_use]
    pub fn key(&self) -> String {
        self.name.to_lowercase()
    }
}

/// What one folder of a run does.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// Names to copy from the source into the target, replacing what is there.
    pub copy: Vec<String>,
    /// Names to remove from the target (a mirroring job only).
    pub remove: Vec<String>,
    /// How many items both sides already agree on.
    pub same: usize,
}

impl Plan {
    /// Nothing to do in this folder.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.copy.is_empty() && self.remove.is_empty()
    }
}

/// Whether the source's copy is newer than the target's, by more than [`TIME_TOLERANCE`].
fn newer(a: &Item, b: &Item) -> bool {
    match (a.modified, b.modified) {
        (Some(x), Some(y)) => x.duration_since(y).is_ok_and(|gap| gap > TIME_TOLERANCE),
        _ => false,
    }
}

/// Whether a sync from `source` into `target` can be done at all: not into the same folder, and
/// not into a folder inside it, where every run would copy what the run before it wrote and the
/// folder would grow into itself.
#[must_use]
pub fn fits(source: &std::path::Path, target: &std::path::Path) -> bool {
    let source = crate::path::key(source);
    let target = crate::path::key(target);
    !source.is_empty()
        && !target.is_empty()
        && target != source
        && !crate::path::key_within(&target, &source)
}

/// What to do with one folder: the source's items against the target's. `mirror` removes what
/// only the target has.
#[must_use]
pub fn plan(source: &[Item], target: &[Item], mirror: bool) -> Plan {
    let mut plan = Plan::default();
    let mut matched: Vec<bool> = vec![false; target.len()];
    for item in source {
        let key = item.key();
        let found = target
            .iter()
            .enumerate()
            .position(|(ix, other)| !matched[ix] && other.key() == key);
        let Some(ix) = found else {
            // Only the source has it.
            plan.copy.push(item.name.clone());
            continue;
        };
        matched[ix] = true;
        let other = &target[ix];
        let replace = if item.is_dir != other.is_dir {
            // A folder where the other side has a file (or the other way round): the source wins.
            true
        } else if item.is_dir {
            // Both folders: their contents are this folder's business, one level down.
            false
        } else {
            // A copy that was cut short has the same time and a different size; a copy of an
            // older file is left alone, since the target's is the newer of the two.
            item.size != other.size || newer(item, other)
        };
        if replace {
            plan.copy.push(item.name.clone());
        } else {
            plan.same += 1;
        }
    }
    if mirror {
        for (ix, other) in target.iter().enumerate() {
            if !matched[ix] {
                plan.remove.push(other.name.clone());
            }
        }
    } else {
        plan.same += target.len() - matched.iter().filter(|m| **m).count();
    }
    plan
}

/// `time` as the seconds and nanoseconds a run records, for a status line the app writes.
#[must_use]
pub fn stamp(time: SystemTime) -> i64 {
    match time.duration_since(std::time::UNIX_EPOCH) {
        Ok(since) => i64::try_from(since.as_secs()).unwrap_or(i64::MAX),
        Err(before) => -i64::try_from(before.duration().as_secs()).unwrap_or(i64::MAX),
    }
}

/// A duration as a short count the log and the status line use: "0:03" for three seconds.
#[must_use]
pub fn short_duration(took: Duration) -> String {
    let secs = took.as_secs();
    if secs < 60 {
        format!("0:{secs:02}")
    } else if secs < 3_600 {
        format!("{}:{:02}", secs / 60, secs % 60)
    } else {
        format!("{}:{:02}:{:02}", secs / 3_600, secs / 60 % 60, secs % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str, size: u64, modified: Option<u64>) -> Item {
        Item {
            name: name.to_owned(),
            is_dir: false,
            size,
            modified: modified.map(|secs| std::time::UNIX_EPOCH + Duration::from_secs(secs)),
        }
    }

    fn folder(name: &str) -> Item {
        Item {
            name: name.to_owned(),
            is_dir: true,
            size: 0,
            modified: None,
        }
    }

    /// A daily rule that has already passed today is due tomorrow, and one still to come is due
    /// today at its time.
    #[test]
    fn a_daily_rule_finds_today_or_tomorrow() {
        // 2026-12-27 09:00:00 UTC.
        let now = 1_798_362_000;
        let eleven = Repeat {
            weekday: None,
            hour: 23,
            minute: 0,
        };
        assert_eq!(eleven.next_due(now, 0), Some(now + 14 * 3_600));
        let eight = Repeat {
            weekday: None,
            hour: 8,
            minute: 0,
        };
        assert_eq!(eight.next_due(now, 0), Some(now + 23 * 3_600));
        // The same instant seen from Cairo, two hours ahead: 11:00 local is 09:00 UTC.
        assert_eq!(eight.next_due(now, 2 * 3_600), Some(now + 21 * 3_600));
    }

    /// A weekly rule lands on its weekday, and the next one after that is seven days later.
    #[test]
    fn a_weekly_rule_finds_its_weekday() {
        // 2026-12-27 is a Sunday.
        let sunday_9 = 1_798_362_000;
        let friday = Repeat {
            weekday: Some(5),
            hour: 8,
            minute: 0,
        };
        let first = friday.next_due(sunday_9, 0).expect("a Friday ahead");
        let date = crate::time::civil_from_days((first + 0).div_euclid(DAY));
        assert_eq!(date, (2027, 1, 1));
        let second = friday.next_due(first, 0).expect("the Friday after");
        assert_eq!(second - first, 7 * DAY);
    }

    /// A rule that names no time of day is refused rather than run at a made-up hour.
    #[test]
    fn a_rule_that_names_no_time_is_refused() {
        let broken = Repeat {
            weekday: None,
            hour: 24,
            minute: 0,
        };
        assert!(!broken.is_valid());
        assert_eq!(broken.next_due(0, 0), None);
    }

    /// A target inside the source, or the source itself, is refused: a run would copy what the
    /// run before it wrote.
    #[test]
    fn a_target_inside_the_source_is_refused() {
        // The separators are the host's: a key is the path as this system writes it.
        let root = if cfg!(windows) { r"C:\Work" } else { "/work" };
        let inside = if cfg!(windows) {
            r"C:\Work\Backup"
        } else {
            "/work/backup"
        };
        let beside = if cfg!(windows) {
            r"D:\Backup"
        } else {
            "/backup"
        };
        let sibling = if cfg!(windows) {
            r"C:\Workshop"
        } else {
            "/workshop"
        };
        assert!(fits(root.as_ref(), beside.as_ref()));
        assert!(fits(root.as_ref(), sibling.as_ref()));
        assert!(!fits(root.as_ref(), root.as_ref()));
        assert!(!fits(root.as_ref(), inside.as_ref()));
        // Windows matches names whatever their case.
        if cfg!(windows) {
            assert!(!fits(root.as_ref(), r"c:\work\backup".as_ref()));
        }
    }

    /// Only the source has it: copied. Both sides agree: left alone.
    #[test]
    fn what_only_the_source_has_is_copied() {
        let source = [item("a.txt", 10, Some(100))];
        let target: [Item; 0] = [];
        let work = plan(&source, &target, false);
        assert_eq!(work.copy, vec!["a.txt".to_owned()]);
        assert!(work.remove.is_empty());

        let target = [item("a.txt", 10, Some(100))];
        let work = plan(&source, &target, false);
        assert!(work.is_empty());
        assert_eq!(work.same, 1);
    }

    /// A newer source copy replaces the target's; an older one is left alone.
    #[test]
    fn the_newer_copy_wins() {
        let source = [item("a.txt", 10, Some(1_000))];
        let target = [item("a.txt", 10, Some(500))];
        assert_eq!(plan(&source, &target, false).copy.len(), 1);

        let source = [item("a.txt", 10, Some(500))];
        let target = [item("a.txt", 10, Some(1_000))];
        assert!(plan(&source, &target, false).copy.is_empty());
    }

    /// A difference in size alone is enough, even with the same time: a copy that was cut short.
    #[test]
    fn a_different_size_is_copied_again() {
        let source = [item("a.txt", 10, Some(500))];
        let target = [item("a.txt", 4, Some(500))];
        assert_eq!(plan(&source, &target, false).copy.len(), 1);
    }

    /// What only the target has stays, unless the job mirrors.
    #[test]
    fn mirroring_is_the_only_thing_removed() {
        let source: [Item; 0] = [];
        let target = [item("old.txt", 10, Some(500))];
        let kept = plan(&source, &target, false);
        assert!(kept.remove.is_empty());
        let mirrored = plan(&source, &target, true);
        assert_eq!(mirrored.remove, vec!["old.txt".to_owned()]);
    }

    /// Names match whatever their case, as Windows matches them, and a folder where the other
    /// side has a file is copied over.
    #[test]
    fn names_match_by_case_and_kind_matters() {
        let source = [item("Photo.JPG", 10, Some(100)), folder("Docs")];
        let target = [item("photo.jpg", 10, Some(100)), item("docs", 3, Some(50))];
        let work = plan(&source, &target, false);
        assert_eq!(work.copy, vec!["Docs".to_owned()]);
        assert_eq!(work.same, 1);
    }

    /// A time difference inside the two seconds FAT and exFAT keep counts as the same file.
    #[test]
    fn the_two_second_step_counts_as_the_same() {
        let source = [item("a.txt", 10, Some(1_001))];
        let target = [item("a.txt", 10, Some(1_000))];
        assert!(plan(&source, &target, false).is_empty());
    }
}
