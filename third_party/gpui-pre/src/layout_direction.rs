//! The direction the interface is laid out in.
//!
//! Left to right unless the app sets otherwise, for a right-to-left language
//! (Hebrew, Arabic). The layout engine reads it while it resolves a style:
//! a row runs from the right, and the physical edges (left and right padding,
//! margin, inset and border) trade places. The direction is kept per thread,
//! so each window and each test has its own.

use std::cell::Cell;

/// The direction a layout runs in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LayoutDirection {
    /// Left to right, as for English.
    #[default]
    Ltr,
    /// Right to left, as for Hebrew and Arabic.
    Rtl,
}

impl LayoutDirection {
    /// Whether this is right to left.
    pub const fn is_rtl(self) -> bool {
        matches!(self, Self::Rtl)
    }
}

thread_local! {
    static DIRECTION: Cell<LayoutDirection> = const { Cell::new(LayoutDirection::Ltr) };
}

/// Sets the direction layouts run in on this thread.
pub fn set_layout_direction(direction: LayoutDirection) {
    DIRECTION.with(|current| current.set(direction));
}

/// The direction layouts run in on this thread.
pub fn layout_direction() -> LayoutDirection {
    DIRECTION.with(Cell::get)
}

/// Whether layouts on this thread run right to left.
pub fn is_rtl() -> bool {
    layout_direction().is_rtl()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The direction is left to right until set, and can be put back.
    #[test]
    fn the_direction_is_set_for_the_thread() {
        assert_eq!(layout_direction(), LayoutDirection::Ltr);
        assert!(!is_rtl());
        set_layout_direction(LayoutDirection::Rtl);
        assert!(is_rtl());
        set_layout_direction(LayoutDirection::Ltr);
        assert_eq!(layout_direction(), LayoutDirection::Ltr);
    }
}
