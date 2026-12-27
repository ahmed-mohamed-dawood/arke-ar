// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Duplicate files below one or more folders: files whose content is the same, byte for byte.
//!
//! Two files of different sizes can't hold the same bytes, so the walk sorts the files by size and
//! only a size that holds more than one file is read. Each of those is compared by its first
//! [`HEAD`] bytes before the whole of it is read, which leaves the files that only look alike (a
//! folder of similar photos, copies that differ in their first bytes) unread.
//!
//! Everything goes through [`Fs`], so a server or an archive reads as the disk does. Links and
//! junctions are not followed (what is behind one isn't a second copy here), empty files are left
//! out (every empty file is like every other), and a cloud placeholder is never read, because
//! reading one downloads it: it is counted in [`Duplicates::cloud_files`] instead.
//!
//! The walk and the reading run on the caller's background thread; `cancel` stops either at the
//! next file, and `progress` is what a progress bar reads while they run.

use std::collections::HashMap;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::time::SystemTime;

use sha2::{Digest as _, Sha256};

use crate::entry::EntryKind;
use crate::fs::Fs;

/// How much of a file is compared before the whole of it is read.
pub const HEAD: u64 = 64 * 1024;

/// How much is read from a file at a time.
const PIECE: usize = 256 * 1024;

/// Which part of a scan is running ([`Progress::phase`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Reading the folders, counting the files.
    Listing,
    /// Reading the files that share a size, to compare them.
    Comparing,
    /// The scan is over.
    Done,
}

impl Phase {
    const fn as_byte(self) -> u8 {
        match self {
            Self::Listing => 0,
            Self::Comparing => 1,
            Self::Done => 2,
        }
    }

    const fn of_byte(byte: u8) -> Self {
        match byte {
            1 => Self::Comparing,
            2 => Self::Done,
            _ => Self::Listing,
        }
    }
}

/// How far a scan got, for the bar that draws it while the scan runs on another thread.
#[derive(Debug, Default)]
pub struct Progress {
    /// Which part of the work is running.
    phase: AtomicU8,
    /// Files the walk has found so far.
    files: AtomicU64,
    /// Files the reading pass has to read, known once the walk is over.
    files_to_read: AtomicU64,
    /// Files the reading pass has finished.
    files_read: AtomicU64,
    /// Bytes to read in all, known once the walk is over.
    bytes_to_read: AtomicU64,
    /// Bytes read so far.
    bytes_read: AtomicU64,
}

impl Progress {
    /// Which part of the work is running.
    pub fn phase(&self) -> Phase {
        Phase::of_byte(self.phase.load(Ordering::Relaxed))
    }

    /// Files the walk has found so far.
    pub fn files(&self) -> u64 {
        self.files.load(Ordering::Relaxed)
    }

    /// Files the reading pass has to read; 0 while the walk is still counting.
    pub fn files_to_read(&self) -> u64 {
        self.files_to_read.load(Ordering::Relaxed)
    }

    /// Files the reading pass has finished.
    pub fn files_read(&self) -> u64 {
        self.files_read.load(Ordering::Relaxed)
    }

    /// Bytes to read in all; 0 while the walk is still counting.
    pub fn bytes_to_read(&self) -> u64 {
        self.bytes_to_read.load(Ordering::Relaxed)
    }

    /// Bytes read so far.
    pub fn bytes_read(&self) -> u64 {
        self.bytes_read.load(Ordering::Relaxed)
    }

    /// How far the reading got, 0 to 1; `None` while the walk runs, or before anything is read.
    pub fn fraction(&self) -> Option<f32> {
        if self.phase() != Phase::Comparing {
            return None;
        }
        let total = self.bytes_to_read();
        let done = self.bytes_read().min(total);
        (total > 0 && done > 0).then(|| done as f32 / total as f32)
    }

    /// The walk found one more file.
    fn listed(&self) {
        self.files.fetch_add(1, Ordering::Relaxed);
    }

    /// The walk is over: `files` are to be read, `bytes` in all.
    fn start_reading(&self, files: u64, bytes: u64) {
        self.files_to_read.store(files, Ordering::Relaxed);
        self.bytes_to_read.store(bytes, Ordering::Relaxed);
        self.phase
            .store(Phase::Comparing.as_byte(), Ordering::Relaxed);
    }

