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
/// The story's card on the About page: its width, and the tallest it is measured as when the
/// window's region is worked out.
const STORY_W: f32 = 420.;
const STORY_H: f32 = 320.;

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
                hams.fit(window, cx);
                hams.watch(cx);
                hams.act(cx);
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
    /// What of the window is his, as the shell last took it (device pixels, in the window's own
    /// coordinates): the same region is not asked for twice.
    region: Vec<atheer_platform::dock::hit::Part>,
    /// Whether the window has been shown, so that it is shown once.
    visible: bool,
    /// Where he was drawn last, so a flight asks for the region again only when he moved.
    drawn_at: Point<Pixels>,
    /// How many frames have been drawn: a window that stops drawing is told apart here.
    renders: u64,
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
            region: Vec::new(),
            visible: false,
            drawn_at: Point::default(),
            renders: 0,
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
        log::info!("hams: asked for {} from {from:?} to {to:?}", anchor.id);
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
                log::info!("hams: landing, phase {:?}", hams.phase);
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
        refresh(cx);
    }

    /// Turns a loop. The drawing changes two to seven times a second, so the ticker runs at the
    /// loop's own step, not at the frame rate: between two drawings nothing asks for a frame.
    pub(crate) fn play(&mut self, cycle: Cycle, cx: &mut Context<Self>) {
        self.motion = Motion::Loop(cycle, Instant::now());
        cx.notify();
        refresh(cx);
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
        if want != self.place {
            self.wanted = Some(want);
        }
        // The region is worked out again even when the window does not move: the box he draws in
        // at the same place is not the same box every time.
        place_soon(window, cx);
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

    /// Puts the window where [`Self::fit`] decided, and makes its region what he and what he says
    /// draw. Deferred out of the frame that measured them (`dock::apply_place`).
    fn apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hwnd == 0 {
            return;
        }
        if let Some(want) = self.wanted.take() && want != self.place {
            let placed = atheer_platform::dock::system::place(
                self.hwnd,
                atheer_platform::dock::layout::Rect::new(
                    want.left,
                    want.top,
                    want.right,
                    want.bottom,
                ),
            );
            if !placed {
                // The shell did not take it: ask again on the next turn of the loop.
                self.wanted = Some(want);
                return;
            }
            self.place = want;
            // GPUI learns the size and the place of the window it draws from the platform's own
            // resize and move messages, and those arrive while this callback holds the app: their
            // update is refused (`RefCell already borrowed`, the platform's `on_resize` and
            // `on_moved`), so the view kept the size the window was made in. It drew the flight
            // in a 48 px box, put the window back to that size, and the character was nowhere on
            // the screen and took no pointer. Told here, in the same call, the view has the
            // window it was placed in.
            window.bounds_changed(cx);
            cx.notify();
        }
        self.shape(cx);
        if !self.visible {
            self.visible = true;
            atheer_platform::dock::system::set_visible(self.hwnd, true);
        }
    }

    /// What he is drawn as: the flight's pose, the one he explains and tells the story in, or
    /// whatever was asked for last.
    fn shown(&self) -> art::What {
        match self.phase {
            Phase::Flying => art::What::Pose(if self.to.x >= self.from.x {
                Pose::FlyR
            } else {
                Pose::FlyL
            }),
            Phase::Explaining => art::What::Pose(Pose::LookUp),
            Phase::Telling => art::What::Pose(Pose::Happy),
            Phase::Standing => match self.motion {
                Motion::Loop(cycle, _) => art::What::Cycle(cycle),
                Motion::Still(pose) if self.hidden => {
                    art::What::Pose(if pose == Pose::Idle { Pose::Sly } else { pose })
                }
                Motion::Still(pose) => art::What::Pose(pose),
            },
        }
    }

    /// Makes the window's region what he and what he says draw: the box his own drawing covers
    /// where he is now, and the box of the bubble or the story. The system shows nothing outside
    /// the region and hit tests nothing outside it, so a region that does not follow him is a
    /// character taken off the screen: while he travels the window is the whole monitor, and the
    /// region is the only thing that says where in it he is.
    fn shape(&mut self, cx: &mut Context<Self>) {
        if self.hwnd == 0 {
            return;
        }
        let scale = if self.scale > 0.0 { self.scale } else { 1.0 };
        let corner = self.now();
        let side = SIDE * scale;
        // The box his drawing takes of his square, so the room the drawing leaves around him is
        // not a part of the window that answers a click.
        let ink = art::ink(self.shown(), Palette::of(self.hidden), whole(side), cx);
        let (left, top, wide, tall) = match ink {
            Some(ink) => (
                ink.left as f32,
                ink.top as f32,
                (ink.right - ink.left) as f32,
                (ink.bottom - ink.top) as f32,
            ),
            None => (0., 0., side, side),
        };
        // A frame is drawn where he was a frame ago: the region is grown by how far he can have
        // moved since, so the leading edge of a flight is not cut off by a region behind it.
        let lead = if self.phase == Phase::Flying { self.lead() } else { 0. };
        let own = [
            f32::from(corner.x) - self.place.left as f32 + left - lead,
            f32::from(corner.y) - self.place.top as f32 + top - lead,
            wide + 2. * lead,
            tall + 2. * lead,
        ];
        let said: Vec<[f32; 4]> = self
            .saying()
            .map(|said| {
                [
                    (said.left - self.place.left) as f32 - lead,
                    (said.top - self.place.top) as f32 - lead,
                    said.width() as f32 + 2. * lead,
                    said.height() as f32 + 2. * lead,
                ]
            })
            .into_iter()
            .collect();
        let parts = atheer_platform::dock::hit::parts(
            own,
            ROUND * scale,
            &said,
            self.place.width(),
            self.place.height(),
        );
        if parts == self.region {
            return;
        }
        log::info!(
            "hams: region {} parts (said {}) for place {:?}",
            parts.len(),
            said.len(),
            self.place
        );
        // Every piece, and the box the bubble asked for, in the window's own pixels: a bubble
        // that is drawn and not seen is told apart from a region that does not hold it here.
        let described: Vec<String> = parts
            .iter()
            .map(|part| match part {
                atheer_platform::dock::hit::Part::Round(round) => format!(
                    "round {},{}-{},{} r{}",
                    round.rect.left, round.rect.top, round.rect.right, round.rect.bottom,
                    round.radius
                ),
                atheer_platform::dock::hit::Part::Rect(rect) => format!(
                    "rect {},{}-{},{}",
                    rect.left, rect.top, rect.right, rect.bottom
                ),
            })
            .collect();
        log::info!(
            "hams: region pieces [{}] own {:?} bubble asked {:?}",
            described.join(" | "),
            own,
            said
        );
        let took = atheer_platform::dock::hit::set_region(self.hwnd, &parts);
        log::info!("hams: region taken {took} ({} parts)", parts.len());
        if took {
            self.region = parts;
        }
    }

    /// How far he can have moved in the time a frame takes, in device pixels: the flight's own
    /// speed, eased the way the flight is, so a region worked out a frame late still holds him.
    fn lead(&self) -> f32 {
        let span = f32::from(self.to.x - self.from.x)
            .abs()
            .max(f32::from(self.to.y - self.from.y).abs());
        // A frame is 16 ms of a 280 ms flight, and the easing moves him up to twice its average.
        span / 8. + 2.
    }

    /// The box of what he is saying, in device pixels: the bubble beside him, or the story's card
    /// on the About page. `None` when he is saying nothing.
    fn saying(&self) -> Option<Rect> {
        let Some(screen) = self.screen() else {
            log::info!("hams: no screen to work the box out from");
            return None;
        };
        let scale = if screen.scale > 0.0 { screen.scale } else { 1.0 };
        if self.phase == Phase::Telling {
            let wide = whole(STORY_W * scale);
            let tall = whole(STORY_H * scale);
            let right = self.place.right - whole(EDGE * scale);
            let bottom = self.place.bottom - whole((EDGE + SIDE) * scale);
            return Some(Rect::new(right - wide, bottom - tall, right, bottom));
        }
        let corner = self.now();
        let side = whole(SIDE * scale);
        let own = Rect::new(
            whole(f32::from(corner.x)),
            whole(f32::from(corner.y)),
            whole(f32::from(corner.x)) + side,
            whole(f32::from(corner.y)) + side,
        );
        self.bubble_rect(&screen, own)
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
        let Some(anchor) = self.anchor else {
            log::info!("hams: no bubble, no anchor (phase {:?})", self.phase);
            return None;
        };
        let Some(entry) = guide::entry(anchor.id) else {
            log::info!("hams: no bubble, no entry for {}", anchor.id);
            return None;
        };
        let scale = if self.scale > 0.0 { self.scale } else { 1.0 };
        // The bubble stands in the box the region already has for it: one box worked out once, so
        // what is drawn and what takes the pointer are the same rectangle, and neither is cut.
        let Some(said) = self.saying() else {
            log::info!("hams: no bubble, no box for {}", anchor.id);
            return None;
        };
        let left = px((said.left - self.place.left) as f32 / scale);
        let top = px((said.top - self.place.top) as f32 / scale);
        log::info!("hams: bubble {} at {said:?}, drawn at {left:?} {top:?}", anchor.id);
        // Each label is a key written where it is used: `t!` is given a literal, never a
        // variable, because a key it only meets at run time is handed back as the key.
        let line = |label: gpui::SharedString, body: gpui::SharedString| {
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(theme::fs_11())
                        .text_color(theme::text_muted())
                        .child(label),
                )
                .child(div().text_size(theme::fs_12()).child(body))
        };
        Some(
            div()
                .id("hams-bubble")
                .absolute()
                .left(left)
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
                .child(line(t!("guide.section.what").into_owned().into(), entry.what))
                .child(line(t!("guide.section.how").into_owned().into(), entry.how))
                .child(line(t!("guide.section.tip").into_owned().into(), entry.tip))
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
                .into_any_element(),
        )
    }
}

