// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! "Empty folders": scans the folder a pane shows ([`arke_core::empty_folders`]), lists the
//! folders that hold nothing and the ones that hold nothing but folders that are going too, and
//! moves them to the Recycle Bin once the user has seen the list.
//!
//! Nothing is deleted before the list is drawn: the scan runs on a background thread, the dialog
//! shows what it found, and only "Move to Recycle Bin" starts the delete, which also runs in the
//! background. Closing the dialog while the scan runs stops it at the next folder.
//!
//! The dialog is opened and drawn by the window (`workspace/dialogs.rs`, `workspace/render.rs`);
//! it takes the folder, the file system and the shell, and knows nothing of the pane that opened
//! it.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use arke_core::empty_folders::{self, EmptyFolders};
use arke_core::fs::Fs;
use gpui::{
    AnyElement, App, ClickEvent, Context, EventEmitter, FocusHandle, Focusable, KeyBinding,
    SharedString, UniformListScrollHandle, Window, actions, div, prelude::*, px, uniform_list,
};
use rust_i18n::t;

use crate::a11y::A11yExt as _;
use crate::components::{Button, Dialog, DialogButtons, DialogWidth, error_line};
use crate::scrollbar::ScrollbarDrag;
use crate::shell::{FileOp, OpOutcome, Shell, ShellError};
use crate::theme;

actions!(empty_folders, [EmptyFoldersCancel]);

const CONTEXT: &str = "EmptyFoldersDialog";

/// Rows shown at most before the list scrolls.
const ROWS_SHOWN: usize = 8;

pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", EmptyFoldersCancel, Some(CONTEXT))]);
}

/// What the dialog tells the window when it closes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EmptyFoldersEvent {
    /// Closed. `deleted` went to the Recycle Bin, so a pane showing one of them lists its
    /// folder again.
    Closed { deleted: Vec<PathBuf> },
}

/// How the scan or the delete stands.
enum State {
    /// Reading the folders below the one shown.
    Scanning,
    /// What the scan found.
    Found(Box<EmptyFolders>),
    /// Moving `count` folders to the Recycle Bin.
    Deleting { count: usize },
    /// The delete is done: `deleted` went, `failed` didn't.
    Done { deleted: usize, failed: usize },
    /// The delete couldn't run at all, and why.
    Failed(SharedString),
}

pub(crate) struct EmptyFoldersDialog {
    /// The folder whose empty folders are looked for.
    root: PathBuf,
    fs: Arc<dyn Fs>,
    shell: Arc<dyn Shell>,
    state: State,
    /// Stops the scan when the dialog closes.
    cancel: Arc<AtomicBool>,
    scroll: UniformListScrollHandle,
    scrollbar: ScrollbarDrag,
    focus: FocusHandle,
    /// Cancelled, and fading out until the window drops it.
    leaving: bool,
    /// What went to the Recycle Bin, for the pane that showed it.
    gone: Vec<PathBuf>,
}

impl EventEmitter<EmptyFoldersEvent> for EmptyFoldersDialog {}