    /// One more file was read for its digest.
    fn read_one(&self) {
        self.files_read.fetch_add(1, Ordering::Relaxed);
    }

    /// `bytes` were read.
    fn read(&self, bytes: u64) {
        self.bytes_read.fetch_add(bytes, Ordering::Relaxed);
    }

    /// The scan is over.
    fn finished(&self) {
        self.phase.store(Phase::Done.as_byte(), Ordering::Relaxed);
    }
}

/// One file that has a twin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Duplicate {
    /// The file.
    pub path: PathBuf,
    /// Its size in bytes (the size every file of its group has).
    pub size: u64,
    /// Its last write time; `None` if unknown.
    pub modified: Option<SystemTime>,
}

/// Files whose content is the same.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    /// The size of every file in it.
    pub size: u64,
    /// The SHA-256 of their content.
    pub digest: [u8; 32],
    /// The files, by path.
    pub files: Vec<Duplicate>,
}

impl Group {
    /// How many files are in it.
    pub fn len(&self) -> usize {
        self.files.len()
    }

    /// Whether it holds no file (it never does: a group is two files or more).
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// The bytes keeping one of them gets back.
    pub fn wasted(&self) -> u64 {
        self.size
            .saturating_mul(self.files.len().saturating_sub(1) as u64)
    }

    /// The first file's path, for an order that doesn't change between runs.
    fn first_path(&self) -> &Path {
        self.files
            .first()
            .map_or_else(|| Path::new(""), |file| file.path.as_path())
    }
}

/// What a scan found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Duplicates {
    /// The groups, the ones giving back the most space first.
    pub groups: Vec<Group>,
    /// Files the walk found.
    pub files: u64,
    /// Files left out because their content is in the cloud: reading one downloads it.
    pub cloud_files: u64,
    /// A folder or a file couldn't be read, so a copy may be missing from the list.
    pub partial: bool,
    /// The scan was stopped before the end (`cancel` of [`scan`]).
    pub stopped: bool,
}

impl Duplicates {
    /// How many groups were found.
    pub fn len(&self) -> usize {
        self.groups.len()
    }

    /// Whether nothing was found.
    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }

    /// How many files the groups hold.
    pub fn files_in_groups(&self) -> u64 {
        self.groups.iter().map(|group| group.len() as u64).sum()
    }

    /// The bytes keeping one file of each group gets back.
    pub fn wasted(&self) -> u64 {
        self.groups.iter().map(Group::wasted).sum()
    }
}

/// Scans `roots` for files whose content is the same. `cancel` stops the scan at the next folder or
/// file it reads, keeping what it found so far (`stopped`); `progress` is what a bar reads while it
/// runs. Background thread: it reads every folder below `roots` and every file that could have a
/// twin.
pub fn scan(
    fs: &dyn Fs,
    roots: &[PathBuf],
    cancel: &AtomicBool,
    progress: &Progress,
) -> Duplicates {
    let mut found = Duplicates::default();
    let mut by_size: HashMap<u64, Vec<Duplicate>> = HashMap::new();
    if !list(
        fs,
        &distinct_roots(roots),
        cancel,
        progress,
        &mut found,
        &mut by_size,
    ) {
        return found;
    }
    compare(fs, cancel, progress, &mut found, by_size);
    progress.finished();
    found
}

