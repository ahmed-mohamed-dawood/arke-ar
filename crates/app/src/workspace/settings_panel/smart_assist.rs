// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Settings › Smart Assist: the key, the mode, what may leave the machine, the chat's life and
//! the advanced knobs.
//!
//! Every row here is a row of the page's table (`registry.rs`); what the rows change lives in
//! `arke_smart_assist::Settings`, held by the window's `SmartAssist` global. The page draws the
//! state it finds and changes it through the global, so a second window sees the same answer.

use std::borrow::Cow;

use gpui::{AnyElement, Context};
use rust_i18n::t;

use super::rows::{self, readable};
use crate::theme;
use super::{Page, SettingsPanel};
use crate::assets::Icon;
use crate::smart_assist::SmartAssist;
use arke_smart_assist::plan::ActionKind;
use arke_smart_assist::settings::{AttachMode, HistoryMode, ModelChoice, PermissionMode};

/// The page's first card: what the assistant is, and whether it has a key.
pub(super) fn header(_: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let ready = SmartAssist::global(cx).has_key();
    let line = if ready { t!("smart.key_saved") } else { t!("smart.key_missing") };
    rows::card_surface(vec![rows::row(
        Icon::Bolt,
        t!("smart.title").into(),
        Some(readable(line.into_owned())),
        rows::text_button("smart-test", t!("smart.test"), |_, _, cx| {
            test_connection(cx);
        }),
    )])
}

/// Runs the key test. The answer is written to the log for now; the page's note line is the
/// place it will show once the row keeps state (see the report).
fn test_connection(cx: &mut gpui::App) {
    let text = match SmartAssist::global(cx).test_connection() {
        Ok(chain) => match chain.first() {
            Some(model) => t!("smart.test_ok", model = model.clone()).into_owned(),
            None => t!("smart.test_no_model").into_owned(),
        },
        Err(err) => t!("smart.test_failed", error = err).into_owned(),
    };
    log::info!("smart assist: {text}");
}

/// Changes one of the assistant's settings through the window's global.
fn change(cx: &mut gpui::App, f: impl FnOnce(&mut arke_smart_assist::Settings)) {
    SmartAssist::global(cx).change(f);
}

/// The key: delete it, and the switch that says whether the user has one at all.
pub(super) fn key_row(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let ready = SmartAssist::global(cx).has_key();
    rows::row(
        Icon::Key,
        t!("smart.key").into(),
        Some(readable(
            if ready { t!("smart.key_saved") } else { t!("smart.key_missing") }.into_owned(),
        )),
        rows::two_controls(
            rows::command_field((&p.panel.assist_key, false)),
            theme::s_8(),
            rows::text_button("smart-forget", t!("smart.delete_key"), |_, _, cx| {
                if let Err(err) = SmartAssist::global(cx).delete_key() {
                    log::warn!("smart assist: {err}");
                }
            }),
        ),
    )
}

/// The four modes.
pub(super) fn mode(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let settings = SmartAssist::global(cx).settings();
    let quick = settings.quick_apply_enabled;
    let mut options: Vec<(PermissionMode, Cow<'static, str>)> = vec![
        (PermissionMode::ChatOnly, t!("smart.mode_chat").into()),
        (PermissionMode::ReadOnly, t!("smart.mode_read").into()),
        (PermissionMode::SafeActions, t!("smart.mode_safe").into()),
    ];
    if quick {
        options.push((PermissionMode::QuickApply, t!("smart.mode_quick").into()));
    }
    let current = settings.effective_mode();
    let ui = p.ui;
    rows::row(
        Icon::Bolt,
        t!("smart.mode").into(),
        Some(readable(t!("smart.mode_note").into_owned())),
        rows::choice(
            "smart-mode",
            &options,
            current,
            |_, mode| change(cx, |st| st.mode = mode),
            &ui,
        ),
    )
}

