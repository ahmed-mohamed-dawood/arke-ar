// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Arke's mark in the UI: 16 px at the top of the sidebar and a larger one on the About page.
//!
//! The mark is multi-color, so it is a PNG (`cargo run -p genicon` renders it from the SVGs at 2x)
//! rather than an SVG drawn as a one-color mask like the UI icons.

use std::sync::{Arc, LazyLock};

use gpui::{AnyElement, Image, ImageFormat, IntoElement, ParentElement, Styled, div, img};

use crate::theme;

/// The colours the mark comes in, in the order the settings page shows them (`0` there is
/// automatic, which is none of these).
pub(crate) const COLORS: [&str; 12] = [
    "blue", "indigo", "violet", "purple", "magenta", "red", "orange", "amber", "green", "teal",
    "cyan", "black",
];

/// Each colour's 32 px (the sidebar), 96 px (About) and 256 px (a window's icon) pictures. The
/// 1024 px master stays out of the exe: only `genicon` needs it, for the `.ico`.
static FILES: [(&str, &[u8], &[u8], &[u8]); 12] = [
    (
        "blue",
        include_bytes!("../assets/brand/colors/blue-32.png"),
        include_bytes!("../assets/brand/colors/blue-96.png"),
        include_bytes!("../assets/brand/colors/blue-256.png"),
    ),
    (
        "indigo",
        include_bytes!("../assets/brand/colors/indigo-32.png"),
        include_bytes!("../assets/brand/colors/indigo-96.png"),
        include_bytes!("../assets/brand/colors/indigo-256.png"),
    ),
    (
        "violet",
        include_bytes!("../assets/brand/colors/violet-32.png"),
        include_bytes!("../assets/brand/colors/violet-96.png"),
        include_bytes!("../assets/brand/colors/violet-256.png"),
    ),
    (
        "purple",
        include_bytes!("../assets/brand/colors/purple-32.png"),
        include_bytes!("../assets/brand/colors/purple-96.png"),
        include_bytes!("../assets/brand/colors/purple-256.png"),
    ),
    (
        "magenta",
        include_bytes!("../assets/brand/colors/magenta-32.png"),
        include_bytes!("../assets/brand/colors/magenta-96.png"),
        include_bytes!("../assets/brand/colors/magenta-256.png"),
    ),
    (
        "red",
        include_bytes!("../assets/brand/colors/red-32.png"),
        include_bytes!("../assets/brand/colors/red-96.png"),
        include_bytes!("../assets/brand/colors/red-256.png"),
    ),
    (
        "orange",
        include_bytes!("../assets/brand/colors/orange-32.png"),
        include_bytes!("../assets/brand/colors/orange-96.png"),
        include_bytes!("../assets/brand/colors/orange-256.png"),
    ),
    (
        "amber",
        include_bytes!("../assets/brand/colors/amber-32.png"),
        include_bytes!("../assets/brand/colors/amber-96.png"),
        include_bytes!("../assets/brand/colors/amber-256.png"),
    ),
    (
        "green",
        include_bytes!("../assets/brand/colors/green-32.png"),
        include_bytes!("../assets/brand/colors/green-96.png"),
        include_bytes!("../assets/brand/colors/green-256.png"),
    ),
    (
        "teal",
        include_bytes!("../assets/brand/colors/teal-32.png"),
        include_bytes!("../assets/brand/colors/teal-96.png"),
        include_bytes!("../assets/brand/colors/teal-256.png"),
    ),
    (
        "cyan",
        include_bytes!("../assets/brand/colors/cyan-32.png"),
        include_bytes!("../assets/brand/colors/cyan-96.png"),
        include_bytes!("../assets/brand/colors/cyan-256.png"),
    ),
    (
        "black",
        include_bytes!("../assets/brand/colors/black-32.png"),
        include_bytes!("../assets/brand/colors/black-96.png"),
        include_bytes!("../assets/brand/colors/black-256.png"),
    ),
];

static SMALL: LazyLock<Vec<Arc<Image>>> =
    LazyLock::new(|| FILES.iter().map(|f| png(f.1)).collect());
static LARGE: LazyLock<Vec<Arc<Image>>> =
    LazyLock::new(|| FILES.iter().map(|f| png(f.2)).collect());

/// Where `name` sits in [`COLORS`]; the first colour for a name that isn't one.
pub(crate) fn ix(name: &str) -> usize {
    COLORS.iter().position(|c| *c == name).unwrap_or_default()
}

