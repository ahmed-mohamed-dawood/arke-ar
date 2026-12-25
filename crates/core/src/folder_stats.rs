// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Folder structure: how many folders are below one, how deep they go, how the files' sizes are
//! spread, and which extensions they have.
//!
//! One walk through [`Fs`], counted as it goes and read once: nothing is kept per file, so a
//! folder of a million files costs the walk and a few counters. Links and junctions are counted as
//! what they are and never followed (their targets are not below this folder). A folder that can't
//! be read is left out and reported (`partial`), so the numbers say they are a floor.
//!
//! Read on demand, from a background thread: nothing here runs behind the user's back.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::entry::EntryKind;
use crate::fs::Fs;

/// The sizes the buckets end at, in bytes: under 1 KB, under 1 MB, under 1 GB, and the rest.
pub const SIZE_STEPS: [u64; 3] = [1 << 10, 1 << 20, 1 << 30];

/// How many extensions the result names: the most common ones.
pub const EXTENSIONS_SHOWN: usize = 8;

/// What one folder holds, below itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FolderStats {
    /// Folders below the one scanned, at every depth.
    pub folders: u64,
    /// How deep they go: 1 when the folder scanned holds only folders, 0 when it holds none.
    pub deepest: u32,
    /// Files below the one scanned (links included).
    pub files: u64,
    /// The bytes of all of them together.
    pub bytes: u64,
    /// Files in each size bucket: under [`SIZE_STEPS`]`[0]`, under `[1]`, under `[2]`, and the rest.
    pub sizes: [u64; 4],
    /// The extensions with the most files, most files first; a file's own extension in lower case,
    /// without the dot.
    pub extensions: Vec<(String, u64)>,
    /// Files with no extension at all.
    pub without_extension: u64,
    /// A folder couldn't be read, so the numbers are a floor.
    pub partial: bool,
    /// The walk was stopped before the end (`cancel` of [`scan`]).
    pub stopped: bool,
}

impl FolderStats {
    /// The bucket a file of `bytes` falls in: 0 to 3, the index into [`FolderStats::sizes`].
    #[must_use]
    pub fn bucket(bytes: u64) -> usize {
        SIZE_STEPS.iter().filter(|step| bytes >= **step).count()
    }
}

/// Counts what is below `root`; `cancel` stops the walk at the next folder it reads, keeping what
/// it counted so far (`stopped`). Background thread.
#[must_use]
pub fn scan(fs: &dyn Fs, root: &Path, cancel: &AtomicBool) -> FolderStats {
    let mut walk = Walk {
        fs,
        cancel,
        stats: FolderStats::default(),
        seen: HashMap::new(),
    };
    walk.visit(root, 0);
    let Walk {
        mut stats, seen, ..
    } = walk;
    let mut extensions: Vec<(String, u64)> = seen.into_iter().collect();
    // Most files first; the name settles a tie, so the same folder reads the same twice.
    extensions.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    extensions.truncate(EXTENSIONS_SHOWN);
    stats.extensions = extensions;
    stats
}

/// One walk's way down the tree.
struct Walk<'a> {
    fs: &'a dyn Fs,
    cancel: &'a AtomicBool,
    stats: FolderStats,
    /// Files per extension; the ones with none are counted in `without_extension`.
    seen: HashMap<String, u64>,
}

impl Walk<'_> {
    /// Counts `dir`, `depth` below the folder scanned, and everything below it.
    fn visit(&mut self, dir: &Path, depth: u32) {
        if self.cancel.load(Ordering::Relaxed) {
            self.stats.stopped = true;
            return;
        }
        let Ok(listed) = self.fs.read_dir(dir) else {
            // Not seen: the numbers stay a floor, and say so.
            self.stats.partial = true;
            return;
        };
        let mut folders: Vec<PathBuf> = Vec::new();
        for entry in listed {
            let Ok(entry) = entry else {
                self.stats.partial = true;
                continue;
            };
            match entry.kind {
                EntryKind::Dir => folders.push(dir.join(&*entry.name)),
                // A file, or a link to something outside: what it is, not what it points at.
                EntryKind::File | EntryKind::Link { .. } => {
                    self.stats.files += 1;
                    self.stats.bytes += entry.size;
                    self.stats.sizes[FolderStats::bucket(entry.size)] += 1;
                    let extension = extension_of(&entry.name);
                    if extension.is_empty() {
                        self.stats.without_extension += 1;
                    } else {
                        *self.seen.entry(extension).or_insert(0) += 1;
                    }
                }
            }
        }
        for folder in folders {
            if self.stats.stopped {
                return;
            }
            self.stats.folders += 1;
            self.stats.deepest = self.stats.deepest.max(depth + 1);
            self.visit(&folder, depth + 1);
        }
    }
}