/// The advanced switch that lets Quick Apply be chosen at all.
pub(super) fn quick_apply(_: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let on = SmartAssist::global(cx).settings().quick_apply_enabled;
    rows::row(
        Icon::Bolt,
        t!("smart.quick_apply").into(),
        Some(readable(t!("smart.quick_apply_note").into_owned())),
        rows::switch("smart-quick-apply", on, |_| {
            change(cx, |st| {
                st.quick_apply_enabled = !st.quick_apply_enabled;
                if !st.quick_apply_enabled && st.mode == PermissionMode::QuickApply {
                    st.mode = PermissionMode::SafeActions;
                }
            });
        }),
    )
}

/// The one command a user most often wants switched off.
pub(super) fn trash_off(_: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let blocked = SmartAssist::global(cx).settings().disabled_actions.contains(&ActionKind::MoveToTrash);
    rows::row(
        Icon::Trash,
        t!("smart.no_trash").into(),
        Some(readable(t!("smart.no_trash_note").into_owned())),
        rows::switch("smart-no-trash", blocked, |_| {
            change(cx, |st| {
                if st.disabled_actions.contains(&ActionKind::MoveToTrash) {
                    st.disabled_actions.retain(|kind| *kind != ActionKind::MoveToTrash);
                } else {
                    st.disabled_actions.push(ActionKind::MoveToTrash);
                }
            });
        }),
    )
}

/// Whether the folder's names may go out with a message, and whether a file's contents may.
pub(super) fn privacy(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let settings = SmartAssist::global(cx).settings();
    let ui = p.ui;
    rows::row(
        Icon::Search,
        t!("smart.attach").into(),
        Some(readable(t!("smart.attach_note").into_owned())),
        rows::choice(
            "smart-attach",
            &[
                (AttachMode::Ask, t!("smart.attach_ask").into()),
                (AttachMode::Auto, t!("smart.attach_auto").into()),
            ],
            settings.attach,
            |_, mode| change(cx, |st| st.attach = mode),
            &ui,
        ),
    )
}

pub(super) fn quick_look(_: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let on = SmartAssist::global(cx).settings().quick_look_read;
    rows::row(
        Icon::FileExt,
        t!("smart.quick_look").into(),
        Some(readable(t!("smart.quick_look_note").into_owned())),
        rows::switch("smart-quick-look", on, |_| {
            change(cx, |st| st.quick_look_read = !st.quick_look_read);
        }),
    )
}

/// The chat's life.
pub(super) fn history(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let settings = SmartAssist::global(cx).settings();
    let ui = p.ui;
    rows::row(
        Icon::Clock,
        t!("smart.history").into(),
        Some(readable(t!("smart.history_note").into_owned())),
        rows::choice(
            "smart-history",
            &[
                (HistoryMode::MemoryOnly, t!("smart.history_memory").into()),
                (HistoryMode::Keep, t!("smart.history_keep").into()),
            ],
            settings.history,
            |_, mode| change(cx, |st| st.history = mode),
            &ui,
        ),
    )
}

/// Auto, or a model the user picked.
pub(super) fn model(_: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let settings = SmartAssist::global(cx).settings();
    let auto = settings.model == ModelChoice::Auto;
    rows::row(
        Icon::Bolt,
        t!("smart.model").into(),
        Some(readable(t!("smart.model_note").into_owned())),
        rows::switch("smart-model-auto", auto, |_| {
            change(cx, |st| {
                st.model = if st.model == ModelChoice::Auto {
                    ModelChoice::Manual(String::new())
                } else {
                    ModelChoice::Auto
                };
            });
        }),
    )
}

/// The minute's budget.
pub(super) fn rpm(_: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let rpm = SmartAssist::global(cx).settings().rpm;
    rows::row(
        Icon::Bolt,
        t!("smart.rpm").into(),
        Some(readable(t!("smart.rpm_note").into_owned())),
        rows::text_button("smart-rpm", format!("{rpm}"), move |_, _, _cx| {
            let next = if rpm >= 30 { 5 } else { rpm + 5 };
            change(cx, |st| st.rpm = next);
        }),
    )
}

