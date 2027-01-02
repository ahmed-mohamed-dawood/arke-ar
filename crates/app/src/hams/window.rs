// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Hams's own window: where he stands, how he gets to what he explains, and the bubble he says it
//! in.
//!
//! He is not drawn in the window he explains (the explorer's): his window is a pop-up of its own,
//! transparent and never activated, made the way the dock's is. At rest it is a small square at
//! the corner of the work area, and its region is that square alone, so the pointer reaches
//! everything around him. While he travels, and while a bubble is open, the window covers the
//! monitor and its region is only what he and the bubble draw: the rest of the screen is
//! transparent and the pointer goes through it.
//!
//! At rest nothing here asks for a frame. The flight is the one animation, and the bubble after it
//! is drawn once and left alone.
//!
//! What the window does not do: a click outside the bubble does not close it. The region is what
//! makes the pointer go through the window, and a click that goes through is a click this window
//! never hears; closing it is the bubble's button, a right click, or a click on Hams.

use std::time::{Duration, Instant};

use gpui::{
    Animation, AnimationExt as _, App, Bounds, Context, IntoElement, MouseButton, ParentElement,
    Pixels, Point, Render, Styled, Window, WindowBackgroundAppearance, WindowBounds, WindowHandle,
    WindowKind, WindowOptions, div, point, prelude::*, px, size,
};
use rust_i18n::t;

use super::art::{self, Cycle, Palette, Pose};
use super::guide::{self, Anchor};
use super::mood::{Act, Mood};
use crate::motion;
use crate::theme;

/// How long he takes to cross from where he is to the element he explains.
const FLIGHT: Duration = Duration::from_millis(280);
/// How long after he lands the bubble opens.
const AFTER_LANDING: Duration = Duration::from_millis(60);
/// The side of the character, in design pixels.
const SIDE: f32 = 48.;
/// The bubble's width, in design pixels.
const BUBBLE_W: f32 = 320.;
/// The tallest the bubble is measured as when the window's region is worked out: the bubble is
/// laid out by its text, and this is the box it may not leave.
const BUBBLE_H: f32 = 210.;
/// The room between him and the bubble.
const BUBBLE_GAP: f32 = 10.;
/// The room between him and the edge of the work area when he stands.
const EDGE: f32 = 16.;
/// The corner of his own square, in design pixels.
const ROUND: f32 = 10.;

/// What he is drawn as: one drawing, or a loop that turns from its own clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Motion {
    /// A single drawing, held until the next one.
    Still(Pose),
    /// A loop, and when it started.
    Loop(Cycle, Instant),
}

/// What he is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    /// Standing where he was left.
    Standing,
    /// On his way to an element.
    Flying,
    /// Sitting beside an element with its bubble open.
    Explaining,
    /// On the About page, telling the story.
    Telling,
}

/// The window, once it exists.
#[derive(Default)]
struct Open(Option<WindowHandle<Hams>>);

impl gpui::Global for Open {}

/// Opens Hams's window, or says why it could not. Called once, after the app is up.
pub(crate) fn open(cx: &mut App) {
    if cx.default_global::<Open>().0.is_some() {
        return;
    }
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            Point::default(),
            size(px(SIDE), px(SIDE)),
        ))),
        titlebar: None,
        // He never takes the keyboard: nothing he says is typed, and a click on him must not take
        // the user out of what they are doing.
        focus: false,
        show: false,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    match cx.open_window(options, |window, cx| cx.new(|cx| Hams::new(window, cx))) {
        Ok(handle) => {
            cx.default_global::<Open>().0 = Some(handle);
            let _ = handle.update(cx, |hams, window, cx| {
                hams.watch(cx);
                hams.act(cx);
            });
            // The window is placed from a deferred callback rather than here. `fit` moves it
            // (`place`) and cuts its region (`set_region`), and Windows answers SetWindowPos and
            // SetWindowRgn with WM_MOVE and WM_SIZE on this same thread, at once. This runs inside
            // `App::run`, which holds the App borrowed for the whole of it
            // (`third_party/gpui-pre/src/app.rs:319`), so gpui's handler for those messages borrows
            // the App again and panics with "RefCell already borrowed": the move, the resize and
            // the frame that follows are dropped, and nothing of the window is ever presented.
            cx.defer(move |cx| {
                let _ = handle.update(cx, |hams, window, cx| hams.fit(window, cx));
            });
        }
        Err(err) => log::error!("hams: the window could not be opened: {err:#}"),
    }
}

