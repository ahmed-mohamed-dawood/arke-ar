//! Audio tags: the ID3 tags an MP3 (and some other audio files) carry, read from the file's first
//! bytes (ID3v2.2, 2.3 and 2.4) and its last 128 (ID3v1).
//!
//! The preview's metadata panel lists them (#25) beside what the system knows of the file. Only the
//! tags are read here: the caller hands over the head and the tail it already read, and nothing is
//! decoded or played.

/// Bytes of the file's tail an ID3v1 tag sits in.
pub const ID3V1_LEN: usize = 128;

/// One tag: the frame it came from (`TIT2`, `COMM`, `APIC`, ...) and its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tag {
    /// The ID3 frame's id (`TIT2`), or `TAG` for an ID3v1 field.
    pub id: String,
    /// What it says, ready to show: a text frame's text, a picture's kind and size.
    pub value: String,
}

/// The label a tag is shown under, as a locale key; `None` for a frame Mova has no name for, which
/// is shown by its id.
pub fn label_key(id: &str) -> Option<&'static str> {
    Some(match id {
        "TIT2" | "TT2" => "tag.title",
        "TPE1" | "TP1" => "tag.artist",
        "TPE2" | "TP2" => "tag.album_artist",
        "TALB" | "TAL" => "tag.album",
        "TDRC" | "TYER" | "TYE" => "tag.year",
        "TRCK" | "TRK" => "tag.track",
        "TPOS" | "TPA" => "tag.disc",
        "TCON" | "TCO" => "tag.genre",
        "TCOM" | "TCM" => "tag.composer",
        "TBPM" | "TBP" => "tag.bpm",
        "TPUB" | "TPB" => "tag.publisher",
        "TCOP" | "TCR" => "tag.copyright",
        "TENC" | "TEN" => "tag.encoder",
        "TSSE" => "tag.encoder_settings",
        "COMM" | "COM" => "tag.comment",
        "USLT" | "ULT" => "tag.lyrics",
        "APIC" | "PIC" => "tag.picture",
        "TXXX" | "TXX" => "tag.custom",
        "TAG" => "tag.id3v1",
        _ => return None,
    })
}

/// The tags of a file, from the head the caller read (`head`, its first bytes) and its tail
/// (`tail`, its last [`ID3V1_LEN`] bytes or fewer). ID3v2 wins; ID3v1 is read when there is none.
pub fn read_tags(head: &[u8], tail: &[u8]) -> Vec<Tag> {
    let tags = id3v2(head);
    if tags.is_empty() { id3v1(tail) } else { tags }
}

/// Whether the head starts an ID3v2 tag.
pub fn has_id3v2(head: &[u8]) -> bool {
    head.starts_with(b"ID3")
}

fn id3v2(head: &[u8]) -> Vec<Tag> {
    if head.len() < 10 || !has_id3v2(head) {
        return Vec::new();
    }
    let major = head[3];
    let flags = head[5];
    let size = syncsafe(&head[6..10]).unwrap_or(0);
    let end = (10 + size).min(head.len());
    let body = &head[10..end];
    // Unsynchronisation: a 0 byte after every 0xFF was added so a tag never looks like a frame.
    let owned;
    let body = if flags & 0x80 != 0 {
        owned = de_unsynchronise(body);
        owned.as_slice()
    } else {
        body
    };
    let body = skip_extended_header(body, major, flags);
    let mut tags = Vec::new();
    let mut at = 0;
    while at < body.len() {
        let Some((tag, next)) = frame(body, at, major) else {
            break;
        };
        at = next;
        if let Some(tag) = tag
            && !tag.value.is_empty()
        {
            tags.push(tag);
        }
    }
    tags
}

