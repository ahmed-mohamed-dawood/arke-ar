// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Splitting a file into parts and joining the parts back (#43): the pane's side of
//! `arke_core::split`. The work runs on a thread of its own with its progress in the operation
//! center (cancel there stops it), so neither the copy path nor the drawing thread waits on it.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{Context, Subscription, Window};
use rust_i18n::{t, tn};

use arke_core::split::{self, Manifest, SplitError};

use super::{AppEvent, Explorer, spawn_thread};
use crate::shell::OpOutcome;
use crate::split_dialog::{SplitDialog, SplitDialogEvent};

/// The manifest that goes with a selected name, worked out from the name alone: the record
/// itself, or the record of the file a part belongs to (`movie.mkv.00002` → `movie.mkv.arke-
/// split.json`). Whether it is there is the job's business, on its thread.
fn manifest_for(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_string_lossy().into_owned();
    if name.ends_with(split::MANIFEST_SUFFIX) {
        return Some(path.to_path_buf());
    }
    let (base, number) = name.rsplit_once('.')?;
    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(path.with_file_name(format!("{base}{}", split::MANIFEST_SUFFIX)))
}

/// The name shown for a job and in its notice.
fn name_of(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

impl Explorer {
    /// The one file selected, with the size the listing has for it. `None` when nothing, or more
    /// than one thing, is selected, or when it isn't a file.
    fn one_selected_file(&self) -> Option<(PathBuf, u64)> {
        let model = self.model.as_ref()?;
        let mut names = self.selection.names();
        let name = names.next()?;
        if names.next().is_some() {
            return None;
        }
        let entry = model.entries.iter().find(|e| e.name.as_ref() == &**name)?;
        (entry.kind == arke_core::EntryKind::File).then(|| (model.path.join(&**name), entry.size))
    }

    /// "Split file…": asks how big the parts should be, then splits (#43).
    pub(super) fn split_file(
        &mut self,
        _: &super::SplitFile,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((path, size)) = self.one_selected_file() else {
            self.notice.text = Some(t!("split.one_file").into_owned());
            cx.notify();
            return;
        };
        let name = name_of(&path);
        let dialog = cx.new(|cx| SplitDialog::new(name, size, window, cx));
        let events = cx.subscribe_in(
            &dialog,
            window,
            move |this, _, event: &SplitDialogEvent, _window, cx| match event {
                SplitDialogEvent::Start(part_size) => {
                    let part_size = *part_size;
                    this.close_split_dialog(cx);
                    this.start_split(path.clone(), part_size, cx);
                }
                SplitDialogEvent::Closed => this.close_split_dialog(cx),
            },
        );
        self.split_dialog = Some((dialog, events));
        cx.notify();
    }

    /// Takes the size box away (a choice was made or it was closed).
    fn close_split_dialog(&mut self, cx: &mut Context<Self>) {
        self.split_dialog = None;
        cx.notify();
    }

    /// Splits `path` into parts of `part_size` bytes on a thread of its own.
    fn start_split(&mut self, path: PathBuf, part_size: u64, cx: &mut Context<Self>) {
        let name = name_of(&path);
        let (job, ops) = crate::op_center::OpCenter::begin(cx, "op.split", Some((name.clone(), 1)));
        let tx = self.events_tx.clone();
        let source = path.clone();
        spawn_thread("split", move || {
            let counters = Arc::clone(&ops);
            let mut on = move |p: split::Progress| {
                counters.wait_if_paused();
                counters.set_work(arke_platform::types::Work {
                    done: p.done,
                    total: p.total,
                    in_bytes: true,
                });
            };
            let result = split::split(&source, part_size, &ops.cancel, &mut on);
            crate::finish_first::deliver(&tx, AppEvent::SplitDone { job, name, result });
        });
        cx.notify();
    }

    /// "Join parts…": puts a split file back together, checking every part (#43).
    pub(super) fn join_parts(
        &mut self,
        _: &super::JoinParts,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((path, _)) = self.one_selected_file() else {
            self.notice.text = Some(t!("join.one_file").into_owned());
            cx.notify();
            return;
        };
        let Some(record) = manifest_for(&path) else {
            self.notice.text = Some(t!("join.not_a_part").into_owned());
            cx.notify();
            return;
        };
        let name = name_of(&path);
        let (job, ops) = crate::op_center::OpCenter::begin(cx, "op.join", Some((name.clone(), 1)));
        let tx = self.events_tx.clone();
        spawn_thread("join", move || {
            let counters = Arc::clone(&ops);
            let mut on = move |p: split::Progress| {
                counters.wait_if_paused();
                counters.set_work(arke_platform::types::Work {
                    done: p.done,
                    total: p.total,
                    in_bytes: true,
                });
            };
            let result = join_from(&record, &ops.cancel, &mut on);
            crate::finish_first::deliver(&tx, AppEvent::JoinDone { job, name, result });
        });
        cx.notify();
    }

    /// A split ended: the operation center says so, and the pane says what came of it.
    pub(super) fn handle_split_done(
        &mut self,
        job: u64,
        name: String,
        result: Result<Manifest, SplitError>,
        cx: &mut Context<Self>,
    ) {
        let reported = match &result {
            Ok(_) => Ok(OpOutcome::Done),
            Err(SplitError::Cancelled) => Ok(OpOutcome::Cancelled),
            Err(e) => Err(e),
        };
        crate::op_center::OpCenter::finish(cx, job, "op.split", &reported);
        match result {
            Ok(manifest) => {
                let parts = manifest.parts.len();
                self.notice.text =
                    Some(tn!("split.done", parts, name = name.as_str()).into_owned());
            }
            Err(SplitError::Cancelled) => {
                self.notice.text = Some(t!("split.cancelled").into_owned());
            }
            Err(e) => {
                self.error = Some(t!("split.failed", name = name, error = e).into_owned());
            }
        }
        cx.notify();
    }

    /// A join ended: the operation center says so, and the pane says what came of it.
    pub(super) fn handle_join_done(
        &mut self,
        job: u64,
        name: String,
        result: Result<split::Joined, SplitError>,
        cx: &mut Context<Self>,
    ) {
        let reported = match &result {
            Ok(_) => Ok(OpOutcome::Done),
            Err(SplitError::Cancelled) => Ok(OpOutcome::Cancelled),
            Err(e) => Err(e),
        };
        crate::op_center::OpCenter::finish(cx, job, "op.join", &reported);
        match result {
            Ok(joined) => {
                let joined_name = name_of(&joined.path);
                self.notice.text = Some(
                    tn!(
                        "join.done",
                        joined.parts,
                        name = joined_name.as_str(),
                        size = arke_core::format::format_size(joined.bytes)
                    )
                    .into_owned(),
                );
                if joined.path.parent() == self.current_path() {
                    self.selection.select_name(Arc::from(joined_name.as_str()));
                    self.scroll_to_cursor = Some(gpui::ScrollStrategy::Nearest);
                    self.resolve_cursor();
                }
            }
            Err(SplitError::Cancelled) => {
                self.notice.text = Some(t!("join.cancelled").into_owned());
            }
            Err(e) => {
                self.error = Some(t!("join.failed", name = name, error = e).into_owned());
            }
        }
        cx.notify();
    }
}

/// Reads the record and joins its parts, on the job's thread.
fn join_from(
    record: &Path,
    cancel: &std::sync::atomic::AtomicBool,
    on: &mut dyn FnMut(split::Progress),
) -> Result<split::Joined, SplitError> {
    let manifest = split::read_manifest(record)?;
    let dir = record.parent().unwrap_or_else(|| Path::new("."));
    split::join(&manifest, dir, None, cancel, on)
}

/// The dialog drawn over the pane, if one is open.
pub(super) fn render_split_dialog(
    dialog: Option<&(gpui::Entity<SplitDialog>, Subscription)>,
) -> Option<gpui::AnyElement> {
    let (dialog, _) = dialog?;
    Some(
        gpui::deferred(
            gpui::anchored()
                .position(gpui::point(gpui::px(0.), gpui::px(0.)))
                .child(dialog.clone()),
        )
        .into_any_element(),
    )
}
