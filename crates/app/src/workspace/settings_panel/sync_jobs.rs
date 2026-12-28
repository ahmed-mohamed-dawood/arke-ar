// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Settings › Files › "Scheduled sync": the jobs that copy a folder into another at a time of
//! day (`crate::scheduled_sync`), each with what its last run did, and the form that adds one:
//! the two folders, when it runs, and whether it mirrors.
//!
//! The list is the settings' own (`Settings::sync_jobs`); what each job last did is the runner's
//! (`crate::scheduled_sync::state_of`), so the line under a job says what Atheer did on its own and
//! when. Nothing is stored until "Add": the folders picked and the time chosen stay in the form
//! until then.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::{AnyElement, ClickEvent, Context, SharedString, div, prelude::*};
use rust_i18n::t;

use super::rows::{card_min_h, group, row_desc, row_icon, row_text, text_button};
use super::{Browse, Page, SettingsEvent, SettingsPanel};
use crate::assets::Icon;
use crate::components::{Button, ButtonVariant};
use crate::scheduled_sync::{self, JobState, Problem, SyncJob};
use crate::settings::SettingsStore;
use crate::theme;
use atheer_core::scheduled_sync::Repeat;

/// The hours the form offers, and the minutes.
const HOURS: u8 = 24;
const MINUTES: [u8; 4] = [0, 15, 30, 45];

/// The form while a job is being added: the two folders, when it runs, and whether it mirrors.
/// Kept on the page so a Browse that closes the form's own window doesn't lose it.
#[derive(Default)]
pub(super) struct Draft {
    /// The form is open.
    pub(super) open: bool,
    /// The folder read from, picked.
    pub(super) source: Option<PathBuf>,
    /// The folder written into, picked.
    pub(super) target: Option<PathBuf>,
    /// When it runs.
    pub(super) repeat: Repeat,
    /// Remove from the target what the source doesn't have.
    pub(super) mirror: bool,
}

impl Draft {
    /// The form as it opens: every day at the default time, not mirroring.
    pub(super) fn new() -> Self {
        Self {
            open: false,
            source: None,
            target: None,
            repeat: Repeat::default(),
            mirror: false,
        }
    }

    /// Closes the form, forgetting what was picked.
    pub(super) fn leave(&mut self) {
        *self = Self::new();
    }

    /// Whether it can be added: both folders picked, a time a day has, and the target not inside
    /// the folder copied from (where a run would copy what the run before it wrote).
    pub(super) fn ready(&self) -> bool {
        let (Some(source), Some(target)) = (&self.source, &self.target) else {
            return false;
        };
        self.repeat.is_valid() && atheer_core::scheduled_sync::fits(source, target)
    }
}

impl SettingsPanel {
    /// A folder picked for the form (`Browse::SyncSource` or `Browse::SyncTarget`).
    pub(super) fn sync_picked(&mut self, what: Browse, path: PathBuf, cx: &mut Context<Self>) {
        match what {
            Browse::SyncSource => self.syncs.source = Some(path),
            Browse::SyncTarget => self.syncs.target = Some(path),
            _ => return,
        }
        cx.notify();
    }

    /// Keeps `jobs` in the settings, and lets the runner know at once: it reads them at its next
    /// look.
    fn sync_keep(&mut self, jobs: Vec<SyncJob>, cx: &mut Context<Self>) {
        scheduled_sync::set_jobs(jobs.clone());
        SettingsStore::global(cx).update(cx, |store, cx| {
            store.update(|settings| settings.sync_jobs = jobs, cx);
        });
    }

    /// Adds what the form holds, when both folders are picked.
    pub(super) fn sync_add(&mut self, cx: &mut Context<Self>) {
        if !self.syncs.ready() {
            return;
        }
        let (Some(source), Some(target)) = (self.syncs.source.clone(), self.syncs.target.clone())
        else {
            return;
        };
        let mut jobs = SettingsStore::global(cx)
            .read(cx)
            .settings
            .sync_jobs
            .clone();
        let job = SyncJob {
            id: new_id(&jobs),
            name: job_name(&source, &target),
            source,
            target,
            repeat: self.syncs.repeat,
            mirror: self.syncs.mirror,
            on: true,
        };
        jobs.push(job);
        self.sync_keep(jobs, cx);
        self.syncs.leave();
        cx.notify();
    }

    /// Removes the job `id`, and what its runs did with it.
    pub(super) fn sync_remove(&mut self, id: &str, cx: &mut Context<Self>) {
        let mut jobs = SettingsStore::global(cx)
            .read(cx)
            .settings
            .sync_jobs
            .clone();
        jobs.retain(|job| job.id != id);
        self.sync_keep(jobs, cx);
        cx.notify();
    }

