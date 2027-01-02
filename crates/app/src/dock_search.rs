// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The dock's own search: the lens opens this list, which rises from the dock's bar and closes
//! again with Escape. Atheer's search window is not opened, no tab is made and nothing of the
//! workspace is touched, so a click on the lens costs the user nothing they were doing.
//!
//! The list is typed into, so this window does take the keyboard — the dock's own window never
//! does. Rows come from the same "this PC" index Atheer's search box uses
//! ([`GlobalSearch::search`]), so the two find the same items; when that index is off the lens
//! falls back to Atheer's search box, where it is turned on.

use std::path::PathBuf;

use atheer_core::index::IndexHit;
use atheer_core::index_query::BestBy;
use atheer_ui::text_input::{InputEvent, TextInput};
use atheer_ui::theme;
use gpui::{
    App, AppContext, Bounds, Context, Entity, Focusable, IntoElement, ParentElement, Point, Render,
    Styled, Task, Window, WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, div,
    prelude::*, px, size,
};

use rust_i18n::t;

use crate::global_search::GlobalSearch;

/// The rows the list shows at once.
const ROWS: usize = 8;
/// The list's width, the height of one row, and of the box the query is typed in.
const WIDTH: f32 = 460.0;
const ROW: f32 = 34.0;
const FIELD: f32 = 40.0;
// The words this page says are `t!` keys like every other page's: `dock_search.placeholder`,
// `dock_search.empty`, `dock_search.nothing`, `dock_search.off_note`, `dock_search.off_switch`.

/// The room around the list's own edges, and between the bar and the list.
const PAD: f32 = 8.0;
const GAP: f32 = 10.0;

/// The one list that is open, if any: a second click on the lens closes the first.
#[derive(Default)]
struct Open(Option<gpui::WindowHandle<DockSearch>>);

impl gpui::Global for Open {}

/// Whether the list is up. UI thread.
#[must_use]
pub(crate) fn is_open(cx: &mut App) -> bool {
    cx.default_global::<Open>().0.is_some()
}

/// Closes the list, if it is open: a second click on the lens, or the dock going away.
pub(crate) fn close(cx: &mut App) {
    let Some(handle) = cx.default_global::<Open>().0.take() else {
        return;
    };
    let _ = handle.update(cx, |_, window, _| window.remove_window());
}

/// Opens the list over the dock's bar, or closes it when it is already up. The list opens even
/// with the "this PC" index off: an empty list says why it is empty and offers the switch, and no
/// dead end here hands the user to Atheer's own window.
pub(crate) fn open(cx: &mut App, bar: Bounds<gpui::Pixels>) {
    if is_open(cx) {
        close(cx);
        return;
    }
    let height = PAD * 2.0 + FIELD + 4.0 + ROWS as f32 * ROW + (ROWS as f32 - 1.0) * 2.0;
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
        // Typed into: this one takes the keyboard, unlike the dock's own window.
        focus: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    match cx.open_window(options, |window, cx| {
        cx.new(|cx| DockSearch::new(window, cx))
    }) {
        Ok(handle) => cx.set_global(Open(Some(handle))),
        Err(err) => log::error!("the dock's search could not be opened: {err:#}"),
    }
}

pub(crate) struct DockSearch {
    input: Entity<TextInput>,
    /// The names that matched, as the index ranked them.
    hits: Vec<IndexHit>,
    /// The row Enter opens: the one under the pointer, or the first.
    chosen: usize,
    /// The query in flight; dropping it stops a query the next key made pointless.
    asked: Option<Task<()>>,
    /// The index is off: the list says so, and offers the switch, instead of looking broken.
    off: bool,
}

