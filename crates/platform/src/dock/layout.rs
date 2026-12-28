// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.
// Taken from rustyfiles (MIT), crates/rf-win/src/dock/layout.rs, commit 6598638280356b5477dfdb42015b336fca84b72e

//! Where the dock's glass goes and how big the window around it is, from a work area and a
//! scale. All of it is arithmetic on rectangles: nothing here touches a window, so it is tested
//! on every system.
//!
//! The numbers are rustyfiles' own, so that the port stays comparable with it: the glass is
//! [`MIDDLE_HEIGHT`] design pixels tall, [`MARGIN_BOTTOM`] above the work area's bottom edge (and
//! so above the taskbar), and centred on the work area. The WINDOW is larger than the glass on
//! every side: [`EDGE_MARGIN`] all around, [`WINDOW_HEADROOM`] above (an icon grown under the
//! pointer stands over the glass's top edge) and [`MIDDLE_RESERVE`] more on the left and the
//! right (the glass widens while the icons grow). What is outside the glass is transparent and
//! lets the pointer through, see [`super::hit`].

/// A rectangle in device pixels, in screen coordinates. `right` and `bottom` are exclusive, as
/// Windows' own `RECT` has them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    /// The left edge.
    pub left: i32,
    /// The top edge.
    pub top: i32,
    /// The right edge, not included.
    pub right: i32,
    /// The bottom edge, not included.
    pub bottom: i32,
}

impl Rect {
    /// The rectangle between these edges.
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    /// The rectangle at (`x`, `y`) this many pixels wide and tall.
    pub const fn from_xywh(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        }
    }

    /// How wide it is, never negative for a rectangle this module made.
    pub const fn width(&self) -> i32 {
        self.right - self.left
    }

    /// How tall it is, never negative for a rectangle this module made.
    pub const fn height(&self) -> i32 {
        self.bottom - self.top
    }

    /// Whether it has no area.
    pub const fn is_empty(&self) -> bool {
        self.width() <= 0 || self.height() <= 0
    }

    /// Whether it holds all of `other`.
    pub const fn covers(&self, other: &Rect) -> bool {
        other.left >= self.left
            && other.top >= self.top
            && other.right <= self.right
            && other.bottom <= self.bottom
    }

    /// Whether the point (`x`, `y`) is inside it (`right` and `bottom` are not).
    pub const fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

/// How far above the work area's bottom edge the glass's bottom edge stands, design px: the
/// gap Windows' own taskbar leaves between itself and a window above it.
pub const MARGIN_BOTTOM: f32 = 4.0;
/// The glass's height, design px.
pub const MIDDLE_HEIGHT: f32 = 72.0;
/// The glass's corner radius, design px.
pub const DEFAULT_RADIUS: f32 = 24.0;
/// An icon's side at rest, design px: what [`MIDDLE_HEIGHT`] holds.
pub const ICON_REST: f32 = 44.0;
/// The slack the design keeps between an icon and the glass's padding, design px.
pub const ICON_SLACK: f32 = 4.0;
/// The smallest an icon is drawn, design px: smaller is a dot, not a picture.
pub const ICON_MIN: f32 = 20.0;
/// The largest an icon is drawn, design px.
pub const ICON_MAX: f32 = 64.0;

/// The side of an icon for a glass `height` design px: what the height holds after the padding on
/// both sides and [`ICON_SLACK`], kept between [`ICON_MIN`] and [`ICON_MAX`]. At
/// [`MIDDLE_HEIGHT`] this is [`ICON_REST`]; a shorter glass gets a smaller icon rather than one
/// standing out of it, and the glass itself is never cut. Pure.
pub fn icon_side(height: f32) -> f32 {
    (height - 2.0 * DOCK_PADDING - ICON_SLACK).clamp(ICON_MIN, ICON_MAX)
}