/// Reads every folder below `roots`, filling `by_size` with the files. `false` when the scan was
/// stopped.
fn list(
    fs: &dyn Fs,
    roots: &[PathBuf],
    cancel: &AtomicBool,
    progress: &Progress,
    found: &mut Duplicates,
    by_size: &mut HashMap<u64, Vec<Duplicate>>,
) -> bool {
    let mut folders: Vec<PathBuf> = roots.iter().rev().cloned().collect();
    while let Some(folder) = folders.pop() {
        if cancel.load(Ordering::Relaxed) {
            found.stopped = true;
            return false;
        }
        let Ok(listing) = fs.read_dir(&folder) else {
            // One folder that can't be read isn't the end: a copy inside it may be missing.
            found.partial = true;
            continue;
        };
        for entry in listing {
            let Ok(entry) = entry else {
                found.partial = true;
                continue;
            };
            match entry.kind {
                EntryKind::Dir => folders.push(folder.join(entry.name.as_ref())),
                // Never followed: what is behind a link isn't a second copy here.
                EntryKind::Link { .. } => {}
                EntryKind::File => {
                    // Every empty file is like every other, and none of them is worth showing.
                    if entry.size == 0 {
                        continue;
                    }
                    // Reading a cloud placeholder downloads it: left out, and said so.
                    if entry.is_cloud_placeholder() {
                        found.cloud_files += 1;
                        continue;
                    }
                    found.files += 1;
                    progress.listed();
                    by_size.entry(entry.size).or_default().push(Duplicate {
                        path: folder.join(entry.name.as_ref()),
                        size: entry.size,
                        modified: entry.modified,
                    });
                }
            }
        }
    }
    true
}

/// Reads the files a size holds more than one of, and keeps the groups whose content matches.
fn compare(
    fs: &dyn Fs,
    cancel: &AtomicBool,
    progress: &Progress,
    found: &mut Duplicates,
    by_size: HashMap<u64, Vec<Duplicate>>,
) {
    let mut candidates: Vec<Vec<Duplicate>> = by_size
        .into_values()
        .filter(|same| same.len() > 1)
        .collect();
    if candidates.is_empty() {
        return;
    }
    // The largest sizes first: a group of big files is worth more to the user than a pair of small
    // ones, and it is found before the bar is halfway through.
    candidates.sort_by(|a, b| b[0].size.cmp(&a[0].size));
    let heads: u64 = candidates
        .iter()
        .flatten()
        .map(|file| file.size.min(HEAD))
        .sum();
    let whole: u64 = candidates
        .iter()
        .flatten()
        .map(|file| file.size.saturating_sub(HEAD))
        .sum();
    let count: u64 = candidates.iter().map(|same| same.len() as u64).sum();
    progress.start_reading(count, heads + whole);
    let mut by_head: HashMap<(u64, [u8; 32]), Vec<Duplicate>> = HashMap::new();
    for same in candidates {
        for file in same {
            match digest(fs, &file.path, Some(HEAD), cancel, progress) {
                Reading::Hashed(head) => by_head.entry((file.size, head)).or_default().push(file),
                Reading::Failed => found.partial = true,
                Reading::Stopped => {
                    found.stopped = true;
                    return;
                }
            }
        }
    }
    let mut by_content: HashMap<(u64, [u8; 32]), Vec<Duplicate>> = HashMap::new();
    for ((size, head), files) in by_head {
        if files.len() < 2 {
            continue;
        }
        // A file no longer than the head was read whole already.
        if size <= HEAD {
            by_content.insert((size, head), files);
            continue;
        }
        for file in files {
            match digest(fs, &file.path, None, cancel, progress) {
                Reading::Hashed(content) => {
                    by_content.entry((size, content)).or_default().push(file);
                }
                Reading::Failed => found.partial = true,
                Reading::Stopped => {
                    found.stopped = true;
                    return;
                }
            }
        }
    }
    found.groups = by_content
        .into_iter()
        .filter(|(_, files)| files.len() > 1)
        .map(|((size, digest), mut files)| {
            files.sort_by(|a, b| a.path.cmp(&b.path));
            Group {
                size,
                digest,
                files,
            }
        })
        .collect();
    // What gives the most space back first, so the top of the list is worth acting on.
    found.groups.sort_by(|a, b| {
        b.wasted()
            .cmp(&a.wasted())
            .then_with(|| b.size.cmp(&a.size))
            .then_with(|| a.first_path().cmp(b.first_path()))
    });
}

/// What reading a file for its digest came to.
enum Reading {
    /// Its SHA-256, over the whole of it or over its first bytes.
    Hashed([u8; 32]),
    /// It couldn't be read.
    Failed,
    /// The scan was stopped.
    Stopped,
}

