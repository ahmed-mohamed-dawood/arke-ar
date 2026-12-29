// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Atheer's own Start menu: the dock's Start cell opens this page over the bar, and Escape, a
//! second click on the cell or a click on another window closes it. What it draws is a setting
//! (`StartMenuShape`); this file holds the first of its looks, the page: a search field over the
//! pinned apps, with the recent files and the places beside them.
//!
//! Everything on it is read from where it already lives — the taskbar's pins (the dock's own
//! source), Windows' recent list (the Home page's) and the folders pinned to Quick Access (the
//! sidebar's). The page keeps no list of its own, so it can never disagree with the dock.
//!
//! No blur, no animation, no shadow: the page is a filled surface drawn with the app's tokens, so
//! it opens at the same cost on any machine the dock runs on.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use atheer_platform::dock::model::Pinned;
use atheer_ui::text_input::{InputEvent, TextInput};
use atheer_ui::theme;
use gpui::{
    AnyElement, App, AppContext, Bounds, Context, Entity, Focusable, IntoElement, ParentElement,
    Point, Render, RenderImage, Styled, Window, WindowBackgroundAppearance, WindowBounds,
    WindowKind, WindowOptions, div, prelude::*, px, size,
};
use rust_i18n::t;

use crate::shell::Shell as _;

/// The page's width and the height it stands over the bar, design px.
const WIDTH: f32 = 660.0;
const HEIGHT: f32 = 430.0;
/// The room around the page's edges, and between its blocks.
const PAD: f32 = 14.0;
const GAP: f32 = 12.0;
/// The search field, one app's tile, and one row of a list.
const FIELD: f32 = 40.0;
const TILE: f32 = 56.0;
const ROW: f32 = 28.0;
/// The width of the column of lists beside the grid.
const SIDE: f32 = 196.0;
/// How many recent files and places the page lists, and how many apps stand in a row.
const RECENT: usize = 4;
const PLACES: usize = 4;
const COLUMNS: usize = 4;
/// The gap between the bar and the page.
const ABOVE: f32 = 10.0;

/// The one page that is open, if any: a second click on the Start cell closes the first.
#[derive(Default)]
struct Open(Option<gpui::WindowHandle<StartMenu>>);

impl gpui::Global for Open {}

/// Whether the page is up. UI thread.
#[must_use]
pub(crate) fn is_open(cx: &mut App) -> bool {
    cx.default_global::<Open>().0.is_some()
}

/// Closes the page, if it is up: Escape, a second click on the cell, another window, or the dock
/// going away.
pub(crate) fn close(cx: &mut App) {
    let Some(handle) = cx.default_global::<Open>().0.take() else {
        return;
    };
    let _ = handle.update(cx, |_, window, _| window.remove_window());
}

/// Opens the page over the dock's bar, or closes it when it is already up.
pub(crate) fn open(cx: &mut App) {
    if is_open(cx) {
        close(cx);
        return;
    }
    let Some(bar) = crate::dock::bar_bounds(cx) else {
        return;
    };
    let bounds = Bounds::new(
        Point::new(
            bar.origin.x + bar.size.width / 2.0 - px(WIDTH / 2.0),
            bar.origin.y - px(HEIGHT + ABOVE),
        ),
        size(px(WIDTH), px(HEIGHT)),
    );
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        // Typed into: the search field takes the keyboard, as the dock's own lens does.
        focus: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    match cx.open_window(options, |window, cx| {
        cx.new(|cx| StartMenu::new(window, cx))
    }) {
        Ok(handle) => cx.set_global(Open(Some(handle))),
        Err(err) => log::error!("the Start menu could not be opened: {err:#}"),
    }
}

/// What the page lists, read once when it opens.
struct Content {
    /// The taskbar's pins, in the order the pin folder keeps them.
    pins: Vec<Pinned>,
    /// Windows' recent files, newest first.
    recent: Vec<PathBuf>,
    /// The folders pinned to Quick Access.
    places: Vec<PathBuf>,
}

/// Reads everything the page shows. Runs off the UI thread: the pins and the icons come through
/// COM, and the recent list reads the shortcuts' targets.
fn read_content() -> Content {
    let shell = crate::platform::SystemShell;
    let recent = if shell.recent_files_enabled() {
        shell
            .recent_files(RECENT)
            .into_iter()
            .map(|file| file.path)
            .collect()
    } else {
        Vec::new()
    };
    let places: Vec<PathBuf> = shell
        .quick_access_pinned()
        .unwrap_or_default()
        .into_iter()
        .take(PLACES)
        .collect();
    Content {
        pins: atheer_platform::dock::system::pinned(),
        recent,
        places,
    }
}

