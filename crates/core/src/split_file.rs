// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Cutting a file into parts, and putting the parts back together (#43).
//!
//! A file too big for what it has to travel through (a message, a memory card, a server that
//! refuses anything over a few gigabytes) is cut into numbered parts of the size the user picks:
//! `report.7z.001`, `report.7z.002`... — the names 7-Zip and WinRAR give their volumes, so the
//! parts are readable by them as well. Beside them a manifest (`report.7z.arksplit`) says what
//! the whole was and what each part is: its size and its CRC-32.
//!
//! Joining reads the manifest, checks every part against it before writing anything, and only then
//! writes the file back and checks it against the whole's CRC-32. A part that doesn't match is
//! named; a part that is missing is named; nothing is written until every part has passed, so a
//! bad set never leaves a half file behind to be mistaken for the real one.
//!
//! `archive/split.rs` is the other direction: reading a split *archive* as one file. This module
//! knows nothing about archive formats: any file can be cut.
//!
//! Everything here is plain `std`, so the rules are tested without a window or a copy engine; the
//! app's file operations move the parts around (see `explorer/ops.rs`).

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use rust_i18n::t;

/// What the manifest beside the parts is called, after the whole file's name: `report.7z.arksplit`.
pub const MANIFEST_EXT: &str = "arksplit";

/// How many digits a part's number has: `report.7z.001`.
pub const PART_DIGITS: usize = 3;

/// The smallest part worth cutting: anything smaller is a mistake in the dialog, not a size.
pub const SMALLEST: u64 = 1024;

/// What a set of parts is, as its manifest keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    /// The name the file had before it was cut, and the name it gets back.
    pub name: String,
    /// Its size in bytes.
    pub size: u64,
    /// Its CRC-32, over the whole file.
    pub crc: u32,
    /// Each part: its number (from 1), its size and its CRC-32.
    pub parts: Vec<Part>,
}

/// One part of a set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    /// From 1: the number in its name.
    pub index: u32,
    /// Its size in bytes, as the manifest says.
    pub size: u64,
    /// Its CRC-32, to tell a part that arrived whole from one that didn't.
    pub crc: u32,
}

/// Why cutting or joining stopped.
#[derive(Debug)]
pub enum SplitError {
    /// The size asked for is under [`SMALLEST`], or the file is empty.
    BadSize,
    /// The file is bigger than a set of [`MAX_PARTS`] parts can hold at that size.
    TooManyParts,
    /// The manifest is missing, or says something that isn't a manifest.
    BadManifest(String),
    /// A part the manifest names is not there.
    MissingPart(PathBuf),
    /// A part is not what the manifest says: its size or its CRC-32 differs.
    DamagedPart(PathBuf),
    /// The joined file is not what the manifest says it is.
    DamagedWhole,
    /// The user stopped it.
    Cancelled,
    /// The disk said no, or the file could not be read or written.
    Io(io::Error),
}

impl From<io::Error> for SplitError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

impl std::fmt::Display for SplitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::BadSize => t!("split.bad_size", smallest = SMALLEST).into_owned(),
            Self::TooManyParts => t!("split.too_many", most = MAX_PARTS).into_owned(),
            Self::BadManifest(why) => t!("split.bad_manifest", why = why).into_owned(),
            Self::MissingPart(path) => {
                t!("split.missing_part", name = path.display().to_string()).into_owned()
            }
            Self::DamagedPart(path) => {
                t!("split.damaged_part", name = path.display().to_string()).into_owned()
            }
            Self::DamagedWhole => t!("split.damaged_whole").into_owned(),
            Self::Cancelled => t!("split.cancelled").into_owned(),
            Self::Io(err) => err.to_string(),
        };
        f.write_str(&text)
    }
}

/// The most parts a set may have: three digits hold a thousand, and a set longer than that is a
/// mistake worth stopping for rather than a thousand files in a folder.
pub const MAX_PARTS: u32 = 1000;

/// The name of part `index` for a file called `name`: `report.7z` gives `report.7z.001`.
#[must_use]
pub fn part_name(name: &str, index: u32) -> String {
    format!("{name}.{index:0PART_DIGITS$}")
}

