// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The dock's hover preview, in a window of its own. The dock's window is the bar and its margin
//! and nothing else: the material behind the bar is applied to the whole window, so a window tall
//! enough to hold a preview would blur a band of the screen above the dock that has nothing in it.
//! The preview is drawn here instead, over its own small window, and the bar's window stays the
//! bar's height whatever is showing.

use std::sync::Arc;
use std::time::Duration;

use atheer_platform::dock::layout;
use atheer_ui::theme;
use gpui::{
    AnimationExt as _, AnyElement, App, AppContext, Bounds, Context, IntoElement, ParentElement,
    Point, Render, RenderImage, Styled, Window, WindowBackgroundAppearance, WindowBounds,
    WindowKind, WindowOptions, div, img, prelude::*, px, size,
};

/// How long the preview takes to come in, and how far it rises while it does, design px.
const PREVIEW_IN: Duration = Duration::from_millis(120);
const PREVIEW_RISE: f32 = 8.0;
/// The line under the picture that carries the window's name, design px.
const CAPTION: f32 = 22.0;

/// The one preview that is open, if any.
#[derive(Default)]
struct Open(Option<gpui::WindowHandle<Card>>);

impl gpui::Global for Open {}

/// What the preview shows: the window's picture (or the program's icon until it comes), the name
/// under it, and the row it is for — the row keys the animation, so moving to another icon brings
/// a new preview in rather than sliding the old one across.
struct Card {
    row: usize,
    shot: Option<Arc<RenderImage>>,
    icon: Option<Arc<RenderImage>>,
    caption: String,
    w: f32,
    h: f32,
}

impl Render for Card {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let w = self.w;
        let h = self.h;
        let picture: AnyElement = match (&self.shot, &self.icon) {
            (Some(shot), _) => img(shot.clone())
                .max_w(px(w))
                .max_h(px(h - CAPTION))
                .into_any_element(),
            // a window that would not draw for us, or has not drawn yet: the program's own icon,
            // by design
            (None, Some(icon)) => img(icon.clone()).size(px(44.0)).into_any_element(),
            (None, None) => div()
                .size(px(44.0))
                .rounded(px(10.0))
                .bg(theme::tray())
                .into_any_element(),
        };
        div()
            .size_full()
            .rounded(px(10.0))
            .bg(theme::overlay())
            .border_1()
            .border_color(theme::line())
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(picture),
            )
            .child(
                div()
                    .flex_none()
                    .px(px(8.0))
                    .py(px(3.0))
                    .text_size(theme::fs_11())
                    .text_color(theme::text())
                    .child(self.caption.clone()),
            )
            .with_animation(
                ("dock-preview", self.row),
                gpui::Animation::new(PREVIEW_IN).with_easing(crate::motion::ease_out),
                move |d, t| d.opacity(t).top(px((1.0 - t) * PREVIEW_RISE)),
            )
    }
}

/// Closes the preview, if one is up.
pub(crate) fn close(cx: &mut App) {
    let Some(handle) = cx.default_global::<Open>().0.take() else {
        return;
    };
    let _ = handle.update(cx, |_, window, _| window.remove_window());
}

/// Puts the preview for `row` up at `at` (device px on the screen), or moves the one that is up to
/// a new row. `at` is the box `preview::popup_at` worked out; the window is that box and nothing
/// more, so nothing outside it is drawn and nothing outside it is covered.
pub(crate) fn show(
    cx: &mut App,
    at: layout::Rect,
    scale: f32,
    row: usize,
    shot: Option<Arc<RenderImage>>,
    icon: Option<Arc<RenderImage>>,
    caption: String,
) {
    let scale = if scale > 0.0 { scale } else { 1.0 };
    let w = at.width() as f32 / scale;
    let h = at.height() as f32 / scale;
    // The same row, still open: the picture may have arrived since it went up, and the caption may
    // have changed with the window; the window itself stays where it is.
    if let Some(handle) = cx.default_global::<Open>().0.take() {
        let mut same = false;
        let _ = handle.update(cx, |card, _window, cx| {
            if card.row == row {
                card.shot = shot.clone();
                card.icon = icon.clone();
                card.caption = caption.clone();
                cx.notify();
                same = true;
            }
        });
        if same {
            cx.set_global(Open(Some(handle)));
            return;
        }
        // Another row: the preview comes in again rather than sliding across.
        let _ = handle.update(cx, |_, window, _| window.remove_window());
    }
    let bounds = Bounds::new(
        Point::new(px(at.left as f32 / scale), px(at.top as f32 / scale)),
        size(px(w), px(h)),
    );
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        // Watched, never typed into or clicked: the dock's own rule for its small windows.
        focus: false,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    match cx.open_window(options, |_, cx| {
        cx.new(|_| Card {
            row,
            shot,
            icon,
            caption,
            w,
            h,
        })
    }) {
        Ok(handle) => cx.set_global(Open(Some(handle))),
        Err(err) => log::error!("the dock's preview could not be opened: {err:#}"),
    }
}
