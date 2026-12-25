// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! "Dead shortcuts and unfinished downloads": scans the folder a pane shows
//! ([`arke_core::leftovers`]) for shortcuts whose target is gone and for `.part`/`.tmp` files that
//! never finished, lists them for a look, and moves them to the Recycle Bin when the user says so.
//!
//! The `.lnk` targets are read through the shell (`Shell::shortcut_target`, which reads the data
//! the link stores without touching the target); a `.url` is read here, and only one naming a file
//! on this PC counts: whether a web address still answers is a question for the network. Nothing is
//! deleted before the list is drawn, and the scan and the delete both run on background threads.
//!
//! The dialog is opened and drawn by the window (`workspace/dialogs.rs`, `workspace/render.rs`);
//! it takes the folder, the file system and the shell, and knows nothing of the pane that opened
//! it.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use arke_core::format::format_size;
use arke_core::fs::Fs;
use arke_core::leftovers::{self, LeftoverKind, Leftovers};
use gpui::{
    AnyElement, App, ClickEvent, Context, EventEmitter, FocusHandle, Focusable, KeyBinding,
    SharedString, UniformListScrollHandle, Window, actions, div, prelude::*, uniform_list,
};
use rust_i18n::t;

use crate::a11y::A11yExt as _;
use crate::components::{Button, Dialog, DialogButtons, DialogWidth, error_line};
use crate::scrollbar::ScrollbarDrag;
use crate::shell::{FileOp, OpOutcome, Shell, ShellError};
use crate::theme;

actions!(leftovers, [LeftoversCancel]);

const CONTEXT: &str = "LeftoversDialog";

/// Rows shown at most before the list scrolls.
const ROWS_SHOWN: usize = 8;

pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", LeftoversCancel, Some(CONTEXT))]);
}

/// What the dialog tells the window when it closes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LeftoversEvent {
    /// Closed. `deleted` went to the Recycle Bin, so a pane showing one of them lists its
    /// folder again.
    Closed { deleted: Vec<PathBuf> },
}

/// How the scan or the delete stands.
enum State {
    /// Reading the folder.
    Scanning,
    /// What the scan found.
    Found(Box<Leftovers>),
    /// Moving `count` leftovers to the Recycle Bin.
    Deleting { count: usize },
    /// The delete is done: `deleted` went, `failed` didn't.
    Done { deleted: usize, failed: usize },
    /// The delete couldn't run at all, and why.
    Failed(SharedString),
}

pub(crate) struct LeftoversDialog {
    /// The folder looked through.
    root: PathBuf,
    fs: Arc<dyn Fs>,
    shell: Arc<dyn Shell>,
    state: State,
    scroll: UniformListScrollHandle,
    scrollbar: ScrollbarDrag,
    focus: FocusHandle,
    /// Cancelled, and fading out until the window drops it.
    leaving: bool,
    /// What went to the Recycle Bin, for the pane that showed it.
    gone: Vec<PathBuf>,
}

impl EventEmitter<LeftoversEvent> for LeftoversDialog {}

impl Focusable for LeftoversDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl LeftoversDialog {
    pub(crate) fn new(
        root: PathBuf,
        fs: Arc<dyn Fs>,
        shell: Arc<dyn Shell>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self {
            root,
            fs,
            shell,
            state: State::Scanning,
            scroll: UniformListScrollHandle::new(),
            scrollbar: ScrollbarDrag::default(),
            focus: cx.focus_handle(),
            leaving: false,
            gone: Vec::new(),
        };
        this.start_scan(cx);
        this
    }

