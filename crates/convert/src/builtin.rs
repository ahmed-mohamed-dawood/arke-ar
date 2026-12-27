// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! What Arke converts by itself: pictures between the formats the `image` crate reads and writes,
//! and the two text conversions that are a rewrite of the same text. Nothing here downloads
//! anything, so these work the moment Arke does.
//!
//! The pictures are decoded whole and written again: a PNG to JPEG keeps its pixels, a GIF gives
//! its first frame (the other frames of an animation are a video's business, and go through
//! FFmpeg), and WebP is written lossless, which is larger than a lossy one but loses nothing.

use std::io::Write as _;
use std::path::Path;

use image::{ExtendedColorType, ImageFormat};

use crate::format::{Format, Kind};
use crate::job::Failure;

/// Whether Arke itself does `from` into `to`, the same list `format::targets` puts in the menu.
pub fn handles(from: &Format, to: &Format) -> bool {
    if from.id == to.id {
        return false;
    }
    match (from.id, to.id) {
        // Pictures, by the encoders in the build. AVIF is not one of them.
        (_, "avif") => false,
        (_, "png" | "jpg" | "bmp" | "gif" | "tiff" | "ico" | "webp") => from.kind == Kind::Image,
        // The text rewrites: Markdown's one conversion, HTML's to plain text, and a
        // spreadsheet's text between the comma and the tab. Everything else is laid out by
        // LibreOffice, which reads the same files better.
        ("md", "html") => true,
        ("html", "txt") => true,
        ("csv", "tsv") | ("tsv", "csv") => true,
        _ => false,
    }
}

/// Converts `input` into `output`, which is `to`. `progress` is told 0 to 1 as it goes: a picture
/// has two steps (read, write) and the text one.
pub fn convert(
    input: &Path,
    output: &Path,
    to: &Format,
    progress: &dyn Fn(f32),
) -> Result<(), Failure> {
    match to.kind {
        Kind::Image => image(input, output, to, progress),
        _ => text(input, output, to),
    }
}

/// A picture, decoded and written again in `to`'s format.
fn image(input: &Path, output: &Path, to: &Format, progress: &dyn Fn(f32)) -> Result<(), Failure> {
    let reader = image::ImageReader::open(input)
        .map_err(|err| Failure::read(input, err))?
        .with_guessed_format()
        .map_err(|err| Failure::read(input, err))?;
    let picture = reader.decode().map_err(|err| Failure::decode(input, err))?;
    progress(0.5);
    let file = std::fs::File::create(output).map_err(|err| Failure::write(output, err))?;
    let mut out = std::io::BufWriter::new(file);
    let written = match to.id {
        "jpg" => picture
            .write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(
                &mut out, 90,
            ))
            .map_err(|err| Failure::encode(output, err)),
        "webp" => {
            let (width, height) = (picture.width(), picture.height());
            let bytes = picture.to_rgba8();
            image::codecs::webp::WebPEncoder::new_lossless(&mut out)
                .encode(bytes.as_raw(), width, height, ExtendedColorType::Rgba8)
                .map_err(|err| Failure::encode(output, err))
        }
        other => {
            let format = match other {
                "png" => ImageFormat::Png,
                "bmp" => ImageFormat::Bmp,
                "gif" => ImageFormat::Gif,
                "tiff" => ImageFormat::Tiff,
                "ico" => ImageFormat::Ico,
                _ => return Err(Failure::Unsupported),
            };
            picture
                .write_to(&mut out, format)
                .map_err(|err| Failure::encode(output, err))
        }
    };
    written?;
    out.flush().map_err(|err| Failure::write(output, err))?;
    progress(1.0);
    Ok(())
}

/// The text conversions: Markdown to HTML, HTML to text, and a spreadsheet's text between the
/// comma and the tab.
fn text(input: &Path, output: &Path, to: &Format) -> Result<(), Failure> {
    let source = read_text(input)?;
    let written = match (to.id, to.kind) {
        ("html", _) => markdown_to_html(&source),
        ("txt", _) => html_to_text(&source),
        ("csv", Kind::Calc) => delimited(&source, b',', b'\t'),
        ("tsv", Kind::Calc) => delimited(&source, b'\t', b','),
        _ => return Err(Failure::Unsupported),
    };
    std::fs::write(output, written).map_err(|err| Failure::write(output, err))
}

