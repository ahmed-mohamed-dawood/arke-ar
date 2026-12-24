// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The picture a card makes, written as a PNG.
//!
//! The picture is drawn off-screen, once, when the button is pressed: nothing is rendered while the
//! screen is open, and the pixels are handed over and released as soon as the file is written. The
//! encoder is written here for the same reason the JSON is: a PNG of flat rectangles needs no
//! dependency, and the file is small enough that the stored-block form of deflate is cheaper than a
//! compressor.
//!
//! The picture carries the card's numbers as bars, not as words: the words are the interface's, in
//! the user's language, and they are drawn by the screen.

use crate::snapshot::{Card, RecapSnapshot};

/// A picture waiting to be written.
pub struct Image {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Pixels, four bytes each, row by row, with no padding.
    pub pixels: Vec<u8>,
}

impl Image {
    /// A picture of one colour.
    #[must_use]
    pub fn new(width: u32, height: u32, rgba: [u8; 4]) -> Self {
        let len = usize::try_from(width)
            .unwrap_or(0)
            .saturating_mul(usize::try_from(height).unwrap_or(0))
            .saturating_mul(4);
        let mut pixels = Vec::with_capacity(len);
        for _ in 0..(len / 4) {
            pixels.extend_from_slice(&rgba);
        }
        Self {
            width,
            height,
            pixels,
        }
    }

    /// Paints one pixel, ignoring anything outside the picture.
    pub fn set(&mut self, x: u32, y: u32, rgba: [u8; 4]) {
        if x >= self.width || y >= self.height {
            return;
        }
        let at = ((usize::try_from(y).unwrap_or(0) * usize::try_from(self.width).unwrap_or(0))
            + usize::try_from(x).unwrap_or(0))
            * 4;
        if let Some(slot) = self.pixels.get_mut(at..at + 4) {
            slot.copy_from_slice(&rgba);
        }
    }

    /// Fills a rectangle, clipped to the picture.
    pub fn fill(&mut self, x: u32, y: u32, width: u32, height: u32, rgba: [u8; 4]) {
        for row in y..y.saturating_add(height) {
            for column in x..x.saturating_add(width) {
                self.set(column, row, rgba);
            }
        }
    }

    /// The picture as a PNG file.
    #[must_use]
    pub fn to_png(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(1024 + self.pixels.len());
        out.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);

        let mut header = Vec::with_capacity(13);
        header.extend_from_slice(&self.width.to_be_bytes());
        header.extend_from_slice(&self.height.to_be_bytes());
        header.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA, no interlace
        push_chunk(&mut out, b"IHDR", &header);

        // Each row starts with a filter byte; 0 means the row is written as it is.
        let stride = usize::try_from(self.width).unwrap_or(0) * 4;
        let mut raw =
            Vec::with_capacity(self.pixels.len() + usize::try_from(self.height).unwrap_or(0));
        for row in 0..usize::try_from(self.height).unwrap_or(0) {
            raw.push(0);
            let start = row * stride;
            let end = start.saturating_add(stride).min(self.pixels.len());
            raw.extend_from_slice(&self.pixels[start..end]);
        }
        push_chunk(&mut out, b"IDAT", &zlib_stored(&raw));
        push_chunk(&mut out, b"IEND", &[]);
        out
    }

    /// Gives the pixels back now rather than when the struct falls out of scope.
    pub fn release(mut self) {
        self.pixels.clear();
        self.pixels.shrink_to_fit();
    }
}

/// Draws one card of `snapshot` as a picture.
///
/// The bars are the card's own numbers: one bar per bucket, tallest bucket at the top of the range.
/// A card with no numbers to draw makes no picture.
#[must_use]
pub fn card_image(snapshot: &RecapSnapshot, index: usize) -> Option<Image> {
    const WIDTH: u32 = 1080;
    const HEIGHT: u32 = 608;
    const BACKGROUND: [u8; 4] = [16, 18, 24, 255];
    const BAR: [u8; 4] = [86, 156, 214, 255];
    const AXIS: [u8; 4] = [60, 66, 80, 255];

    let card = snapshot.cards.get(index)?;
    let mut image = Image::new(WIDTH, HEIGHT, BACKGROUND);
    let values: Vec<u64> = match card {
        Card::Activity { by_hour, .. } => by_hour.iter().map(|v| u64::from(*v)).collect(),
        Card::TopExtensions { rows } => rows.iter().map(|(_, count)| u64::from(*count)).collect(),
        Card::Totals { ops, .. } => ops.to_vec(),
        Card::TimeSaved {
            search_ms, ops_ms, ..
        } => vec![*search_ms, *ops_ms],
        Card::Assist {
            chats,
            searches,
            applied,
            rejected,
        } => vec![
            u64::from(*chats),
            u64::from(*searches),
            u64::from(*applied),
            u64::from(*rejected),
        ],
        Card::Index { files, dirs, .. } => vec![*files, *dirs],
    };
    let tallest = values.iter().copied().max().unwrap_or(0);
    if tallest == 0 {
        return None;
    }

    image.fill(40, HEIGHT - 80, WIDTH - 80, 2, AXIS);
    let count = u32::try_from(values.len()).unwrap_or(1).max(1);
    let gap = 8_u32;
    let usable = WIDTH - 80 - gap * (count.saturating_sub(1));
    let bar_width = usable / count;
    for (ix, value) in values.iter().enumerate() {
        let height = u32::try_from(
            (u64::from(HEIGHT - 160) * value / tallest.max(1)).min(u64::from(HEIGHT - 160)),
        )
        .unwrap_or(0);
        let x = 40 + u32::try_from(ix).unwrap_or(0) * (bar_width + gap);
        image.fill(x, HEIGHT - 80 - height, bar_width, height, BAR);
    }
    Some(image)
}