    /// Turns the job `id` on or off.
    pub(super) fn sync_toggle(&mut self, id: &str, cx: &mut Context<Self>) {
        let mut jobs = SettingsStore::global(cx)
            .read(cx)
            .settings
            .sync_jobs
            .clone();
        for job in &mut jobs {
            if job.id == id {
                job.on = !job.on;
            }
        }
        self.sync_keep(jobs, cx);
        cx.notify();
    }

    /// Asks the runner for the job `id` now, and shows what it did when it is done.
    pub(super) fn sync_run_now(&mut self, id: &str, cx: &mut Context<Self>) {
        scheduled_sync::run_now(id);
        // The run happens on the runner's thread: the line under the job is read again a few
        // seconds later, which is how long a run of a few files takes.
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }
}

/// The card: every job with its last run, then the form or "Add a sync".
pub(super) fn draw(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let mut rows: Vec<AnyElement> = Vec::with_capacity(p.s.sync_jobs.len() + 1);
    for job in &p.s.sync_jobs {
        rows.push(job_row(job, p, cx));
    }
    if p.panel.syncs.open {
        rows.push(form(p, cx));
    } else {
        rows.push(add_row(p, cx));
    }
    group(Some(t!("settings.sync_title")), rows)
}

/// One job: its name over where it copies from and to, when it runs and what the last run did,
/// and the three things that can be done with it.
fn job_row(job: &SyncJob, p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let state = scheduled_sync::state_of(&job.id);
    let (toggle, run, remove) = (job.id.clone(), job.id.clone(), job.id.clone());
    let status = status_line(&state, p);
    div()
        .id(SharedString::from(format!("sync-row-{}", job.id)))
        .min_h(card_min_h())
        .px(theme::s_16())
        .py(theme::s_12())
        .flex()
        .items_center()
        .gap(theme::s_16())
        .child(row_icon(Icon::Refresh, theme::text_muted()))
        .child(row_text(
            job.name.clone().into(),
            Some(
                div()
                    .flex()
                    .flex_col()
                    .gap(theme::s_2())
                    .child(
                        div()
                            .truncate()
                            .text_size(theme::fs_12())
                            .text_color(theme::text_subtle())
                            .child(
                                t!(
                                    "settings.sync_from_to",
                                    from = shown_path(&job.source),
                                    to = shown_path(&job.target)
                                )
                                .into_owned(),
                            ),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(theme::fs_12())
                            .text_color(theme::text_subtle())
                            .child(SharedString::from(format!(
                                "{} · {}",
                                when_text(job.repeat),
                                status
                            ))),
                    )
                    .into_any_element(),
            ),
        ))
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(theme::s_8())
                .child(
                    Button::new(
                        SharedString::from(format!("sync-on-{}", job.id)),
                        if job.on {
                            t!("settings.sync_on").into_owned()
                        } else {
                            t!("settings.sync_off").into_owned()
                        },
                    )
                    .in_row()
                    .key_stop()
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            this.sync_toggle(&toggle, cx);
                        },
                    )),
                )
                .child(
                    Button::new(
                        SharedString::from(format!("sync-run-{}", job.id)),
                        t!("settings.sync_run_now").into_owned(),
                    )
                    .in_row()
                    .key_stop()
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            this.sync_run_now(&run, cx);
                        },
                    )),
                )
                .child(
                    Button::new(
                        SharedString::from(format!("sync-remove-{}", job.id)),
                        t!("settings.sync_remove").into_owned(),
                    )
                    .in_row()
                    .key_stop()
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            this.sync_remove(&remove, cx);
                        },
                    )),
                ),
        )
        .into_any_element()
}

/// What the last run did, in a line: never run, what it copied, or what went wrong.
fn status_line(state: &JobState, p: &Page<'_>) -> String {
    let late = if state.late {
        format!("{} — ", t!("settings.sync_late"))
    } else {
        String::new()
    };
    if !state.has_run() {
        return t!("settings.sync_never").into_owned();
    }
    let when = p.panel.shell.format_time_short(
        std::time::UNIX_EPOCH + Duration::from_secs(u64::try_from(state.ran_at).unwrap_or(0)),
    );
    let did = t!(
        "settings.sync_did",
        copied = state.copied,
        removed = state.removed,
        failed = state.failed
    );
    match &state.problem {
        Problem::None => format!("{late}{did} · {when}"),
        Problem::SourceMissing => format!("{late}{}", t!("settings.sync_source_missing")),
        Problem::TargetMissing => format!("{late}{}", t!("settings.sync_target_missing")),
        Problem::Overlaps => format!("{late}{}", t!("settings.sync_overlaps")),
        Problem::Stopped(err) => format!("{late}{err}"),
        Problem::Items(err) => format!("{late}{did} · {err}"),
    }
}

