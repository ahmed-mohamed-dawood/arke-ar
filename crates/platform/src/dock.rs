// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.
// Taken from rustyfiles (MIT), crates/rf-win/src/dock, commit 6598638280356b5477dfdb42015b336fca84b72e

//! The dock: a bar of application icons that floats above the Windows taskbar.
//!
//! Ported from [rustyfiles](https://github.com/gelenmedya/rustyfiles) (MIT, see
//! `THIRD_PARTY_NOTICES.md`), which has one of these in Rust and GPUI as Atheer does. Only the
//! first part of it is here: the dock floats over the taskbar and leaves the taskbar alone.
//! It does not hide it, does not reserve screen space through the shell's toolbar band, and
//! keeps no guard process, so whatever the dock does the taskbar keeps working.
//!
//! The neutral half is in this module and in its children, and is built for every system so
//! that its tests run anywhere:
//!
//! | file | what it is | pure |
//! |---|---|---|
//! | [`layout`] | the island's glass from a work area and a scale, the larger window around it | all of it |
//! | [`hit`] | which part of the window takes the pointer (the glass and the icons standing out of it), and the window region that lets the rest through | the pieces |
//! | [`model`] | the pinned apps and the running windows merged into one row, and what a click does | all of it |
//!
//! The system's half is `crate::windows::dock`, re-exported here as [`system`]: the window's
//! style and its procedure, the region, the running windows, the pins and the icons.
//!
//! WHY A WINDOW REGION, in short (the whole account is in [`hit`]): an island's window is bigger
//! than its glass, and its pixels are DirectComposition's, which the system cannot hit test. A
//! region is the one thing that makes the margin outside the glass let the pointer through to
//! whatever lies below, in any process, the taskbar included.

pub mod appbar;
pub mod hit;
pub mod layout;
pub mod model;
pub mod preview;
pub mod stay;

/// The system's side of the dock: `crate::windows::dock::system`.
#[cfg(windows)]
pub use crate::windows::dock::system;

/// The same names and signatures, answering with nothing. Every system that is not Windows builds
/// it: the dock's own code is `cfg(windows)`, but two things outside the dock — the mascot's
/// window and the Start menu shortcut — name these functions without a `cfg` of their own, and a
/// stand-in that answers with nothing is what lets them compile there. It runs nothing.
#[cfg(not(windows))]
pub mod system;

/// The taskbar while the dock is up: `crate::windows::dock::taskbar`.
#[cfg(windows)]
pub use crate::windows::dock::taskbar;

/// See [`system`]: the taskbar's half of the same stand-in.
#[cfg(all(not(windows), feature = "dock-typecheck"))]
pub mod taskbar;

pub use hit::Part;
pub use layout::{Placement, Rect};
pub use model::{Click, Item, Pinned, Running};
