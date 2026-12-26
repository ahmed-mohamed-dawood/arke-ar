// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The dock's window: where it goes on the screen, what it shows, and what a click on an icon
//! does. The geometry is `arke_platform::dock::layout`, the hit area is `arke_platform::dock::hit`
//! and the window's style is `arke_platform::dock::system` (all ported from rustyfiles, MIT, see
//! `THIRD_PARTY_NOTICES.md`); this is the GPUI view on top of them.
//!
//! The window is a pop-up with no frame and a transparent background: GPUI makes it a tool window
//! that no click activates (`WindowKind::PopUp`), and the platform layer adds the rest. What the
//! view draws is the glass, a rounded panel at the bottom centre of the work area, with the row of
//! icons in it. Everything outside the glass is transparent AND outside the window's region, so
//! the pointer reaches the taskbar and the windows below the dock, and the dock itself is only
//! ever in the way where it is drawn.
//!
//! WHAT THE FIRST PHASE DOES NOT DO, on purpose: no glass blur (the panel is a plain translucent
//! colour), no magnified icons, no hover previews, and the row is read again every couple of
//! seconds rather than from the shell's own events. The taskbar is left exactly as it is: nothing
//! here hides it or takes screen space from the windows.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use arke_platform::dock::hit;
use arke_platform::dock::layout::{self, Placement};
use arke_platform::dock::model::{self, Click, Item, Pinned};
use arke_platform::dock::system;
use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, IntoElement, Point, Render, RenderImage, Window,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, div, img, prelude::*, px,
    size,
};

use crate::theme;

/// How often the row is read again while the dock is open: a program opened, closed or renamed
/// changes it. rustyfiles hears the shell's own events instead (`tasklist::watch`); the first
/// phase reads the row on a timer, which for a few dozen windows costs a millisecond.
const REFRESH: Duration = Duration::from_secs(2);

/// How long after a click the row is read again: the window the click started or raised takes a
/// moment to be there.
const AFTER_CLICK: Duration = Duration::from_millis(500);

/// How often the taskbar's pins are read again: they change when the user pins or unpins
/// something, which is rare, and reading them is COM and a walk over their shortcuts.
const PINS_EVERY: Duration = Duration::from_secs(30);

/// The dock's window and what it shows.
pub(crate) struct Dock {
    /// The window's handle, for everything the platform layer does to it.
    hwnd: isize,
    /// The window and the glass inside it, device px on the screen.
    place: Placement,
    /// The display's scale: device pixels per design pixel.
    scale: f32,
    /// The row: the pinned apps, then the apps that are open.
    items: Vec<Item>,
    /// One picture per program, by its path.
    icons: HashMap<String, Arc<RenderImage>>,
    /// What the row was made of last time, so a refresh that finds the same changes nothing.
    seen: Vec<(isize, String)>,
    /// The taskbar's pins, read on a thread of their own and sent here (`read_pins`).
    pins: Vec<Pinned>,
}

/// The dock's window while it is open, so the switch that shows it can close it again.
#[derive(Default)]
struct Open(Option<gpui::WindowHandle<Dock>>);

impl gpui::Global for Open {}

/// Shows or hides the dock's window, as `Settings::dock_on` says: the switch in Settings › General
/// › Startup, and a copy started with `--dock`. UI thread.
pub(crate) fn set_open(open: bool, cx: &mut App) {
    if open {
        if cx.default_global::<Open>().0.is_some() {
            return;
        }
        let handle = open_window(cx);
        cx.default_global::<Open>().0 = handle;
        return;
    }
    let Some(handle) = cx.default_global::<Open>().0.take() else {
        return;
    };
    // The window goes; this copy stays, as it does with any window closed (the dock is one of
    // Arke's windows, not a program of its own).
    let _ = handle.update(cx, |_, window, _| window.remove_window());
}

/// Whether the dock's window is open now, so the taskbar knows if there is a dock to make room
/// for. UI thread.
#[must_use]
pub(crate) fn is_open(cx: &mut App) -> bool {
    cx.default_global::<Open>().0.is_some()
}

/// Opens the dock's window, or says why it could not. UI thread, once, after the app is up.
fn open_window(cx: &mut App) -> Option<gpui::WindowHandle<Dock>> {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            Point::default(),
            size(px(320.), px(110.)),
        ))),
        titlebar: None,
        // It never takes the keyboard: no click on the dock may take the user out of what they are
        // typing in, and the window is shown by the platform layer (`SW_SHOWNOACTIVATE`).
        focus: false,
        show: false,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    match cx.open_window(options, |window, cx| cx.new(|cx| Dock::new(window, cx))) {
        Ok(handle) => Some(handle),
        Err(err) => {
            log::error!("the dock's window could not be opened: {err:#}");
            None
        }
    }
}

