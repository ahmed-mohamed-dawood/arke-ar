// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! A window's own motion: the close the user asks for is drawn before the window goes, with the
//! animation pack they chose (`crates/ui/src/motion/pack.rs`).
//!
//! The window is not closed twice: the platform asks `on_window_should_close` first, and the
//! answer here is "not yet" once — long enough to draw the pack's close over the window's content
//! (a fade, and the slide the pack names) — and "yes" when it asks again, which the timer does by
//! closing the window itself. Motion off, or a pack with nothing to draw, closes at once.
//!
//! The state is kept by window id rather than in a view: the hook is asked from the platform's
//! thread, where the view isn't reachable, and every window has its own.
//!
//! What this cannot do: GPUI draws no transform on an element and no filter, so the catalog's
//! `scale`, `rotate` and `blur` are not drawn here. A close is a fade and a slide.

use std::collections::HashMap;
use std::time::Duration;

use gpui::{Animation, AnimationExt as _, AnyElement, IntoElement, Styled, WindowId, px};
use parking_lot::RwLock;

use crate::motion::pack::{self, Event};

/// What is being drawn for a window, and which ask it belongs to (a new one replays the drawing).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Playing {
    event: Event,
    serial: u64,
}

/// Every window's own motion, by window id.
static PLAYING: RwLock<Option<HashMap<WindowId, Playing>>> = RwLock::new(None);

/// Whether each window was maximized the last time it drew.
static MAXIMIZED: RwLock<Option<HashMap<WindowId, bool>>> = RwLock::new(None);

/// The windows whose close hook is registered.
static HOOKED: RwLock<Option<HashMap<WindowId, ()>>> = RwLock::new(None);

/// The next serial: a close asked twice draws twice.
static NEXT: RwLock<u64> = RwLock::new(0);

/// The motion being drawn for `window`, if any.
fn playing(window: WindowId) -> Option<Playing> {
    let playing = PLAYING.read();
    playing.as_ref().and_then(|map| map.get(&window).copied())
}

/// Whether this window's close hook is registered already.
pub(crate) fn hooked(window: WindowId) -> bool {
    let hooked = HOOKED.read();
    hooked.as_ref().is_some_and(|map| map.contains_key(&window))
}

/// Records the hook as registered, so the next frame doesn't register it again.
pub(crate) fn note_hooked(window: WindowId) {
    let mut hooked = HOOKED.write();
    hooked.get_or_insert_with(HashMap::new).insert(window, ());
}

/// Whether this window is drawing its close: the next ask lets it go.
pub(crate) fn closing(window: WindowId) -> bool {
    playing(window).is_some_and(|p| p.event == Event::Close)
}

/// Starts drawing `event` over `window`: how long it takes, or `None` when motion is off or the
/// chosen pack has nothing to draw, and the window should do what it was asked at once.
pub(crate) fn start(window: WindowId, event: Event) -> Option<Duration> {
    if !crate::motion::enabled() {
        return None;
    }
    let animation = pack::current(event)?;
    if animation.duration_ms == 0 {
        return None;
    }
    let serial = {
        let mut next = NEXT.write();
        *next = next.wrapping_add(1);
        *next
    };
    let mut playing = PLAYING.write();
    playing
        .get_or_insert_with(HashMap::new)
        .insert(window, Playing { event, serial });
    Some(Duration::from_millis(u64::from(animation.duration_ms)))
}

/// Stops drawing for `window` (its time is up, or the window came back).
pub(crate) fn stop(window: WindowId) {
    let mut playing = PLAYING.write();
    if let Some(map) = playing.as_mut() {
        map.remove(&window);
    }
}

/// Draws the chosen pack's minimize over `window`, then sends it to the taskbar. Without motion
/// (or with a pack that has none) it goes at once, as the system's button did.
pub(crate) fn minimize(window: &mut gpui::Window, cx: &mut gpui::App) {
    let id = window.window_handle().window_id();
    let Some(duration) = start(id, Event::Minimize) else {
        window.minimize_window();
        return;
    };
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(duration).await;
        let _ = handle.update(cx, |_, window, _| {
            stop(window.window_handle().window_id());
            window.minimize_window();
        });
    })
    .detach();
    cx.refresh_windows();
}

/// Notes whether `window` is maximized now: `true` when that just changed, which draws the pack's
/// maximize over its content once. The window itself is still Windows' (its snap layouts too), so
/// what moves is what is inside it.
pub(crate) fn maximized_changed(window: WindowId, maximized: bool) -> bool {
    let changed = {
        let mut seen = MAXIMIZED.write();
        let seen = seen.get_or_insert_with(HashMap::new);
        match seen.insert(window, maximized) {
            Some(before) => before != maximized,
            None => false,
        }
    };
    if changed {
        start(window, Event::Maximize);
    }
    changed
}

/// Forgets a window that is gone, so the maps don't keep an id that can't come back.
pub(crate) fn forget(window: WindowId) {
    stop(window);
    let mut maximized = MAXIMIZED.write();
    if let Some(map) = maximized.as_mut() {
        map.remove(&window);
    }
    let mut hooked = HOOKED.write();
    if let Some(map) = hooked.as_mut() {
        map.remove(&window);
    }
}

/// `root`, drawn as the window's motion has it: the pack's opacity and its two offsets. The
/// element keeps its place in the layout, so only what is seen moves.
pub(crate) fn dressed<E>(root: E, window: WindowId) -> AnyElement
where
    E: Styled + IntoElement + 'static,
{
    let Some(playing) = playing(window) else {
        return root.into_any_element();
    };
    let Some(animation) = pack::current(playing.event) else {
        return root.into_any_element();
    };
    let duration = Duration::from_millis(u64::from(animation.duration_ms.max(1)));
    let event = playing.event;
    root.with_animation(
        ("window-motion", playing.serial),
        Animation::new(duration),
        move |el, t| {
            let track = pack::track(event, t);
            el.opacity(track.opacity)
                .left(px(track.translate_x))
                .top(px(track.translate_y))
        },
    )
    .into_any_element()
}

/// The hook that draws a close before the window goes: register it once per window, in its first
/// frame. `false` from the hook keeps the window open for the length of the animation; the timer
/// here closes it, and the hook then answers `true`.
pub(crate) fn hook_close(window: &mut gpui::Window, cx: &mut gpui::App) {
    let id = window.window_handle().window_id();
    if hooked(id) {
        return;
    }
    note_hooked(id);
    window.on_window_should_close(cx, move |window, cx| {
        if closing(id) {
            forget(id);
            return true;
        }
        let Some(duration) = start(id, Event::Close) else {
            return true;
        };
        let handle = window.window_handle();
        cx.spawn(async move |cx| {
            cx.background_executor().timer(duration).await;
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        })
        .detach();
        // The frame that draws the first pose.
        cx.refresh_windows();
        false
    });
}
