// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! "Convert to": the formats the file picked can become, and the one row that opens the list
//! (`conversion.rs` does the work).
//!
//! The list is the file's own: a PNG is offered JPEG, WebP, BMP and the rest, never MP4; a video
//! is offered the other containers, its sound on its own, and a GIF; a document is offered the
//! other documents and a PDF. Its own format is never in the list, because converting a file into
//! what it already is would only make a copy with another name.
//!
//! The list is worked out when the menu is built, from the file's name alone, so nothing is read
//! from the disk to draw it. A format whose engine isn't installed is still in the list: picking it
//! says the download is the first time only. Hiding it would leave a menu that says nothing about
//! what the file can become.

use std::path::{Path, PathBuf};

use gpui::SharedString;
use rust_i18n::t;

use super::{MenuCommand, MenuEntry, lab};
use crate::assets::Icon;

/// Adds "Convert to" to `entries` (a single file's menu) and returns whether it did. Nothing is
/// added when the setting is off, when more than one item is picked, for a folder, or for a format
/// there is nothing to convert into.
pub(super) fn add_row(
    entries: &mut Vec<MenuEntry>,
    targets: &[(PathBuf, bool)],
    cx: &gpui::App,
) -> bool {
    if !crate::conversion::enabled(cx) || !crate::conversion::available() {
        return false;
    }
    // One file, not a folder: a conversion makes a file out of a file.
    let Some((path, false)) = targets.first() else {
        return false;
    };
    if targets.len() > 1 {
        return false;
    }
    let Some(row) = submenu(path) else {
        return false;
    };
    // Before the archive commands, where what is done to a file ends and what is done with its
    // content begins; the last row when the menu has no archive commands (a search result).
    let at = entries
        .iter()
        .position(|entry| {
            matches!(entry, MenuEntry::Item(item) if matches!(item.command, MenuCommand::Compress))
        })
        .unwrap_or(entries.len());
    entries.insert(at, row);
    true
}

/// The "Convert to" row of `path`, or `None` when nothing here converts it.
fn submenu(path: &Path) -> Option<MenuEntry> {
    let name = path.file_name()?.to_string_lossy().into_owned();
    let format = arke_convert::format_of_name(&name)?;
    let targets = arke_convert::targets(format);
    if targets.is_empty() {
        return None;
    }
    let mut children: Vec<MenuEntry> = targets
        .iter()
        .map(|target| {
            let mut label = target.format.id.to_uppercase();
            // What takes minutes rather than seconds says so before it is picked: VP9 in WebM and
            // AV1 in AVIF are encoded by the processor alone.
            if target.slow {
                label.push_str(&t!("menu.convert_slow"));
            }
            super::item(
                lab(label_key(target.format.id), SharedString::from(label)),
                None,
                MenuCommand::ConvertTo(target.format.id),
            )
        })
        .collect();
    super::decorate(&mut children);
    Some(MenuEntry::Submenu {
        label: t!("menu.convert_to").into(),
        access: None,
        enabled: true,
        icon: None,
        glyph: Some(Icon::Refresh),
        children,
        shell: false,
        lazy: None,
        // Not one of the submenus Settings › Context menu arranges: it is a row of the menu, and
        // the switch that shows it is the one in Settings › Files › Libraries.
        key: None,
        pin: None,
    })
}

/// A stable name for a row's label: the access key and the search read it, and two formats never
/// share one. The ids are the table's own `&'static str`, so the names are too.
fn label_key(id: &'static str) -> &'static str {
    match id {
        "png" => "convert_png",
        "jpg" => "convert_jpg",
        "bmp" => "convert_bmp",
        "gif" => "convert_gif",
        "tiff" => "convert_tiff",
        "ico" => "convert_ico",
        "webp" => "convert_webp",
        "avif" => "convert_avif",
        "mp4" => "convert_mp4",
        "mkv" => "convert_mkv",
        "webm" => "convert_webm",
        "mov" => "convert_mov",
        "avi" => "convert_avi",
        "mp3" => "convert_mp3",
        "wav" => "convert_wav",
        "flac" => "convert_flac",
        "m4a" => "convert_m4a",
        "ogg" => "convert_ogg",
        "opus" => "convert_opus",
        "wma" => "convert_wma",
        "docx" => "convert_docx",
        "odt" => "convert_odt",
        "rtf" => "convert_rtf",
        "txt" => "convert_txt",
        "html" => "convert_html",
        "md" => "convert_md",
        "xlsx" => "convert_xlsx",
        "ods" => "convert_ods",
        "csv" => "convert_csv",
        "tsv" => "convert_tsv",
        "pptx" => "convert_pptx",
        "odp" => "convert_odp",
        "pdf" => "convert_pdf",
        _ => "convert_other",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(path: &str) -> Vec<String> {
        let row = submenu(Path::new(path)).expect("a row");
        let MenuEntry::Submenu { children, .. } = row else {
            panic!("a submenu");
        };
        children
            .iter()
            .filter_map(|entry| match entry {
                MenuEntry::Item(item) => Some(item.label.to_string()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_picture_is_offered_the_other_pictures() {
        let labels = labels(r"C:\photos\holiday.png");
        assert!(
            labels.iter().any(|label| label.starts_with("WEBP")),
            "{labels:?}"
        );
        assert!(
            !labels.iter().any(|label| label.starts_with("PNG")),
            "{labels:?}"
        );
        assert!(
            !labels.iter().any(|label| label.starts_with("MP4")),
            "{labels:?}"
        );
    }

    #[test]
    fn a_file_nothing_converts_has_no_row() {
        assert!(submenu(Path::new("notes.unknownext")).is_none());
        assert!(submenu(Path::new("no-extension")).is_none());
    }

    #[test]
    fn the_slow_ones_say_so() {
        let labels = labels("clip.mp4");
        let webm = labels
            .iter()
            .find(|label| label.starts_with("WEBM"))
            .expect("a webm row");
        assert_ne!(webm, "WEBM", "the slow ones are marked: {labels:?}");
    }

    #[test]
    fn every_row_runs_a_conversion_of_its_own_format() {
        let row = submenu(Path::new("report.docx")).expect("a row");
        let MenuEntry::Submenu { children, .. } = row else {
            panic!("a submenu");
        };
        for entry in children {
            let MenuEntry::Item(item) = entry else {
                panic!("a row");
            };
            let MenuCommand::ConvertTo(id) = item.command else {
                panic!("a conversion");
            };
            assert!(arke_convert::format_of(id).is_some(), "{id}");
        }
    }
}
