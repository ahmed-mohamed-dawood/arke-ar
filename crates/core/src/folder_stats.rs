// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! What a folder is made of (#10): how many folders are below it, how deep they nest, how its
//! bytes spread over file sizes, and which file types it holds most of.
//!
//! One walk answers all four questions, so showing the numbers costs one pass over the folder
//! rather than four. Links and junctions are not followed (no double counting, no cycles), a
//! subfolder that can't be read marks the numbers as partial, and the walk stops when the caller
//! cancels it. It runs on a background thread: the caller draws [`Progress`] as it comes.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::entry::EntryKind;
use crate::fs::Fs;

/// Upper bounds of the size buckets, in bytes; the last one holds everything bigger than the one
/// before it.
pub const SIZE_BOUNDS: [u64; 6] = [1 << 10, 1 << 20, 10 << 20, 100 << 20, 1 << 30, u64::MAX];

/// How a split or a walk has gone so far.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    /// Files and folders looked at.
    pub seen: u64,
    /// Bytes counted so far.
    pub bytes: u64,
}

/// One file size bucket: the files that fit in it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SizeBucket {
    /// Files in this bucket.
    pub files: u64,
    /// Their bytes.
    pub bytes: u64,
}

/// How many files of one type a folder holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeCount {
    /// The extension, lowercase and without the dot; empty for files without one.
    pub extension: String,
    /// Files with it.
    pub files: u64,
    /// Their bytes.
    pub bytes: u64,
}

/// What a folder is made of.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FolderStats {
    /// The folder the numbers are about.
    pub root: PathBuf,
    /// Folders below it, at any depth (not counting the folder itself).
    pub folders: u64,
    /// Files below it, at any depth.
    pub files: u64,
    /// Their total size in bytes.
    pub bytes: u64,
    /// Deepest nesting below it: a folder in it is 1, a folder in that one 2, and so on.
    pub max_depth: u32,
    /// A subfolder could not be read, so the numbers are an undercount.
    pub partial: bool,
    /// The files by size, smallest bucket first; one entry per [`SIZE_BOUNDS`].
    pub sizes: Vec<SizeBucket>,
    /// The file types, the most files first (then the most bytes, then the name).
    pub types: Vec<TypeCount>,
}

impl FolderStats {
    /// The types that hold most of the folder's files, at most `n` of them.
    pub fn top_types(&self, n: usize) -> &[TypeCount] {
        &self.types[..self.types.len().min(n)]
    }

    /// Which size bucket a file of `bytes` falls in.
    pub fn bucket_of(bytes: u64) -> usize {
        SIZE_BOUNDS
            .iter()
            .position(|bound| bytes <= *bound)
            .unwrap_or(SIZE_BOUNDS.len() - 1)
    }
}

/// The extension of a file name, lowercase and without the dot; empty when it has none (no dot,
/// or only a leading one as `.gitignore`).
pub fn extension_of(name: &str) -> String {
    match name.rfind('.') {
        Some(at) if at > 0 && at + 1 < name.len() => name[at + 1..].to_lowercase(),
        _ => String::new(),
    }
}