/// The colour the mark is drawn in now: the one chosen, or automatic, which is the dark mark on a
/// dark interface and the blue one on a light.
pub(crate) fn shown() -> &'static str {
    match crate::prefs::icon_color() {
        0 if crate::theme::is_dark() => "black",
        0 => "blue",
        choice => COLORS[(choice as usize - 1).min(COLORS.len() - 1)],
    }
}

fn png(bytes: &'static [u8]) -> Arc<Image> {
    Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec()))
}

/// Sidebar mark: 16 px, centered on the sidebar's icon column (the Home row and the tree icons
/// below it), with a little more room before the back button than between the nav buttons.
pub(crate) fn sidebar_mark() -> impl IntoElement {
    div()
        .flex_none()
        .ml(theme::s_4())
        .mr(theme::s_8())
        .child(img(SMALL[ix(shown())].clone()).size(theme::icon()))
}

/// The mark in a drawn Arke window, `size` wide (the welcome page's pictures).
pub(crate) fn drawn_mark(size: gpui::Pixels) -> impl IntoElement {
    img(LARGE[ix(shown())].clone()).size(size).flex_none()
}

/// His photograph in the light theme: the file's own colour.
static PORTRAIT_COLOR: LazyLock<Arc<Image>> = LazyLock::new(|| {
    png(include_bytes!(
        "../assets/about/developer_portrait_color.png"
    ))
});

/// His photograph in the dark theme: the same frame in grey, so the page does not put a warm face on
/// a near-black card.
static PORTRAIT_GRAY: LazyLock<Arc<Image>> = LazyLock::new(|| {
    png(include_bytes!(
        "../assets/about/developer_portrait_gray.png"
    ))
});

/// His photograph on the About page. Both files are the same frame of the same photograph
/// (`assets/about/developer_portrait_color.png` and `..._gray.png`): its black background is gone
/// (only that background's alpha was cleared, the black shirt the hood encloses is still there), and
/// the last band of the left, right and bottom edges is dissolved, so the hood and the shoulder melt
/// into the card behind them instead of ending on a hard line. The pixels are the photograph's; only
/// alpha was ramped, so nothing is cut, filtered or tinted. The light theme gets the colour, the dark
/// one the grey.
///
/// The file is drawn into the box it is given (528x628, the 264x314 it is drawn at, twice): `Img`
/// in this version of gpui has no fit mode, and a picture of another shape would be stretched.
pub(crate) fn author_portrait(width: gpui::Pixels, height: gpui::Pixels) -> impl IntoElement {
    let portrait = if theme::is_dark() {
        PORTRAIT_GRAY.clone()
    } else {
        PORTRAIT_COLOR.clone()
    };
    img(portrait).w(width).h(height).flex_none()
}

/// About page mark, shown next to the app name and version. 62 px: the drawing sits within its
/// canvas with more room around it since it was centered for the taskbar (#1012), and at 56 px it
/// looked smaller than before; 62 gives it the area it had (its box 88×73 of 96 against 93×84).
pub(crate) fn about_mark() -> AnyElement {
    about_mark_at(crate::theme::scaled_px(62.))
}

/// [`about_mark`] at `size`, for the card that holds the app's identity on the About page, where
/// the mark is the largest thing on the page.
pub(crate) fn about_mark_at(size: gpui::Pixels) -> AnyElement {
    img(LARGE[ix(shown())].clone())
        .size(size)
        .flex_none()
        .into_any_element()
}

/// The colour a window's icon is drawn in: the one chosen, or automatic, which here follows
/// **Windows** rather than Atheer's theme, because the taskbar and Alt+Tab are drawn in Windows'
/// mode (see `crate::icon`).
pub(crate) fn window_shown() -> &'static str {
    match crate::prefs::icon_color() {
        0 if crate::platform::sys::system_dark() => "black",
        0 => "blue",
        choice => COLORS[(choice as usize - 1).min(COLORS.len() - 1)],
    }
}

/// The mark in the colour a window shows, as the bytes of its 256 px picture: Windows draws a
/// window's icon at whatever size it needs.
pub(crate) fn window_mark() -> &'static [u8] {
    FILES[ix(window_shown())].3
}

/// The mark on Settings › About's big card: the one the interface shows, except for the automatic
/// dark-theme choice. That one (`black`) is a dark grey mark, and on the card's dark paper it all
/// but disappears; the blue mark — the icon the program is known by — is drawn in its place, and
/// every colour the person picks for themselves is drawn as picked.
pub(crate) fn about_card_mark(size: gpui::Pixels) -> AnyElement {
    match shown() {
        "black" => mark_in("blue", size),
        picked => mark_in(picked, size),
    }
}

