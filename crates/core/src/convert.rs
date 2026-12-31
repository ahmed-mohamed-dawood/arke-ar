// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Converting a file to another format: an image to another image or to a PDF, a PDF to its text,
//! text to a PDF (Filee, the light one).
//!
//! Everything here takes bytes and gives bytes back: the app reads the file, writes what comes
//! out beside it, and runs this on a background thread (`crate::convert_dialog` in the app).
//!
//! Only what the build already carries is used: `image` decodes and encodes the pictures,
//! `lopdf` writes the PDFs, and [`crate::pdf_text`] reads a PDF's text back. That sets what is
//! possible, and what isn't:
//!
//! - A PDF is never drawn back into a picture: that needs a rasteriser (pdfium, MuPDF), which the
//!   build doesn't have.
//! - A PDF made here sets its text in a standard font (Helvetica, WinAnsi), so only the characters
//!   that font carries go in. A text with Arabic, Hebrew or CJK letters is refused
//!   ([`Error::NotRepresentable`]) instead of being written as blanks or as loose, unjoined
//!   letters: a PDF with the right pages and wrong words is worse than no PDF.
//! - A JPEG picture goes into a PDF as it is, its own compression kept (no second round of lossy
//!   encoding); every other picture is deflated, losslessly.
//! - A text file's encoding is detected the way the preview detects it ([`atheer_formats::text`]),
//!   and the system's code page decodes the rest.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};
use thiserror::Error;

/// What a file is, for converting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A picture `image` decodes: PNG, JPEG, WebP, BMP, GIF, TIFF, ICO.
    Image,
    /// A PDF.
    Pdf,
    /// Text the reader shows as text.
    Text,
}

/// A format a file can be converted to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// PNG, lossless, transparency kept.
    Png,
    /// JPEG, lossy, no transparency.
    Jpeg,
    /// WebP.
    Webp,
    /// BMP, no transparency.
    Bmp,
    /// TIFF.
    Tiff,
    /// GIF.
    Gif,
    /// A PDF: a page per picture, or the text set on pages.
    Pdf,
    /// The text of a PDF, or of a text file, as UTF-8 with CRLF line ends.
    Txt,
}

impl Target {
    /// The extension the converted file is given.
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Webp => "webp",
            Self::Bmp => "bmp",
            Self::Tiff => "tiff",
            Self::Gif => "gif",
            Self::Pdf => "pdf",
            Self::Txt => "txt",
        }
    }
}

/// What the pictures are, by extension: everything `image` is built with.
const IMAGE_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "jfif", "webp", "bmp", "gif", "tif", "tiff", "ico",
];

/// What counts as text: what the reader opens as text rather than as a format of its own.
const TEXT_EXTENSIONS: &[&str] = &[
    "txt", "text", "md", "markdown", "log", "csv", "tsv", "json", "xml", "html", "htm", "css",
    "js", "ts", "ini", "cfg", "conf", "toml", "yml", "yaml", "srt", "vtt",
];

/// The formats a picture can be converted to, in the order the panel lists them.
const IMAGE_TARGETS: &[Target] = &[
    Target::Png,
    Target::Jpeg,
    Target::Webp,
    Target::Bmp,
    Target::Tiff,
    Target::Gif,
    Target::Pdf,
];

/// The formats a PDF can be converted to.
const PDF_TARGETS: &[Target] = &[Target::Txt];

/// The formats a text file can be converted to.
const TEXT_TARGETS: &[Target] = &[Target::Pdf];

/// What `path` is, for converting; `None` for a file that isn't one of the three kinds.
pub fn kind_of(path: &Path) -> Option<Kind> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    let extension = extension.as_str();
    if IMAGE_EXTENSIONS.contains(&extension) {
        Some(Kind::Image)
    } else if extension == "pdf" {
        Some(Kind::Pdf)
    } else if TEXT_EXTENSIONS.contains(&extension) {
        Some(Kind::Text)
    } else {
        None
    }
}