/// The SHA-256 of the first `limit` bytes of `path`, or of the whole file when it is shorter. What
/// was read is counted in `progress`.
fn digest(
    fs: &dyn Fs,
    path: &Path,
    limit: Option<u64>,
    cancel: &AtomicBool,
    progress: &Progress,
) -> Reading {
    let Ok(mut file) = fs.open_sequential(path) else {
        return Reading::Failed;
    };
    let mut hasher = Sha256::new();
    let mut piece = vec![0u8; PIECE];
    let mut left = limit.unwrap_or(u64::MAX);
    while left > 0 {
        if cancel.load(Ordering::Relaxed) {
            return Reading::Stopped;
        }
        let want = piece.len().min(usize::try_from(left).unwrap_or(usize::MAX));
        let read = match file.read(&mut piece[..want]) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return Reading::Failed,
        };
        hasher.update(&piece[..read]);
        progress.read(read as u64);
        left -= read as u64;
    }
    progress.read_one();
    let digest: [u8; 32] = hasher.finalize().into();
    Reading::Hashed(digest)
}

/// `roots` without the ones inside another, so a folder is read once when it is given twice.
fn distinct_roots(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut kept: Vec<PathBuf> = Vec::new();
    for root in roots {
        let root = crate::site::canonical(root.clone());
        if kept.iter().any(|kept| root.starts_with(kept)) {
            continue;
        }
        kept.retain(|kept| !kept.starts_with(&root));
        kept.push(root);
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeFs;
    use std::sync::Arc;

    /// A folder holding `files`, each a name and its content.
    fn folder(files: &[(&str, &[u8])]) -> (Arc<FakeFs>, PathBuf) {
        let fs = FakeFs::new();
        let root = PathBuf::from("/scan");
        fs.insert_dir(&root, Vec::new());
        for (name, content) in files {
            fs.add_file(&root, name, content.len() as u64);
            fs.set_content(root.join(name), content.to_vec());
        }
        (fs, root)
    }

    /// Scans `roots` of `fs` to the end.
    fn scan_of(fs: &FakeFs, roots: &[PathBuf]) -> Duplicates {
        scan(fs, roots, &AtomicBool::new(false), &Progress::default())
    }

    /// Two files holding the same bytes are one group, and the third is left alone.
    #[test]
    fn the_same_content_is_a_group() {
        let (fs, root) = folder(&[("a.txt", b"same"), ("b.txt", b"same"), ("c.txt", b"other")]);
        let found = scan_of(&fs, std::slice::from_ref(&root));
        assert_eq!(found.len(), 1);
        let group = &found.groups[0];
        assert_eq!(group.len(), 2);
        assert_eq!(group.size, 4);
        assert_eq!(group.wasted(), 4);
        assert_eq!(group.files[0].path, root.join("a.txt"));
        assert_eq!(group.files[1].path, root.join("b.txt"));
        assert_eq!(found.files, 3);
        assert_eq!(found.files_in_groups(), 2);
        assert_eq!(found.wasted(), 4);
        assert!(!found.partial);
        assert!(!found.stopped);
    }

    /// Two files of different sizes can't be the same: nothing is read for them.
    #[test]
    fn another_size_is_not_a_duplicate() {
        let (fs, root) = folder(&[("a.txt", b"one"), ("b.txt", b"four")]);
        let found = scan_of(&fs, &[root]);
        assert!(found.is_empty());
        assert_eq!(found.files, 2);
        assert!(fs.read_paths().is_empty());
    }

    /// Files that only start alike are told apart by the whole of their content.
    #[test]
    fn a_shared_head_is_not_a_duplicate() {
        let head = b"same first bytes, ";
        let (fs, root) = folder(&[
            ("a.txt", b"same first bytes, one"),
            ("b.txt", b"same first bytes, two"),
        ]);
        assert_eq!(b"same first bytes, ".len(), head.len());
        let found = scan_of(&fs, &[root]);
        assert!(found.is_empty());
        assert!(!found.partial);
    }

    /// Every empty file is like every other, so none of them is a group.
    #[test]
    fn empty_files_are_left_out() {
        let (fs, root) = folder(&[("a.txt", b""), ("b.txt", b"")]);
        let found = scan_of(&fs, &[root]);
        assert!(found.is_empty());
        assert_eq!(found.files, 0);
    }

    /// A folder given twice, or below another folder given, is read once.
    #[test]
    fn a_folder_below_another_is_read_once() {
        let (fs, root) = folder(&[("a.txt", b"same"), ("b.txt", b"same")]);
        let below = root.join("inner");
        fs.insert_dir(&below, Vec::new());
        fs.add_file(&below, "c.txt", 4);
        fs.set_content(below.join("c.txt"), b"same".to_vec());
        let found = scan_of(&fs, &[root.clone(), below, root]);
        assert_eq!(found.len(), 1);
        assert_eq!(found.groups[0].len(), 3);
        assert_eq!(found.files, 3);
    }

    /// The group that gives back the most comes first.
    #[test]
    fn the_most_space_first() {
        let (fs, root) = folder(&[
            ("small1", b"ab"),
            ("small2", b"ab"),
            ("big1", b"0123456789"),
            ("big2", b"0123456789"),
        ]);
        let found = scan_of(&fs, &[root]);
        assert_eq!(found.len(), 2);
        assert_eq!(found.groups[0].size, 10);
        assert_eq!(found.groups[1].size, 2);
        assert_eq!(found.wasted(), 12);
    }

    /// A file that can't be read is said to leave the list short, not quietly dropped.
    #[test]
    fn a_file_that_cant_be_read_is_said_so() {
        let (fs, root) = folder(&[("a.txt", b"same"), ("b.txt", b"same")]);
        fs.clear_content(root.join("b.txt"));
        let found = scan_of(&fs, &[root]);
        assert!(found.is_empty());
        assert!(found.partial);
    }

    /// A folder that can't be read is said to leave the list short too.
    #[test]
    fn a_folder_that_cant_be_read_is_said_so() {
        let fs = FakeFs::new();
        let root = PathBuf::from("/scan");
        fs.insert_dir(&root, Vec::new());
        fs.fail(root.join("gone"), std::io::ErrorKind::PermissionDenied);
        fs.insert_dir(root.join("gone"), Vec::new());
        let found = scan_of(&fs, &[root]);
        assert!(found.partial);
    }

    /// A scan stopped at once says so and keeps nothing.
    #[test]
    fn a_stopped_scan_says_so() {
        let (fs, root) = folder(&[("a.txt", b"same"), ("b.txt", b"same")]);
        let cancel = AtomicBool::new(true);
        let found = scan(fs.as_ref(), &[root], &cancel, &Progress::default());
        assert!(found.stopped);
        assert!(found.is_empty());
    }

    /// The progress bar has nothing to show until the walk is over, and nothing to read when no
    /// two files share a size.
    #[test]
    fn the_bar_waits_for_the_reading() {
        let (fs, root) = folder(&[("a.txt", b"one"), ("b.txt", b"four")]);
        let progress = Progress::default();
        assert_eq!(progress.phase(), Phase::Listing);
        assert_eq!(progress.fraction(), None);
        let found = scan(fs.as_ref(), &[root], &AtomicBool::new(false), &progress);
        assert!(found.is_empty());
        assert_eq!(progress.phase(), Phase::Done);
        assert_eq!(progress.files(), 2);
        assert_eq!(progress.fraction(), None);
    }

    /// A scan that read two files says how much it read.
    #[test]
    fn the_reading_is_counted() {
        let (fs, root) = folder(&[("a.txt", b"same"), ("b.txt", b"same")]);
        let progress = Progress::default();
        let found = scan(fs.as_ref(), &[root], &AtomicBool::new(false), &progress);
        assert_eq!(found.len(), 1);
        assert_eq!(progress.phase(), Phase::Done);
        assert_eq!(progress.bytes_to_read(), 8);
        assert_eq!(progress.bytes_read(), 8);
        assert_eq!(progress.files_to_read(), 2);
        assert_eq!(progress.files_read(), 2);
    }

    /// The bar follows the reading while it runs, and is gone once the scan is over.
    #[test]
    fn the_bar_follows_the_reading() {
        let progress = Progress::default();
        progress.start_reading(4, 100);
        assert_eq!(progress.phase(), Phase::Comparing);
        assert_eq!(progress.fraction(), None);
        progress.read(40);
        assert_eq!(progress.fraction(), Some(0.4));
        progress.finished();
        assert_eq!(progress.fraction(), None);
    }
}