/// The last row: the form while one is open, "Add a sync" otherwise.
fn add_row(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let has = !p.s.sync_jobs.is_empty();
    div()
        .min_h(card_min_h())
        .px(theme::s_16())
        .py(theme::s_12())
        .flex()
        .items_center()
        .gap(theme::s_16())
        .child(row_icon(Icon::Plus, theme::text_muted()))
        .child(row_text(
            t!("settings.sync_add").into_owned().into(),
            if has {
                None
            } else {
                Some(row_desc(t!("settings.sync_add_desc")))
            },
        ))
        .child(
            Button::new("sync-add", t!("settings.sync_add_button").into_owned())
                .in_row()
                .key_stop()
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.syncs = Draft {
                        open: true,
                        ..Draft::new()
                    };
                    cx.notify();
                })),
        )
        .into_any_element()
}

/// The form: the two folders, when, and whether it mirrors, with Add and Cancel.
fn form(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let draft = &p.panel.syncs;
    let source = draft
        .source
        .as_deref()
        .map_or_else(|| t!("settings.sync_pick").into_owned(), shown_path);
    let target = draft
        .target
        .as_deref()
        .map_or_else(|| t!("settings.sync_pick").into_owned(), shown_path);
    let mut rows: Vec<AnyElement> = Vec::new();
    rows.push(folder_line(
        "sync-source",
        t!("settings.sync_source").into_owned(),
        source,
        Browse::SyncSource,
        cx,
    ));
    rows.push(folder_line(
        "sync-target",
        t!("settings.sync_target").into_owned(),
        target,
        Browse::SyncTarget,
        cx,
    ));
    rows.push(chips_line(
        t!("settings.sync_when").into_owned(),
        vec![
            chip(
                "sync-every-day",
                t!("settings.sync_every_day").into_owned(),
                draft.repeat.weekday.is_none(),
                |this, cx| {
                    this.syncs.repeat.weekday = None;
                    cx.notify();
                },
                cx,
            ),
            chip(
                "sync-every-week",
                t!("settings.sync_every_week").into_owned(),
                draft.repeat.weekday.is_some(),
                |this, cx| {
                    this.syncs.repeat.weekday = Some(5);
                    cx.notify();
                },
                cx,
            ),
        ],
    ));
    if let Some(day) = draft.repeat.weekday {
        let mut days: Vec<AnyElement> = Vec::with_capacity(7);
        for weekday in 1..=7u8 {
            let chosen = day == weekday;
            days.push(chip(
                "sync-day",
                weekday_name(weekday),
                chosen,
                move |this, cx| {
                    this.syncs.repeat.weekday = Some(weekday);
                    cx.notify();
                },
                cx,
            ));
        }
        rows.push(chips_line(t!("settings.sync_day").into_owned(), days));
    }
    let mut hours: Vec<AnyElement> = Vec::with_capacity(usize::from(HOURS));
    for hour in 0..HOURS {
        let chosen = draft.repeat.hour == hour;
        hours.push(chip(
            "sync-hour",
            hour_name(hour),
            chosen,
            move |this, cx| {
                this.syncs.repeat.hour = hour;
                cx.notify();
            },
            cx,
        ));
    }
    rows.push(chips_line(t!("settings.sync_hour").into_owned(), hours));
    let mut minutes: Vec<AnyElement> = Vec::with_capacity(MINUTES.len());
    for minute in MINUTES {
        let chosen = draft.repeat.minute == minute;
        minutes.push(chip(
            "sync-minute",
            format!(":{minute:02}"),
            chosen,
            move |this, cx| {
                this.syncs.repeat.minute = minute;
                cx.notify();
            },
            cx,
        ));
    }
    rows.push(chips_line(t!("settings.sync_minute").into_owned(), minutes));
    rows.push(chips_line(
        t!("settings.sync_mirror").into_owned(),
        vec![
            chip(
                "sync-mirror-on",
                t!("settings.sync_mirror_on").into_owned(),
                draft.mirror,
                |this, cx| {
                    this.syncs.mirror = true;
                    cx.notify();
                },
                cx,
            ),
            chip(
                "sync-mirror-off",
                t!("settings.sync_mirror_off").into_owned(),
                !draft.mirror,
                |this, cx| {
                    this.syncs.mirror = false;
                    cx.notify();
                },
                cx,
            ),
        ],
    ));
    rows.push(
        div()
            .px(theme::s_16())
            .pb(theme::s_12())
            .text_size(theme::fs_12())
            .text_color(theme::text_subtle())
            .child(t!("settings.sync_mirror_note").into_owned())
            .into_any_element(),
    );
    rows.push(
        div()
            .px(theme::s_16())
            .pb(theme::s_12())
            .flex()
            .gap(theme::s_8())
            .child(
                Button::new("sync-save", t!("settings.sync_save").into_owned())
                    .variant(ButtonVariant::Primary)
                    .in_row()
                    .key_stop()
                    .disabled(!p.panel.syncs.ready())
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.sync_add(cx))),
            )
            .child(
                Button::new("sync-cancel", t!("settings.sync_cancel").into_owned())
                    .in_row()
                    .key_stop()
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.syncs.leave();
                        cx.notify();
                    })),
            )
            .into_any_element(),
    );
    group(None, rows)
}