/// The kind all of `paths` are, or `None` when they aren't all one kind of convertible file. The
/// panel offers the formats that can be made from every one of them, so a mixed selection has
/// nothing to offer and no row for it.
pub fn shared_kind(paths: &[PathBuf]) -> Option<Kind> {
    let first = kind_of(paths.first()?)?;
    paths
        .iter()
        .all(|path| kind_of(path) == Some(first))
        .then_some(first)
}

/// The formats `kind` can be converted to, in the order the panel lists them.
pub fn targets(kind: Kind) -> &'static [Target] {
    match kind {
        Kind::Image => IMAGE_TARGETS,
        Kind::Pdf => PDF_TARGETS,
        Kind::Text => TEXT_TARGETS,
    }
}

/// The page a PDF made here is set on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PageSize {
    /// A4, 595 × 842 points.
    #[default]
    A4,
    /// US Letter, 612 × 792 points.
    Letter,
    /// The picture's own size, at 72 pixels to the inch: a page with no margin, for a picture.
    Image,
}

/// What a conversion is asked for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// The page of a PDF made here.
    pub page: PageSize,
    /// Pictures are shrunk to fit this many pixels on their longer side; `None` keeps their size.
    pub max_side: Option<u32>,
}

/// Why a conversion didn't happen.
#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
pub enum Error {
    /// The file could not be read, or what was converted could not be written.
    #[error("the file could not be read or written")]
    Io,
    /// The bytes are not a picture `image` decodes, or the target can't hold the one it is.
    #[error("the picture could not be read, or written in that format")]
    Image,
    /// The PDF holds no text: its pages are pictures, or they are empty.
    #[error("the PDF has no text in it")]
    NoText,
    /// The text has characters the standard PDF font doesn't carry (Arabic, CJK, ...).
    #[error("the text has characters a PDF cannot carry yet")]
    NotRepresentable,
    /// There was nothing to convert.
    #[error("there was nothing to convert")]
    Empty,
    /// The target isn't one this kind of file can be made into.
    #[error("that format cannot be made from this file")]
    Unsupported,
}

/// Converts `bytes`, a file of `kind`, into `target`. `legacy` decodes the system code page, as
/// the preview's reader does ([`atheer_formats::text::decode_text`]).
pub fn convert(
    bytes: &[u8],
    kind: Kind,
    target: Target,
    options: &Options,
    legacy: &dyn Fn(&[u8]) -> String,
) -> Result<Vec<u8>, Error> {
    if bytes.is_empty() {
        return Err(Error::Empty);
    }
    match (kind, target) {
        (Kind::Image, Target::Pdf) => pdf_from_images(&[bytes], options),
        (Kind::Image, _) => image_to_image(bytes, target, options.max_side),
        (Kind::Pdf, Target::Txt) => text_of_pdf(bytes),
        (Kind::Text, Target::Pdf) => {
            let text = atheer_formats::text::decode_text(bytes, legacy)
                .map(|(text, _)| text)
                .ok_or(Error::Io)?;
            pdf_from_text(&text, options.page)
        }
        _ => Err(Error::Unsupported),
    }
}

/// One PDF with a page per picture, in the order given: what a batch of pictures becomes.
pub fn pdf_from_images(images: &[&[u8]], options: &Options) -> Result<Vec<u8>, Error> {
    if images.is_empty() {
        return Err(Error::Empty);
    }
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let mut kids: Vec<Object> = Vec::new();
    for bytes in images {
        let (width, height, image_id) = add_picture(&mut doc, bytes, options.max_side)?;
        let (page_w, page_h) = page_of(options.page, width, height);
        let margin = if options.page == PageSize::Image {
            0.0
        } else {
            PAGE_MARGIN
        };
        let (draw_w, draw_h) = fit(width, height, page_w - 2.0 * margin, page_h - 2.0 * margin);
        let x = (page_w - draw_w) / 2.0;
        let y = (page_h - draw_h) / 2.0;
        let content = format!(
            "q\n{} 0 0 {} {} {} cm\n/Im0 Do\nQ\n",
            number(draw_w),
            number(draw_h),
            number(x),
            number(y)
        );
        let content_id = doc.add_object(Stream::new(Dictionary::new(), content.into_bytes()));
        let page = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![
                Object::Integer(0),
                Object::Integer(0),
                Object::Real(page_w),
                Object::Real(page_h),
            ],
            "Resources" => dictionary! { "XObject" => dictionary! { "Im0" => image_id } },
            "Contents" => content_id,
        });
        kids.push(page.into());
    }
    let count = i64::try_from(kids.len()).unwrap_or(i64::MAX);
    let _ = doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => kids,
            "Count" => count,
        }),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog);
    let mut out = Vec::new();
    doc.save_to(&mut out).map_err(|_why| Error::Io)?;
    Ok(out)
}