/// Sends Hams to `anchor` and opens what it explains. Opens his window if it is not open yet.
pub(crate) fn explain(anchor: Anchor, cx: &mut App) {
    open(cx);
    let Some(handle) = cx.default_global::<Open>().0 else {
        return;
    };
    let _ = handle.update(cx, |hams, window, cx| hams.fly_to(anchor, window, cx));
}

/// Tells the story on the About page, from its first step.
pub(crate) fn tell(cx: &mut App) {
    open(cx);
    let Some(handle) = cx.default_global::<Open>().0 else {
        return;
    };
    let _ = handle.update(cx, |hams, window, cx| hams.tell_story(window, cx));
}

/// The About page was opened this session and asked for the story.
#[derive(Default)]
struct Asked(bool);

impl gpui::Global for Asked {}

/// Opens the story the first time the About page is drawn, unless it was told before. A page
/// that draws again and again (a resize, a scroll) asks once.
pub(crate) fn open_story_once(cx: &mut App) {
    if cx.default_global::<Asked>().0 || story_seen(cx) {
        return;
    }
    cx.default_global::<Asked>().0 = true;
    tell(cx);
}

/// Whether the story was told before, so the About page does not open it by itself again.
pub(crate) fn story_seen(cx: &mut App) -> bool {
    crate::settings::SettingsStore::global(cx)
        .read(cx)
        .settings
        .hams_guide_seen
}

/// Remembers that the story was told.
pub(crate) fn remember_story(cx: &mut App) {
    let store = crate::settings::SettingsStore::global(cx);
    store.update(cx, |store, cx| {
        store.settings.hams_guide_seen = true;
        cx.notify();
    });
}

/// A rectangle in device pixels, in the screen's own coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl Rect {
    const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    fn width(self) -> i32 {
        self.right - self.left
    }

    fn height(self) -> i32 {
        self.bottom - self.top
    }
}

/// A length in pixels, in whole device pixels.
fn whole(value: f32) -> i32 {
    value.round() as i32
}

/// The easing of the flight: slow to leave, slow to land.
fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    if t < 0.5 {
        4. * t * t * t
    } else {
        1. - (-2. * t + 2.).powi(3) / 2.
    }
}

/// The view: him, and the bubble he has open.
pub(crate) struct Hams {
    hwnd: isize,
    scale: f32,
    phase: Phase,
    /// The corner of his square, in screen pixels: where he stands, or where he is going.
    at: Point<Pixels>,
    /// Where the flight started and where it ends.
    from: Point<Pixels>,
    to: Point<Pixels>,
    started: Instant,
    /// Counts flights, so each one is an animation of its own.
    serial: u64,
    /// The element he is explaining, while a bubble is open.
    anchor: Option<Anchor>,
    /// The step of the story, on the About page.
    step: usize,
    /// The window's rectangle as it is, and as it was asked for (device pixels).
    place: Rect,
    wanted: Option<Rect>,
    /// Whether the palette of the hidden mode is the one drawn.
    hidden: bool,
    /// The drawing he shows, or the loop he is turning.
    motion: Motion,
    /// What he is doing with himself, and since when.
    mood: Mood,
    changed: Instant,
    /// When something last happened: the drift off is measured from here.
    quiet: Instant,
}

