// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The day-one snapshot: what is on the disks now, so a user sees real numbers on the first day
//! rather than waiting a year for something to happen.
//!
//! Two ways to count, in this order:
//!
//! 1. **The index's own snapshot.** Atheer already reads NTFS's MFT to know a volume's files, and
//!    that read needs administrator rights. The reader lives with the indexer in the program, not
//!    here: this crate defines the [`IndexSource`] seam and takes whatever it returns. When the
//!    program runs without those rights the source returns `None`.
//! 2. **A walk of the folders**, which needs no rights at all. It is slower and it is bounded: the
//!    [`Budget`] caps how many entries it looks at, so a machine with millions of files costs a
//!    few seconds of a background thread rather than a stalled disk.
//!
//! Nothing here invents a number. A count is either what the index said or what the walk counted,
//! and the snapshot says which of the two it was (`from_mft`).

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::SystemTime;

/// How much work a snapshot may do before it stops and reports what it has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    /// The most entries to look at. A machine with more files stops here.
    pub max_entries: u64,
    /// How deep to go below each starting folder.
    pub max_depth: usize,
}

impl Default for Budget {
    fn default() -> Self {
        // Deep enough for a real folder tree, shallow enough to end: a walk of a whole system drive
        // reaches this in seconds, not minutes.
        Self {
            max_entries: 500_000,
            max_depth: 12,
        }
    }
}

/// What the disks hold, as one reading.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Day1Snapshot {
    /// How many files were counted.
    pub files: u64,
    /// How many folders were counted.
    pub dirs: u64,
    /// The oldest modification year seen, if any file had one.
    pub oldest_year: Option<i32>,
    /// The extensions taking the most space, largest first: the name and its bytes.
    pub top_ext: Vec<(String, u64)>,
    /// Whether the numbers came from the index's MFT reading (`true`) or from a walk (`false`).
    pub from_mft: bool,
}

/// Something that can say what the disks hold: the indexer, or [`WalkSource`].
pub trait IndexSource {
    /// One reading, or `None` when this source cannot make one (no administrator rights, an index
    /// that is not ready yet, a platform without one).
    fn snapshot(&self, budget: Budget) -> Option<Day1Snapshot>;
}

/// A reading of a folder tree, without any special rights.
#[derive(Clone, Debug, Default)]
pub struct WalkSource {
    /// Where to start. Each is walked to [`Budget::max_depth`].
    pub roots: Vec<PathBuf>,
}

impl WalkSource {
    /// A walk of `roots`.
    #[must_use]
    pub fn new(roots: Vec<PathBuf>) -> Self {
        Self { roots }
    }
}

impl IndexSource for WalkSource {
    fn snapshot(&self, budget: Budget) -> Option<Day1Snapshot> {
        let mut out = Day1Snapshot {
            from_mft: false,
            ..Day1Snapshot::default()
        };
        let mut bytes_per_ext: HashMap<String, u64> = HashMap::new();
        let mut seen: u64 = 0;
        // A stack rather than recursion: a deep tree is the normal case, and a walk that recursed
        // would end the program on a pathological one.
        let mut stack: Vec<(PathBuf, usize)> =
            self.roots.iter().map(|root| (root.clone(), 0)).collect();
        while let Some((path, depth)) = stack.pop() {
            if seen >= budget.max_entries {
                break;
            }
            let Ok(entries) = std::fs::read_dir(&path) else {
                continue;
            };
            for entry in entries.flatten() {
                if seen >= budget.max_entries {
                    break;
                }
                seen += 1;
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                if meta.is_dir() {
                    out.dirs += 1;
                    if depth < budget.max_depth {
                        stack.push((entry.path(), depth + 1));
                    }
                } else {
                    out.files += 1;
                    let size = meta.len();
                    if let Ok(modified) = meta.modified() {
                        let year = year_of(modified);
                        out.oldest_year = Some(out.oldest_year.map_or(year, |old| old.min(year)));
                    }
                    let name = entry.file_name();
                    let name = name.to_string_lossy();
                    let ext = name
                        .rsplit_once('.')
                        .map(|(_, ext)| ext.to_ascii_lowercase())
                        .filter(|ext| !ext.is_empty() && ext.len() <= 16);
                    if let Some(ext) = ext {
                        *bytes_per_ext.entry(ext).or_insert(0) += size;
                    }
                }
            }
        }
        let mut ranked: Vec<(String, u64)> = bytes_per_ext.into_iter().collect();
        ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        ranked.truncate(10);
        out.top_ext = ranked;
        (out.files > 0 || out.dirs > 0).then_some(out)
    }
}