/// Margin of a PDF page, in points, around what is drawn on it.
const PAGE_MARGIN: f32 = 36.0;

/// Text set on a page: its size and the space between two lines, in points.
const TEXT_SIZE: f32 = 11.0;
/// See [`TEXT_SIZE`].
const TEXT_LEADING: f32 = 15.0;
/// Margin of a page of text, in points.
const TEXT_MARGIN: f32 = 56.0;
/// Characters a line of text holds before it is cut: Helvetica's letters average half their size
/// wide, so this is what fits between the margins at [`TEXT_SIZE`] on A4.
const LINE_CHARS: usize = 84;

/// `text` set on pages: A4 or Letter, Helvetica at [`TEXT_SIZE`], the lines cut at [`LINE_CHARS`].
fn pdf_from_text(text: &str, page: PageSize) -> Result<Vec<u8>, Error> {
    let (page_w, page_h) = match page {
        PageSize::Letter => (612.0, 792.0),
        // A text has no size of its own: "the picture's own size" is A4's here.
        PageSize::A4 | PageSize::Image => (595.0, 842.0),
    };
    let mut pages: Vec<String> = Vec::new();
    let mut stream = String::new();
    let mut y = page_h - TEXT_MARGIN;
    let _ = write!(
        stream,
        "BT\n/F1 {} Tf\n{} TL\n{} {} Td\n",
        number(TEXT_SIZE),
        number(TEXT_LEADING),
        number(TEXT_MARGIN),
        number(y)
    );
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        for piece in wrap(line, LINE_CHARS) {
            if y < TEXT_MARGIN + TEXT_LEADING {
                stream.push_str("ET\n");
                pages.push(std::mem::take(&mut stream));
                y = page_h - TEXT_MARGIN;
                let _ = write!(
                    stream,
                    "BT\n/F1 {} Tf\n{} TL\n{} {} Td\n",
                    number(TEXT_SIZE),
                    number(TEXT_LEADING),
                    number(TEXT_MARGIN),
                    number(y)
                ));
            }
            stream.push_str(&hex_string(&piece)?);
            stream.push_str(" Tj\nT*\n");
            y -= TEXT_LEADING;
        }
    }
    stream.push_str("ET\n");
    pages.push(stream);
    let mut doc = Document::with_version("1.5");
    let font = doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica",
        "Encoding" => "WinAnsiEncoding",
    });
    let pages_id = doc.new_object_id();
    let mut kids: Vec<Object> = Vec::new();
    for stream in pages {
        let content = doc.add_object(Stream::new(Dictionary::new(), stream.into_bytes()));
        let page = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![
                Object::Integer(0),
                Object::Integer(0),
                Object::Real(page_w),
                Object::Real(page_h),
            ],
            "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
            "Contents" => content,
        });
        kids.push(page.into());
    }
    let count = i64::try_from(kids.len()).unwrap_or(i64::MAX);
    let _ = doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => kids,
            "Count" => count,
        }),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog);
    let mut out = Vec::new();
    doc.save_to(&mut out).map_err(|_why| Error::Io)?;
    Ok(out)
}

