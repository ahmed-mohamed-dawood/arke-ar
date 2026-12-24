// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Splitting a file into parts (#43): the size of each part, asked before the split starts.
//!
//! Enter starts it and Esc closes the box; a size that can't be read says so under the field and
//! nothing starts. The parts go beside the file (`arke_core::split`), with their record.

use gpui::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, Focusable, KeyBinding,
    Subscription, Window, actions, div, prelude::*,
};
use rust_i18n::t;

use crate::a11y::A11yExt as _;
use crate::net_dialog::{field, label};
use crate::text_input::{InputEvent, TextInput};
use crate::theme;

actions!(split_dialog, [SplitDialogCancel]);

const CONTEXT: &str = "SplitDialog";

/// What the field starts with: a size that splits most files into a handful of parts.
pub(crate) const DEFAULT_SIZE: &str = "100 MB";

pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", SplitDialogCancel, Some(CONTEXT))]);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SplitDialogEvent {
    /// Split into parts of this many bytes.
    Start(u64),
    /// Cancelled or closed.
    Closed,
}

pub(crate) struct SplitDialog {
    /// The file's name, said so the box is about the right file.
    name: String,
    /// Its size, said so the parts can be judged.
    size: u64,
    /// What was typed isn't a size: said under the field until it is.
    bad: bool,
    /// Cancelled, and fading out until the window drops it.
    leaving: bool,
    focus: FocusHandle,
    input: Entity<TextInput>,
    _input: Subscription,
}

impl EventEmitter<SplitDialogEvent> for SplitDialog {}

impl Focusable for SplitDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl SplitDialog {
    pub(crate) fn new(
        name: String,
        size: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            let mut input = TextInput::new(DEFAULT_SIZE, cx);
            input.set_text(DEFAULT_SIZE, cx);
            input.select_all_text(cx);
            input
        });
        let subscribed = cx.subscribe_in(&input, window, Self::on_input);
        window.focus(&input.focus_handle(cx), cx);
        Self {
            name,
            size,
            bad: false,
            leaving: false,
            focus: cx.focus_handle(),
            input,
            _input: subscribed,
        }
    }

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
                if std::mem::take(&mut self.bad) {
                    cx.notify();
                }
            }
        }
    }

    /// Starts the split with the size typed; a size that can't be read keeps the field focused.
    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).text().to_owned();
        match arke_core::split::parse_size(&text) {
            Some(part) => cx.emit(SplitDialogEvent::Start(part)),
            None => {
                self.bad = true;
                window.focus(&self.input.focus_handle(cx), cx);
                cx.notify();
            }
        }
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        if self.leaving {
            return;
        }
        self.leaving = true;
        cx.emit(SplitDialogEvent::Closed);
    }
}

impl Render for SplitDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use crate::components::{Button, Dialog, DialogButtons, error_line};
        Dialog::new("split-dialog", t!("split.title").into_owned())
            .leaving(self.leaving.then(|| "split-dialog-leave".into()))
            .key_context(CONTEXT)
            .focus_scope(&self.focus)
            .on_action(cx.listener(|this, _: &SplitDialogCancel, _, cx| this.cancel(cx)))
            .on_dismiss(cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| this.cancel(cx)))
            .child(
                div().text_color(theme::text_muted()).child(
                    t!(
                        "split.intro",
                        name = self.name,
                        size = arke_core::format::format_size(self.size)
                    )
                    .into_owned(),
                ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(theme::s_4())
                    .child(label(t!("split.size").into_owned()))
                    .child(field(&self.input, window, cx))
                    .child(
                        div()
                            .text_size(theme::fs_12())
                            .text_color(theme::text_subtle())
                            .child(t!("split.size_hint").into_owned()),
                    ),
            )
            .when(crate::a11y::active(), |d| {
                d.child(crate::a11y::end_label_scope())
            })
            .when(self.bad, |d| {
                let bad = t!("split.size_bad").into_owned();
                d.child(
                    error_line(bad.clone())
                        .id("split-dialog-bad")
                        .a11y_live(gpui::Role::Alert, bad),
                )
            })
            .buttons(DialogButtons::new(
                Button::new("split-cancel", t!("confirm.cancel").into_owned())
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.cancel(cx))),
                Button::new("split-start", t!("split.start").into_owned()).on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| this.submit(window, cx)),
                ),
            ))
    }
}