/// The manifest's name for a file called `name`: `report.7z` gives `report.7z.arksplit`.
#[must_use]
pub fn manifest_name(name: &str) -> String {
    format!("{name}.{MANIFEST_EXT}")
}

/// The number of the part `name` is, when it is one: `report.7z.002` is part 2. A name that only
/// looks like a part (`report.7z.0002`, `report.7z.abc`) is nothing.
#[must_use]
pub fn part_index(name: &str) -> Option<u32> {
    let (_, digits) = name.rsplit_once('.')?;
    if digits.len() != PART_DIGITS || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let index = digits.parse::<u32>().ok()?;
    (index > 0).then_some(index)
}

/// How many parts a file of `size` bytes makes at `part` bytes each, when that is a set worth
/// making.
#[must_use]
pub fn part_count(size: u64, part: u64) -> Option<u32> {
    if part < SMALLEST || size == 0 {
        return None;
    }
    let count = size.div_ceil(part);
    u32::try_from(count)
        .ok()
        .filter(|count| *count <= MAX_PARTS)
}

/// CRC-32 (the one zip and PNG use), over `bytes`.
#[must_use]
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Cuts the file at `source` into parts of `size` bytes each, beside it, and writes the manifest.
/// Returns the manifest, which is what joining needs and what the caller reports.
///
/// Nothing is left behind if it stops part way: the parts written so far and the manifest are
/// removed, so a folder never holds half a set that looks whole.
pub fn split(source: &Path, size: u64, cancel: &AtomicBool) -> Result<Manifest, SplitError> {
    split_reporting(source, size, cancel, &mut |_, _| {})
}

/// [`split`], with `each` told about every part once it is written: its number and how many parts
/// there will be, which is what the operation's bar shows.
pub fn split_reporting(
    source: &Path,
    size: u64,
    cancel: &AtomicBool,
    each: &mut dyn FnMut(u32, u32),
) -> Result<Manifest, SplitError> {
    let meta = fs::metadata(source)?;
    let whole = meta.len();
    let count = part_count(whole, size).ok_or(SplitError::BadSize)?;
    let name = source
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .ok_or(SplitError::BadSize)?;
    let folder = source.parent().unwrap_or(Path::new("."));

    let mut reader = File::open(source)?;
    let mut manifest = Manifest {
        name: name.clone(),
        size: whole,
        crc: 0,
        parts: Vec::with_capacity(count as usize),
    };
    let mut whole_crc = 0xFFFF_FFFFu32;
    let mut buffer = vec![0u8; 1024 * 1024];
    let written = (|| -> Result<(), SplitError> {
        for index in 1..=count {
            if cancel.load(Ordering::Relaxed) {
                return Err(SplitError::Cancelled);
            }
            let path = folder.join(part_name(&name, index));
            let mut part = File::create(&path)?;
            let mut part_crc = 0xFFFF_FFFFu32;
            let mut part_size = 0u64;
            while part_size < size {
                if cancel.load(Ordering::Relaxed) {
                    return Err(SplitError::Cancelled);
                }
                let want = usize::try_from((size - part_size).min(buffer.len() as u64))
                    .unwrap_or(buffer.len());
                let got = reader.read(&mut buffer[..want])?;
                if got == 0 {
                    break;
                }
                whole_crc = crc_update(whole_crc, &buffer[..got]);
                part_crc = crc_update(part_crc, &buffer[..got]);
                part.write_all(&buffer[..got])?;
                part_size += got as u64;
            }
            part.flush()?;
            manifest.parts.push(Part {
                index,
                size: part_size,
                crc: !part_crc,
            });
            each(index, count);
        }
        Ok(())
    })();
    if let Err(err) = written {
        // What was made so far goes: half a set is worse than none.
        for part in &manifest.parts {
            let _ = fs::remove_file(folder.join(part_name(&name, part.index)));
        }
        return Err(err);
    }
    manifest.crc = !whole_crc;
    // The last part of a file that fits in one is still a part: a set of one, which joining gives
    // back like any other.
    fs::write(folder.join(manifest_name(&name)), manifest_text(&manifest))?;
    Ok(manifest)
}

