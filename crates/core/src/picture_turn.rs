// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Turning a picture (#22): right, left, or half a turn, and writing it back re-encoded.
//!
//! The preview turns the picture it shows with [`turn`]; saving turns the file itself, which
//! means encoding it again in its own format ([`writable_format`], [`encode`]). A format Atheer
//! can read but not write (HEIC, AVIF, a camera's raw) has no encoder: the preview can show it
//! turned, and says why it can't be saved that way.

use std::path::Path;

use image::{DynamicImage, ImageFormat};

/// Which way a picture is turned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    /// A quarter turn clockwise: the top edge becomes the right one.
    Right,
    /// A quarter turn anticlockwise: the top edge becomes the left one.
    Left,
    /// Upside down.
    Half,
}

impl Turn {
    /// This turn followed by `by`: the four quarters make a whole circle, which is no turn at all.
    pub fn then(self, by: Self) -> Option<Self> {
        let quarter = |turn: Self| match turn {
            Self::Right => 1,
            Self::Half => 2,
            Self::Left => 3,
        };
        match (quarter(self) + quarter(by)) % 4 {
            1 => Some(Self::Right),
            2 => Some(Self::Half),
            3 => Some(Self::Left),
            _ => None,
        }
    }

    /// The same turn taken back: half is its own.
    #[must_use]
    pub const fn back(self) -> Self {
        match self {
            Self::Right => Self::Left,
            Self::Left => Self::Right,
            Self::Half => Self::Half,
        }
    }
}

/// `picture` turned. A quarter turn swaps its width and height.
pub fn turn(picture: &DynamicImage, turn: Turn) -> DynamicImage {
    match turn {
        Turn::Right => picture.rotate90(),
        Turn::Left => picture.rotate270(),
        Turn::Half => picture.rotate180(),
    }
}

impl crate::thumbs::Thumbnail {
    /// The picture turned (#22): what the preview shows once the reader asks, and what saving
    /// writes. A buffer that isn't the size it says comes back as it was.
    #[must_use]
    pub fn turned(&self, turn: Turn) -> Self {
        let (width, height) = (self.width, self.height);
        let whole = usize::try_from(u64::from(width) * u64::from(height) * 4).unwrap_or(usize::MAX);
        if self.rgba.len() != whole || width == 0 || height == 0 {
            return self.clone();
        }
        let (new_width, new_height) = match turn {
            Turn::Half => (width, height),
            Turn::Right | Turn::Left => (height, width),
        };
        let mut rgba = vec![0u8; self.rgba.len()];
        for y in 0..height {
            for x in 0..width {
                let (nx, ny) = match turn {
                    Turn::Right => (height - 1 - y, x),
                    Turn::Left => (y, width - 1 - x),
                    Turn::Half => (width - 1 - x, height - 1 - y),
                };
                let from = ((y * width + x) * 4) as usize;
                let to = ((ny * new_width + nx) * 4) as usize;
                rgba[to..to + 4].copy_from_slice(&self.rgba[from..from + 4]);
            }
        }
        Self {
            width: new_width,
            height: new_height,
            rgba,
        }
    }
}

/// The format a file's name says it is, when Atheer can write one back: what saving a turned
/// picture needs. `None` for a picture Atheer only reads, or for a name that says nothing.
pub fn writable_format(path: &Path) -> Option<ImageFormat> {
    let extension = path.extension()?.to_str()?.to_lowercase();
    let format = match extension.as_str() {
        "png" => ImageFormat::Png,
        "jpg" | "jpeg" | "jpe" | "jfif" => ImageFormat::Jpeg,
        "gif" => ImageFormat::Gif,
        "bmp" => ImageFormat::Bmp,
        "tif" | "tiff" => ImageFormat::Tiff,
        "webp" => ImageFormat::WebP,
        "ico" => ImageFormat::Ico,
        _ => return None,
    };
    Some(format)
}

/// Quality a JPEG is written at: high enough that turning a photograph twice shows no damage.
const JPEG_QUALITY: u8 = 92;

