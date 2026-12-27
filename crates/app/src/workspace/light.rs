// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The light the window is lit by: a soft pool that follows the pointer, and the edge of the
//! window catching it.
//!
//! A screen has no depth, and a file manager is a flat sheet of rows: everything on it sits at
//! the same distance, so the eye reads it as a picture of a window rather than a window. One
//! light source is enough to change that. The pool is drawn where the pointer is, the top edge
//! of the frame brightens toward it, and the paper, the rows and the controls under it all take
//! the same light: they read as one surface, close to the glass, lit from the side the hand is
//! on.
//!
//! It costs nothing to keep: the pool is one sprite made once per accent color (a few hundred
//! kilobytes, drawn as a single image), not a gradient computed per pixel per frame, and the
//! layer asks for a frame only while the pointer moves. A still pointer leaves the window as
//! quiet as it was, and with animations off (`arke_ui::motion`) nothing is drawn at all.
//!
//! It is drawn over the window rather than under the rows: a light that only lit the paper would
//! stop at the text, and the text is most of what the eye sees.

use std::cell::RefCell;
use std::sync::Arc;

use gpui::{
    AnyElement, App, Bounds, Corners, DispatchPhase, MouseMoveEvent, Pixels, RenderImage, Rgba,
    Window, canvas, fill, linear_color_stop, linear_gradient, point, prelude::*, px, size,
};

use crate::theme;

/// Side of the pool's sprite in texels. It is drawn larger than this ([`POOL`]), so the sprite is
/// only ever stretched: a soft falloff has nothing to lose, and one image beats a stack of quads
/// with visible steps between them.
const SIDE: u32 = 512;
/// How wide the pool is drawn, across, in the interface's pixels.
const POOL: f32 = 820.;
/// How bright the pool is at its middle: enough to see the light move over a row, not enough to
/// read as a stain on it. The dark theme's paper is nearly black, so it takes more.
const BRIGHT_DARK: f32 = 0.22;
const BRIGHT_LIGHT: f32 = 0.16;
/// The edge of the window catching the light: its height, and how bright it gets.
const RIM: f32 = 1.5;
const RIM_ALPHA: f32 = 0.22;

thread_local! {
    /// The pool's sprite, and the colors it was made for, so a theme or accent change makes a new
    /// one (as the frame's grain does, `grain.rs`).
    static SPRITE: RefCell<Option<(u64, Arc<RenderImage>)>> = const { RefCell::new(None) };
}

/// The light over the window; `None` with animations off, where it is never built.
pub(super) fn layer() -> Option<AnyElement> {
    if !crate::motion::enabled() {
        return None;
    }
    Some(
        canvas(
            |_, _, _| (),
            |bounds, (), window, cx| paint(bounds, window, cx),
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .into_any_element(),
    )
}

/// Draws the pool at the pointer and the lit edge above it, and asks for a frame for each move of
/// the pointer.
fn paint(bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    // The pool sits at the pointer, so it is a move that changes it: a frame for each one, and
    // none while the pointer is still, which is the rule the whole window keeps. Registered
    // before anything else, so a pointer coming back into the window brings the light with it,
    // and only for a pointer over the window: a move anywhere else redraws nothing.
    let inside = bounds;
    window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, _| {
        if phase == DispatchPhase::Bubble && inside.contains(&window.mouse_position()) {
            window.refresh();
        }
    });
    let at = window.mouse_position();
    // Off the window (another screen, the desktop): nothing to light.
    if !inside.contains(&at) {
        return;
    }
    let accent = theme::signal();
    if let Some(sprite) = sprite(accent, cx) {
        let half = POOL / 2.;
        let pool = Bounds::new(
            point(at.x - px(half), at.y - px(half)),
            size(px(POOL), px(POOL)),
        );
        if window
            .paint_image(pool, pool, Corners::default(), sprite, 0, false)
            .is_err()
        {
            log::debug!("the pointer's light was not drawn");
        }
    }
    rim(inside, at.x, accent, window);
}