/// The frames after the extended header, when the tag has one.
fn skip_extended_header(body: &[u8], major: u8, flags: u8) -> &[u8] {
    if flags & 0x40 == 0 || body.len() < 4 {
        return body;
    }
    let size = match major {
        // 2.4's size counts itself and is syncsafe; 2.3's doesn't and is plain.
        4 => syncsafe(&body[..4]).unwrap_or(0),
        _ => u32::from_be_bytes([body[0], body[1], body[2], body[3]]) as usize + 4,
    };
    body.get(size..).unwrap_or_default()
}

/// One frame at `at`: what it says (when it is a frame Mova reads) and where the next one starts.
fn frame(body: &[u8], at: usize, major: u8) -> Option<(Option<Tag>, usize)> {
    let (id_len, header_len) = if major == 2 { (3, 6) } else { (4, 10) };
    let header = body.get(at..at + header_len)?;
    let id = std::str::from_utf8(&header[..id_len]).ok()?;
    if id.bytes().any(|b| b == 0) {
        return None;
    }
    let size = if major == 2 {
        u32::from_be_bytes([0, header[3], header[4], header[5]]) as usize
    } else if major == 4 {
        syncsafe(&header[4..8])?
    } else {
        u32::from_be_bytes([header[4], header[5], header[6], header[7]]) as usize
    };
    let start = at + header_len;
    let content = body.get(start..start + size).unwrap_or_default();
    let next = start.saturating_add(size);
    Some((text_tag(id, content), next))
}

/// What a frame says, as a [`Tag`]: text frames, comments, lyrics and pictures; `None` for frames
/// with nothing to show (a play counter, a private frame).
fn text_tag(id: &str, content: &[u8]) -> Option<Tag> {
    let value = match id {
        "APIC" | "PIC" => picture(content),
        "COMM" | "COM" | "USLT" | "ULT" => comment(content),
        "TXXX" | "TXX" => {
            let (description, text) = split_text(content, encoding_of(content));
            let text = decode_text(&text, encoding_of(content));
            if description.is_empty() {
                text
            } else {
                format!(
                    "{}: {text}",
                    decode_text(&description, encoding_of(content))
                )
            }
        }
        id if id.starts_with('T') => {
            decode_text(&content.get(1..).unwrap_or_default(), encoding_of(content))
        }
        _ => String::new(),
    };
    let value = value.trim_matches('\0').trim().to_owned();
    (!value.is_empty()).then(|| Tag {
        id: id.to_owned(),
        value,
    })
}

/// A comment or lyric frame: an encoding byte, a language, the description, then the text.
fn comment(content: &[u8]) -> String {
    let encoding = encoding_of(content);
    let text = content.get(4..).unwrap_or_default();
    let (_description, text) = split_text(text, encoding);
    decode_text(&text, encoding)
}

/// A picture frame: its MIME type and the size of the picture, never the picture itself.
fn picture(content: &[u8]) -> String {
    let mime_end = content.iter().position(|b| *b == 0).unwrap_or(0);
    let mime = String::from_utf8_lossy(content.get(..mime_end).unwrap_or_default()).into_owned();
    let rest = content.get(mime_end + 1..).unwrap_or_default();
    // The picture type byte, then the description, then the picture.
    let (_kind, rest) = rest
        .split_first()
        .map_or((0, rest), |(kind, rest)| (*kind, rest));
    let encoding = encoding_of(content);
    let (_description, data) = split_text(rest, encoding);
    let mime = if mime.is_empty() {
        // 2.2 stores three letters ("JPG") instead of a type.
        "image/jpeg".to_owned()
    } else {
        mime
    };
    format!("{mime}, {}", arke_format_size(data.len() as u64))
}

/// `bytes` as a size, spelled the way the rest of Mova spells one.
fn arke_format_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024. * 1024.))
    } else {
        format!("{:.0} KB", (bytes as f64 / 1024.).max(1.))
    }
}

