// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The box that asks for a pattern to select by (item 30): `*.jpg`, `report?`, `2026*`.
//!
//! It only carries the text: the list decides what matches (`explorer/selection.rs`), so the same
//! pattern means the same thing whether it came from here or from a key set in Settings.

use gpui::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, Focusable, KeyBinding, Subscription,
    Window, actions, div, prelude::*,
};
use rust_i18n::t;

use crate::components::{Button, Dialog, DialogButtons};
use crate::net_dialog::{field, label};
use crate::text_input::{InputEvent, TextInput};
use crate::theme;

actions!(select_pattern, [SelectPatternCancel]);

const CONTEXT: &str = "SelectPattern";

pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new(
        "escape",
        SelectPatternCancel,
        Some(CONTEXT),
    )]);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SelectPatternEvent {
    /// Select what this pattern matches.
    Submit(String),
    /// Cancelled or closed.
    Closed,
}

pub(crate) struct SelectPatternDialog {
    pattern: Entity<TextInput>,
    focus: FocusHandle,
    /// Cancelled, and fading out until the window drops it.
    leaving: bool,
    _input: Subscription,
}

impl EventEmitter<SelectPatternEvent> for SelectPatternDialog {}

impl Focusable for SelectPatternDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl SelectPatternDialog {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let pattern = cx.new(|cx| TextInput::new(t!("select_pattern.hint").to_string(), cx).key_stop());
        let input = cx.subscribe_in(&pattern, window, Self::on_input);
        window.focus(&pattern.focus_handle(cx), cx);
        Self {
            pattern,
            focus: cx.focus_handle(),
            leaving: false,
            _input: input,
        }
    }

    /// Enter selects, Esc cancels.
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
            InputEvent::Changed => {}
        }
    }

    /// Selects what the pattern matches. An empty box keeps the keyboard on the field rather than
    /// doing nothing silently.
    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pattern = self.pattern.read(cx).text().trim().to_owned();
        if pattern.is_empty() {
            window.focus(&self.pattern.focus_handle(cx), cx);
            return;
        }
        self.leaving = true;
        cx.emit(SelectPatternEvent::Submit(pattern));
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        if self.leaving {
            return;
        }
        self.leaving = true;
        cx.emit(SelectPatternEvent::Closed);
    }
}

impl Render for SelectPatternDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        Dialog::new("select-pattern", t!("select_pattern.title").into_owned())
            .appear(true)
            .key_context(CONTEXT)
            .focus_scope(&self.focus)
            .on_action(cx.listener(|this, _: &SelectPatternCancel, _, cx| this.cancel(cx)))
            .on_dismiss(cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| this.cancel(cx)))
            .child(
                div()
                    .text_color(theme::text_muted())
                    .child(t!("select_pattern.intro").into_owned()),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(theme::s_4())
                    .child(label(t!("select_pattern.label").into_owned()))
                    .child(field(&self.pattern, window, cx)),
            )
            .buttons(DialogButtons::new(
                Button::new(
                    "select-pattern-cancel",
                    t!("confirm.cancel").into_owned(),
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.cancel(cx))),
                Button::new("select-pattern-ok", t!("select_pattern.ok").into_owned())
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.submit(window, cx)
                    })),
            ))
    }
}
