// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The dock's window: where it goes on the screen, what it shows, and what a click on an icon
//! does. The geometry is `atheer_platform::dock::layout`, the hit area is `atheer_platform::dock::hit`
//! and the window's style is `atheer_platform::dock::system` (all ported from rustyfiles, MIT, see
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

use atheer_platform::dock::appbar;
use atheer_platform::dock::hit;
use atheer_platform::dock::layout::{self, Placement};
use atheer_platform::dock::model::{self, Click, Item, Pinned};
use atheer_platform::dock::preview;
use atheer_platform::dock::stay;
use atheer_platform::dock::system;
use atheer_platform::dock::taskbar;
use gpui::{
    AnimationExt as _, AnyElement, App, Bounds, ClickEvent, Context, IntoElement, MouseButton,
    MouseDownEvent, Point, Render, RenderImage, Window, WindowBackgroundAppearance, WindowBounds,
    WindowKind, WindowOptions, div, img, prelude::*, px, size,
};

use rust_i18n::t;

use crate::theme;

/// How often the row is read again while the dock is open: a program opened, closed or renamed
/// changes it. rustyfiles hears the shell's own events instead (`tasklist::watch`); the first
/// phase reads the row on a timer, which for a few dozen windows costs a millisecond.
const REFRESH: Duration = Duration::from_secs(2);

/// How often the dock looks at whether a window stands over it: often enough that a window moved
/// onto it takes it away at once, rare enough that the walk over the windows is nothing.
const WATCH_OVER: Duration = Duration::from_millis(200);

/// The shortest the dock is drawn, in design px, when the room above the taskbar cannot hold the
/// height the settings ask for: a dock that fits is better than one standing under the taskbar.
const MIN_HEIGHT: f32 = 24.;

/// How tall a line of the clock's text stands against its own size. The cell has to hold both of
/// its lines whatever the clock says: `23:59` and `12:59 PM` are the same two lines, and a line
/// carrying seconds is a wider one, not a taller one.
const CLOCK_LINE: f32 = 1.3;

/// How long after a click the row is read again: the window the click started or raised takes a
/// moment to be there.
const AFTER_CLICK: Duration = Duration::from_millis(500);

/// How often the taskbar's pins are read again: they change when the user pins or unpins
/// something, which is rare, and reading them is COM and a walk over their shortcuts.
const PINS_EVERY: Duration = Duration::from_secs(30);

/// How long the pointer rests on an icon before its preview appears: Windows' own taskbar waits
/// about this long, and a pointer crossing the dock on its way somewhere else shows nothing.
const HOVER_DELAY: Duration = Duration::from_millis(400);
/// The space between the three islands of a split dock, design px.
const ISLAND_SPACE: f32 = 12.0;
/// How far above the glass the preview's bottom edge stands, design px.
const PREVIEW_GAP: f32 = 8.0;
/// The mark under an open app's icon: how wide it is, how tall, and how far under the icon it
/// stands, design px. The dock says which apps are running the way the taskbar does, with a line
/// under the icon instead of a whole second row of labels.
/// How far the pointer's growth reaches, in cells: the icon under the pointer is the biggest and
/// the ones beside it take a part of it that fades to nothing this many icons away.
const MAGNIFY_REACH: f32 = 2.5;
/// How far the pointer's capsule stands off the icon: the ring's own edge, and the softer wash
/// behind it. Both are inside the bar's padding, so the capsule never leaves the glass.
const HALO_STAND: f32 = 5.0;
const HALO_SOFT: f32 = 8.0;
const RUNNING_WIDTH: f32 = 12.0;
const RUNNING_HEIGHT: f32 = 3.0;
const RUNNING_GAP: f32 = 5.0;
/// How long an app takes to grow into the row after it arrives: the app's own base transition
/// (`motion`'s 180 ms, which a crate outside `atheer-ui` cannot name), so a new icon comes in with
/// the same beat as every other surface.
const ARRIVE: Duration = Duration::from_millis(180);
/// How long a power command stays armed: a second click after this starts over rather than
/// shutting the machine down.
const ARMED_FOR: Duration = Duration::from_secs(5);
/// The side of a Start or power cell, design px: an icon's own, so the buttons stand in the row
/// as the icons do.
const BUTTON_SIDE: f32 = layout::ICON_REST;
/// How wide a power command cell is, design px: its word, and the same again for «click again».
const COMMAND_WIDTH: f32 = 96.0;

/// How often a full-screen application is looked for again while the dock is out of its way: the
/// shell's word that one is gone does not always come, and a dock that waited for it stayed gone.
const FULLSCREEN_EVERY: Duration = Duration::from_secs(1);
/// How often the dock is put back above the other topmost windows: the taskbar sliding in and out
/// is topmost too, and a window that came after the dock stood over it until something moved the
/// dock. No move, no resize, no activation: only the order.
const RAISE_EVERY: Duration = Duration::from_secs(3);
/// The frame the row is drawn at while something in it moves: 60 a second, the fastest the
/// compositor shows. The loop sleeps this long instead of its usual tick while an icon is
/// growing, and goes back to the tick when the row is at rest.
const FRAME: Duration = Duration::from_millis(16);

/// The dock's window and what it shows.
pub(crate) struct Dock {
    /// The window's handle, for everything the platform layer does to it.
    hwnd: isize,
    /// The window and the glass inside it, device px on the screen.
    place: Placement,
    /// The display's scale: device pixels per design pixel.
    scale: f32,
    /// The thickness of the strip the shell keeps for the dock, in device px, and zero when it
    /// keeps none. The shell is asked for it only when it changes: `ABM_SETPOS` re-lays out the
    /// work area, and asking on every step of a slider is what made a height or a gap reach the
    /// window late.
    strip: i32,
    /// The taskbar as it was when the strip was last asked for. A taskbar that goes away or comes
    /// back is one the strip is asked about again, and `None` is a session with no taskbar at all.
    strip_bar: Option<taskbar::State>,
    /// The row: the pinned apps, then the apps that are open.
    items: Vec<Item>,
    /// One picture per program, by its path.
    icons: HashMap<String, Arc<RenderImage>>,
    /// What the row was made of last time, so a refresh that finds the same changes nothing.
    seen: Vec<(isize, String)>,
    /// The taskbar's pins, read on a thread of their own and sent here (`read_pins`).
    pins: Vec<Pinned>,
    /// Whether the window is on the screen: it goes while a window stands over the glass and the
    /// pointer is elsewhere (`avoid`), and comes back when that window goes.
    shown: bool,
    /// How the settings have the dock: its size, where it stands, and what its bar is made of.
    look: Look,
    /// The palette the row was last drawn with ([`theme::look`]): the accent, the theme, the tint
    /// and the material are drawn from `theme::` and are no part of [`Look`], so a colour the user
    /// changes has to be seen by the tick that walks the screen. Without it the dock kept the
    /// colours it had until something else happened to repaint it.
    seen_palette: u32,
    /// Where the apps stand on the screen: the whole glass of a capsule, and the middle of a bar
    /// that fills the screen. The pointer and the preview are measured against it.
    apps_zone: layout::Rect,
    /// The clock's two lines as they are drawn now, so the minute turning is what redraws it.
    clock: (String, String),
    /// A full-screen application is up: the dock is out of the way and its strip is given back
    /// until the shell says the application is gone (`system::Note::Fullscreen`).
    fullscreen: bool,
    /// The preview's box on the screen, while one is up: it is part of the window and of the
    /// region, so the pointer can cross it and it is drawn (`preview::popup_at`).
    popup: Option<layout::Rect>,
    /// The item the pointer is on, and since when: the preview waits [`HOVER_DELAY`] on it.
    hover_since: Option<(usize, std::time::Instant)>,
    /// The preview on the screen now.
    showing: Option<Showing>,
    /// The bars the dock is made of: one, or three when the theme splits it.
    bars: Vec<Bar>,
    /// Whether the window has been placed where it belongs at least once. A window that has not
    /// is still at the corner GPUI made it in, and showing it there is a dock that flashes at the
    /// screen's top left corner before it is anywhere near the bottom.
    placed: bool,
    /// A placement `fit` worked out and has not put on the window yet: the move waits for the next
    /// turn of the loop (see `apply_place`), because the shell answers a `SetWindowPos` on the
    /// spot and a move made from inside a click re-enters gpui mid-borrow.
    wanted: Option<Placement>,
    /// Where the row is drawn from: the window and the glass `fit` last worked out. Kept here as
    /// well as in [`Self::wanted`] because a frame can be drawn between the two — `fit` has the new
    /// bars at once and the window only takes them on the next turn of the loop — and a bar drawn
    /// against the previous window's corner is a bar in the wrong place, cut at the window's edge.
    drawn: Placement,
    /// A change in whether the dock should be shown, waiting to hold long enough to be acted on
    /// (`stay::settled`): what stops the dock blinking when the screen answers differently from
    /// one tick to the next.
    pending: Option<(bool, std::time::Instant)>,
    /// The icons that grow under the pointer, and the bar that swells with them: the same spring
    /// the sidebar's icons grow with ([`crate::motion::Swell`]), so the dock moves the way the rest of
    /// Atheer does rather than jumping from one size to the other.
    swell: crate::motion::Swell,
    /// The key the bar's own swell is kept under in [`Self::swell`].
    bar_key: gpui::SharedString,
    /// Where the pointer is across the row, in design px from the row's start edge, and `None`
    /// when it is not on the dock: an icon's size is a function of this, not of which icon the
    /// pointer happens to be over.
    pointer: Option<f32>,
    /// The cell the pointer is over: the icon there is drawn at the setting's full strength and
    /// the ones beside it at a part of it. The whole cell, not the pixel: the curve is read from
    /// this, so moving the pointer inside one icon changes nothing that has to be measured again,
    /// and only crossing into the next icon does.
    hovered: Option<usize>,
    /// [`Self::pointer`] as the last frame was drawn with: the loop sleeps while they are equal,
    /// so a still pointer costs nothing and a moving one is a frame per move.
    painted_pointer: Option<f32>,
    /// Whether the pointer is on the dock now: the bar swells while it is, and settles back when
    /// it goes.
    hovering: bool,
    /// When each app that has just arrived in the row arrived, by its icon key: it grows into its
    /// place over [`ARRIVE`] instead of appearing at its size (`entrance`).
    arrived: HashMap<String, std::time::Instant>,
    /// When a full-screen application was last looked for, while the dock is out of its way.
    checked: Option<std::time::Instant>,
    /// When the dock was last put back above the other topmost windows.
    raised: Option<std::time::Instant>,
    /// Whether the power button is open: the row then carries its three commands instead of it.
    power_open: bool,
    /// The command whose second click is waited for, and since when: a shut-down is never one
    /// click away.
    armed: Option<(crate::settings::DockSlot, std::time::Instant)>,
    /// The thread that draws a window's picture, and where its answers come back. `PrintWindow`
    /// waits on the window it asks, and a window that does not answer held the dock's own thread:
    /// the dock stopped drawing, and a window that stopped answering is one Windows greys out. The
    /// picture is therefore asked for here and read when it comes (`step`).
    shots: Option<std::sync::mpsc::Sender<(isize, u32, u32)>>,
    shots_back: Option<std::sync::mpsc::Receiver<(isize, Option<atheer_core::thumbs::Thumbnail>)>>,
}

/// An icon being dragged along the row: which one, and what it looks like, so the picture under the
/// pointer is the app itself rather than an empty box.
#[derive(Clone)]
pub(crate) struct DraggedApp {
    ix: usize,
    name: String,
    picture: Option<std::sync::Arc<gpui::RenderImage>>,
}

/// What a right click on an icon offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MenuChoice {
    /// Bring the app's window forward, or start it when nothing of it is open.
    Open,
    /// Put every window of it away, as a click on its taskbar button does.
    Hide,
    /// Close every window of it.
    Close,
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
    // Atheer's windows, not a program of its own).
    let _ = handle.update(cx, |_, window, _| window.remove_window());
}

/// How often the dock checks that it is still there.
const DOG_EVERY: Duration = Duration::from_secs(2);

/// Keeps the dock alive, and never leaves a machine with no bar at all.
///
/// Every [`DOG_EVERY`] it asks whether a dock the settings ask for is open, and opens it again
/// when it is not: a window that was closed by something else, a start that came before the
/// settings had loaded, a shell that took the window away. A dock that cannot be opened at all
/// gives the Windows taskbar back ([`crate::dock_taskbar::put_back`]) — the worst case is then the
/// bar the machine started with, which is what the user can still work in, not a screen with
/// neither.
///
/// What it cannot see is a dock whose window is open but whose thread has stopped answering: that
/// one is Windows' own "not responding", and the answer to it is a second process watching this
/// one, which is not this.
pub(crate) fn watch_dog(cx: &mut App) {
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(DOG_EVERY).await;
            let wanted = cx.update(|cx| {
                crate::settings::SettingsStore::global(cx)
                    .read(cx)
                    .settings
                    .dock_on
            });
            if !wanted {
                continue;
            }
            if cx.update(|cx| is_open(cx)) {
                continue;
            }
            log::warn!("dock: it is not open and the settings ask for it; opening it again");
            cx.update(|cx| set_open(true, cx));
            if !cx.update(|cx| is_open(cx)) {
                log::error!("dock: it could not be opened again; the Windows taskbar goes back");
                cx.update(|cx| crate::dock_taskbar::put_back());
            }
        }
    })
    .detach();
}