/// A picture a page draws, in the four shapes the interface can need it: the app's own
/// right-to-left layout and the left-to-right one, each in the dark theme and the light one.
pub(crate) struct Supplied {
    /// The right-to-left drawing: the dark theme's picture, then the light one's.
    pub(crate) rtl: (&'static [u8], &'static [u8]),
    /// The left-to-right drawing: the dark theme's picture, then the light one's.
    pub(crate) ltr: (&'static [u8], &'static [u8]),
}

/// A picture Ahmed supplies for a page, kept in `assets/brand/`: the file keeps its name, a new
/// picture of the same name replaces it without a line changing, and a page whose picture has not
/// come yet draws nothing where it would go - no box, no broken picture, the words alone as they
/// are. `None` is a page waiting for its picture.
///
/// A picture comes in the four shapes the interface can need it: the app's own right-to-left
/// layout and the left-to-right one (a name signed in Arabic, a window drawn with its sidebar
/// where that layout puts it), each in the dark theme and the light one.
///
/// The About page's foot is one line of words now (his name, the copyright, the licence and the
/// way to the texts), so nothing draws this one: it stays with the assets, ready for the page that
/// asks for a signature again.
#[allow(dead_code)]
pub(crate) const SIGNATURE: Option<&'static Supplied> = Some(&Supplied {
    rtl: (
        include_bytes!("../assets/brand/signature.png"),
        include_bytes!("../assets/brand/signature-light.png"),
    ),
    ltr: (
        include_bytes!("../assets/brand/signature-ltr.png"),
        include_bytes!("../assets/brand/signature-ltr-light.png"),
    ),
});

/// The picture at the top of the corner notice after an update ("Updated to 0.17.11 - See what
/// changed"): a drawing of the program in its own colours, [`SIGNATURE`]'s rule for the two
/// themes.
pub(crate) const NOTICE_PICTURE: Option<&'static Supplied> = Some(&Supplied {
    rtl: (
        include_bytes!("../assets/brand/notice.png"),
        include_bytes!("../assets/brand/notice-light.png"),
    ),
    ltr: (
        include_bytes!("../assets/brand/notice-ltr.png"),
        include_bytes!("../assets/brand/notice-ltr-light.png"),
    ),
});

/// The signature's width over its height, and the notice picture's. The two are drawn at these
/// shapes, so a picture is asked for at one rather than stretched into it.
#[allow(dead_code)]
pub(crate) const SIGNATURE_ASPECT: f32 = 5.;
pub(crate) const NOTICE_ASPECT: f32 = 2.;

/// [`SIGNATURE`] at `height`, as wide as its own shape makes it: `None` when it has not been
/// supplied, so the caller draws its words as the whole of the line.
#[allow(dead_code)]
pub(crate) fn supplied(
    picture: Option<&'static Supplied>,
    aspect: f32,
    height: gpui::Pixels,
) -> Option<AnyElement> {
    Some(
        img(png(supplied_bytes(picture)?))
            .h(height)
            .w(height * aspect)
            .flex_none()
            .into_any_element(),
    )
}

/// The picture for this layout and this theme: the layout's half of the pair, then the dark or
/// the light one of those two.
fn supplied_bytes(picture: Option<&'static Supplied>) -> Option<&'static [u8]> {
    let picture = picture?;
    let (dark, light) = if arke_ui::direction::is_rtl() {
        picture.rtl
    } else {
        picture.ltr
    };
    Some(if theme::is_dark() { dark } else { light })
}

/// [`supplied`] across the width it is given rather than at a height: the notice's picture, which
/// stands at the top of the card it is in. It is drawn at the shape it was drawn for, so nothing
/// in it is cut or letterboxed.
pub(crate) fn supplied_wide(
    picture: Option<&'static Supplied>,
    aspect: f32,
    radius: gpui::Pixels,
) -> Option<AnyElement> {
    Some(
        img(png(supplied_bytes(picture)?))
            .w_full()
            .aspect_ratio(aspect)
            .rounded(radius)
            .flex_none()
            .into_any_element(),
    )
}

/// The mark for one of the settings page's choices, as its 96 px picture, whether or not it is the
/// one shown.
pub(crate) fn mark_in(name: &str, size: gpui::Pixels) -> AnyElement {
    img(LARGE[ix(name)].clone())
        .size(size)
        .flex_none()
        .into_any_element()
}