/// `line` cut into pieces of at most `width` characters, at a space where there is one, so a long
/// line stays on the page. An empty line is one empty piece, which keeps its height.
fn wrap(line: &str, width: usize) -> Vec<String> {
    let chars: Vec<char> = line.chars().collect();
    let mut pieces = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        let end = (at + width).min(chars.len());
        let mut cut = end;
        if end < chars.len()
            && let Some(space) = chars[at..end].iter().rposition(|c| *c == ' ')
        {
            cut = at + space;
        }
        // A single word longer than the line is cut where it ends; the space the break took is
        // dropped, as a line never starts with one.
        if cut == at {
            cut = end;
        }
        pieces.push(chars[at..cut].iter().collect::<String>());
        at = cut;
        while at < chars.len() && chars[at] == ' ' {
            at += 1;
        }
    }
    if pieces.is_empty() {
        pieces.push(String::new());
    }
    pieces
}

/// `text` as the hex string a PDF sets: its WinAnsi bytes, `Error::NotRepresentable` for a
/// character the encoding doesn't carry. Hex, so nothing in the text has to be escaped.
fn hex_string(text: &str) -> Result<String, Error> {
    let mut out = String::with_capacity(text.len() * 2 + 2);
    out.push('<');
    for c in text.chars() {
        let byte = winansi(c).ok_or(Error::NotRepresentable)?;
        let _ = write!(out, "{byte:02X}");
    }
    out.push('>');
    Ok(out)
}

/// The byte `c` has in WinAnsi, the encoding a PDF's standard font is read with; `None` for a
/// character it doesn't carry, which is every script but the Latin one.
fn winansi(c: char) -> Option<u8> {
    match c {
        '\t' => Some(b' '),
        // Printable ASCII, and Latin-1's own letters and symbols (é, ñ, £, °, ...), which WinAnsi
        // keeps where Latin-1 has them.
        ' '..='~' | '\u{A0}'..='\u{FF}' => Some(c as u8),
        // The marks a text file usually has, which WinAnsi keeps in 0x80–0x9F.
        '\u{20AC}' => Some(0x80),
        '\u{201A}' => Some(0x82),
        '\u{0192}' => Some(0x83),
        '\u{201E}' => Some(0x84),
        '\u{2026}' => Some(0x85),
        '\u{2020}' => Some(0x86),
        '\u{2021}' => Some(0x87),
        '\u{02C6}' => Some(0x88),
        '\u{2030}' => Some(0x89),
        '\u{0160}' => Some(0x8A),
        '\u{2039}' => Some(0x8B),
        '\u{0152}' => Some(0x8C),
        '\u{017D}' => Some(0x8E),
        '\u{2018}' => Some(0x91),
        '\u{2019}' => Some(0x92),
        '\u{201C}' => Some(0x93),
        '\u{201D}' => Some(0x94),
        '\u{2022}' => Some(0x95),
        '\u{2013}' => Some(0x96),
        '\u{2014}' => Some(0x97),
        '\u{02DC}' => Some(0x98),
        '\u{2122}' => Some(0x99),
        '\u{0161}' => Some(0x9A),
        '\u{203A}' => Some(0x9B),
        '\u{0153}' => Some(0x9C),
        '\u{017E}' => Some(0x9E),
        '\u{0178}' => Some(0x9F),
        _ => None,
    }
}

/// A number as a PDF's content stream writes it.
fn number(value: f32) -> String {
    format!("{value:.2}")
}

/// The text of `bytes`, a PDF, a line at a time; `Error::NoText` when it holds none.
fn text_of_pdf(bytes: &[u8]) -> Result<Vec<u8>, Error> {
    let mut lines: Vec<String> = Vec::new();
    crate::pdf_text::search_text(bytes, &mut || false, &mut |line| {
        lines.push(line.to_owned());
        None::<()>
    });
    if lines.is_empty() {
        return Err(Error::NoText);
    }
    Ok(lines.join("\r\n").into_bytes())
}

