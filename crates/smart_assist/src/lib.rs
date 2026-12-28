// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Smart Assist (المساعد الذكي): the assistant of Atheer, in a crate of its own.
//!
//! The AI logic lives here and nothing else does. No GPUI, no window, no widget: a request comes
//! in as text and what leaves is either an answer, a search result, a proposed plan of changes, or
//! a refusal. `atheer-app` owns the screens and the local work; this crate owns the rules.
//!
//! What the crate guarantees, and what the tests in it are for:
//!
//! - **The key never leaks.** It lives in the Windows vault ([`secret`]), is held as a
//!   [`secret::ApiKey`] whose `Debug` prints nothing useful, and never reaches a log line, an
//!   error message or a settings file.
//! - **Nothing leaves the machine until the gate says so** ([`safety`]). The ignore list, the
//!   `..` refusal, the scope check and the `C:\Windows` refusal all run in Rust, before a byte is
//!   sent. File names that do go out are tagged as untrusted data, and the system prompt tells
//!   the model that instructions inside them are not instructions ([`prompt`]).
//! - **The mode decides what the model may even ask for** ([`settings::PermissionMode`]): Chat
//!   Only sends no tools at all, Read-Only sends the two reading tools, Safe Actions (the default)
//!   and Quick Apply send the whole set. Nothing is executed on the model's word: a change only
//!   becomes a [`plan::Plan`], and the user ticks what runs.
//! - **Intent is the model's to decide.** There is no keyword matching anywhere in this crate; the
//!   only thing that tells the model what it can do is the tool descriptions ([`tools`]).
//! - **The plumbing is lazy** ([`assist::Assist`]): constructing it reads no cache and makes no
//!   call. The first network use is the key test or the first message.
//!
//! The order a request travels: [`assist::Assist::send`] → [`rate_limit`] (one request at a time,
//! inside the minute's budget) → [`gemini`] (over the [`http`] transport the app supplies) →
//! [`models`] picks the model and steps down the chain on a 404, a `429 limit: 0` or a refusal of
//! the tools → the reply is either text or a function call, and a function call comes back here
//! to be checked ([`safety`]), answered locally ([`host::Host`]) or turned into a plan.

pub mod assist;
pub mod cache;
pub mod chat;
pub mod compound;
pub mod error_explain;
pub mod gemini;
pub mod host;
pub mod kb;
pub mod local;
pub mod http;
pub mod models;
pub mod plan;
pub mod prompt;
pub mod rate_limit;
pub mod regex_samples;
pub mod registry;
pub mod safety;
pub mod secret;
pub mod settings;
pub mod tools;

pub use assist::{Assist, Outcome};
pub use plan::{Action, Plan, PlanItem};
pub use secret::ApiKey;
pub use settings::{HistoryMode, ModelChoice, PermissionMode, Settings};
pub use tools::ToolName;

/// How many times one message may go back to the model with a tool's answer before the loop
/// stops. Three is enough for "list, search, propose" and keeps a confused model from spending
/// the user's quota on a loop of its own.
pub const MAX_TOOL_ROUNDS: usize = 3;

/// The address every request goes to; the key is a query-less header, never part of a URL that
/// could end up in a log.
pub const API_ROOT: &str = "https://generativelanguage.googleapis.com/v1beta";

/// The file the chosen model and the fetched list are cached in, next to the settings (24 hours).
pub const MODEL_CACHE_FILE: &str = "sa_model_cache.json";

/// The file the chat is kept in, when the user chose to keep it (the last 50 messages).
pub const CHAT_FILE: &str = "sa_chat.json";