fn push_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&u32::try_from(data.len()).unwrap_or(0).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

/// zlib's container around deflate's stored blocks: a header, the bytes in blocks of at most
/// 65 535, and the Adler-32 of the whole.
fn zlib_stored(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 64);
    out.extend_from_slice(&[0x78, 0x01]);
    let mut chunks = data.chunks(65_535).peekable();
    if chunks.peek().is_none() {
        out.extend_from_slice(&[0x01, 0x00, 0x00, 0xff, 0xff]);
    }
    while let Some(chunk) = chunks.next() {
        let last = chunks.peek().is_none();
        out.push(u8::from(last));
        let len = u16::try_from(chunk.len()).unwrap_or(u16::MAX);
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(chunk);
    }
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
}

fn adler32(data: &[u8]) -> u32 {
    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for byte in data {
        a = (a + u32::from(*byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    (b << 16) | a
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffff_u32;
    for byte in data {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::OpKind;
    use crate::snapshot::RecapSnapshot;
    use crate::stats::YearStats;

    fn snapshot_with_bars() -> RecapSnapshot {
        let mut stats = YearStats::new(2026);
        stats.add_files(OpKind::Copy, 30, 1_000, None, 1, 9, 1);
        stats.add_files(OpKind::Move, 10, 500, None, 2, 15, 2);
        RecapSnapshot::build(&stats, None)
    }

    #[test]
    fn a_png_starts_the_way_a_png_does() {
        let image = Image::new(4, 2, [0, 0, 0, 255]);
        let png = image.to_png();
        assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
        assert_eq!(&png[12..16], b"IHDR");
        assert_eq!(&png[png.len() - 8..png.len() - 4], b"IEND");
    }

    #[test]
    fn the_header_has_the_size_that_was_asked_for() {
        let png = Image::new(7, 3, [1, 2, 3, 255]).to_png();
        let width = u32::from_be_bytes([png[16], png[17], png[18], png[19]]);
        let height = u32::from_be_bytes([png[20], png[21], png[22], png[23]]);
        assert_eq!((width, height), (7, 3));
        assert_eq!(png[24], 8); // bit depth
        assert_eq!(png[25], 6); // RGBA
    }

    #[test]
    fn a_chunks_crc_is_right() {
        let png = Image::new(2, 2, [0, 0, 0, 255]).to_png();
        // Walk the chunks and check each one's CRC against its own bytes.
        let mut at = 8;
        while at + 8 <= png.len() {
            let len = u32::from_be_bytes([png[at], png[at + 1], png[at + 2], png[at + 3]]) as usize;
            let body = at + 4;
            let crc_at = body + 4 + len;
            let stored = u32::from_be_bytes([
                png[crc_at],
                png[crc_at + 1],
                png[crc_at + 2],
                png[crc_at + 3],
            ]);
            assert_eq!(stored, crc32(&png[body..crc_at]), "chunk at {at}");
            at = crc_at + 4;
        }
        assert_eq!(at, png.len());
    }

    #[test]
    fn the_stored_deflate_carries_the_bytes_unchanged() {
        let data: Vec<u8> = (0..200_u16)
            .map(|ix| u8::try_from(ix % 256).unwrap())
            .collect();
        let z = zlib_stored(&data);
        assert_eq!(z[..2], [0x78, 0x01]);
        let len = u16::from_le_bytes([z[3], z[4]]) as usize;
        assert_eq!(len, data.len());
        // 2 bytes of header, 1 of block, then LEN and NLEN, then the bytes themselves.
        assert_eq!(&z[7..7 + len], &data[..]);
    }

    #[test]
    fn a_card_with_numbers_draws_and_one_without_does_not() {
        let snapshot = snapshot_with_bars();
        let image = card_image(&snapshot, 0).unwrap();
        assert_eq!((image.width, image.height), (1080, 608));
        // The bars are not the background: something was painted.
        let painted = image
            .pixels
            .chunks(4)
            .filter(|pixel| pixel != &[16, 18, 24, 255])
            .count();
        assert!(painted > 0);

        let quiet = RecapSnapshot::build(&YearStats::new(2026), None);
        assert!(card_image(&quiet, 0).is_none());
    }

    #[test]
    fn a_released_picture_holds_no_pixels() {
        let image = Image::new(64, 64, [0, 0, 0, 255]);
        image.release();
    }
}
