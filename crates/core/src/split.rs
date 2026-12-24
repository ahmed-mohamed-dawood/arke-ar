// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Splitting a file into parts and joining the parts back (#43).
//!
//! A split writes `<name>.00001`, `<name>.00002`, ... beside the file, plus one manifest
//! (`<name>.arke-split.json`) naming every part with its size and SHA-256, and the SHA-256 of the
//! whole file. Joining reads the manifest, checks each part as it copies it and checks the
//! finished file again, so a part that rotted on a stick is caught instead of written into a
//! broken file. Nothing here knows about the UI: the caller runs it on a background thread and
//! draws [`Progress`] as it comes.

use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

/// Bytes read and written per step; also how often cancellation is checked.
const CHUNK: usize = 1 << 20;

/// Digits in a part's number: fixed width, so the parts sort by name in every file manager.
const DIGITS: usize = 5;

/// What the manifest is called, after the file's own name.
pub const MANIFEST_SUFFIX: &str = ".arke-split.json";

/// The manifest's version; a later format changes it, and older Arke refuses it.
pub const VERSION: u32 = 1;

/// One part of a split file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Part {
    /// File name of the part, beside the manifest.
    pub name: String,
    /// Bytes in it.
    pub bytes: u64,
    /// SHA-256 of its bytes, as lowercase hex.
    pub sha256: String,
}

/// What a split wrote: everything joining needs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// [`VERSION`] of the format.
    pub version: u32,
    /// The file's own name; a join names its result this unless told otherwise.
    pub source: String,
    /// Size of the whole file.
    pub size: u64,
    /// SHA-256 of the whole file, as lowercase hex.
    pub sha256: String,
    /// The parts, in order.
    pub parts: Vec<Part>,
}

/// How far a split or a join has gone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    /// Bytes written so far.
    pub done: u64,
    /// Bytes the whole file has.
    pub total: u64,
}

impl Progress {
    /// How much is done, from 0 to 1 (`0.0` for an empty file).
    pub fn fraction(self) -> f32 {
        if self.total == 0 {
            return 0.0;
        }
        (self.done as f64 / self.total as f64) as f32
    }
}

/// What a join made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Joined {
    /// The file it wrote.
    pub path: PathBuf,
    /// Its size.
    pub bytes: u64,
    /// How many parts went into it.
    pub parts: usize,
}