impl Hams {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let hwnd = crate::shell::window_ref(window).map_or(0, |handle| handle.raw());
        let mut hams = Self {
            hwnd,
            scale: 1.0,
            phase: Phase::Standing,
            at: Point::default(),
            from: Point::default(),
            to: Point::default(),
            started: Instant::now(),
            serial: 0,
            anchor: None,
            step: 0,
            place: Rect::default(),
            wanted: None,
            hidden: false,
            motion: Motion::Still(Pose::Idle),
            mood: Mood::Awake,
            changed: Instant::now(),
            quiet: Instant::now(),
        };
        hams.fit(window, cx);
        hams
    }

    /// Whether he travels at all: the setting, and the system's own "no motion" with it.
    fn travels(&self, cx: &mut App) -> bool {
        crate::settings::SettingsStore::global(cx)
            .read(cx)
            .settings
            .hams_motion
            && motion::enabled()
    }

    /// Where he is now, between [`Self::from`] and [`Self::to`] while he flies.
    fn now(&self) -> Point<Pixels> {
        if self.phase != Phase::Flying {
            return self.at;
        }
        let t = ease_in_out(self.started.elapsed().as_secs_f32() / FLIGHT.as_secs_f32());
        point(
            self.from.x + (self.to.x - self.from.x) * t,
            self.from.y + (self.to.y - self.from.y) * t,
        )
    }

    /// Sends him to `anchor` and opens its bubble.
    fn fly_to(&mut self, anchor: Anchor, window: &mut Window, cx: &mut Context<Self>) {
        self.quiet = Instant::now();
        let from = self.now();
        let to = anchor.seat();
        self.anchor = Some(anchor);
        self.hidden = anchor.id == "dock.hams";
        if !self.travels(cx) {
            // No flight: he is beside the element at once, and only the bubble fades in.
            self.at = to;
            self.phase = Phase::Explaining;
            self.fit(window, cx);
            cx.notify();
            return;
        }
        self.from = from;
        self.to = to;
        self.at = to;
        self.started = Instant::now();
        self.serial += 1;
        self.phase = Phase::Flying;
        self.fit(window, cx);
        cx.notify();
        let landed = FLIGHT + AFTER_LANDING;
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(landed).await;
            this.update_in(cx, |hams, window, cx| {
                if hams.phase == Phase::Flying {
                    hams.phase = Phase::Explaining;
                    hams.fit(window, cx);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Opens the story, from its first step.
    fn tell_story(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.quiet = Instant::now();
        self.step = 0;
        self.phase = Phase::Telling;
        self.anchor = None;
        self.fit(window, cx);
        cx.notify();
    }

    /// Holds one drawing until another is asked for. This is also how a loop is stopped: there is
    /// no timer to cancel, the next drawing simply is not a loop.
    pub(crate) fn show(&mut self, pose: Pose, cx: &mut Context<Self>) {
        self.motion = Motion::Still(pose);
        cx.notify();
    }

    /// Turns a loop. The drawing changes two to seven times a second, so the ticker runs at the
    /// loop's own step, not at the frame rate: between two drawings nothing asks for a frame.
    pub(crate) fn play(&mut self, cycle: Cycle, cx: &mut Context<Self>) {
        self.motion = Motion::Loop(cycle, Instant::now());
        cx.notify();
        let step = cycle.period() / u32::from(cycle.drawings());
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(step).await;
                let turning = this
                    .update(cx, |hams, cx| {
                        if matches!(hams.motion, Motion::Loop(turning, _) if turning == cycle) {
                            cx.notify();
                            true
                        } else {
                            false
                        }
                    })
                    .unwrap_or(false);
                if !turning {
                    break;
                }
            }
        })
        .detach();
    }

    /// Starts the clock that lets him drift off. It sleeps until the moment the mood could move
    /// on, and no longer: standing still for three minutes is three minutes of no wakeups.
    fn watch(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| loop {
            let Ok(wait) = this.update(cx, |hams, _| hams.wait()) else {
                break;
            };
            cx.background_executor().timer(wait).await;
            if this.update(cx, |hams, cx| hams.tick(cx)).is_err() {
                break;
            }
        })
        .detach();
    }

    /// How long until the drift could move him on.
    fn wait(&self) -> Duration {
        let now = Instant::now();
        self.mood.next(
            now.saturating_duration_since(self.quiet),
            now.saturating_duration_since(self.changed),
        )
    }

    /// One tick: the quiet time decides how far he has drifted, and how long a mood has been held
    /// decides when a reaction is over.
    fn tick(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        let quiet = now.saturating_duration_since(self.quiet);
        let held = now.saturating_duration_since(self.changed);
        let next = self.mood.after(quiet, held);
        if next != self.mood {
            self.mood = next;
            self.changed = now;
            self.act(cx);
        }
    }

    /// Shows what the mood asks for, unless that is what he is showing already: a mood that has
    /// not changed costs nothing.
    fn act(&mut self, cx: &mut Context<Self>) {
        let moving = self.travels(cx);
        match (self.mood.act(moving), self.motion) {
            (Act::Still(pose), Motion::Still(showing)) if pose == showing => {}
            (Act::Loop(cycle), Motion::Loop(showing, _)) if cycle == showing => {}
            (Act::Still(pose), _) => self.show(pose, cx),
            (Act::Loop(cycle), _) => self.play(cycle, cx),
        }
    }

    /// A click on him: he answers it, and the drift starts again from here. A reaction ends on
    /// its own, so it asks for one wake at the moment it ends and nothing after that.
    fn poke(&mut self, cx: &mut Context<Self>) {
        self.quiet = Instant::now();
        self.mood = self.mood.poked();
        self.changed = self.quiet;
        self.act(cx);
        let wait = self.mood.next(Duration::ZERO, Duration::ZERO);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |hams, cx| hams.tick(cx));
        })
        .detach();
    }

    /// Closes the bubble and sends him back to where he stands.
    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.anchor.is_none() && self.phase == Phase::Standing {
            return;
        }
        self.anchor = None;
        self.phase = Phase::Standing;
        self.hidden = false;
        self.fit(window, cx);
        cx.notify();
    }

    /// The next step of the story.
    fn next_step(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.step + 1 >= STORY.len() {
            remember_story(cx);
            self.dismiss(window, cx);
            return;
        }
        self.step += 1;
        cx.notify();
    }

    /// The screen he is on: the monitor's rectangle and its scale.
    fn screen(&self) -> Option<atheer_platform::dock::system::Screen> {
        atheer_platform::dock::system::screen(self.hwnd)
    }

    /// Where he stands when nothing is happening: the corner of the work area.
    fn home(&self, screen: &atheer_platform::dock::system::Screen) -> Point<Pixels> {
        let side = SIDE * screen.scale;
        let edge = EDGE * screen.scale;
        point(
            px(screen.work.right as f32 - side - edge),
            px(screen.work.bottom as f32 - side - edge),
        )
    }

    /// The rectangle the bubble takes, in device pixels, for the anchor he is at.
    fn bubble_rect(&self, screen: &atheer_platform::dock::system::Screen, own: Rect) -> Option<Rect> {
        let anchor = self.anchor?;
        let gap = whole(BUBBLE_GAP * screen.scale);
        let wide = whole(BUBBLE_W * screen.scale);
        let tall = whole(BUBBLE_H * screen.scale);
        let left_of = own.left - gap - wide;
        let left = if left_of >= screen.monitor.left + gap {
            left_of
        } else {
            own.right + gap
        };
        let wanted = whole(f32::from(anchor.rect.origin.y)) - tall / 3;
        let top = wanted.clamp(
            screen.monitor.top + gap,
            (screen.monitor.bottom - tall - gap).max(screen.monitor.top + gap),
        );
        Some(Rect::new(left, top, left + wide, top + tall))
    }

    /// Works out the window and its region, and asks the shell for them when they changed.
    fn fit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(screen) = self.screen() else {
            return;
        };
        self.scale = screen.scale;
        if self.phase == Phase::Standing && self.anchor.is_none() {
            self.at = self.home(&screen);
        }
        let side = whole(SIDE * screen.scale);
        let corner = self.now();
        let own = Rect::new(
            whole(f32::from(corner.x)),
            whole(f32::from(corner.y)),
            whole(f32::from(corner.x)) + side,
            whole(f32::from(corner.y)) + side,
        );
        // At rest the window is his own square; with a bubble open, or a flight running, it is the
        // whole monitor, so the bubble and the path are inside it.
        let busy = self.phase != Phase::Standing;
        let want = if busy {
            Rect::new(
                screen.monitor.left,
                screen.monitor.top,
                screen.monitor.right,
                screen.monitor.bottom,
            )
        } else {
            own
        };
        if self.wanted.is_none() && want == self.place {
            self.fit_view(window, cx);
            return;
        }
        self.wanted = Some(want);
        let entity = cx.entity();
        cx.defer(move |cx| {
            entity.update(cx, |hams, cx| hams.apply(cx));
        });
        self.fit_view(window, cx);
    }

    /// Tells GPUI the size of the window it draws in: the shell sizes it, and nothing else tells
    /// the view (`dock::fit_view`).
    fn fit_view(&self, window: &mut Window, cx: &mut Context<Self>) {
        let scale = if self.scale > 0.0 { self.scale } else { 1.0 };
        let want = size(
            px(self.place.width() as f32 / scale),
            px(self.place.height() as f32 / scale),
        );
        if f32::from(want.width) < 1.0
            || f32::from(want.height) < 1.0
            || window.bounds().size == want
        {
            return;
        }
        window.defer(cx, move |window, _| window.resize(want));
    }

    /// Puts the window where [`Self::fit`] decided, and makes its region what he and the bubble
    /// draw. Deferred out of the frame that measured them (`dock::apply_place`).
    fn apply(&mut self, cx: &mut Context<Self>) {
        let Some(want) = self.wanted.take() else {
            return;
        };
        if self.hwnd == 0 {
            self.wanted = Some(want);
            return;
        }
        let placed = atheer_platform::dock::system::place(
            self.hwnd,
            atheer_platform::dock::layout::Rect::new(want.left, want.top, want.right, want.bottom),
        );
        if !placed {
            // The shell did not take it: ask again on the next turn of the loop.
            self.wanted = Some(want);
            return;
        }
        self.place = want;
        let scale = if self.scale > 0.0 { self.scale } else { 1.0 };
        let corner = self.now();
        let side = SIDE * scale;
        let own = [
            (f32::from(corner.x) - want.left as f32) / scale,
            (f32::from(corner.y) - want.top as f32) / scale,
            side / scale,
            side / scale,
        ];
        let bubbles: Vec<[f32; 4]> = match self.screen() {
            Some(screen) => self
                .bubble_rect(
                    &screen,
                    Rect::new(
                        whole(f32::from(corner.x)),
                        whole(f32::from(corner.y)),
                        whole(f32::from(corner.x)) + whole(side),
                        whole(f32::from(corner.y)) + whole(side),
                    ),
                )
                .map(|bubble| {
                    [
                        (bubble.left - want.left) as f32 / scale,
                        (bubble.top - want.top) as f32 / scale,
                        bubble.width() as f32 / scale,
                        bubble.height() as f32 / scale,
                    ]
                })
                .into_iter()
                .collect(),
            None => Vec::new(),
        };
        let parts =
            atheer_platform::dock::hit::parts(own, ROUND, &bubbles, want.width(), want.height());
        atheer_platform::dock::hit::set_region(self.hwnd, &parts);
        atheer_platform::dock::system::set_visible(self.hwnd, true);
        cx.notify();
    }

    /// Where he is drawn in the window, in the window's own pixels.
    fn local(&self) -> Point<Pixels> {
        let corner = self.now();
        let scale = if self.scale > 0.0 { self.scale } else { 1.0 };
        point(
            px((f32::from(corner.x) - self.place.left as f32) / scale),
            px((f32::from(corner.y) - self.place.top as f32) / scale),
        )
    }

    /// The bubble beside him, if one is open.
    fn bubble(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let anchor = self.anchor?;
        let entry = guide::entry(anchor.id)?;
        let scale = if self.scale > 0.0 { self.scale } else { 1.0 };
        let mine = self.local();
        let right = mine.x + px(SIDE) + px(BUBBLE_GAP);
        let left = mine.x - px(BUBBLE_W) - px(BUBBLE_GAP);
        let side = if f32::from(left) >= 0. { left } else { right };
        let wanted = (f32::from(anchor.rect.origin.y) - self.place.top as f32) / scale;
        let top = px((wanted - BUBBLE_H / 3.).max(0.));
        let line = |label: &'static str, body: gpui::SharedString| {
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(theme::fs_11())
                        .text_color(theme::text_muted())
                        .child(t!(label).into_owned()),
                )
                .child(div().text_size(theme::fs_12()).child(body))
        };
        Some(
            div()
                .id("hams-bubble")
                .absolute()
                .left(side)
                .top(top)
                .w(px(BUBBLE_W))
                .flex()
                .flex_col()
                .gap(px(8.))
                .p(px(12.))
                .rounded(theme::r_paper())
                .bg(theme::surface())
                .border_1()
                .border_color(theme::wash_strong())
                .shadow(theme::elev_float())
                .text_color(theme::text())
                .child(
                    div()
                        .text_size(theme::fs_13())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(entry.title),
                )
                .child(line("guide.section.what", entry.what))
                .child(line("guide.section.how", entry.how))
                .child(line("guide.section.tip", entry.tip))
                .child(
                    div()
                        .id("hams-ok")
                        .ml_auto()
                        .px(px(10.))
                        .py(px(4.))
                        .rounded(theme::r_row())
                        .bg(theme::wash_strong())
                        .text_size(theme::fs_12())
                        .cursor_pointer()
                        .child(t!("guide.ok").into_owned())
                        .on_click(cx.listener(|this, _: &gpui::ClickEvent, window, cx| {
                            this.dismiss(window, cx);
                        })),
                )
                .with_animation("hams-bubble-in", motion::menu_enter(), motion::fade_in)
                .into_any_element(),
        )
    }

    /// The story on the About page: the step it is on, and the button to the next one.
    fn story(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        if self.phase != Phase::Telling {
            return None;
        }
        let step = self.step.min(STORY.len() - 1);
        let last = step + 1 == STORY.len();
        Some(
            div()
                .id("hams-story")
                .absolute()
                .right(px(EDGE))
                .bottom(px(EDGE + SIDE))
                .w(px(420.))
                .flex()
                .flex_col()
                .gap(px(10.))
                .p(px(16.))
                .rounded(theme::r_paper())
                .bg(theme::surface())
                .border_1()
                .border_color(theme::wash_strong())
                .shadow(theme::elev_float())
                .text_color(theme::text())
                .child(
                    div()
                        .text_size(theme::fs_14())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(t!("guide.story.title").into_owned()),
                )
                .child(
                    div()
                        .text_size(theme::fs_12())
                        .line_height(px(20.))
                        .child(gpui::SharedString::from(STORY[step])),
                )
                .child(
                    div()
                        .id("hams-story-next")
                        .ml_auto()
                        .px(px(12.))
                        .py(px(5.))
                        .rounded(theme::r_row())
                        .bg(theme::wash_strong())
                        .text_size(theme::fs_12())
                        .cursor_pointer()
                        .child(if last {
                            t!("guide.story.done").into_owned()
                        } else {
                            t!("guide.story.next").into_owned()
                        })
                        .on_click(cx.listener(|this, _: &gpui::ClickEvent, window, cx| {
                            this.next_step(window, cx);
                        })),
                )
                .with_animation("hams-story-in", motion::menu_enter(), motion::fade_in)
                .into_any_element(),
        )
    }
}

