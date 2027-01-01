// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! A folder that may only grow so big, and the warning when it does (addition 12).
//!
//! The limit is a number of bytes on a folder, set by the user. Watching it costs nothing: the
//! app already knows the size of a folder it has counted, from its own index, so a limit is a
//! comparison against a number that is already there — never a walk of the tree on a timer. That
//! is the whole rule this module keeps: a size comes in from outside (the index, a count the page
//! did), and the answer is whether it is over, and whether it has just gone over.
//!
//! The warning is about the crossing, not about the state: a folder that is over its limit is
//! over it on every measurement, and a warning each time would be noise nobody reads. So a size is
//! compared with the size before it, and only the change from under to over is a crossing. A
//! folder that was already over when the app started says nothing until it is under again and
//! passes once more.
//!
//! Nothing here reads a disk or a clock: the sizes are given, so the rules are tested.

use std::path::{Path, PathBuf};

/// A folder's own limit: how many bytes it may hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Limit {
    /// The folder the limit is on.
    pub folder: PathBuf,
    /// The most bytes it may hold.
    pub bytes: u64,
}

/// Where a folder stands against its limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// Under it, with this many bytes to spare.
    Under {
        /// The room left under the limit, in bytes.
        left: u64,
    },
    /// Over it, by this many bytes.
    Over {
        /// How far over the limit it stands, in bytes.
        by: u64,
    },
}

impl Standing {
    /// Whether it is over.
    #[must_use]
    pub const fn is_over(self) -> bool {
        matches!(self, Self::Over { .. })
    }
}

/// Where a folder of `size` bytes stands against `limit`.
#[must_use]
pub const fn standing(limit: &Limit, size: u64) -> Standing {
    // Exactly at the limit is not over it: the limit is the most it may hold.
    if size <= limit.bytes {
        Standing::Under {
            left: limit.bytes - size,
        }
    } else {
        Standing::Over {
            by: size - limit.bytes,
        }
    }
}

/// The limit that covers `path`: the deepest one on it or above it. A limit on a folder inside
/// another limit's folder is the one that decides, as a subfolder's own budget would.
#[must_use]
pub fn covers<'a>(limits: &'a [Limit], path: &Path) -> Option<&'a Limit> {
    // Read as text with `\\`, so a Windows path is read the same on a system whose own paths
    // are not written that way.
    let path = shown(path);
    let covers = |limit: &Limit| {
        let folder = shown(&limit.folder);
        path == folder || path.starts_with(&format!("{folder}\\"))
    };
    limits
        .iter()
        .filter(|limit| covers(limit))
        .max_by_key(|limit| shown(&limit.folder).matches('\\').count())
}

/// A path as text, with `/` written as `\\` and a trailing separator taken off.
fn shown(path: &Path) -> String {
    path.to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_owned()
}

/// The folders that have just gone over their limit: `before` is the size each had when it was
/// last looked at, `now` the size it has now. A folder with no earlier size is not a crossing
/// (nothing is known to have changed), and one that is still over says nothing (it was said
/// already). A folder whose size can't be known now is left out: nothing is reported about a
/// number that isn't there.
#[must_use]
pub fn crossings(
    limits: &[Limit],
    before: impl Fn(&Path) -> Option<u64>,
    now: impl Fn(&Path) -> Option<u64>,
) -> Vec<(PathBuf, Standing)> {
    let mut over = Vec::new();
    for limit in limits {
        let Some(size) = now(&limit.folder) else {
            continue;
        };
        let now_standing = standing(limit, size);
        if !now_standing.is_over() {
            continue;
        }
        // The crossing is what is said: it was under (or as big as the limit) before.
        let was = before(&limit.folder).map(|size| standing(limit, size));
        if matches!(was, Some(was) if !was.is_over()) {
            over.push((limit.folder.clone(), now_standing));
        }
    }
    over
}