/// Puts the set `manifest` describes back together as `target`, checking every part first and the
/// whole after: nothing is written until every part has passed.
pub fn join(
    manifest: &Manifest,
    folder: &Path,
    target: &Path,
    cancel: &AtomicBool,
) -> Result<(), SplitError> {
    join_reporting(manifest, folder, target, cancel, &mut |_, _| {})
}

/// [`join`], with `each` told about every part once it is read: its number and how many there are.
pub fn join_reporting(
    manifest: &Manifest,
    folder: &Path,
    target: &Path,
    cancel: &AtomicBool,
    each: &mut dyn FnMut(u32, u32),
) -> Result<(), SplitError> {
    // Every part first: a set with one bad part writes nothing at all.
    for part in &manifest.parts {
        if cancel.load(Ordering::Relaxed) {
            return Err(SplitError::Cancelled);
        }
        let path = folder.join(part_name(&manifest.name, part.index));
        let Ok(bytes) = fs::read(&path) else {
            return Err(SplitError::MissingPart(path));
        };
        if bytes.len() as u64 != part.size || crc32(&bytes) != part.crc {
            return Err(SplitError::DamagedPart(path));
        }
    }
    let mut out = File::create(target)?;
    let mut whole_crc = 0xFFFF_FFFFu32;
    let count = u32::try_from(manifest.parts.len()).unwrap_or(u32::MAX);
    for part in &manifest.parts {
        if cancel.load(Ordering::Relaxed) {
            // A half file would be taken for the real one: it goes.
            drop(out);
            let _ = fs::remove_file(target);
            return Err(SplitError::Cancelled);
        }
        let path = folder.join(part_name(&manifest.name, part.index));
        let mut file = File::open(&path)?;
        let mut buffer = vec![0u8; 1024 * 1024];
        loop {
            let got = file.read(&mut buffer)?;
            if got == 0 {
                break;
            }
            whole_crc = crc_update(whole_crc, &buffer[..got]);
            out.write_all(&buffer[..got])?;
        }
        each(part.index, count);
    }
    out.flush()?;
    drop(out);
    if !crc_equals(whole_crc, manifest.crc) {
        let _ = fs::remove_file(target);
        return Err(SplitError::DamagedWhole);
    }
    Ok(())
}

/// Whether the running CRC `crc` is the final one `want`.
fn crc_equals(crc: u32, want: u32) -> bool {
    !crc == want
}

/// The running CRC of the bytes so far, before the final inversion.
fn crc_update(mut crc: u32, bytes: &[u8]) -> u32 {
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    crc
}

/// The manifest as the file beside the parts holds it: a header line, then a line per part.
#[must_use]
pub fn manifest_text(manifest: &Manifest) -> String {
    let mut text = format!(
        "atheer-split 1\nname {}\nsize {}\ncrc {:08x}\n",
        manifest.name, manifest.size, manifest.crc
    );
    for part in &manifest.parts {
        text.push_str(&format!(
            "part {} {} {:08x}\n",
            part.index, part.size, part.crc
        ));
    }
    text
}

