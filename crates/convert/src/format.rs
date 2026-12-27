// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The formats a file can be turned into, and which of the three does each conversion.
//!
//! One table (`FORMATS`) holds every format Arke knows here, and the rules in [`engine_for`] decide
//! what becomes what. Same kind to same kind is the common case (PNG to WebP, MP4 to MKV, DOCX to
//! ODT); a video to its sound, and anything to PDF, are the two the rules allow across kinds.
//!
//! A format marked `written_only` is one Arke writes and never reads: AVIF and PDF. A file that
//! already is one has no conversions (there is nothing here that opens it), which is what keeps a
//! right click on a PDF from offering a list that would all fail.

use crate::Engine;

/// What a format holds, as far as converting goes: the kind decides which engine can do it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A picture: one image, or the first frame of an animated one.
    Image,
    Video,
    Audio,
    /// A word-processor document.
    Writer,
    /// A spreadsheet.
    Calc,
    /// A presentation.
    Slides,
    /// PDF, which Arke only writes.
    Pdf,
}

/// A format: what a file is saved as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    /// Stable id: what the menu, the settings and the saved state name it by.
    pub id: &'static str,
    /// The extension a file of it is written with, without the dot.
    pub ext: &'static str,
    pub kind: Kind,
    /// The other extensions files of it are named with (`.jpeg` for `.jpg`).
    pub also: &'static [&'static str],
    /// Written by Arke, never read by it: a target only.
    pub written_only: bool,
}

/// Every format a file can be, or be turned into.
pub const FORMATS: &[Format] = &[
    Format {
        id: "png",
        ext: "png",
        kind: Kind::Image,
        also: &[],
        written_only: false,
    },
    Format {
        id: "jpg",
        ext: "jpg",
        kind: Kind::Image,
        also: &["jpeg", "jpe", "jfif"],
        written_only: false,
    },
    Format {
        id: "bmp",
        ext: "bmp",
        kind: Kind::Image,
        also: &[],
        written_only: false,
    },
    Format {
        id: "gif",
        ext: "gif",
        kind: Kind::Image,
        also: &[],
        written_only: false,
    },
    Format {
        id: "tiff",
        ext: "tiff",
        kind: Kind::Image,
        also: &["tif"],
        written_only: false,
    },
    Format {
        id: "ico",
        ext: "ico",
        kind: Kind::Image,
        also: &[],
        written_only: false,
    },
    Format {
        id: "webp",
        ext: "webp",
        kind: Kind::Image,
        also: &[],
        written_only: false,
    },
    Format {
        id: "avif",
        ext: "avif",
        kind: Kind::Image,
        also: &[],
        written_only: true,
    },
    Format {
        id: "mp4",
        ext: "mp4",
        kind: Kind::Video,
        also: &["m4v"],
        written_only: false,
    },
    Format {
        id: "mkv",
        ext: "mkv",
        kind: Kind::Video,
        also: &[],
        written_only: false,
    },
    Format {
        id: "webm",
        ext: "webm",
        kind: Kind::Video,
        also: &[],
        written_only: false,
    },
    Format {
        id: "mov",
        ext: "mov",
        kind: Kind::Video,
        also: &[],
        written_only: false,
    },
    Format {
        id: "avi",
        ext: "avi",
        kind: Kind::Video,
        also: &[],
        written_only: false,
    },
    Format {
        id: "mp3",
        ext: "mp3",
        kind: Kind::Audio,
        also: &[],
        written_only: false,
    },
    Format {
        id: "wav",
        ext: "wav",
        kind: Kind::Audio,
        also: &[],
        written_only: false,
    },
    Format {
        id: "flac",
        ext: "flac",
        kind: Kind::Audio,
        also: &[],
        written_only: false,
    },
    Format {
        id: "m4a",
        ext: "m4a",
        kind: Kind::Audio,
        also: &["aac"],
        written_only: false,
    },
    Format {
        id: "ogg",
        ext: "ogg",
        kind: Kind::Audio,
        also: &["oga"],
        written_only: false,
    },
    Format {
        id: "opus",
        ext: "opus",
        kind: Kind::Audio,
        also: &[],
        written_only: false,
    },
    Format {
        id: "wma",
        ext: "wma",
        kind: Kind::Audio,
        also: &[],
        written_only: false,
    },
    Format {
        id: "docx",
        ext: "docx",
        kind: Kind::Writer,
        also: &[],
        written_only: false,
    },
    Format {
        id: "odt",
        ext: "odt",
        kind: Kind::Writer,
        also: &[],
        written_only: false,
    },
    Format {
        id: "rtf",
        ext: "rtf",
        kind: Kind::Writer,
        also: &[],
        written_only: false,
    },
    Format {
        id: "txt",
        ext: "txt",
        kind: Kind::Writer,
        also: &[],
        written_only: false,
    },
    Format {
        id: "html",
        ext: "html",
        kind: Kind::Writer,
        also: &["htm"],
        written_only: false,
    },
    Format {
        id: "md",
        ext: "md",
        kind: Kind::Writer,
        also: &["markdown"],
        written_only: false,
    },
    Format {
        id: "xlsx",
        ext: "xlsx",
        kind: Kind::Calc,
        also: &[],
        written_only: false,
    },
    Format {
        id: "ods",
        ext: "ods",
        kind: Kind::Calc,
        also: &[],
        written_only: false,
    },
    Format {
        id: "csv",
        ext: "csv",
        kind: Kind::Calc,
        also: &[],
        written_only: false,
    },
    Format {
        id: "tsv",
        ext: "tsv",
        kind: Kind::Calc,
        also: &[],
        written_only: false,
    },
    Format {
        id: "pptx",
        ext: "pptx",
        kind: Kind::Slides,
        also: &[],
        written_only: false,
    },
    Format {
        id: "odp",
        ext: "odp",
        kind: Kind::Slides,
        also: &[],
        written_only: false,
    },
    Format {
        id: "pdf",
        ext: "pdf",
        kind: Kind::Pdf,
        also: &[],
        written_only: true,
    },
];