impl DockSearch {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // The page is a window of the app, so it wears the app's theme. Until this call it wore
        // whatever palette the process happened to start with, which in a dock-only run is the
        // built-in light one: the pages came out light while the file window was dark.
        crate::workspace::apply_theme(window, cx);
        let input = cx.new(|cx| TextInput::new(t!("dock_search.placeholder").to_string(), cx));
        let focus = input.read(cx).focus_handle(cx);
        cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
            InputEvent::Changed => this.ask(cx),
            InputEvent::Confirm => this.open_chosen(cx),
            InputEvent::Cancel => window.remove_window(),
        })
        .detach();
        window.focus(&focus, cx);
        Self {
            input,
            hits: Vec::new(),
            chosen: 0,
            asked: None,
            off: GlobalSearch::global(cx).is_none(),
        }
    }

    /// Asks the index for the box's text. The answer lands on this view when it is ready, and a
    /// newer question replaces an older one.
    fn ask(&mut self, cx: &mut Context<Self>) {
        let query = self.input.read(cx).query_text();
        self.chosen = 0;
        if query.trim().is_empty() {
            self.hits.clear();
            self.asked = None;
            cx.notify();
            return;
        }
        let asked = GlobalSearch::global(cx)
            .and_then(|engine| engine.read(cx).search(query, ROWS, true, BestBy::Match, cx));
        self.asked = asked.map(|found| {
            cx.spawn(async move |this, cx| {
                let found = found.await;
                this.update(cx, |this, cx| {
                    this.hits = found.exact;
                    if let Some(similar) = found.similar {
                        this.hits.extend(similar);
                    }
                    this.hits.truncate(ROWS);
                    this.chosen = 0;
                    cx.notify();
                })
                .ok();
            })
        });
        cx.notify();
    }

    /// Opens the chosen row with whatever runs it, and closes the list: the click's answer is the
    /// item itself, not a window in the way of it.
    fn open_chosen(&mut self, cx: &mut Context<Self>) {
        let Some(hit) = self.hits.get(self.chosen) else {
            return;
        };
        let target: PathBuf = hit.path.clone();
        let _ = atheer_platform::dock::system::launch(&target, None);
        close(cx);
    }

    /// One row: the name, and under it the folder it lives in.
    fn row(&self, index: usize, hit: &IndexHit, cx: &mut Context<Self>) -> impl IntoElement {
        let name = hit.path.file_name().map_or_else(
            || hit.path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        );
        let folder = hit
            .path
            .parent()
            .map(|folder| folder.display().to_string())
            .unwrap_or_default();
        div()
            .id(("dock-search-row", index))
            .flex()
            .flex_col()
            .justify_center()
            .h(px(ROW))
            .px(px(12.0))
            .rounded(px(8.0))
            .when(index == self.chosen, |row| {
                row.bg(theme::at_opacity(theme::text(), 8))
            })
            .hover(|row| row.bg(theme::at_opacity(theme::text(), 8)))
            .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                if *over && this.chosen != index {
                    this.chosen = index;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.chosen = index;
                this.open_chosen(cx);
            }))
            .child(div().text_sm().text_color(theme::text()).child(name))
            .child(
                div()
                    .text_xs()
                    .text_color(theme::text_muted())
                    .child(folder),
            )
    }
}

impl Render for DockSearch {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut list = div().flex().flex_col().gap(px(2.0)).w_full();
        for (index, hit) in self.hits.iter().enumerate() {
            list = list.child(self.row(index, hit, cx));
        }
        // A list with nothing in it says why, in both cases: the index is off, or the box has no
        // answer yet. An empty white box under the field looks broken, not quiet.
        if !self.off && self.hits.is_empty() {
            let said = if self.input.read(cx).query_text().trim().is_empty() {
                t!("dock_search.empty")
            } else {
                t!("dock_search.nothing")
            };
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .h(px(ROW))
                    .px(px(12.0))
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::text_muted())
                            .child(said.to_string()),
                    ),
            );
        }
        if self.off {
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .h(px(ROW))
                    .px(px(12.0))
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::text_muted())
                            .child(t!("dock_search.off_note").to_string()),
                    )
                    .child(
                        div()
                            .id("dock-search-enable")
                            .text_xs()
                            .px(px(8.0))
                            .py(px(3.0))
                            .rounded(px(6.0))
                            .bg(theme::at_opacity(theme::text(), 10))
                            .text_color(theme::text())
                            .hover(|cell| cell.bg(theme::at_opacity(theme::text(), 16)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                GlobalSearch::enable(cx);
                                this.off = false;
                                this.ask(cx);
                            }))
                            .child(t!("dock_search.off_switch").to_string()),
                    ),
            );
        }
        div()
            .flex()
            .flex_col()
            .w_full()
            .h_full()
            .p(px(PAD))
            .gap(px(4.0))
            .rounded(px(12.0))
            .bg(theme::paper())
            .child(
                div()
                    .h(px(FIELD))
                    .px(px(12.0))
                    .flex()
                    .items_center()
                    .child(self.input.clone()),
            )
            .child(list)
    }
}