/// `picture` as the bytes of `format`, for writing back over the file it came from.
pub fn encode(picture: &DynamicImage, format: ImageFormat) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let written = if format == ImageFormat::Jpeg {
        // JPEG keeps no transparency: what has some is written on white, as the viewer shows it.
        let flat = picture.to_rgb8();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, JPEG_QUALITY)
            .encode_image(&flat)
            .map_err(|e| e.to_string())
    } else {
        picture
            .write_to(&mut std::io::Cursor::new(&mut bytes), format)
            .map_err(|e| e.to_string())
    };
    written.map(|()| bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    /// A picture with one red corner (its top left) to follow through a turn.
    fn cornered(width: u32, height: u32) -> DynamicImage {
        let mut image = RgbaImage::from_pixel(width, height, Rgba([0, 0, 0, 255]));
        image.put_pixel(0, 0, Rgba([255, 0, 0, 255]));
        DynamicImage::ImageRgba8(image)
    }

    /// A quarter turn swaps the sides and takes the red corner to the other side; half a turn
    /// keeps them and takes it to the far corner.
    #[test]
    fn a_turn_moves_the_picture_the_way_it_says() {
        let picture = cornered(4, 2);
        let right = turn(&picture, Turn::Right);
        assert_eq!((right.width(), right.height()), (2, 4));
        assert_eq!(right.to_rgba8().get_pixel(1, 0).0, [255, 0, 0, 255]);
        let left = turn(&picture, Turn::Left);
        assert_eq!((left.width(), left.height()), (2, 4));
        assert_eq!(left.to_rgba8().get_pixel(0, 3).0, [255, 0, 0, 255]);
        let half = turn(&picture, Turn::Half);
        assert_eq!((half.width(), half.height()), (4, 2));
        assert_eq!(half.to_rgba8().get_pixel(3, 1).0, [255, 0, 0, 255]);
        // Turning back is where it started.
        let there_and_back = turn(&turn(&picture, Turn::Right), Turn::Right.back());
        assert_eq!(there_and_back.to_rgba8(), picture.to_rgba8());
    }

    /// Only the formats Atheer can write are offered to be saved in.
    #[test]
    fn only_writable_formats_are_offered() {
        assert_eq!(writable_format(Path::new("a.PNG")), Some(ImageFormat::Png));
        assert_eq!(
            writable_format(Path::new("a.jpeg")),
            Some(ImageFormat::Jpeg)
        );
        assert_eq!(writable_format(Path::new("a.heic")), None);
        assert_eq!(writable_format(Path::new("a.avif")), None);
        assert_eq!(writable_format(Path::new("a")), None);
    }

    /// A turned picture written back reads as the same picture: PNG exactly, JPEG near enough.
    #[test]
    fn a_turned_picture_is_written_and_reads_back() {
        let picture = turn(&cornered(8, 4), Turn::Right);
        let png = encode(&picture, ImageFormat::Png).unwrap();
        let read = image::load_from_memory_with_format(&png, ImageFormat::Png).unwrap();
        assert_eq!((read.width(), read.height()), (4, 8));
        assert_eq!(read.to_rgba8().get_pixel(3, 0).0, [255, 0, 0, 255]);
        let jpeg = encode(&picture, ImageFormat::Jpeg).unwrap();
        let read = image::load_from_memory_with_format(&jpeg, ImageFormat::Jpeg).unwrap();
        assert_eq!((read.width(), read.height()), (4, 8));
    }

    /// The pixels of a thumbnail go round with it: two side by side become two one above the
    /// other, in the order the turn gives.
    #[test]
    fn a_thumbnail_turns_pixel_for_pixel() {
        let two = crate::thumbs::Thumbnail {
            width: 2,
            height: 1,
            rgba: vec![1, 2, 3, 4, 5, 6, 7, 8],
        };
        let right = two.turned(Turn::Right);
        assert_eq!((right.width, right.height), (1, 2));
        assert_eq!(
            right.rgba,
            vec![1, 2, 3, 4, 5, 6, 7, 8],
            "the left pixel on top"
        );
        let left = two.turned(Turn::Left);
        assert_eq!((left.width, left.height), (1, 2));
        assert_eq!(
            left.rgba,
            vec![5, 6, 7, 8, 1, 2, 3, 4],
            "the right pixel on top"
        );
        let half = two.turned(Turn::Half);
        assert_eq!((half.width, half.height), (2, 1));
        assert_eq!(half.rgba, vec![5, 6, 7, 8, 1, 2, 3, 4]);
        // A buffer that isn't the size it says comes back as it was.
        let broken = crate::thumbs::Thumbnail {
            width: 9,
            height: 9,
            rgba: vec![0; 4],
        };
        assert_eq!(broken.turned(Turn::Right).rgba, vec![0; 4]);
    }

    /// Turns add up, and four quarters are none.
    #[test]
    fn turns_follow_one_another() {
        assert_eq!(Turn::Right.then(Turn::Right), Some(Turn::Half));
        assert_eq!(Turn::Half.then(Turn::Right), Some(Turn::Left));
        assert_eq!(Turn::Left.then(Turn::Right), None);
        assert_eq!(Turn::Right.then(Turn::Left), None);
        assert_eq!(Turn::Half.then(Turn::Half), None);
        assert_eq!(Turn::Left.then(Turn::Half), Some(Turn::Right));
    }
}
