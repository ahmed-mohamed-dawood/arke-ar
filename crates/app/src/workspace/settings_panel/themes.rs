// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Settings › Themes: the thirty Atheer ships (`theme_catalog`), each drawn as itself — its own
//! background, its own surface, its own corner radius and its own icon squares — so the choice is
//! made by looking at a theme and not at a colour chip. A click picks one, and the line at the top
//! goes back to Atheer's own palette. What is picked is applied by `follow_settings`, the same way
//! an imported theme file is, so it is the interface's palette from the next frame on.

use atheer_core::theme_file::Theme;
use atheer_ui::theme;
use gpui::{AnyElement, Context, IntoElement, ParentElement, Rgba, Styled, div, prelude::*, px};
use rust_i18n::t;

use super::rows::{card_surface, set};
use super::{Page, SettingsPanel};
use crate::settings::Settings;
use crate::theme_catalog;

/// One card's width, and the height of the preview inside it, design px.
const CARD_W: f32 = 148.0;
const PREVIEW_H: f32 = 76.0;

/// The page: one card holding the line at the top and the grid of every theme.
pub(super) fn themes(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let chosen = p.s.theme_choice.clone();
    let mut grid = div().flex().flex_wrap().gap(theme::s_12()).w_full();
    for (ix, theme) in theme_catalog::all().iter().enumerate() {
        let id = theme.id.clone().unwrap_or_default();
        let picked = chosen.as_deref() == Some(id.as_str());
        grid = grid.child(one(ix, theme, picked, cx));
    }
    card_surface(vec![
        div()
            .flex()
            .flex_col()
            .gap(theme::s_12())
            .p(theme::s_16())
            .w_full()
            .child(header(chosen.is_some(), cx))
            .child(grid)
            .into_any_element(),
    ])
}

/// The line above the grid: what the page is, and the way back to Atheer's own palette.
fn header(reset: bool, cx: &mut Context<SettingsPanel>) -> AnyElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .w_full()
        .gap(theme::s_12())
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(theme::fs_14())
                        .text_color(theme::text())
                        .child(t!("settings.themes_title").to_string()),
                )
                .child(
                    div()
                        .text_size(theme::fs_12())
                        .text_color(theme::text_muted())
                        .child(t!("settings.themes_desc").to_string()),
                ),
        )
        .child(
            div()
                .id("themes-reset")
                .flex_none()
                .px(theme::s_12())
                .py(px(6.0))
                .rounded(px(8.0))
                .bg(theme::at_opacity(theme::text(), 8))
                .text_size(theme::fs_12())
                .text_color(if reset {
                    theme::text()
                } else {
                    theme::text_muted()
                })
                .when(reset, |button| {
                    button
                        .cursor_pointer()
                        .hover(|button| button.bg(theme::at_opacity(theme::text(), 14)))
                })
                .on_click(cx.listener(|_, _: &gpui::ClickEvent, _, cx| {
                    set(cx, &|st: &mut Settings| {
                        st.theme_file = None;
                        st.theme_choice = None;
                    });
                }))
                .child(t!("settings.themes_reset").to_string()),
        )
        .into_any_element()
}

/// One theme: its own picture of itself, and its name under it.
fn one(ix: usize, theme: &Theme, picked: bool, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let id = theme.id.clone().unwrap_or_default();
    div()
        .id(("theme-card", ix))
        .flex()
        .flex_col()
        .gap(px(6.0))
        .w(px(CARD_W))
        .cursor_pointer()
        .when(picked, |card| {
            card.rounded(px(10.0))
                .border_1()
                .border_color(theme::signal())
                .p(px(4.0))
        })
        .child(preview(theme))
        .child(
            div()
                .text_size(theme::fs_12())
                .text_color(if picked {
                    theme::signal()
                } else {
                    theme::text()
                })
                .child(theme_catalog::name_of(theme)),
        )
        .on_click(cx.listener(move |_, _: &gpui::ClickEvent, _, cx| {
            let id = id.clone();
            set(cx, &move |st: &mut Settings| {
                st.theme_file = None;
                st.theme_choice = Some(id.clone());
            });
        }))
        .into_any_element()
}

/// A theme's own colours, corners and icon squares: the background it would paint, the surface it
/// would raise, and three icons in the accent it would use, at the radius it asks for.
fn preview(theme: &Theme) -> AnyElement {
    let bg = colour(theme.colors.bg.as_deref(), theme::card());
    let surface = colour(theme.colors.surface.as_deref(), theme::card_raised());
    let accent = colour(theme.colors.accent.as_deref(), theme::signal());
    let window_radius = theme.shape.window_radius;
    let item_radius = theme.shape.item_radius;
    div()
        .w(px(CARD_W))
        .h(px(PREVIEW_H))
        .rounded(px(window_radius))
        .bg(bg)
        .overflow_hidden()
        .p(px(8.0))
        .flex()
        .flex_col()
        .justify_between()
        .child(
            div()
                .flex()
                .flex_row()
                .gap(px(6.0))
                .children((0..3).map(move |_| {
                    div()
                        .w(px(16.0))
                        .h(px(16.0))
                        .rounded(px(item_radius))
                        .bg(accent)
                })),
        )
        .child(div().h(px(12.0)).w_full().rounded(px(6.0)).bg(surface))
        .into_any_element()
}

/// A colour the theme names, or the page's own when the file's is not one.
fn colour(text: Option<&str>, fallback: Rgba) -> Rgba {
    text.and_then(atheer_ui::theme::hex_str).unwrap_or(fallback)
}
