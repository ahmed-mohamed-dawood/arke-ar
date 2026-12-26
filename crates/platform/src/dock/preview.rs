// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The hover preview's arithmetic: how big a window's picture is in the popup, and what the pixels
//! the system hands back mean. Built for every system so the tests run anywhere;
//! `crate::windows::dock::shot` is the capture itself.

use arke_core::thumbs::Thumbnail;

use super::layout::{self, Rect};

/// How wide a preview's picture is, design pixels: Windows' own taskbar thumbnails are about this
/// wide, and two of them side by side fit over a dock of icons.
pub const PREVIEW_WIDTH: f32 = 220.0;
/// How tall it may get, design pixels: a tall window's picture is cut to this rather than made
/// narrow, so a column of windows stays a column.
pub const PREVIEW_HEIGHT: f32 = 160.0;

/// The size a `width` x `height` picture takes in a box `max_w` x `max_h`: as large as fits,
/// keeping the window's own proportions, and never larger than the window itself. Pure.
pub fn fit(width: u32, height: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    if width == 0 || height == 0 || max_w == 0 || max_h == 0 {
        return (0, 0);
    }
    // the scale that fits both sides, never above 1: a small window is not blown up
    let by_w = f64::from(max_w) / f64::from(width);
    let by_h = f64::from(max_h) / f64::from(height);
    let scale = by_w.min(by_h).min(1.0);
    let w = (f64::from(width) * scale).round().max(1.0) as u32;
    let h = (f64::from(height) * scale).round().max(1.0) as u32;
    (w.min(max_w), h.min(max_h))
}

