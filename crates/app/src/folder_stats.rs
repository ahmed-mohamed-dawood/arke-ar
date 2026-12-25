// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! "Folder structure": what is below the folder a pane shows, counted on request
//! ([`arke_core::folder_stats`]): how many folders, how deep they go, how the files' sizes are
//! spread and which extensions they have.
//!
//! Nothing is scanned until the dialog opens, and the walk runs on a background thread so a big
//! folder costs nothing on the UI thread; Esc stops it at the next folder. The numbers are a floor
//! when a folder couldn't be read, and the dialog says so.
//!
//! The dialog is opened and drawn by the window (`workspace/dialogs.rs`, `workspace/render.rs`);
//! it takes the folder and the file system, and knows nothing of the pane that opened it.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use arke_core::folder_stats::{self, FolderStats};
use arke_core::format::{format_count, format_size};
use arke_core::fs::Fs;
use gpui::{
    App, ClickEvent, Context, EventEmitter, FocusHandle, Focusable, KeyBinding, SharedString,
    Window, actions, div, prelude::*,
};
use rust_i18n::t;

use crate::a11y::A11yExt as _;
use crate::components::{Button, Dialog, DialogButtons, DialogWidth, error_line};
use crate::theme;

actions!(folder_stats, [FolderStatsCancel]);

const CONTEXT: &str = "FolderStatsDialog";

pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", FolderStatsCancel, Some(CONTEXT))]);
}

/// What the dialog tells the window when it closes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FolderStatsEvent {
    /// Closed: nothing was changed, so the pane has nothing to do.
    Closed,
}

/// How the walk stands.
enum State {
    /// Counting what is below the folder.
    Scanning,
    /// What the walk counted.
    Ready(Box<FolderStats>),
}

pub(crate) struct FolderStatsDialog {
    /// The folder whose structure is counted.
    root: PathBuf,
    fs: Arc<dyn Fs>,
    state: State,
    /// Stops the walk when the dialog closes.
    cancel: Arc<AtomicBool>,
    focus: FocusHandle,
    /// Cancelled, and fading out until the window drops it.
    leaving: bool,
}

impl EventEmitter<FolderStatsEvent> for FolderStatsDialog {}

impl Focusable for FolderStatsDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl FolderStatsDialog {
    pub(crate) fn new(root: PathBuf, fs: Arc<dyn Fs>, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            root,
            fs,
            state: State::Scanning,
            cancel: Arc::new(AtomicBool::new(false)),
            focus: cx.focus_handle(),
            leaving: false,
        };
        this.start_scan(cx);
        this
    }

    /// Counts what is below the folder, on a background thread.
    fn start_scan(&mut self, cx: &mut Context<Self>) {
        self.state = State::Scanning;
        self.cancel = Arc::new(AtomicBool::new(false));
        let fs = Arc::clone(&self.fs);
        let root = self.root.clone();
        let cancel = Arc::clone(&self.cancel);
        let (tx, rx) = flume::bounded(1);
        arke_platform::spawn_thread("folder-stats", move || {
            let _ = tx.send(folder_stats::scan(fs.as_ref(), &root, &cancel));
        });
        cx.spawn(async move |this, cx| {
            // The dialog closed meanwhile: nothing to show.
            let Ok(stats) = rx.recv_async().await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                if stats.stopped {
                    return;
                }
                this.state = State::Ready(Box::new(stats));
                cx.notify();
            });
        });
        cx.notify();
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        if self.leaving {
            return;
        }
        // A walk still running stops at the next folder it reads.
        self.cancel
            .store(true, std::sync::atomic::Ordering::Relaxed);
        // The window keeps it a moment to fade out (`Workspace::on_folder_stats`).
        self.leaving = true;
        cx.emit(FolderStatsEvent::Closed);
    }

    /// A line of the summary: what it names and its number.
    fn row(&self, label: String, value: String, id: &'static str) -> gpui::Div {
        let read_out = format!("{label}: {value}");
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_between()
            .gap(theme::s_8())
            .py(theme::s_2())
            .a11y_text(move || read_out.clone())
            .child(div().text_color(theme::text_muted()).child(label))
            .child(div().text_color(theme::text()).child(value))
    }

    /// What the walk counted, a line each.
    fn summary(&self) -> Vec<gpui::Div> {
        let State::Ready(stats) = &self.state else {
            return Vec::new();
        };
        let mut rows = vec![
            self.row(
                t!("folder_stats.folders").into_owned(),
                format_count(usize::try_from(stats.folders).unwrap_or(usize::MAX)),
                "folder-stats-folders",
            ),
            self.row(
                t!("folder_stats.deepest").into_owned(),
                format_count(usize::try_from(stats.deepest).unwrap_or(usize::MAX)),
                "folder-stats-deepest",
            ),
            self.row(
                t!("folder_stats.files").into_owned(),
                format_count(usize::try_from(stats.files).unwrap_or(usize::MAX)),
                "folder-stats-files",
            ),
            self.row(
                t!("folder_stats.size").into_owned(),
                format_size(stats.bytes),
                "folder-stats-size",
            ),
        ];
        rows.push(self.heading(t!("folder_stats.sizes").into_owned(), "folder-stats-sizes"));
        for (ix, count) in stats.sizes.iter().enumerate() {
            rows.push(self.row(
                bucket_label(ix),
                format_count(usize::try_from(*count).unwrap_or(usize::MAX)),
                [
                    "folder-stats-size-0",
                    "folder-stats-size-1",
                    "folder-stats-size-2",
                    "folder-stats-size-3",
                ][ix],
            ));
        }
        if !stats.extensions.is_empty() || stats.without_extension > 0 {
            rows.push(self.heading(
                t!("folder_stats.extensions").into_owned(),
                "folder-stats-extensions",
            ));
            for (extension, count) in &stats.extensions {
                rows.push(self.row(
                    extension.clone(),
                    format_count(usize::try_from(*count).unwrap_or(usize::MAX)),
                    "folder-stats-extension",
                ));
            }
            if stats.without_extension > 0 {
                rows.push(self.row(
                    t!("folder_stats.no_extension").into_owned(),
                    format_count(usize::try_from(stats.without_extension).unwrap_or(usize::MAX)),
                    "folder-stats-no-extension",
                ));
            }
        }
        rows
    }

    /// A line naming the rows under it.
    fn heading(&self, label: String, id: &'static str) -> gpui::Div {
        div()
            .id(id)
            .pt(theme::s_8())
            .text_color(theme::text_muted())
            .child(label)
    }
}

