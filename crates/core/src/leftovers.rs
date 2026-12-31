// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Leftovers in a folder: shortcuts whose target is gone, and downloads that never finished.
//!
//! A shortcut is a `.lnk`, whose target only the shell can read (its own data, without touching
//! the target), or a `.url` naming a file on this PC. One that names a web address is left alone:
//! whether a site still answers is a question for the network, not for a folder scan. A target on
//! a share isn't checked either, since a share that isn't connected would look gone.
//!
//! A shortcut whose target can't be read at all is left out and reported (`partial`) instead of
//! being called dead.

use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::entry::EntryKind;
use crate::fs::Fs;

/// Largest `.url` file read for its target.
const MAX_URL_FILE: u64 = 64 * 1024;

/// What a leftover is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeftoverKind {
    /// A shortcut whose target is gone.
    DeadShortcut,
    /// A download that never finished (`.part`, `.tmp`).
    PartialDownload,
}

/// One leftover in the folder scanned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Leftover {
    /// The file itself.
    pub path: PathBuf,
    /// Which kind of leftover it is.
    pub kind: LeftoverKind,
    /// What the shortcut points at, when the file said: a `.lnk` the shell couldn't read has none.
    pub target: Option<PathBuf>,
    /// Its size in bytes.
    pub size: u64,
    /// Its modified time, when the listing has one.
    pub modified: Option<SystemTime>,
}

/// What [`scan`] found in a folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Leftovers {
    /// The leftovers, by name.
    pub items: Vec<Leftover>,
    /// A shortcut couldn't be read, so it may be dead and isn't in the list.
    pub partial: bool,
}

impl Leftovers {
    /// How many leftovers were found.
    #[must_use]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Whether nothing was found.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// How many are shortcuts whose target is gone.
    #[must_use]
    pub fn dead_shortcuts(&self) -> usize {
        self.count(LeftoverKind::DeadShortcut)
    }

    /// How many are downloads that never finished.
    #[must_use]
    pub fn partial_downloads(&self) -> usize {
        self.count(LeftoverKind::PartialDownload)
    }

    fn count(&self, kind: LeftoverKind) -> usize {
        self.items.iter().filter(|item| item.kind == kind).count()
    }

    /// The paths to delete, by name.
    #[must_use]
    pub fn paths(&self) -> Vec<PathBuf> {
        self.items.iter().map(|item| item.path.clone()).collect()
    }
}

/// Whether `name` is a download that never finished: `.part` or `.tmp`, whatever the case.
#[must_use]
pub fn is_partial_download(name: &str) -> bool {
    let lower = name.to_lowercase();
    // The name is lowercased above, and the extension is compared whole: a name that is exactly
    // ".part" is a partial download too, which a `Path::extension` would call a stem.
    matches!(extension_of(&lower), "part" | "tmp")
}

/// What follows the last dot of a lowercased name, the whole name when it starts with the dot.
fn extension_of(name: &str) -> &str {
    name.rsplit_once('.').map_or("", |(_, extension)| extension)
}

/// The target a `.url` file names: `URL=` in its `[InternetShortcut]` section, as written (a
/// quoted value loses its quotes). Section and key names match in any case, `;` starts a comment
/// line, and the first `URL` counts.
#[must_use]
pub fn url_target(text: &str) -> Option<String> {
    let mut in_section = false;
    for raw in text.trim_start_matches('\u{FEFF}').lines() {
        let line = raw.trim();
        if let Some(section) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            in_section = section.trim().eq_ignore_ascii_case("InternetShortcut");
            continue;
        }
        if !in_section || line.starts_with(';') {
            continue;
        }
        if let Some((key, value)) = line.split_once('=')
            && key.trim().eq_ignore_ascii_case("URL")
        {
            let value = value.trim().trim_matches('"').trim();
            return (!value.is_empty()).then(|| value.to_owned());
        }
    }
    None
}