/// `bytes`, a picture, written in `target`; `Error::Image` when it can't be read or written.
fn image_to_image(bytes: &[u8], target: Target, max_side: Option<u32>) -> Result<Vec<u8>, Error> {
    let mut picture = crate::thumbs::load_any_image(bytes).map_err(|_why| Error::Image)?;
    if let Some(max) = max_side {
        let (width, height) = (picture.width(), picture.height());
        if width > max || height > max {
            picture = picture.resize(max, max, image::imageops::FilterType::Lanczos3);
        }
    }
    let format = match target {
        Target::Png => image::ImageFormat::Png,
        Target::Jpeg => image::ImageFormat::Jpeg,
        Target::Webp => image::ImageFormat::WebP,
        Target::Bmp => image::ImageFormat::Bmp,
        Target::Tiff => image::ImageFormat::Tiff,
        Target::Gif => image::ImageFormat::Gif,
        _ => return Err(Error::Unsupported),
    };
    // Neither of these carries transparency: it goes, rather than the write failing.
    if matches!(target, Target::Jpeg | Target::Bmp) && picture.color().has_alpha() {
        picture = image::DynamicImage::ImageRgb8(picture.to_rgb8());
    }
    let mut out = Vec::new();
    picture
        .write_to(&mut std::io::Cursor::new(&mut out), format)
        .map_err(|_why| Error::Image)?;
    Ok(out)
}

/// Puts a picture in `doc` as an image XObject: its width, its height and its id.
///
/// A JPEG goes in as it is, its own compression kept. Everything else is decoded (shrunk first
/// when `max_side` asks for it) and deflated.
fn add_picture(
    doc: &mut Document,
    bytes: &[u8],
    max_side: Option<u32>,
) -> Result<(u32, u32, ObjectId), Error> {
    if max_side.is_none()
        && let Some((width, height, components)) = jpeg_header(bytes)
    {
        let mut dict = dictionary! {
            "Type" => "XObject",
            "Subtype" => "Image",
            "Width" => i64::from(width),
            "Height" => i64::from(height),
            "ColorSpace" => color_space(components),
            "BitsPerComponent" => Object::Integer(8),
            "Filter" => "DCTDecode",
        };
        // A CMYK JPEG keeps its four inks, which PDF reads the other way round by default.
        if components == 4 {
            dict.set(
                "Decode",
                Object::Array(vec![
                    Object::Integer(1),
                    Object::Integer(0),
                    Object::Integer(1),
                    Object::Integer(0),
                    Object::Integer(1),
                    Object::Integer(0),
                    Object::Integer(1),
                    Object::Integer(0),
                ]),
            );
        }
        let id = doc.add_object(Stream::new(dict, bytes.to_vec()));
        return Ok((width, height, id));
    }
    let mut picture = crate::thumbs::load_any_image(bytes).map_err(|_why| Error::Image)?;
    if let Some(max) = max_side {
        let (width, height) = (picture.width(), picture.height());
        if width > max || height > max {
            picture = picture.resize(max, max, image::imageops::FilterType::Lanczos3);
        }
    }
    let (width, height) = (picture.width(), picture.height());
    let (data, space) = match picture.color() {
        image::ColorType::L8
        | image::ColorType::La8
        | image::ColorType::L16
        | image::ColorType::La16 => (picture.to_luma8().into_raw(), "DeviceGray"),
        _ => (picture.to_rgb8().into_raw(), "DeviceRGB"),
    };
    let id = doc.add_object(Stream::new(
        dictionary! {
            "Type" => "XObject",
            "Subtype" => "Image",
            "Width" => i64::from(width),
            "Height" => i64::from(height),
            "ColorSpace" => space,
            "BitsPerComponent" => Object::Integer(8),
            "Filter" => "FlateDecode",
        },
        deflate(&data)?,
    ));
    Ok((width, height, id))
}

/// The inks a JPEG with `components` colour components is in.
const fn color_space(components: u8) -> &'static str {
    match components {
        1 => "DeviceGray",
        4 => "DeviceCMYK",
        _ => "DeviceRGB",
    }
}

/// `data`, zlib-deflated: what a PDF's `FlateDecode` reads back.
fn deflate(data: &[u8]) -> Result<Vec<u8>, Error> {
    use std::io::Write as _;
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(data).map_err(|_why| Error::Io)?;
    encoder.finish().map_err(|_why| Error::Io)
}

