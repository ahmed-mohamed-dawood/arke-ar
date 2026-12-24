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

/// The direction a paragraph of `text` runs in: that of its first strong character (a letter,
/// as the bidi algorithm has it), or the interface's when it has none (spaces, digits and
/// punctuation only). A Hebrew sentence ending with "…" or "?" keeps its punctuation at the
/// reading end, while a path or a URL stays left to right.
pub fn paragraph_direction(text: &str) -> LayoutDirection {
    for c in text.chars() {
        if c.is_alphabetic() {
            return if is_rtl_char(c) {
                LayoutDirection::Rtl
            } else {
                LayoutDirection::Ltr
            };
        }
    }
    layout_direction()
}

/// Whether `c` is a letter of a right-to-left script: Hebrew, Arabic, Syriac, Thaana, N'Ko,
/// Samaritan, Mandaic, the Arabic presentation forms, and Adlam.
fn is_rtl_char(c: char) -> bool {
    matches!(
        u32::from(c),
        0x0590..=0x05FF
            | 0x0600..=0x08FF
            | 0xFB1D..=0xFDFF
            | 0xFE70..=0xFEFF
            | 0x10800..=0x10FFF
            | 0x1E800..=0x1EFFF
    )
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

    /// A paragraph runs where its first strong character does, and with the interface when it
    /// has none.
    #[test]
    fn a_paragraph_follows_its_first_strong_character() {
        set_layout_direction(LayoutDirection::Ltr);
        assert_eq!(paragraph_direction("הסר…"), LayoutDirection::Rtl);
        assert_eq!(paragraph_direction("שלום abc"), LayoutDirection::Rtl);
        assert_eq!(paragraph_direction("C:\\Windows\\System32"), LayoutDirection::Ltr);
        assert_eq!(paragraph_direction("https://example.com/א"), LayoutDirection::Ltr);
        assert_eq!(paragraph_direction("123 ..."), LayoutDirection::Ltr);
        set_layout_direction(LayoutDirection::Rtl);
        assert_eq!(paragraph_direction("123 ..."), LayoutDirection::Rtl);
        set_layout_direction(LayoutDirection::Ltr);
    }
}
