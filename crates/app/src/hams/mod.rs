// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Hams, the companion: the character (`art`), what he explains and the «؟» that asks him
//! (`guide`), and the window he stands in (`window`).
//!
//! He is drawn in a window of his own, never in the window he explains: that window is a
//! transparent pop-up whose region is only what he and his bubble draw, so the pointer reaches
//! everything around him and a click on him never takes the keyboard from what the user is doing.

mod art;
mod guide;
mod menu;
mod mood;
mod window;

pub(crate) use art::{Cycle, Palette, Pose, looping, still};
pub(crate) use guide::badge;
pub(crate) use window::{explain, open, open_story_once, remember_story, story_seen, tell};