/// A line of the form: its name, then a Browse button reading what is picked.
fn folder_line(
    id: &'static str,
    title: String,
    picked: String,
    ask: Browse,
    cx: &mut Context<SettingsPanel>,
) -> AnyElement {
    div()
        .px(theme::s_16())
        .py(theme::s_8())
        .flex()
        .items_center()
        .gap(theme::s_16())
        .child(
            div()
                .flex_none()
                .w(theme::scaled_px(140.))
                .text_size(theme::fs_12())
                .text_color(theme::text_subtle())
                .child(SharedString::from(title)),
        )
        .child(
            div()
                .flex_1()
                .truncate()
                .text_size(theme::fs_12())
                .child(SharedString::from(picked)),
        )
        .child(text_button(
            id,
            t!("settings.browse"),
            cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(SettingsEvent::Browse(ask))),
        ))
        .into_any_element()
}

/// A line of the form with chips on it.
fn chips_line(title: String, chips: Vec<AnyElement>) -> AnyElement {
    div()
        .px(theme::s_16())
        .py(theme::s_8())
        .flex()
        .flex_col()
        .gap(theme::s_8())
        .child(
            div()
                .text_size(theme::fs_12())
                .text_color(theme::text_subtle())
                .child(SharedString::from(title)),
        )
        .child(div().flex().flex_wrap().gap(theme::s_8()).children(chips))
        .into_any_element()
}

/// One choice of the form: a button that reads as chosen while it is.
fn chip(
    id: &'static str,
    label: impl Into<SharedString>,
    chosen: bool,
    on_click: impl Fn(&mut SettingsPanel, &mut Context<SettingsPanel>) + 'static,
    cx: &mut Context<SettingsPanel>,
) -> AnyElement {
    let button = Button::new(id, label).in_row().key_stop();
    let button = if chosen {
        button.variant(ButtonVariant::Primary)
    } else {
        button
    };
    button
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| on_click(this, cx)))
        .into_any_element()
}

/// A job's name: the two folders, the source first.
fn job_name(source: &Path, target: &Path) -> String {
    format!("{} ← {}", shown_path(source), shown_path(target))
}

/// A folder as the form and the list show it: its own name, or the whole path when it has none.
fn shown_path(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// The next free id: `sync-1`, `sync-2`, ... past the ones the settings hold.
fn new_id(jobs: &[SyncJob]) -> String {
    let mut at = 1;
    loop {
        let id = format!("sync-{at}");
        if !jobs.iter().any(|job| job.id == id) {
            return id;
        }
        at += 1;
    }
}

/// When a job runs, as a line: "كل يوم ١١:٠٠ م" or "كل جمعة ٨:٣٠ ص".
fn when_text(repeat: Repeat) -> String {
    let time = format!(
        "{}:{}",
        hour_name(repeat.hour),
        format!("{:02}", repeat.minute)
    );
    match repeat.weekday {
        None => t!("settings.sync_every_day_at", time = time).into_owned(),
        Some(day) => t!(
            "settings.sync_every_week_at",
            day = weekday_name(day),
            time = time
        )
        .into_owned(),
    }
}

/// An hour of the day as the form and the line say it: 12-hour with the day's half.
fn hour_name(hour: u8) -> String {
    let hour = hour % HOURS;
    let twelve = match hour % 12 {
        0 => 12,
        other => other,
    };
    let half = if hour < 12 {
        t!("settings.sync_am")
    } else {
        t!("settings.sync_pm")
    };
    format!("{twelve}{half}")
}

/// A weekday's name, from its ISO number (1 is Monday).
fn weekday_name(day: u8) -> String {
    match day {
        1 => t!("settings.sync_day_1").into_owned(),
        2 => t!("settings.sync_day_2").into_owned(),
        3 => t!("settings.sync_day_3").into_owned(),
        4 => t!("settings.sync_day_4").into_owned(),
        5 => t!("settings.sync_day_5").into_owned(),
        6 => t!("settings.sync_day_6").into_owned(),
        _ => t!("settings.sync_day_7").into_owned(),
    }
}