/// The side an icon can be at so the whole row fits a glass `width` design px: what is left of the
/// width after the padding, the slots that are not icons and the gaps, shared between `apps`
/// icons. `ceiling` is the side the height gives; [`ICON_MIN`] is the floor, so a width too narrow
/// for even that keeps the floor and the row is what the glass cuts. Pure.
pub fn side_within(width: f32, apps: usize, others: usize, others_width: f32, ceiling: f32) -> f32 {
    let ceiling = ceiling.max(ICON_MIN);
    if apps == 0 {
        return ceiling;
    }
    let gaps = (apps + others).saturating_sub(1) as f32 * ICON_GAP;
    let room = width - 2.0 * DOCK_PADDING - others_width - gaps;
    (room / apps as f32).clamp(ICON_MIN, ceiling)
}
/// The glass's padding on every side, design px.
pub const DOCK_PADDING: f32 = 12.0;
/// A clock's width, design px: the time over the date, as Windows' own taskbar shows it.
pub const CLOCK_WIDTH: f32 = 72.0;

/// How wide the search button is, design px: an icon's cell, the narrowest the row draws that is
/// not the clock's own two lines.
pub const SEARCH_WIDTH: f32 = 34.0;
/// The room between two neighbouring items, design px.
pub const ICON_GAP: f32 = 10.0;
/// A separator's width, design px.
pub const SEPARATOR_WIDTH: f32 = 1.0;

/// Room kept around the glass inside its window, design px: the glass's anti-aliased edge and
/// the pixel the region keeps beyond it must lie inside the window, and nothing more. This is
/// all a window has on its sides and below, because of what the region does (see [`super::hit`]):
/// the system shows nothing of a window outside its region, so room for a shadow would be paid
/// for and never seen.
pub const EDGE_MARGIN: f32 = 4.0;
/// The room above the glass, design px: an icon grown 1.55 times and standing 12 px above the
/// glass's bottom edge reaches 21.2 px over its top edge, and a bounce takes it 10 px higher.
/// The room above the glass, design px: an icon grown 1.55 times and standing 12 px above the
/// glass's bottom edge reaches 21.2 px over its top edge, and a bounce takes it 10 px higher —
/// and a preview stands over the glass too (`preview::PREVIEW_HEIGHT` plus its gap), so the window
/// holds one whether or not one is up. It used to be made tall only while a preview was showing,
/// and growing the window under the pointer moved the row out from under it: the icon under the
/// mouse went, and came back when the pointer left.
pub const WINDOW_HEADROOM: f32 = 208.0;
/// What the window keeps beyond the side margin on each side, design px, for the glass widening
/// while the icons grow under the pointer.
pub const MIDDLE_RESERVE: f32 = 40.0;

/// Design pixels to device pixels, at a monitor's scale.
pub fn px(logical: f32, scale: f32) -> i32 {
    (logical * scale).round() as i32
}

/// The lowest line a dock may reach, in device px: the taskbar's own top while it shows, and the
/// screen's edge when it does not. `work` is the shell's work area, which leaves out both the
/// taskbar and the strip the dock keeps for itself, so the strip is given back to reach the
/// taskbar's line. A taskbar that is hidden or gone reserves nothing, and a work area still ending
/// where it was is the line it left behind: the dock stands on the screen's edge instead of on a
/// line nothing is standing on. Pure.
pub fn floor(work: Rect, strip: i32, monitor: Rect, taskbar_away: bool) -> i32 {
    if taskbar_away {
        return monitor.bottom;
    }
    (work.bottom + strip.max(0)).min(monitor.bottom)
}

/// The width of the glass for these item sizes (design px, in order) and this many thin
/// separators: the padding on both sides, the items, and a gap between every two neighbouring
/// items (separators are items too). Pure.
pub fn middle_width(icon_sizes: &[f32], separators: usize) -> f32 {
    let items = icon_sizes.len() + separators;
    if items == 0 {
        return 2.0 * DOCK_PADDING;
    }
    let icons: f32 = icon_sizes.iter().sum();
    2.0 * DOCK_PADDING + icons + separators as f32 * SEPARATOR_WIDTH + (items - 1) as f32 * ICON_GAP
}

/// The centre of each item in a row of `sizes` (design px) laid out with `gap` between them and
/// `padding` at both ends: the distances [`magnified`] measures are from these. Pure.
pub fn centers(sizes: &[f32], padding: f32, gap: f32) -> Vec<f32> {
    let mut at = padding;
    sizes
        .iter()
        .map(|size| {
            let centre = at + size / 2.0;
            at += size + gap;
            centre
        })
        .collect()
}

