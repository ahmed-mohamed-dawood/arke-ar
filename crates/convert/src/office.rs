// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! What LibreOffice is asked to do. One program, `soffice.exe`, with `--convert-to`: it opens the
//! file the way its own window would, and saves it in the format named. That is the only way to a
//! PDF that looks like the document did, and the only reader here for the formats Word, Excel and
//! PowerPoint write.
//!
//! Two things make it usable from a background thread:
//! - `--headless` and the flags that keep it from showing anything, restoring a session, or
//!   checking for another copy already running.
//! - A profile folder of its own (`-env:UserInstallation`), so it never locks, changes or reads the
//!   profile of a LibreOffice the user has open.
//!
//! It writes the result under the input's own name with the new extension, which may be a name
//! already taken in the folder the file is in. So it writes into a folder of Arke's, and the file
//! is moved to the name that was free once the conversion is done (`job.rs`).

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::format::{Format, Kind};

/// Whether LibreOffice does `from` into `to`.
pub fn handles(from: &Format, to: &Format) -> bool {
    // It has no Markdown reader or writer, and its spreadsheet reader takes a tab-separated file
    // for one long column of text: neither end of those is a conversion, so neither is offered.
    if matches!(from.id, "md" | "tsv") || matches!(to.id, "md" | "tsv") {
        return false;
    }
    match (from.kind, to.kind) {
        (Kind::Writer | Kind::Calc | Kind::Slides, Kind::Writer | Kind::Calc | Kind::Slides) => {
            from.kind == to.kind
        }
        (Kind::Image | Kind::Writer | Kind::Calc | Kind::Slides, Kind::Pdf) => true,
        _ => false,
    }
}

/// The filter `--convert-to` takes for `to`: the format's name as LibreOffice knows it, and for the
/// Office formats the writer that reads and writes them.
pub fn filter(to: &Format) -> &'static str {
    match to.id {
        "pdf" => "pdf",
        "docx" => "docx:MS Word 2007 XML",
        "odt" => "odt:writer8",
        "rtf" => "rtf:Rich Text Format",
        "txt" => "txt:Text",
        "html" => "html:HTML (StarWriter)",
        "xlsx" => "xlsx:Calc MS Excel 2007 XML",
        "ods" => "ods:calc8",
        "csv" => "csv:Text - txt - csv (StarCalc)",
        "pptx" => "pptx:Impress MS PowerPoint 2007 XML",
        "odp" => "odp:impress8",
        // Anything else is a bug in the table, not a format to guess at.
        _ => "",
    }
}

/// The arguments that convert `input` into `out_dir`, without the program itself.
pub fn args(profile: &Path, out_dir: &Path, input: &Path, filter: &str) -> Vec<OsString> {
    let profile = format!("-env:UserInstallation={}", file_uri(profile));
    [
        "--headless",
        "--invisible",
        "--norestore",
        "--nolockcheck",
        "--nodefault",
        "--nofirststartwizard",
        &profile,
        "--convert-to",
        filter,
        "--outdir",
    ]
    .iter()
    .map(OsString::from)
    .chain(std::iter::once(out_dir.as_os_str().into()))
    .chain(std::iter::once(input.as_os_str().into()))
    .collect()
}

/// Where LibreOffice writes the converted file: the input's name with the target's extension, in
/// `out_dir`.
pub fn written(out_dir: &Path, input: &Path, to: &Format) -> PathBuf {
    let stem = input
        .file_stem()
        .map_or_else(|| "converted".into(), |stem| stem.to_os_string());
    let mut name = stem;
    name.push(".");
    name.push(to.ext);
    out_dir.join(name)
}

/// `path` as a `file:///` address, which is what LibreOffice's profile flag takes: forward
/// slashes, and the characters that would end the address written as `%XX`.
pub fn file_uri(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let mut uri = String::with_capacity(text.len() + 8);
    uri.push_str("file://");
    if !text.starts_with('/') {
        uri.push('/');
    }
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' | b':' => {
                uri.push(char::from(byte));
            }
            _ => {
                use std::fmt::Write as _;
                let _ = write!(uri, "%{byte:02X}");
            }
        }
    }
    uri
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::format_of;

    #[test]
    fn a_document_becomes_a_pdf_through_the_pdf_filter() {
        let args = args(
            Path::new(r"C:\Temp\profile"),
            Path::new(r"C:\Temp\out"),
            Path::new(r"C:\Users\Ahmed\report.docx"),
            filter(format_of("pdf").unwrap()),
        );
        let text: Vec<String> = args
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert!(text.contains(&"--headless".to_owned()), "{text:?}");
        assert!(text.contains(&"--convert-to".to_owned()), "{text:?}");
        assert!(text.contains(&"pdf".to_owned()), "{text:?}");
        assert!(
            text.iter()
                .any(|arg| arg == "-env:UserInstallation=file:///C:/Temp/profile"),
            "{text:?}"
        );
        assert_eq!(
            text.last().map(String::as_str),
            Some(r"C:\Users\Ahmed\report.docx")
        );
    }

    #[test]
    fn every_office_format_has_a_filter() {
        for format in crate::format::FORMATS {
            if !handles(format_of("docx").unwrap(), format)
                && !handles(format_of("xlsx").unwrap(), format)
                && !handles(format_of("pptx").unwrap(), format)
            {
                continue;
            }
            assert!(!filter(format).is_empty(), "{} has no filter", format.id);
        }
    }

    #[test]
    fn the_converted_file_is_named_after_the_input() {
        let written = written(
            Path::new("/out"),
            Path::new("/in/My Report.docx"),
            format_of("pdf").unwrap(),
        );
        assert_eq!(written, Path::new("/out/My Report.pdf"));
    }

    #[test]
    fn a_profile_path_becomes_an_address() {
        assert_eq!(
            file_uri(Path::new(r"C:\Users\Ahmed Dawood\AppData\Local\Arke")),
            "file:///C:/Users/Ahmed%20Dawood/AppData/Local/Arke"
        );
        assert_eq!(file_uri(Path::new("/tmp/a b")), "file:///tmp/a%20b");
    }
}
