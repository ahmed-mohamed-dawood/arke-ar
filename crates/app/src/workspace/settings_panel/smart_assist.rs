// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Settings › Smart Assist: the key, the mode, what may leave the machine, the chat's life and
//! the advanced knobs.
//!
//! Every row is a row of the page's table (`registry.rs`); what the rows change lives in
//! `arke_smart_assist::Settings`, held by the window's `SmartAssist` global. A row changes it
//! through the `App` its control hands it (`rows::choice_with`, `rows::text_button`), never by
//! capturing the page's context: those closures must outlive the draw.

use std::borrow::Cow;

use gpui::{AnyElement, ClickEvent, Context, Window};
use rust_i18n::t;

use super::rows::{self, readable};
use super::{Page, SettingsPanel};
use crate::assets::Icon;
use crate::smart_assist::SmartAssist;
use crate::theme;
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
        rows::text_button("smart-test", t!("smart.test"), |_: &ClickEvent, _: &mut Window, cx| {
            let text = match SmartAssist::global(cx).test_connection() {
                Ok(chain) => match chain.first() {
                    Some(model) => t!("smart.test_ok", model = model.clone()).into_owned(),
                    None => t!("smart.test_no_model").into_owned(),
                },
                Err(err) => t!("smart.test_failed", error = err).into_owned(),
            };
            log::info!("smart assist: {text}");
        }),
    )])
}

/// The key: the masked box, and the button that forgets it.
pub(super) fn key_row(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let ready = SmartAssist::global(cx).has_key();
    rows::row(
        Icon::Bolt,
        t!("smart.key").into(),
        Some(readable(
            if ready { t!("smart.key_saved") } else { t!("smart.key_missing") }.into_owned(),
        )),
        rows::two_controls(
            rows::command_field((&p.panel.assist_key, false)),
            theme::s_8(),
            rows::text_button(
                "smart-forget",
                t!("smart.delete_key"),
                |_: &ClickEvent, _: &mut Window, cx| {
                    if let Err(err) = SmartAssist::global(cx).delete_key() {
                        log::warn!("smart assist: {err}");
                    }
                },
            ),
        ),
    )
}

/// The four modes. Quick Apply is offered only once its advanced switch is on.
pub(super) fn mode(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let settings = SmartAssist::global(cx).settings();
    let mut options: Vec<(PermissionMode, Cow<'static, str>)> = vec![
        (PermissionMode::ChatOnly, t!("smart.mode_chat").into()),
        (PermissionMode::ReadOnly, t!("smart.mode_read").into()),
        (PermissionMode::SafeActions, t!("smart.mode_safe").into()),
    ];
    if settings.quick_apply_enabled {
        options.push((PermissionMode::QuickApply, t!("smart.mode_quick").into()));
    }
    let current = settings.effective_mode();
    rows::row(
        Icon::Bolt,
        t!("smart.mode").into(),
        Some(readable(t!("smart.mode_note").into_owned())),
        rows::choice_with(
            "smart-mode",
            &options,
            current,
            |value, cx| SmartAssist::global(cx).change(|st| st.mode = value),
            None,
            p.ui,
        ),
    )
}

/// The advanced switch that lets Quick Apply be chosen at all.
pub(super) fn quick_apply(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let on = SmartAssist::global(cx).settings().quick_apply_enabled;
    on_off_row(
        p,
        cx,
        "smart-quick-apply",
        t!("smart.quick_apply"),
        t!("smart.quick_apply_note"),
        on,
        |st| {
            st.quick_apply_enabled = !st.quick_apply_enabled;
            if !st.quick_apply_enabled && st.mode == PermissionMode::QuickApply {
                st.mode = PermissionMode::SafeActions;
            }
        },
    )
}