/// The file as text: UTF-8, or the bytes read as Windows-1256 and the like only when they aren't
/// UTF-8 at all (a CSV out of an old spreadsheet).
fn read_text(input: &Path) -> Result<String, Failure> {
    let bytes = std::fs::read(input).map_err(|err| Failure::read(input, err))?;
    match String::from_utf8(bytes) {
        Ok(text) => Ok(text),
        Err(err) => Ok(err
            .into_bytes()
            .iter()
            .map(|byte| char::from(*byte))
            .collect()),
    }
}

/// Markdown as an HTML fragment, as the file itself stands (no page around it).
fn markdown_to_html(source: &str) -> String {
    let mut options = pulldown_cmark::Options::empty();
    options.insert(pulldown_cmark::Options::ENABLE_TABLES);
    options.insert(pulldown_cmark::Options::ENABLE_STRIKETHROUGH);
    options.insert(pulldown_cmark::Options::ENABLE_TASKLISTS);
    let parser = pulldown_cmark::Parser::new_ext(source, options);
    let mut html = String::with_capacity(source.len() * 2);
    pulldown_cmark::html::push_html(&mut html, parser);
    html
}

/// The words of an HTML file, one line per line of it: the tags dropped, the entities a browser
/// would read turned back into their characters, and the scripts and styles left out (their text
/// is not what a reader wants).
fn html_to_text(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(start) = rest.find('<') {
        push_entities(&mut out, &rest[..start]);
        let Some(end) = rest[start..].find('>') else {
            break;
        };
        let tag = &rest[start + 1..start + end];
        rest = &rest[start + end + 1..];
        let name = tag
            .trim_start_matches('/')
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        // A line of its own where a browser starts one.
        if matches!(
            name.as_str(),
            "p" | "div"
                | "br"
                | "li"
                | "tr"
                | "h1"
                | "h2"
                | "h3"
                | "h4"
                | "h5"
                | "h6"
                | "title"
                | "section"
                | "article"
                | "header"
                | "footer"
        ) {
            out.push('\n');
        }
        // What a script or a style holds is not text to read: skipped whole.
        if matches!(name.as_str(), "script" | "style") && !tag.starts_with('/') {
            let close = format!("</{name}");
            if let Some(at) = rest.to_ascii_lowercase().find(&close) {
                let after = rest[at..].find('>').map_or(rest.len(), |end| at + end + 1);
                rest = &rest[after..];
            }
        }
    }
    push_entities(&mut out, rest);
    tidy_lines(&out)
}

/// The text with the entities a browser reads turned back into characters, appended to `out`.
fn push_entities(out: &mut String, text: &str) {
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        let Some(end) = tail.find(';').filter(|end| *end <= 10) else {
            out.push('&');
            rest = &tail[1..];
            continue;
        };
        let entity = &tail[1..end];
        let turned = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            _ => entity
                .strip_prefix('#')
                .and_then(|digits| {
                    if let Some(hex) = digits.strip_prefix(['x', 'X']) {
                        u32::from_str_radix(hex, 16).ok()
                    } else {
                        digits.parse::<u32>().ok()
                    }
                })
                .and_then(char::from_u32),
        };
        match turned {
            Some(character) => {
                out.push(character);
                rest = &tail[end + 1..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
}

/// The lines of `text` without the blank ones a page is full of, each trimmed, and the run of them
/// kept in order.
fn tidy_lines(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut blank = true;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            blank = true;
            continue;
        }
        if !blank {
            out.push('\n');
        }
        out.push_str(line);
        blank = false;
    }
    out.push('\n');
    out
}

/// A comma- or tab-separated file rewritten with the other separator, quotes kept where they are
/// needed and dropped where they aren't.
fn delimited(source: &str, from: u8, to: u8) -> String {
    let separator = char::from(to);
    let mut out = String::with_capacity(source.len());
    for record in records(source, from) {
        let line: Vec<String> = record
            .iter()
            .map(|field| quote_if_needed(field, separator))
            .collect();
        out.push_str(&line.join(&separator.to_string()));
        out.push_str(if source.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        });
    }
    out
}

