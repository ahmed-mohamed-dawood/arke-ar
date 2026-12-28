// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.
// Taken from rustyfiles (MIT), crates/rf-win/src/dock, commit 6598638280356b5477dfdb42015b336fca84b72e

//! The Windows side of the dock (`crate::dock`): the window that is an island, the region that
//! lets the pointer through, the programs that are open, the taskbar's pins, and the monitor the
//! dock stands on.
//!
//! | file | what it is |
//! |---|---|
//! | [`island`] | the window: its style, its procedure, where it is placed and how it is shown |
//! | [`hit`] | the window region, the one call that decides what takes the pointer |
//! | [`apps`] | the windows that are open, bringing one forward, putting it away, starting a program |
//! | [`pins`] | the taskbar's pinned programs, read-only |
//! | [`system`] | what the app asks for: the monitor, the row, the icons, and what changes them |
//!
//! NOT HERE, on purpose: rustyfiles has the glass, the hover previews, the magnified icons, the
//! Start panel, the tray strip, the desktop, the toolbar band that reserves screen space, the
//! taskbar's hiding and its guard process. The first phase floats a dock above the taskbar and
//! leaves the taskbar alone: no code here hides it, moves it, or takes screen space from the
//! windows, so whatever happens to the dock the taskbar keeps working.

pub mod appbar;
pub mod apps;
pub mod backdrop;
pub mod hit;
pub mod island;
pub mod pins;
pub mod shot;
pub mod system;
pub mod taskbar;
