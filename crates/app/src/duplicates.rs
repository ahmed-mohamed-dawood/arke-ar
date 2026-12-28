// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! "Duplicate files": the files below the folders the user picked whose content is the same
//! ([`atheer_core::duplicates`]). The walk and the reading run on a background thread with a bar and
//! a Cancel button; the list shows one row per group and one per file in it, and a file's row
//! opens the folder that holds it with the file selected.
//!
//! Nothing is read before the dialog opens, and nothing on disk is changed by it: the list is what
//! the user acts on afterwards, in the pane the row opens.
//!
//! The dialog is opened and drawn by the window (`workspace/dialogs.rs`, `workspace/render.rs`);
//! it takes the folders, the file system and the shell (for picking another folder), and knows
//! nothing of the pane that opened it.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use atheer_core::duplicates::{self, Duplicates, Phase, Progress};
use atheer_core::format::format_size;
use atheer_core::fs::Fs;
use gpui::{
    AnyElement, App, ClickEvent, Context, EventEmitter, FocusHandle, Focusable, KeyBinding,
    SharedString, UniformListScrollHandle, Window, actions, div, prelude::*, uniform_list,
};
use rust_i18n::t;

use crate::a11y::A11yExt as _;
use crate::components::{Button, Dialog, DialogButtons, DialogWidth};
use crate::pick_file::pick_file;
use crate::scrollbar::ScrollbarDrag;
use crate::shell::{PickRequest, Shell};
use crate::theme;

actions!(duplicates, [DuplicatesCancel]);

const CONTEXT: &str = "DuplicatesDialog";

/// How often the bar is redrawn while the scan runs.
const TICK: Duration = Duration::from_millis(120);

/// Rows shown at most before the list scrolls.
const ROWS_SHOWN: usize = 9;

pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", DuplicatesCancel, Some(CONTEXT))]);
}

/// What the dialog tells the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DuplicatesEvent {
    /// Closed: nothing on disk was changed, so the pane has nothing to do.
    Closed,
    /// Show this file in the folder that holds it, with the file selected.
    Reveal(PathBuf),
}

/// How the scan stands.
enum State {
    /// Walking the folders and reading the files that could have a twin.
    Scanning,
    /// What the scan found.
    Found(Box<Duplicates>),
}

/// One line of the list: a group's heading, or a file in one.
enum Row {
    /// How many files are alike, and how much keeping one of them gives back.
    Group {
        /// Their size.
        size: u64,
        /// How many are in the group.
        count: usize,
        /// What keeping one of them gives back.
        wasted: u64,
    },
    /// One of the files: pressing it shows it in its folder.
    File {
        /// Where it is.
        path: PathBuf,
        /// How the row shows it.
        shown: String,
    },
}

pub(crate) struct DuplicatesDialog {
    /// The folders looked through.
    roots: Vec<PathBuf>,
    fs: Arc<dyn Fs>,
    shell: Arc<dyn Shell>,
    state: State,
    /// The list's rows, made once when the scan is over.
    rows: Vec<Row>,
    /// How far the scan got, read by the bar.
    progress: Arc<Progress>,
    /// Stops the scan when the dialog closes or another folder is added.
    cancel: Arc<AtomicBool>,
    scroll: UniformListScrollHandle,
    scrollbar: ScrollbarDrag,
    focus: FocusHandle,
    /// Cancelled, and fading out until the window drops it.
    leaving: bool,
}

impl EventEmitter<DuplicatesEvent> for DuplicatesDialog {}

impl Focusable for DuplicatesDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl DuplicatesDialog {
    pub(crate) fn new(
        roots: Vec<PathBuf>,
        fs: Arc<dyn Fs>,
        shell: Arc<dyn Shell>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self {
            roots,
            fs,
            shell,
            state: State::Scanning,
            rows: Vec::new(),
            progress: Arc::new(Progress::default()),
            cancel: Arc::new(AtomicBool::new(false)),
            scroll: UniformListScrollHandle::new(),
            scrollbar: ScrollbarDrag::default(),
            focus: cx.focus_handle(),
            leaving: false,
        };
        this.start_scan(cx);
        this
    }