/// The records of a delimited file: fields split on `separator`, quotes read the way a spreadsheet
/// reads them (a doubled quote inside a quoted field is one quote, a separator inside quotes is
/// part of the field).
fn records(source: &str, separator: u8) -> Vec<Vec<String>> {
    let bytes = source.as_bytes();
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut at_field_start = true;
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if quoted {
            if byte == b'"' {
                if bytes.get(index + 1) == Some(&b'"') {
                    field.push('"');
                    index += 2;
                    continue;
                }
                quoted = false;
                index += 1;
                continue;
            }
            field.push(char::from(byte));
            index += 1;
            continue;
        }
        match byte {
            b'"' if at_field_start => {
                quoted = true;
                at_field_start = false;
            }
            b'\r' => {}
            b'\n' => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
                at_field_start = true;
            }
            byte if byte == separator => {
                row.push(std::mem::take(&mut field));
                at_field_start = true;
            }
            byte => {
                field.push(char::from(byte));
                at_field_start = false;
            }
        }
        index += 1;
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

/// `field` quoted when it holds the separator, a quote or a line break, and plain otherwise.
fn quote_if_needed(field: &str, separator: char) -> String {
    let needs = field.contains(separator)
        || field.contains('"')
        || field.contains('\n')
        || field.contains('\r')
        || field.trim() != field;
    if needs {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join("arke-convert-builtin").join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_png_becomes_a_jpeg_a_bmp_and_a_webp() {
        let dir = scratch("pictures");
        let png = dir.join("in.png");
        let picture = image::RgbaImage::from_pixel(4, 3, image::Rgba([200, 40, 10, 255]));
        picture.save(&png).unwrap();
        for id in ["jpg", "bmp", "gif", "tiff", "ico", "webp"] {
            let to = crate::format::format_of(id).unwrap();
            let out = dir.join(format!("out.{id}"));
            convert(&png, &out, to, &|_| {}).unwrap();
            let back = image::ImageReader::open(&out)
                .unwrap()
                .with_guessed_format()
                .unwrap()
                .decode()
                .unwrap();
            assert_eq!((back.width(), back.height()), (4, 3), "{id}");
            std::fs::remove_file(&out).unwrap();
        }
        std::fs::remove_file(&png).unwrap();
    }

    #[test]
    fn markdown_becomes_html() {
        let html = markdown_to_html("# Title\n\nSome *words* and `code`.\n");
        assert!(html.contains("<h1>Title</h1>"), "{html}");
        assert!(html.contains("<em>words</em>"), "{html}");
        assert!(html.contains("<code>code</code>"), "{html}");
    }

    #[test]
    fn html_becomes_the_words_of_it() {
        let text = html_to_text(
            "<html><head><style>p { color: red }</style><title>Report</title></head>\
             <body><p>First &amp; second</p><p>Third &#1610;&#1575;</p>\
             <script>var x = 1;</script></body></html>",
        );
        assert!(text.contains("Report"), "{text}");
        assert!(text.contains("First & second"), "{text}");
        assert!(text.contains("Third يا"), "{text}");
        assert!(!text.contains("color: red"), "{text}");
        assert!(!text.contains("var x"), "{text}");
    }

    #[test]
    fn a_comma_file_becomes_a_tab_file_and_back() {
        let csv = "name,note\r\nAhmed,\"a, b\"\r\nSara,plain\r\n";
        let tsv = delimited(csv, b',', b'\t');
        assert_eq!(tsv, "name\tnote\r\nAhmed\ta, b\r\nSara\tplain\r\n");
        let back = delimited(&tsv, b'\t', b',');
        assert_eq!(back, "name,note\r\nAhmed,\"a, b\"\r\nSara,plain\r\n");
    }

    #[test]
    fn a_quote_inside_a_field_is_kept() {
        let csv = "a,\"say \"\"hi\"\"\"\n";
        // A field holding a quote is written quoted again: the tab file has to read back the same.
        assert_eq!(delimited(csv, b',', b'\t'), "a\t\"say \"\"hi\"\"\"\n");
    }

    #[test]
    fn what_arke_does_not_do_itself_is_refused() {
        let of = |id| crate::format::format_of(id).unwrap();
        assert!(!handles(of("png"), of("avif")));
        assert!(!handles(of("mp4"), of("mkv")));
        assert!(!handles(of("docx"), of("pdf")));
        assert!(!handles(of("docx"), of("txt")), "LibreOffice reads a docx");
        assert!(
            !handles(of("png"), of("png")),
            "the same format is no conversion"
        );
        assert!(handles(of("png"), of("webp")));
        assert!(handles(of("md"), of("html")));
        assert!(handles(of("html"), of("txt")));
        assert!(handles(of("csv"), of("tsv")));
    }
}
