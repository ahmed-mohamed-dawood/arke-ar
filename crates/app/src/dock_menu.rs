// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The dock's menu for one app: a right click on an icon opens this list over it, and a click on a
//! row does what the row says to that app's windows — the taskbar's own list, in the dock's own
//! drawing. The bar's theme list is a different list (`dock_theme_picker`), opened by a right click
//! on the bar itself.

use atheer_ui::theme;
use gpui::{
    App, AppContext, Context, IntoElement, ParentElement, Render, Styled, Window,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, div, prelude::*, px,
};
use rust_i18n::t;

use crate::dock::MenuChoice;

/// The list's width, the height of one row, the room around them, and the gap to the icon.
pub(crate) const WIDTH: f32 = 190.0;
const ROW: f32 = 32.0;
const PAD: f32 = 6.0;
const GAP: f32 = 8.0;

/// How tall a list of `rows` rows is, design px: what the list asks the window for.
pub(crate) fn height(rows: usize) -> f32 {
    PAD * 2.0 + ROW * rows.max(1) as f32
}

/// The gap between the icon and the list.
pub(crate) const fn gap() -> f32 {
    GAP
}

/// What a row says.
fn label(choice: MenuChoice) -> String {
    match choice {
        MenuChoice::Open => t!("dock.open_window").to_string(),
        MenuChoice::Hide => t!("dock.hide_window").to_string(),
        MenuChoice::Close => t!("dock.close_window").to_string(),
    }
}

/// The one list that is open, if any: a second right click closes the first.
#[derive(Default)]
struct Open(Option<gpui::WindowHandle<Menu>>);

impl gpui::Global for Open {}

/// Closes the list, if it is up.
pub(crate) fn close(cx: &mut App) {
    let Some(handle) = cx.default_global::<Open>().0.take() else {
        return;
    };
    let _ = handle.update(cx, |_, window, _| window.remove_window());
}

/// Opens the list for the app at `ix` over its icon, or closes the one that is up.
pub(crate) fn open(ix: usize, cx: &mut App) {
    close(cx);
    let Some((bounds, choices)) = crate::dock::menu_at(ix, cx) else {
        return;
    };
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        // Clicked, not typed into: the dock's own rule.
        focus: false,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    match cx.open_window(options, |_, cx| cx.new(|_| Menu { ix, choices })) {
        Ok(handle) => cx.set_global(Open(Some(handle))),
        Err(err) => log::error!("the dock's app list could not be opened: {err:#}"),
    }
}

struct Menu {
    /// The app this list was opened for.
    ix: usize,
    choices: Vec<MenuChoice>,
}

impl Render for Menu {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ix = self.ix;
        let mut list = div().flex().flex_col().gap(px(2.0)).w_full();
        for choice in self.choices.clone() {
            list = list.child(
                div()
                    .id(("dock-menu", choice as usize))
                    .flex()
                    .items_center()
                    .h(px(ROW))
                    .px(px(10.0))
                    .rounded(px(8.0))
                    .hover(|row| row.bg(theme::at_opacity(theme::text(), 8)))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        close(cx);
                        crate::dock::menu_chose(ix, choice, cx);
                    }))
                    .child(
                        div()
                            .text_size(theme::fs_12())
                            .text_color(theme::text())
                            .child(label(choice)),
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