impl Dock {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let hwnd = crate::shell::window_ref(window).map_or(0, |handle| handle.raw());
        let mut dock = Dock {
            hwnd,
            place: Placement {
                window: layout::Rect::default(),
                glass: layout::Rect::default(),
            },
            scale: 1.0,
            items: Vec::new(),
            icons: HashMap::new(),
            seen: Vec::new(),
            pins: Vec::new(),
        };
        if hwnd == 0 {
            log::error!("the dock's window has no handle to work with");
            return dock;
        }
        if !system::adopt(hwnd) {
            log::error!("the dock's window could not be made an island");
        }
        dock.refresh(cx);
        dock.relayout(cx);
        system::set_visible(hwnd, true);
        dock.watch(cx);
        dock
    }

    /// Puts the window where the row says it goes, and makes its region the glass: from then on
    /// the pointer is the dock's only over the glass, and reaches the taskbar everywhere else.
    /// A display at another scale is a new size for the pictures too, so the row is read again.
    fn relayout(&mut self, cx: &mut Context<Self>) {
        let Some(screen) = system::screen(self.hwnd) else {
            return;
        };
        let rescale = (screen.scale - self.scale).abs() > 0.01;
        self.scale = screen.scale;
        self.fit(&screen);
        if rescale {
            // the pictures were read for the old scale's pixels
            self.icons.clear();
            self.refresh(cx);
        } else {
            cx.notify();
        }
    }

    /// Puts the window and its region where the row says: the glass is as wide as the items in it,
    /// so a program opened or closed moves and resizes both.
    fn fit(&mut self, screen: &system::Screen) {
        let width = layout::middle_width(&self.sizes(), 0);
        let glass = layout::island(screen.work, screen.scale, width);
        let place = layout::placement(glass, screen.monitor, screen.scale);
        // Where it went and what it was measured from: the one line that says whether a dock in
        // the wrong place is the screen's rectangle or the scale (`system::screen`).
        log::info!(
            "dock: work {:?} monitor {:?} scale {} glass {:?} window {:?}",
            screen.work,
            screen.monitor,
            screen.scale,
            place.glass,
            place.window
        );
        if !system::place(self.hwnd, place.window) {
            log::warn!(
                "the dock's window could not be placed at {:?}",
                place.window
            );
        }
        // At rest no icon stands out of the glass, so the glass is the whole region; the icons are
        // what the magnification (the next phase) adds to it.
        let radius = layout::px(layout::DEFAULT_RADIUS, screen.scale) as f32;
        let parts = hit::parts(
            place.glass_in_window(),
            radius,
            &[],
            place.window.width(),
            place.window.height(),
        );
        system::set_region(self.hwnd, &parts);
        self.place = place;
    }

    /// The design width of every icon in the row, in order.
    fn sizes(&self) -> Vec<f32> {
        vec![layout::ICON_REST; self.items.len()]
    }

    /// Reads the row and the pictures again. On the UI thread: the walk over the windows and the
    /// few shortcuts the taskbar keeps take a millisecond, and the first phase would rather not
    /// hold a second copy of the row in a worker thread.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let mut running = system::running();
        let mut items = model::merge(&self.pins, &running);
        // A window whose program matched no pin may still be that pin's app by its
        // AppUserModelID (a Store app's window belongs to another program, a launcher's stub to
        // none of the app's files): only the windows left without a pin are asked, so a row read
        // every couple of seconds stays clear of COM.
        let mut asked = false;
        for window in &mut running {
            let on_a_pin = items
                .iter()
                .any(|item| item.pinned && item.windows.contains(&window.window));
            if !on_a_pin && window.aumid.is_none() && window.exe.is_some() {
                window.aumid = system::aumid(window.window);
                asked |= window.aumid.is_some();
            }
        }
        if asked {
            items = model::merge(&self.pins, &running);
        }
        let seen: Vec<(isize, String)> = running
            .iter()
            .map(|w| (w.window, w.title.clone()))
            .collect();
        let px_needed = (layout::ICON_REST * self.scale * 2.0).round().max(16.0) as u32;
        let mut icons: HashMap<String, Arc<RenderImage>> = HashMap::new();
        for item in &items {
            let Some(target) = item.target.as_deref() else {
                continue;
            };
            let key = target.display().to_string();
            if self.icons.contains_key(&key) {
                continue;
            }
            if let Some(picture) = system::icon(target, px_needed).and_then(picture_of) {
                icons.insert(key, picture);
            }
        }
        self.items = items;
        self.seen = seen;
        self.icons.extend(icons);
        // The glass is as wide as its row: a program opened or closed changes the window and the
        // region with it, and the pointer goes through where nothing is drawn any more.
        if let Some(screen) = system::screen(self.hwnd) {
            self.fit(&screen);
        }
        cx.notify();
    }

    /// Follows the display, the taskbar and the row: the window's own procedure says when the
    /// screen changed, and a timer says when the row may have.
    fn watch(&mut self, cx: &mut Context<Self>) {
        // The taskbar's pins, read away from the UI thread: reading them is COM and a walk over
        // their shortcuts, and the row is read again every couple of seconds.
        let pins = read_pins();
        cx.spawn(async move |this, cx| {
            while let Ok(read) = pins.recv_async().await {
                let _ = this.update(cx, |dock, cx| {
                    dock.pins = read;
                    dock.refresh(cx);
                });
            }
        })
        .detach();
        let events = system::layout_events();
        cx.spawn(async move |this, cx| {
            while events.recv_async().await.is_ok() {
                let _ = this.update(cx, |dock, cx| dock.relayout(cx));
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(REFRESH).await;
                let _ = this.update(cx, |dock, cx| {
                    let mut before = dock.seen.clone();
                    before.sort_by_key(|(window, _)| *window);
                    let mut now = system::running();
                    now.sort_by_key(|w| w.window);
                    let same = before.len() == now.len()
                        && before
                            .iter()
                            .zip(now.iter())
                            .all(|((window, title), open)| {
                                *window == open.window && *title == open.title
                            });
                    if !same {
                        dock.refresh(cx);
                    }
                });
            }
        })
        .detach();
    }

    /// What a click on the item at `ix` does.
    fn clicked(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(item) = self.items.get(ix) else {
            return;
        };
        // Every window of the app, for the click that puts it away: the taskbar minimizes the app,
        // not one of its windows.
        let windows = item.windows.clone();
        match model::click(item, system::foreground()) {
            Click::Activate(window) => system::activate(window),
            Click::Minimize => {
                for window in &windows {
                    system::minimize(*window);
                }
            }
            Click::Launch { target, shortcut } => {
                let _ = system::launch(&target, shortcut.as_deref());
            }
            Click::Nothing => {}
        }
        // The window that was raised or started is there a moment later, and with it the row.
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(AFTER_CLICK).await;
            let _ = this.update(cx, |dock, cx| dock.refresh(cx));
        })
        .detach();
    }

    /// The glass in the window, in the pixels the view draws in (device px over the scale).
    fn glass_in_window(&self) -> [f32; 4] {
        let [x, y, w, h] = self.place.glass_in_window();
        let scale = if self.scale > 0.0 { self.scale } else { 1.0 };
        [x / scale, y / scale, w / scale, h / scale]
    }
}