impl Focusable for EmptyFoldersDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl EmptyFoldersDialog {
    pub(crate) fn new(
        root: PathBuf,
        fs: Arc<dyn Fs>,
        shell: Arc<dyn Shell>,
        cx: &mut Context<Self>,
    ) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        let mut this = Self {
            root,
            fs,
            shell,
            state: State::Scanning,
            cancel,
            scroll: UniformListScrollHandle::new(),
            scrollbar: ScrollbarDrag::default(),
            focus: cx.focus_handle(),
            leaving: false,
            gone: Vec::new(),
        };
        this.start_scan(cx);
        this
    }

    /// Reads the folders below the one shown, on a background thread.
    fn start_scan(&mut self, cx: &mut Context<Self>) {
        self.state = State::Scanning;
        self.gone.clear();
        self.cancel = Arc::new(AtomicBool::new(false));
        let fs = Arc::clone(&self.fs);
        let root = self.root.clone();
        let cancel = Arc::clone(&self.cancel);
        let (tx, rx) = flume::bounded(1);
        arke_platform::spawn_thread("empty-folders", move || {
            let _ = tx.send(empty_folders::scan(fs.as_ref(), &root, &cancel));
        });
        cx.spawn(async move |this, cx| {
            // The dialog closed meanwhile: nothing to show.
            let Ok(found) = rx.recv_async().await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                if found.stopped {
                    return;
                }
                this.state = State::Found(Box::new(found));
                cx.notify();
            });
        });
        cx.notify();
    }

    /// The folders the list draws, if any.
    fn found(&self) -> Option<&EmptyFolders> {
        match &self.state {
            State::Found(found) => Some(found),
            _ => None,
        }
    }

    /// Moves what the list shows to the Recycle Bin, on a background thread.
    fn delete(&mut self, cx: &mut Context<Self>) {
        let Some(found) = self.found() else {
            return;
        };
        let paths = found.paths();
        if paths.is_empty() {
            return;
        }
        let count = paths.len();
        let sent = paths.clone();
        self.state = State::Deleting { count };
        cx.notify();
        let shell = Arc::clone(&self.shell);
        let (tx, rx) = flume::bounded(1);
        arke_platform::spawn_thread("empty-folders-delete", move || {
            let result = shell.file_op(
                &FileOp::Delete {
                    paths,
                    recycle: true,
                },
                None,
            );
            let _ = tx.send(result);
        });
        cx.spawn(async move |this, cx| {
            let result = match rx.recv_async().await {
                Ok(result) => result,
                // The thread is gone with no answer: nothing ran.
                Err(_) => return,
            };
            let _ = this.update(cx, |this, cx| {
                this.state = match result {
                    Ok(OpOutcome::Done) => State::Done {
                        deleted: count,
                        failed: 0,
                    },
                    // Nothing here can cancel a delete; it stopped for another reason.
                    Ok(OpOutcome::Cancelled) => State::Failed(t!("empty_folders.stopped").into()),
                    Err(ShellError::Items { failed }) => State::Done {
                        deleted: count.saturating_sub(failed.len()),
                        failed: failed.len(),
                    },
                    Err(error) => State::Failed(error.to_string().into()),
                };
                if matches!(&this.state, State::Done { .. }) {
                    this.gone = sent;
                }
                cx.notify();
            });
        });
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        if self.leaving {
            return;
        }
        // A scan still running stops at the next folder it reads.
        self.cancel
            .store(true, std::sync::atomic::Ordering::Relaxed);
        // The window keeps it a moment to fade out (`Workspace::on_empty_folders`).
        self.leaving = true;
        cx.emit(EmptyFoldersEvent::Closed {
            deleted: self.gone.clone(),
        });
    }

    /// The lines above the list: what was found, or how the work stands.
    fn summary(&self) -> Vec<String> {
        match &self.state {
            State::Scanning => vec![t!("empty_folders.scanning").into_owned()],
            State::Found(found) if found.is_empty() => {
                vec![t!("empty_folders.empty").into_owned()]
            }
            State::Found(found) => {
                let mut lines = vec![tn!("empty_folders.count", found.len()).into_owned()];
                if found.nested() > 0 {
                    lines.push(tn!("empty_folders.nested", found.nested()).into_owned());
                }
                if found.partial {
                    lines.push(t!("empty_folders.partial").into_owned());
                }
                lines
            }
            State::Deleting { count } => vec![tn!("empty_folders.deleting", *count).into_owned()],
            State::Done { deleted, failed } => {
                let mut lines = vec![tn!("empty_folders.done", *deleted).into_owned()];
                if *failed > 0 {
                    lines.push(tn!("empty_folders.failed", *failed).into_owned());
                }
                lines
            }
            // Drawn by `error_line`, which a screen reader reads out as it appears.
            State::Failed(_) => Vec::new(),
        }
    }

    /// One row: the folder, and why it is going when it isn't empty yet.
    fn render_rows(&self, range: Range<usize>, _: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(found) = self.found() else {
            return Vec::new();
        };
        range
            .filter_map(|ix| found.folders.get(ix))
            .map(|folder| {
                let shown = folder
                    .path
                    .strip_prefix(&self.root)
                    .unwrap_or(&folder.path)
                    .display()
                    .to_string();
                let note =
                    (!folder.empty_now).then(|| t!("empty_folders.nested_note").into_owned());
                let read_out = match &note {
                    Some(note) => format!("{shown}: {note}"),
                    None => shown.clone(),
                };
                div()
                    .h(row_h())
                    .w_full()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .px(theme::s_8())
                    .a11y_text(move || read_out.clone())
                    .child(div().text_color(theme::text()).child(shown))
                    .children(note.map(|note| div().text_color(theme::text_muted()).child(note)))
                    .into_any_element()
            })
            .collect()
    }

    /// The list of folders, with its scrollbar.
    fn render_list(&self, count: usize, cx: &mut Context<Self>) -> gpui::Div {
        let list = uniform_list(
            "empty-folders-rows",
            count,
            cx.processor(move |this, range: Range<usize>, _, cx| this.render_rows(range, cx)),
        )
        .track_scroll(&self.scroll)
        .size_full();
        let list_h = row_h() * count.min(ROWS_SHOWN) as f32;
        div()
            .id("empty-folders-list")
            .a11y_list(|| t!("empty_folders.list").into_owned(), count)
            .relative()
            .w_full()
            .h(list_h)
            .min_h(row_h())
            .flex_shrink(1.)
            .border_t_1()
            .border_b_1()
            .border_color(theme::line())
            .child(list)
            .child(crate::scrollbar::scrollbar(
                self.scroll.0.borrow().base_handle.clone(),
                Rc::clone(&self.scrollbar),
            ))
    }
}