/// Walks `root` and counts what is below it. `on_progress` is told how far it has come after
/// each folder. `Err` only when `root` itself can't be read; setting `cancel` stops the walk and
/// returns `Ok(None)`.
pub fn scan(
    fs: &dyn Fs,
    root: &Path,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(Progress),
) -> io::Result<Option<FolderStats>> {
    crate::fs::debug_assert_not_ui_thread("folder_stats::scan", root);
    let mut stats = FolderStats {
        root: root.to_path_buf(),
        sizes: vec![SizeBucket::default(); SIZE_BOUNDS.len()],
        ..FolderStats::default()
    };
    let mut types: HashMap<String, TypeCount> = HashMap::new();
    let mut progress = Progress::default();
    // Depth-first, one folder at a time: the stack of folders still to walk and how deep each is.
    let mut stack: Vec<(PathBuf, u32)> = vec![(root.to_path_buf(), 0)];
    let mut first = true;
    while let Some((dir, depth)) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let listed = fs.read_dir(&dir);
        let entries = match listed {
            Ok(entries) => entries,
            Err(e) if first => return Err(e),
            Err(_) => {
                stats.partial = true;
                continue;
            }
        };
        for entry in entries {
            let Ok(entry) = entry else {
                stats.partial = true;
                continue;
            };
            match entry.kind {
                EntryKind::Dir => {
                    stats.folders += 1;
                    let below = depth + 1;
                    stats.max_depth = stats.max_depth.max(below);
                    stack.push((dir.join(&*entry.name), below));
                }
                EntryKind::File => {
                    stats.files += 1;
                    stats.bytes += entry.size;
                    let bucket = FolderStats::bucket_of(entry.size);
                    stats.sizes[bucket].files += 1;
                    stats.sizes[bucket].bytes += entry.size;
                    let type_count =
                        types
                            .entry(extension_of(&entry.name))
                            .or_insert_with_key(|extension| TypeCount {
                                extension: extension.clone(),
                                files: 0,
                                bytes: 0,
                            });
                    type_count.files += 1;
                    type_count.bytes += entry.size;
                }
                // Counted where they live, never twice.
                EntryKind::Link { .. } => {}
            }
            progress.seen += 1;
            progress.bytes = stats.bytes;
        }
        on_progress(progress);
        first = false;
    }
    stats.types = types.into_values().collect();
    stats.types.sort_by(|a, b| {
        b.files
            .cmp(&a.files)
            .then(b.bytes.cmp(&a.bytes))
            .then_with(|| a.extension.cmp(&b.extension))
    });
    Ok(Some(stats))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::RealFs;
    use std::fs;

    fn file(dir: &Path, name: &str, bytes: usize) {
        fs::write(dir.join(name), vec![0u8; bytes]).unwrap();
    }

    #[test]
    fn counts_folders_depth_sizes_and_types() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        file(root, "a.txt", 100);
        file(root, "b.txt", 200);
        file(root, "c.JPG", 5000);
        file(root, "noext", 10);
        file(root, ".hidden", 20);
        let sub = root.join("sub");
        let deeper = sub.join("deeper");
        let deepest = deeper.join("deepest");
        fs::create_dir_all(&deepest).unwrap();
        file(&sub, "d.txt", 1_500_000);
        file(&deeper, "e.jpg", 30);
        file(&deepest, "f.bin", 2 << 20);

        let cancel = AtomicBool::new(false);
        let mut seen = 0u64;
        let stats = scan(&RealFs, root, &cancel, &mut |p: Progress| seen = p.seen)
            .unwrap()
            .unwrap();
        assert_eq!(stats.folders, 3);
        assert_eq!(stats.files, 8);
        assert_eq!(stats.max_depth, 3);
        assert_eq!(
            stats.bytes,
            100 + 200 + 5000 + 10 + 20 + 1_500_000 + 30 + (2 << 20)
        );
        assert!(!stats.partial);
        assert_eq!(seen, 11);
        // .txt has the most files; the extension is matched regardless of case.
        assert_eq!(stats.types[0].extension, "txt");
        assert_eq!(stats.types[0].files, 3);
        assert_eq!(stats.types[0].bytes, 100 + 200 + 1_500_000);
        let jpg = stats.types.iter().find(|t| t.extension == "jpg").unwrap();
        assert_eq!(jpg.files, 2);
        assert!(
            stats
                .types
                .iter()
                .any(|t| t.extension.is_empty() && t.files == 2)
        );
        assert_eq!(stats.top_types(1).len(), 1);
        // Buckets: 100 and 200 are under 1 KiB, 5000 under 1 MiB, and so on.
        assert_eq!(stats.sizes[0].files, 5); // 100, 200, 10, 20, 30
        assert_eq!(stats.sizes[1].files, 1); // 5000
        assert_eq!(stats.sizes[2].files, 2); // 1_500_000 and 2 MiB
        assert_eq!(stats.sizes[3].files, 0);
    }

    #[test]
    fn a_missing_folder_is_an_error_and_a_link_is_not_followed() {
        let dir = tempfile::tempdir().unwrap();
        let cancel = AtomicBool::new(false);
        let err = scan(&RealFs, &dir.path().join("nope"), &cancel, &mut |_| {});
        assert!(err.is_err());
        #[cfg(unix)]
        {
            let target = dir.path().join("target");
            fs::create_dir(&target).unwrap();
            file(&target, "x.txt", 10);
            std::os::unix::fs::symlink(&target, dir.path().join("link")).unwrap();
            let stats = scan(&RealFs, dir.path(), &cancel, &mut |_| {})
                .unwrap()
                .unwrap();
            // The link is neither a folder nor a file, and its target is counted once.
            assert_eq!(stats.folders, 1);
            assert_eq!(stats.files, 1);
            assert_eq!(stats.bytes, 10);
        }
    }

    #[test]
    fn cancelling_stops_the_walk() {
        let dir = tempfile::tempdir().unwrap();
        file(dir.path(), "a.txt", 10);
        let cancel = AtomicBool::new(true);
        let stats = scan(&RealFs, dir.path(), &cancel, &mut |_| {}).unwrap();
        assert!(stats.is_none());
    }

    #[test]
    fn extensions_are_lowercase_and_only_the_last_part() {
        assert_eq!(extension_of("Photo.JPG"), "jpg");
        assert_eq!(extension_of("archive.tar.gz"), "gz");
        assert_eq!(extension_of("noext"), "");
        assert_eq!(extension_of(".gitignore"), "");
        assert_eq!(extension_of("trailing."), "");
        assert_eq!(FolderStats::bucket_of(0), 0);
        assert_eq!(FolderStats::bucket_of(1024), 0);
        assert_eq!(FolderStats::bucket_of(1025), 1);
        assert_eq!(FolderStats::bucket_of(u64::MAX), 5);
    }
}