/// A file or folder's name, as a row says it.
fn name_of(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

pub(crate) struct StartMenu {
    input: Entity<TextInput>,
    /// `None` until the worker has read it.
    content: Option<Content>,
    /// The apps' pictures, by the program file, for the pins that have one.
    icons: HashMap<PathBuf, Arc<RenderImage>>,
}

impl StartMenu {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextInput::new(t!("start_menu.search").to_string(), cx));
        let focus = input.read(cx).focus_handle(cx);
        cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
            InputEvent::Changed => cx.notify(),
            InputEvent::Confirm => this.open_first(cx),
            InputEvent::Cancel => window.remove_window(),
        })
        .detach();
        // The page is a transient overlay, like Quick Look: another window coming in front of it
        // closes it, so it is never found still open over someone else's work.
        cx.observe_window_activation(window, |_, window, _| {
            if !window.is_window_active() {
                window.remove_window();
            }
        })
        .detach();
        window.focus(&focus, cx);
        let (tx, rx) = flume::bounded(1);
        crate::explorer::spawn_thread("start-menu", move || {
            let _ = tx.send(read_content());
        });
        cx.spawn(async move |this, cx| {
            if let Ok(content) = rx.recv_async().await {
                let _ = this.update(cx, |this, cx| {
                    this.take(content);
                    cx.notify();
                });
            }
        })
        .detach();
        Self {
            input,
            content: None,
            icons: HashMap::new(),
        }
    }

    /// Takes what the worker read, and draws the apps' own pictures for it.
    fn take(&mut self, content: Content) {
        let needed = (TILE * 2.0) as u32;
        for pin in &content.pins {
            let picture =
                atheer_platform::dock::system::icon(&pin.target, pin.icon.as_ref(), needed)
                    .filter(|shot| {
                        !atheer_platform::dock::system::is_generic(shot, &pin.target, needed)
                    })
                    .and_then(crate::media::to_render_image);
            if let Some(picture) = picture {
                self.icons.insert(pin.target.clone(), picture);
            }
        }
        self.content = Some(content);
    }

    /// The box's text, lower case, for the filtering.
    fn query(&self, cx: &App) -> String {
        self.input.read(cx).query_text().trim().to_lowercase()
    }

    /// The pins the box lets through, as indices into the list.
    fn shown(&self, query: &str) -> Vec<usize> {
        let Some(content) = &self.content else {
            return Vec::new();
        };
        content
            .pins
            .iter()
            .enumerate()
            .filter(|(_, pin)| query.is_empty() || pin.name.to_lowercase().contains(query))
            .map(|(index, _)| index)
            .collect()
    }

    /// Enter: the first app the box lets through.
    fn open_first(&mut self, cx: &mut Context<Self>) {
        let query = self.query(cx);
        let Some(index) = self.shown(&query).first().copied() else {
            return;
        };
        self.launch_pin(index, cx);
    }

    /// Starts a pinned app: through its shortcut when it has one, as the dock's own click does,
    /// which is what carries the pin's arguments and its working folder.
    fn launch_pin(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(pin) = self.content.as_ref().and_then(|c| c.pins.get(index)) else {
            return;
        };
        let target = pin.target.clone();
        let shortcut = pin.shortcut.clone();
        close(cx);
        crate::explorer::spawn_thread("start-menu-run", move || {
            if !atheer_platform::dock::system::launch(&target, shortcut.as_deref()) {
                log::warn!("start menu: {target:?} could not be started");
            }
        });
    }

    /// Opens a file or a folder the page lists, with whatever the system opens it with.
    fn launch_path(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        close(cx);
        crate::explorer::spawn_thread("start-menu-open", move || {
            if !atheer_platform::dock::system::launch(&path, None) {
                log::warn!("start menu: {path:?} could not be opened");
            }
        });
    }

    /// One app of the grid: its picture (or its first letter), and its name under it.
    fn tile(&self, at: usize, pin: &Pinned, cx: &mut Context<Self>) -> AnyElement {
        let picture = self.icons.get(&pin.target).cloned();
        let inside: AnyElement = match picture {
            Some(picture) => gpui::img(picture).size(px(TILE - 20.0)).into_any_element(),
            None => div()
                .text_size(px(20.0))
                .text_color(theme::text())
                .child(pin.name.chars().next().unwrap_or(' ').to_string())
                .into_any_element(),
        };
        div()
            .id(("start-menu-app", at))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.0))
            .w(px(TILE + 26.0))
            .child(
                div()
                    .w(px(TILE))
                    .h(px(TILE))
                    .rounded(px(14.0))
                    .bg(theme::at_opacity(theme::text(), 6))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(inside),
            )
            .child(
                div()
                    .w(px(TILE + 26.0))
                    .overflow_hidden()
                    .text_center()
                    .text_size(px(11.0))
                    .text_color(theme::text_muted())
                    .child(pin.name.clone()),
            )
            .hover(|cell| {
                cell.bg(theme::at_opacity(theme::text(), 6))
                    .rounded(px(12.0))
            })
            .on_click(cx.listener(move |this, _, _, cx| this.launch_pin(at, cx)))
            .into_any_element()
    }

    /// One row of a list: the name, and what it is.
    fn row(
        &self,
        id: (&'static str, usize),
        name: String,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .id(id)
            .flex()
            .items_center()
            .h(px(ROW))
            .px(px(8.0))
            .rounded(px(8.0))
            .overflow_hidden()
            .hover(|row| row.bg(theme::at_opacity(theme::text(), 8)))
            .on_click(cx.listener(move |this, _, _, cx| this.launch_path(path.clone(), cx)))
            .child(
                div()
                    .text_size(theme::fs_12())
                    .text_color(theme::text())
                    .child(name),
            )
            .into_any_element()
    }

    /// A block of the page: its title, then what it lists.
    fn block(&self, title: String, rows: Vec<AnyElement>) -> AnyElement {
        let mut list = div().flex().flex_col().gap(px(2.0)).w_full();
        for row in rows {
            list = list.child(row);
        }
        div()
            .flex()
            .flex_col()
            .w_full()
            .gap(px(6.0))
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(theme::text_muted())
                    .child(title),
            )
            .child(list)
            .into_any_element()
    }
}