/// The picture's pixels as a [`Thumbnail`] wants them: the system hands back 32-bit BGRA, rows top
/// to bottom, and a window has no transparent pixels to keep. Pure.
pub fn bgra_to_rgba(bgra: &[u8], width: u32, height: u32) -> Option<Thumbnail> {
    let wanted = (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    if width == 0 || height == 0 || bgra.len() < wanted {
        return None;
    }
    let mut rgba = Vec::with_capacity(wanted);
    for px in bgra[..wanted].chunks_exact(4) {
        rgba.extend_from_slice(&[px[2], px[1], px[0], 0xff]);
    }
    Some(Thumbnail {
        width,
        height,
        rgba,
    })
}

/// Whether a picture is worth showing: a capture that came back one flat colour is a window the
/// system would not draw for us (a hardware-rendered one draws black), and the popup shows the
/// program's icon and title instead. Pure.
pub fn is_blank(thumbnail: &Thumbnail) -> bool {
    let Some(first) = thumbnail.rgba.first_chunk::<4>() else {
        return true;
    };
    thumbnail
        .rgba
        .chunks_exact(4)
        .all(|px| px[0] == first[0] && px[1] == first[1] && px[2] == first[2])
}

/// Which item of the row the pointer is over: the index into `sizes` (design pixels, in the order
/// the row is drawn), or `None` when it is outside the glass. The pointer counts only on the glass
/// itself, so the dock's window margins keep letting it through. Pure.
pub fn hovered(glass: Rect, sizes: &[f32], scale: f32, x: i32, y: i32) -> Option<usize> {
    if !glass.contains(x, y) {
        return None;
    }
    let gap = layout::px(layout::ICON_GAP, scale);
    let mut left = glass.left + layout::px(layout::DOCK_PADDING, scale);
    for (ix, size) in sizes.iter().enumerate() {
        let wide = layout::px(*size, scale);
        if x >= left && x < left + wide {
            return Some(ix);
        }
        left += wide + gap;
    }
    None
}

/// Where the popup stands for the item at `row` of a row of `sizes`: centred over that item, its
/// bottom edge `gap` above the glass, and kept on the monitor (a popup over the first icon would
/// otherwise hang off the screen's left edge). Pure.
pub fn popup_at(
    glass: Rect,
    row: usize,
    sizes: &[f32],
    scale: f32,
    size: (u32, u32),
    gap: f32,
    monitor: Rect,
) -> Rect {
    let (wide, tall) = (size.0 as i32, size.1 as i32);
    let step = layout::px(layout::ICON_GAP, scale);
    let mut left = glass.left + layout::px(layout::DOCK_PADDING, scale);
    let mut centre = glass.left + glass.width() / 2;
    for (ix, item) in sizes.iter().enumerate() {
        let item_wide = layout::px(*item, scale);
        if ix == row {
            centre = left + item_wide / 2;
            break;
        }
        left += item_wide + step;
    }
    let x = (centre - wide / 2).clamp(monitor.left, (monitor.right - wide).max(monitor.left));
    let y = glass.top - layout::px(gap, scale) - tall;
    Rect::from_xywh(x, y.max(monitor.top), wide, tall)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wide_window_is_made_narrower_and_keeps_its_proportions() {
        assert_eq!(fit(1920, 1080, 440, 320), (440, 248), "16:9 in a 440 box");
        assert_eq!(fit(800, 600, 440, 320), (427, 320), "cut by the height");
        assert_eq!(
            fit(1000, 1000, 440, 320),
            (320, 320),
            "square in a tall box"
        );
    }

    #[test]
    fn a_small_window_is_not_blown_up_and_nothing_divides_by_zero() {
        assert_eq!(fit(120, 80, 440, 320), (120, 80), "as it is");
        assert_eq!(fit(0, 80, 440, 320), (0, 0));
        assert_eq!(fit(120, 0, 440, 320), (0, 0));
        assert_eq!(fit(120, 80, 0, 320), (0, 0));
    }

    #[test]
    fn the_pixels_come_back_rgba_and_opaque() {
        // one blue pixel (BGRA) and one red one
        let bgra = [0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0x00];
        let shot = bgra_to_rgba(&bgra, 2, 1).expect("two pixels");
        assert_eq!(
            shot.rgba,
            vec![0x00, 0x00, 0xff, 0xff, 0xff, 0x00, 0x00, 0xff]
        );
        assert_eq!((shot.width, shot.height), (2, 1));
        assert_eq!(bgra_to_rgba(&bgra, 3, 1), None, "a short buffer is refused");
        assert_eq!(bgra_to_rgba(&bgra, 0, 0), None);
    }

    #[test]
    fn the_pointer_finds_the_item_it_is_over() {
        let glass = Rect::from_xywh(600, 900, 300, 72);
        // three 44 px icons, 10 px apart, 12 px of padding: 12 + 44 + 10 + 44 + 10 + 44 + 12 = 176
        let sizes = [44.0, 44.0, 44.0];
        let first = 600 + 12;
        assert_eq!(hovered(glass, &sizes, 1.0, first + 1, 930), Some(0));
        assert_eq!(
            hovered(glass, &sizes, 1.0, first + 44 + 10 + 5, 930),
            Some(1)
        );
        assert_eq!(
            hovered(glass, &sizes, 1.0, first + 44 + 10 + 44 + 10 + 5, 930),
            Some(2)
        );
        // the padding is not an item, and neither is outside the glass
        assert_eq!(hovered(glass, &sizes, 1.0, first - 2, 930), None);
        assert_eq!(
            hovered(glass, &sizes, 1.0, first + 1, 890),
            None,
            "above the glass"
        );
        assert_eq!(hovered(glass, &sizes, 1.0, glass.right + 1, 930), None);
    }

    #[test]
    fn the_popup_stands_over_its_item_and_stays_on_the_screen() {
        let monitor = Rect::from_xywh(0, 0, 1920, 1080);
        let glass = Rect::from_xywh(800, 1000, 300, 72);
        let sizes = [44.0, 44.0, 44.0];
        let popup = popup_at(glass, 1, &sizes, 1.0, (220, 160), 8.0, monitor);
        assert_eq!(popup.width(), 220);
        assert_eq!(popup.height(), 160);
        assert_eq!(popup.bottom, glass.top - 8, "above the glass");
        // centred on the second icon: 12 + 44 + 10 + 22 from the glass's left
        assert_eq!(popup.left + popup.width() / 2, 800 + 12 + 44 + 10 + 22);
        // the first icon's popup would hang off the left edge, so it is pushed in
        let left = Rect::from_xywh(4, 1000, 300, 72);
        let popup = popup_at(left, 0, &sizes, 1.0, (220, 160), 8.0, monitor);
        assert_eq!(popup.left, 0, "no further left than the screen");
    }

    #[test]
    fn a_picture_of_one_colour_is_not_worth_showing() {
        let black = Thumbnail {
            width: 2,
            height: 2,
            rgba: vec![0; 16],
        };
        assert!(is_blank(&black));
        let mut drawn = black.clone();
        drawn.rgba[8] = 0x40;
        assert!(!is_blank(&drawn));
        assert!(is_blank(&Thumbnail {
            width: 0,
            height: 0,
            rgba: Vec::new()
        }));
    }
}
