// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Hams drawn: the six states the guide uses, in his palette and in the hidden one.
//!
//! The drawings are the vectors in `assets/hams`, the same character as every other state of
//! his. They are drawn at exactly the pixels they take, the way file icons are
//! ([`crate::file_icons`]): GPUI's own SVG images are drawn bigger and shrunk, and a 48 px
//! character loses its edges that way. Drawing one costs a fraction of a millisecond and is done
//! once per state and size, so a state that is shown again is a cached picture.
//!
//! Nothing here asks for a frame: a picture is read when it is first drawn, and a state that
//! does not change is not drawn again.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{
    AnyElement, App, Global, Pixels, RenderImage, SvgRenderer, SvgSize, Window, img, prelude::*,
    size,
};

/// The state of the character: what he is doing with his face and his body.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Look {
    /// Standing.
    Idle,
    /// On his way to the right.
    Right,
    /// On his way to the left.
    Left,
    /// Looking up at the bubble beside him.
    Up,
    /// Telling the story.
    Happy,
    /// The hidden palette's face: narrow eyes and a crooked mouth.
    Sly,
}

/// Which palette he is drawn in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Palette {
    /// Hams as he always is: the pale body with the lilac rim.
    Light,
    /// The hidden one: dark purple with red horns.
    Shadow,
}

impl Palette {
    /// The palette `hidden` asks for.
    pub(crate) const fn of(hidden: bool) -> Self {
        if hidden { Self::Shadow } else { Self::Light }
    }
}

/// The drawing of `look` in `palette`.
const fn svg(look: Look, palette: Palette) -> &'static str {
    match (look, palette) {
        (Look::Idle, Palette::Light) => include_str!("../../assets/hams/idle.svg"),
        (Look::Right, Palette::Light) => include_str!("../../assets/hams/right.svg"),
        (Look::Left, Palette::Light) => include_str!("../../assets/hams/left.svg"),
        (Look::Up, Palette::Light) => include_str!("../../assets/hams/up.svg"),
        (Look::Happy, Palette::Light) => include_str!("../../assets/hams/happy.svg"),
        (Look::Sly, Palette::Light) => include_str!("../../assets/hams/sly.svg"),
        (Look::Idle, Palette::Shadow) => include_str!("../../assets/hams/idle-shadow.svg"),
        (Look::Right, Palette::Shadow) => include_str!("../../assets/hams/right-shadow.svg"),
        (Look::Left, Palette::Shadow) => include_str!("../../assets/hams/left-shadow.svg"),
        (Look::Up, Palette::Shadow) => include_str!("../../assets/hams/up-shadow.svg"),
        (Look::Happy, Palette::Shadow) => include_str!("../../assets/hams/happy-shadow.svg"),
        (Look::Sly, Palette::Shadow) => include_str!("../../assets/hams/sly-shadow.svg"),
    }
}

/// A state and the side in pixels it was drawn at.
type Key = (Look, Palette, i32);

#[derive(Default)]
struct Drawn(HashMap<Key, Arc<RenderImage>>);

impl Global for Drawn {}

/// How many drawings are kept: the guide uses six states in two palettes at a few sizes.
const KEPT: usize = 24;

/// Hams in `look`, `palette`, `side` wide.
pub(crate) fn picture(look: Look, palette: Palette, side: Pixels) -> AnyElement {
    img(move |window: &mut Window, cx: &mut App| {
        let px = (f32::from(side) * window.scale_factor()).round().max(1.) as i32;
        drawn((look, palette, px), window, cx).map(Ok)
    })
    .size(side)
    .flex_none()
    .into_any_element()
}

/// `key` drawn at its own side in device pixels.
fn render(key: Key, renderer: &SvgRenderer) -> Option<Arc<RenderImage>> {
    let (look, palette, px) = key;
    let side = gpui::DevicePixels(px);
    renderer
        .parse_svg(svg(look, palette).as_bytes())
        .and_then(|svg| renderer.render_parsed(&svg, SvgSize::ExactSize(size(side, side))))
        .inspect_err(|err| log::warn!("hams {look:?} {palette:?}: {err}"))
        .ok()
}

/// `key`, drawn once and kept.
fn drawn(key: Key, window: &mut Window, cx: &mut App) -> Option<Arc<RenderImage>> {
    if let Some(image) = cx.default_global::<Drawn>().0.get(&key) {
        return Some(Arc::clone(image));
    }
    let image = render(key, &cx.svg_renderer())?;
    let kept = &mut cx.default_global::<Drawn>().0;
    if kept.len() >= KEPT {
        let old = std::mem::take(kept);
        for (_, image) in old {
            // Also out of GPU memory; what is on screen is drawn again.
            cx.drop_image(image, Some(window));
        }
    }
    cx.default_global::<Drawn>().0.insert(key, Arc::clone(&image));
    Some(image)
}