/// What does a conversion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doer {
    /// Arke itself: nothing to download.
    Arke,
    /// One of the two programs downloaded once (`engine.rs`).
    Engine(Engine),
}

/// One format a file can become, and what does the conversion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    pub format: &'static Format,
    pub doer: Doer,
    /// It takes noticeably longer than the rest of the list on a processor without a video
    /// encoder (VP9 in WebM, AV1 in AVIF): the menu says so before it is picked.
    pub slow: bool,
}

impl Target {
    /// The engine it needs, or `None` when Arke does it by itself.
    pub const fn engine(&self) -> Option<Engine> {
        match self.doer {
            Doer::Arke => None,
            Doer::Engine(engine) => Some(engine),
        }
    }
}

/// The format files of the extension `ext` (without the dot, any case) are.
pub fn format_of(ext: &str) -> Option<&'static Format> {
    let ext = ext.trim_start_matches('.').to_lowercase();
    FORMATS
        .iter()
        .find(|format| format.ext == ext || format.also.contains(&ext.as_str()))
}

/// The format of the file named `name`.
pub fn format_of_name(name: &str) -> Option<&'static Format> {
    let (_, ext) = name.rsplit_once('.')?;
    format_of(ext)
}

/// Every format the file of `from` can be turned into, its own left out, the ones that need
/// nothing downloaded first.
pub fn targets(from: &Format) -> Vec<Target> {
    if from.written_only {
        return Vec::new();
    }
    let mut targets: Vec<Target> = FORMATS
        .iter()
        .filter(|to| to.id != from.id)
        .filter_map(|to| {
            Some(Target {
                format: to,
                doer: doer(from, to)?,
                slow: is_slow(to),
            })
        })
        .collect();
    targets.sort_by_key(|target| (rank(from, target), target.format.id));
    targets
}

/// What does `from` into `to`, or `None` when nothing here does. The three programs' own rules
/// (`builtin.rs`, `ffmpeg.rs`, `office.rs`) decide, in the order they are asked: what Arke does by
/// itself first, so a conversion that needs nothing downloaded is never sent to an engine.
fn doer(from: &Format, to: &Format) -> Option<Doer> {
    if crate::builtin::handles(from, to) {
        return Some(Doer::Arke);
    }
    if crate::ffmpeg::handles(from, to) {
        return Some(Doer::Engine(Engine::Ffmpeg));
    }
    if crate::office::handles(from, to) {
        return Some(Doer::Engine(Engine::LibreOffice));
    }
    None
}

/// What a target is worth in the list: the same kind first, then what needs nothing downloaded.
/// A file's own kind is the one a person reaches for most.
fn rank(from: &Format, target: &Target) -> (u8, u8) {
    let doer = match target.doer {
        Doer::Arke => 0,
        Doer::Engine(Engine::Ffmpeg) => 1,
        Doer::Engine(Engine::LibreOffice) => 2,
    };
    (u8::from(from.kind != target.format.kind), doer)
}

