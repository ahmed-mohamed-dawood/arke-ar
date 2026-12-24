// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! What a folder is made of (#10): the pane's side of `arke_core::folder_stats`. The walk runs on
//! a thread of its own with its progress in the operation center (cancel there stops it), and the
//! box over the pane fills in when it ends.

use std::io;
use std::path::Path;
use std::sync::Arc;

use gpui::{Context, Subscription, Window};
use rust_i18n::t;

use arke_core::folder_stats::{self, FolderStats};

use super::{AppEvent, Explorer, spawn_thread};
use crate::folder_stats_dialog::{FolderStatsDialog, FolderStatsEvent};
use crate::shell::OpOutcome;

impl Explorer {
    /// "Folder statistics": counts what is below the folder shown (#10), in a box that says it is
    /// counting until the walk ends.
    pub(super) fn folder_stats(
        &mut self,
        _: &super::FolderStats,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(dir) = self.current_path().map(Path::to_path_buf) else {
            return;
        };
        let name = dir.file_name().map_or_else(
            || dir.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        let dialog = cx.new(|cx| FolderStatsDialog::new(name.clone(), window, cx));
        let events = cx.subscribe_in(
            &dialog,
            window,
            |this, _, event: &FolderStatsEvent, _, cx| {
                if *event == FolderStatsEvent::Closed {
                    this.stats_dialog = None;
                    cx.notify();
                }
            },
        );
        self.stats_dialog = Some((dialog, events));
        let (job, ops) = crate::op_center::OpCenter::begin(cx, "op.stats", Some((name.clone(), 1)));
        let tx = self.events_tx.clone();
        let fs = Arc::clone(&self.services.fs);
        spawn_thread("folder-stats", move || {
            let counters = Arc::clone(&ops);
            let mut on = move |p: folder_stats::Progress| {
                counters.wait_if_paused();
                counters.set_work(arke_platform::types::Work {
                    done: p.bytes,
                    total: 0,
                    in_bytes: true,
                });
            };
            let result = folder_stats::scan(fs.as_ref(), &dir, &ops.cancel, &mut on);
            crate::finish_first::deliver(&tx, AppEvent::StatsReady { job, name, result });
        });
        cx.notify();
    }

    /// The walk ended: the box shows the numbers, or says why there are none.
    pub(super) fn handle_stats_ready(
        &mut self,
        job: u64,
        name: String,
        result: io::Result<Option<FolderStats>>,
        cx: &mut Context<Self>,
    ) {
        let reported = match &result {
            Ok(Some(_)) => Ok(OpOutcome::Done),
            Ok(None) => Ok(OpOutcome::Cancelled),
            Err(e) => Err(e),
        };
        crate::op_center::OpCenter::finish(cx, job, "op.stats", &reported);
        match result {
            Ok(Some(stats)) => {
                if let Some((dialog, _)) = &self.stats_dialog {
                    let dialog = dialog.clone();
                    dialog.update(cx, |dialog, cx| dialog.set_stats(stats, cx));
                }
            }
            Ok(None) => {
                self.stats_dialog = None;
                self.notice.text = Some(t!("stats.cancelled").into_owned());
            }
            Err(e) => {
                self.stats_dialog = None;
                self.error = Some(t!("stats.failed", name = name, error = e).into_owned());
            }
        }
        cx.notify();
    }
}

/// The box drawn over the pane, if one is open.
pub(super) fn render_stats_dialog(
    dialog: Option<&(gpui::Entity<FolderStatsDialog>, Subscription)>,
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
