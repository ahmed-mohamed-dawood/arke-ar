// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Smart Assist (المساعد الذكي): the assistant of Atheer, in a crate of its own.
//!
//! The local half lives here and nothing else does: reading a question, reading a sentence that
//! names files and folders, the plan a change becomes, the gate that decides what may leave the
//! machine, and the tools the model could ask for. No GPUI, no window, no widget.
//!
//! The model side is gone: Gemini was taken out of Atheer whole (no endpoint, no key, no chat
//! cache), so nothing here makes a network call and nothing here holds a secret. What stayed is
//! what reads a sentence without a model — Basit Reader's questions and plans ([`local`],
//! [`compound`], [`plan`]) — and the vocabulary the rest of the app already speaks ([`tools`],
//! [`safety`], [`prompt`]).
//!
//! [`intent`] is the one place a model could answer instead: the seam a classifier is asked
//! through, and a fastText reader behind it. Nothing asks it yet, and nothing loads a model.
pub mod compound;
pub mod host;
pub mod intent;
pub mod kb;
pub mod local;
pub mod plan;
pub mod prompt;
pub mod regex_samples;
pub mod registry;
pub mod safety;
pub mod settings;
pub mod tools;

pub use plan::{Action, Plan, PlanItem};
pub use settings::{HistoryMode, PermissionMode, Settings};
pub use tools::ToolName;