/// Whether the dock's window is open now, so the taskbar knows if there is a dock to make room
/// for. UI thread.
#[must_use]
pub(crate) fn is_open(cx: &mut App) -> bool {
    cx.default_global::<Open>().0.is_some()
}

/// What a right click on the icon at `ix` offers, and where its list stands on the screen: over
/// that icon, on the same edge the row is drawn from. `None` while the dock has no window, and for
/// a place in the row that holds no app.
pub(crate) fn menu_at(ix: usize, cx: &mut App) -> Option<(Bounds<gpui::Pixels>, Vec<MenuChoice>)> {
    let Some(handle) = cx.default_global::<Open>().0 else {
        log::warn!("dock menu: no dock window is open, so item {ix} has no list");
        return None;
    };
    handle
        .update(cx, |dock, window, _| {
            let Some(item) = dock.items.get(ix) else {
                log::warn!("dock menu: item {ix} is not in the row");
                return None;
            };
            let Some(row) = dock.row_items().iter().position(|slot| *slot == Some(ix)) else {
                log::warn!("dock menu: item {ix} stands in no row of the bar");
                return None;
            };
            let sizes = if dock.look.full_width {
                vec![dock.icon_side(); dock.items.len()]
            } else {
                dock.sizes()
            };
            let Some(screen) = dock.screen() else {
                log::warn!("dock menu: the dock's window has no screen to place a list on");
                return None;
            };
            let mut rows = vec![MenuChoice::Open];
            if !item.windows.is_empty() {
                rows.push(MenuChoice::Hide);
                rows.push(MenuChoice::Close);
            }
            // The list is as tall as the rows it holds, and as wide as one name.
            let menu_size = (
                layout::px(crate::dock_menu::WIDTH, dock.scale).max(1) as u32,
                layout::px(crate::dock_menu::height(rows.len()), dock.scale).max(1) as u32,
            );
            let at = preview::popup_at(
                dock.apps_zone,
                row,
                &sizes,
                dock.scale,
                menu_size,
                crate::dock_menu::gap(),
                screen.monitor,
                atheer_ui::direction::is_rtl(),
            );
            // The window is placed in the screen's own pixels, not the dock window's: the list is
            // a window of its own, and where it stands is where it stands on the desktop.
            let scale = window.scale_factor();
            let bounds = Bounds::new(
                Point::new(px(at.left as f32 / scale), px(at.top as f32 / scale)),
                size(
                    px((at.right - at.left) as f32 / scale),
                    px((at.bottom - at.top) as f32 / scale),
                ),
            );
            Some((bounds, rows))
        })
        .ok()
        .flatten()
}