/// A frame's encoding, from its first byte.
const fn encoding_of(content: &[u8]) -> Encoding {
    match content.first() {
        Some(1) => Encoding::Utf16Bom,
        Some(2) => Encoding::Utf16Be,
        Some(3) => Encoding::Utf8,
        _ => Encoding::Latin1,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Encoding {
    Latin1,
    Utf16Bom,
    Utf16Be,
    Utf8,
}

/// A text frame's body split at the 0 that ends its description (two bytes wide in UTF-16).
fn split_text<'a>(bytes: &'a [u8], encoding: Encoding) -> (&'a [u8], &'a [u8]) {
    let wide = matches!(encoding, Encoding::Utf16Bom | Encoding::Utf16Be);
    if wide {
        let mut at = 0;
        while at + 1 < bytes.len() {
            if bytes[at] == 0 && bytes[at + 1] == 0 {
                return (&bytes[..at], &bytes[at + 2..]);
            }
            at += 2;
        }
        (bytes, &[])
    } else {
        match bytes.iter().position(|b| *b == 0) {
            Some(at) => (&bytes[..at], &bytes[at + 1..]),
            None => (bytes, &[]),
        }
    }
}

/// A frame's text in its own encoding, its end-of-string zeros dropped.
fn decode_text(bytes: &[u8], encoding: Encoding) -> String {
    let text = match encoding {
        Encoding::Latin1 => bytes.iter().map(|b| char::from(*b)).collect(),
        Encoding::Utf8 => String::from_utf8_lossy(bytes).into_owned(),
        Encoding::Utf16Bom => {
            if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
                utf16(rest, true)
            } else if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
                utf16(rest, false)
            } else {
                // No mark: the spec's default for a UTF-16 frame is little-endian.
                utf16(bytes, true)
            }
        }
        Encoding::Utf16Be => utf16(bytes, false),
    };
    text.trim_end_matches('\0').to_owned()
}

