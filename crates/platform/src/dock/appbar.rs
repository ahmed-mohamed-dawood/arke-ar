// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The dock as an appbar: the strip of the screen the shell keeps for it.
//!
//! Windows' appbars are the windows that own a strip of a monitor: the taskbar is one, and the
//! shell takes every appbar's strip out of the work area, which is what a maximised window fills.
//! A dock that only draws itself over the bottom of the screen changes nothing for the windows
//! below it — they still open to the screen's edge, and the dock covers their last few dozen
//! pixels. Registering as an appbar and asking for the bottom strip is what makes a maximised
//! window end above the dock.
//!
//! This file is the vocabulary and the arithmetic, built for every system so that its tests run
//! anywhere; `crate::windows::dock::appbar` is the three calls to the shell that use them.

use super::layout::Rect;

/// Which edge of a monitor a bar stands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    /// Down the left side.
    Left,
    /// Across the top.
    Top,
    /// Down the right side.
    Right,
    /// Across the bottom, where the taskbar and the dock are.
    Bottom,
}

/// The strip a bar on `edge` of `monitor` asks for, `thickness` device pixels deep and as long as
/// the edge. Pure.
pub fn wanted(monitor: Rect, edge: Edge, thickness: i32) -> Rect {
    let t = thickness.max(0);
    match edge {
        Edge::Left => Rect::new(monitor.left, monitor.top, monitor.left + t, monitor.bottom),
        Edge::Top => Rect::new(monitor.left, monitor.top, monitor.right, monitor.top + t),
        Edge::Right => Rect::new(
            monitor.right - t,
            monitor.top,
            monitor.right,
            monitor.bottom,
        ),
        Edge::Bottom => Rect::new(
            monitor.left,
            monitor.bottom - t,
            monitor.right,
            monitor.bottom,
        ),
    }
}

/// The strip to ask for after the shell has moved it out of the other bars' way: `queried` keeps
/// the edge the shell chose and gets back the depth the bar needs. The shell answers with a strip
/// that may be shorter than the one asked for (another bar on that edge, the taskbar among them),
/// and a bar that took the answer as it came would shrink to nothing. Pure.
pub fn adjusted(queried: Rect, edge: Edge, thickness: i32) -> Rect {
    let t = thickness.max(0);
    match edge {
        Edge::Left => Rect::new(queried.left, queried.top, queried.left + t, queried.bottom),
        Edge::Top => Rect::new(queried.left, queried.top, queried.right, queried.top + t),
        Edge::Right => Rect::new(
            queried.right - t,
            queried.top,
            queried.right,
            queried.bottom,
        ),
        Edge::Bottom => Rect::new(
            queried.left,
            queried.bottom - t,
            queried.right,
            queried.bottom,
        ),
    }
}

/// What the shell told the bar's window since the last time it was asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Note {
    /// A bar was added, removed or moved: the strip has to be asked for again.
    PosChanged,
    /// The taskbar's own auto-hide or always-on-top state changed.
    StateChanged,
    /// A full-screen application opened or closed: the dock steps out of its way, or comes back.
    Fullscreen,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 1920 x 1080 screen.
    const MONITOR: Rect = Rect::from_xywh(0, 0, 1920, 1080);

    #[test]
    fn the_strip_is_as_long_as_the_edge_and_as_deep_as_asked() {
        let bottom = wanted(MONITOR, Edge::Bottom, 76);
        assert_eq!(bottom, Rect::new(0, 1080 - 76, 1920, 1080));
        assert_eq!(bottom.width(), MONITOR.width());
        assert_eq!(bottom.height(), 76);
        assert_eq!(wanted(MONITOR, Edge::Top, 40), Rect::new(0, 0, 1920, 40));
        assert_eq!(wanted(MONITOR, Edge::Left, 40), Rect::new(0, 0, 40, 1080));
        assert_eq!(
            wanted(MONITOR, Edge::Right, 40),
            Rect::new(1920 - 40, 0, 1920, 1080)
        );
    }

    #[test]
    fn a_strip_of_no_depth_is_no_strip() {
        assert_eq!(
            wanted(MONITOR, Edge::Bottom, 0),
            Rect::new(0, 1080, 1920, 1080)
        );
        assert_eq!(
            wanted(MONITOR, Edge::Bottom, -10),
            wanted(MONITOR, Edge::Bottom, 0)
        );
    }

    #[test]
    fn the_shells_answer_keeps_its_edge_and_gets_its_depth_back() {
        // the shell slid the strip up out of the taskbar's way and answered with a short one
        let queried = Rect::new(0, 900, 1920, 1040);
        assert_eq!(
            adjusted(queried, Edge::Bottom, 76),
            Rect::new(0, 1040 - 76, 1920, 1040),
            "the bottom the shell gave, the depth the dock needs"
        );
        assert_eq!(
            adjusted(Rect::new(0, 0, 1920, 500), Edge::Top, 40),
            Rect::new(0, 0, 1920, 40)
        );
        assert_eq!(
            adjusted(Rect::new(100, 0, 800, 1080), Edge::Left, 40),
            Rect::new(100, 0, 140, 1080)
        );
        assert_eq!(
            adjusted(Rect::new(100, 0, 800, 1080), Edge::Right, 40),
            Rect::new(760, 0, 800, 1080)
        );
    }

    #[test]
    fn a_second_monitor_keeps_its_strip_on_itself() {
        let second = Rect::from_xywh(1920, 0, 1280, 1024);
        let strip = wanted(second, Edge::Bottom, 80);
        assert_eq!(strip, Rect::new(1920, 1024 - 80, 3200, 1024));
        assert_eq!(strip.left, second.left, "not on the first monitor");
    }
}
