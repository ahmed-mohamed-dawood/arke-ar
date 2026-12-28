// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! A folder's size limit (addition 12): the dialog that sets one, or takes it off.
//!
//! The rule itself is `atheer_core::folder_limits`; this is the only place a limit is written, and
//! it writes it through the settings, where the Properties window reads it back. A size is typed
//! the way sizes are written everywhere else in Atheer ("5 gb", "700mb", "2048"): `parse_size`
//! reads it, and what it doesn't understand keeps the dialog open rather than saving a guess.

use std::path::PathBuf;

use gpui::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, Focusable, KeyBinding,
    Subscription, Window, actions, div, prelude::*,
};
use rust_i18n::t;

use crate::net_dialog::{field, label};
use crate::text_input::{InputEvent, TextInput};
use crate::theme;

actions!(folder_limit, [FolderLimitCancel]);

const CONTEXT: &str = "FolderLimit";

pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", FolderLimitCancel, Some(CONTEXT))]);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum FolderLimitEvent {
    /// Save this many bytes on the folder.
    Save(u64),
    /// Take the limit off it.
    Remove,
    /// Cancelled or closed.
    Closed,
}

pub(crate) struct FolderLimitDialog {
    /// The folder the limit is on, as the settings keep it.
    folder: String,
    /// Its name, for the sentence at the top.
    name: String,
    /// It has a limit already: there is one to take off.
    has_limit: bool,
    /// What was typed isn't a size.
    invalid: bool,
    /// Cancelled, and fading out until the window drops it.
    leaving: bool,
    focus: FocusHandle,
    amount: Entity<TextInput>,
    _input: Subscription,
}

impl EventEmitter<FolderLimitEvent> for FolderLimitDialog {}

impl Focusable for FolderLimitDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl FolderLimitDialog {
    pub(crate) fn new(
        folder: PathBuf,
        current: Option<u64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = folder.file_name().map_or_else(
            || folder.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        );
        let typed = current.map_or_else(String::new, size_text);
        let amount = cx.new(|cx| TextInput::new("", cx));
        amount.update(cx, |input, cx| input.set_text(&typed, cx));
        let input = cx.subscribe_in(&amount, window, Self::on_input);
        window.focus(&amount.focus_handle(cx), cx);
        Self {
            folder: folder.display().to_string(),
            name,
            has_limit: current.is_some(),
            invalid: false,
            leaving: false,
            focus: cx.focus_handle(),
            amount,
            _input: input,
        }
    }

    /// The folder the limit is on.
    pub(crate) const fn folder(&self) -> &String {
        &self.folder
    }

    /// Enter saves and Esc cancels in the input; typing clears "not a size".
    fn on_input(
        &mut self,
        _: &Entity<TextInput>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Confirm => self.submit(window, cx),
            InputEvent::Cancel => self.cancel(cx),
            InputEvent::Changed => {
                if std::mem::take(&mut self.invalid) {
                    cx.notify();
                }
            }
        }
    }

    /// Saves what was typed. Something that isn't a size keeps the dialog open with that said,
    /// rather than saving a number nobody meant.
    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.amount.read(cx).text().to_owned();
        match atheer_core::folder_limits::parse_size(&typed) {
            Some(bytes) => cx.emit(FolderLimitEvent::Save(bytes)),
            None => {
                self.invalid = true;
                window.focus(&self.amount.focus_handle(cx), cx);
                cx.notify();
            }
        }
    }

    fn remove(&mut self, cx: &mut Context<Self>) {
        if self.leaving {
            return;
        }
        self.leaving = true;
        cx.emit(FolderLimitEvent::Remove);
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        if self.leaving {
            return;
        }
        self.leaving = true;
        cx.emit(FolderLimitEvent::Closed);
    }
}

/// Bytes as the box shows them back: whole gigabytes, then megabytes, then bytes.
fn size_text(bytes: u64) -> String {
    const GB: u64 = 1024 * 1024 * 1024;
    const MB: u64 = 1024 * 1024;
    if bytes >= GB && bytes % GB == 0 {
        format!("{} GB", bytes / GB)
    } else if bytes >= MB && bytes % MB == 0 {
        format!("{} MB", bytes / MB)
    } else {
        format!("{bytes} B")
    }
}

impl Render for FolderLimitDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use crate::components::{Button, Dialog, DialogButtons, error_line};
        Dialog::new("folder-limit", t!("folder_limit.title").into_owned())
            .leaving(self.leaving.then(|| "folder-limit-leave".into()))
            .key_context(CONTEXT)
            .focus_scope(&self.focus)
            .on_action(cx.listener(|this, _: &FolderLimitCancel, _, cx| this.cancel(cx)))
            .on_dismiss(cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| this.cancel(cx)))
            .child(
                div()
                    .text_color(theme::text_muted())
                    .child(t!("folder_limit.intro", name = self.name).into_owned()),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(theme::s_4())
                    .child(label(t!("folder_limit.amount").into_owned()))
                    .child(field(&self.amount, window, cx))
                    .child(
                        div()
                            .text_color(theme::text_muted())
                            .child(t!("folder_limit.hint").into_owned()),
                    ),
            )
            .when(self.invalid, |d| {
                d.child(
                    error_line(t!("folder_limit.invalid").into_owned()).id("folder-limit-invalid"),
                )
            })
            .buttons(
                DialogButtons::new(
                    Button::new("folder-limit-cancel", t!("confirm.cancel").into_owned())
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.cancel(cx))),
                    Button::new("folder-limit-ok", t!("folder_limit.ok").into_owned()).on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| this.submit(window, cx)),
                    ),
                )
                .when(self.has_limit, |buttons| {
                    buttons.between(
                        Button::new(
                            "folder-limit-remove",
                            t!("folder_limit.remove").into_owned(),
                        )
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.remove(cx))),
                    )
                }),
            )
    }
}