fn utf16(bytes: &[u8], little_endian: bool) -> String {
    let units = bytes.chunks_exact(2).map(|pair| {
        if little_endian {
            u16::from_le_bytes([pair[0], pair[1]])
        } else {
            u16::from_be_bytes([pair[0], pair[1]])
        }
    });
    char::decode_utf16(units)
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

/// An ID3v1 tag in the file's last 128 bytes: 30-byte fields in the system's legacy encoding, which
/// is read here as Latin-1 (the tags are nearly always ASCII).
fn id3v1(tail: &[u8]) -> Vec<Tag> {
    let Some(tag) = tail.get(tail.len().saturating_sub(ID3V1_LEN)..) else {
        return Vec::new();
    };
    if tag.len() != ID3V1_LEN || !tag.starts_with(b"TAG") {
        return Vec::new();
    }
    let field = |range: std::ops::Range<usize>| {
        let bytes = tag.get(range).unwrap_or_default();
        let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
        String::from_utf8_lossy(&bytes[..end]).trim().to_owned()
    };
    let mut tags = Vec::new();
    for (id, range) in [
        ("TIT2", 3..33),
        ("TPE1", 33..63),
        ("TALB", 63..93),
        ("TDRC", 93..97),
        ("COMM", 97..127),
    ] {
        let value = field(range);
        if !value.is_empty() {
            tags.push(Tag {
                id: id.to_owned(),
                value,
            });
        }
    }
    tags
}

/// A 4-byte syncsafe number: seven bits a byte, the top bit of each always 0.
fn syncsafe(bytes: &[u8]) -> Option<usize> {
    let bytes = bytes.get(..4)?;
    if bytes.iter().any(|b| b & 0x80 != 0) {
        return None;
    }
    Some(bytes.iter().fold(0usize, |n, b| (n << 7) | usize::from(*b)))
}

/// A tag body with the 0 bytes unsynchronisation put after every 0xFF taken out.
fn de_unsynchronise(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        out.push(bytes[at]);
        if bytes[at] == 0xFF && bytes.get(at + 1) == Some(&0) {
            at += 1;
        }
        at += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tag with `frames` in it, in the given version.
    fn tag(major: u8, frames: &[(&[u8], &[u8])]) -> Vec<u8> {
        let mut body = Vec::new();
        for (id, content) in frames {
            if major == 2 {
                body.extend_from_slice(id);
                let size = content.len() as u32;
                body.extend_from_slice(&size.to_be_bytes()[1..]);
                body.extend_from_slice(content);
            } else {
                body.extend_from_slice(id);
                let size = content.len() as u32;
                if major == 4 {
                    body.extend_from_slice(&[
                        ((size >> 21) & 0x7F) as u8,
                        ((size >> 14) & 0x7F) as u8,
                        ((size >> 7) & 0x7F) as u8,
                        (size & 0x7F) as u8,
                    ]);
                } else {
                    body.extend_from_slice(&size.to_be_bytes());
                }
                body.extend_from_slice(&[0, 0]);
                body.extend_from_slice(content);
            }
        }
        let size = body.len();
        let mut out = b"ID3".to_vec();
        out.extend_from_slice(&[major, 0, 0]);
        out.extend_from_slice(&[
            ((size >> 21) & 0x7F) as u8,
            ((size >> 14) & 0x7F) as u8,
            ((size >> 7) & 0x7F) as u8,
            (size & 0x7F) as u8,
        ]);
        out.extend_from_slice(&body);
        out
    }

    #[test]
    fn reads_utf8_and_latin1_frames() {
        let mut title = vec![3];
        title.extend_from_slice("عنوان".as_bytes());
        let mut artist = vec![0];
        artist.extend_from_slice(b"Bj\xF6rk");
        let bytes = tag(3, &[(b"TIT2", &title), (b"TPE1", &artist)]);
        let tags = read_tags(&bytes, &[]);
        assert_eq!(tags[0].id, "TIT2");
        assert_eq!(tags[0].value, "عنوان");
        assert_eq!(tags[1].value, "Björk");
    }

    #[test]
    fn reads_utf16_with_a_mark() {
        let mut album = vec![1, 0xFF, 0xFE];
        for unit in "Álbum".encode_utf16() {
            album.extend_from_slice(&unit.to_le_bytes());
        }
        let bytes = tag(4, &[(b"TALB", &album)]);
        assert_eq!(read_tags(&bytes, &[])[0].value, "Álbum");
    }

    #[test]
    fn a_comment_skips_its_language_and_description() {
        let mut comment = vec![0];
        comment.extend_from_slice(b"eng");
        comment.extend_from_slice(b"note\0");
        comment.extend_from_slice(b"first take");
        let bytes = tag(3, &[(b"COMM", &comment)]);
        assert_eq!(read_tags(&bytes, &[])[0].value, "first take");
    }

    #[test]
    fn a_picture_shows_its_type_and_size_not_its_bytes() {
        let mut picture = vec![0];
        picture.extend_from_slice(b"image/jpeg\0");
        picture.push(3);
        picture.extend_from_slice(b"\0");
        picture.extend_from_slice(&[0xFF, 0xD8, 0xFF, 0xE0]);
        let bytes = tag(3, &[(b"APIC", &picture)]);
        assert_eq!(read_tags(&bytes, &[])[0].value, "image/jpeg, 1 KB");
    }

    #[test]
    fn v1_tags_are_read_when_there_is_no_v2() {
        let mut tail = vec![0u8; ID3V1_LEN];
        tail[..3].copy_from_slice(b"TAG");
        tail[3..8].copy_from_slice(b"Title");
        tail[33..39].copy_from_slice(b"Artist");
        let tags = read_tags(b"", &tail);
        assert_eq!(tags.len(), 2);
        assert_eq!(tags[0].value, "Title");
        assert_eq!(tags[1].value, "Artist");
    }

    #[test]
    fn a_file_with_no_tags_has_none() {
        assert!(read_tags(b"\xFF\xFB\x90\x00", &[0u8; 200]).is_empty());
    }
}
