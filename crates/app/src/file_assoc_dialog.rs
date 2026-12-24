// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Which program opens each file type (#11): a box over the pane listing the types in the folder
//! shown, the program Windows has for each, and a button to change it. Windows doesn't let a
//! program change the default silently (the choice is hashed against tampering), so changing it
//! opens the system's own "Open with" dialog, where the user picks and confirms.

use gpui::{
    App, ClickEvent, Context, EventEmitter, FocusHandle, Focusable, KeyBinding, Window, actions,
    div, prelude::*,
};
use rust_i18n::t;

use crate::a11y::A11yExt as _;
use crate::components::{Button, Dialog};
use crate::shell::Association;
use crate::theme;

actions!(file_assoc_dialog, [FileAssocClose]);

const CONTEXT: &str = "FileAssocDialog";

pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", FileAssocClose, Some(CONTEXT))]);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum FileAssocEvent {
    /// Open the system's "Open with" dialog for a file of this type.
    Change(String),
    Closed,
}

pub(crate) struct FileAssocDialog {
    /// The folder the types come from, as the box says it.
    folder: String,
    /// The types and their programs; `None` while they are being read.
    rows: Option<Vec<Association>>,
    leaving: bool,
    focus: FocusHandle,
}

impl EventEmitter<FileAssocEvent> for FileAssocDialog {}

impl Focusable for FileAssocDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl FileAssocDialog {
    pub(crate) fn new(folder: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            folder,
            rows: None,
            leaving: false,
            focus,
        }
    }

    /// The types were read: the list takes the place of "reading".
    pub(crate) fn set_rows(&mut self, rows: Vec<Association>, cx: &mut Context<Self>) {
        self.rows = Some(rows);
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        if self.leaving {
            return;
        }
        self.leaving = true;
        cx.emit(FileAssocEvent::Closed);
    }
}

/// One type: its extension, the program Windows has for it, and the button that changes it.
fn row(
    ix: usize,
    association: &Association,
    cx: &mut Context<FileAssocDialog>,
) -> impl IntoElement {
    let extension = association.extension.clone();
    let app = association
        .app
        .clone()
        .unwrap_or_else(|| t!("assoc.none").into_owned());
    div()
        .id(("assoc-row", ix))
        .h(theme::s_32())
        .flex()
        .items_center()
        .gap(theme::s_12())
        .child(
            div()
                .w(theme::s_32() + theme::s_16())
                .flex_none()
                .font_weight(theme::FW_STRONG())
                .child(format!(".{extension}")),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(theme::text_muted())
                .child(app),
        )
        .child(
            Button::new(("assoc-change", ix), t!("assoc.change").into_owned()).on_click(
                cx.listener(move |_, _: &ClickEvent, _, cx| {
                    cx.emit(FileAssocEvent::Change(extension.clone()));
                }),
            ),
        )
}

impl Render for FileAssocDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dialog = Dialog::new("file-assoc", t!("assoc.title").into_owned())
            .leaving(self.leaving.then(|| "file-assoc-leave".into()))
            .key_context(CONTEXT)
            .focus_scope(&self.focus)
            .on_action(cx.listener(|this, _: &FileAssocClose, _, cx| this.close(cx)))
            .on_dismiss(cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| this.close(cx)))
            .child(
                div()
                    .text_color(theme::text_muted())
                    .child(t!("assoc.for", name = self.folder).into_owned()),
            );
        let dialog = match &self.rows {
            None => dialog.child(div().child(t!("assoc.reading").into_owned())),
            Some(rows) if rows.is_empty() => {
                dialog.child(div().child(t!("assoc.empty").into_owned()))
            }
            Some(rows) => dialog.children(
                rows.iter()
                    .enumerate()
                    .map(|(ix, association)| row(ix, association, cx).into_any_element()),
            ),
        };
        let dialog = dialog
            .child(
                div()
                    .mt(theme::s_8())
                    .text_size(theme::fs_12())
                    .text_color(theme::text_subtle())
                    .child(t!("assoc.hint").into_owned()),
            )
            .when(crate::a11y::active(), |d| {
                d.child(crate::a11y::end_label_scope())
            });
        dialog.child(
            div().mt(theme::s_8()).flex().justify_end().child(
                Button::new("file-assoc-close", t!("confirm.cancel").into_owned())
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.close(cx))),
            ),
        )
    }
}