/// Why a split or a join didn't happen.
#[derive(Debug, Error)]
pub enum SplitError {
    /// The disk refused a read or a write.
    #[error("{0}")]
    Io(#[from] io::Error),
    /// A part of 0 bytes would never end.
    #[error("a part must be at least one byte")]
    PartSize,
    /// An empty file has nothing to split.
    #[error("the file is empty")]
    Empty,
    /// The user stopped it; what was written is gone.
    #[error("cancelled")]
    Cancelled,
    /// The file has no name to build the parts' names from.
    #[error("this file has no name to name its parts after")]
    NoName,
    /// A part the manifest lists isn't beside the manifest.
    #[error("part {0} is missing")]
    Missing(String),
    /// A part's bytes don't match the checksum the manifest keeps.
    #[error("part {0} is damaged: its checksum does not match")]
    PartDamaged(String),
    /// The joined file's bytes don't match the manifest's checksum.
    #[error("the joined file is damaged: its checksum does not match")]
    Damaged,
    /// The manifest can't be read, or it doesn't add up.
    #[error("the split record cannot be read: {0}")]
    Manifest(String),
    /// The file a join would write is already there.
    #[error("{0} is already there")]
    Exists(String),
}

/// How many parts `size` bytes make at `part_size` each.
pub fn part_count(size: u64, part_size: u64) -> u64 {
    if part_size == 0 {
        return 0;
    }
    size.div_ceil(part_size)
}

/// Bytes in a size written the way people write one: `700`, `700 B`, `1.5 GB`, `2 GiB`, `100m`,
/// `1,5 gb`. Units are 1024-based (`KB` and `KiB` alike), and `B` alone is bytes. `None` when the
/// text isn't a size, or is smaller than one byte.
pub fn parse_size(text: &str) -> Option<u64> {
    let text = text.trim();
    let at = text
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(at);
    // A comma is a decimal mark in half of the world's languages.
    let number: f64 = number.replace(',', ".").parse().ok()?;
    let unit = unit.trim().to_ascii_lowercase();
    let factor = match unit.as_str() {
        "" | "b" => 1.0,
        "k" | "kb" | "kib" => 1024.0,
        "m" | "mb" | "mib" => 1024.0 * 1024.0,
        "g" | "gb" | "gib" => 1024.0 * 1024.0 * 1024.0,
        "t" | "tb" | "tib" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    let bytes = number * factor;
    if !bytes.is_finite() || bytes < 1.0 || bytes > u64::MAX as f64 {
        return None;
    }
    Some(bytes as u64)
}

/// Where the manifest of `path` lives.
pub fn manifest_path(path: &Path) -> PathBuf {
    let name = path.file_name().map_or_else(
        || String::from("file"),
        |n| n.to_string_lossy().into_owned(),
    );
    path.with_file_name(format!("{name}{MANIFEST_SUFFIX}"))
}

/// Name of part `index` (from 1) of `name`.
fn part_name(name: &str, index: u64) -> String {
    format!("{name}.{index:0DIGITS$}")
}

/// Lowercase hex of a digest.
fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// Splits `path` into parts of `part_size` bytes, writing them beside it with a manifest.
///
/// `on_progress` is told the bytes written after each step. Setting `cancel` stops it, removes
/// the parts written so far and returns [`SplitError::Cancelled`].
pub fn split(
    path: &Path,
    part_size: u64,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(Progress),
) -> Result<Manifest, SplitError> {
    if part_size == 0 {
        return Err(SplitError::PartSize);
    }
    crate::fs::debug_assert_not_ui_thread("split", path);
    let size = fs::metadata(path)?.len();
    if size == 0 {
        return Err(SplitError::Empty);
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or(SplitError::NoName)?;
    let mut source = BufReader::with_capacity(CHUNK, File::open(path)?);
    let mut whole = Sha256::new();
    let mut parts: Vec<Part> = Vec::new();
    let mut buf = vec![0u8; CHUNK];
    let mut done = 0u64;
    let mut remaining = size;
    let mut index = 0u64;
    while remaining > 0 {
        index += 1;
        let this = remaining.min(part_size);
        let made = path.with_file_name(part_name(&name, index));
        let mut out = BufWriter::with_capacity(CHUNK, File::create(&made)?);
        let mut hasher = Sha256::new();
        let mut left = this;
        while left > 0 {
            if cancel.load(Ordering::Relaxed) {
                drop(out);
                remove_parts(path, &name, &parts, index);
                return Err(SplitError::Cancelled);
            }
            let want = usize::try_from(left.min(CHUNK as u64)).unwrap_or(CHUNK);
            source.read_exact(&mut buf[..want])?;
            out.write_all(&buf[..want])?;
            hasher.update(&buf[..want]);
            whole.update(&buf[..want]);
            left -= want as u64;
            done += want as u64;
            on_progress(Progress { done, total: size });
        }
        out.flush()?;
        parts.push(Part {
            name: part_name(&name, index),
            bytes: this,
            sha256: hex(&hasher.finalize()),
        });
        remaining -= this;
    }
    let manifest = Manifest {
        version: VERSION,
        source: name,
        size,
        sha256: hex(&whole.finalize()),
        parts,
    };
    write_manifest(path, &manifest)?;
    Ok(manifest)
}

/// Writes `manifest` beside `path` in one step (a temporary file, then a rename), so a crash
/// never leaves half a manifest behind.
fn write_manifest(path: &Path, manifest: &Manifest) -> Result<(), SplitError> {
    let text =
        serde_json::to_vec_pretty(manifest).map_err(|e| SplitError::Manifest(e.to_string()))?;
    let final_path = manifest_path(path);
    let tmp = final_path.with_extension("json.tmp");
    fs::write(&tmp, text)?;
    fs::rename(&tmp, &final_path)?;
    Ok(())
}

/// Removes the parts written so far (up to `last`), after a cancel.
fn remove_parts(path: &Path, name: &str, parts: &[Part], last: u64) {
    for part in parts {
        let _ = fs::remove_file(path.with_file_name(&part.name));
    }
    let _ = fs::remove_file(path.with_file_name(part_name(name, last)));
}

/// Reads the manifest at `path`.
pub fn read_manifest(path: &Path) -> Result<Manifest, SplitError> {
    let text = fs::read_to_string(path)?;
    let manifest: Manifest =
        serde_json::from_str(&text).map_err(|e| SplitError::Manifest(e.to_string()))?;
    if manifest.version != VERSION {
        return Err(SplitError::Manifest(format!(
            "version {} is not supported",
            manifest.version
        )));
    }
    let total: u64 = manifest.parts.iter().map(|p| p.bytes).sum();
    if total != manifest.size || manifest.parts.is_empty() {
        return Err(SplitError::Manifest("its parts do not add up".into()));
    }
    Ok(manifest)
}

/// The manifest that goes with `path`: the file itself when it is one, the manifest of the file a
/// part belongs to (`movie.mkv.00002`), or the one manifest in a folder. `None` if there is none.
pub fn find_manifest(path: &Path) -> Option<PathBuf> {
    if path.is_dir() {
        let mut found = None;
        for entry in fs::read_dir(path).ok()? {
            let entry = entry.ok()?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.ends_with(MANIFEST_SUFFIX) {
                if found.is_some() {
                    // Two of them: it can't tell which one was meant.
                    return None;
                }
                found = Some(entry.path());
            }
        }
        return found;
    }
    if path.to_string_lossy().ends_with(MANIFEST_SUFFIX) {
        return Some(path.to_path_buf());
    }
    // A part: strip ".00002" and look for the file's manifest.
    let name = path.file_name()?.to_string_lossy().into_owned();
    let (base, number) = name.rsplit_once('.')?;
    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let candidate = path.with_file_name(format!("{base}{MANIFEST_SUFFIX}"));
    candidate.is_file().then_some(candidate)
}

/// Joins the parts `manifest` lists into `dest` (by default the file's own name, beside the
/// manifest), checking every part and then the whole file against the manifest's SHA-256.
///
/// Setting `cancel` stops it, removes the unfinished file and returns
/// [`SplitError::Cancelled`]. A file already at `dest` is never overwritten
/// ([`SplitError::Exists`]).
pub fn join(
    manifest: &Manifest,
    dir: &Path,
    dest: Option<&Path>,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(Progress),
) -> Result<Joined, SplitError> {
    crate::fs::debug_assert_not_ui_thread("join", dir);
    let dest = dest.map_or_else(|| dir.join(&manifest.source), Path::to_path_buf);
    if dest.exists() {
        return Err(SplitError::Exists(dest.display().to_string()));
    }
    let mut out = BufWriter::with_capacity(CHUNK, File::create(&dest)?);
    let mut whole = Sha256::new();
    let mut buf = vec![0u8; CHUNK];
    let mut done = 0u64;
    let total = manifest.size;
    for part in &manifest.parts {
        let from = dir.join(&part.name);
        let mut source = BufReader::with_capacity(
            CHUNK,
            File::open(&from).map_err(|err| {
                // The name is what the user acts on; the OS error goes to the log for a bug report.
                log::debug!("cannot open part {}: {err}", from.display());
                SplitError::Missing(part.name.clone())
            })?,
        );
        let mut hasher = Sha256::new();
        let mut left = part.bytes;
        while left > 0 {
            if cancel.load(Ordering::Relaxed) {
                drop(out);
                let _ = fs::remove_file(&dest);
                return Err(SplitError::Cancelled);
            }
            let want = usize::try_from(left.min(CHUNK as u64)).unwrap_or(CHUNK);
            source.read_exact(&mut buf[..want])?;
            out.write_all(&buf[..want])?;
            hasher.update(&buf[..want]);
            whole.update(&buf[..want]);
            left -= want as u64;
            done += want as u64;
            on_progress(Progress { done, total });
        }
        if hex(&hasher.finalize()) != part.sha256 {
            drop(out);
            let _ = fs::remove_file(&dest);
            return Err(SplitError::PartDamaged(part.name.clone()));
        }
    }
    out.flush()?;
    drop(out);
    if hex(&whole.finalize()) != manifest.sha256 {
        let _ = fs::remove_file(&dest);
        return Err(SplitError::Damaged);
    }
    Ok(Joined {
        path: dest,
        bytes: total,
        parts: manifest.parts.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    fn write(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
        let path = dir.join(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    fn quiet() -> (AtomicBool, impl FnMut(Progress)) {
        (AtomicBool::new(false), |_: Progress| {})
    }

    #[test]
    fn splits_into_the_sizes_asked_for_and_joins_them_back() {
        let dir = tempfile::tempdir().unwrap();
        let data: Vec<u8> = (0..=255u8).cycle().take(10_000).collect();
        let file = write(dir.path(), "photo.raw", &data);
        let (cancel, mut on) = quiet();
        let manifest = split(&file, 4_000, &cancel, &mut on).unwrap();
        assert_eq!(manifest.parts.len(), 3);
        assert_eq!(
            manifest.parts.iter().map(|p| p.bytes).collect::<Vec<_>>(),
            vec![4_000, 4_000, 2_000]
        );
        assert_eq!(manifest.parts[0].name, "photo.raw.00001");
        assert_eq!(manifest.parts[2].name, "photo.raw.00003");
        assert_eq!(manifest.size, 10_000);
        assert!(manifest_path(&file).is_file());
        // The part on disk is the part the manifest describes.
        let part = fs::read(dir.path().join("photo.raw.00002")).unwrap();
        assert_eq!(part, data[4_000..8_000]);

        let out_dir = tempfile::tempdir().unwrap();
        let joined = join(
            &manifest,
            dir.path(),
            Some(&out_dir.path().join("back.raw")),
            &cancel,
            &mut on,
        )
        .unwrap();
        assert_eq!(joined.parts, 3);
        assert_eq!(fs::read(&joined.path).unwrap(), data);
    }

    #[test]
    fn an_empty_file_and_a_zero_part_have_nothing_to_split() {
        let dir = tempfile::tempdir().unwrap();
        let empty = write(dir.path(), "empty.bin", b"");
        let (cancel, mut on) = quiet();
        assert!(matches!(
            split(&empty, 10, &cancel, &mut on),
            Err(SplitError::Empty)
        ));
        let file = write(dir.path(), "a.bin", b"1234");
        assert!(matches!(
            split(&file, 0, &cancel, &mut on),
            Err(SplitError::PartSize)
        ));
        assert_eq!(part_count(10, 4), 3);
        assert_eq!(part_count(0, 4), 0);
    }

    #[test]
    fn a_damaged_part_is_caught_and_no_file_is_left() {
        let dir = tempfile::tempdir().unwrap();
        let file = write(dir.path(), "a.bin", b"0123456789");
        let (cancel, mut on) = quiet();
        let manifest = split(&file, 4, &cancel, &mut on).unwrap();
        // One byte changed in the second part.
        let part = dir.path().join("a.bin.00002");
        let mut bytes = fs::read(&part).unwrap();
        bytes[0] ^= 0xff;
        fs::write(&part, bytes).unwrap();
        let out_dir = tempfile::tempdir().unwrap();
        let dest = out_dir.path().join("a.bin");
        let err = join(&manifest, dir.path(), Some(&dest), &cancel, &mut on).unwrap_err();
        assert!(matches!(err, SplitError::PartDamaged(name) if name == "a.bin.00002"));
        assert!(!dest.exists());
    }

    #[test]
    fn a_missing_part_is_named() {
        let dir = tempfile::tempdir().unwrap();
        let file = write(dir.path(), "a.bin", b"0123456789");
        let (cancel, mut on) = quiet();
        let manifest = split(&file, 4, &cancel, &mut on).unwrap();
        fs::remove_file(dir.path().join("a.bin.00003")).unwrap();
        let out_dir = tempfile::tempdir().unwrap();
        let err = join(
            &manifest,
            dir.path(),
            Some(&out_dir.path().join("a.bin")),
            &cancel,
            &mut on,
        )
        .unwrap_err();
        assert!(matches!(err, SplitError::Missing(name) if name == "a.bin.00003"));
    }

    #[test]
    fn a_join_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let file = write(dir.path(), "a.bin", b"0123456789");
        let (cancel, mut on) = quiet();
        let manifest = split(&file, 4, &cancel, &mut on).unwrap();
        let err = join(&manifest, dir.path(), None, &cancel, &mut on).unwrap_err();
        assert!(matches!(err, SplitError::Exists(_)));
    }

    #[test]
    fn cancelling_leaves_no_parts_behind() {
        let dir = tempfile::tempdir().unwrap();
        let data = vec![7u8; 3 * CHUNK];
        let file = write(dir.path(), "big.bin", &data);
        let cancel = AtomicBool::new(true);
        let mut on = |_: Progress| {};
        let err = split(&file, 1 << 20, &cancel, &mut on).unwrap_err();
        assert!(matches!(err, SplitError::Cancelled));
        let left: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with("big.bin."))
            .collect();
        assert!(left.is_empty(), "{left:?}");
        assert!(!manifest_path(&file).exists());
    }

    #[test]
    fn the_manifest_is_found_from_the_file_its_parts_and_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        let file = write(dir.path(), "a.bin", b"0123456789");
        let (cancel, mut on) = quiet();
        split(&file, 4, &cancel, &mut on).unwrap();
        let manifest = manifest_path(&file);
        assert_eq!(find_manifest(&manifest), Some(manifest.clone()));
        assert_eq!(
            find_manifest(&dir.path().join("a.bin.00002")),
            Some(manifest.clone())
        );
        assert_eq!(find_manifest(dir.path()), Some(manifest));
        // A file that isn't a part has no manifest.
        assert_eq!(find_manifest(&file), None);
    }

    #[test]
    fn a_size_is_read_the_way_people_write_it() {
        assert_eq!(parse_size("700"), Some(700));
        assert_eq!(parse_size("700 B"), Some(700));
        assert_eq!(parse_size("1 KB"), Some(1024));
        assert_eq!(parse_size("1.5 GB"), Some(1024 * 1024 * 1536));
        assert_eq!(parse_size("2 GiB"), Some(2 * 1024 * 1024 * 1024));
        assert_eq!(parse_size("100m"), Some(100 * 1024 * 1024));
        assert_eq!(parse_size("1,5 mb"), Some(1024 * 1024 * 3 / 2));
        assert_eq!(parse_size("  4 tb  "), Some(4 * 1024 * 1024 * 1024 * 1024));
        // Not sizes.
        assert_eq!(parse_size(""), None);
        assert_eq!(parse_size("0"), None);
        assert_eq!(parse_size("0.4 b"), None);
        assert_eq!(parse_size("many"), None);
        assert_eq!(parse_size("10 parsecs"), None);
        assert_eq!(parse_size("-5"), None);
        assert_eq!(parse_size("1e9"), None);
    }

    #[test]
    fn progress_ends_at_the_whole_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = write(dir.path(), "a.bin", &vec![1u8; 2_500_000]);
        let cancel = AtomicBool::new(false);
        let mut seen = Vec::new();
        split(&file, 1_000_000, &cancel, &mut |p: Progress| seen.push(p)).unwrap();
        assert_eq!(
            seen.last().copied(),
            Some(Progress {
                done: 2_500_000,
                total: 2_500_000
            })
        );
        assert!(seen.windows(2).all(|w| w[0].done <= w[1].done));
        assert_eq!(Progress { done: 1, total: 4 }.fraction(), 0.25);
    }
}