/// The day-one snapshot: the index's reading when it can make one, the walk's when it cannot.
///
/// A snapshot is never invented: when neither source can count anything this returns `None`, and
/// the screen shows no index card rather than a card of zeroes.
#[must_use]
pub fn day1(
    index: Option<&dyn IndexSource>,
    walk: &WalkSource,
    budget: Budget,
) -> Option<Day1Snapshot> {
    index
        .and_then(|source| source.snapshot(budget))
        .or_else(|| walk.snapshot(budget))
}

/// The year a moment falls in, in UTC.
///
/// The walk uses the file's modification time as the system reports it; the year is worked out here
/// rather than through a calendar crate, because the crate has no dependencies and the count of days
/// since 1970 is all a year needs.
#[must_use]
pub fn year_of(moment: SystemTime) -> i32 {
    let secs = moment
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let days = i64::try_from(secs / 86_400).unwrap_or(i64::MAX);
    let (year, _, _) = civil_from_days(days);
    i32::try_from(year).unwrap_or(i32::MAX)
}

/// Days since 1970-01-01 as a calendar date, by Howard Hinnant's `civil_from_days`.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = u32::try_from(doy - (153 * mp + 2) / 5 + 1).unwrap_or(1);
    let m = u32::try_from(if mp < 10 { mp + 3 } else { mp - 9 }).unwrap_or(1);
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write as _;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "recap-scan-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    #[expect(
        clippy::duration_suboptimal_units,
        reason = "`from_days` is not stable in this toolchain"
    )]
    fn a_year_is_worked_out_from_the_clock() {
        assert_eq!(year_of(SystemTime::UNIX_EPOCH), 1970);
        assert_eq!(
            year_of(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(20_454 * 86_400)),
            2026
        );
    }

    #[test]
    fn a_walk_counts_what_is_there() {
        let dir = scratch("walk");
        fs::create_dir_all(dir.join("one/two")).unwrap();
        for (name, size) in [("a.mp4", 400_u64), ("b.mp4", 200), ("c.pdf", 100)] {
            let mut file = fs::File::create(dir.join(name)).unwrap();
            file.write_all(&vec![0; usize::try_from(size).unwrap()])
                .unwrap();
        }
        let walk = WalkSource::new(vec![dir.clone()]);
        let snapshot = walk.snapshot(Budget::default()).unwrap();
        assert_eq!(snapshot.files, 3);
        assert_eq!(snapshot.dirs, 2);
        assert!(!snapshot.from_mft);
        assert_eq!(snapshot.top_ext[0], ("mp4".to_owned(), 600));
        assert_eq!(snapshot.top_ext[1], ("pdf".to_owned(), 100));
        assert!(snapshot.oldest_year.is_some());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_walk_stops_at_its_budget() {
        let dir = scratch("budget");
        for ix in 0..50 {
            fs::File::create(dir.join(format!("f{ix}.txt"))).unwrap();
        }
        let walk = WalkSource::new(vec![dir.clone()]);
        let snapshot = walk
            .snapshot(Budget {
                max_entries: 10,
                max_depth: 1,
            })
            .unwrap();
        assert_eq!(snapshot.files, 10);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_empty_folder_makes_no_snapshot() {
        let dir = scratch("empty");
        let walk = WalkSource::new(vec![dir.clone()]);
        assert!(walk.snapshot(Budget::default()).is_none());
        fs::remove_dir_all(&dir).unwrap();
    }

    struct Refuses;

    impl IndexSource for Refuses {
        fn snapshot(&self, _: Budget) -> Option<Day1Snapshot> {
            None
        }
    }

    struct Says {
        files: u64,
    }

    impl IndexSource for Says {
        fn snapshot(&self, _: Budget) -> Option<Day1Snapshot> {
            Some(Day1Snapshot {
                files: self.files,
                dirs: 1,
                oldest_year: Some(1999),
                top_ext: Vec::new(),
                from_mft: true,
            })
        }
    }

    #[test]
    fn the_index_is_used_when_it_answers_and_the_walk_when_it_does_not() {
        let dir = scratch("fallback");
        fs::File::create(dir.join("a.txt")).unwrap();
        let walk = WalkSource::new(vec![dir.clone()]);
        let budget = Budget::default();

        let from_index = day1(Some(&Says { files: 4_000 }), &walk, budget).unwrap();
        assert!(from_index.from_mft);
        assert_eq!(from_index.files, 4_000);

        // No administrator rights: the index cannot answer, so the walk does, and it says so.
        let from_walk = day1(Some(&Refuses), &walk, budget).unwrap();
        assert!(!from_walk.from_mft);
        assert_eq!(from_walk.files, 1);

        // Nothing at all to count: no snapshot rather than a made-up one.
        let empty = WalkSource::new(vec![dir.join("missing")]);
        assert!(day1(Some(&Refuses), &empty, budget).is_none());
        fs::remove_dir_all(&dir).unwrap();
    }
}
