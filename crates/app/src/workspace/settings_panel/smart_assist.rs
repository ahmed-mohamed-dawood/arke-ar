// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Settings › Smart Assist: the key, the mode, what may leave the machine, the chat's life and
//! the advanced knobs.
//!
//! Every row is a row of the page's table (`registry.rs`); what the rows change lives in
//! `atheer_smart_assist::Settings`, held by the window's `SmartAssist` global. A row changes it
//! through the `App` its control hands it (`rows::choice_with`, `rows::text_button`), never by
//! capturing the page's context: those closures must outlive the draw.

use std::borrow::Cow;

use gpui::{AnyElement, ClickEvent, Context, SharedString, Window};
use rust_i18n::t;

use super::rows::{self, readable};
use super::{Page, SettingsPanel};
use crate::assets::Icon;
use crate::smart_assist::SmartAssist;
use crate::theme;
use atheer_smart_assist::plan::ActionKind;
use atheer_smart_assist::settings::{AttachMode, HistoryMode, ModelChoice, PermissionMode};

/// A translated string as the row's title wants it.
fn title(cow: Cow<'_, str>) -> SharedString {
    SharedString::from(cow.into_owned())
}

/// A translated string as one of a choice's labels wants it (`Cow<'static, str>`).
fn label(cow: Cow<'_, str>) -> Cow<'static, str> {
    Cow::Owned(cow.into_owned())
}

/// The page's first card: what the assistant is, whether it has a key, and what the last test
/// said. The answer has to be on the page: a button that only writes to the log looks dead.
pub(super) fn header(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    // The page is the first thing that asks for the assistant: it is built here, not at startup.
    SmartAssist::global(cx).ready();
    let ready = SmartAssist::global(cx).has_key();
    let line = match SmartAssist::said(cx) {
        Some(said) => said,
        None => if ready {
            t!("smart.key_saved")
        } else {
            t!("smart.key_missing")
        }
        .into_owned(),
    };
    rows::card_surface(vec![rows::row(
        Icon::Bolt,
        title(t!("smart.title")),
        Some(readable(line)),
        rows::text_button(
            "smart-test",
            t!("smart.test"),
            move |_: &ClickEvent, _: &mut Window, cx| {
                // The call goes to Google: off the window's thread, and the answer comes back to the
                // page as its line, so the button never looks dead.
                let handle = SmartAssist::global(cx).handle();
                cx.spawn(async move |cx| {
                    let asked = cx
                        .background_executor()
                        .spawn(async move { crate::smart_assist::test_connection_on(&handle) })
                        .await;
                    let text = match asked {
                        Ok(chain) => match chain.first() {
                            Some(model) => t!("smart.test_ok", model = model.clone()).into_owned(),
                            None => t!("smart.test_no_model").into_owned(),
                        },
                        Err(err) => t!("smart.test_failed", error = err).into_owned(),
                    };
                    log::info!("smart assist: {text}");
                    cx.update(|cx| SmartAssist::say(cx, text));
                })
                .detach();
            },
        ),
    )])
}

/// The key: the masked box, and the button that forgets it.
pub(super) fn key_row(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let ready = SmartAssist::global(cx).has_key();
    let field = p.panel.assist_key.clone();
    let save_field = field.clone();
    let save = rows::text_button(
        "smart-save",
        t!("smart.save_key"),
        move |_: &ClickEvent, _: &mut Window, cx| {
            let key = save_field.read(cx).text().trim().to_owned();
            let text = if key.is_empty() {
                t!("smart.key_empty").into_owned()
            } else {
                match SmartAssist::global(cx).save_key(&key) {
                    Ok(()) => {
                        // Out of the box at once: the vault has it now, not the window.
                        save_field.update(cx, |input, cx| input.set_text(String::new(), cx));
                        t!("smart.key_saved_now").into_owned()
                    }
                    Err(err) => {
                        log::warn!("smart assist: {err}");
                        t!("smart.key_failed", error = err).into_owned()
                    }
                }
            };
            SmartAssist::say(cx, text);
        },
    );
    let forget_field = field.clone();
    let forget = rows::text_button(
        "smart-forget",
        t!("smart.delete_key"),
        move |_: &ClickEvent, _: &mut Window, cx| {
            let text = match SmartAssist::global(cx).delete_key() {
                Ok(()) => {
                    // The box says nothing too: a key still in it reads as a key still saved.
                    forget_field.update(cx, |input, cx| input.set_text(String::new(), cx));
                    t!("smart.key_forgotten").into_owned()
                }
                Err(err) => {
                    log::warn!("smart assist: {err}");
                    t!("smart.key_failed", error = err).into_owned()
                }
            };
            SmartAssist::say(cx, text);
        },
    );
    rows::row(
        Icon::Bolt,
        title(t!("smart.key")),
        Some(readable(
            if ready {
                t!("smart.key_saved")
            } else {
                t!("smart.key_missing")
            }
            .into_owned(),
        )),
        rows::two_controls(
            rows::command_field((&field, false)),
            theme::s_8(),
            rows::two_controls(save, theme::s_8(), forget),
        ),
    )
}

/// The four modes. Quick Apply is offered only once its advanced switch is on.
pub(super) fn mode(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let settings = SmartAssist::global(cx).settings();
    let mut options: Vec<(PermissionMode, Cow<'static, str>)> = vec![
        (PermissionMode::ChatOnly, label(t!("smart.mode_chat"))),
        (PermissionMode::ReadOnly, label(t!("smart.mode_read"))),
        (PermissionMode::SafeActions, label(t!("smart.mode_safe"))),
    ];
    if settings.quick_apply_enabled {
        options.push((PermissionMode::QuickApply, label(t!("smart.mode_quick"))));
    }
    let current = settings.effective_mode();
    rows::row(
        Icon::Bolt,
        title(t!("smart.mode")),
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
        "smart-quick-apply",
        t!("smart.quick_apply"),
        t!("smart.quick_apply_note"),
        on,
        |st, value| {
            st.quick_apply_enabled = value;
            // Turning it off takes the mode with it: a mode that is on while its switch is off
            // would keep applying without the card the user thinks they turned off.
            if !value && st.mode == PermissionMode::QuickApply {
                st.mode = PermissionMode::SafeActions;
            }
        },
    )
}

/// The one command a user most often wants switched off.
pub(super) fn trash_off(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let blocked = SmartAssist::global(cx)
        .settings()
        .disabled_actions
        .contains(&ActionKind::MoveToTrash);
    on_off_row(
        p,
        "smart-no-trash",
        t!("smart.no_trash"),
        t!("smart.no_trash_note"),
        blocked,
        |st, value| {
            if value {
                if !st.disabled_actions.contains(&ActionKind::MoveToTrash) {
                    st.disabled_actions.push(ActionKind::MoveToTrash);
                }
            } else {
                st.disabled_actions
                    .retain(|kind| *kind != ActionKind::MoveToTrash);
            }
        },
    )
}

/// Whether the folder's names go out on their own, and whether Quick Look may send contents.
pub(super) fn privacy(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let settings = SmartAssist::global(cx).settings();
    rows::row(
        Icon::Search,
        title(t!("smart.attach")),
        Some(readable(t!("smart.attach_note").into_owned())),
        rows::choice_with(
            "smart-attach",
            &[
                (AttachMode::Ask, label(t!("smart.attach_ask"))),
                (AttachMode::Auto, label(t!("smart.attach_auto"))),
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
        "smart-quick-look",
        t!("smart.quick_look"),
        t!("smart.quick_look_note"),
        on,
        |st, value| st.quick_look_read = value,
    )
}

/// The chat's life.
pub(super) fn history(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let settings = SmartAssist::global(cx).settings();
    rows::row(
        Icon::Bolt,
        title(t!("smart.history")),
        Some(readable(t!("smart.history_note").into_owned())),
        rows::choice_with(
            "smart-history",
            &[
                (HistoryMode::MemoryOnly, label(t!("smart.history_memory"))),
                (HistoryMode::Keep, label(t!("smart.history_keep"))),
            ],
            settings.history,
            |value, cx| SmartAssist::global(cx).change(|st| st.history = value),
            None,
            p.ui,
        ),
    )
}

/// Automatic, or one of the models the key's own list offered.
///
/// The pick has to be one of the names the chain actually holds: a name typed by hand was set to
/// the empty string and then put back to Auto by `clamp`, so the row offered a choice that could
/// not be kept. Here the options are the chain's own order, and what the user picks is what is
/// written to the file.
pub(super) fn model(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let chosen = SmartAssist::global(cx).settings().model.clone();
    // The names the chain would try, best first. Empty until a listing has been read, and then
    // the row offers Auto alone rather than a list that isn't there.
    let mut names = SmartAssist::global(cx).models();
    // A model saved by hand stays on the row even when the list doesn't name it: the pick in
    // force has to be visible, or the row would say Auto while another model is being asked.
    if let ModelChoice::Manual(name) = &chosen
        && !names.iter().any(|known| known == name)
    {
        names.insert(0, name.clone());
    }
    // The spec's small status line: which model answers, once a list has been fetched. Before
    // that the note is the one it always was.
    let note = match SmartAssist::global(cx).active_model() {
        Some(model) => Cow::Owned(format!(
            "{} · {}",
            t!("smart.model_note"),
            t!("smart.active_model", model = model)
        )),
        None => t!("smart.model_note"),
    };
    let mut options: Vec<(usize, Cow<'static, str>)> = Vec::with_capacity(names.len() + 1);
    options.push((0, label(t!("smart.model_auto"))));
    for (at, name) in names.iter().enumerate() {
        options.push((at + 1, Cow::Owned(name.clone())));
    }
    let current = match &chosen {
        ModelChoice::Auto => 0,
        ModelChoice::Manual(name) => names
            .iter()
            .position(|known| known == name)
            .map_or(0, |at| at + 1),
    };
    rows::row(
        Icon::Bolt,
        title(t!("smart.model")),
        Some(readable(note.into_owned())),
        rows::choice_with(
            "smart-model",
            &options,
            current,
            move |value, cx| {
                let choice = match value {
                    0 => ModelChoice::Auto,
                    at => ModelChoice::Manual(names[at - 1].clone()),
                };
                SmartAssist::global(cx).change(move |st| st.model = choice.clone());
            },
            None,
            p.ui,
        ),
    )
}

/// The "no internet" switch: the assistant keeps to this PC.
pub(super) fn offline(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    // The atomic, not the window's last copy: this row is what turns every message away while
    // it is on, so it must draw and set what the assistant will really do.
    let on = SmartAssist::global(cx).offline();
    on_off_row(
        p,
        "smart-offline",
        t!("smart.offline"),
        t!("smart.offline_note"),
        on,
        |st, value| st.offline = value,
    )
}

/// How long one message waits for an answer. Written down, not hidden: a slow line and a dead
/// one look the same, and the user is the one who knows which they have.
pub(super) fn timeout(_p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let seconds = SmartAssist::global(cx).settings().timeout_s;
    rows::row(
        Icon::Bolt,
        title(t!("smart.timeout")),
        Some(readable(t!("smart.timeout_note").into_owned())),
        rows::text_button(
            "smart-timeout",
            format!("{seconds}"),
            move |_: &ClickEvent, _: &mut Window, cx| {
                let next = match seconds {
                    0..=29 => 45,
                    30..=44 => 60,
                    45..=59 => 90,
                    60..=89 => 120,
                    _ => 30,
                };
                SmartAssist::global(cx).change(move |st| st.timeout_s = next);
            },
        ),
    )
}

/// The minute's budget.
pub(super) fn rpm(_p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let rpm = SmartAssist::global(cx).settings().rpm;
    rows::row(
        Icon::Bolt,
        title(t!("smart.rpm")),
        Some(readable(t!("smart.rpm_note").into_owned())),
        rows::text_button(
            "smart-rpm",
            format!("{rpm}"),
            move |_: &ClickEvent, _: &mut Window, cx| {
                let next = if rpm >= 30 { 5 } else { rpm + 5 };
                SmartAssist::global(cx).change(move |st| st.rpm = next);
            },
        ),
    )
}

/// A row whose control is off/on, drawn as the page's two choices: `rows::switch` hands its
/// closure only the built-in `Settings`, and this one changes the assistant's.
fn on_off_row(
    p: &Page<'_>,
    id: &'static str,
    title_text: Cow<'_, str>,
    note: Cow<'_, str>,
    on: bool,
    set: impl Fn(&mut atheer_smart_assist::Settings, bool) + Clone + 'static,
) -> AnyElement {
    let options: Vec<(bool, Cow<'static, str>)> = vec![
        (false, label(t!("smart.off"))),
        (true, label(t!("smart.on"))),
    ];
    rows::row(
        Icon::Bolt,
        title(title_text),
        Some(readable(note.into_owned())),
        rows::choice_with(
            id,
            &options,
            on,
            move |value, cx| {
                // Picking the option the row already shows changes nothing: the model row would
                // otherwise reset a named model to "auto" by being clicked while it was on.
                if value == on {
                    return;
                }
                // The clicked option, not a flip of the state the row was drawn with: a row drawn
                // before the assistant took a turn would otherwise write the old state back.
                let set = set.clone();
                SmartAssist::global(cx).change(move |st| set(st, value));
            },
            None,
            p.ui,
        ),
    )
}
