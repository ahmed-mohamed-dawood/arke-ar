// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! How the dock's row is cut into islands.
//!
//! The rule is one sentence: a run of widgets that sit next to each other share one surface, and a
//! widget that stands on its own takes a surface of its own. So the number of islands is not a
//! setting and not something saved — it is worked out from the row every time it is drawn.
//!
//! Nothing here touches a window or a widget: it takes the row as it is laid out (each slot's
//! place and width) and gives back the surfaces to draw behind it. That is what makes it testable.

/// One thing in the row, already placed: where it starts, how wide it is, and whether it stands
/// alone. A slot that stands alone takes a surface of its own and breaks the run around it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Slot {
    pub(crate) x: f32,
    pub(crate) width: f32,
    pub(crate) alone: bool,
}

impl Slot {
    pub(crate) fn new(x: f32, width: f32) -> Slot {
        Slot {
            x,
            width,
            alone: false,
        }
    }

    /// A slot that never shares its surface: the apps row, a gap, the island.
    pub(crate) fn alone(x: f32, width: f32) -> Slot {
        Slot {
            x,
            width,
            alone: true,
        }
    }
}

/// A surface to draw behind a run of slots: where it starts and how wide it is, in the row's own
/// coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pill {
    pub(crate) start: f32,
    pub(crate) width: f32,
}

impl Pill {
    pub(crate) fn end(&self) -> f32 {
        self.start + self.width
    }
}

/// The surfaces for one zone of the row, left to right in the row's coordinates.
///
/// `pad` is the room the surface keeps around its first and last slot, so the surface is wider
/// than the run by `pad` on each side. A zone with nothing in it has no surfaces.
pub(crate) fn pills(slots: &[Slot], pad: f32) -> Vec<Pill> {
    let mut out = Vec::new();
    let mut open: Option<f32> = None;
    for (at, slot) in slots.iter().enumerate() {
        let start = *open.get_or_insert(slot.x - pad);
        let last = slots.get(at + 1).is_none_or(|next| slot.alone || next.alone);
        if last {
            out.push(Pill {
                start,
                width: slot.x + slot.width + pad - start,
            });
            open = None;
        }
    }
    out
}

/// The space between two neighbours in the row: tight inside a surface, roomy between two of
/// them, so the gap itself says where one island ends and the next begins.
pub(crate) fn gap(inside: bool, pad: f32, between: f32) -> f32 {
    if inside {
        1.0
    } else {
        pad * 2.0 + between
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(widths: &[f32], alone: &[usize]) -> Vec<Slot> {
        let mut out = Vec::new();
        let mut x = 0.0;
        for (at, width) in widths.iter().enumerate() {
            out.push(if alone.contains(&at) {
                Slot::alone(x, *width)
            } else {
                Slot::new(x, *width)
            });
            x += width + 1.0;
        }
        out
    }

    #[test]
    fn an_empty_row_has_no_surfaces() {
        assert!(pills(&[], 6.0).is_empty());
    }

    #[test]
    fn one_widget_takes_one_surface_wider_than_itself_by_the_pad() {
        let slots = row(&[40.0], &[]);
        let got = pills(&slots, 6.0);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].start, -6.0);
        assert_eq!(got[0].width, 40.0 + 6.0 + 6.0);
    }

    #[test]
    fn neighbours_that_do_not_stand_alone_share_one_surface() {
        // clock, ram, battery: one island, as they are drawn next to each other.
        let slots = row(&[60.0, 50.0, 40.0], &[]);
        let got = pills(&slots, 6.0);
        assert_eq!(got.len(), 1, "three neighbours are one island");
        assert_eq!(got[0].start, -6.0);
        assert_eq!(got[0].end(), slots[2].x + slots[2].width + 6.0);
    }

    #[test]
    fn a_widget_that_stands_alone_breaks_the_run_on_both_sides() {
        // clock, apps, battery: the apps row is its own surface, so this is three islands.
        let slots = row(&[60.0, 120.0, 40.0], &[1]);
        let got = pills(&slots, 6.0);
        assert_eq!(got.len(), 3);
        assert_eq!(got[1].start, slots[1].x - 6.0);
        assert_eq!(got[1].width, 120.0 + 12.0);
    }

    #[test]
    fn two_alone_widgets_side_by_side_stay_two_surfaces() {
        let slots = row(&[60.0, 80.0], &[0, 1]);
        assert_eq!(pills(&slots, 6.0).len(), 2);
    }

    #[test]
    fn surfaces_never_overlap_and_are_in_order() {
        let slots = row(&[30.0, 40.0, 50.0, 60.0, 70.0], &[2]);
        let got = pills(&slots, 6.0);
        assert_eq!(got.len(), 3);
        for pair in got.windows(2) {
            assert!(
                pair[0].end() < pair[1].start,
                "a surface ends before the next one starts"
            );
        }
    }

    #[test]
    fn a_gap_is_tight_inside_a_surface_and_roomy_between_two() {
        let inside = gap(true, 6.0, 8.0);
        let between = gap(false, 6.0, 8.0);
        assert_eq!(inside, 1.0);
        assert_eq!(between, 20.0);
        assert!(between > inside);
    }
}