/// What a size bucket holds, in the user's words.
fn bucket_label(bucket: usize) -> String {
    match bucket {
        0 => t!("folder_stats.size_under_kb").into_owned(),
        1 => t!("folder_stats.size_under_mb").into_owned(),
        2 => t!("folder_stats.size_under_gb").into_owned(),
        _ => t!("folder_stats.size_over_gb").into_owned(),
    }
}

impl Render for FolderStatsDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scanning = matches!(self.state, State::Scanning);
        let rows = self.summary();
        let mut body = div().flex().flex_col().gap(theme::s_2()).children(rows);
        if scanning {
            body = body.child(
                div()
                    .text_color(theme::text_muted())
                    .child(t!("folder_stats.scanning").into_owned()),
            );
        }
        if let State::Ready(stats) = &self.state
            && stats.partial
        {
            body = body.child(
                error_line(t!("folder_stats.partial").into_owned()).id("folder-stats-partial"),
            );
        }
        let (ok, ok_ready) = if scanning {
            (t!("folder_stats.scanning").into_owned(), false)
        } else {
            (t!("folder_stats.scan_again").into_owned(), true)
        };
        let cancel_label = if scanning {
            t!("confirm.cancel").into_owned()
        } else {
            t!("folder_stats.close").into_owned()
        };
        Dialog::new("folder-stats", t!("folder_stats.title").into_owned())
            .width(DialogWidth::Form)
            .leaving(self.leaving.then(|| "folder-stats-leave".into()))
            .key_context(CONTEXT)
            .focus_scope(&self.focus)
            .on_action(cx.listener(|this, _: &FolderStatsCancel, _, cx| this.cancel(cx)))
            .on_dismiss(cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| this.cancel(cx)))
            .child(
                div()
                    .text_color(theme::text_muted())
                    .child(t!("folder_stats.intro").into_owned()),
            )
            .child(body)
            .when(crate::a11y::active(), |dialog| {
                dialog.child(crate::a11y::end_label_scope())
            })
            .buttons(DialogButtons::new(
                Button::new("folder-stats-cancel", cancel_label)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.cancel(cx))),
                Button::new("folder-stats-ok", ok)
                    .disabled(!ok_ready)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.start_scan(cx))),
            ))
    }
}