/// The bytes a size in a text like `5gb` or `700 mb` means, as the limit is typed in the settings.
/// The units are the ones sizes are written in everywhere else in Atheer (`kb`, `mb`, `gb`, `tb`),
/// and a number with no unit is bytes. `None` for something that isn't a size.
#[must_use]
pub fn parse_size(text: &str) -> Option<u64> {
    let text = text.trim().to_lowercase();
    let (number, unit) = match text.find(|c: char| !c.is_ascii_digit() && c != '.') {
        Some(at) => text.split_at(at),
        None => (text.as_str(), ""),
    };
    let value: f64 = number.trim().parse().ok()?;
    if value < 0.0 || !value.is_finite() {
        return None;
    }
    let scale: u64 = match unit.trim() {
        "" | "b" => 1,
        "k" | "kb" => 1024,
        "m" | "mb" => 1024 * 1024,
        "g" | "gb" => 1024 * 1024 * 1024,
        "t" | "tb" => 1024 * 1024 * 1024 * 1024,
        _ => return None,
    };
    let bytes = value * scale as f64;
    (bytes <= u64::MAX as f64).then(|| bytes.round() as u64)
}

#[cfg(test)]
mod tests {
    use super::{Limit, Standing, covers, crossings, parse_size, standing};
    use std::path::{Path, PathBuf};

    fn limit(folder: &str, bytes: u64) -> Limit {
        Limit {
            folder: PathBuf::from(folder),
            bytes,
        }
    }

    /// A folder exactly at its limit is not over it, and one over says by how much.
    #[test]
    fn the_limit_is_the_most_it_may_hold() {
        let max = limit(r"C:\video", 1000);
        assert_eq!(standing(&max, 999), Standing::Under { left: 1 });
        assert_eq!(standing(&max, 1000), Standing::Under { left: 0 });
        assert_eq!(standing(&max, 1001), Standing::Over { by: 1 });
        assert!(!standing(&max, 1000).is_over());
        assert!(standing(&max, 1001).is_over());
    }

    /// The deepest limit above a path is the one that decides.
    #[test]
    fn the_deepest_limit_covers() {
        let limits = [limit(r"C:\video", 1000), limit(r"C:\video\raw", 500)];
        assert_eq!(
            covers(&limits, Path::new(r"C:\video\raw\a.mov")).map(|l| l.bytes),
            Some(500)
        );
        assert_eq!(
            covers(&limits, Path::new(r"C:\video\b.mov")).map(|l| l.bytes),
            Some(1000)
        );
        assert_eq!(covers(&limits, Path::new(r"C:\music\a.mp3")), None);
    }

    /// The warning is the crossing: a folder that was already over says nothing, and one that is
    /// still under says nothing either.
    #[test]
    fn only_the_crossing_is_said() {
        let limits = [limit(r"C:\video", 1000)];
        let sizes = |now: Option<u64>, was: Option<u64>| crossings(&limits, |_| was, |_| now);
        assert_eq!(
            sizes(Some(1200), Some(900)),
            vec![(PathBuf::from(r"C:\video"), Standing::Over { by: 200 })]
        );
        // Already over before: said once, when it happened.
        assert!(sizes(Some(1300), Some(1200)).is_empty());
        // Still under.
        assert!(sizes(Some(900), Some(800)).is_empty());
        // Nothing known now, or nothing known before: no warning.
        assert!(sizes(None, Some(900)).is_empty());
        assert!(sizes(Some(1200), None).is_empty());
    }

    /// The sizes the settings take: units, spaces, and a number that isn't one.
    #[test]
    fn sizes_are_read_as_written() {
        assert_eq!(parse_size("5gb"), Some(5 * 1024 * 1024 * 1024));
        assert_eq!(parse_size("700 mb"), Some(700 * 1024 * 1024));
        assert_eq!(
            parse_size("1.5g"),
            Some(1024 * 1024 * 1024 + 512 * 1024 * 1024)
        );
        assert_eq!(parse_size("1024"), Some(1024));
        assert_eq!(parse_size("1kb"), Some(1024));
        assert_eq!(parse_size(""), None);
        assert_eq!(parse_size("gb"), None);
        assert_eq!(parse_size("5xb"), None);
        assert_eq!(parse_size("-5gb"), None);
    }
}