impl Render for StartMenu {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let query = self.query(cx);
        let shown = self.shown(&query);

        // The grid: the apps the box lets through, `COLUMNS` to a row.
        let mut grid = div().flex().flex_col().gap(px(8.0)).w_full();
        let pins: Vec<(usize, Pinned)> = shown
            .iter()
            .filter_map(|index| {
                self.content
                    .as_ref()
                    .and_then(|c| c.pins.get(*index))
                    .map(|pin| (*index, pin.clone()))
            })
            .collect();
        for row in pins.chunks(COLUMNS) {
            let mut line = div().flex().flex_row().gap(px(8.0)).w_full();
            for (index, pin) in row {
                line = line.child(self.tile(*index, pin, cx));
            }
            grid = grid.child(line);
        }

        // Beside it: the recent files, then the places.
        let recent: Vec<(usize, PathBuf)> = self
            .content
            .as_ref()
            .map(|c| c.recent.clone())
            .unwrap_or_default()
            .into_iter()
            .enumerate()
            .filter(|(_, path)| query.is_empty() || name_of(path).to_lowercase().contains(&query))
            .collect();
        let places: Vec<(usize, PathBuf)> = self
            .content
            .as_ref()
            .map(|c| c.places.clone())
            .unwrap_or_default()
            .into_iter()
            .enumerate()
            .filter(|(_, path)| query.is_empty() || name_of(path).to_lowercase().contains(&query))
            .collect();
        let (has_recent, has_places) = (!recent.is_empty(), !places.is_empty());
        let mut side = div().flex().flex_col().w(px(SIDE)).gap(px(GAP));
        if has_recent {
            let rows = recent
                .into_iter()
                .map(|(at, path)| self.row(("start-menu-recent", at), name_of(&path), path, cx))
                .collect();
            side = side.child(self.block(t!("start_menu.recent").to_string(), rows));
        }
        if has_places {
            let rows = places
                .into_iter()
                .map(|(at, path)| self.row(("start-menu-place", at), name_of(&path), path, cx))
                .collect();
            side = side.child(self.block(t!("start_menu.places").to_string(), rows));
        }

        let empty = self.content.is_some() && pins.is_empty() && !has_recent;
        div()
            .flex()
            .flex_col()
            .w_full()
            .h_full()
            .p(px(PAD))
            .gap(px(GAP))
            .rounded(theme::r_glass())
            .bg(theme::paper())
            .border_1()
            .border_color(theme::glass_edge_low())
            .overflow_hidden()
            .child(
                div()
                    .h(px(FIELD))
                    .px(px(12.0))
                    .flex()
                    .items_center()
                    .rounded(px(12.0))
                    .bg(theme::glass_well())
                    .child(self.input.clone()),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .gap(px(GAP))
                    .overflow_hidden()
                    .child(side)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .gap(px(6.0))
                            .overflow_hidden()
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(theme::text_muted())
                                    .child(t!("start_menu.pinned").to_string()),
                            )
                            .when(empty, |grid| {
                                grid.child(
                                    div()
                                        .text_size(theme::fs_12())
                                        .text_color(theme::text_muted())
                                        .child(t!("start_menu.empty").to_string()),
                                )
                            })
                            .child(grid),
                    ),
            )
    }
}
