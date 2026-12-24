//! What a PDF says about itself, for the preview's metadata panel (#25): the document information
//! dictionary (title, author, subject, keywords, the program that made it, dates), its page count
//! and the PDF version it was written in.
//!
//! The file is parsed with `lopdf`, the parser the content search already uses, and read whole:
//! the information sits in the trailer, which the reader has to reach. Files over [`MAX_FILE`] and
//! files that need a password are left alone (the preview shows no metadata for them).

use std::io::Read;

use lopdf::{Dictionary, Document, Object};

/// Largest PDF whose information is read.
pub const MAX_FILE: u64 = 50 * 1024 * 1024;

/// One piece of the document's information: the key as the PDF names it (`Title`, `Author`,
/// `CreationDate`, ...), and its text. The caller names the keys it knows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    /// The key the PDF gives it (`Title`, `CreationDate`, `Pages`, ...).
    pub key: String,
    /// Its text, dates written as a person reads them.
    pub value: String,
}

/// The document's own information: its version and page count first, then what the information
/// dictionary says. Empty when the file can't be read.
pub fn info(reader: impl Read) -> Vec<Field> {
    let mut bytes = Vec::new();
    if reader.take(MAX_FILE + 1).read_to_end(&mut bytes).is_err() {
        return Vec::new();
    }
    if bytes.len() as u64 > MAX_FILE || !bytes.starts_with(b"%PDF-") {
        return Vec::new();
    }
    let Ok(document) = Document::load_mem(&bytes) else {
        return Vec::new();
    };
    let mut fields = Vec::new();
    if !document.version.is_empty() {
        fields.push(Field {
            key: "PDFVersion".to_owned(),
            value: document.version.clone(),
        });
    }
    fields.push(Field {
        key: "Pages".to_owned(),
        value: document.get_pages().len().to_string(),
    });
    // The information dictionary hangs off the trailer, usually as a reference; a damaged one
    // simply has none.
    if let Some(info) = document
        .trailer
        .get(b"Info")
        .ok()
        .and_then(|object| document.dereference(object).ok())
        .and_then(|(_, object)| object.as_dict().ok())
    {
        for field in dictionary(info) {
            fields.push(field);
        }
    }
    fields
}

/// Every entry of an information dictionary, in its own order.
fn dictionary(info: &Dictionary) -> Vec<Field> {
    info.iter()
        .filter_map(|(key, value)| {
            let value = text(value)?;
            let key = String::from_utf8_lossy(key).into_owned();
            Some(Field {
                value: if is_date(&key) { date(&value) } else { value },
                key,
            })
        })
        .collect()
}

/// Whether an information key holds a date (`D:20260501132200+02'00'`).
fn is_date(key: &str) -> bool {
    key.ends_with("Date")
}

/// A PDF date as a person reads it: `2026-05-01 13:22`. Anything that isn't one is left as it is.
fn date(text: &str) -> String {
    let rest = text.strip_prefix("D:").unwrap_or(text);
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    if digits.len() < 4 {
        return text.to_owned();
    }
    let year = &digits[0..4];
    let month = digits.get(4..6).filter(|m| *m != "00").unwrap_or("01");
    let day = digits.get(6..8).filter(|d| *d != "00").unwrap_or("01");
    match digits.get(8..10) {
        Some(hour) if hour != "00" || digits.len() >= 12 => {
            let minute = digits.get(10..12).unwrap_or("00");
            format!("{year}-{month}-{day} {hour}:{minute}")
        }
        _ => format!("{year}-{month}-{day}"),
    }
}

/// A string in a PDF: UTF-16 when it carries the byte order mark (which non-Latin titles do),
/// else PDFDocEncoding, read as Latin-1 (they are nearly all ASCII).
fn text(object: &Object) -> Option<String> {
    match object {
        Object::String(bytes, _) => Some(decode(bytes)),
        Object::Name(name) => Some(String::from_utf8_lossy(name).into_owned()),
        Object::Integer(n) => Some(n.to_string()),
        Object::Real(n) => Some(format!("{n}")),
        Object::Boolean(b) => Some(if *b { "yes" } else { "no" }.to_owned()),
        Object::Array(items) => {
            let parts: Vec<String> = items.iter().filter_map(text).collect();
            (!parts.is_empty()).then(|| parts.join(", "))
        }
        _ => None,
    }
}

/// A PDF string's bytes as text.
fn decode(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let units = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_be_bytes(*pair));
        return char::decode_utf16(units)
            .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect();
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let units = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair));
        return char::decode_utf16(units)
            .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect();
    }
    bytes.iter().map(|b| char::from(*b)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::{Dictionary, Object, dictionary};

    /// A one-page PDF whose information dictionary holds `entries`, written by lopdf itself so the
    /// file has a real cross-reference table.
    fn pdf(entries: &[(&str, Object)]) -> Vec<u8> {
        let mut document = Document::with_version("1.7");
        let pages = document.new_object_id();
        let page = document.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        });
        document.objects.insert(
            pages,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![page.into()],
                "Count" => 1,
            }),
        );
        let catalog = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        let mut info = Dictionary::new();
        for (key, value) in entries {
            info.set(*key, value.clone());
        }
        let info = document.add_object(info);
        document.trailer.set("Root", catalog);
        document.trailer.set("Info", info);
        let mut out = Vec::new();
        document.save_to(&mut out).expect("written");
        out
    }

    #[test]
    fn reads_the_information_dictionary() {
        let bytes = pdf(&[
            ("Title", Object::string_literal("A report")),
            ("Author", Object::string_literal("Ahmed")),
        ]);
        let fields = info(bytes.as_slice());
        let get = |key: &str| {
            fields
                .iter()
                .find(|f| f.key == key)
                .map(|f| f.value.clone())
        };
        assert_eq!(get("Title").as_deref(), Some("A report"));
        assert_eq!(get("Author").as_deref(), Some("Ahmed"));
        assert_eq!(get("Pages").as_deref(), Some("1"));
        assert_eq!(get("PDFVersion").as_deref(), Some("1.7"));
    }

    #[test]
    fn reads_a_utf16_title() {
        // FE FF then UTF-16BE: how a PDF writes a title that isn't Latin-1.
        let mut bytes = vec![0xFE, 0xFF];
        for unit in "تقرير".encode_utf16() {
            bytes.extend_from_slice(&unit.to_be_bytes());
        }
        let fields =
            info(pdf(&[("Title", Object::String(bytes, lopdf::StringFormat::Literal))]).as_slice());
        assert_eq!(fields[2].key, "Title");
        assert_eq!(fields[2].value, "تقرير");
    }

    #[test]
    fn dates_are_written_as_a_person_reads_them() {
        assert_eq!(date("D:20260501132200+02'00'"), "2026-05-01 13:22");
        assert_eq!(date("D:20260501"), "2026-05-01");
        assert_eq!(date("not a date"), "not a date");
    }

    #[test]
    fn a_file_that_is_not_a_pdf_has_nothing() {
        assert!(info(b"hello".as_slice()).is_empty());
    }
}
