//! A text file edited in the pane (`editor.rs`): Ctrl+E opens the text the preview shows over the
//! list, Ctrl+S in the editor writes it back, Esc closes it when nothing is unsaved.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{AnyElement, App, Context, KeyDownEvent, Window, div, prelude::*};
use rust_i18n::t;

use super::Explorer;
use super::preview::PreviewBody;
use crate::editor::Editor;
use crate::theme;

/// Most a file may be to be edited in the pane: a bigger one is shown by the preview only.
pub(crate) const EDIT_MAX: u64 = 8 << 20;

impl Explorer {
    /// Ctrl+E: the text the preview shows, opened in the editor over the pane.
    pub(super) fn edit_text(
        &mut self,
        _: &super::EditText,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.editing.is_some() {
            return;
        }
        let Some(path) = self.text_to_edit(cx) else {
            return;
        };
        let fs = Arc::clone(&self.services.fs);
        let shell = Arc::clone(&self.services.shell);
        let open = path.clone();
        self.editor_task = Some(cx.spawn_in(window, async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move {
                    let bytes = fs.read(&path, EDIT_MAX).ok()?;
                    let legacy = |bytes: &[u8]| shell.decode_ansi(bytes);
                    arke_core::text::decode_text(&bytes, &legacy)
                })
                .await;
            let Some((text, _encoding)) = read else {
                return;
            };
            let _ = this.update_in(cx, |this, window, cx| {
                let editor = cx.new(|cx| Editor::new(open, text, window, cx));
                this.editing = Some(editor);
                cx.notify();
            });
        }));
    }

    /// The file the keys edit: what the preview shows, when that is text.
    fn text_to_edit(&self, cx: &App) -> Option<PathBuf> {
        let pane = self.preview.read(cx);
        let preview = pane.preview.as_ref()?;
        // The pictures a markdown file's text points at are the preview's business: the editor
        // opens the file itself, so both fields of `Markdown` are beside the point here.
        let text = matches!(
            preview.body,
            PreviewBody::Text { .. } | PreviewBody::Markdown(..)
        );
        text.then(|| preview.path.clone())
    }

    /// Esc: closes the editor, unless it holds changes that were not saved (the header says so).
    pub(super) fn close_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.editing.clone() else {
            return;
        };
        if editor.read(cx).dirty() {
            return;
        }
        self.editing = None;
        self.editor_task = None;
        window.focus(&self.list_focus, cx);
        cx.notify();
    }

    /// The editor over the pane, while one is open: the file's name, whether it holds changes,
    /// the keys that save and close it, and the text itself.
    pub(super) fn render_editor(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let editor = self.editing.clone()?;
        let (name, dirty) = {
            let editor = editor.read(cx);
            (editor.file_name(), editor.dirty())
        };
        Some(
            div()
                .id("editor-overlay")
                .debug_selector(|| "editor-overlay".to_owned())
                .absolute()
                .inset_0()
                .flex()
                .flex_col()
                .bg(theme::paper())
                // Before the pane's own keys, so Esc closes the editor and not something
                // behind it.
                .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" {
                        this.close_editor(window, cx);
                        cx.stop_propagation();
                    }
                }))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(theme::s_8())
                        .h(theme::h_ctx())
                        .px(theme::s_12())
                        .bg(theme::surface())
                        .text_size(theme::fs_12())
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .text_color(theme::text())
                                .child(name),
                        )
                        .when(dirty, |d| {
                            d.child(
                                div()
                                    .flex_none()
                                    .text_size(theme::fs_11())
                                    .text_color(theme::text_muted())
                                    .child(t!("editor.unsaved").into_owned()),
                            )
                        })
                        .child(
                            div()
                                .flex_none()
                                .text_size(theme::fs_11())
                                .text_color(theme::text_muted())
                                .child(t!("editor.keys").into_owned()),
                        ),
                )
                .child(div().flex_1().min_h_0().child(editor))
                .into_any_element(),
        )
    }
}