/// Reads a manifest. Anything that isn't one is [`SplitError::BadManifest`], with what was wrong.
pub fn read_manifest(text: &str) -> Result<Manifest, SplitError> {
    let mut lines = text.lines();
    match lines.next() {
        Some("atheer-split 1") => {}
        _ => return Err(SplitError::BadManifest("not a split manifest".into())),
    }
    let mut name = None;
    let mut size = None;
    let mut crc = None;
    let mut parts = Vec::new();
    for line in lines {
        let mut words = line.split_whitespace();
        match words.next() {
            Some("name") => {
                // A name may hold spaces; everything after the word is the name.
                name = Some(line.trim_start_matches("name ").to_owned());
            }
            Some("size") => {
                size = words.next().and_then(|word| word.parse::<u64>().ok());
            }
            Some("crc") => {
                crc = words
                    .next()
                    .and_then(|word| u32::from_str_radix(word, 16).ok());
            }
            Some("part") => {
                let index = words.next().and_then(|word| word.parse::<u32>().ok());
                let len = words.next().and_then(|word| word.parse::<u64>().ok());
                let sum = words
                    .next()
                    .and_then(|word| u32::from_str_radix(word, 16).ok());
                match (index, len, sum) {
                    (Some(index), Some(size), Some(crc)) => parts.push(Part { index, size, crc }),
                    _ => {
                        return Err(SplitError::BadManifest(format!("bad part line: {line}")));
                    }
                }
            }
            Some(other) => {
                return Err(SplitError::BadManifest(format!("unknown line: {other}")));
            }
            None => {}
        }
    }
    let (Some(name), Some(size), Some(crc)) = (name, size, crc) else {
        return Err(SplitError::BadManifest("missing name, size or crc".into()));
    };
    if parts.is_empty() {
        return Err(SplitError::BadManifest("no parts".into()));
    }
    // The parts are the whole: their sizes add up, and they are numbered from 1 without a gap.
    let total: u64 = parts.iter().map(|part| part.size).sum();
    if total != size {
        return Err(SplitError::BadManifest("the parts don't add up".into()));
    }
    if parts
        .iter()
        .enumerate()
        .any(|(n, part)| part.index as usize != n + 1)
    {
        return Err(SplitError::BadManifest("the parts aren't numbered".into()));
    }
    Ok(Manifest {
        name,
        size,
        crc,
        parts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    /// The parts are numbered the way 7-Zip and WinRAR number their volumes, and only a name that
    /// really is one reads back.
    #[test]
    fn parts_are_numbered_and_read_back() {
        assert_eq!(part_name("report.7z", 1), "report.7z.001");
        assert_eq!(part_name("report.7z", 999), "report.7z.999");
        assert_eq!(part_index("report.7z.001"), Some(1));
        assert_eq!(part_index("report.7z.999"), Some(999));
        assert_eq!(part_index("report.7z.0002"), None);
        assert_eq!(part_index("report.7z.000"), None);
        assert_eq!(part_index("report.7z"), None);
        assert_eq!(part_index("001"), None);
        assert_eq!(manifest_name("report.7z"), "report.7z.arksplit");
    }

    /// How many parts a size makes, and the sizes that are no size at all.
    #[test]
    fn the_count_is_the_whole_divided_up() {
        assert_eq!(part_count(10_240, 1024), Some(10));
        assert_eq!(part_count(10_241, 1024), Some(11));
        assert_eq!(part_count(1024, 1024), Some(1));
        assert_eq!(part_count(0, 100), None);
        assert_eq!(part_count(10_000, SMALLEST - 1), None);
        assert_eq!(part_count(u64::from(MAX_PARTS) * 1024 + 1, 1024), None);
    }

    /// The CRC is the one the rest of the world uses for these bytes.
    #[test]
    fn the_crc_is_the_usual_one() {
        assert_eq!(crc32(b""), 0x0000_0000);
        assert_eq!(crc32(b"a"), 0xE8B7_BE43);
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(
            crc32(b"The quick brown fox jumps over the lazy dog"),
            0x414F_A339
        );
    }

    /// A manifest reads back as it was written, whatever the name holds.
    #[test]
    fn a_manifest_reads_back() {
        let manifest = Manifest {
            name: "my report.7z".into(),
            size: 300,
            crc: 0x1234_5678,
            parts: vec![
                Part {
                    index: 1,
                    size: 100,
                    crc: 0x0000_0001,
                },
                Part {
                    index: 2,
                    size: 100,
                    crc: 0x0000_0002,
                },
                Part {
                    index: 3,
                    size: 100,
                    crc: 0x0000_0003,
                },
            ],
        };
        let text = manifest_text(&manifest);
        assert_eq!(read_manifest(&text).expect("read back"), manifest);
    }

    /// A manifest that isn't one, or one whose parts don't add up, is refused rather than acted
    /// on.
    #[test]
    fn a_broken_manifest_is_refused() {
        assert!(matches!(read_manifest(""), Err(SplitError::BadManifest(_))));
        assert!(matches!(
            read_manifest("atheer-split 1\nname a\nsize 10\ncrc 00000000\n"),
            Err(SplitError::BadManifest(_))
        ));
        // The parts add up to 20, the whole says 10.
        let text = "atheer-split 1\nname a\nsize 10\ncrc 00000000\npart 1 20 00000000\n";
        assert!(matches!(
            read_manifest(text),
            Err(SplitError::BadManifest(_))
        ));
        // Numbered 2 first.
        let text = "atheer-split 1\nname a\nsize 10\ncrc 00000000\npart 2 10 00000000\n";
        assert!(matches!(
            read_manifest(text),
            Err(SplitError::BadManifest(_))
        ));
    }

    /// A file cut into parts and put back is the same file, byte for byte, and the parts are the
    /// sizes asked for.
    #[test]
    fn a_file_cut_and_put_back_is_the_same_file() {
        let root = std::env::temp_dir().join(format!("atheer-split-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("a folder");
        let source = root.join("whole.bin");
        let bytes: Vec<u8> = (0..2500u32).map(|n| (n % 251) as u8).collect();
        fs::write(&source, &bytes).expect("a file to cut");
        let cancel = AtomicBool::new(false);

        let manifest = split(&source, 1024, &cancel).expect("cut");
        assert_eq!(manifest.size, 2500);
        assert_eq!(manifest.crc, crc32(&bytes));
        assert_eq!(manifest.parts.len(), 3);
        assert_eq!(manifest.parts[0].size, 1024);
        assert_eq!(manifest.parts[2].size, 2500 - 2 * 1024);
        assert!(root.join("whole.bin.001").exists());
        assert!(root.join("whole.bin.arksplit").exists());

        // The manifest on disk is the one that was returned.
        let text = fs::read_to_string(root.join("whole.bin.arksplit")).expect("the manifest");
        assert_eq!(read_manifest(&text).expect("read"), manifest);

        let target = root.join("back.bin");
        join(&manifest, &root, &target, &cancel).expect("put back");
        assert_eq!(fs::read(&target).expect("the file"), bytes);
        let _ = fs::remove_dir_all(&root);
    }

    /// A part that was damaged after it was cut stops the join before anything is written, and
    /// says which part it was.
    #[test]
    fn a_damaged_part_writes_nothing() {
        let root = std::env::temp_dir().join(format!("atheer-split-bad-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("a folder");
        let source = root.join("whole.bin");
        fs::write(&source, vec![7u8; 3000]).expect("a file to cut");
        let cancel = AtomicBool::new(false);
        let manifest = split(&source, 1024, &cancel).expect("cut");

        let second = root.join("whole.bin.002");
        let mut bytes = fs::read(&second).expect("the part");
        bytes[0] ^= 0xFF;
        fs::write(&second, &bytes).expect("damaged");

        let target = root.join("back.bin");
        match join(&manifest, &root, &target, &cancel) {
            Err(SplitError::DamagedPart(path)) => assert_eq!(path, second),
            other => panic!("a damaged part was not named: {other:?}"),
        }
        assert!(!target.exists(), "a damaged set wrote a file");
        let _ = fs::remove_dir_all(&root);
    }

    /// A part that isn't there is named, and a missing part writes nothing either.
    #[test]
    fn a_missing_part_writes_nothing() {
        let root = std::env::temp_dir().join(format!("atheer-split-gone-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("a folder");
        let source = root.join("whole.bin");
        fs::write(&source, vec![3u8; 3000]).expect("a file to cut");
        let cancel = AtomicBool::new(false);
        let manifest = split(&source, 1024, &cancel).expect("cut");
        fs::remove_file(root.join("whole.bin.003")).expect("removed");

        let target = root.join("back.bin");
        match join(&manifest, &root, &target, &cancel) {
            Err(SplitError::MissingPart(_)) => {}
            other => panic!("a missing part was not named: {other:?}"),
        }
        assert!(!target.exists());
        let _ = fs::remove_dir_all(&root);
    }

    /// Stopping a cut leaves no parts behind, so nothing is mistaken for a whole set.
    #[test]
    fn a_stopped_cut_leaves_nothing() {
        let root = std::env::temp_dir().join(format!("atheer-split-stop-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("a folder");
        let source = root.join("whole.bin");
        fs::write(&source, vec![1u8; 3000]).expect("a file to cut");
        let cancel = AtomicBool::new(true);
        assert!(matches!(
            split(&source, 1024, &cancel),
            Err(SplitError::Cancelled)
        ));
        assert!(!root.join("whole.bin.001").exists());
        assert!(!root.join("whole.bin.arksplit").exists());
        let _ = fs::remove_dir_all(&root);
    }
}
