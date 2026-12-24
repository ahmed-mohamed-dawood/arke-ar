// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! What a folder is made of (#10): the numbers `arke_core::folder_stats` counts, in a box over the
//! pane. It opens at once with "counting" in it, so the walk has somewhere to report to, and fills
//! in when the walk ends.

use arke_core::folder_stats::FolderStats;
use gpui::{
    App, ClickEvent, Context, EventEmitter, FocusHandle, Focusable, KeyBinding, Window, actions,
    div, prelude::*,
};
use rust_i18n::{t, tn};

use crate::a11y::A11yExt as _;
use crate::components::{Button, Dialog};
use crate::theme;

actions!(folder_stats_dialog, [FolderStatsClose]);

const CONTEXT: &str = "FolderStatsDialog";

/// How many file types the box lists before the rest are counted as one line.
const TYPES_SHOWN: usize = 8;

pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", FolderStatsClose, Some(CONTEXT))]);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum FolderStatsEvent {
    Closed,
}

pub(crate) struct FolderStatsDialog {
    /// The folder's name, as the box says it.
    name: String,
    /// What the walk found; `None` while it runs.
    stats: Option<FolderStats>,
    /// A subfolder couldn't be read, so the numbers are a floor.
    leaving: bool,
    focus: FocusHandle,
}

impl EventEmitter<FolderStatsEvent> for FolderStatsDialog {}

impl Focusable for FolderStatsDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// One line of the box: what it is, and what it comes to.
fn line(label: String, value: String) -> impl IntoElement {
    div()
        .flex()
        .items_baseline()
        .justify_between()
        .gap(theme::s_12())
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_color(theme::text_muted())
                .child(label),
        )
        .child(div().flex_none().font_weight(theme::FW_STRONG).child(value))
}

/// "3 files · 1.2 GB", in the current language.
fn counted(files: u64, bytes: u64) -> String {
    let count = usize::try_from(files).unwrap_or(usize::MAX);
    format!(
        "{} · {}",
        tn!("stats.files", count),
        arke_core::format::format_size(bytes)
    )
}

impl FolderStatsDialog {
    pub(crate) fn new(name: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            name,
            stats: None,
            leaving: false,
            focus,
        }
    }

    /// The walk ended: the numbers take the place of "counting".
    pub(crate) fn set_stats(&mut self, stats: FolderStats, cx: &mut Context<Self>) {
        self.stats = Some(stats);
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        if self.leaving {
            return;
        }
        self.leaving = true;
        cx.emit(FolderStatsEvent::Closed);
    }
}

impl Render for FolderStatsDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dialog = Dialog::new("folder-stats", t!("stats.title").into_owned())
            .leaving(self.leaving.then(|| "folder-stats-leave".into()))
            .key_context(CONTEXT)
            .focus_scope(&self.focus)
            .on_action(cx.listener(|this, _: &FolderStatsClose, _, cx| this.close(cx)))
            .on_dismiss(cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| this.close(cx)))
            .child(
                div()
                    .text_color(theme::text_muted())
                    .child(t!("stats.for", name = self.name).into_owned()),
            );
        let dialog = match &self.stats {
            None => dialog.child(div().child(t!("stats.counting").into_owned())),
            Some(stats) => {
                let types: Vec<_> = stats
                    .top_types(TYPES_SHOWN)
                    .iter()
                    .map(|kind| {
                        let label = if kind.extension.is_empty() {
                            t!("stats.no_extension").into_owned()
                        } else {
                            kind.extension.clone()
                        };
                        line(label, counted(kind.files, kind.bytes)).into_any_element()
                    })
                    .collect();
                let rest = stats.types.len().saturating_sub(TYPES_SHOWN);
                dialog
                    .child(line(
                        t!("stats.folders").into_owned(),
                        stats.folders.to_string(),
                    ))
                    .child(line(
                        t!("stats.files_all").into_owned(),
                        counted(stats.files, stats.bytes),
                    ))
                    .child(line(
                        t!("stats.depth").into_owned(),
                        stats.max_depth.to_string(),
                    ))
                    .when(stats.partial, |d| {
                        d.child(
                            div()
                                .text_size(theme::fs_12())
                                .text_color(theme::text_subtle())
                                .child(t!("stats.partial").into_owned()),
                        )
                    })
                    .child(
                        div()
                            .mt(theme::s_8())
                            .font_weight(theme::FW_STRONG)
                            .child(t!("stats.by_size").into_owned()),
                    )
                    .children((0..stats.sizes.len()).map(|ix| {
                        let bucket = stats.sizes[ix];
                        let upto = arke_core::format::format_size(
                            arke_core::folder_stats::SIZE_BOUNDS[ix],
                        );
                        line(upto, counted(bucket.files, bucket.bytes)).into_any_element()
                    }))
                    .child(
                        div()
                            .mt(theme::s_8())
                            .font_weight(theme::FW_STRONG)
                            .child(t!("stats.by_type").into_owned()),
                    )
                    .children(types)
                    .when(rest > 0, |d| {
                        d.child(
                            div()
                                .text_size(theme::fs_12())
                                .text_color(theme::text_subtle())
                                .child(tn!("stats.more_types", rest).into_owned()),
                        )
                    })
            }
        };
        let dialog = dialog.when(crate::a11y::active(), |d| {
            d.child(crate::a11y::end_label_scope())
        });
        dialog.child(
            div().mt(theme::s_8()).flex().justify_end().child(
                Button::new("folder-stats-close", t!("confirm.cancel").into_owned())
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.close(cx))),
            ),
        )
    }
}