/// Reads the taskbar's pins now and then every [`PINS_EVERY`], on a thread of its own, and sends
/// each read: the dock takes the last one it was sent.
fn read_pins() -> flume::Receiver<Vec<Pinned>> {
    let (tx, rx) = flume::bounded(1);
    crate::explorer::spawn_thread("dock-pins", move || {
        loop {
            if tx.send(system::pinned()).is_err() {
                return;
            }
            std::thread::sleep(PINS_EVERY);
        }
    });
    rx
}

/// A picture GPUI can draw from what the platform layer read.
fn picture_of(thumbnail: arke_core::thumbs::Thumbnail) -> Option<Arc<RenderImage>> {
    let width = thumbnail.width;
    let height = thumbnail.height;
    let buffer = image::RgbaImage::from_raw(width, height, thumbnail.rgba)?;
    // a `Vec` of frames, as every other picture Arke makes of pixels (`media.rs`, `grain.rs`):
    // `RenderImage::new` takes `Into<SmallVec<[Frame; 1]>>`, which a `Vec` is and a bare `Frame`
    // is not
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

impl Render for Dock {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let [x, y, w, h] = self.glass_in_window();
        let scale = if self.scale > 0.0 { self.scale } else { 1.0 };
        let radius = layout::DEFAULT_RADIUS;
        let mut row: Vec<AnyElement> = Vec::with_capacity(self.items.len());
        for ix in 0..self.items.len() {
            let picture = self
                .items
                .get(ix)
                .and_then(|item| item.target.as_deref())
                .map(|target| target.display().to_string())
                .and_then(|key| self.icons.get(&key).cloned());
            // `.id` first: `on_click` is a stateful element's (an element without an id has no
            // state to keep a listener in), and the id is the item's place in the row.
            let mut cell = div()
                .id(ix)
                .flex_none()
                .size(px(layout::ICON_REST))
                .flex()
                .items_center()
                .justify_center()
                .on_click(
                    cx.listener(move |this: &mut Dock, _: &ClickEvent, _window, cx| {
                        this.clicked(ix, cx)
                    }),
                );
            cell = match picture {
                Some(picture) => cell.child(img(picture).size(px(layout::ICON_REST))),
                // a program whose picture could not be read: a plain tile, so the row keeps its
                // order and the click still works
                None => cell.child(
                    div()
                        .size(px(layout::ICON_REST - 8.0))
                        .rounded(px(10.0))
                        .bg(theme::tray()),
                ),
            };
            row.push(cell.into_any_element());
        }
        div().size_full().child(
            div()
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(w))
                .h(px(h))
                .rounded(px(radius))
                .bg(theme::overlay())
                .border_1()
                .border_color(theme::line())
                .flex()
                .flex_row()
                .items_center()
                .justify_center()
                .gap(px(layout::ICON_GAP))
                .px(px(layout::DOCK_PADDING))
                .children(row),
        )
    }
}