    /// Walks the folders and reads the files that could have a twin, on a background thread.
    fn start_scan(&mut self, cx: &mut Context<Self>) {
        // A scan already running stops at the next file it reads.
        self.cancel.store(true, Ordering::Relaxed);
        self.state = State::Scanning;
        self.rows.clear();
        self.cancel = Arc::new(AtomicBool::new(false));
        self.progress = Arc::new(Progress::default());
        let fs = Arc::clone(&self.fs);
        let roots = self.roots.clone();
        let cancel = Arc::clone(&self.cancel);
        let progress = Arc::clone(&self.progress);
        let (tx, rx) = flume::bounded(1);
        atheer_platform::spawn_thread("duplicates", move || {
            let _ = tx.send(duplicates::scan(fs.as_ref(), &roots, &cancel, &progress));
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
                this.rows = rows_of(&found, &this.roots);
                this.state = State::Found(Box::new(found));
                cx.notify();
            });
        })
        .detach();
        // The bar moves while the scan runs, so the dialog is redrawn until it is over.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let running = this
                    .update(cx, |this, cx| {
                        if !matches!(this.state, State::Scanning) {
                            return false;
                        }
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !running {
                    return;
                }
            }
        })
        .detach();
        cx.notify();
    }

    /// Cancels: a scan still running stops at the next file it reads.
    fn cancel(&mut self, cx: &mut Context<Self>) {
        if self.leaving {
            return;
        }
        self.cancel.store(true, Ordering::Relaxed);
        // The window keeps it a moment to fade out (`Workspace::on_duplicates`).
        self.leaving = true;
        cx.emit(DuplicatesEvent::Closed);
    }

    /// Shows a file where it is, and keeps the list open for the next one.
    fn reveal(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        cx.emit(DuplicatesEvent::Reveal(path));
    }

    /// Asks for another folder to look through, and starts over with it.
    fn add_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let request = PickRequest {
            folders: true,
            title: t!("duplicates.add_folder_title").into_owned(),
            ..PickRequest::default()
        };
        pick_file(&self.shell, request, window, cx, |this, path, cx| {
            if !this.roots.contains(&path) {
                this.roots.push(path);
            }
            this.start_scan(cx);
        });
    }

    /// The lines above the list: what was found, or how the work stands.
    fn summary(&self) -> Vec<String> {
        match &self.state {
            State::Scanning => self.scanning_lines(),
            State::Found(found) if found.is_empty() => {
                let mut lines = vec![t!("duplicates.none").into_owned()];
                if found.cloud_files > 0 {
                    lines.push(tn!("duplicates.cloud", found.cloud_files as usize).into_owned());
                }
                if found.partial {
                    lines.push(t!("duplicates.partial").into_owned());
                }
                lines
            }
            State::Found(found) => {
                let mut lines = vec![
                    tn!("duplicates.groups", found.len()).into_owned(),
                    tn!("duplicates.files", found.files_in_groups() as usize).into_owned(),
                    t!("duplicates.free", size = format_size(found.wasted())).into_owned(),
                ];
                if found.cloud_files > 0 {
                    lines.push(tn!("duplicates.cloud", found.cloud_files as usize).into_owned());
                }
                if found.partial {
                    lines.push(t!("duplicates.partial").into_owned());
                }
                lines
            }
        }
    }

    /// What a scan still running says: the folders found so far, and how much of the reading is
    /// done.
    fn scanning_lines(&self) -> Vec<String> {
        let mut lines = vec![t!("duplicates.scanning").into_owned()];
        let files = self.progress.files();
        if files > 0 {
            lines.push(tn!("duplicates.listed", files as usize).into_owned());
        }
        if self.progress.phase() != Phase::Comparing {
            return lines;
        }
        let to_read = self.progress.files_to_read();
        if to_read > 0 {
            lines.push(tn!("duplicates.reading", to_read as usize).into_owned());
        }
        if self.progress.bytes_to_read() > 0 {
            lines.push(
                t!(
                    "duplicates.bytes",
                    done = format_size(self.progress.bytes_read()),
                    total = format_size(self.progress.bytes_to_read())
                )
                .into_owned(),
            );
        }
        lines
    }

    /// The bar, while the scan runs.
    fn render_bar(&self) -> Option<AnyElement> {
        if !matches!(self.state, State::Scanning) {
            return None;
        }
        let fraction = self.progress.fraction();
        Some(
            div()
                .id("duplicates-progress")
                .a11y_progress(fraction)
                .h(theme::s_4())
                .w_full()
                .rounded(theme::R_FULL)
                .bg(theme::line())
                .overflow_hidden()
                .when_some(fraction, |bar, fraction| {
                    bar.child(
                        div()
                            .h_full()
                            .rounded(theme::R_FULL)
                            .bg(theme::signal())
                            .w(gpui::relative(fraction)),
                    )
                })
                .into_any_element(),
        )
    }

    /// The folders looked through, so the user can tell which ones the list is about.
    fn render_roots(&self) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(theme::s_2())
            .child(
                div()
                    .text_size(theme::fs_12())
                    .text_color(theme::text_subtle())
                    .child(t!("duplicates.roots").into_owned()),
            )
            .children(self.roots.iter().map(|root| {
                div()
                    .text_size(theme::fs_12())
                    .text_color(theme::text_muted())
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis_start()
                    .child(SharedString::from(root.display().to_string()))
            }))
            .into_any_element()
    }

    /// One row: a group's heading, or a file in it.
    fn render_rows(&self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        range
            .filter_map(|ix| self.rows.get(ix).map(|row| (ix, row)))
            .map(|(ix, row)| match row {
                Row::Group {
                    size,
                    count,
                    wasted,
                } => {
                    let label =
                        tn!("duplicates.group", *count, size = format_size(*size)).into_owned();
                    div()
                        .id(("duplicates-group", ix))
                        .a11y(gpui::Role::ListItem, label.clone())
                        .h(row_h())
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(theme::s_8())
                        .px(theme::s_8())
                        .bg(theme::wash())
                        .child(
                            div()
                                .font_weight(theme::FW_STRONG)
                                .text_color(theme::text())
                                .child(label),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_size(theme::fs_12())
                                .text_color(theme::text_muted())
                                .child(
                                    t!("duplicates.free", size = format_size(*wasted)).into_owned(),
                                ),
                        )
                        .into_any_element()
                }
                Row::File { path, shown } => {
                    let path = path.clone();
                    let label = shown.clone();
                    div()
                        .id(("duplicates-file", ix))
                        .a11y_item(ix, false, false, move || label)
                        .h(row_h())
                        .w_full()
                        .flex()
                        .items_center()
                        .px(theme::s_8())
                        .cursor_pointer()
                        .hover(|style| style.bg(theme::wash()))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.reveal(path.clone(), cx);
                        }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                // A long path keeps its end: the file's own name.
                                .text_ellipsis_start()
                                .text_color(theme::text_muted())
                                .child(SharedString::from(shown.clone())),
                        )
                        .into_any_element()
                }
            })
            .collect()
    }

    /// The list of groups, with its scrollbar.
    fn render_list(&self, count: usize, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let list = uniform_list(
            "duplicates-rows",
            count,
            cx.processor(move |this, range: Range<usize>, _, cx| this.render_rows(range, cx)),
        )
        .track_scroll(&self.scroll)
        .size_full();
        let list_h = row_h() * count.min(ROWS_SHOWN) as f32;
        div()
            .id("duplicates-list")
            .a11y_list(|| t!("duplicates.list").into_owned(), count)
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

/// A row's height.
fn row_h() -> gpui::Pixels {
    theme::height_for_text(28., 1., 12.)
}

/// The list's rows: each group's heading, then its files, the ones giving back the most first.
fn rows_of(found: &Duplicates, roots: &[PathBuf]) -> Vec<Row> {
    let mut rows = Vec::new();
    for group in &found.groups {
        rows.push(Row::Group {
            size: group.size,
            count: group.len(),
            wasted: group.wasted(),
        });
        for file in &group.files {
            rows.push(Row::File {
                shown: shown_path(&file.path, roots),
                path: file.path.clone(),
            });
        }
    }
    rows
}

/// `path` as the list shows it: where it is below the folder it was found in when the scan was
/// given one folder, and the whole path otherwise.
fn shown_path(path: &Path, roots: &[PathBuf]) -> String {
    if let [root] = roots
        && let Ok(below) = path.strip_prefix(root)
    {
        return below.display().to_string();
    }
    path.display().to_string()
}

impl Render for DuplicatesDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.rows.len();
        let lines = self.summary();
        Dialog::new("duplicates", t!("duplicates.title").into_owned())
            .width(DialogWidth::Form)
            .leaving(self.leaving.then(|| "duplicates-leave".into()))
            .key_context(CONTEXT)
            .focus_scope(&self.focus)
            .on_action(cx.listener(|this, _: &DuplicatesCancel, _, cx| this.cancel(cx)))
            .on_dismiss(cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| this.cancel(cx)))
            .child(
                div()
                    .text_color(theme::text_muted())
                    .child(t!("duplicates.intro").into_owned()),
            )
            .child(self.render_roots())
            .children(self.render_bar())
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
            .buttons(DialogButtons::new(
                Button::new("duplicates-close", t!("duplicates.close").into_owned())
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.cancel(cx))),
                Button::new("duplicates-add", t!("duplicates.add_folder").into_owned()).on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.add_folder(window, cx);
                    }),
                ),
            ))
    }
}
