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

static SMALL: LazyLock<Arc<Image>> =
    LazyLock::new(|| png(include_bytes!("../assets/brand/atheer-32.png")));
static LARGE: LazyLock<Arc<Image>> =
    LazyLock::new(|| png(include_bytes!("../assets/brand/atheer-96.png")));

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
        .child(img(SMALL.clone()).size(theme::icon()))
}

/// The mark in a drawn Arke window, `size` wide (the welcome page's pictures).
pub(crate) fn drawn_mark(size: gpui::Pixels) -> impl IntoElement {
    img(LARGE.clone()).size(size).flex_none()
}

static AUTHOR: LazyLock<Arc<Image>> =
    LazyLock::new(|| jpeg(include_bytes!("../assets/brand/atheer-author.jpg")));

fn jpeg(bytes: &'static [u8]) -> Arc<Image> {
    Arc::new(Image::from_bytes(ImageFormat::Jpeg, bytes.to_vec()))
}

/// The author's picture on the About page, square: `size` on each side, rounded by the caller.
pub(crate) fn author_photo(size: gpui::Pixels) -> impl IntoElement {
    img(AUTHOR.clone()).size(size).flex_none()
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
    img(LARGE.clone()).size(size).flex_none().into_any_element()
}