/// `name`'s extension in lower case, without the dot; empty for a name without one (`.gitignore`
/// has none, as Windows counts it).
fn extension_of(name: &str) -> String {
    name.rsplit_once('.')
        .filter(|(stem, extension)| !stem.is_empty() && !extension.is_empty())
        .map(|(_, extension)| extension.to_lowercase())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::Entry;
    use crate::fake::FakeFs;

    fn dir(name: &str) -> Entry {
        Entry::new(name, EntryKind::Dir, 0, None, 0)
    }

    fn file(name: &str, size: u64) -> Entry {
        Entry::new(name, EntryKind::File, size, None, 0)
    }

    fn below(path: &str) -> PathBuf {
        Path::new(r"C:\w").join(path)
    }

    fn scanned(fs: &FakeFs) -> FolderStats {
        scan(fs, Path::new(r"C:\w"), &AtomicBool::new(false))
    }

    #[test]
    fn folders_files_and_how_deep_they_go() {
        let fs = FakeFs::new();
        fs.insert_dir(r"C:\w", vec![dir("a"), dir("b"), file("top.txt", 10)]);
        fs.insert_dir(below("a"), vec![dir("in")]);
        fs.insert_dir(below("a/in"), vec![file("deep.md", 20)]);
        fs.insert_dir(below("b"), Vec::new());
        let stats = scanned(&fs);
        assert_eq!(stats.folders, 3);
        assert_eq!(stats.deepest, 2);
        assert_eq!(stats.files, 2);
        assert_eq!(stats.bytes, 30);
        assert!(!stats.partial);
    }

    #[test]
    fn a_folder_with_nothing_in_it_counts_no_depth() {
        let fs = FakeFs::new();
        fs.insert_dir(r"C:\w", Vec::new());
        let stats = scanned(&fs);
        assert_eq!(stats.folders, 0);
        assert_eq!(stats.deepest, 0);
        assert_eq!(stats.files, 0);
        assert_eq!(stats.bytes, 0);
        assert!(stats.extensions.is_empty());
    }

    #[test]
    fn sizes_fall_into_four_buckets() {
        let fs = FakeFs::new();
        fs.insert_dir(
            r"C:\w",
            vec![
                file("tiny.txt", 999),
                file("kilo.bin", 1024),
                file("mega.bin", 5 << 20),
                file("giga.bin", 3 << 30),
            ],
        );
        let stats = scanned(&fs);
        assert_eq!(stats.sizes, [1, 1, 1, 1]);
        assert_eq!(FolderStats::bucket(0), 0);
        assert_eq!(FolderStats::bucket(1023), 0);
        assert_eq!(FolderStats::bucket(1024), 1);
        assert_eq!(FolderStats::bucket(u64::MAX), 3);
    }

    #[test]
    fn the_commonest_extensions_come_first_and_are_one_kind_of_letter() {
        let fs = FakeFs::new();
        fs.insert_dir(
            r"C:\w",
            vec![
                file("a.TXT", 1),
                file("b.txt", 1),
                file("c.md", 1),
                file("d.Md", 1),
                file("e.zip", 1),
                file("README", 1),
                file(".gitignore", 1),
            ],
        );
        let stats = scanned(&fs);
        assert_eq!(
            stats.extensions,
            [
                ("md".to_owned(), 2),
                ("txt".to_owned(), 2),
                ("zip".to_owned(), 1)
            ]
        );
        // `README` and `.gitignore` have no extension, as Windows counts them.
        assert_eq!(stats.without_extension, 2);
        assert_eq!(stats.files, 7);
    }

    #[test]
    fn only_the_commonest_extensions_are_named() {
        let fs = FakeFs::new();
        let entries: Vec<Entry> = (0..EXTENSIONS_SHOWN + 4)
            .map(|ix| file(&format!("f{ix}.e{ix}"), 1))
            .collect();
        fs.insert_dir(r"C:\w", entries);
        let stats = scanned(&fs);
        assert_eq!(stats.extensions.len(), EXTENSIONS_SHOWN);
        assert_eq!(stats.files, (EXTENSIONS_SHOWN + 4) as u64);
    }

    #[test]
    fn a_folder_that_cannot_be_read_makes_the_numbers_a_floor() {
        let fs = FakeFs::new();
        fs.insert_dir(r"C:\w", vec![dir("locked"), file("a.txt", 1)]);
        fs.insert_dir(below("locked"), vec![file("b.txt", 100)]);
        fs.fail(below("locked"), std::io::ErrorKind::PermissionDenied);
        let stats = scanned(&fs);
        assert!(stats.partial);
        assert_eq!(stats.files, 1);
        assert_eq!(stats.bytes, 1);
        assert_eq!(stats.folders, 1);
    }

    #[test]
    fn a_cancelled_walk_stops_and_says_so() {
        let fs = FakeFs::new();
        fs.insert_dir(r"C:\w", vec![dir("a")]);
        fs.insert_dir(below("a"), vec![file("x.txt", 1)]);
        let cancel = AtomicBool::new(true);
        let stats = scan(fs.as_ref(), Path::new(r"C:\w"), &cancel);
        assert!(stats.stopped);
        assert_eq!(stats.files, 0);
    }

    #[test]
    fn a_link_is_counted_but_not_followed() {
        let fs = FakeFs::new();
        fs.insert_dir(
            r"C:\w",
            vec![Entry::new(
                "shortcut.lnk",
                EntryKind::Link { is_dir: true },
                0,
                None,
                0,
            )],
        );
        let stats = scanned(&fs);
        assert_eq!(stats.files, 1);
        assert_eq!(stats.folders, 0);
        assert_eq!(stats.extensions, [("lnk".to_owned(), 1)]);
    }
}