/// The file on this PC that a `.url` target names, when it names one: `file:///C:/a/b.txt`,
/// `C:/a/b.txt`, `%20` decoded. `None` for a web address, for a file on a share (a share that
/// isn't connected would look gone) and for anything else.
#[must_use]
pub fn url_file_target(target: &str) -> Option<PathBuf> {
    let target = target.trim();
    let rest = match target.get(..5) {
        Some(scheme) if scheme.eq_ignore_ascii_case("file:") => &target[5..],
        _ => return local_path(target),
    };
    if let Some(after) = rest.strip_prefix("//") {
        // `file:///C:/x` is the drive's own file, `file://server/share/x` is a share's.
        return after
            .strip_prefix('/')
            .and_then(|path| local_path(&percent_decoded(path)));
    }
    local_path(&percent_decoded(rest.trim_start_matches('/')))
}

/// `text` as a path on this PC: `\` for `/`, and `None` for a share or anything that isn't one.
fn local_path(text: &str) -> Option<PathBuf> {
    let windows = text.replace('/', "\\");
    let mut chars = windows.chars();
    let (Some(first), Some(second)) = (chars.next(), chars.next()) else {
        return None;
    };
    // A drive letter, as `C:\x`.
    if first.is_ascii_alphabetic() && second == ':' {
        return Some(PathBuf::from(windows));
    }
    // `\\server\share\x`: a share, which isn't checked.
    None
}

/// `text` with `%XX` read as the byte it stands for.
fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut ix = 0;
    while ix < bytes.len() {
        let hex = (bytes.get(ix) == Some(&b'%'))
            .then(|| (bytes.get(ix + 1), bytes.get(ix + 2)))
            .and_then(|(high, low)| Some((*high?, *low?)))
            .and_then(|(high, low)| {
                let digit = |byte: u8| (byte as char).to_digit(16).map(|d| d as u8);
                Some(digit(high)? * 16 + digit(low)?)
            });
        if let Some(byte) = hex {
            out.push(byte);
            ix += 3;
        } else {
            out.push(bytes[ix]);
            ix += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// What a `.lnk` or `.url` names.
enum Shortcut {
    /// Not a shortcut of the kinds checked here.
    NotOne,
    /// A shortcut whose target couldn't be read.
    Unreadable,
    /// A shortcut to this.
    Target(PathBuf),
}

/// What `path` names, when it is a shortcut this checks.
fn shortcut(fs: &dyn Fs, path: &Path, resolve: &dyn Fn(&Path) -> Option<PathBuf>) -> Shortcut {
    let name = path
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().to_lowercase());
    if extension_of(&name) == "lnk" {
        return resolve(path).map_or(Shortcut::Unreadable, Shortcut::Target);
    }
    if extension_of(&name) != "url" {
        return Shortcut::NotOne;
    }
    let Ok(bytes) = fs.read(path, MAX_URL_FILE) else {
        return Shortcut::Unreadable;
    };
    let Some(text) = url_text(&bytes) else {
        return Shortcut::Unreadable;
    };
    match url_target(&text).as_deref().and_then(url_file_target) {
        Some(target) => Shortcut::Target(target),
        // A web address, which nothing here can check, or no URL at all.
        None => Shortcut::NotOne,
    }
}

/// The text of a `.url` file, or `None` when it isn't text this reads faithfully (bytes that
/// aren't UTF-8 would make a path that is wrongly called gone).
fn url_text(bytes: &[u8]) -> Option<String> {
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .collect();
        return Some(String::from_utf16_lossy(&units));
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_be_bytes(*pair))
            .collect();
        return Some(String::from_utf16_lossy(&units));
    }
    let plain = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let text = String::from_utf8_lossy(plain).into_owned();
    (!text.contains('\u{FFFD}')).then_some(text)
}

/// Whether `target` is gone: it isn't there, and that is all that was learned.
fn gone(fs: &dyn Fs, target: &Path) -> bool {
    // A share that isn't connected answers nothing, and "nothing" isn't "gone".
    if target.as_os_str().to_string_lossy().starts_with(r"\\") {
        return false;
    }
    match fs.stat(target) {
        Ok(_) => false,
        Err(error) => error.kind() == io::ErrorKind::NotFound,
    }
}