impl Render for Hams {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A flight and a bubble are drawn as their own pose; at rest he is whatever was asked for
        // last, which is the standing loop unless something else took it.
        let palette = Palette::of(self.hidden);
        // The flight's pose is the way it is going, and it is drawn inside the animation: an
        // element is not cloned frame after frame, it is made again from a drawing that is kept.
        let flight_pose = if self.to.x >= self.from.x {
            Pose::FlyR
        } else {
            Pose::FlyL
        };
        let corner = self.local();
        let scale = if self.scale > 0.0 { self.scale } else { 1.0 };
        let drawn = if self.phase == Phase::Flying {
            let from = self.from;
            let to = self.to;
            let place = self.place;
            let side = scale;
            let id = ("hams-flight", self.serial);
            div()
                .absolute()
                .left(corner.x)
                .top(corner.y)
                .with_animation(
                    id,
                    Animation::new(FLIGHT).with_easing(ease_in_out),
                    move |el, t| {
                        let t = t.clamp(0., 1.);
                        let x = f32::from(from.x) + (f32::from(to.x) - f32::from(from.x)) * t;
                        let y = f32::from(from.y) + (f32::from(to.y) - f32::from(from.y)) * t;
                        el.left(px((x - place.left as f32) / side))
                            .top(px((y - place.top as f32) / side))
                            .child(art::still(flight_pose, palette, px(SIDE)))
                    },
                )
                .into_any_element()
        } else {
            let showing = match (self.phase, self.motion) {
                (Phase::Explaining, _) => art::still(Pose::LookUp, palette, px(SIDE)),
                (Phase::Telling, _) => art::still(Pose::Happy, palette, px(SIDE)),
                (_, Motion::Loop(cycle, since)) => {
                    art::looping(cycle, since.elapsed(), palette, px(SIDE))
                }
                (_, Motion::Still(pose)) if self.hidden => {
                    art::still(if pose == Pose::Idle { Pose::Sly } else { pose }, palette, px(SIDE))
                }
                (_, Motion::Still(pose)) => art::still(pose, palette, px(SIDE)),
            };
            div()
                .absolute()
                .left(corner.x)
                .top(corner.y)
                .child(showing)
                .into_any_element()
        };
        div()
            .id("hams")
            .relative()
            .size_full()
            .on_click(cx.listener(|this, event: &gpui::ClickEvent, _window, cx| {
                // A left click is an answer; the right click that closes a bubble is not one.
                if !event.standard_click() {
                    return;
                }
                // The first click answers him, the second one asks for بسيط: its page in Settings,
                // which is both its rules and the box a sentence goes into.
                if event.click_count() >= 2 {
                    crate::workspace::open_basit(cx);
                    return;
                }
                this.poke(cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _: &gpui::MouseDownEvent, window, cx| {
                    this.dismiss(window, cx);
                }),
            )
            .child(drawn)
            .children(self.bubble(cx))
            .children(self.story(cx))
    }
}

/// The story the About page tells, a paragraph a step, in the project's own words (the author of
/// the project wrote them; they are quoted here, not written for the character).
pub(crate) const STORY: &[&str] = &[
    "أثير بدأ من سؤال واحد: ليه مفيش مستكشف ملفات بيتكلم عربي؟",
    "أحمد داود، ١٨ سنة، طالب نظم معلومات الأعمال في NCI. بيبني تطبيقات ومواقع من وهو في ثانوي صناعي — قسم التركيبات الكهربائية.",
    "أصعب حاجة كانت العربي: ويندوز كله متبني من الشمال لليمين، وكل شاشة لازم تتعكس من غير ما تبوظ.",
    "وبعدها الأداء: أثير لازم يشتغل ناعم على جهاز قديم — i7 جيل تالت وكرت ٢ جيجا. مفيش رفاهية.",
    "أثير مبني على مشروع Atheer المفتوح لصاحبه كويمسوراي، تحت ترخيص AGPL-3.0. الترخيص وحقوق المؤلف الأصلي محفوظين بالكامل، وده مبدأ مش إجراء.",
    "وآخر حاجة: البرنامج ده مش شركة. شخص واحد بيبنيه، وكل نسخة بتطلع أحسن من اللي قبلها.",
];
