// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The picker's window: the title the caller gave, the folder it shows with its breadcrumb, the
//! rows, and the two buttons — drawn with the app's own [`Dialog`], so it is the same veil, panel,
//! type and buttons as every other dialog in Atheer, and Arabic runs right to left with them.
//!
//! **Not finished on purpose.** What is here is what can be written without a folder listing: the
//! title, the breadcrumb, the rows and the buttons. Missing, in this order:
//!
//! 1. **The listing**: the picker's own `DirService` (the pattern is `explorer/tree.rs`: one
//!    service per folder, `navigate()` for a generation, its events through a channel into the
//!    host's `Context`), so opening a folder shows its rows. Until then a click on a folder has
//!    nothing to open.
//! 2. **The name box** (files mode): the app's `text_input` field, with the typed name going
//!    through [`super::state::PickState::choose_typed`].
//! 3. **The keyboard**: arrows through `move_cursor`, Enter through `enter`, Backspace through
//!    `up`, Esc through `cancel`, bound in the picker's own key context.
//!
//! The state already carries all three (see `state.rs`), so this file is the last mile, not a
//! redesign.

use gpui::{
    AnyElement, ClickEvent, Context, IntoElement, ParentElement, SharedString, Styled, div, px,
};
use rust_i18n::t;

use crate::components::{Button, Dialog, DialogButtons, DialogWidth};
use crate::theme;

use super::PickHost;

/// The picker over the window.
pub(crate) fn render(host: &mut PickHost, cx: &mut Context<PickHost>) -> AnyElement {
    let Some(state) = host.state() else {
        return div().into_any_element();
    };
    let title: SharedString = state.title().to_owned().into();
    let folder: SharedString = match state.dir() {
        Some(dir) => dir.to_string_lossy().into_owned().into(),
        None => t!("pick.loading").into_owned().into(),
    };
    let folders = state.folders();
    let cursor = state.cursor();

    let crumb: Vec<AnyElement> = state
        .breadcrumb()
        .into_iter()
        .map(|(name, _path)| {
            div()
                .text_color(theme::text_muted())
                .child(SharedString::from(name.to_string()))
                .into_any_element()
        })
        .collect();

    let rows: Vec<AnyElement> = state
        .rows()
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let name: SharedString = row.name.to_string().into();
            let under_cursor = index == cursor;
            let offered = row.offered;
            div()
                .id(SharedString::from(format!("pick-row-{index}")))
                .flex()
                .items_center()
                .gap(theme::s_6())
                .px(theme::s_4())
                .py(theme::s_4())
                .rounded(theme::r_8())
                .when(under_cursor, |d| d.bg(theme::overlay()))
                .text_color(if offered {
                    theme::text()
                } else {
                    theme::text_subtle()
                })
                .child(div().w(px(14.)).child(if row.is_dir { "▸" } else { "" }))
                .child(div().flex_1().min_w_0().child(name))
                .into_any_element()
        })
        .collect();

    let here = host.state().and_then(|state| state.choose_here());

    let cancel = Button::new("pick-cancel", t!("confirm.cancel").into_owned())
        .on_click(cx.listener(|host, _: &ClickEvent, _, cx| host.cancel(cx)));
    let ok_label = if folders {
        t!("pick.choose_folder").into_owned()
    } else {
        t!("pick.open").into_owned()
    };
    let ok = Button::new("pick-open", ok_label).on_click(cx.listener(
        move |host, _: &ClickEvent, _, cx| {
            if let Some(path) = here.clone() {
                host.finish(path, cx);
            }
        },
    ));

    Dialog::new("pick-dialog", title)
        .width(DialogWidth::Form)
        .message(folder)
        .focus_scope(host.focus())
        .on_dismiss(cx.listener(|host, _: &gpui::MouseDownEvent, _, cx| host.cancel(cx)))
        .child(
            div()
                .flex()
                .items_center()
                .gap(theme::s_4())
                .children(crumb),
        )
        .child(
            div()
                .id("pick-list")
                .flex()
                .flex_col()
                .gap(px(2.))
                .max_h(px(340.))
                .overflow_y_scroll()
                .children(rows),
        )
        .child(
            theme::type_caption(div()).child(match host.state().and_then(|s| s.error()) {
                Some(error) => SharedString::from(error.to_owned()),
                None => SharedString::from(""),
            }),
        )
        .buttons(DialogButtons::new(cancel, ok))
        .into_any_element()
}