/// Carries out what was chosen for the icon at `ix`. UI thread.
pub(crate) fn menu_chose(ix: usize, choice: MenuChoice, cx: &mut App) {
    let Some(handle) = cx.default_global::<Open>().0 else {
        return;
    };
    let _ = handle.update(cx, |dock, _, cx| {
        let Some(item) = dock.items.get(ix) else {
            return;
        };
        let windows = item.windows.clone();
        match choice {
            MenuChoice::Open => match windows.first() {
                Some(window) => system::activate(*window),
                None => dock.clicked(ix, cx),
            },
            MenuChoice::Hide => {
                for window in &windows {
                    system::minimize(*window);
                }
            }
            MenuChoice::Close => {
                for window in &windows {
                    system::close(*window);
                }
            }
        }
        // The row a moment later: a window closed or started is a row that changed.
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(AFTER_CLICK).await;
            let _ = this.update(cx, |dock, cx| dock.refresh(cx));
        })
        .detach();
    });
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
        // Acrylic, asked for once, here: the bar shows the desktop behind it and Windows blurs
        // it. It is set at creation and never asked for again — a window whose material changes
        // while it is up is a window Windows rebuilds, and that is the white-then-black flash.
        // Whether this window type takes it is a question only a Windows machine answers: the
        // dock's window has no redirection bitmap (its pixels are DirectComposition's,
        // `island::adopt`), and the accent a backdrop is drawn with may have nothing to sit
        // behind. `dock_styles` logs what the window actually is.
        window_background: WindowBackgroundAppearance::AcrylicBackdrop,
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
        // The window pictures: asked for on this thread, drawn on another, read on the loop. A
        // window that never answers costs the dock a preview, not its thread.
        let (ask, asks) = std::sync::mpsc::channel::<(isize, u32, u32)>();
        let (answers, back) =
            std::sync::mpsc::channel::<(isize, Option<atheer_core::thumbs::Thumbnail>)>();
        std::thread::Builder::new()
            .name("dock-shot".to_owned())
            .spawn(move || {
                while let Ok((window, w, h)) = asks.recv() {
                    let shot = system::window_shot(window, w, h);
                    if answers.send((window, shot)).is_err() {
                        return;
                    }
                }
            })
            .ok();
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
            shown: true,
            look: Look {
                width: 0.0,
                height: layout::MIDDLE_HEIGHT,
                gap: layout::MARGIN_BOTTOM,
                radius: layout::DEFAULT_RADIUS,
                magnify: 1.0,
                start: true,
                search: true,
                calendar: true,
                date: true,
                align: crate::settings::DockAlign::Center,
                across: layout::Across::Middle,
                glass: crate::settings::DockTheme::Follow,
                opacity: 100,
                full_width: false,
                order: vec![
                    crate::settings::DockSlot::Apps,
                    crate::settings::DockSlot::Clock,
                ],
                split: crate::settings::DockSplit::One,
                parts: crate::settings::DockParts::default(),
            },
            seen_palette: theme::look(),
            apps_zone: layout::Rect::default(),
            clock: clock_now(),
            fullscreen: false,
            strip: 0,
            strip_bar: None,
            popup: None,
            hover_since: None,
            showing: None,
            bars: Vec::new(),
            placed: false,
            wanted: None,
            drawn: Placement {
                window: layout::Rect::default(),
                glass: layout::Rect::default(),
            },
            pending: None,
            swell: crate::motion::Swell::default(),
            bar_key: "dock-bar".into(),
            pointer: None,
            hovered: None,
            painted_pointer: None,
            hovering: false,
            arrived: HashMap::new(),
            checked: None,
            raised: None,
            power_open: false,
            armed: None,
            shots: Some(ask),
            shots_back: Some(back),
        };
        if hwnd == 0 {
            log::error!("the dock's window has no handle to work with");
            return dock;
        }
        if !system::adopt(hwnd) {
            log::error!("the dock's window could not be made an island");
        }
        // An appbar from the start: the strip is asked for in `fit`, and the shell's answer is
        // what keeps a maximised window from opening under the dock.
        if !system::register(hwnd) {
            log::warn!("the dock's window could not be registered as an app bar");
        }
        // The strip has a window now, so the taskbar's request can name it: the one `put_aside`
        // sent went out before this window existed.
        crate::dock_taskbar::name_window(hwnd);
        dock.refresh(cx);
        dock.relayout(cx);
        // The window is shown by the placement `relayout` asked for, once the loop applies it: a
        // window at the corner it was made in is worse than no dock.
        dock.watch(cx);
        // Files dropped on the glass go on the shelf: the window answers the drop itself, before
        // it becomes a click. The bar is shown, hidden and resized under a drag, so an element's
        // hit box is not something a drop can be made to depend on.
        {
            let dock = cx.entity();
            window.on_file_drop(move |paths, _window, cx| {
                let paths = paths.paths().to_vec();
                log::info!("dock: a drop arrived with {} path(s)", paths.len());
                let _ = dock.update(cx, |this, cx| this.dropped(paths, cx));
            });
        }

        dock
    }

    /// The monitor the dock stands on: the one the taskbar is on until it has been placed once,
    /// and the one it stands on after that. The window GPUI makes stands at the desktop's top
    /// left corner, and the monitor nearest to that corner on a desktop with two side by side is
    /// the left-hand one: measured from there the dock was centred on the wrong screen and stayed
    /// on it for good, whatever the setting said.
    fn screen(&self) -> Option<system::Screen> {
        if self.placed {
            system::screen(self.hwnd)
        } else {
            system::screen_primary(self.hwnd)
        }
    }

    /// The glass's height as it is drawn: the height the user chose, always. The icons grow over
    /// it rather than the bar growing under them — a bar that changed height under the pointer
    /// moved the whole row up with it, and that rise was the only thing anyone saw move.
    fn drawn_height(&self) -> f32 {
        self.look.height
    }

    /// The key an app's icon is kept under, by its place in the row: `None` past the row.
    fn key_at(&self, ix: usize) -> Option<String> {
        self.items
            .get(ix)
            .map(|item| Self::icon_key(item, item.windows.first().copied()))
    }

    /// How much of its side an app is drawn at while it arrives in the row: nothing at first, its
    /// whole side once [`ARRIVE`] has passed, eased out on the way. An app that was in the
    /// row before is drawn at its side at once, and so is everything when the system asks for no
    /// motion.
    /// How much bigger than its rest size the icon at `ix` is drawn: `1.0` for no growth, and the
    /// setting's strength on the cell the pointer is over, fading by a cosine to nothing
    /// [`MAGNIFY_REACH`] cells away. The setting at 100 % is exactly no growth.
    ///
    /// It is read from the cell the pointer is over, never from the pixel: the row's widths change
    /// when the pointer crosses into another icon, and nowhere else, so a move inside one icon
    /// costs no measuring and no window at all.
    fn magnify_factor(&self, ix: usize) -> f32 {
        let strength = self.look.magnify;
        if !(strength > 1.0) {
            return 1.0;
        }
        let Some(hovered) = self.hovered else {
            return 1.0;
        };
        let cells = (ix as f32 - hovered as f32).abs();
        let curve = layout::falloff(cells, MAGNIFY_REACH);
        1.0 + (strength - 1.0) * curve
    }

    fn entrance(&self, ix: usize) -> f32 {
        let Some(key) = self.key_at(ix) else {
            return 1.0;
        };
        let Some(at) = self.arrived.get(&key) else {
            return 1.0;
        };
        let t = at.elapsed().as_secs_f32() / ARRIVE.as_secs_f32();
        if t >= 1.0 {
            return 1.0;
        }
        crate::motion::ease_out(t)
    }

    /// Puts the window where the row says it goes, and makes its region the glass: from then on
    /// the pointer is the dock's only over the glass, and reaches the taskbar everywhere else.
    /// A display at another scale is a new size for the pictures too, so the row is read again.
    fn relayout(&mut self, cx: &mut Context<Self>) {
        let Some(screen) = self.screen() else {
            return;
        };
        let rescale = (screen.scale - self.scale).abs() > 0.01;
        self.scale = screen.scale;
        self.fit(&screen, dock_look(cx), cx);
        if rescale {
            // the pictures were read for the old scale's pixels
            self.icons.clear();
            self.refresh(cx);
        } else {
            cx.notify();
        }
    }

    /// Files dropped on the dock go on the shelf: it keeps the path and moves nothing, so a drop
    /// never touches the file itself, and the bar says how many arrived.
    fn dropped(&mut self, paths: Vec<std::path::PathBuf>, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        let targets: Vec<(std::path::PathBuf, bool)> = paths
            .into_iter()
            .map(|path| {
                let dir = path.is_dir();
                (path, dir)
            })
            .collect();
        let added = crate::shelf::ShelfStore::global(cx).update(cx, |s, cx| s.add(targets, cx));
        log::info!("dock: {} dropped item(s) went on the shelf", added);
        cx.notify();
    }

    /// A middle click on an app: another copy of it. The taskbar opens one for a program that
    /// takes one, and so does this; a program that keeps a single copy brings its window forward
    /// instead, which is what the program itself does with a second start.
    fn middle(&mut self, ix: usize, _cx: &mut Context<Self>) {
        let Some(item) = self.items.get(ix) else {
            return;
        };
        let Some(target) = item.target.clone() else {
            return;
        };
        let shortcut = item.shortcut.clone();
        // Off the UI thread, for `clicked`'s reason: the shell pumps this thread's messages while
        // it works.
        crate::explorer::spawn_thread("dock-launch", move || {
            let _ = system::launch(&target, shortcut.as_deref());
        });
    }

    /// Puts the window and its region where the row says: the glass is as wide as the items in it
    /// (or the width the user chose), so a program opened or closed moves and resizes both, and
    /// the height, the gap under it and the side it stands on are the settings' (`dock_look`).
    fn fit(&mut self, screen: &system::Screen, look: Look, cx: &mut Context<Self>) {
        // The look is kept, not copied: it holds the row's order (`Vec<DockSlot>`), which a `Copy`
        // type cannot.
        self.look = look;
        let sizes = self.sizes();
        // The row's own width, which the glass has to hold. A width the user set is the narrowest
        // the glass goes, never one that leaves icons standing outside it: the window's region
        // ends with the glass, so everything past its edges was not drawn at all, and the row read
        // as four or five icons in a capsule with the rest cut off.
        let needed = layout::middle_width(&sizes, 0);
        // The width the user set is the width, not the narrowest the glass goes: a value under the
        // row used to be raised to the row's own width and the slider then did nothing at all until
        // it passed it. What does not fit shrinks the icons (`icon_side`), and past the smallest an
        // icon is drawn the row is what the glass cuts.
        let width = if self.look.width > 0.0 {
            self.look.width
        } else {
            needed
        };
        // Across the monitor, not the work area: a taskbar on a side makes the work area narrower
        // than the screen, and centring on it would leave the dock off the screen's middle.
        // The strip the shell is asked to keep for the dock: its own height and the gap under it,
        // across the monitor. The shell takes it out of every window's work area, which is what
        // makes a maximised window end above the dock instead of under it.
        let thickness = layout::px(self.look.height + self.look.gap, screen.scale);
        let band = appbar::wanted(screen.monitor, appbar::Edge::Bottom, thickness);
        // The taskbar as it is now. A taskbar that is hidden or gone reserves nothing, and a work
        // area that still ends at its old line is the line it left behind, not a taskbar the dock
        // can stand on. Hiding it from the settings left the dock hanging above an edge that was
        // no longer there, and nothing in the work area could say so: the strip this dock keeps is
        // taken out of the work area too, so both answers looked the same.
        let bar_now = taskbar::state();
        let bar_away = bar_now.is_none_or(|state| state.hidden);
        // The lowest line the dock may reach: the taskbar's own top while it shows, and the
        // screen's edge when it does not. The shell's work area leaves out the taskbar **and** the
        // strip this dock keeps, so the strip given back here leaves the taskbar's line — not the
        // screen's. Standing on the screen's edge was what put the dock under the taskbar and cut
        // the icons along its bottom. The strip is the one already kept, so the line is known
        // without asking the shell again and the window still moves before it is placed.
        let floor = layout::floor(screen.work, self.strip, screen.monitor, bar_away);
        // The work area to stand on: the shell's own, ending at that line. Without the strip given
        // back, every layout would find the work area shorter than the last one and climb.
        let work = layout::Rect::new(screen.work.left, screen.work.top, screen.work.right, floor);
        // The height the room can hold: one the settings ask for that would reach past that line
        // is cut to fit, so a small screen gets a shorter dock rather than one under the taskbar.
        // The setting itself is left alone.
        let room = (floor - screen.work.top) as f32 / screen.scale.max(0.01);
        let height = self
            .drawn_height()
            .min((room - self.look.gap).max(MIN_HEIGHT));
        // The strip is kept for the dock so other windows end above it. The shell is asked only
        // when the strip is a different one from the strip it is already keeping, or when the
        // taskbar changed under it: a strip left where a hidden taskbar's line was keeps every
        // maximised window ending above nothing, and the dock with it.
        if !self.fullscreen && (self.strip != thickness || self.strip_bar != bar_now) {
            match system::reserve(self.hwnd, band) {
                Some(_) => {
                    self.strip = thickness;
                    self.strip_bar = bar_now;
                }
                None => log::warn!("dock: the shell would not keep the strip {band:?}"),
            }
        }
        // The bars: one that fills the screen, one as wide as its row, or the three a theme's
        // `split` asks for, each as wide as what it holds.
        let across = layout::across_area(screen.monitor, work);
        let bars: Vec<Bar> = if self.look.full_width {
            // The bar takes the screen from edge to edge, so the width the user chose and the
            // side it stands on have nothing to say about it: where the slots stand inside is
            // the row's business, and a theme's split is three bars of a row, not of a screen.
            vec![Bar {
                slots: self.row_slots(),
                glass: layout::island_full(across, screen.scale, height, self.look.gap),
            }]
        } else {
            match self.look.split {
                crate::settings::DockSplit::One => {
                    let glass = layout::island_at(
                        across,
                        screen.scale,
                        width,
                        height,
                        self.look.gap,
                        self.look.across,
                    );
                    vec![Bar {
                        slots: self.row_slots(),
                        glass,
                    }]
                }
                crate::settings::DockSplit::Three => {
                    let mut groups = [
                        self.look.parts.start.clone(),
                        self.look.parts.center.clone(),
                        self.look.parts.end.clone(),
                    ];
                    // The Start and power buttons stand at the two ends of a split dock's row as
                    // they do in a single bar, unless the theme put them in an island itself.
                    if self.look.start {
                        if !groups
                            .iter()
                            .any(|g| g.contains(&crate::settings::DockSlot::Start))
                        {
                            groups[0].insert(0, crate::settings::DockSlot::Start);
                        }
                        if !groups
                            .iter()
                            .any(|g| g.contains(&crate::settings::DockSlot::Power))
                        {
                            groups[2].push(crate::settings::DockSlot::Power);
                        }
                    }
                    // The three commands of an open power button are part of the row, wherever
                    // the theme put the button: they follow it into its island.
                    if self.power_open {
                        for group in &mut groups {
                            if let Some(ix) = group
                                .iter()
                                .position(|s| *s == crate::settings::DockSlot::Power)
                            {
                                group.splice(
                                    ix + 1..ix + 1,
                                    [
                                        crate::settings::DockSlot::Shutdown,
                                        crate::settings::DockSlot::Restart,
                                        crate::settings::DockSlot::Sleep,
                                    ],
                                );
                            }
                        }
                    }
                    let widths = groups
                        .each_ref()
                        .map(|slots| layout::middle_width(&self.sizes_of(slots), 0));
                    let islands = layout::islands_at(
                        across,
                        screen.scale,
                        widths,
                        height,
                        self.look.gap,
                        ISLAND_SPACE,
                        self.look.across,
                    );
                    groups
                        .into_iter()
                        .zip(islands)
                        .filter_map(|(slots, glass)| glass.map(|glass| Bar { slots, glass }))
                        .collect()
                }
            }
        };
        // What the dock covers as a whole: the bars together, and where the preview and the
        // window are measured from.
        let glass = bars
            .iter()
            .map(|bar| bar.glass)
            .reduce(layout::union)
            .unwrap_or_default();
        let place = layout::placement(glass, screen.monitor, screen.scale);
        // Where the apps stand and how wide each is: the whole glass of a capsule, and the middle
        // of a bar that fills the screen (the row's other slots stand at its left, the clock at
        // its right). The preview and the pointer are measured against this, not the whole bar.
        let apps: Vec<f32> = std::iter::repeat_n(self.icon_side(), self.items.len()).collect();
        self.apps_zone = if self.look.full_width {
            let middle = layout::px(layout::middle_width(&apps, 0), screen.scale);
            layout::Rect::from_xywh(
                glass.left + (glass.width() - middle) / 2,
                glass.top,
                middle,
                glass.height(),
            )
        } else {
            glass
        };
        // The preview stands over the glass, and the window has to hold it too: it grows upward
        // while a preview is up and shrinks back when it goes.
        let popup = self.showing.as_ref().map(|showing| {
            preview::popup_at(
                self.apps_zone,
                showing.row,
                if self.look.full_width { &apps } else { &sizes },
                screen.scale,
                showing.size,
                PREVIEW_GAP,
                screen.monitor,
                atheer_ui::direction::is_rtl(),
            )
        });
        // The window is the bar and its own margin, whatever is showing: on Windows 10 the blur
        // fills the window and ignores its region, so a window taller than the bar was a band of
        // acrylic standing over the desktop with nothing in it. The preview draws in a window of
        // its own (`crate::dock_preview`), so this one is the bar's height at all times.
        let window = place.window;
        // Where it went and what it was measured from: the one line that says whether a dock in
        // the wrong place is the screen's rectangle or the scale (`system::screen`).
        // One line that answers "why is it there": the rectangles it was measured from, the width
        // the row asked for and the width it got, and the side it was told to stand on. A dock at
        // the screen's left edge with a row wider than the work area is the row, not the side.
        // The same line also carries what a report from a machine this cannot be run on needs:
        // the place the settings ask for, the height and the gap the dock drew with (the height
        // after the room above the taskbar cut it), the width the row needs against the width the
        // capsule got, how many icons the row holds, and whether the clock is one of its slots.
        log::debug!(
            "dock: work {:?} monitor {:?} floor {} scale {} place {:?} across {:?} gap {} height {} height_asked {} row {} width_asked {} full {} glass {:?} window {:?} icons {} running {} windows {} clock {} clock_text {:?} side {} slots {:?}",
            screen.work,
            screen.monitor,
            floor,
            screen.scale,
            crate::settings::SettingsStore::global(cx)
                .read(cx)
                .settings
                .dock_place,
            self.look.across,
            self.look.gap,
            height,
            self.look.height,
            layout::middle_width(&sizes, 0),
            self.look.width,
            self.look.full_width,
            place.glass,
            place.window,
            self.items.len(),
            // Whether the running apps were read and matched: an item whose app has a window
            // counts here, and the windows themselves are added up beside it. Both zero with apps
            // open on the screen means the row was built without them (`merge`), not that the dock
            // drew them wrong.
            self.items.iter().filter(|item| item.is_running()).count(),
            self.items
                .iter()
                .map(|item| item.windows.len())
                .sum::<usize>(),
            self.look.order.contains(&crate::settings::DockSlot::Clock),
            self.clock,
            self.icon_side(),
            self.look.order
        );
        // The preview draws in a window of its own, so it is put up and taken down here, where the
        // box it goes in is worked out. Nothing about this touches the bar's window.
        match (self.showing.as_ref(), popup) {
            (Some(showing), Some(at)) => crate::dock_preview::show(
                cx,
                at,
                screen.scale,
                showing.row,
                showing.shot.clone(),
                showing.icon.clone(),
                showing.caption.clone(),
            ),
            _ => crate::dock_preview::close(cx),
        }
        // Nothing moved: the window is where it belongs and the region is the one it has. Placing
        // it again would be a `SetWindowPos` and a region call per tick, which is work nobody asked
        // for and, on a machine that redraws the frame, a dock that flickers.
        let same_bars = bars.len() == self.bars.len()
            && bars
                .iter()
                .zip(self.bars.iter())
                .all(|(now, before)| now.glass == before.glass && now.slots == before.slots);
        if self.wanted.is_none()
            && window == self.place.window
            && same_bars
            && self.popup == popup
            && !self.bars.is_empty()
        {
            self.place.glass = glass;
            return;
        }
        // The window is not moved here: `SetWindowPos` is answered on the spot (a move and a
        // resize arrive before it returns), and the callers of `fit` include a click and the
        // window's own procedure, where gpui is already holding its borrow — the frames it was
        // drawing were dropped and the dock kept showing an older one (`RefCell already borrowed`,
        // `handling move`, `drawing and presenting frame`). The placement is kept and applied on
        // the next turn of the loop, where nothing is mid-borrow.
        self.bars = bars;
        self.popup = popup;
        self.wanted = Some(Placement { window, glass });
        self.drawn = Placement { window, glass };
        let entity = cx.entity();
        cx.defer(move |cx| {
            entity.update(cx, |dock, cx| dock.apply_place(cx));
        });
    }

    /// Tells GPUI the size of the window it draws in, when the shell has made it another one.
    /// Deferred: resizing sends the window a message about its new size, and that must not arrive
    /// in the middle of the frame this is read from.
    fn fit_view(&self, window: &mut Window, cx: &mut Context<Self>) {
        let scale = if self.scale > 0.0 { self.scale } else { 1.0 };
        let want = size(
            px(self.drawn.window.width() as f32 / scale),
            px(self.drawn.window.height() as f32 / scale),
        );
        if f32::from(want.width) < 1.0
            || f32::from(want.height) < 1.0
            || window.bounds().size == want
        {
            return;
        }
        window.defer(cx, move |window, _| window.resize(want));
    }

    /// Puts the window where `fit` decided it goes and makes its region the glass: the placement
    /// the loop was handed, once. A move asked for from an event is applied here instead of there
    /// (see `fit`), so the shell's answer to it never lands inside a borrow gpui already holds.
    fn apply_place(&mut self, cx: &mut Context<Self>) {
        let Some(placed) = self.wanted.take() else {
            return;
        };
        if self.hwnd == 0 {
            // No window to put it in yet: the placement is kept for the turn that has one.
            self.wanted = Some(placed);
            return;
        }
        let window = placed.window;
        let glass = placed.glass;
        let was_placed = self.placed;
        self.placed = system::place(self.hwnd, window);
        if !self.placed {
            // The shell did not take it: a taskbar that moved, a strip it is still re-laying out.
            // The placement goes back so the next turn of the loop asks again — taking it and
            // dropping it left the dock unplaced with nothing left to place it, and it stayed
            // gone until it was switched off and on again.
            self.wanted = Some(placed);
            if was_placed {
                // Said once, on the way in: a shell that refuses every turn would fill the log.
                log::warn!("the dock's window could not be placed at {window:?}");
            }
            return;
        }
        // What the shell did with it: a rectangle it took is the dock where it was asked to be, and
        // one it answered with something else (a bar holding the edge, a screen that is not the one
        // it was measured from) is the dock in the wrong place for a reason this line names. The
        // client area is the one to compare with: a tool window carries Windows' invisible resize
        // border, so its own rectangle is a few pixels larger on every side but the top even when
        // the placement is exact — that is the border the frame insets take off again, not a dock
        // that missed. The outer is printed beside it for the record.
        log::info!(
            "dock: asked {window:?} took {:?} outer {:?}",
            system::window_client(self.hwnd),
            system::window_rect(self.hwnd)
        );
        // The view GPUI lays the row out in is the one the window was made in — 320 x 110 in
        // `open_window` — until it is told otherwise: the dock's window is sized here, by the
        // shell, and nothing told GPUI. A view smaller than the window draws the row in a box too
        // small for it, so the bar is cut at that box's edge, its apps stand outside it and read as
        // gone, and a bar that fills the screen is a sliver at the window's left. Told in `render`,
        // deferred to the turn after the frame (`place` never runs from inside one).
        // At rest no icon stands out of the glass, so the glass is the whole region; the icons are
        // what the magnification (the next phase) adds to it.
        let radius = layout::px(self.look.radius, self.scale) as f32;
        // The room an icon grown under the pointer takes past the glass, on both sides and above.
        // The row is allowed to stand out of the bar, and a region cut to the glass would clip the
        // icon under the pointer and the ones beside it. Only while the pointer is on the dock: at
        // rest nothing stands out, and a region wider than the bar takes clicks the desktop owns.
        // Nothing stands out of the glass any more: the icon under the pointer gets a halo drawn
        // inside its own cell, so the region is the bar's and the desktop keeps its own clicks.
        let room = 0.0;
        let mut parts: Vec<hit::Part> = Vec::new();
        for bar in &self.bars {
            let bar_in_window = [
                (bar.glass.left - window.left) as f32 - room,
                (bar.glass.top - window.top) as f32 - room,
                bar.glass.width() as f32 + 2.0 * room,
                bar.glass.height() as f32 + room,
            ];
            parts.extend(hit::parts(
                bar_in_window,
                radius,
                &[],
                window.width(),
                window.height(),
            ));
        }
        let boxes: Vec<[f32; 4]> = self
            .popup
            .map(|p| {
                [
                    (p.left - window.left) as f32,
                    (p.top - window.top) as f32,
                    p.width() as f32,
                    p.height() as f32,
                ]
            })
            .into_iter()
            .collect();
        parts.extend(hit::parts(
            [0.0, 0.0, 0.0, 0.0],
            radius,
            &boxes,
            window.width(),
            window.height(),
        ));
        system::set_region(self.hwnd, &parts);
        self.place = placed;
        // A full-screen application keeps the dock out of the way until the shell says it is gone.
        if self.shown && !self.fullscreen {
            system::set_visible(self.hwnd, true);
        }
        cx.notify();
    }

    /// The side an icon is drawn at: what the glass's height holds after its padding, and never
    /// more than the width the user chose can hold for the whole row. A width narrower than the
    /// row makes the icons smaller rather than being ignored until it grows past the row, which is
    /// what a width below the row's own width used to do. [`layout::ICON_MIN`] is the floor: a
    /// width too narrow for even that keeps the floor and the glass cuts the row.
    fn icon_side(&self) -> f32 {
        let by_height = layout::icon_side(self.look.height);
        // A bar that fills the screen is as wide as the screen: the width the user chose has
        // nothing to say about the icons' side there.
        if self.look.full_width || self.look.width <= 0.0 {
            return by_height;
        }
        let (others, others_width) = self
            .row_slots()
            .iter()
            .filter_map(|slot| item_width(*slot))
            .fold((0usize, 0.0f32), |(count, width), slot_width| {
                (count + 1, width + slot_width)
            });
        layout::side_within(
            self.look.width,
            self.items.len(),
            others,
            others_width,
            by_height,
        )
    }

    /// The design width of everything in the row, in the order it is drawn: an app's width for
    /// each app where the apps stand, and an item's own where it does.
    fn sizes(&self) -> Vec<f32> {
        self.sizes_of(&self.row_slots())
    }

    /// The design width of everything these slots hold, in the order they are drawn.
    fn sizes_of(&self, slots: &[crate::settings::DockSlot]) -> Vec<f32> {
        let mut sizes = Vec::with_capacity(self.items.len() + slots.len());
        for slot in slots {
            match slot {
                crate::settings::DockSlot::Apps => {
                    // The row is measured at the width its icons settle at, never at the width they
                    // are drawn at while they arrive. The entrance is the icon's own — it grows and
                    // fades in — and measuring the row by it made every arrival widen the bar and
                    // slide every icon beside it: the whole row moved, which is what read as two
                    // icons animating at once. `entrance` still draws the icon; it no longer
                    // decides the layout.
                    let side = self.icon_side();
                    // The icon under the pointer is bigger, and the ones beside it take a part of
                    // it: the row is laid out with those widths, so an icon pushes its neighbours
                    // aside instead of standing over them.
                    sizes.extend((0..self.items.len()).map(|ix| side * self.magnify_factor(ix)));
                }
                other => {
                    if let Some(width) = item_width(*other) {
                        sizes.push(width);
                    }
                }
            }
        }
        sizes
    }

    /// Redraws when the palette changes: the accent, the theme, the tint or the material. The row
    /// takes every colour it has from `theme::`, which is no part of [`Look`], so without this a
    /// colour the user picked reached the dock only when something else repainted it.
    fn tick_palette(&mut self, cx: &mut Context<Self>) {
        let palette = theme::look();
        if palette != self.seen_palette {
            self.seen_palette = palette;
            cx.notify();
        }
    }

    /// Redraws when the clock's minute turns: it is the only thing on the dock that changes on
    /// its own.
    fn tick_clock(&mut self, cx: &mut Context<Self>) {
        if !self.look.order.contains(&crate::settings::DockSlot::Clock) {
            return;
        }
        let now = clock_now();
        if now != self.clock {
            self.clock = now;
            cx.notify();
        }
    }

    /// Keeps the dock on the screen. It stands over other applications' windows, as the taskbar
    /// does: a window that reaches into the strip does not take it away. A full-screen application
    /// is the one thing that does, and the shell says when one is up (`Note::Fullscreen`, kept in
    /// `self.fullscreen`); this loop only makes sure the window is shown again when it is not.
    fn avoid(&mut self, cx: &mut Context<Self>) {
        if self.hwnd == 0 || self.fullscreen {
            return;
        }
        let glass = self.place.glass;
        if glass.is_empty() {
            // not laid out yet: there is nothing to be over, or out of the way of
            return;
        }
        // The answer used to be "the pointer is on the glass, or no application's window meets it"
        // (`system::covering`). Every maximised window meets it — its bottom edge reaches the strip
        // until the shell has been asked for it, and Windows does not lay a window out again because
        // an app bar appeared — and so does any window dragged near the bottom. The dock hid itself
        // for as long as the pointer was elsewhere, which on such a desktop was always: it was never
        // on the screen at all. It is topmost (`island::place` asks for `HWND_TOPMOST`), so a window
        // over the strip is not a reason to go.
        let wanted = true;
        // The screen answers differently from one tick to the next — an auto-hide taskbar sliding
        // in under the dock, a window maximising, a work area moving by a bar's height — and acting
        // on the first answer of each tick is what made the dock blink. A change has to hold.
        let now = std::time::Instant::now();
        let elapsed = self
            .pending
            .filter(|(was, _)| *was == wanted)
            .map_or(0, |(_, at)| {
                now.saturating_duration_since(at).as_millis() as u64
            });
        let held = self.pending.map(|(was, _)| (was, elapsed));
        let (act, held) = stay::settled(self.shown, wanted, held, elapsed, stay::HOLD_MS);
        self.pending = held.map(|(was, _)| (was, now));
        if act {
            self.pending = None;
            if wanted && !self.placed {
                // Nowhere to put it yet: measure it again and place it there, rather than staying
                // hidden until something else asks. A taskbar that moved or went away leaves the
                // window where the shell refused it, and the dock used to stay gone until it was
                // switched off and on.
                self.shown = false;
                self.relayout(cx);
                return;
            }
            self.shown = wanted;
            system::set_visible(self.hwnd, wanted);
        }
    }

    /// Reads the row and the pictures again. On the UI thread: the walk over the windows and the
    /// few shortcuts the taskbar keeps take a millisecond, and the first phase would rather not
    /// hold a second copy of the row in a worker thread.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let mut running = system::running();
        // The order the user dragged the row into, before anything else touches the list: what
        // they arranged is what they see, and the apps the order does not name follow it.
        let saved = crate::settings::SettingsStore::global(cx)
            .read(cx)
            .settings
            .dock_apps
            .clone();
        let mut items = model::ordered(model::merge(&self.pins, &running), &saved);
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
            items = model::ordered(model::merge(&self.pins, &running), &saved);
        }
        let seen: Vec<(isize, String)> = running
            .iter()
            .map(|w| (w.window, w.title.clone()))
            .collect();
        let px_needed = (self.icon_side() * self.scale * 2.0).round().max(16.0) as u32;
        let mut icons: HashMap<String, Arc<RenderImage>> = HashMap::new();
        for item in &items {
            // The program's own file first: the sharpest and the quickest picture of it.
            if let Some(target) = item.target.as_deref() {
                let key = target.display().to_string();
                if self.icons.contains_key(&key) {
                    continue;
                }
                // The shortcut's own picture first (the one the taskbar draws for the pin), then
                // the shell's, then the program's own resource. A file with no icon of its own
                // answers with its type's icon **and success**: that answer is dropped here, so
                // the row falls through to the window's picture instead of drawing a blank page
                // where the app's belongs.
                if let Some(shot) = system::icon(target, item.icon.as_ref(), px_needed)
                    && !system::is_generic(&shot, target, px_needed)
                    && let Some(picture) = picture_of(shot)
                {
                    icons.insert(key, picture);
                    continue;
                }
            }
            // Then the shell's picture of the app behind the window. A packaged app (WhatsApp,
            // Settings, Calendar) is hosted by `ApplicationFrameHost.exe`, whose file carries no
            // icon of the app's: its AppUserModelID names the package, and the package has a logo.
            let Some(window) = item.windows.first().copied() else {
                log::info!(
                    "dock: no icon for {:?}: no program file and no window",
                    item.name
                );
                continue;
            };
            let key = Self::icon_key(item, Some(window));
            if self.icons.contains_key(&key) {
                continue;
            }
            let aumid = running
                .iter()
                .find(|running| running.window == window)
                .and_then(|running| running.aumid.clone());
            match system::window_icon(window, aumid.as_deref(), px_needed).and_then(picture_of) {
                Some(picture) => {
                    icons.insert(key, picture);
                }
                None => log::info!(
                    "dock: no icon for {:?}: its program's file gave none and the shell has none for the window (aumid {aumid:?})",
                    item.name
                ),
            }
        }
        // The apps that were in the row a moment ago: the ones that were not are the ones
        // arriving, and each of those grows into its place (`entrance`) rather than appearing at
        // its size. Read here, where the row changes, and only when the system allows motion.
        let was: Vec<String> = self
            .items
            .iter()
            .map(|item| Self::icon_key(item, item.windows.first().copied()))
            .collect();
        self.items = items;
        self.seen = seen;
        self.icons.extend(icons);
        if crate::motion::enabled() {
            let now = std::time::Instant::now();
            for item in &self.items {
                let key = Self::icon_key(item, item.windows.first().copied());
                if !was.contains(&key) {
                    self.arrived.insert(key, now);
                }
            }
        } else {
            self.arrived.clear();
        }
        // The glass is as wide as its row: a program opened or closed changes the window and the
        // region with it, and the pointer goes through where nothing is drawn any more.
        if let Some(screen) = self.screen() {
            self.fit(&screen, dock_look(cx), cx);
        }
        cx.notify();
    }

    /// The name an app's icon is kept under: the program's path when it has one, else its first
    /// window. A packaged app has no program of its own to name — the host it runs under is not it.
    fn icon_key(item: &Item, window: Option<isize>) -> String {
        item.target.as_deref().map_or_else(
            // The name is part of the key: an item with no program file and no window of its own
            // used to key as `window:0`, and every such item shared one spring. Two icons then
            // grew together, one under the pointer and one somewhere else in the row.
            || format!("window:{}:{}", window.unwrap_or_default(), item.name),
            |target| target.display().to_string(),
        )
    }

    /// What the shell said about the bars: the strip is asked for again, or the dock steps out of
    /// a full-screen application's way and comes back when it goes.
    fn shell_note(&mut self, note: system::Note, cx: &mut Context<Self>) {
        match note {
            system::Note::PosChanged | system::Note::StateChanged => self.relayout(cx),
            system::Note::Fullscreen => {
                let now = self.fullscreen_now();
                if now == self.fullscreen {
                    return;
                }
                self.fullscreen = now;
                if now {
                    self.shown = false;
                    system::set_visible(self.hwnd, false);
                    // The strip goes back too: a full-screen application takes the whole screen,
                    // and a bar still holding its edge would leave the screen short.
                    system::release(self.hwnd);
                    self.strip = 0;
                    log::info!("dock: a full-screen application is up; the dock is out of the way");
                } else {
                    log::info!("dock: the full-screen application is gone; the dock is back");
                    self.relayout(cx);
                    self.shown = self.placed;
                    if self.placed {
                        system::set_visible(self.hwnd, true);
                    }
                }
            }
        }
    }

    /// The bar's rectangle in window coordinates: what a page opened from a cell stands over.
    ///
    /// It is read from the dock's own placement and not from its window. Every page here opens from
    /// a click on the bar, a click is handled inside that window's event dispatch, and for the
    /// length of that call the window is taken out of the app (`app.rs`, `update_window_erased`):
    /// a `WindowHandle::update` on it from in there finds nothing, returns `None`, and the page
    /// never opens. The dock holds the bar it was placed at, so it hands that over instead.
    fn bar_rect(&self) -> Bounds<gpui::Pixels> {
        let scale = if self.scale > 0.0 { self.scale } else { 1.0 };
        let glass = self.place.glass;
        Bounds::new(
            Point::new(px(glass.left as f32 / scale), px(glass.top as f32 / scale)),
            size(
                px((glass.right - glass.left) as f32 / scale),
                px((glass.bottom - glass.top) as f32 / scale),
            ),
        )
    }

    /// The pointer moved inside the dock's window: where it is across the row, in design px from
    /// the row's start edge, and a frame to draw it. The system sends these at its own rate, which
    /// is the rate the curve has to be drawn at; the loop's tick is a fifth of a second, and at
    /// that rate every move of the pointer would be a step.
    fn pointer_moved(&mut self, at: gpui::Point<gpui::Pixels>, cx: &mut Context<Self>) {
        let one_row = self.look.split == crate::settings::DockSplit::One || self.look.full_width;
        if !one_row {
            return;
        }
        let glass = self.place.glass;
        let window = self.place.window;
        let scale = if self.scale > 0.0 { self.scale } else { 1.0 };
        let padding = layout::DOCK_PADDING;
        // The row is drawn from its start edge, and the start edge of an Arabic layout is the
        // right one: the pointer is measured from the same edge the cells are laid out from.
        let from_start = if atheer_ui::direction::is_rtl() {
            (glass.right - window.left) as f32 / scale - f32::from(at.x) - padding
        } else {
            f32::from(at.x) - (glass.left - window.left) as f32 / scale - padding
        };
        let pointer = from_start.max(0.0);
        if self.pointer != Some(pointer) {
            self.pointer = Some(pointer);
            cx.notify();
        }
        // Which icon the pointer is over. The row is measured at the magnified widths, so a change
        // here is a change to the row and the dock is placed again for it: once per icon crossed,
        // and never for a move inside one.
        let side = self.icon_side();
        let step = side + layout::ICON_GAP;
        let hovered = if step > 0.0 && !self.items.is_empty() {
            let across = (pointer - layout::DOCK_PADDING).max(0.0);
            Some(((across / step).floor() as usize).min(self.items.len() - 1))
        } else {
            None
        };
        if self.hovered != hovered {
            self.hovered = hovered;
            self.relayout(cx);
        }
    }

    /// An icon was let go over the row: it takes the place of the cell nearest the pointer, and
    /// the order it lands in is the order the row is read in from now on.
    fn reorder_to(&mut self, from: usize, cx: &mut Context<Self>) {
        if from >= self.items.len() {
            return;
        }
        let Some(pointer) = self.pointer else {
            return;
        };
        let side = self.icon_side();
        let sizes = if self.look.full_width {
            vec![side; self.items.len()]
        } else {
            self.sizes()
        };
        let centres = layout::centers(&sizes, layout::DOCK_PADDING, layout::ICON_GAP);
        // The cells are the apps' only where the row is the apps: every other slot is its own cell
        // and takes no place in the order, so the place found here is the app's place.
        let Some(at) = layout::nearest(&centres, pointer) else {
            return;
        };
        let to = self.row_items().get(at).copied().flatten().unwrap_or(at);
        if to == from {
            return;
        }
        let mut order: Vec<String> = self
            .items
            .iter()
            .map(|item| {
                item.target
                    .as_ref()
                    .map(|target| target.display().to_string())
                    .unwrap_or_default()
            })
            .collect();
        let moved = order.remove(from);
        order.insert(to.min(order.len()), moved);
        let order: Vec<String> = order.into_iter().filter(|key| !key.is_empty()).collect();
        crate::settings::SettingsStore::global(cx).update(cx, |store, cx| {
            store.update(|settings| settings.dock_apps = order, cx);
        });
        self.refresh(cx);
    }

    /// Follows the pointer: which icon it is on, and whether it has rested there long enough for
    /// that icon's preview. Called on the timer that already walks the screen (`avoid`).
    fn hover(&mut self, cx: &mut Context<Self>) {
        // A split dock has three rows to follow; the preview follows the single one for now. A bar
        // that fills the screen is one row, whatever the split says.
        if self.hwnd == 0
            || self.fullscreen
            || (self.look.split != crate::settings::DockSplit::One && !self.look.full_width)
        {
            self.hovering = false;
            return;
        }
        let Some((x, y)) = system::pointer() else {
            self.hovering = false;
            return;
        };
        // The pointer is measured against where the apps stand: the glass of a capsule, and the
        // middle of a bar that fills the screen, whose other slots stand outside that middle.
        let (area, sizes) = if self.look.full_width {
            let side = self.icon_side();
            (
                self.apps_zone,
                std::iter::repeat_n(side, self.items.len()).collect::<Vec<f32>>(),
            )
        } else {
            (self.place.glass, self.sizes())
        };
        // Whether the pointer is on the dock at all, not only on an icon: the bar swells for a
        // pointer anywhere on it, and settles back when it leaves. The bar's own height and the
        // window's region are laid out from it, so the change is laid out at once.
        let was = self.hovering;
        self.hovering = area.contains(x, y);
        if was != self.hovering {
            self.relayout(cx);
        }
        // Where the pointer is across the row, from the same edge the cells are laid out from.
        // The window's own moves keep this current while the pointer travels; this reading is what
        // puts it in place when the dock appears under a pointer that is already still.
        self.pointer = if self.hovering {
            let scale = if self.scale > 0.0 { self.scale } else { 1.0 };
            let padding = layout::DOCK_PADDING;
            Some(if atheer_ui::direction::is_rtl() {
                ((area.right - x) as f32 / scale - padding).max(0.0)
            } else {
                ((x - area.left) as f32 / scale - padding).max(0.0)
            })
        } else {
            None
        };
        // The row is laid out from its start edge, and in an Arabic layout that edge is the right
        // one. The pointer is measured from the same edge the row is drawn from, so the cell that
        // answers is the one under it. Mirroring the answer afterwards — which is what was here —
        // only holds for a row whose cells are all the same width, and this row carries a clock
        // and buttons beside the icons: near either end the mirror landed on the wrong cell, the
        // wrong icon grew, and where it landed on a cell that is not an app no preview came up at
        // all. Arabic had three quarters of the dock broken from this one line.
        let rtl = atheer_ui::direction::is_rtl();
        let over = preview::hovered(area, &sizes, self.scale, x, y, rtl).and_then(|row| {
            if self.look.full_width {
                // The middle holds the apps alone, in their own order.
                (row < self.items.len()).then_some(row)
            } else {
                self.row_items().get(row).copied().flatten()
            }
        });
        let Some(item) = over else {
            if self.hover_since.take().is_some() || self.showing.take().is_some() {
                // the preview goes, and the window with it: it shrinks back to the glass
                self.relayout(cx);
            }
            return;
        };
        let since = match self.hover_since {
            Some((was, at)) if was == item => at,
            _ => {
                self.hover_since = Some((item, std::time::Instant::now()));
                // The halo is drawn from this: a frame now, so it is on the icon the pointer is
                // on and off the one it left, rather than a fifth of a second later.
                cx.notify();
                std::time::Instant::now()
            }
        };
        if self
            .showing
            .as_ref()
            .is_some_and(|showing| showing.row == item)
        {
            return;
        }
        if since.elapsed() >= HOVER_DELAY {
            self.show_preview(item, cx);
        }
    }

    /// A cell of the row that is not an app: the clock, the Start button, the power button and
    /// its commands. The clock has nothing to click; the others are [`Self::pressed`].
    /// The slots the row is drawn with: the order the settings give, with the Start button at its
    /// start and the power button at its end (`dock_start`), and the power button opened into its
    /// three commands while it is open. A dock without a Start button leaves no way to the Start
    /// menu, and one without a power button no way to shut the machine down from it.
    fn row_slots(&self) -> Vec<crate::settings::DockSlot> {
        use crate::settings::DockSlot;
        let mut slots: Vec<DockSlot> = Vec::with_capacity(self.look.order.len() + 7);
        // The buttons that stand at the two ends are placed here, not by the order: the Start
        // button first, the search button beside it, and at the end the calendar button and then
        // the power button (or the three commands it opens into).
        if self.look.start {
            slots.push(DockSlot::Start);
        }
        if self.look.search && !self.look.order.contains(&DockSlot::Search) {
            slots.push(DockSlot::Search);
        }
        for slot in &self.look.order {
            match slot {
                DockSlot::Start
                | DockSlot::Power
                | DockSlot::Shutdown
                | DockSlot::Restart
                | DockSlot::Sleep
                | DockSlot::Calendar => {}
                DockSlot::Search if !self.look.search => {}
                other => slots.push(*other),
            }
        }
        if self.look.calendar {
            slots.push(DockSlot::Calendar);
        }
        if self.look.start {
            if self.power_open {
                slots.extend([DockSlot::Shutdown, DockSlot::Restart, DockSlot::Sleep]);
            } else {
                slots.push(DockSlot::Power);
            }
        }
        // Only the slots that are drawn: `row_cell` asks `item_width` for a cell's width and gives
        // up when it has none, so a slot without a width is a place in the row that draws nothing.
        // It still counted in `row_slots` while it counted for nothing in `sizes_of`, and the two
        // lists have to be the same length: the pointer is matched against `sizes` and the cells are
        // built from `row_slots`, so every such slot shifted the highlight one cell over and left
        // the gap that split the bar. This can only drop a slot that draws nothing — a slot with a
        // width is kept, and a slot without one has no cell to lose.
        slots.retain(|slot| *slot == DockSlot::Apps || item_width(*slot).is_some());
        slots
    }

    /// A click on a row cell that is not an app: the Start menu, the power button and its
    /// commands. A command is never one click away: the first click arms it and says so on the
    /// cell, and only a second click on the same cell, within [`ARMED_FOR`], runs it.
    fn pressed(&mut self, slot: crate::settings::DockSlot, cx: &mut Context<Self>) {
        use crate::settings::DockSlot;
        match slot {
            DockSlot::Start => {
                // Atheer's own Start menu, over the bar (`start_menu.rs`), in the shape Settings
                // names: a second click on the cell closes it again. The bar's rectangle is handed
                // over here, from the dock's own placement: the page needs it, and this click runs
                // inside the dock window's event dispatch, where that window is out of the app and
                // cannot be asked for anything (`start_menu::open` says the same in its own words).
                crate::start_menu::open(cx, self.bar_rect());
            }
            DockSlot::Power => {
                self.power_open = !self.power_open;
                self.armed = None;
                self.relayout(cx);
            }
            DockSlot::Shutdown | DockSlot::Restart | DockSlot::Sleep => {
                let armed = self
                    .armed
                    .filter(|(held, at)| *held == slot && at.elapsed() < ARMED_FOR);
                if armed.is_none() {
                    self.armed = Some((slot, std::time::Instant::now()));
                    self.relayout(cx);
                    return;
                }
                self.armed = None;
                self.power_open = false;
                self.relayout(cx);
                let (program, args) = match slot {
                    DockSlot::Shutdown => ("shutdown.exe", "/s /t 0"),
                    DockSlot::Restart => ("shutdown.exe", "/r /t 0"),
                    // `bHibernate = 0`: sleep, not hibernate. Forced, so a program that will not
                    // close does not leave the machine awake.
                    _ => ("rundll32.exe", "powrprof.dll,SetSuspendState 0,1,0"),
                };
                crate::explorer::spawn_thread("dock-power", move || {
                    if !system::run(program, args) {
                        log::warn!("dock: {program} {args} was refused");
                    }
                });
            }
            _ => {}
        }
    }

    fn row_cell(
        &mut self,
        slot: crate::settings::DockSlot,
        side: f32,
        height: gpui::Pixels,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        use crate::settings::DockSlot;
        if slot == DockSlot::Clock {
            return item_cell(slot, &self.clock, side, height);
        }
        let width = item_width(slot)?;
        let cell = div()
            .id(("dock-slot", slot as usize))
            .flex_none()
            .w(px(width))
            .h(px(side))
            .flex()
            .items_center()
            .justify_center()
            .on_click(
                cx.listener(move |this: &mut Dock, _: &ClickEvent, _window, cx| {
                    this.pressed(slot, cx)
                }),
            );
        Some(match slot {
            DockSlot::Start => cell.child(start_glyph()).into_any_element(),
            DockSlot::Power => cell.child(power_glyph()).into_any_element(),
            DockSlot::Shutdown | DockSlot::Restart | DockSlot::Sleep => {
                // A command that has been clicked once says so on its own cell, and only a second
                // click on it runs it: the machine is never shut down by one click that missed.
                let armed = self
                    .armed
                    .is_some_and(|(held, at)| held == slot && at.elapsed() < ARMED_FOR);
                let label = match slot {
                    DockSlot::Shutdown => t!("dock.shutdown"),
                    DockSlot::Restart => t!("dock.restart"),
                    _ => t!("dock.sleep"),
                };
                let label = if armed {
                    t!("dock.confirm").to_string()
                } else {
                    label.to_string()
                };
                let mut word = div()
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(8.0))
                    .text_size(theme::fs_11())
                    .text_color(theme::text())
                    .child(label);
                if armed {
                    word = word.bg(theme::tray());
                }
                cell.child(word).into_any_element()
            }
            _ => return None,
        })
    }

    /// Which item of the row each position holds, in the order the row is drawn: `None` for a
    /// slot that is not an app (the clock), which has no preview of its own.
    fn row_items(&self) -> Vec<Option<usize>> {
        use crate::settings::DockSlot;
        let slots = self.row_slots();
        let mut map = Vec::with_capacity(self.items.len() + slots.len());
        let mut item = 0;
        for slot in &slots {
            match slot {
                DockSlot::Apps => {
                    for _ in &self.items {
                        map.push(Some(item));
                        item += 1;
                    }
                }
                other => {
                    if item_width(*other).is_some() {
                        map.push(None);
                    }
                }
            }
        }
        map
    }

    /// Puts up the preview for `item`: the picture of the window it has open, or the program's
    /// icon when the window will not draw, and the window's title (or the app's name).
    fn show_preview(&mut self, item: usize, cx: &mut Context<Self>) {
        let Some(entry) = self.items.get(item) else {
            return;
        };
        let row = self.row_items().iter().position(|slot| *slot == Some(item));
        let Some(row) = row else {
            return;
        };
        let first = entry.windows.first().copied();
        // The window's title is the one the row was read with: walking the windows again here was
        // an enumeration of every window on the desktop, on the dock's own thread, for one line.
        let title = first
            .and_then(|window| {
                self.seen
                    .iter()
                    .find(|(held, _)| *held == window)
                    .map(|(_, title)| title.clone())
            })
            .filter(|title| !title.trim().is_empty())
            .unwrap_or_else(|| entry.name.clone());
        let px_w = layout::px(preview::PREVIEW_WIDTH, self.scale).max(1) as u32;
        let px_h = layout::px(preview::PREVIEW_HEIGHT, self.scale).max(1) as u32;
        // The program's own icon stands in the preview until the window's picture comes back, and
        // stays when it never does: a window that will not draw is a finished design, not a wait.
        let icon = self
            .key_at(item)
            .and_then(|key| self.icons.get(&key).cloned());
        self.showing = Some(Showing {
            row,
            window: first,
            shot: None,
            icon,
            caption: title,
            size: (px_w, px_h),
        });
        // The picture is asked for on the shot thread; `step` puts it in when it arrives.
        if let (Some(ask), Some(window)) = (self.shots.as_ref(), first) {
            let _ = ask.send((window, px_w, px_h));
        }
        self.relayout(cx);
    }

    /// Whether a full-screen window of another program covers the dock's monitor now. A maximised
    /// window does not count: it ends at the work area, above the dock's own strip, and a
    /// full-screen one covers the monitor whole.
    fn fullscreen_now(&self) -> bool {
        let Some(screen) = system::screen(self.hwnd) else {
            return false;
        };
        let Some(front) = system::foreground() else {
            return false;
        };
        if front == self.hwnd {
            return false;
        }
        // A window with a frame is a window: a maximised one is laid a few pixels past the work
        // area's edges and covered the monitor whole, which hid the dock for it. A full-screen
        // application drops its frame.
        system::frameless(front)
            && system::window_rect(front).is_some_and(|rect| rect.covers(&screen.monitor))
    }

    /// Follows the display, the taskbar and the row: the window's own procedure says when the
    /// screen changed, and a timer says when the row may have.
    /// The row's motion, and how long the loop may sleep before it is needed again: a frame while
    /// an icon is growing or an app is arriving, the usual tick when the row is at rest.
    ///
    /// Nothing here jumps. An icon under the pointer grows with the spring the sidebar's icons
    /// use, and shrinks back the same way when the pointer leaves it; an app that has just joined
    /// the row is drawn growing into its place over [`ARRIVE`]. Every frame that changes a
    /// size is a new placement and a new region, so the row is measured again here rather than
    /// drawn at one size inside a glass of another.
    fn step(&mut self, cx: &mut Context<Self>) -> Duration {
        // A window picture that came back goes into the preview it was asked for, and one that
        // came back for a preview that has since gone is dropped.
        let mut drew = false;
        while let Some((window, shot)) = self
            .shots_back
            .as_ref()
            .and_then(|back| back.try_recv().ok())
        {
            let wanted = self
                .showing
                .as_ref()
                .is_some_and(|showing| showing.window == Some(window));
            if wanted && let Some(picture) = shot.and_then(shot_picture) {
                if let Some(showing) = self.showing.as_mut() {
                    showing.shot = Some(picture);
                    drew = true;
                }
            }
        }
        if drew {
            self.relayout(cx);
        }
        // A full-screen application keeps the dock away until the shell says it is gone, and that
        // word does not always come. The answer is asked for again here, once a second, so a dock
        // that stepped aside always comes back.
        if self.fullscreen {
            let now = std::time::Instant::now();
            if self
                .checked
                .map_or(true, |at| now.duration_since(at) >= FULLSCREEN_EVERY)
            {
                self.checked = Some(now);
                if !self.fullscreen_now() {
                    self.fullscreen = false;
                    self.checked = None;
                    log::info!("dock: the full-screen application is gone; the dock is back");
                    self.relayout(cx);
                    self.shown = self.placed;
                    if self.placed {
                        system::set_visible(self.hwnd, true);
                    }
                    return FRAME;
                }
            }
            return WATCH_OVER;
        }
        // A power command that was clicked once and not again goes back to its own word.
        if self.armed.is_some_and(|(_, at)| at.elapsed() >= ARMED_FOR) {
            self.armed = None;
            self.relayout(cx);
        }
        // The dock is topmost, and so is the taskbar: a window that came after it stood over the
        // dock until something moved it. Put back in front, without a move or an activation.
        let now = std::time::Instant::now();
        if self.hwnd != 0
            && self
                .raised
                .map_or(true, |at| now.duration_since(at) >= RAISE_EVERY)
        {
            self.raised = Some(now);
            system::raise(self.hwnd);
        }
        // The apps that have finished arriving are dropped, so their place in the row is theirs
        // again and the row is measured once more at its real width.
        let before = self.arrived.len();
        self.arrived.retain(|_, at| at.elapsed() < ARRIVE);
        let settled = before != self.arrived.len();
        // The bar's own spring is the way in and the way out; while the pointer is on the dock the
        // row follows the pointer, so a pointer that moved is a frame to draw and a still one is
        // nothing at all.
        // Nothing grows under the pointer, so the bar does not swell either: the halo is drawn in
        // the cell it belongs to and the loop only redraws for the pointer and for arrivals.
        let bar = false;
        let moving = bar || self.pointer != self.painted_pointer;
        if moving || settled || !self.arrived.is_empty() {
            self.relayout(cx);
            return FRAME;
        }
        WATCH_OVER
    }

    fn watch(&mut self, cx: &mut Context<Self>) {
        // The taskbar's pins, read away from the UI thread: reading them is COM and a walk over
        // their shortcuts, and the row is read again every couple of seconds.
        let pins = read_pins();
        cx.spawn(async move |this, cx| {
            while let Ok(read) = pins.recv_async().await {
                let _ = this.update(cx, |dock, cx| {
                    // What the dock itself read, on its own thread: the Start page reads the same
                    // list on one of its own, and a page that shows nothing is only a bug if the
                    // bar beside it found something.
                    log::info!("dock: {} pins read", read.len());
                    dock.pins = read;
                    dock.refresh(cx);
                });
            }
        })
        .detach();
        // The settings the dock draws by: its height, the gap under it, the side it stands on, the
        // glass, how solid it is, and the row's own order. Read here as well as at the start, so a
        // change re-fits the window and its region now. Without this a change reached the dock only
        // when the row happened to change — the taskbar's pins are read every thirty seconds — and
        // a height or a glass took that long to show.
        let store = crate::settings::SettingsStore::global(cx);
        cx.observe(
            &store,
            |dock: &mut Dock, _: gpui::Entity<crate::settings::SettingsStore>, cx| {
                // The palette is no part of `Look`, and every colour the row draws comes from it:
                // a change repaints the dock now instead of waiting for the next time the row is
                // read (the taskbar's pins are, every thirty seconds).
                cx.notify();
                if dock_look(cx) == dock.look {
                    return;
                }
                dock.relayout(cx);
            },
        )
        .detach();
        let notes = system::appbar_events();
        cx.spawn(async move |this, cx| {
            while let Ok(note) = notes.recv_async().await {
                let _ = this.update(cx, |dock, cx| dock.shell_note(note, cx));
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
                let over = this
                    .update(cx, |dock, cx| {
                        dock.avoid(cx);
                        // The settings are the row's shape: a look that no longer matches the one the
                        // bars were built from is measured again here, whatever the observer saw or
                        // missed. A switch flipped while this window was idle — «fill the screen» off
                        // and on again — left the bars at the old width and the dock a small strip at
                        // the screen's corner until something else happened to re-fit it.
                        if dock_look(cx) != dock.look {
                            dock.relayout(cx);
                        }
                        // A placement the loop was handed but has not applied yet is applied here as
                        // well as in the deferred turn: a `defer` from a settings change does not
                        // always reach the loop (a slider moved in another window, the dock's own
                        // window idle), and a glass the window never took is a dock that does not
                        // move, does not grow and does not close the gap under it.
                        dock.apply_place(cx);
                        dock.hover(cx);
                        dock.tick_clock(cx);
                        dock.tick_palette(cx);
                        // What the row's motion needs next, and how long the loop may sleep until
                        // then: a frame while something is growing, the usual tick when it is at rest.
                        dock.step(cx)
                    })
                    .unwrap_or(WATCH_OVER);
                cx.background_executor().timer(over).await;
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
                // The shell is asked off the UI thread. `launch` hands `ShellExecuteEx` the
                // `SEE_MASK_NOASYNC` flag, which asks the shell to finish before it returns — and
                // while it waits the shell pumps this thread's messages. Doing that inside a click
                // handler re-enters gpui in the middle of its own dispatch, the same hazard this
                // file already defers `SetWindowPos` for (`fit`), and a program started from the
                // dock took the whole app down with it. `read_pins` runs its shell work on a
                // thread for the same reason.
                crate::explorer::spawn_thread("dock-launch", move || {
                    let _ = system::launch(&target, shortcut.as_deref());
                });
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

    /// A rectangle on the screen in the window's own pixels, as the view draws them (device px
    /// over the scale).
    fn box_in_window(&self, rect: layout::Rect) -> [f32; 4] {
        let scale = if self.scale > 0.0 { self.scale } else { 1.0 };
        [
            (rect.left - self.drawn.window.left) as f32 / scale,
            (rect.top - self.drawn.window.top) as f32 / scale,
            rect.width() as f32 / scale,
            rect.height() as f32 / scale,
        ]
    }

    /// The glass in the window, in the pixels the view draws in (device px over the scale).
    fn glass_in_window(&self) -> [f32; 4] {
        let [x, y, w, h] = self.place.glass_in_window();
        let scale = if self.scale > 0.0 { self.scale } else { 1.0 };
        [x / scale, y / scale, w / scale, h / scale]
    }
}

/// A preview that is up: which item of the row it belongs to, the window's picture (`None` when
/// the window would not draw for us), the line under it, and the box it takes in design px.
struct Showing {
    row: usize,
    /// The window the preview is of, so the picture that comes back is put in the right preview.
    window: Option<isize>,
    shot: Option<Arc<RenderImage>>,
    /// The program's own picture, drawn while the window's is being drawn and when it never comes.
    icon: Option<Arc<RenderImage>>,
    caption: String,
    size: (u32, u32),
}

impl Drop for Dock {
    fn drop(&mut self) {
        // The strip goes back with the window: a reservation outlives nothing.
        if self.hwnd != 0 {
            system::release(self.hwnd);
        }
    }
}

/// The dock as the settings page has it: the glass's width (`0`: as wide as the row), its height,
/// the gap under it, and the side of the screen it stands on. Copy, read on the UI thread.
#[derive(Clone, Debug, PartialEq)]
struct Look {
    width: f32,
    height: f32,
    gap: f32,
    /// The glass's corner radius, design px.
    radius: f32,
    /// How much an icon grows under the pointer, as a share of the app's spring: 1 is the growth
    /// the rest of Atheer uses, 0 none.
    magnify: f32,
    /// Whether the row carries the Start button at its start and the power button at its end.
    start: bool,
    /// Whether it carries the search button, and the calendar button.
    search: bool,
    calendar: bool,
    /// Whether the clock shows the date beside the time.
    date: bool,
    /// Where the icons stand inside a bar that fills the screen.
    align: crate::settings::DockAlign,
    across: layout::Across,
    glass: crate::settings::DockTheme,
    opacity: u8,
    /// The bar fills the screen instead of being as wide as its row.
    full_width: bool,
    order: Vec<crate::settings::DockSlot>,
    split: crate::settings::DockSplit,
    parts: crate::settings::DockParts,
}

/// One bar of the dock: the slots it holds and the glass it draws them on. A dock is one bar, or
/// three when its theme splits it (`DockSplit::Three`).
#[derive(Clone)]
struct Bar {
    slots: Vec<crate::settings::DockSlot>,
    glass: layout::Rect,
}

/// [`Look`] from the settings. UI thread.
fn dock_look(cx: &mut gpui::App) -> Look {
    use crate::settings::DockPlace;
    let settings = &crate::settings::SettingsStore::global(cx).read(cx).settings;
    Look {
        width: f32::from(settings.dock_width),
        height: f32::from(settings.dock_height),
        gap: f32::from(settings.dock_gap),
        radius: f32::from(settings.dock_radius),
        magnify: f32::from(settings.dock_magnify) / 100.0,
        start: settings.dock_shows(crate::settings::DockSlot::Start),
        search: settings.dock_shows(crate::settings::DockSlot::Search),
        calendar: settings.dock_shows(crate::settings::DockSlot::Calendar),
        // The date line under the clock is what the calendar switch moves: the row draws no
        // calendar cell of its own, so a switch that only set `Calendar.shown` turned nothing.
        date: settings.dock_option(crate::settings::DockSlot::Clock, "date", true)
            && settings.dock_shows(crate::settings::DockSlot::Calendar),
        align: settings.dock_align,
        across: match settings.dock_place {
            DockPlace::Center => layout::Across::Middle,
            DockPlace::Start => layout::Across::Start,
            DockPlace::End => layout::Across::End,
        },
        glass: settings.dock_theme,
        opacity: settings.dock_opacity,
        full_width: settings.dock_full_width,
        // The row is the settings' own list (`Settings::dock_row`): the slots it holds, in its
        // order, with the ones it hides left out. The buttons that stand at the two ends are
        // placed by `row_slots`, so they are not part of this order.
        order: {
            let mut order: Vec<crate::settings::DockSlot> = settings
                .dock_row()
                .into_iter()
                .filter(|entry| entry.shown)
                .map(|entry| entry.slot)
                .filter(|slot| {
                    !matches!(
                        slot,
                        crate::settings::DockSlot::Start
                            | crate::settings::DockSlot::Power
                            | crate::settings::DockSlot::Shutdown
                            | crate::settings::DockSlot::Restart
                            | crate::settings::DockSlot::Sleep
                    )
                })
                .collect();
            // The apps row is the one slot the order is not allowed to lose — unless the user
            // turned it off. It used to be put back whatever the switch said, so turning the icons
            // off changed nothing at all.
            if settings.dock_shows(crate::settings::DockSlot::Apps)
                && !order.contains(&crate::settings::DockSlot::Apps)
            {
                order.insert(0, crate::settings::DockSlot::Apps);
            }
            order
        },
        split: settings.dock_split,
        parts: settings.dock_parts.clone(),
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

/// How wide a slot that is not the apps is, design px; `None` for one the dock doesn't draw yet
/// (it takes no room rather than an empty gap).
fn item_width(slot: crate::settings::DockSlot) -> Option<f32> {
    use crate::settings::DockSlot;
    match slot {
        DockSlot::Clock => Some(layout::CLOCK_WIDTH),
        DockSlot::Search => Some(layout::SEARCH_WIDTH),
        DockSlot::Start | DockSlot::Power => Some(BUTTON_SIDE),
        DockSlot::Shutdown | DockSlot::Restart | DockSlot::Sleep => Some(COMMAND_WIDTH),
        _ => None,
    }
}

/// A cell of the row that is not an app (`DockSlot`): the clock, as Windows' taskbar draws it.
fn item_cell(
    slot: crate::settings::DockSlot,
    clock: &(String, String),
    side: f32,
    height: gpui::Pixels,
) -> Option<AnyElement> {
    use crate::settings::DockSlot;
    Some(match slot {
        // As tall as its own two lines, and never shorter than the glass. A cell an icon tall gave
        // the two lines an icon's room, and the date was cut off under the time: the clock was in
        // the row and drew nothing anyone could read.
        DockSlot::Clock => {
            let lines = (theme::fs_12() + theme::fs_11()) * CLOCK_LINE;
            div()
                .flex_none()
                .w(px(layout::CLOCK_WIDTH))
                .h(height.max(lines + theme::s_4()))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .flex_none()
                        .text_size(theme::fs_12())
                        .text_color(theme::text())
                        .child(clock.0.clone()),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(theme::fs_11())
                        .text_color(theme::text_muted())
                        .child(clock.1.clone()),
                )
                .into_any_element()
        }
        _ => return None,
    })
}

/// The search button's picture: the ring of a magnifier with its handle under it, drawn from two
/// boxes so it needs no image and no font glyph.
fn search_glyph() -> AnyElement {
    div()
        .size(px(16.0))
        .relative()
        .child(
            div()
                .absolute()
                .left(px(2.0))
                .top(px(1.0))
                .size(px(9.0))
                .rounded(px(4.5))
                .border_1()
                .border_color(theme::text()),
        )
        .child(
            div()
                .absolute()
                .left(px(10.0))
                .top(px(9.0))
                .w(px(5.0))
                .h(px(1.5))
                .rounded(px(0.75))
                .bg(theme::text()),
        )
        .into_any_element()
}

/// The Start button's picture: four squares, drawn here rather than typed: the app draws its own
/// icons, and a font's idea of one is a glyph that changes with the font.
fn start_glyph() -> AnyElement {
    let square = || div().size(px(6.0)).rounded(px(1.5)).bg(theme::text());
    div()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .child(div().flex().gap(px(2.0)).child(square()).child(square()))
        .child(div().flex().gap(px(2.0)).child(square()).child(square()))
        .into_any_element()
}

/// The power button's picture: a ring with the line of a power symbol standing over it.
fn power_glyph() -> AnyElement {
    div()
        .size(px(16.0))
        .relative()
        .child(
            div()
                .absolute()
                .left(px(7.0))
                .top(px(0.0))
                .w(px(2.0))
                .h(px(9.0))
                .bg(theme::text()),
        )
        .child(
            div()
                .absolute()
                .left(px(1.0))
                .top(px(4.0))
                .size(px(14.0))
                .rounded(px(7.0))
                .border_2()
                .border_color(theme::text()),
        )
        .into_any_element()
}

/// The clock's two lines, in the machine's own time.
fn clock_now() -> (String, String) {
    atheer_core::time::clock_text(
        std::time::SystemTime::now(),
        crate::platform::sys::clock().utc_offset,
    )
}

/// What the dock's bar is painted with: the theme's overlay as it always was, a glass of the
/// user's choosing, or nothing at all (`DockTheme`, and `theme::dock_glass` for the colours).
fn glass_fill(look: &Look) -> gpui::Rgba {
    use crate::settings::DockTheme;
    // The bar's own glass, from its own setting: the app window's glass is the appearance tab's
    // and is not read here, so a dock setting cannot repaint the window (`look.rs`).
    let kind = match look.glass {
        DockTheme::Follow => 0,
        DockTheme::Clear => 1,
        DockTheme::Dark => 2,
        DockTheme::Light => 3,
        DockTheme::None => 4,
    };
    theme::dock_bar(kind, look.opacity)
}

/// The app's background picture, drawn inside the bar: the same picture, at the same opacity and
/// the same way of filling its box as [`crate::explorer::window_backdrop`] draws under the rest of
/// the window, so no part of the screen is lit differently from another. `None` when the dock has a
/// glass of its own (the picture belongs to the theme's paper, not to a glass the user chose) or
/// when there is no picture.
fn backdrop_layer(look: &Look, radius: f32) -> Option<AnyElement> {
    // Only the paper bar takes the app's picture: over a glass of the user's the picture is a
    // slab of its own and the desktop behind the bar is never seen, which is the thing the glass
    // setting was asked for.
    if look.glass != crate::settings::DockTheme::Follow {
        return None;
    }

    // Behind a glass of the user's the picture would sit on top of the glass rather than under
    // it (the window draws it under everything, the bar's copy is a child of the fill), so a
    // glass carries none of it: what shows through the bar is what shows through the window.
    if look.glass != crate::settings::DockTheme::Follow || theme::glass_on() {
        return None;
    }
    let (path, opacity) = theme::backdrop()?;
    Some(
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            // The glass no longer cuts what stands out of it (an icon grown under the pointer
            // does), so the picture keeps the bar's corners here, where it is drawn.
            .rounded(px(radius))
            .overflow_hidden()
            .opacity(opacity)
            .child(
                gpui::img(path)
                    .size_full()
                    .object_fit(gpui::ObjectFit::Cover),
            )
            .into_any_element(),
    )
}

/// A window's shot as a picture, or nothing when the capture came back one flat colour: the
/// system would not draw that window for us (a hardware-rendered one draws black), and a black
/// card is worse than none. The preview falls back to the program's icon, which it already draws
/// when there is no shot at all. The shot is asked for once per preview (`show_preview`), so
/// dropping one here asks for nothing again and no frame spends itself on it.
fn shot_picture(thumbnail: atheer_core::thumbs::Thumbnail) -> Option<Arc<RenderImage>> {
    if atheer_platform::dock::preview::is_blank(&thumbnail) {
        return None;
    }
    picture_of(thumbnail)
}

/// A picture GPUI can draw from what the platform layer read.
fn picture_of(thumbnail: atheer_core::thumbs::Thumbnail) -> Option<Arc<RenderImage>> {
    // The same conversion every other picture in Atheer goes through: the bytes an icon or a shot
    // comes back as are BGRA, and the renderer reads the frame's buffer as BGRA, so a picture
    // built here straight from `thumbnail.rgba` had red and blue swapped (Discord's #5865F2 came
    // out #F26558). `media::to_render_image` swaps the two channels on the way in; going through
    // it keeps the dock's icons the same colour as the explorer's, which always used it.
    crate::media::to_render_image(thumbnail)
}

impl Render for Dock {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The window stays transparent and is never toggled: Windows recreates the native window
        // when a window's transparency changes, and a dock that asks for it again on every frame
        // of a slider is a window being destroyed and made while the user drags — the app went
        // white, then purple, then black under the pointer. The bar's own fill carries the glass
        // (one fill per pixel, `glass_fill`), and nothing here asks the system for a material.
        // The row is drawn in the window's own pixels: the window the shell gave, not the one it was
        // made in. See `fit_view`.
        self.fit_view(window, cx);
        let radius = self.look.radius;
        let mut app_cells: Vec<AnyElement> = Vec::with_capacity(self.items.len());
        // An icon is as big as the glass has room for: a short dock gets smaller icons rather than
        // ones standing out of it, and the glass itself is never cut.
        let side = self.icon_side();
        // The pointer's icon gets a halo and nothing else: no icon grows, no neighbour follows it,
        // and the row is measured exactly as it is drawn. That is the taskbar's own way of showing
        // which icon is under the mouse, and it is what was asked for.
        for ix in 0..self.items.len() {
            let key = self.key_at(ix);
            let picture = key.as_ref().and_then(|key| self.icons.get(key).cloned());
            // What this app is drawn at now: its whole side, or less while it arrives in the row
            // (`entrance`), and larger while the pointer is on it. The growth is the distance
            // from the pointer, in cells, run through a cosine: an icon's size follows the
            // pointer, so moving it along the row is a curve the eye follows, and crossing from
            // one icon to the next changes nothing at the boundary because the curve is
            // continuous there. A spring per icon (which is what was here) could not do that: it
            // answered an event, so one icon popped and its neighbours never moved.
            let entered = self.entrance(ix);
            // The width the row was measured at, growth and all, with the icon's own arrival on
            // top of it: the cell is as wide as the row gave it, so nothing overlaps.
            let cell_side = side * self.magnify_factor(ix) * entered;
            let icon = cell_side;
            // The icon under the pointer, and only that one: a rounded box the size of its cell, a
            // signal-coloured hairline and an eight per cent wash of the same colour, the icon's
            // own radius. Nothing grows and nothing moves — the box is drawn inside the cell the
            // icon already stands in, so the row is the same row it was.
            let halo = self
                .hover_since
                .as_ref()
                .is_some_and(|(item, _)| *item == ix);
            // `.id` first: `on_click` is a stateful element's (an element without an id has no
            // state to keep a listener in), and the id is the item's place in the row.
            let mut cell = div()
                .id(ix)
                // The mark under the icon stands in this cell's frame: absolute, so the icon keeps
                // the middle of the cell whatever the mark's width is.
                .relative()
                .flex_none()
                .w(px(cell_side))
                .h(px(side))
                .flex()
                // On the cell's floor: an icon that grew from the middle also grew down, and the
                // window keeps four pixels under the bar. Growing up is the room the window has.
                .items_end()
                .justify_center()
                .opacity(entered)
                // The capsule round the icon under the pointer: it stands off the icon on every
                // side, so it reads as a ring around it instead of a box the icon fills and hides.
                // It is drawn at the icon's own size, growth and all, so the ring stays round the
                // picture while the pointer magnifies it. The softer one behind is the shadow the
                // thin edge sits in — a wash, because the renderer has no box shadow of its own.
                .children(halo.then(|| {
                    div()
                        .absolute()
                        .w(px(icon + 2.0 * HALO_SOFT))
                        .h(px(icon + 2.0 * HALO_SOFT))
                        .bottom(px(-HALO_SOFT))
                        .left(px((cell_side - icon) / 2.0 - HALO_SOFT))
                        .rounded(px(12.0 + HALO_SOFT))
                        .bg(theme::signal())
                        .opacity(0.05)
                }))
                .children(halo.then(|| {
                    div()
                        .absolute()
                        .w(px(icon + 2.0 * HALO_STAND))
                        .h(px(icon + 2.0 * HALO_STAND))
                        .bottom(px(-HALO_STAND))
                        .left(px((cell_side - icon) / 2.0 - HALO_STAND))
                        .rounded(px(12.0 + HALO_STAND))
                        .bg(theme::signal())
                        .opacity(0.08)
                        .border_1()
                        .border_color(theme::signal())
                }))
                .on_click(
                    cx.listener(move |this: &mut Dock, _: &ClickEvent, _window, cx| {
                        this.clicked(ix, cx)
                    }),
                )
                // Dragging it along the row puts it where it is let go, and that order is kept.
                .on_drag(
                    DraggedApp {
                        ix,
                        name: self
                            .items
                            .get(ix)
                            .map(|item| item.name.clone())
                            .unwrap_or_default(),
                        picture: picture.clone(),
                    },
                    |dragged: &DraggedApp, _offset, _window, cx| {
                        let dragged = dragged.clone();
                        cx.new(|_| DragGhost { dragged })
                    },
                )
                // A right click on the icon is that app's own list: what it can do is about the
                // app under the pointer, and the bar's theme list is for the bar.
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |_, _: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        crate::dock_menu::open(ix, cx);
                    }),
                )
                // A middle click opens another copy of the program, as the taskbar's does.
                .on_mouse_down(
                    MouseButton::Middle,
                    cx.listener(move |this: &mut Dock, _: &MouseDownEvent, _window, cx| {
                        this.middle(ix, cx);
                    }),
                );
            cell = match picture {
                Some(picture) => cell.child(img(picture).size(px(icon))),
                // No picture for this one: the shell would not give its icon (a Store app whose
                // window belongs to another program, a target that has gone). A flat tile read as
                // an empty slot and the row looked like it held fewer apps than it does, so the
                // tile carries the app's first letter and every slot reads as one.
                None => cell.child(
                    div()
                        .size(px((cell_side - 8.0).max(1.0)))
                        .rounded(px(10.0))
                        .bg(theme::tray())
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .text_size(theme::fs_11())
                                .text_color(theme::text())
                                .child(
                                    self.items
                                        .get(ix)
                                        .and_then(|item| item.name.chars().next())
                                        .map(|first| first.to_uppercase().to_string())
                                        .unwrap_or_default(),
                                ),
                        ),
                ),
            };
            // Which app is running, on the dock: a short line under the icon, as the taskbar marks
            // one. A pin that is only a pin stays bare, and the line is the theme's own signal
            // colour, so it reads in a dark theme and in a light one without a colour of its own.
            if self.items.get(ix).is_some_and(|item| item.is_running()) {
                // The icon grows downward while the pointer is on it (the cell keeps its own
                // height), so the line goes down with it: a mark left at the resting line would
                // end up under the middle of a grown icon.
                let drop = (icon - side).max(0.0) / 2.0;
                cell = cell.child(
                    div()
                        .absolute()
                        .left(px(0.0))
                        .right(px(0.0))
                        .bottom(px(-(RUNNING_GAP + drop)))
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .w(px(RUNNING_WIDTH * entered))
                                .h(px(RUNNING_HEIGHT))
                                .rounded(px(RUNNING_HEIGHT / 2.0))
                                .bg(theme::signal()),
                        ),
                );
            }
            app_cells.push(cell.into_any_element());
        }
        // One glass per bar: the row the theme put in it, in its own order, on its own island.
        let mut layers: Vec<AnyElement> = Vec::with_capacity(self.bars.len() + 1);
        // The bars are copied out: a cell that takes a click needs the dock itself, and a bar
        // borrowed from `self` while a listener asks for `&mut self` cannot both be held.
        let bars = self.bars.clone();
        for bar in &bars {
            let [left, y, measured, h] = self.box_in_window(bar.glass);
            // The width the row is about to ask for, from the slots themselves: a row that grew
            // after the geometry was measured still stands whole, centred on the same middle.
            // The row's own width, from the slots themselves and the widths they are drawn at
            // now: an app arriving widens it a frame at a time, and the glass with it.
            let w = measured.max(layout::middle_width(&self.sizes_of(&bar.slots), 0));
            let x = left - (w - measured) / 2.0;
            // What the window can show: a window narrower than the bar — the shell took a smaller
            // rectangle, or the view has not followed the window yet — drew the bar's left edge
            // alone, and the apps stand past it and read as gone. What is drawn is the part of the
            // bar the window holds, and the apps stay in the middle of that part.
            let view_w = f32::from(window.bounds().size.width);
            let (x, w) = {
                let right = if view_w > 1.0 {
                    (x + w).min(view_w)
                } else {
                    x + w
                };
                let left = x.max(0.0);
                (left, (right - left).max(0.0))
            };
            let mut row: Vec<AnyElement> = Vec::with_capacity(bar.slots.len());
            // A bar that fills the screen: the row's other slots stand at its left, the clock at
            // its right, and the apps keep the screen's middle.
            let mut left_zone: Vec<AnyElement> = Vec::new();
            let mut right_zone: Vec<AnyElement> = Vec::new();
            for slot in &bar.slots {
                match slot {
                    crate::settings::DockSlot::Apps => row.extend(app_cells.drain(..)),
                    other => {
                        // The search button is the row's one cell that answers a click: the dock
                        // never takes the keyboard, so it hands the search to a list of its own
                        // (`dock_search`), which rises over the bar and closes with Escape.
                        let cell = if *other == crate::settings::DockSlot::Search {
                            // `.id` first: `on_click` is a stateful element's.
                            Some(
                                div()
                                    .id("dock-search")
                                    .flex_none()
                                    .w(px(layout::SEARCH_WIDTH))
                                    .h(px(h))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(search_glyph())
                                    .on_click(cx.listener(
                                        |dock: &mut Dock, _: &ClickEvent, _window, cx| {
                                            crate::dock_search::open(cx, dock.bar_rect())
                                        },
                                    ))
                                    .into_any_element(),
                            )
                        } else {
                            self.row_cell(*other, side, px(h), cx)
                        };
                        if let Some(cell) = cell {
                            if self.look.full_width && *other == crate::settings::DockSlot::Clock {
                                right_zone.push(cell);
                            } else if self.look.full_width {
                                left_zone.push(cell);
                            } else {
                                row.push(cell);
                            }
                        }
                    }
                }
            }
            // The row inside the glass: one line, or three zones of a bar that fills the screen.
            // Equal weight on the two sides is what keeps the apps in the screen's middle
            // whatever stands beside them.
            let body = if self.look.full_width {
                // The zones are written in the order that puts the buttons at the left edge and the
                // clock at the right one in a left-to-right layout. A right-to-left one mirrors the
                // row, so the same children are written the other way round there: the clock stays
                // at the right edge in both, which is where the user looks for it — not beside the
                // start button, where the mirror put it.
                let rtl = atheer_ui::direction::is_rtl();
                let zone = |children: Vec<AnyElement>, flex: bool, end: bool| {
                    let mut zone = div()
                        .flex()
                        .items_center()
                        .gap(px(layout::ICON_GAP))
                        .children(children);
                    zone = if flex {
                        zone.flex_1().min_w_0()
                    } else {
                        zone.flex_none()
                    };
                    if end { zone.justify_end() } else { zone }
                };
                let (buttons, apps, clock) = (left_zone, row, right_zone);
                let mut body = div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .w_full()
                    .h_full()
                    .gap(px(layout::ICON_GAP));
                if rtl {
                    body = body
                        .child(zone(clock, true, false))
                        .child(zone(apps, false, false))
                        .child(zone(buttons, true, true));
                } else {
                    body = body
                        .child(zone(buttons, true, false))
                        .child(zone(apps, false, false))
                        .child(zone(clock, true, true));
                }
                body
            } else {
                // The capsule is the same row as the full-width bar, so it keeps the same ends:
                // the buttons at the left and the clock at the right in a left-to-right layout,
                // mirrored in a right-to-left one, exactly as the zones above are.
                let rtl = atheer_ui::direction::is_rtl();
                let mut body = div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_center()
                    .gap(px(layout::ICON_GAP));
                if rtl {
                    body = body.children(right_zone).children(row).children(left_zone);
                } else {
                    body = body.children(left_zone).children(row).children(right_zone);
                }
                body
            };
            layers.push(
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(w))
                    .h(px(h))
                    .rounded(px(radius))
                    .bg(glass_fill(&self.look))
                    .border_1()
                    // The glass's own two lines: a lit lip along the top and the shade under it.
                    // A border of one colour is a frame; these two are what make the bar read as a
                    // piece of glass over the desktop instead of a tinted rectangle.
                    .border_color(theme::glass_edge_low())
                    .flex()
                    .flex_row()
                    // The row stands on the glass's own padding, and the room the pointer's icon
                    // needs is made above it: centred, the row moved up by half of every pixel
                    // the bar grew by, and the icons read as jumping instead of growing.
                    .items_end()
                    .justify_center()
                    .gap(px(layout::ICON_GAP))
                    .px(px(layout::DOCK_PADDING))
                    .pb(px(layout::DOCK_PADDING))
                    // A right click on the bar itself is the dock's own menu: the one thing there
                    // is to choose for the dock alone is its theme, and it is chosen here, where
                    // the change is seen.
                    .on_mouse_down(
                        gpui::MouseButton::Right,
                        cx.listener(|dock: &mut Dock, _, _, cx| {
                            crate::dock_theme_picker::open(cx, dock.bar_rect())
                        }),
                    )
                    .children(backdrop_layer(&self.look, radius))
                    // The lit lip, one pixel, inside the corner: drawn over the fill and under the
                    // row, so an icon that grows over the bar covers it rather than being cut by it.
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left(px(radius))
                            .right(px(radius))
                            .h(px(1.0))
                            .bg(theme::glass_edge()),
                    )
                    .child(body)
                    .into_any_element(),
            );
        }
        // The decoration layer: over every bar, under the preview. Nothing is drawn in it yet.
        if let Some(decoration) = self.decoration_layer() {
            layers.push(decoration);
        }
        self.painted_pointer = self.pointer;
        div()
            .size_full()
            .on_mouse_move(cx.listener(
                |this: &mut Dock, event: &gpui::MouseMoveEvent, _window, cx| {
                    this.pointer_moved(event.position, cx);
                },
            ))
            // Where the dragged icon will land, said while it is still in the air.
            .drag_over::<DraggedApp>(|style, _, _, _| style.bg(theme::signal_wash()))
            .on_drop(cx.listener(|this, dragged: &DraggedApp, _window, cx| {
                cx.stop_propagation();
                this.reorder_to(dragged.ix, cx);
            }))
            .children(layers)
    }
}