/// `(width, height, colour components)` of a JPEG's frame header, or `None` for bytes that aren't
/// one (or are cut before their frame header). Only the markers are walked: the picture is not
/// decoded, so this is cheap for a big photo.
fn jpeg_header(bytes: &[u8]) -> Option<(u32, u32, u8)> {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return None;
    }
    let mut at = 2;
    while at + 9 < bytes.len() {
        if bytes[at] != 0xFF {
            at += 1;
            continue;
        }
        let marker = bytes[at + 1];
        // Standalone markers: no length follows.
        if marker == 0xD8 || marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
            at += 2;
            continue;
        }
        // The scan's data comes next; the frame header is before it, or there isn't one.
        if marker == 0xD9 || marker == 0xDA {
            return None;
        }
        let length = usize::from(u16::from_be_bytes([bytes[at + 2], bytes[at + 3]]));
        // SOF0–SOF3, SOF5–SOF7, SOF9–SOF11, SOF13–SOF15: a frame header, in whichever coding.
        if matches!(marker, 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF) {
            let height = u32::from(u16::from_be_bytes([bytes[at + 5], bytes[at + 6]]));
            let width = u32::from(u16::from_be_bytes([bytes[at + 7], bytes[at + 8]]));
            let components = bytes[at + 9];
            return Some((width, height, components));
        }
        if length < 2 {
            return None;
        }
        at += 2 + length;
    }
    None
}

/// The page a picture is drawn on: `(width, height)` in points.
fn page_of(page: PageSize, width: u32, height: u32) -> (f32, f32) {
    match page {
        PageSize::Letter => (612.0, 792.0),
        PageSize::Image => (width as f32, height as f32),
        PageSize::A4 => (595.0, 842.0),
    }
}

