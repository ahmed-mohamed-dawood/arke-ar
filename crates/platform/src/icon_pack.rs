// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Icon packs: a folder of SVG files that stands in for the icons the system would draw — the
//! folder, a file type, a known folder, a drive — so that one pack can make Atheer look like Windows
//! 10, Windows 11, macOS or a Linux desktop without a colour of its own changing.
//!
//! A pack is a folder with `manifest.json` ([`SCHEMA`]) and `icons/<key>@<px>.svg`. Nothing here
//! touches a window or a screen: it reads a file, picks a size and draws it, so every part of it
//! is built and tested on every system.

use std::path::{Path, PathBuf};

use atheer_core::filetype::FileKind;
use atheer_core::thumbs::Thumbnail;
use serde::Deserialize;

/// What a pack says it is, at the top: the same shape the themes site writes for a theme.
pub const SCHEMA: &str = "atheer.icons/1";

/// The largest side an icon is drawn at, pixels: past this a file list is not drawn anywhere, and
/// the picture costs four bytes a pixel.
pub const MAX_SIDE: u32 = 256;

/// The sizes a pack may leave out: what [`pick`] falls back to when it has none of its own.
pub const SIZES: [u32; 6] = [16, 24, 32, 48, 96, 256];

/// A pack's `manifest.json`, as the file carries it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Manifest {
    /// [`SCHEMA`], for a pack that is one.
    pub schema: Option<String>,
    /// The pack's name for itself, its folder's name.
    pub id: Option<String>,
    /// What it is called in the list.
    pub name: Option<String>,
    /// Its name in Arabic, when it has one.
    pub name_ar: Option<String>,
    /// Its version, as its author writes it.
    pub version: Option<String>,
    /// Who made it.
    pub author: Option<String>,
    /// Its licence, so that the app can say what a pack it ships or the user added is under.
    pub license: Option<String>,
    /// What it is drawn after: `win10`, `win11`, `xp`, `macos`, `android`, a Linux desktop.
    pub based_on: Option<String>,
    /// The sizes it has files for, smallest first. Empty when the manifest says none.
    pub sizes: Vec<u32>,
}

/// The manifest as the file has it, before the defaults.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Raw {
    schema: Option<String>,
    id: Option<String>,
    name: Option<String>,
    name_ar: Option<String>,
    version: Option<String>,
    author: Option<String>,
    license: Option<String>,
    based_on: Option<String>,
    sizes: Vec<u32>,
}

/// Reads `manifest.json` in `dir`. The words for why it was refused are the app's.
pub fn read_manifest(dir: &Path) -> Result<Manifest, String> {
    let path = dir.join("manifest.json");
    let text =
        std::fs::read_to_string(&path).map_err(|err| format!("{}: {err}", path.display()))?;
    let raw: Raw =
        serde_json::from_str(&text).map_err(|err| format!("{}: {err}", path.display()))?;
    if let Some(schema) = raw.schema.as_deref()
        && schema != SCHEMA
    {
        return Err(format!("{}: {schema} is not {SCHEMA}", path.display()));
    }
    let mut sizes = raw.sizes;
    sizes.retain(|size| (1..=MAX_SIDE).contains(size));
    sizes.sort_unstable();
    sizes.dedup();
    Ok(Manifest {
        schema: raw.schema,
        id: raw.id,
        name: raw.name,
        name_ar: raw.name_ar,
        version: raw.version,
        author: raw.author,
        license: raw.license,
        based_on: raw.based_on,
        sizes,
    })
}

/// What an icon is wanted for, in the terms a pack answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Want {
    /// A folder.
    Folder,
    /// A folder that is open, or that a drop would land in.
    FolderOpen,
    /// Files of this type (lowercase, no dot), and the kind they belong to.
    Type {
        /// The extension, lowercase and without its dot.
        ext: String,
        /// What Atheer calls this kind of file.
        kind: FileKind,
    },
    /// A known folder (Downloads, Pictures...), by the id Atheer knows it by.
    Known(String),
    /// A drive.
    Drive,
}

impl Want {
    /// A file type, from its extension alone.
    pub fn of_extension(ext: &str) -> Want {
        let ext = ext.trim_start_matches('.').to_lowercase();
        Want::Type {
            kind: atheer_core::filetype::kind_for_extension(&ext),
            ext,
        }
    }
}

/// What Atheer calls a kind of file, as a pack's key names it. Pure.
pub fn kind_key(kind: FileKind) -> &'static str {
    match kind {
        FileKind::Folder => "folder",
        FileKind::Image => "image",
        FileKind::Video => "video",
        FileKind::Audio => "audio",
        FileKind::Archive => "archive",
        FileKind::Code => "code",
        FileKind::Text => "text",
        FileKind::Pdf => "pdf",
        FileKind::Document => "document",
        FileKind::Spreadsheet => "spreadsheet",
        FileKind::Presentation => "presentation",
        FileKind::Executable => "executable",
        FileKind::Shortcut => "shortcut",
        FileKind::Font => "font",
        FileKind::DiskImage => "disk-image",
        FileKind::Other => "other",
    }
}