/// How big each icon is while the pointer stands at `pointer` (design px across the row): the icon
/// under it is `max`, the ones beside it grow by a falloff of how far their centre is from the
/// pointer, and an icon past `reach` keeps its `rest` size. The falloff is a cosine, so the growth
/// reaches nothing at `reach` and the row neither jumps nor stops short as the pointer crosses an
/// icon: at half of `reach` an icon has half the growth, which is what makes a dock read as a
/// curve rather than as one big icon. `centers` is [`centers`] of the row's own sizes. Pure.
pub fn magnified(centers: &[f32], pointer: f32, rest: f32, max: f32, reach: f32) -> Vec<f32> {
    let grow = (max - rest).max(0.0);
    if reach <= 0.0 {
        return vec![rest; centers.len()];
    }
    centers
        .iter()
        .map(|centre| {
            let distance = (centre - pointer).abs();
            if distance >= reach {
                return rest;
            }
            let weight = 0.5 * (1.0 + (core::f32::consts::PI * distance / reach).cos());
            rest + grow * weight
        })
        .collect()
}

/// How much of the pointer's growth an icon `cells` from it takes: the whole of it under the
/// pointer, a cosine falloff beside it, and nothing at `reach` or past it. This is what makes a
/// dock read as a curve — the icon under the pointer grows, the ones beside it grow less, and the
/// row changes nothing at the boundary between two cells because the curve is continuous. Pure.
pub fn falloff(cells: f32, reach: f32) -> f32 {
    if reach <= 0.0 {
        return 0.0;
    }
    let distance = cells.abs();
    if distance >= reach {
        return 0.0;
    }
    0.5 * (1.0 + (core::f32::consts::PI * distance / reach).cos())
}

/// The cell whose centre is nearest `pointer` (design px along the row): where a dragged icon
/// would land. `None` for an empty row. Pure.
pub fn nearest(centres: &[f32], pointer: f32) -> Option<usize> {
    centres
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            (*a - pointer)
                .abs()
                .total_cmp(&(*b - pointer).abs())
        })
        .map(|(ix, _)| ix)
}

/// Where the glass stands across the work area.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Across {
    /// Centred on the work area, as Windows' own taskbar centres its icons.
    #[default]
    Middle,
    /// Against the work area's left edge.
    Start,
    /// Against its right edge.
    End,
}

/// The smallest rectangle holding both: the window the glass sits in and the preview standing over
/// it, so that one window holds the two. Pure.
pub fn union(a: Rect, b: Rect) -> Rect {
    Rect {
        left: a.left.min(b.left),
        top: a.top.min(b.top),
        right: a.right.max(b.right),
        bottom: a.bottom.max(b.bottom),
    }
}

/// Whether two rectangles share any area: a window standing over the glass, for one. Pure.
pub fn meets(a: Rect, b: Rect) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

/// The glass for a dock `width` design pixels wide and `height` tall, `gap` above the work area's
/// bottom edge, standing `across` it (`work` is the monitor's work area: the screen without the
/// taskbar). A dock wider than the work area is cut to it. Pure.
pub fn island_at(
    work: Rect,
    scale: f32,
    width: f32,
    height: f32,
    gap: f32,
    across: Across,
) -> Rect {
    let bottom = work.bottom - px(gap, scale);
    let h = px(height, scale);
    let w = px(width, scale).max(0).min(work.width().max(0));
    let x = match across {
        Across::Middle => work.left + (work.width() - w) / 2,
        Across::Start => work.left,
        Across::End => work.right - w,
    };
    Rect::from_xywh(x, bottom - h, w, h)
}

/// The islands of a split dock: the `widths` (design px) of the start, the centre and the end
/// island, each `height` tall and `gap` above the work area's bottom edge, `space` apart, with the
/// group standing `across` the work area. An island of no width is `None`, and a dock whose three
/// islands do not fit is cut to the work area's width. Pure.
pub fn islands_at(
    work: Rect,
    scale: f32,
    widths: [f32; 3],
    height: f32,
    gap: f32,
    space: f32,
    across: Across,
) -> [Option<Rect>; 3] {
    let between = px(space, scale).max(0);
    let sizes: [i32; 3] = widths.map(|width| px(width, scale).max(0));
    let total = sizes[0] + sizes[1] + sizes[2] + between * 2;
    let room = work.width().max(0);
    let width = total.min(room);
    let bottom = work.bottom - px(gap, scale);
    let top = bottom - px(height, scale);
    let mut left = match across {
        Across::Middle => work.left + (room - width) / 2,
        Across::Start => work.left,
        Across::End => work.right - width,
    };
    let mut out: [Option<Rect>; 3] = [None; 3];
    for (ix, size) in sizes.iter().enumerate() {
        let size = if total > room {
            // too wide: every island keeps a share of what is there
            (i64::from(*size) * i64::from(room) / i64::from(total.max(1))) as i32
        } else {
            *size
        };
        if size > 0 {
            let right = (left + size).min(work.right);
            if right > left {
                out[ix] = Some(Rect::from_xywh(left, top, right - left, bottom - top));
            }
            left = right + between;
        }
    }
    out
}

