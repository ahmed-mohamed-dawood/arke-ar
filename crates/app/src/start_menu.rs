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

use crate::settings::{SettingsStore, StartMenuShape};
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
///
/// `bar` is the bar's own rectangle in window coordinates, handed in by whoever has it. It is not
/// read back from the dock's window here: the dock opens this page from a click on its Start cell,
/// and a click is handled inside that window's own event dispatch, where the window is taken out of
/// the app for the length of the call (`app.rs`, `update_window_erased`). Asking the window for its
/// bounds from in there finds nothing and returns `None`, which is a Start cell that opens nothing.
pub(crate) fn open(cx: &mut App, bar: Bounds<gpui::Pixels>) {
    if is_open(cx) {
        close(cx);
        return;
    }
    // The window is the shape's own size: the columns look is one narrow list, the page is wide.
    let (width, height) = match crate::settings::SettingsStore::global(cx)
        .read(cx)
        .settings
        .start_menu_shape
    {
        StartMenuShape::Page => (WIDTH, HEIGHT),
        StartMenuShape::Columns => (COLUMNS_WIDTH, COLUMNS_HEIGHT),
        StartMenuShape::Ring => (RING_WIDTH, RING_HEIGHT),
    };
    let bounds = Bounds::new(
        Point::new(
            bar.origin.x + bar.size.width / 2.0 - px(width / 2.0),
            bar.origin.y - px(height + ABOVE),
        ),
        size(px(width), px(height)),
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
/// A place's name as the interface says it. The shell's own folders are known by name in every
/// language Windows ships, and a folder the user pinned themselves keeps the name it has on disk.
fn place_name(path: &Path) -> String {
    let Some(name) = path.file_name().map(|n| n.to_string_lossy().to_lowercase()) else {
        return name_of(path);
    };
    match name.as_str() {
        "desktop" => t!("start_menu.place_desktop").to_string(),
        "downloads" => t!("start_menu.place_downloads").to_string(),
        "documents" => t!("start_menu.place_documents").to_string(),
        "pictures" => t!("start_menu.place_pictures").to_string(),
        "music" => t!("start_menu.place_music").to_string(),
        "videos" => t!("start_menu.place_videos").to_string(),
        _ => name_of(path),
    }
}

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
    /// What the pointer is on, in the ring look: the name its card says.
    hovered: Option<String>,
}

impl StartMenu {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // The page is a window of the app, so it wears the app's theme: without this it kept the
        // palette the process started with, which in a dock-only run is the built-in light one.
        crate::workspace::apply_theme(window, cx);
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
            hovered: None,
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
        // What the worker found, in the app's own log: a page that shows nothing has to say whether
        // it was handed nothing or never handed anything at all.
        log::info!(
            "start menu: {} pins, {} of them with a picture, {} recent, {} places",
            content.pins.len(),
            self.icons.len(),
            content.recent.len(),
            content.places.len()
        );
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

    /// The recent files the box lets through, with their places in the list.
    fn recent(&self, query: &str) -> Vec<(usize, PathBuf)> {
        self.content
            .as_ref()
            .map(|c| c.recent.clone())
            .unwrap_or_default()
            .into_iter()
            .enumerate()
            .filter(|(_, path)| query.is_empty() || place_name(path).to_lowercase().contains(query))
            .collect()
    }

    /// The places the box lets through.
    fn places(&self, query: &str) -> Vec<(usize, PathBuf)> {
        self.content
            .as_ref()
            .map(|c| c.places.clone())
            .unwrap_or_default()
            .into_iter()
            .enumerate()
            .filter(|(_, path)| query.is_empty() || place_name(path).to_lowercase().contains(query))
            .collect()
    }

    /// One row of the columns look: its letter in a chip at the start of the row, and the name
    /// against the other end.
    fn letter_row(
        &self,
        id: (&'static str, usize),
        name: String,
        click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> AnyElement {
        let letter = name.chars().next().unwrap_or(' ').to_string();
        div()
            .id(id)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .h(px(COLUMN_ROW))
            .px(px(8.0))
            .rounded(px(9.0))
            .bg(theme::at_opacity(theme::text(), 6))
            .overflow_hidden()
            .hover(|row| row.bg(theme::at_opacity(theme::text(), 12)))
            .on_click(click)
            .child(
                div()
                    .w(px(18.0))
                    .h(px(18.0))
                    .rounded(px(5.0))
                    .bg(theme::at_opacity(theme::text(), 10))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(11.0))
                    .text_color(theme::signal())
                    .child(letter),
            )
            .child(
                // The letter is at the row's start, which is the right in Arabic: the name is
                // aligned to the other end, so it is the left there. `text_right` is a physical
                // edge, and in Arabic it pushed the name back into the letter.
                div()
                    .flex_1()
                    .when(atheer_ui::direction::is_rtl(), |d| d.text_left())
                    .when(!atheer_ui::direction::is_rtl(), |d| d.text_right())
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

/// The width of the columns look's page, and its height, design px: one narrow list, as tall as
/// its sections need.
const COLUMNS_WIDTH: f32 = 340.0;
const COLUMNS_HEIGHT: f32 = 470.0;
/// One row of the columns look, and the chip that carries its letter.
const COLUMN_ROW: f32 = 32.0;

/// The ring look's window, design px: wide enough for the outer arc, as tall as it needs.
const RING_WIDTH: f32 = 700.0;
const RING_HEIGHT: f32 = 360.0;
/// The two arcs' radii: the apps on the inner one, the places on the outer.
const RING_APPS: f32 = 175.0;
const RING_PLACES: f32 = 245.0;
/// How many apps the inner arc carries, and how many places the outer one.
const RING_SLOTS: usize = 7;
const RING_PLACE_SLOTS: usize = 4;

/// A point on an arc whose centre is the bottom middle of the window: `deg` measured from the
/// right, as a drawing does it.
fn ring_point(centre_x: f32, centre_y: f32, radius: f32, deg: f32) -> (f32, f32) {
    let angle = deg.to_radians();
    (
        centre_x + radius * angle.cos(),
        centre_y - radius * angle.sin(),
    )
}

impl StartMenu {
    /// The page: a grid of the pinned apps beside the recent files and the places.
    fn page(&self, cx: &mut Context<Self>) -> AnyElement {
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
        let recent = self.recent(&query);
        let places = self.places(&query);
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
                .map(|(at, path)| self.row(("start-menu-place", at), place_name(&path), path, cx))
                .collect();
            side = side.child(self.block(t!("start_menu.places").to_string(), rows));
        }

        // Why the grid is empty is three different things to say: nothing has been read yet, there
        // is nothing pinned, or a search found no app by that name. One sentence for all three read
        // as a search that failed, in a section about pins.
        let empty_said = if self.content.is_none() {
            Some(t!("start_menu.reading").to_string())
        } else if pins.is_empty() && query.is_empty() {
            Some(t!("start_menu.no_pins").to_string())
        } else if pins.is_empty() {
            Some(t!("start_menu.empty").to_string())
        } else {
            None
        };
        // The apps stay on the right of the page and the recent files and places beside them, in
        // either direction, as the design draws them. The row mirrors for Arabic, so the grid is
        // written first there and the lists first in English: the same page, drawn twice.
        let row = div()
            .flex()
            .flex_row()
            .flex_1()
            .gap(px(GAP))
            .overflow_hidden();
        let grid_column = div()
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
            .when_some(empty_said, |grid, said| {
                grid.child(
                    div()
                        .text_size(theme::fs_12())
                        .text_color(theme::text_muted())
                        .child(said),
                )
            })
            .child(grid);
        if atheer_ui::direction::is_rtl() {
            row.child(grid_column).child(side).into_any_element()
        } else {
            row.child(side).child(grid_column).into_any_element()
        }
    }

    /// The columns: one narrow list, in sections, every row carrying the letter that jumps to it.
    fn columns(&self, cx: &mut Context<Self>) -> AnyElement {
        let query = self.query(cx);
        let mut list = div()
            .flex()
            .flex_col()
            .w_full()
            .gap(px(GAP))
            .overflow_hidden();

        let pins: Vec<(usize, Pinned)> = self
            .shown(&query)
            .iter()
            .filter_map(|index| {
                self.content
                    .as_ref()
                    .and_then(|c| c.pins.get(*index))
                    .map(|pin| (*index, pin.clone()))
            })
            .collect();
        let mut rows = Vec::new();
        for (index, pin) in pins {
            rows.push(self.letter_row(
                ("start-menu-column-app", index),
                pin.name.clone(),
                cx.listener(move |this, _, _, cx| this.launch_pin(index, cx)),
            ));
        }
        list = list.child(self.block(t!("start_menu.pinned").to_string(), rows));

        let recent = self.recent(&query);
        if !recent.is_empty() {
            let rows = recent
                .into_iter()
                .map(|(at, path)| {
                    let name = name_of(&path);
                    self.letter_row(
                        ("start-menu-column-recent", at),
                        name,
                        cx.listener(move |this, _, _, cx| this.launch_path(path.clone(), cx)),
                    )
                })
                .collect();
            list = list.child(self.block(t!("start_menu.recent").to_string(), rows));
        }

        let places = self.places(&query);
        if !places.is_empty() {
            let rows = places
                .into_iter()
                .map(|(at, path)| {
                    let name = place_name(&path);
                    self.letter_row(
                        ("start-menu-column-place", at),
                        name,
                        cx.listener(move |this, _, _, cx| this.launch_path(path.clone(), cx)),
                    )
                })
                .collect();
            list = list.child(self.block(t!("start_menu.places").to_string(), rows));
        }
        list.into_any_element()
    }
}

impl StartMenu {
    /// The ring: the pinned apps on an arc over the bar, the places on a wider one, and the name
    /// of what the pointer is on in a card at the top of the arc. Nothing else is drawn: the
    /// window is transparent, so the desktop shows between the icons.
    fn ring(&self, cx: &mut Context<Self>) -> AnyElement {
        let query = self.query(cx);
        let centre_x = RING_WIDTH / 2.0;
        let centre_y = RING_HEIGHT - 8.0;
        let mut layer = div()
            .relative()
            .w(px(RING_WIDTH))
            .h(px(RING_HEIGHT))
            .overflow_hidden();

        // The apps, spread over the inner arc, the middle one at the top.
        let pins: Vec<(usize, Pinned)> = self
            .shown(&query)
            .iter()
            .filter_map(|index| {
                self.content
                    .as_ref()
                    .and_then(|c| c.pins.get(*index))
                    .map(|pin| (*index, pin.clone()))
            })
            .take(RING_SLOTS)
            .collect();
        let count = pins.len().max(1);
        let step = if count > 1 {
            152.0 / (count - 1) as f32
        } else {
            0.0
        };
        for (at, (index, pin)) in pins.iter().enumerate() {
            let deg = if count > 1 {
                166.0 - step * at as f32
            } else {
                90.0
            };
            let (x, y) = ring_point(centre_x, centre_y, RING_APPS, deg);
            let name = pin.name.clone();
            layer = layer.child(
                div()
                    .id(("start-menu-ring-app", *index))
                    .absolute()
                    .left(px(x - TILE / 2.0))
                    .top(px(y - TILE / 2.0))
                    .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                        this.hovered = over.then(|| name.clone());
                        cx.notify();
                    }))
                    .child(self.tile(*index, pin, cx)),
            );
        }

        // The places, on the wider arc, clear of the middle where the name goes.
        let places = self.places(&query);
        let place_count = places.len().min(RING_PLACE_SLOTS);
        let place_angles: [f32; RING_PLACE_SLOTS] = [152.0, 118.0, 62.0, 28.0];
        for (at, (index, path)) in places.iter().take(place_count).enumerate() {
            let (x, y) = ring_point(centre_x, centre_y, RING_PLACES, place_angles[at]);
            let name = name_of(path);
            let shown_name = name.clone();
            layer = layer.child(
                div()
                    .id(("start-menu-ring-place", *index))
                    .absolute()
                    .left(px(x - 21.0))
                    .top(px(y - 21.0))
                    .w(px(42.0))
                    .h(px(42.0))
                    .rounded(px(21.0))
                    .bg(theme::paper())
                    .border_1()
                    .border_color(theme::glass_edge_low())
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(13.0))
                    .text_color(theme::text())
                    .hover(|cell| cell.bg(theme::at_opacity(theme::text(), 12)))
                    .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                        this.hovered = over.then(|| shown_name.clone());
                        cx.notify();
                    }))
                    .on_click(cx.listener({
                        let path = path.clone();
                        move |this, _, _, cx| this.launch_path(path.clone(), cx)
                    }))
                    .child(name.chars().next().unwrap_or(' ').to_string()),
            );
        }

        // The name of what the pointer is on.
        if let Some(name) = &self.hovered {
            layer = layer.child(
                div()
                    .absolute()
                    .left(px(centre_x - 90.0))
                    .top(px(centre_y - RING_APPS - 64.0))
                    .w(px(180.0))
                    .h(px(40.0))
                    .rounded(px(11.0))
                    .bg(theme::paper())
                    .border_1()
                    .border_color(theme::glass_edge_low())
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(13.0))
                    .text_color(theme::text())
                    .child(name.clone()),
            );
        }

        // The box, on the side the arcs leave free. `left` is the engine's own edge and it
        // trades the physical edges in Arabic (`taffy.rs` swaps the insets), so this one number
        // puts the box on the right there and on the left in English.
        layer = layer.child(
            div()
                .absolute()
                .left(px(24.0))
                .top(px(RING_HEIGHT - 72.0))
                .w(px(250.0))
                .h(px(FIELD))
                .px(px(12.0))
                .flex()
                .items_center()
                .rounded(px(12.0))
                .bg(theme::paper())
                .border_1()
                .border_color(theme::glass_edge_low())
                .child(self.input.clone()),
        );
        layer.into_any_element()
    }

    /// The panel the page and the columns stand on: the box, then the look's own body.
    fn card(&self, body: AnyElement) -> AnyElement {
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
            .child(body)
            .into_any_element()
    }
}

impl Render for StartMenu {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shape = SettingsStore::global(cx).read(cx).settings.start_menu_shape;
        match shape {
            StartMenuShape::Page => self.card(self.page(cx)),
            StartMenuShape::Columns => self.card(self.columns(cx)),
            StartMenuShape::Ring => self.ring(cx),
        }
    }
}