/// Scans the folder `root` (its own items, not its subfolders) for leftovers; `resolve` reads the
/// target of a `.lnk`, which only the shell can do on Windows. Background thread.
#[must_use]
pub fn scan(fs: &dyn Fs, root: &Path, resolve: &dyn Fn(&Path) -> Option<PathBuf>) -> Leftovers {
    let mut found = Leftovers::default();
    let Ok(listed) = fs.read_dir(root) else {
        return found;
    };
    for entry in listed {
        let Ok(entry) = entry else {
            continue;
        };
        // A folder is never a leftover, and a link to one isn't a shortcut file.
        if entry.kind != EntryKind::File {
            continue;
        }
        let path = root.join(&*entry.name);
        if is_partial_download(&entry.name) {
            found.items.push(Leftover {
                path,
                kind: LeftoverKind::PartialDownload,
                target: None,
                size: entry.size,
                modified: entry.modified,
            });
            continue;
        }
        match shortcut(fs, &path, resolve) {
            Shortcut::Target(target) if gone(fs, &target) => found.items.push(Leftover {
                path,
                kind: LeftoverKind::DeadShortcut,
                target: Some(target),
                size: entry.size,
                modified: entry.modified,
            }),
            Shortcut::Target(_) | Shortcut::NotOne => {}
            Shortcut::Unreadable => found.partial = true,
        }
    }
    found.items.sort_by_cached_key(|item| {
        item.path
            .file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
    });
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::Entry;
    use crate::fake::FakeFs;

    fn file(name: &str) -> Entry {
        Entry::new(name, EntryKind::File, 7, None, 0)
    }

    fn folder(name: &str) -> Entry {
        Entry::new(name, EntryKind::Dir, 0, None, 0)
    }

    /// A `.url` file naming `target`.
    fn url_file(target: &str) -> Vec<u8> {
        format!("[InternetShortcut]\r\nURL={target}\r\nIconIndex=0\r\n").into_bytes()
    }

    fn scanned(fs: &FakeFs, root: &str, resolve: &dyn Fn(&Path) -> Option<PathBuf>) -> Leftovers {
        scan(fs, Path::new(root), resolve)
    }

    fn names(found: &Leftovers) -> Vec<String> {
        found
            .items
            .iter()
            .map(|item| {
                item.path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            })
            .collect()
    }

    #[test]
    fn partial_downloads_are_the_files_that_never_finished() {
        assert!(is_partial_download("setup.exe.part"));
        assert!(is_partial_download("movie.MP4.PART"));
        assert!(is_partial_download("report.docx.tmp"));
        assert!(is_partial_download("a.tmp"));
        assert!(!is_partial_download("part.txt"));
        assert!(!is_partial_download("tempo.mp3"));
    }

    #[test]
    fn a_url_file_names_its_target() {
        let text = "[InternetShortcut]\r\nURL=https://example.com/x\r\n";
        assert_eq!(url_target(text).as_deref(), Some("https://example.com/x"));
        let quoted = "[internetshortcut]\n; a comment\nurl = \"C:\\a b\\c.txt\"\n";
        assert_eq!(url_target(quoted).as_deref(), Some(r"C:\a b\c.txt"));
        assert_eq!(url_target("[Other]\nURL=x\n"), None);
        assert_eq!(url_target("[InternetShortcut]\nURL=\n"), None);
        // The first URL counts, as Windows reads it.
        let twice = "[InternetShortcut]\nURL=first\nURL=second\n";
        assert_eq!(url_target(twice).as_deref(), Some("first"));
    }

    #[test]
    fn a_file_url_names_a_file_on_this_pc() {
        assert_eq!(
            url_file_target("file:///C:/docs/a.txt"),
            Some(PathBuf::from(r"C:\docs\a.txt"))
        );
        assert_eq!(
            url_file_target("file:///C:/My%20Docs/a.txt"),
            Some(PathBuf::from(r"C:\My Docs\a.txt"))
        );
        assert_eq!(
            url_file_target("FILE:C:/docs/a.txt"),
            Some(PathBuf::from(r"C:\docs\a.txt"))
        );
        // A web address, a share, and something that names no file at all.
        assert_eq!(url_file_target("https://example.com/x"), None);
        assert_eq!(url_file_target("file://server/share/a.txt"), None);
        assert_eq!(url_file_target(r"\\server\share\a.txt"), None);
        assert_eq!(url_file_target("mailto:me@example.com"), None);
    }

    #[test]
    fn a_dead_shortcut_is_found_and_a_live_one_is_not() {
        let fs = FakeFs::new();
        fs.insert_dir(
            r"C:\w",
            vec![file("gone.lnk"), file("here.lnk"), file("a.txt")],
        );
        fs.insert_dir(r"C:\elsewhere", vec![file("target.txt")]);
        let there = Path::new(r"C:\elsewhere");
        let resolve = |path: &Path| {
            let name = path.file_name()?.to_string_lossy().into_owned();
            Some(match name.as_str() {
                "gone.lnk" => there.join("missing.txt"),
                _ => there.join("target.txt"),
            })
        };
        let found = scanned(&fs, r"C:\w", &resolve);
        assert_eq!(names(&found), ["gone.lnk"]);
        assert_eq!(found.items[0].kind, LeftoverKind::DeadShortcut);
        assert_eq!(
            found.items[0].target.as_deref(),
            Some(Path::new(r"C:\elsewhere").join("missing.txt").as_path())
        );
        assert_eq!(found.dead_shortcuts(), 1);
        assert!(!found.partial);
    }

    #[test]
    fn a_shortcut_that_cannot_be_read_is_left_out_and_said_so() {
        let fs = FakeFs::new();
        fs.insert_dir(r"C:\w", vec![file("odd.lnk")]);
        let found = scanned(&fs, r"C:\w", &|_: &Path| None);
        assert!(found.is_empty());
        assert!(found.partial);
    }

    #[test]
    fn a_url_to_a_file_that_is_gone_is_a_dead_shortcut() {
        let fs = FakeFs::new();
        let here = Path::new(r"C:\w");
        fs.insert_dir(r"C:\w", vec![file("gone.url"), file("web.url")]);
        fs.set_content(
            here.join("gone.url"),
            url_file("file:///C:/docs/missing.txt"),
        );
        fs.set_content(here.join("web.url"), url_file("https://example.com/"));
        let found = scanned(&fs, r"C:\w", &|_: &Path| None);
        assert_eq!(names(&found), ["gone.url"]);
        assert_eq!(
            found.items[0].target.as_deref(),
            Some(Path::new(r"C:\docs\missing.txt"))
        );
    }

    #[test]
    fn a_target_that_is_there_is_not_gone() {
        let fs = FakeFs::new();
        let folder = Path::new(r"C:\docs");
        fs.insert_dir(folder, vec![file("there.txt")]);
        assert!(!gone(fs.as_ref(), &folder.join("there.txt")));
        assert!(gone(fs.as_ref(), &folder.join("missing.txt")));
        // A share that isn't connected answers nothing, which isn't "gone".
        assert!(!gone(fs.as_ref(), Path::new(r"\\server\share\a.txt")));
    }

    #[test]
    fn a_share_that_is_not_connected_is_not_a_dead_shortcut() {
        let fs = FakeFs::new();
        fs.insert_dir(r"C:\w", vec![file("net.url")]);
        fs.set_content(
            Path::new(r"C:\w\net.url"),
            url_file(r"file://server/share/a.txt"),
        );
        assert!(scanned(&fs, r"C:\w", &|_: &Path| None).is_empty());
    }

    #[test]
    fn downloads_that_never_finished_are_found_and_a_folder_is_not_one() {
        let fs = FakeFs::new();
        fs.insert_dir(
            r"C:\w",
            vec![
                file("big.zip.part"),
                file("page.html.tmp"),
                folder("old.tmp"),
            ],
        );
        let found = scanned(&fs, r"C:\w", &|_: &Path| None);
        assert_eq!(names(&found), ["big.zip.part", "page.html.tmp"]);
        assert_eq!(found.partial_downloads(), 2);
        assert_eq!(found.len(), 2);
        assert_eq!(found.items[0].size, 7);
    }

    #[test]
    fn only_the_folder_scanned_is_read() {
        let fs = FakeFs::new();
        fs.insert_dir(r"C:\w", vec![folder("in")]);
        fs.insert_dir(r"C:\w\in", vec![file("x.part")]);
        assert!(scanned(&fs, r"C:\w", &|_: &Path| None).is_empty());
        assert_eq!(fs.listings_of(Path::new(r"C:\w")), 1);
        assert_eq!(fs.listings_of(Path::new(r"C:\w\in")), 0);
    }
}