/// VP9 and AV1 are encoded by the processor alone: minutes for what the others do in seconds.
fn is_slow(to: &Format) -> bool {
    matches!(to.id, "webm" | "avif")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(from: &str) -> Vec<&'static str> {
        let format = format_of(from).expect("a format of the table");
        targets(format)
            .into_iter()
            .map(|target| target.format.id)
            .collect()
    }

    #[test]
    fn a_picture_becomes_the_other_pictures_and_a_pdf() {
        let list = ids("png");
        for id in ["jpg", "bmp", "gif", "tiff", "ico", "webp", "avif", "pdf"] {
            assert!(list.contains(&id), "{id} is offered for a png: {list:?}");
        }
        assert!(
            !list.contains(&"png"),
            "its own format is left out: {list:?}"
        );
        assert!(!list.contains(&"mp4"), "a picture is no video: {list:?}");
    }

    #[test]
    fn a_video_becomes_the_other_containers_its_sound_and_a_gif() {
        let list = ids("mp4");
        for id in [
            "mkv", "webm", "mov", "avi", "gif", "mp3", "wav", "flac", "m4a",
        ] {
            assert!(list.contains(&id), "{id} is offered for an mp4: {list:?}");
        }
        assert!(!list.contains(&"png"), "a video is no picture: {list:?}");
        assert!(!list.contains(&"pdf"));
    }

    #[test]
    fn what_arke_does_by_itself_is_marked_as_such() {
        let format = format_of("png").unwrap();
        let webp = targets(format)
            .into_iter()
            .find(|target| target.format.id == "webp")
            .expect("a webp");
        assert_eq!(webp.doer, Doer::Arke);
        assert_eq!(webp.engine(), None);
        let pdf = targets(format)
            .into_iter()
            .find(|target| target.format.id == "pdf")
            .expect("a pdf");
        assert_eq!(pdf.engine(), Some(Engine::LibreOffice));
        assert!(pdf.slow == false, "a pdf is written quickly");
    }

    #[test]
    fn a_document_becomes_pdf_and_the_other_documents() {
        let list = ids("docx");
        for id in ["pdf", "odt", "rtf", "txt", "html"] {
            assert!(list.contains(&id), "{id} is offered for a docx: {list:?}");
        }
        assert!(
            !list.contains(&"xlsx"),
            "a document is no spreadsheet: {list:?}"
        );
    }

    #[test]
    fn markdown_becomes_html_and_nothing_else() {
        assert_eq!(ids("md"), vec!["html"]);
    }

    #[test]
    fn a_spreadsheet_becomes_a_pdf_a_csv_and_the_other_sheets() {
        let list = ids("xlsx");
        for id in ["pdf", "ods", "csv"] {
            assert!(list.contains(&id), "{id} is offered for an xlsx: {list:?}");
        }
        assert!(!list.contains(&"docx"));
    }

    #[test]
    fn what_arke_never_reads_offers_nothing() {
        assert!(ids("pdf").is_empty());
        assert!(ids("avif").is_empty());
    }

    #[test]
    fn the_ones_needing_nothing_come_first() {
        let list = ids("png");
        let first_pdf = list.iter().position(|id| *id == "pdf").expect("a pdf");
        let first_avif = list.iter().position(|id| *id == "avif").expect("an avif");
        assert!(
            first_avif < first_pdf,
            "the engines keep their order: {list:?}"
        );
        assert_eq!(list[0], "bmp", "nothing to download first: {list:?}");
    }

    #[test]
    fn every_format_of_the_table_does_something() {
        // A format that is neither offered nor offers anything is one in the table for nothing.
        for format in FORMATS {
            let offered = FORMATS.iter().any(|from| {
                targets(from)
                    .iter()
                    .any(|target| target.format.id == format.id)
            });
            assert!(
                offered || !targets(format).is_empty(),
                "{} is neither a target nor a source",
                format.id
            );
        }
    }

    #[test]
    fn extensions_find_their_format() {
        assert_eq!(format_of(".JPEG").map(|f| f.id), Some("jpg"));
        assert_eq!(format_of("tif").map(|f| f.id), Some("tiff"));
        assert!(format_of_name("report.tar.gz").is_none());
        assert!(format_of("nope").is_none());
    }
}