/// A row's height: the folder and, for one that is going with its contents, the line saying so.
fn row_h() -> gpui::Pixels {
    theme::height_for_text(28., 2., 12.)
}

impl Render for EmptyFoldersDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.found().map_or(0, EmptyFolders::len);
        let lines = self.summary();
        let (ok, ok_ready) = match &self.state {
            State::Scanning => (t!("empty_folders.scanning").into_owned(), false),
            State::Found(found) => (t!("confirm.recycle_ok").into_owned(), !found.is_empty()),
            State::Deleting { .. } => (t!("empty_folders.deleting_label").into_owned(), false),
            State::Done { .. } => (t!("empty_folders.scan_again").into_owned(), true),
            State::Failed(_) => (t!("empty_folders.scan_again").into_owned(), true),
        };
        let cancel_label = match &self.state {
            State::Done { .. } | State::Failed(_) => t!("empty_folders.close").into_owned(),
            _ => t!("confirm.cancel").into_owned(),
        };
        Dialog::new("empty-folders", t!("empty_folders.title").into_owned())
            .width(DialogWidth::Form)
            .leaving(self.leaving.then(|| "empty-folders-leave".into()))
            .key_context(CONTEXT)
            .focus_scope(&self.focus)
            .on_action(cx.listener(|this, _: &EmptyFoldersCancel, _, cx| this.cancel(cx)))
            .on_dismiss(cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| this.cancel(cx)))
            .child(
                div()
                    .text_color(theme::text_muted())
                    .child(t!("empty_folders.intro").into_owned()),
            )
            .child(
                div().flex().flex_col().gap(theme::s_2()).children(
                    lines
                        .into_iter()
                        .map(|line| div().text_color(theme::text()).child(line)),
                ),
            )
            .when(count > 0, |dialog| {
                dialog.child(self.render_list(count, cx))
            })
            .when(crate::a11y::active(), |dialog| {
                dialog.child(crate::a11y::end_label_scope())
            })
            .children(match &self.state {
                State::Failed(why) => Some(
                    error_line(why.clone())
                        .id("empty-folders-error")
                        .a11y_live(gpui::Role::Alert, why.clone()),
                ),
                _ => None,
            })
            .buttons(
                DialogButtons::new(
                    Button::new("empty-folders-cancel", cancel_label)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.cancel(cx))),
                    Button::new("empty-folders-ok", ok)
                        .disabled(!ok_ready)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            if matches!(&this.state, State::Found(_)) {
                                this.delete(cx);
                            } else {
                                this.start_scan(cx);
                            }
                        })),
                )
                .danger(matches!(&self.state, State::Found(_))),
            )
    }
}