/// `(width, height)` of a picture scaled to fit inside `max_width` × `max_height`, never up.
fn fit(width: u32, height: u32, max_width: f32, max_height: f32) -> (f32, f32) {
    let (width, height) = (width as f32, height as f32);
    if width <= 0.0 || height <= 0.0 {
        return (0.0, 0.0);
    }
    let scale = (max_width / width).min(max_height / height).min(1.0);
    (width * scale, height * scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small PNG, `width` × `height`, red with a see-through corner.
    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut picture = image::RgbaImage::new(width, height);
        for (x, _, pixel) in picture.enumerate_pixels_mut() {
            *pixel = if x < width / 2 {
                image::Rgba([200, 40, 40, 255])
            } else {
                image::Rgba([40, 40, 200, 0])
            };
        }
        let mut out = Vec::new();
        image::DynamicImage::ImageRgba8(picture)
            .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .expect("png");
        out
    }

    fn no_legacy(bytes: &[u8]) -> String {
        String::from_utf8_lossy(bytes).into_owned()
    }

    #[test]
    fn a_file_is_what_its_extension_says() {
        assert_eq!(kind_of(Path::new("a/b/photo.JPG")), Some(Kind::Image));
        assert_eq!(kind_of(Path::new("scan.tiff")), Some(Kind::Image));
        assert_eq!(kind_of(Path::new("notes.pdf")), Some(Kind::Pdf));
        assert_eq!(kind_of(Path::new("notes.txt")), Some(Kind::Text));
        assert_eq!(kind_of(Path::new("app.exe")), None);
        assert_eq!(kind_of(Path::new("no-extension")), None);
    }

    #[test]
    fn a_selection_is_one_kind_or_nothing() {
        let pictures = vec![PathBuf::from("a.png"), PathBuf::from("b.jpg")];
        assert_eq!(shared_kind(&pictures), Some(Kind::Image));
        let mixed = vec![PathBuf::from("a.png"), PathBuf::from("b.pdf")];
        assert_eq!(shared_kind(&mixed), None);
        let odd = vec![PathBuf::from("a.png"), PathBuf::from("b.exe")];
        assert_eq!(shared_kind(&odd), None);
        assert_eq!(shared_kind(&[]), None);
    }

    #[test]
    fn text_becomes_a_pdf_that_reads_back_the_same() {
        let text = "Atheer\nconverts text\nand keeps every line";
        let pdf = pdf_from_text(text, PageSize::A4).expect("a pdf");
        assert!(pdf.starts_with(b"%PDF"));
        let back = text_of_pdf(&pdf).expect("its text");
        let back = String::from_utf8(back).expect("utf-8");
        assert_eq!(back, text.replace('\n', "\r\n"));
    }

    #[test]
    fn a_long_line_is_cut_to_fit_the_page() {
        let line = "word ".repeat(80);
        let pdf = pdf_from_text(&line, PageSize::A4).expect("a pdf");
        let back = text_of_pdf(&pdf).expect("its text");
        let back = String::from_utf8(back).expect("utf-8");
        let lines: Vec<&str> = back.split("\r\n").collect();
        assert!(lines.len() > 1, "one page-wide line stayed whole");
        assert!(lines.iter().all(|line| line.chars().count() <= LINE_CHARS));
        assert_eq!(lines.join(" ").trim(), line.trim());
    }

    #[test]
    fn arabic_text_is_refused_rather_than_written_wrong() {
        let err = pdf_from_text("مرحبا", PageSize::A4).expect_err("arabic");
        assert_eq!(err, Error::NotRepresentable);
        // The Latin-1 letters a text file usually has do go in.
        assert!(pdf_from_text("café — “quoted”", PageSize::A4).is_ok());
    }

    #[test]
    fn a_pdfs_text_comes_out_a_line_at_a_time() {
        let pages: Vec<&[&str]> = vec![&["first line", "second line"]];
        let pdf = crate::pdf_text::fixtures::pdf(&pages, false);
        let text = text_of_pdf(&pdf).expect("its text");
        assert_eq!(
            String::from_utf8(text).expect("utf-8"),
            "first line\r\nsecond line"
        );
    }

    #[test]
    fn a_pdf_of_pictures_is_refused() {
        // A PDF with no text at all: what a scan is.
        let pages: Vec<&[&str]> = vec![&[""]];
        let pdf = crate::pdf_text::fixtures::pdf(&pages, false);
        assert_eq!(text_of_pdf(&pdf), Err(Error::NoText));
    }

    #[test]
    fn a_picture_becomes_another_picture() {
        let source = png(8, 4);
        for target in [Target::Jpeg, Target::Bmp, Target::Tiff, Target::Gif] {
            let out = image_to_image(&source, target, None).expect("converted");
            let back = image::load_from_memory(&out).expect("a picture");
            assert_eq!((back.width(), back.height()), (8, 4), "{target:?}");
        }
        // PNG keeps the transparency the others have to drop.
        let out = image_to_image(&source, Target::Png, None).expect("converted");
        let back = image::load_from_memory(&out).expect("a picture");
        assert!(back.color().has_alpha());
    }

    #[test]
    fn a_picture_can_be_shrunk_on_the_way() {
        let source = png(40, 20);
        let out = image_to_image(&source, Target::Png, Some(10)).expect("converted");
        let back = image::load_from_memory(&out).expect("a picture");
        assert_eq!((back.width(), back.height()), (10, 5));
    }

    #[test]
    fn pictures_become_one_pdf_with_a_page_each() {
        let (one, two) = (png(20, 10), png(10, 20));
        let pdf = pdf_from_images(&[&one, &two], &Options::default()).expect("a pdf");
        assert!(pdf.starts_with(b"%PDF"));
        let doc = Document::load_mem(&pdf).expect("a PDF lopdf reads back");
        assert_eq!(doc.get_pages().len(), 2);
    }

    #[test]
    fn a_jpeg_goes_into_the_pdf_as_it_is() {
        let jpeg = image_to_image(&png(16, 16), Target::Jpeg, None).expect("a jpeg");
        let pdf = pdf_from_images(&[&jpeg], &Options::default()).expect("a pdf");
        let text = String::from_utf8_lossy(&pdf).into_owned();
        assert!(text.contains("/DCTDecode"), "the JPEG was decoded again");
        assert!(text.contains("/Width 16"));
    }

    #[test]
    fn the_wrong_kind_for_the_format_is_refused() {
        let options = Options::default();
        assert_eq!(
            convert(b"x", Kind::Text, Target::Png, &options, &no_legacy),
            Err(Error::Unsupported)
        );
        assert_eq!(
            convert(b"", Kind::Text, Target::Pdf, &options, &no_legacy),
            Err(Error::Empty)
        );
    }
}
