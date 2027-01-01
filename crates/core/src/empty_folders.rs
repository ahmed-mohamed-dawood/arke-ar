// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Empty folders below one: the folders that hold nothing at all, and the ones that hold nothing
//! but folders that are going too ("empty once those are gone").
//!
//! The walk goes through [`Fs`], so a server or an archive reads as the disk does, and each folder
//! is read once. Links and junctions count as content and are never followed: what is behind one
//! isn't what the user is deleting. A folder that can't be read is left alone and reported
//! (`partial`), because one whose contents weren't seen isn't known to be empty.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::entry::EntryKind;
use crate::fs::Fs;

/// One folder [`scan`] found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmptyFolder {
    /// The folder.
    pub path: PathBuf,
    /// How far below the folder scanned it is: 1 for a folder in it.
    pub depth: u32,
    /// Whether it holds nothing at all, rather than only folders that are going too.
    pub empty_now: bool,
}

/// What [`scan`] found below a folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EmptyFolders {
    /// The folders found, deepest first, so that deleting them in that order never meets one that
    /// is already gone with a parent.
    pub folders: Vec<EmptyFolder>,
    /// A folder couldn't be read, so an empty folder in it may be missing from the list.
    pub partial: bool,
    /// The scan was stopped before the end (`cancel` of [`scan`]).
    pub stopped: bool,
}

impl EmptyFolders {
    /// How many folders were found.
    #[must_use]
    pub fn len(&self) -> usize {
        self.folders.len()
    }

    /// Whether nothing was found.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.folders.is_empty()
    }

    /// How many are empty only because the folders inside them go too.
    #[must_use]
    pub fn nested(&self) -> usize {
        self.folders
            .iter()
            .filter(|folder| !folder.empty_now)
            .count()
    }

    /// The paths to delete, in the list's order ([`Self::folders`], deepest first).
    #[must_use]
    pub fn paths(&self) -> Vec<PathBuf> {
        self.folders
            .iter()
            .map(|folder| folder.path.clone())
            .collect()
    }
}

/// Scans below `root` for empty folders; `cancel` stops it at the next folder it reads, keeping
/// what it found so far (`stopped`). Background thread: it reads every folder below `root`.
#[must_use]
pub fn scan(fs: &dyn Fs, root: &Path, cancel: &AtomicBool) -> EmptyFolders {
    let mut walk = Walk {
        fs,
        cancel,
        found: Vec::new(),
        partial: false,
        stopped: false,
    };
    walk.visit(root, 0);
    let mut found = walk.found;
    // Deepest first between the chains of folders too: inside one chain the walk already ends
    // with the innermost folder, and this makes the whole list deletable in order.
    found.sort_by_key(|folder| std::cmp::Reverse(folder.depth));
    EmptyFolders {
        folders: found,
        partial: walk.partial,
        stopped: walk.stopped,
    }
}

/// One scan's way down the tree.
struct Walk<'a> {
    fs: &'a dyn Fs,
    cancel: &'a AtomicBool,
    found: Vec<EmptyFolder>,
    partial: bool,
    stopped: bool,
}