/// Asks for the region to be worked out again on the next turn of the loop, where nothing is
/// mid-borrow: a `SetWindowRgn` is answered on the spot, and this is called from a click, a timer
/// and a frame.
fn refresh(cx: &mut Context<Hams>) {
    let entity = cx.entity();
    cx.defer(move |cx| {
        entity.update(cx, |hams, cx| hams.shape(cx));
    });
}

/// Asks for the window to be placed, and its region made, on the next turn of the loop, with the
/// window in hand: GPUI has to be told about the window it was given (`Hams::apply`).
fn place_soon(window: &Window, cx: &mut Context<Hams>) {
    cx.defer_in(window, |hams, window, cx| hams.apply(window, cx));
}

impl Render for Hams {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A flight and a bubble are drawn as their own pose; at rest he is whatever was asked for
        // last, which is the standing loop unless something else took it.
        self.renders += 1;
        log::info!(
            "hams: render {} phase {:?} view {:?} window {:?} region {}",
            self.renders,
            self.phase,
            window.bounds().size,
            atheer_platform::dock::system::window_client(self.hwnd),
            self.region.len()
        );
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
            // The end of the flight is a moment of the clock, not a task: a window that draws no
            // frame for it (the loop stops asking once nothing is animating) left him flying for
            // good, with the bubble still to open and the timer that would have opened it never
            // run. Read here, from the clock the flight already keeps.
            if self.started.elapsed() >= FLIGHT + AFTER_LANDING {
                self.phase = Phase::Explaining;
                self.fit(window, cx);
                cx.notify();
            }
            // The region follows him while he travels. It is worked out from where he is, so a
            // frame drawn where it no longer is would be a frame the system clips away.
            let here = self.now();
            if here != self.drawn_at {
                self.drawn_at = here;
                place_soon(window, cx);
            }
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
            let showing = match self.shown() {
                art::What::Cycle(cycle) => {
                    let since = match self.motion {
                        Motion::Loop(turning, since) if turning == cycle => since.elapsed(),
                        _ => Duration::ZERO,
                    };
                    art::looping(cycle, since, palette, px(SIDE))
                }
                art::What::Pose(pose) => art::still(pose, palette, px(SIDE)),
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