    /// Reads the folder, on a background thread.
    fn start_scan(&mut self, cx: &mut Context<Self>) {
        self.state = State::Scanning;
        self.gone.clear();
        let fs = Arc::clone(&self.fs);
        let shell = Arc::clone(&self.shell);
        let root = self.root.clone();
        let (tx, rx) = flume::bounded(1);
        arke_platform::spawn_thread("leftovers", move || {
            let resolve = |path: &Path| shell.shortcut_target(path).map(|(target, _)| target);
            let _ = tx.send(leftovers::scan(fs.as_ref(), &root, &resolve));
        });
        cx.spawn(async move |this, cx| {
            // The dialog closed meanwhile: nothing to show.
            let Ok(found) = rx.recv_async().await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.state = State::Found(Box::new(found));
                cx.notify();
            });
        });
        cx.notify();
    }

    /// What the list draws, if anything.
    fn found(&self) -> Option<&Leftovers> {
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
        arke_platform::spawn_thread("leftovers-delete", move || {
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
                    Ok(OpOutcome::Cancelled) => State::Failed(t!("leftovers.stopped").into()),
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
        // The window keeps it a moment to fade out (`Workspace::on_leftovers`).
        self.leaving = true;
        cx.emit(LeftoversEvent::Closed {
            deleted: self.gone.clone(),
        });
    }

    /// The lines above the list: what was found, or how the work stands.
    fn summary(&self) -> Vec<String> {
        match &self.state {
            State::Scanning => vec![t!("leftovers.scanning").into_owned()],
            State::Found(found) if found.is_empty() => {
                vec![t!("leftovers.empty").into_owned()]
            }
            State::Found(found) => {
                let mut lines = vec![tn!("leftovers.count", found.len()).into_owned()];
                if found.dead_shortcuts() > 0 {
                    lines.push(tn!("leftovers.dead", found.dead_shortcuts()).into_owned());
                }
                if found.partial_downloads() > 0 {
                    lines.push(
                        tn!("leftovers.unfinished_count", found.partial_downloads()).into_owned(),
                    );
                }
                if found.partial {
                    lines.push(t!("leftovers.partial").into_owned());
                }
                lines
            }
            State::Deleting { count } => vec![tn!("leftovers.deleting", *count).into_owned()],
            State::Done { deleted, failed } => {
                let mut lines = vec![tn!("leftovers.done", *deleted).into_owned()];
                if *failed > 0 {
                    lines.push(tn!("leftovers.failed", *failed).into_owned());
                }
                lines
            }
            // Drawn by `error_line`, which a screen reader reads out as it appears.
            State::Failed(_) => Vec::new(),
        }
    }

    /// One row: the file, what it is, and where a dead shortcut pointed.
    fn render_rows(&self, range: Range<usize>, _: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(found) = self.found() else {
            return Vec::new();
        };
        range
            .filter_map(|ix| found.items.get(ix))
            .map(|item| {
                let name = item
                    .path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let detail = match (&item.kind, &item.target) {
                    (LeftoverKind::DeadShortcut, Some(target)) => {
                        t!("leftovers.target", target = target.display().to_string()).into_owned()
                    }
                    (LeftoverKind::DeadShortcut, None) => {
                        t!("leftovers.dead_shortcut").into_owned()
                    }
                    (LeftoverKind::PartialDownload, _) => {
                        t!("leftovers.unfinished", size = format_size(item.size)).into_owned()
                    }
                };
                let read_out = format!("{name}: {detail}");
                div()
                    .h(row_h())
                    .w_full()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .px(theme::s_8())
                    .a11y_text(move || read_out.clone())
                    .child(div().text_color(theme::text()).child(name))
                    .child(div().text_color(theme::text_muted()).child(detail))
                    .into_any_element()
            })
            .collect()
    }

    /// The list of leftovers, with its scrollbar.
    fn render_list(&self, count: usize, cx: &mut Context<Self>) -> gpui::Div {
        let list = uniform_list(
            "leftovers-rows",
            count,
            cx.processor(move |this, range: Range<usize>, _, cx| this.render_rows(range, cx)),
        )
        .track_scroll(&self.scroll)
        .size_full();
        let list_h = row_h() * count.min(ROWS_SHOWN) as f32;
        div()
            .id("leftovers-list")
            .a11y_list(|| t!("leftovers.list").into_owned(), count)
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

/// A row's height: the name and the line saying what it is.
fn row_h() -> gpui::Pixels {
    theme::height_for_text(28., 2., 12.)
}

impl Render for LeftoversDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.found().map_or(0, Leftovers::len);
        let lines = self.summary();
        let (ok, ok_ready) = match &self.state {
            State::Scanning => (t!("leftovers.scanning").into_owned(), false),
            State::Found(found) => (t!("confirm.recycle_ok").into_owned(), !found.is_empty()),
            State::Deleting { .. } => (t!("leftovers.deleting_label").into_owned(), false),
            State::Done { .. } | State::Failed(_) => {
                (t!("leftovers.scan_again").into_owned(), true)
            }
        };
        let cancel_label = match &self.state {
            State::Done { .. } | State::Failed(_) => t!("leftovers.close").into_owned(),
            _ => t!("confirm.cancel").into_owned(),
        };
        Dialog::new("leftovers", t!("leftovers.title").into_owned())
            .width(DialogWidth::Form)
            .leaving(self.leaving.then(|| "leftovers-leave".into()))
            .key_context(CONTEXT)
            .focus_scope(&self.focus)
            .on_action(cx.listener(|this, _: &LeftoversCancel, _, cx| this.cancel(cx)))
            .on_dismiss(cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| this.cancel(cx)))
            .child(
                div()
                    .text_color(theme::text_muted())
                    .child(t!("leftovers.intro").into_owned()),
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
                        .id("leftovers-error")
                        .a11y_live(gpui::Role::Alert, why.clone()),
                ),
                _ => None,
            })
            .buttons(
                DialogButtons::new(
                    Button::new("leftovers-cancel", cancel_label)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.cancel(cx))),
                    Button::new("leftovers-ok", ok)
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