/// The keys a pack may answer `want` with, most specific first: the one it has first is the one
/// drawn, and [`file`] ends at `file` (the pack's own fallback) for everything. Pure.
pub fn keys(want: &Want) -> Vec<String> {
    match want {
        Want::Folder => vec!["folder".to_owned(), "file".to_owned()],
        Want::FolderOpen => vec![
            "folder-open".to_owned(),
            "folder".to_owned(),
            "file".to_owned(),
        ],
        Want::Type { ext, kind } => {
            let mut keys = Vec::with_capacity(4);
            if !ext.is_empty() {
                keys.push(format!("ext:{ext}"));
            }
            keys.push(format!("kind:{}", kind_key(*kind)));
            keys.push("file".to_owned());
            keys
        }
        Want::Known(id) => vec![
            format!("known:{id}"),
            "folder".to_owned(),
            "file".to_owned(),
        ],
        Want::Drive => vec!["drive".to_owned(), "file".to_owned()],
    }
}

/// The size to draw `px` at: the smallest the pack has at or above it, or the largest it has below
/// (drawn up, rather than nothing). `None` for a pack that names no sizes. Pure.
pub fn pick(sizes: &[u32], px: u32) -> Option<u32> {
    if sizes.is_empty() {
        return None;
    }
    let above = sizes.iter().copied().filter(|size| *size >= px).min();
    above.or_else(|| sizes.iter().copied().max())
}

/// The file a pack draws `want` with, at the size [`pick`] names: `icons/<key>@<size>.svg`, the
/// first key of [`keys`] that the pack has. Pure but for asking the folder what it holds.
pub fn file(dir: &Path, sizes: &[u32], want: &Want, px: u32) -> Option<PathBuf> {
    let sizes = if sizes.is_empty() { &SIZES[..] } else { sizes };
    let size = pick(sizes, px.clamp(1, MAX_SIDE))?;
    let icons = dir.join("icons");
    for key in keys(want) {
        let path = icons.join(format!("{key}@{size}.svg"));
        if path.is_file() {
            return Some(path);
        }
        // A pack that has one size only, or a key it draws at one: the plain name.
        let plain = icons.join(format!("{key}.svg"));
        if plain.is_file() {
            return Some(plain);
        }
    }
    None
}

/// The icon a pack draws for `want`, `px` wide: `None` when it has none, so that the system's own
/// icon stays. Reads the file it draws and no other. Background thread.
pub fn lookup(dir: &Path, sizes: &[u32], want: &Want, px: u32) -> Option<Thumbnail> {
    let path = file(dir, sizes, want, px)?;
    let bytes = std::fs::read(&path).ok()?;
    render(&bytes, px)
}

/// An SVG drawn to fit a `px` square, centred, as straight-alpha RGBA.
fn render(bytes: &[u8], px: u32) -> Option<Thumbnail> {
    use resvg::{tiny_skia, usvg};
    let px = px.clamp(1, MAX_SIDE);
    let tree = usvg::Tree::from_data(bytes, &usvg::Options::default()).ok()?;
    let size = tree.size();
    let (width, height) = (size.width(), size.height());
    if !(width > 0. && height > 0.) {
        return None;
    }
    let edge = px as f32;
    let scale = (edge / width).min(edge / height);
    let transform = tiny_skia::Transform::from_scale(scale, scale)
        .post_translate((edge - width * scale) / 2., (edge - height * scale) / 2.);
    let mut pixmap = tiny_skia::Pixmap::new(px, px)?;
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    // tiny-skia keeps premultiplied colours; a thumbnail's are straight.
    let rgba = pixmap
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect();
    Some(Thumbnail {
        width: px,
        height: px,
        rgba,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_type_is_asked_for_by_its_extension_before_its_kind() {
        let keys = keys(&Want::of_extension("PDF"));
        assert_eq!(keys[0], "ext:pdf", "the extension first, lowercased");
        assert_eq!(keys[1], "kind:pdf", "then what kind of file it is");
        assert_eq!(
            keys.last().map(String::as_str),
            Some("file"),
            "then the pack's own fallback"
        );
    }

    #[test]
    fn a_folder_is_asked_for_as_a_folder_and_an_open_one_first_as_open() {
        assert_eq!(keys(&Want::Folder)[0], "folder");
        assert_eq!(keys(&Want::FolderOpen)[0], "folder-open");
        assert_eq!(
            keys(&Want::FolderOpen)[1],
            "folder",
            "an open one falls back to closed"
        );
        assert_eq!(keys(&Want::Drive)[0], "drive");
        assert_eq!(
            keys(&Want::Known("downloads".to_owned()))[0],
            "known:downloads"
        );
    }

    #[test]
    fn the_size_is_the_smallest_one_at_or_above_what_is_drawn() {
        let sizes = [16, 24, 32, 48, 256];
        assert_eq!(pick(&sizes, 20), Some(24), "drawn from the next size up");
        assert_eq!(pick(&sizes, 32), Some(32), "an exact one is itself");
        assert_eq!(pick(&sizes, 200), Some(256));
        assert_eq!(
            pick(&sizes, 512),
            Some(256),
            "nothing is drawn larger than the pack has"
        );
        assert_eq!(pick(&sizes, 1), Some(16));
        assert_eq!(pick(&[], 32), None, "a pack that names no sizes");
    }

    #[test]
    fn a_manifest_keeps_the_sizes_it_may_draw_at() {
        let text = r#"{
            "schema": "atheer.icons/1",
            "id": "papirus",
            "name": "Papirus",
            "sizes": [32, 16, 32, 0, 999]
        }"#;
        let raw: Raw = serde_json::from_str(text).expect("the manifest");
        let mut sizes = raw.sizes;
        sizes.retain(|size| (1..=MAX_SIDE).contains(size));
        sizes.sort_unstable();
        sizes.dedup();
        assert_eq!(
            sizes,
            vec![16, 32],
            "in order, once each, and none it cannot draw"
        );
    }
}
