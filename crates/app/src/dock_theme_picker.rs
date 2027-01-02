// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The dock's own theme picker: a right click on the bar opens this list above it, and a click on
//! a name gives the dock that theme and nothing else. The window's theme is the Appearance page's,
//! and this list never touches it — one theme concept, two surfaces, each chosen where it is seen.

use atheer_ui::theme;
use gpui::{
    App, AppContext, Bounds, Context, IntoElement, ParentElement, Point, Render, Styled, Window,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, div, prelude::*, px, size,
};
use rust_i18n::t;

use crate::settings::{DockTheme, SettingsStore};

/// The list's width, the height of one row, and the room around them.
const WIDTH: f32 = 230.0;
const ROW: f32 = 34.0;
const PAD: f32 = 8.0;
/// The gap between the dock's bar and the list.
const GAP: f32 = 10.0;

/// The themes the dock can be given, in the order the list shows them.
fn choices() -> [(DockTheme, String); 5] {
    [
        (DockTheme::Follow, t!("settings.themes_system").to_string()),
        (DockTheme::Dark, t!("settings.themes_dark").to_string()),
        (DockTheme::Light, t!("settings.themes_light").to_string()),
        (DockTheme::Clear, t!("settings.themes_clear").to_string()),
        (DockTheme::None, t!("settings.themes_none").to_string()),
    ]
}

/// The one list that is open, if any: a second right click closes the first.
#[derive(Default)]
struct Open(Option<gpui::WindowHandle<Picker>>);

impl gpui::Global for Open {}

/// Closes the list, if it is up.
pub(crate) fn close(cx: &mut App) {
    let Some(handle) = cx.default_global::<Open>().0.take() else {
        return;
    };
    let _ = handle.update(cx, |_, window, _| window.remove_window());
}

/// Opens the list over the dock's bar, or closes it when it is already up. `bar` is the bar's own
/// rectangle, handed in by the dock that was clicked: asking its window for it from inside its own
/// click finds nothing (`dock::Dock::bar_rect` says why).
pub(crate) fn open(cx: &mut App, bar: Bounds<gpui::Pixels>) {
    if cx.default_global::<Open>().0.is_some() {
        close(cx);
        return;
    }
    let height = PAD * 2.0 + ROW * 5.0 + 4.0 * 2.0;
    let bounds = Bounds::new(
        Point::new(
            bar.origin.x + bar.size.width / 2.0 - px(WIDTH / 2.0),
            bar.origin.y - px(height + GAP),
        ),
        size(px(WIDTH), px(height)),
    );
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        // Clicked, not typed into, so it takes no keyboard: the dock's own rule.
        focus: false,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    match cx.open_window(options, |window, cx| {
        // The list is a window of the app, so it wears the app's theme: without this it kept the
        // palette the process started with, which in a dock-only run is the built-in light one.
        crate::workspace::apply_theme(window, cx);
        cx.new(Picker::new)
    }) {
        Ok(handle) => cx.set_global(Open(Some(handle))),
        Err(err) => log::error!("the dock's theme list could not be opened: {err:#}"),
    }
}

struct Picker;

impl Picker {
    fn new(cx: &mut Context<Self>) -> Self {
        Self
    }
}

impl Render for Picker {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = SettingsStore::global(cx).read(cx).settings.dock_theme;
        let mut list = div().flex().flex_col().gap(px(2.0)).w_full();
        for (index, (dock, name)) in choices().into_iter().enumerate() {
            let chosen = dock == now;
            list = list.child(
                div()
                    .id(("dock-theme", index))
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(ROW))
                    .px(px(12.0))
                    .rounded(px(8.0))
                    .when(chosen, |row| row.bg(theme::at_opacity(theme::text(), 10)))
                    .hover(|row| row.bg(theme::at_opacity(theme::text(), 8)))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        SettingsStore::global(cx)
                            .update(cx, |store, cx| store.update(|s| s.dock_theme = dock, cx));
                        close(cx);
                    }))
                    .child(
                        div()
                            .text_size(theme::fs_12())
                            .text_color(theme::text())
                            .child(name),
                    ),
            );
        }
        div()
            .flex()
            .flex_col()
            .w_full()
            .h_full()
            .p(px(PAD))
            .rounded(theme::r_glass())
            .bg(theme::paper())
            .border_1()
            .border_color(theme::glass_edge_low())
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left(px(12.0))
                    .right(px(12.0))
                    .h(px(1.0))
                    .bg(theme::glass_edge()),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .rounded(px(14.0))
                    .bg(theme::glass_well())
                    .p(px(4.0))
                    .child(list),
            )
    }
}