impl Walk<'_> {
    /// Whether `dir`, `depth` below the folder scanned, is empty once the folders found in it are
    /// gone: `Some(empty_now)`, where `empty_now` says whether it holds nothing at all. `None`
    /// when it keeps something, or when it couldn't be read (then `partial` is set).
    fn visit(&mut self, dir: &Path, depth: u32) -> Option<bool> {
        if self.cancel.load(Ordering::Relaxed) {
            self.stopped = true;
            return None;
        }
        let Ok(listed) = self.fs.read_dir(dir) else {
            // Not seen, so not known to be empty: left out of the list, and said so.
            self.partial = true;
            return None;
        };
        let mut any = false;
        let mut keeps_something = false;
        let mut folders = Vec::new();
        for entry in listed {
            any = true;
            let Ok(entry) = entry else {
                // One item that couldn't be read: the folder may hold anything.
                self.partial = true;
                keeps_something = true;
                continue;
            };
            match entry.kind {
                EntryKind::Dir => folders.push(entry.name.to_string()),
                // A file, or a link to something: what is behind it isn't ours to count, and the
                // folder keeps it either way.
                EntryKind::File | EntryKind::Link { .. } => keeps_something = true,
            }
        }
        for name in folders {
            let path = dir.join(name);
            match self.visit(&path, depth + 1) {
                Some(child_empty_now) => self.found.push(EmptyFolder {
                    path,
                    depth: depth + 1,
                    empty_now: child_empty_now,
                }),
                None => keeps_something = true,
            }
        }
        if keeps_something {
            return None;
        }
        // The folder scanned itself is never one of the results: only what is below it is.
        Some(!any)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::Entry;
    use crate::fake::FakeFs;

    fn dir(name: &str) -> Entry {
        Entry::new(name, EntryKind::Dir, 0, None, 0)
    }

    fn file(name: &str) -> Entry {
        Entry::new(name, EntryKind::File, 1, None, 0)
    }

    fn link(name: &str) -> Entry {
        Entry::new(name, EntryKind::Link { is_dir: true }, 0, None, 0)
    }

    /// A path below the folder the tests scan, built as the scan builds one.
    fn below(path: &str) -> PathBuf {
        Path::new(r"C:\w").join(path)
    }

    fn scan_all(fs: &FakeFs) -> EmptyFolders {
        scan(fs, Path::new(r"C:\w"), &AtomicBool::new(false))
    }

    fn listed(found: &EmptyFolders) -> Vec<(String, bool)> {
        found
            .folders
            .iter()
            .map(|folder| (folder.path.display().to_string(), folder.empty_now))
            .collect()
    }

    #[test]
    fn a_folder_with_nothing_in_it_is_found() {
        let fs = FakeFs::new();
        fs.insert_dir(r"C:\w", vec![dir("empty"), file("a.txt")]);
        fs.insert_dir(below("empty"), Vec::new());
        let found = scan_all(&fs);
        assert_eq!(
            listed(&found),
            [(below("empty").display().to_string(), true)]
        );
        assert!(!found.partial);
        assert!(!found.stopped);
    }

    #[test]
    fn a_folder_of_empty_folders_is_empty_once_they_go() {
        let fs = FakeFs::new();
        fs.insert_dir(r"C:\w", vec![dir("a")]);
        fs.insert_dir(below("a"), vec![dir("b")]);
        fs.insert_dir(below("a/b"), vec![dir("c")]);
        fs.insert_dir(below("a/b/c"), Vec::new());
        let found = scan_all(&fs);
        assert_eq!(
            listed(&found),
            [
                (below("a/b/c").display().to_string(), true),
                (below("a/b").display().to_string(), false),
                (below("a").display().to_string(), false),
            ]
        );
        assert_eq!(found.len(), 3);
        assert_eq!(found.nested(), 2);
        // Deepest first: each one can go without meeting its parent's removal.
        assert_eq!(found.paths(), [below("a/b/c"), below("a/b"), below("a")]);
    }

    #[test]
    fn a_folder_holding_a_file_stays_and_so_does_what_holds_it() {
        let fs = FakeFs::new();
        fs.insert_dir(r"C:\w", vec![dir("a")]);
        fs.insert_dir(below("a"), vec![dir("empty"), file("keep.txt")]);
        fs.insert_dir(below("a/empty"), Vec::new());
        let found = scan_all(&fs);
        assert_eq!(
            listed(&found),
            [(below("a/empty").display().to_string(), true)]
        );
    }

    #[test]
    fn a_link_is_something_the_folder_keeps() {
        let fs = FakeFs::new();
        fs.insert_dir(r"C:\w", vec![dir("a")]);
        fs.insert_dir(below("a"), vec![link("to-somewhere")]);
        let found = scan_all(&fs);
        assert!(found.is_empty(), "{:?}", found.folders);
    }

    #[test]
    fn a_folder_that_cannot_be_read_is_left_alone_and_said_so() {
        let fs = FakeFs::new();
        fs.insert_dir(r"C:\w", vec![dir("locked"), dir("empty")]);
        fs.insert_dir(below("locked"), Vec::new());
        fs.insert_dir(below("empty"), Vec::new());
        fs.fail(below("locked"), std::io::ErrorKind::PermissionDenied);
        let found = scan_all(&fs);
        assert_eq!(
            listed(&found),
            [(below("empty").display().to_string(), true)]
        );
        assert!(found.partial);
    }

    #[test]
    fn the_folder_scanned_is_not_one_of_the_results() {
        let fs = FakeFs::new();
        fs.insert_dir(r"C:\w", Vec::new());
        let found = scan_all(&fs);
        assert!(found.is_empty());
        assert_eq!(found.len(), 0);
    }

    #[test]
    fn a_cancelled_scan_stops_and_says_so() {
        let fs = FakeFs::new();
        fs.insert_dir(r"C:\w", vec![dir("a"), dir("b")]);
        fs.insert_dir(below("a"), Vec::new());
        fs.insert_dir(below("b"), Vec::new());
        let cancel = AtomicBool::new(true);
        let found = scan(fs.as_ref(), Path::new(r"C:\w"), &cancel);
        assert!(found.stopped);
        assert!(found.is_empty());
    }

    #[test]
    fn every_folder_is_read_once() {
        let fs = FakeFs::new();
        fs.insert_dir(r"C:\w", vec![dir("a"), dir("b")]);
        fs.insert_dir(below("a"), vec![dir("in")]);
        fs.insert_dir(below("a/in"), Vec::new());
        fs.insert_dir(below("b"), Vec::new());
        let _ = scan_all(&fs);
        for folder in [
            PathBuf::from(r"C:\w"),
            below("a"),
            below("a/in"),
            below("b"),
        ] {
            assert_eq!(fs.listings_of(&folder), 1, "{}", folder.display());
        }
    }
}