/// The rectangle the dock stands across: the work area, widened to the monitor's own left and
/// right edges. The work area is narrower than the monitor when the taskbar sits on a side, and
/// centring on it would put the dock off the screen's middle; its bottom stays the work area's, so
/// the dock still stands above the taskbar. Pure.
pub fn across_area(monitor: Rect, work: Rect) -> Rect {
    Rect {
        left: monitor.left,
        top: work.top,
        right: monitor.right,
        bottom: work.bottom,
    }
}

/// The glass of a dock that fills the screen: the whole `across` area, from the screen's left edge
/// to its right one, `height` tall and `gap` above the work area's bottom edge. The row's own width
/// has nothing to say about it; where the slots stand inside it is the row's business. Pure.
pub fn island_full(across: Rect, scale: f32, height: f32, gap: f32) -> Rect {
    let bottom = across.bottom - px(gap, scale);
    let h = px(height, scale);
    Rect::from_xywh(across.left, bottom - h, across.width().max(0), h)
}

/// [`island_at`] as the dock stood before it had settings: in the middle, [`MIDDLE_HEIGHT`] tall,
/// [`MARGIN_BOTTOM`] above the work area's bottom edge. Pure.
pub fn island(work: Rect, scale: f32, width: f32) -> Rect {
    island_at(
        work,
        scale,
        width,
        MIDDLE_HEIGHT,
        MARGIN_BOTTOM,
        Across::Middle,
    )
}

/// An island's window and the glass inside it, device px, screen coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    /// The window: the glass plus its margins. The margins are transparent and let the pointer
    /// through.
    pub window: Rect,
    /// The glass at rest: exactly the rectangle [`island`] gave.
    pub glass: Rect,
}

impl Placement {
    /// The distances from the window's edges to the glass: left, top, right, bottom.
    pub fn margins(&self) -> [i32; 4] {
        [
            self.glass.left - self.window.left,
            self.glass.top - self.window.top,
            self.window.right - self.glass.right,
            self.window.bottom - self.glass.bottom,
        ]
    }

    /// The glass in the window's own coordinates: x, y, width, height.
    pub fn glass_in_window(&self) -> [f32; 4] {
        let [left, top, ..] = self.margins();
        [
            left as f32,
            top as f32,
            self.glass.width() as f32,
            self.glass.height() as f32,
        ]
    }
}

/// The window for this glass: [`EDGE_MARGIN`] on every side, [`WINDOW_HEADROOM`] above it and
/// [`MIDDLE_RESERVE`] more on the left and the right, all cut to `monitor` (a margin that would
/// reach into the next monitor, or off the screen, holds nothing that could be seen). The glass
/// stays exactly where [`island`] put it, so only the window grows. Pure.
pub fn placement(glass: Rect, monitor: Rect, scale: f32) -> Placement {
    let edge = px(EDGE_MARGIN, scale);
    let head = px(WINDOW_HEADROOM, scale);
    let reserve = px(MIDDLE_RESERVE, scale);
    Placement {
        window: inflate_within(glass, edge + reserve, edge + reserve, head, edge, monitor),
        glass,
    }
}

