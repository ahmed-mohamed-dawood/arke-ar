// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Atheer's Recap: a yearly summary of what the program did, kept on this computer and nowhere
//! else.
//!
//! The crate is deliberately plain: no GPUI, no network, no dependencies at all, so the counting,
//! the file format and the limits are testable with `cargo test -p recap` on any machine. The
//! window draws what [`snapshot::RecapSnapshot`] holds and asks [`export`] for a picture; it never
//! reads the disk while drawing.
//!
//! Three rules shape the code:
//!
//! - **Nothing on the hot path waits.** A file operation that finishes, a search, an answer from
//!   Smart Assist each send one small [`event::RecapEvent`] down a bounded channel with
//!   [`std::sync::mpsc::SyncSender::try_send`]: when the channel is full the event is dropped, so a
//!   copy of a hundred thousand files never slows down for statistics.
//! - **Nothing is written until it is worth writing.** A background thread folds the events into
//!   the year's numbers and sets a dirty flag. The file is written on a quiet timer, when the
//!   screen opens, or when the program closes, never once per operation.
//! - **Nothing breaks when the power goes.** A save writes `recap_YYYY.json.tmp`, flushes it, and
//!   renames it over the old file, so the file on disk is always a whole one.
//!
//! What it never keeps: file names, folder paths, or anything about a conversation. Counts, byte
//! totals and extension names only (`mp4`, `pdf`, `zip`).

#![forbid(unsafe_code)]
#![warn(missing_docs)]
// A failing test should stop right there, as the rest of the workspace's tests do.
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        reason = "a failing test should stop right there"
    )
)]

pub mod event;
pub mod export;
pub mod recorder;
pub mod scan;
pub mod settings;
pub mod snapshot;
pub mod stats;
pub mod store;

/// How many years of files are kept. The oldest goes when a sixth year starts.
pub const MAX_RECAP_YEARS: usize = 5;

/// How much one year's file may take. The schema is fixed and small, so this is a ceiling that a
/// bug would hit rather than a limit the program works near: with every extension slot filled a
/// year is a few kilobytes.
pub const MAX_YEAR_FILE_BYTES: usize = 20 * 1024;

/// How many extension names a year keeps. Anything past these is counted under `other`, so a year
/// of unusual work cannot grow the file.
pub const MAX_EXTENSIONS: usize = 32;

/// The extension name the ones past [`MAX_EXTENSIONS`] are counted under.
pub const OTHER_EXT: &str = "other";