/// The window's top edge, bright where the pointer is and fading both ways from it.
fn rim(bounds: Bounds<Pixels>, at: Pixels, accent: Rgba, window: &mut Window) {
    let top = bounds.top();
    let bottom = top + px(RIM);
    let clear = linear_color_stop(accent.opacity(0.), 0.);
    let lit = linear_color_stop(accent.opacity(RIM_ALPHA), 1.);
    let lit_from = linear_color_stop(accent.opacity(RIM_ALPHA), 0.);
    let clear_to = linear_color_stop(accent.opacity(0.), 1.);
    if at > bounds.left() {
        let left = Bounds::from_corners(point(bounds.left(), top), point(at, bottom));
        window.paint_quad(fill(left, linear_gradient(90., clear, lit)));
    }
    if at < bounds.right() {
        let right = Bounds::from_corners(point(at, top), point(bounds.right(), bottom));
        window.paint_quad(fill(right, linear_gradient(90., lit_from, clear_to)));
    }
}

/// The pool's sprite for `accent`, made now if the last one was for another color.
fn sprite(accent: Rgba, cx: &mut App) -> Option<Arc<RenderImage>> {
    let key = u64::from(pack(accent)) | (u64::from(theme::is_dark()) << 32);
    SPRITE.with_borrow_mut(|cache| {
        if let Some((made_for, sprite)) = cache.as_ref()
            && *made_for == key
        {
            return Some(Arc::clone(sprite));
        }
        let made = Arc::new(make(accent, theme::is_dark())?);
        if let Some((_, old)) = cache.replace((key, Arc::clone(&made))) {
            cx.defer(move |cx| cx.drop_image(old, None));
        }
        Some(made)
    })
}

/// A hash of the pixel's place (lowbias32): white noise without a pattern the eye could find,
/// the same every time a sprite is made.
const fn noise(x: u32, y: u32) -> u32 {
    let mut h = x.wrapping_mul(0x9e37_79b9) ^ y.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb_352d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846c_a68b);
    h ^= h >> 16;
    h
}

/// `color` as four bytes, for telling sprites apart.
fn pack(color: Rgba) -> u32 {
    u32::from_be_bytes([
        channel(color.r),
        channel(color.g),
        channel(color.b),
        channel(color.a),
    ])
}

fn channel(v: f32) -> u8 {
    (v.clamp(0., 1.) * 255.).round() as u8
}

/// The pool: a soft falloff from a bright middle, with a fainter ring inside it where the light
/// bends, in white at the middle and in the accent color toward the edge. BGRA, unpremultiplied,
/// as GPUI draws images.
fn make(accent: Rgba, dark: bool) -> Option<RenderImage> {
    let brightness = if dark { BRIGHT_DARK } else { BRIGHT_LIGHT };
    let middle = (SIDE as f32 - 1.) / 2.;
    let mut bytes = Vec::with_capacity((SIDE * SIDE * 4) as usize);
    for y in 0..SIDE {
        for x in 0..SIDE {
            let dx = (x as f32 - middle) / middle;
            let dy = (y as f32 - middle) / middle;
            let d = (dx * dx + dy * dy).sqrt();
            // A broad falloff, a faint ring where the light bends at the edge of the pool, and a
            // small core: each one a shape the eye reads as light rather than as a disc.
            let pool = (1. - d).max(0.).powf(2.2);
            let ring = (-((d - 0.72) / 0.07).powi(2)).exp();
            let core = (-(d * d) / 0.03).exp();
            // The sheet the light falls on has a grain, and a light with a grain in it reads as
            // light on a surface rather than as a painted circle (`grain.rs` keeps the frame's own
            // the same way).
            let speck = 0.88 + 0.12 * (noise(x, y) & 7) as f32 / 7.;
            let alpha =
                ((pool * 0.95 + ring * 0.12 + core * 0.25) * brightness * speck).clamp(0., 1.);
            // White at the middle, the accent's own color toward the edge. The light theme's paper
            // is nearly white, where white light would show nothing: there the pool is the accent
            // color through and through, so it still reads as light falling on the sheet.
            let tinted = if dark { 0. } else { 0.55 };
            let t = (tinted + (1. - tinted) * d / 0.85).clamp(0., 1.);
            let mix = |c: f32| (1. - t) + c * t;
            bytes.push(channel(mix(accent.b)));
            bytes.push(channel(mix(accent.g)));
            bytes.push(channel(mix(accent.r)));
            bytes.push(channel(alpha));
        }
    }
    let buffer = image::RgbaImage::from_raw(SIDE, SIDE, bytes)?;
    Some(RenderImage::new(vec![image::Frame::new(buffer)]))
}