/// Grows `glass` by these margins and keeps it inside `monitor`. Pure.
fn inflate_within(
    glass: Rect,
    left: i32,
    right: i32,
    top: i32,
    bottom: i32,
    monitor: Rect,
) -> Rect {
    Rect {
        left: (glass.left - left).max(monitor.left.min(glass.left)),
        top: (glass.top - top).max(monitor.top.min(glass.top)),
        right: (glass.right + right).min(monitor.right.max(glass.right)),
        bottom: (glass.bottom + bottom).min(monitor.bottom.max(glass.bottom)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 1920 x 1040 work area: a 1080-tall screen with Windows' 40 px taskbar at the bottom.
    const WORK: Rect = Rect::from_xywh(0, 0, 1920, 1040);

    #[test]
    fn a_dock_stands_on_the_taskbars_line_and_on_the_screens_edge_when_it_goes() {
        // A 1080-tall screen with Windows' 40 px taskbar at the bottom, and the dock's own 84 px
        // strip taken out of the work area as well: it ends at 956.
        let monitor = Rect::from_xywh(0, 0, 1920, 1080);
        let work = Rect::from_xywh(0, 0, 1920, 956);
        assert_eq!(floor(work, 84, monitor, false), 1040, "the taskbar's own top");
        // The taskbar goes, and the work area still ends where it was: the dock stands on the
        // screen's edge instead of on the line the taskbar left behind.
        assert_eq!(floor(work, 84, monitor, true), 1080, "the screen's edge");
        // A work area that already reaches the screen's edge is the same line either way.
        let full = Rect::from_xywh(0, 0, 1920, 996);
        assert_eq!(floor(full, 84, monitor, false), 1080, "the strip given back");
        assert_eq!(floor(full, 84, monitor, true), 1080, "and with the taskbar gone");
    }

    #[test]
    fn a_dragged_icon_lands_in_the_cell_nearest_the_pointer() {
        // Three cells of 44 with 10 between them, 12 of padding: centres at 34, 88, 142.
        let centres = centers(&[44.0, 44.0, 44.0], 12.0, 10.0);
        assert_eq!(nearest(&centres, 0.0), Some(0), "before the first");
        assert_eq!(nearest(&centres, 88.0), Some(1), "on the second");
        assert_eq!(nearest(&centres, 120.0), Some(1), "past it, nearer to it");
        assert_eq!(nearest(&centres, 130.0), Some(2), "nearer the third");
        assert_eq!(nearest(&[], 10.0), None, "no cells, no place");
    }

    #[test]
    fn the_growth_beside_the_pointer_falls_away_with_the_distance() {
        assert_eq!(falloff(0.0, 2.5), 1.0, "the icon under the pointer");
        assert_eq!(falloff(2.5, 2.5), 0.0, "at the reach: its own size");
        assert_eq!(falloff(3.0, 2.5), 0.0, "and nothing past it");
        // Half way is half the growth, and the same on both sides of the pointer.
        assert!((falloff(1.25, 2.5) - 0.5).abs() < 0.001, "half way is half");
        assert_eq!(falloff(-1.25, 2.5), falloff(1.25, 2.5), "either side");
        // The third icon away is barely grown: the row is a curve, not two steps.
        let near = falloff(2.0, 2.5);
        assert!(near > 0.0 && near < 0.2, "barely grown: {near}");
    }

    #[test]
    fn the_icon_under_the_pointer_is_the_largest() {
        // Three icons of 28, ten apart, twelve of padding: centres at 26, 64, 102.
        let sizes = [28.0, 28.0, 28.0];
        let centres = centers(&sizes, 12.0, 10.0);
        assert_eq!(centres, vec![26.0, 64.0, 102.0], "the row's centres");
        let grown = magnified(&centres, 64.0, 28.0, 44.0, 76.0);
        assert_eq!(grown[1], 44.0, "the icon under the pointer is full size");
        // 38 from the pointer is half of `reach`, so half the growth: 28 + 16 / 2.
        assert_eq!(grown[0], 36.0, "its neighbour, half grown");
        assert_eq!(grown[2], 36.0, "and the other one");
    }

    #[test]
    fn an_icon_past_the_reach_is_its_rest_size() {
        let centres = centers(&[28.0, 28.0, 28.0, 28.0, 28.0], 12.0, 10.0);
        let grown = magnified(&centres, 26.0, 28.0, 44.0, 40.0);
        assert_eq!(grown[0], 44.0, "the one under the pointer");
        assert_eq!(grown[2], 28.0, "two pitches away is past the reach");
        assert_eq!(grown[4], 28.0, "and the far end is untouched");
    }

    #[test]
    fn the_growth_never_jumps_between_two_icons() {
        // Walk the pointer across the row a tenth of a pixel at a time: no icon's size may change
        // by more than a hair in one step, or the dock would twitch as the pointer moves.
        let centres = centers(&[28.0, 28.0, 28.0, 28.0], 12.0, 10.0);
        let mut was = magnified(&centres, 0.0, 28.0, 44.0, 76.0);
        let mut at = 0.0;
        while at < 200.0 {
            at += 0.1;
            let now = magnified(&centres, at, 28.0, 44.0, 76.0);
            for (a, b) in was.iter().zip(&now) {
                assert!((a - b).abs() < 0.2, "no step in size: {a} then {b}");
            }
            was = now;
        }
    }

    #[test]
    fn a_window_over_the_glass_meets_it() {
        let glass = Rect::new(500, 700, 780, 790);
        assert!(
            meets(glass, Rect::new(0, 0, 1280, 800)),
            "a maximised window"
        );
        assert!(
            meets(glass, Rect::new(600, 750, 900, 900)),
            "over its corner"
        );
        assert!(
            !meets(glass, Rect::new(0, 0, 500, 800)),
            "ending where it starts"
        );
        assert!(
            !meets(glass, Rect::new(900, 700, 1200, 790)),
            "to its right"
        );
        assert!(!meets(glass, Rect::new(500, 0, 780, 700)), "above it");
    }

    #[test]
    fn the_glass_can_stand_against_either_edge() {
        let left = island_at(
            WORK,
            1.0,
            720.0,
            MIDDLE_HEIGHT,
            MARGIN_BOTTOM,
            Across::Start,
        );
        assert_eq!(left.left, WORK.left, "against the left edge");
        let right = island_at(WORK, 1.0, 720.0, MIDDLE_HEIGHT, MARGIN_BOTTOM, Across::End);
        assert_eq!(right.right, WORK.right, "against the right edge");
    }

    #[test]
    fn a_window_holds_the_glass_and_the_preview_over_it() {
        let glass_window = Rect::from_xywh(600, 900, 400, 200);
        let preview = Rect::from_xywh(700, 700, 240, 190);
        let both = union(glass_window, preview);
        assert_eq!(both, Rect::from_xywh(600, 700, 400, 400));
        assert!(both.covers(&glass_window) && both.covers(&preview));
        assert_eq!(union(preview, glass_window), both, "either order");
        assert_eq!(union(glass_window, glass_window), glass_window);
    }

    #[test]
    fn three_islands_stand_across_the_work_area_with_their_gaps() {
        let work = Rect::from_xywh(0, 0, 1920, 1040);
        let out = islands_at(
            work,
            1.0,
            [200.0, 720.0, 160.0],
            72.0,
            4.0,
            12.0,
            Across::Middle,
        );
        let start = out[0].expect("a start island");
        let middle = out[1].expect("a middle island");
        let end = out[2].expect("an end island");
        assert_eq!(start.width(), 200);
        assert_eq!(middle.width(), 720);
        assert_eq!(end.width(), 160);
        assert_eq!(middle.left - start.right, 12, "the space between");
        assert_eq!(end.left - middle.right, 12);
        assert_eq!(
            start.left + (end.right - start.left) / 2,
            work.left + work.width() / 2,
            "the group is centred"
        );
        assert_eq!(work.bottom - start.bottom, 4, "the gap under it");
        assert_eq!(start.height(), 72);
    }

    #[test]
    fn an_island_with_nothing_in_it_takes_no_room() {
        let work = Rect::from_xywh(0, 0, 1920, 1040);
        let out = islands_at(
            work,
            1.0,
            [200.0, 720.0, 0.0],
            72.0,
            4.0,
            12.0,
            Across::Middle,
        );
        assert!(out[2].is_none(), "an empty end island");
        let start = out[0].expect("a start island");
        let middle = out[1].expect("a middle island");
        assert_eq!(middle.right - start.left, 932);
    }

    #[test]
    fn the_group_can_stand_against_either_edge() {
        let work = Rect::from_xywh(0, 0, 1920, 1040);
        let left = islands_at(
            work,
            1.0,
            [200.0, 720.0, 160.0],
            72.0,
            4.0,
            12.0,
            Across::Start,
        );
        assert_eq!(left[0].expect("start").left, work.left);
        let right = islands_at(
            work,
            1.0,
            [200.0, 720.0, 160.0],
            72.0,
            4.0,
            12.0,
            Across::End,
        );
        assert_eq!(right[2].expect("end").right, work.right);
    }

    #[test]
    fn a_split_dock_wider_than_the_screen_is_cut_to_it() {
        let work = Rect::from_xywh(0, 0, 800, 600);
        let out = islands_at(
            work,
            1.0,
            [400.0, 400.0, 400.0],
            72.0,
            4.0,
            0.0,
            Across::Middle,
        );
        let start = out[0].expect("start");
        let end = out[2].expect("end");
        assert!(
            start.left >= work.left && end.right <= work.right,
            "on the screen"
        );
    }

    #[test]
    fn a_taskbar_on_a_side_does_not_move_the_dock_off_the_middle() {
        // a 1920-wide screen with a 48 px taskbar down its right side
        let monitor = Rect::from_xywh(0, 0, 1920, 1080);
        let work = Rect::from_xywh(0, 0, 1872, 1080);
        assert_eq!(
            across_area(monitor, work),
            Rect::new(0, 0, 1920, 1080),
            "the monitor's own width, the work area's bottom"
        );
        let glass = island_at(
            across_area(monitor, work),
            1.0,
            720.0,
            MIDDLE_HEIGHT,
            MARGIN_BOTTOM,
            Across::Middle,
        );
        assert_eq!(
            glass.left + glass.width() / 2,
            monitor.left + monitor.width() / 2,
            "the screen's middle, not the work area's"
        );
        // the same on a monitor that is not the first one
        let second = Rect::from_xywh(1920, 0, 1280, 1024);
        let glass = island_at(
            across_area(second, second),
            1.0,
            720.0,
            MIDDLE_HEIGHT,
            MARGIN_BOTTOM,
            Across::Middle,
        );
        assert_eq!(glass.left + glass.width() / 2, 1920 + 640);
    }

    #[test]
    fn a_height_and_a_gap_of_the_users_own() {
        let glass = island_at(WORK, 1.0, 720.0, 56.0, 12.0, Across::Middle);
        assert_eq!(glass.height(), 56, "the height the user chose");
        assert_eq!(WORK.bottom - glass.bottom, 12, "the gap under it");
        // The middle is still the middle at any height.
        assert_eq!(glass.left + glass.width() / 2, WORK.left + WORK.width() / 2);
    }

    #[test]
    fn the_glass_sits_above_the_taskbar_and_is_centred() {
        // 720 design px wide, at 100 %
        let glass = island(WORK, 1.0, 720.0);
        assert_eq!(glass, Rect::from_xywh(600, 1040 - 4 - 72, 720, 72));
        assert_eq!(
            glass.bottom,
            WORK.bottom - MARGIN_BOTTOM as i32,
            "the margin is what keeps it off the taskbar"
        );
        assert_eq!(
            glass.left + glass.right,
            WORK.right,
            "centred on the work area"
        );
        // at 150 % everything scales with it
        let big = island(WORK, 1.5, 720.0);
        assert_eq!(big.height(), 108);
        assert_eq!(big.bottom, WORK.bottom - 6);
        assert_eq!(big.width(), 1080);
    }

    #[test]
    fn a_dock_wider_than_the_work_area_is_cut_to_it() {
        let glass = island(Rect::from_xywh(0, 0, 300, 200), 1.0, 720.0);
        assert_eq!(glass.width(), 300);
        assert_eq!(glass.left, 0);
    }

    #[test]
    fn the_window_holds_the_glass_and_the_room_an_icon_grows_into() {
        let glass = island(WORK, 1.0, 720.0);
        let place = placement(glass, Rect::from_xywh(0, 0, 1920, 1080), 1.0);
        assert_eq!(place.glass, glass);
        assert_eq!(place.margins(), [44, 34, 44, 4]);
        assert!(place.window.covers(&glass));
        // the glass's own coordinates inside the window
        assert_eq!(place.glass_in_window(), [44.0, 34.0, 720.0, 72.0]);
    }

    #[test]
    fn a_window_never_reaches_into_the_next_monitor() {
        // a dock whose left side stands on the screen's edge keeps only the margin that is on it
        let glass = Rect::from_xywh(0, 100, 720, 72);
        let place = placement(glass, Rect::from_xywh(0, 0, 1920, 1080), 1.0);
        assert_eq!(place.window.left, 0, "no room to the left of the screen");
        assert_eq!(place.margins()[0], 0);
        assert_eq!(place.window.right, 720 + 44);
    }

    #[test]
    fn a_display_at_another_scale_keeps_the_glass_above_the_taskbar_and_centred() {
        // 125 %: every design pixel is 1.25 device pixels, the margin included
        let glass = island(WORK, 1.25, 720.0);
        assert_eq!(glass.height(), 90, "72 design px at 125 %");
        assert_eq!(
            glass.bottom,
            WORK.bottom - 5,
            "a 4 px margin is 5 device px"
        );
        assert_eq!(glass.left + glass.right, WORK.right);
        // 150 %: the window around it grows with the glass, and no margin loses a pixel
        let place = placement(glass, Rect::from_xywh(0, 0, 1920, 1080), 1.25);
        assert_eq!(
            place.margins(),
            [55, 43, 55, 5],
            "44 / 34 / 44 / 4 at 125 %"
        );
        let glass = island(WORK, 1.5, 720.0);
        let place = placement(glass, Rect::from_xywh(0, 0, 1920, 1080), 1.5);
        assert_eq!(
            place.margins(),
            [66, 51, 66, 6],
            "44 / 34 / 44 / 4 at 150 %"
        );
        assert!(place.window.covers(&place.glass));
    }

    #[test]
    fn a_screen_too_short_for_the_window_keeps_the_window_on_it() {
        // a work area 80 px tall cannot hold a 72 px glass and 34 px of headroom above it: the
        // headroom gives way, not the glass, and the window never leaves the monitor
        let work = Rect::from_xywh(0, 0, 800, 80);
        let monitor = Rect::from_xywh(0, 0, 800, 80);
        let glass = island(work, 1.0, 720.0);
        assert_eq!(glass, Rect::from_xywh(40, 4, 720, 72));
        let place = placement(glass, monitor, 1.0);
        assert!(
            place.window.covers(&glass),
            "the glass is whole: {:?}",
            place.window
        );
        assert_eq!(place.window.top, 0, "no headroom left above it");
        assert_eq!(place.window.bottom, 80);
        // and a glass that does not fit at all is cut to the work area, never negative
        let tiny = island(Rect::from_xywh(0, 0, 10, 40), 1.0, 720.0);
        assert_eq!(tiny.width(), 10);
        assert_eq!(
            tiny.height(),
            72,
            "the height is the design height: the work area is shorter, not narrower"
        );
    }

    #[test]
    fn an_empty_row_is_a_glass_the_padding_wide() {
        let width = middle_width(&[], 0);
        assert_eq!(width, 2.0 * DOCK_PADDING);
        let glass = island(WORK, 1.0, width);
        assert_eq!(glass.width(), 24);
        assert_eq!(glass.left + glass.right, WORK.right, "still centred");
    }

    #[test]
    fn an_icon_fits_the_glass_height_it_is_given() {
        assert_eq!(
            icon_side(MIDDLE_HEIGHT),
            ICON_REST,
            "the height the dock has always had"
        );
        assert_eq!(icon_side(56.0), 28.0, "the short glass");
        assert_eq!(icon_side(88.0), 60.0, "the tall one");
        assert_eq!(icon_side(20.0), ICON_MIN, "a dot is not an icon");
        assert_eq!(
            icon_side(400.0),
            ICON_MAX,
            "nor is a picture the glass cannot hold"
        );
        // From the shortest glass the smallest icon fits in, the icon and its padding stay inside
        // the glass: nothing is cut and no part of it stands where the pointer does not reach. (A
        // glass shorter than that keeps the smallest icon and is too small for it; the settings
        // never offer one — their shortest is 56.)
        for height in [44.0, 56.0, 72.0, 88.0, 120.0] {
            let side = icon_side(height);
            assert!(
                side + 2.0 * DOCK_PADDING <= height,
                "{side} in a {height} glass"
            );
        }
    }

    #[test]
    fn the_width_is_the_items_the_gaps_and_the_padding() {
        assert_eq!(middle_width(&[], 0), 2.0 * DOCK_PADDING);
        // four icons of 44 and no separator: padding both sides and three gaps
        assert_eq!(middle_width(&[44.0; 4], 0), 24.0 + 176.0 + 30.0);
        // a separator counts as an item: one more gap and its own width
        assert_eq!(middle_width(&[44.0; 2], 1), 24.0 + 88.0 + 1.0 + 20.0);
    }
}