impl Dock {
    /// The dock's decoration layer: where a seasonal decoration is drawn — a Christmas tree in
    /// December, lanterns in Ramadan, the Eid decoration — over the glass and under the preview.
    ///
    /// Nothing is drawn here today. The layer is the place for it: it is laid over every bar of a
    /// split dock, it moves and swells with the dock, and it is inside the window's region, so a
    /// decoration drawn here is clipped and hit-tested like the rest of the dock and needs no
    /// window, no region and no second view of its own.
    fn decoration_layer(&self) -> Option<AnyElement> {
        None
    }
}

/// The picture that follows the pointer while an icon is dragged along the row: the app itself,
/// drawn as an entity because `on_drag`'s constructor answers with one.
#[derive(Clone)]
struct DragGhost {
    dragged: DraggedApp,
}

impl Render for DragGhost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let ghost = div()
            .size(px(layout::ICON_REST))
            .rounded(px(12.0))
            .flex()
            .items_center()
            .justify_center()
            .bg(theme::paper());
        match self.dragged.picture.clone() {
            Some(picture) => ghost.child(img(picture).size(px(layout::ICON_REST))),
            None => ghost.child(
                div()
                    .text_size(theme::fs_11())
                    .text_color(theme::text())
                    .child(self.dragged.name.clone()),
            ),
        }
    }
}