/// The one command a user most often wants switched off.
pub(super) fn trash_off(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let blocked =
        SmartAssist::global(cx).settings().disabled_actions.contains(&ActionKind::MoveToTrash);
    on_off_row(
        p,
        cx,
        "smart-no-trash",
        t!("smart.no_trash"),
        t!("smart.no_trash_note"),
        blocked,
        |st| {
            if st.disabled_actions.contains(&ActionKind::MoveToTrash) {
                st.disabled_actions.retain(|kind| *kind != ActionKind::MoveToTrash);
            } else {
                st.disabled_actions.push(ActionKind::MoveToTrash);
            }
        },
    )
}

/// Whether the folder's names go out on their own, and whether Quick Look may send contents.
pub(super) fn privacy(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let settings = SmartAssist::global(cx).settings();
    rows::row(
        Icon::Search,
        t!("smart.attach").into(),
        Some(readable(t!("smart.attach_note").into_owned())),
        rows::choice_with(
            "smart-attach",
            &[
                (AttachMode::Ask, t!("smart.attach_ask").into()),
                (AttachMode::Auto, t!("smart.attach_auto").into()),
            ],
            settings.attach,
            |value, cx| SmartAssist::global(cx).change(|st| st.attach = value),
            None,
            p.ui,
        ),
    )
}

pub(super) fn quick_look(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let on = SmartAssist::global(cx).settings().quick_look_read;
    on_off_row(
        p,
        cx,
        "smart-quick-look",
        t!("smart.quick_look"),
        t!("smart.quick_look_note"),
        on,
        |st| st.quick_look_read = !st.quick_look_read,
    )
}

/// The chat's life.
pub(super) fn history(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let settings = SmartAssist::global(cx).settings();
    rows::row(
        Icon::Bolt,
        t!("smart.history").into(),
        Some(readable(t!("smart.history_note").into_owned())),
        rows::choice_with(
            "smart-history",
            &[
                (HistoryMode::MemoryOnly, t!("smart.history_memory").into()),
                (HistoryMode::Keep, t!("smart.history_keep").into()),
            ],
            settings.history,
            |value, cx| SmartAssist::global(cx).change(|st| st.history = value),
            None,
            p.ui,
        ),
    )
}

/// Automatic, or a model the user named.
pub(super) fn model(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let manual = SmartAssist::global(cx).settings().model != ModelChoice::Auto;
    on_off_row(
        p,
        cx,
        "smart-model-auto",
        t!("smart.model"),
        t!("smart.model_note"),
        manual,
        |st| {
            st.model = if st.model == ModelChoice::Auto {
                ModelChoice::Manual(String::new())
            } else {
                ModelChoice::Auto
            };
        },
    )
}

/// The minute's budget.
pub(super) fn rpm(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let rpm = SmartAssist::global(cx).settings().rpm;
    rows::row(
        Icon::Bolt,
        t!("smart.rpm").into(),
        Some(readable(t!("smart.rpm_note").into_owned())),
        rows::text_button("smart-rpm", format!("{rpm}"), move |_: &ClickEvent, _: &mut Window, cx| {
            let next = if rpm >= 30 { 5 } else { rpm + 5 };
            SmartAssist::global(cx).change(move |st| st.rpm = next);
        }),
    )
}

/// A row whose control is off/on, drawn as the page's two choices: `rows::switch` hands its
/// closure only the built-in `Settings`, and this one changes the assistant's.
fn on_off_row(
    p: &Page<'_>,
    cx: &mut Context<SettingsPanel>,
    id: &'static str,
    title: Cow<'static, str>,
    note: Cow<'static, str>,
    on: bool,
    toggle: impl Fn(&mut arke_smart_assist::Settings) + Clone + 'static,
) -> AnyElement {
    let options: Vec<(bool, Cow<'static, str>)> =
        vec![(false, t!("smart.off").into()), (true, t!("smart.on").into())];
    rows::row(
        Icon::Bolt,
        title.into(),
        Some(readable(note.into_owned())),
        rows::choice_with(
            id,
            &options,
            on,
            move |value, cx| {
                let toggle = toggle.clone();
                SmartAssist::global(cx).change(move |st| {
                    if value != on {
                        toggle(st);
                    }
                });
            },
            None,
            p.ui,
        ),
    )
}
