// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Converting a file into another format, on this PC and with no network: which formats a file
//! can become, and what does the work for each of them.
//!
//! Three do the work, in this order of preference:
//! - Arke itself (`builtin.rs`): the images the `image` crate already reads and writes, and the
//!   text conversions that are a parse and a write. Nothing to download, so they work on a fresh
//!   install.
//! - FFmpeg (`ffmpeg.rs`): video and audio, and AVIF stills.
//! - LibreOffice (`office.rs`): documents, spreadsheets and presentations, and anything to PDF.
//!
//! The engines are other programs, downloaded once and kept (`engine.rs`). A conversion never
//! touches the network: the engines run on the file as it is.
//!
//! The list a file's menu offers is [`targets`]: every format the file can really become, its own
//! format left out. A format whose engine isn't installed is still offered (the menu says what it
//! needs); nothing is promised that would fail after the click.

pub mod builtin;
pub mod engine;
pub mod ffmpeg;
pub mod format;
pub mod job;
pub mod office;

pub use engine::Engine;
pub use format::{Doer, Format, Kind, Target, format_of, format_of_name, targets};
pub use job::{Failure, Job, Problem, Program, Sink, plan, run};
