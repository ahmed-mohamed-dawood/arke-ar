// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The direction the interface is laid out in, and the few helpers that follow it.
//!
//! GPUI keeps the direction (`gpui::layout_direction`): its layout engine mirrors rows and the
//! physical edges when it is right to left. The app sets it from the UI language (Hebrew is right
//! to left), and widgets that place things by hand ask here instead of assuming left to right.

pub use gpui::{LayoutDirection, is_rtl, layout_direction, set_layout_direction};

use gpui::Pixels;

/// Whether `locale` is written right to left. Hebrew is `he` (`iw` in older systems); Arabic,
/// Persian, Urdu and Yiddish are named too, so a later translation lays out correctly from the
/// start.
pub fn locale_is_rtl(locale: &str) -> bool {
    let lower = locale.to_ascii_lowercase();
    ["he", "iw", "ar", "fa", "ur", "yi"].iter().any(|code| {
        lower
            .strip_prefix(code)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(['-', '_']))
    })
}

/// Sets the layout direction for `locale`, as the language setting does.
pub fn follow_locale(locale: &str) {
    set_layout_direction(if locale_is_rtl(locale) {
        LayoutDirection::Rtl
    } else {
        LayoutDirection::Ltr
    });
}

/// A horizontal drag distance as the layout runs: negated right to left, where the start of a
/// row is on the right and a pointer moving right makes what it sizes smaller.
pub fn along_x(delta: Pixels) -> Pixels {
    if is_rtl() { -delta } else { delta }
}

/// `x` measured from the layout's start edge: from the left, or from the right when right to
/// left, in a window `width` wide.
pub fn from_start(x: Pixels, width: Pixels) -> Pixels {
    if is_rtl() { width - x } else { x }
}

/// Where a box of `size` sits when its start edge is `x` from the layout's start edge, in a
/// window `width` wide: the physical left to place it at.
pub fn box_left(x: Pixels, size: Pixels, width: Pixels) -> Pixels {
    if is_rtl() { width - x - size } else { x }
}

/// A rotation in radians as the layout runs: right to left a horizontal icon starts the other
/// way, so it turns the other way to point where it means to.
pub fn rotation(radians: f32) -> f32 {
    if is_rtl() { -radians } else { radians }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only right-to-left languages are, by themselves or with a region.
    #[test]
    fn right_to_left_locales_are_known() {
        for locale in ["he", "he-IL", "iw", "ar", "ar-EG", "fa", "ur", "yi"] {
            assert!(locale_is_rtl(locale), "{locale}");
        }
        for locale in ["en", "en-US", "de", "ja", "zh-TW", "ko", "haw"] {
            assert!(!locale_is_rtl(locale), "{locale}");
        }
    }

    /// Following a locale sets and clears the direction again.
    #[test]
    fn following_a_locale_sets_the_direction() {
        follow_locale("he");
        assert!(is_rtl());
        assert_eq!(along_x(gpui::px(8.)), gpui::px(-8.));
        follow_locale("en");
        assert!(!is_rtl());
        assert_eq!(along_x(gpui::px(8.)), gpui::px(8.));
    }

    /// A box hangs from the start edge: from the left, or from the right when right to left.
    #[test]
    fn a_box_hangs_from_the_start_edge() {
        set_layout_direction(LayoutDirection::Ltr);
        assert_eq!(
            box_left(gpui::px(10.), gpui::px(40.), gpui::px(300.)),
            gpui::px(10.)
        );
        set_layout_direction(LayoutDirection::Rtl);
        assert_eq!(
            box_left(gpui::px(10.), gpui::px(40.), gpui::px(300.)),
            gpui::px(250.)
        );
        set_layout_direction(LayoutDirection::Ltr);
    }

    /// A paragraph runs where its first strong character does, and with the interface when it
    /// has none.
    #[test]
    fn a_paragraph_follows_its_first_strong_character() {
        use gpui::{LayoutDirection, paragraph_direction};
        set_layout_direction(LayoutDirection::Ltr);
        assert_eq!(paragraph_direction("הסר…"), LayoutDirection::Rtl);
        assert_eq!(paragraph_direction("שלום abc"), LayoutDirection::Rtl);
        assert_eq!(
            paragraph_direction("C:\\Windows\\System32"),
            LayoutDirection::Ltr
        );
        assert_eq!(
            paragraph_direction("https://example.com/א"),
            LayoutDirection::Ltr
        );
        assert_eq!(paragraph_direction("123 ..."), LayoutDirection::Ltr);
        set_layout_direction(LayoutDirection::Rtl);
        assert_eq!(paragraph_direction("123 ..."), LayoutDirection::Rtl);
        set_layout_direction(LayoutDirection::Ltr);
    }

    /// A row is laid out from the left, then from the right, padding and all.
    #[gpui::test]
    fn a_row_runs_from_the_right_when_right_to_left(cx: &mut gpui::TestAppContext) {
        use gpui::{
            InteractiveElement as _, IntoElement as _, ParentElement as _, Styled as _, div, px,
        };

        let build = || {
            div()
                .flex()
                .flex_row()
                .w_full()
                .pl(px(10.))
                .child(
                    div()
                        .debug_selector(|| "row-first".to_owned())
                        .w(px(40.))
                        .h(px(10.)),
                )
                .child(
                    div()
                        .debug_selector(|| "row-second".to_owned())
                        .w(px(20.))
                        .h(px(10.)),
                )
                .into_any_element()
        };
        set_layout_direction(LayoutDirection::Ltr);
        let cx = crate::components::testing::open(cx, build);
        let first = cx.debug_bounds("row-first").expect("drawn");
        let second = cx.debug_bounds("row-second").expect("drawn");
        assert_eq!(first.left(), px(10.));
        assert_eq!(second.left(), px(50.));

        set_layout_direction(LayoutDirection::Rtl);
        crate::components::testing::redraw(cx);
        let first = cx.debug_bounds("row-first").expect("drawn");
        let second = cx.debug_bounds("row-second").expect("drawn");
        assert_eq!(first.right(), second.right() + px(40.));
        assert_eq!(second.right(), first.right() - px(40.));
        assert_eq!(
            second.right(),
            cx.update(|window, _| window.viewport_size()).width - px(50.)
        );
        set_layout_direction(LayoutDirection::Ltr);
    }
}
