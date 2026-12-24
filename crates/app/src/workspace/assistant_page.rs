// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Smart Assist's panel: the chat, the quick chips and the preview card, in a tab of its own like
//! Settings and What's new.
//!
//! The rules are the crate's; this is only what the user sees. A message goes out through the
//! window's `SmartAssist` global, the answer comes back as text, and a proposed batch comes back
//! as the card under the chat: one row per change with a checkbox, "select all", the clash choice
//! and Apply. Nothing here decides what may run — the crate refused what it refused before the
//! card was drawn.

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable, Render, ScrollHandle, SharedString,
    Subscription, Window, div, prelude::*, px,
};
use rust_i18n::t;

use super::Workspace;
use super::pages::{Owner, PageKind};
use arke_smart_assist::assist::{Ctx, Outcome};
use arke_smart_assist::host::{Filter, Found, Host, Listing};
use crate::assets::Icon;
use crate::smart_assist::{SmartAssist, SnapshotHost};
use crate::text_input::{InputEvent, TextInput};
use crate::theme;

/// One line of the chat, as the panel keeps it.
struct Line {
    from_user: bool,
    text: SharedString,
}

/// The panel's own state: what was said, what is in the box, and the note under it.
pub(super) struct AssistantPage {
    /// The tab that owns the page.
    pub(super) owner: Owner,
    pub(super) focus: FocusHandle,
    input: Entity<TextInput>,
    scroll: ScrollHandle,
    lines: Vec<Line>,
    note: Option<SharedString>,
    /// The card's clash choice: skip, or number.
    number_clashes: bool,
    _input_events: Subscription,
}

/// A host with nothing in it until the panel is given the explorer's own (see the report): the
/// listing, the index and the shelf are the explorer's to supply.
fn empty_host() -> SnapshotHost {
    SnapshotHost {
        listing: Listing::default(),
        found: Rc::new(|_: &Filter| Vec::<Found>::new()),
        stage: Rc::new(|_: &[PathBuf]| 0),
        exists: Rc::new(|_: &std::path::Path| false),
    }
}

impl Workspace {
    /// Opens the panel over the active tab, in a tab of its own as Settings does.
    pub(super) fn show_assistant(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(page) = &self.pages.assistant {
            let owner = page.owner.clone();
            self.go_to_page(Some(&owner), window, cx);
            return;
        }
        let owner = self.owner_here(true, cx);
        let page = AssistantPage::new(owner.clone(), window, cx);
        let focus = page.read(cx).focus.clone();
        window.focus(&focus, cx);
        self.pages.assistant = Some(super::pages::AssistantView { owner, page });
        cx.notify();
    }
}

impl AssistantPage {
    fn new(owner: Owner, window: &mut Window, cx: &mut Context<Workspace>) -> Entity<Self> {
        let input = cx.new(|cx| TextInput::new(t!("smart.ask").to_string(), cx).key_stop());
        let page = cx.new(|cx| Self {
            owner,
            focus: cx.focus_handle(),
            input: input.clone(),
            scroll: ScrollHandle::new(),
            lines: Vec::new(),
            note: None,
            number_clashes: false,
            _input_events: cx.subscribe(&input, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Confirm) {
                    this.send(cx);
                }
            }),
        });
        let _ = window;
        page
    }

    /// Sends what is in the box.
    fn send(&mut self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).text().trim().to_owned();
        if text.is_empty() {
            return;
        }
        let folder = std::env::current_dir().unwrap_or_default();
        let ctx = Ctx { folder, ..Ctx::default() };
        let host = empty_host();
        let outcome = SmartAssist::global(cx).send(&text, &ctx, &host);
        self.lines.push(Line { from_user: true, text: text.clone().into() });
        match outcome {
            Outcome::Answered(answer) => {
                if !answer.text.trim().is_empty() {
                    self.lines.push(Line { from_user: false, text: answer.text.into() });
                }
                if answer.plan.is_some() {
                    self.note = Some(t!("smart.card_ready").into());
                }
            }
            Outcome::NeedsKey => self.note = Some(t!("smart.needs_key").into()),
            Outcome::NeedsConsent { files } => {
                self.note = Some(t!("smart.needs_consent", files = files).into());
            }
            Outcome::Wait(wait) => {
                self.note = Some(t!("smart.wait", seconds = wait.as_secs()).into());
            }
            Outcome::Error(err) => self.note = Some(SharedString::from(err)),
        }
        input_clear(&self.input, cx);
        cx.notify();
    }

    /// The preview card, when the crate has a plan for this window.
    fn card(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let plan = SmartAssist::global(cx).plan()?;
        let mut rows: Vec<AnyElement> = Vec::new();
        for (at, item) in plan.items.iter().enumerate() {
            let action = item.action.kind.as_str();
            let path = item.action.path.to_string_lossy().into_owned();
            let ticked = item.selected;
            let refused = item.refused.is_some();
            rows.push(
                div()
                    .id(("smart-plan", at))
                    .flex()
                    .items_center()
                    .gap(theme::s_8())
                    .py(theme::s_4())
                    .when(refused, |d| d.opacity(0.5))
                    .child(
                        div()
                            .size(px(16.))
                            .rounded(theme::r_4())
                            .border_1()
                            .border_color(theme::divider())
                            .when(ticked, |d| d.bg(theme::accent()))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                SmartAssist::global(cx).tick(at, !ticked);
                                this.note = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(theme::fs_12())
                            .child(SharedString::from(format!("{action} · {path}"))),
                    )
                    .into_any_element(),
            );
        }
        Some(
            div()
                .flex()
                .flex_col()
                .gap(theme::s_4())
                .p(theme::s_12())
                .rounded(theme::r_8())
                .bg(theme::wash())
                .child(
                    div()
                        .text_size(theme::fs_12())
                        .font_weight(theme::FW_STRONG)
                        .child(SharedString::from(plan.title())),
                )
                .children(rows)
                .child(
                    div()
                        .flex()
                        .gap(theme::s_8())
                        .child(chip_button(t!("smart.select_all"), cx, |cx| {
                            SmartAssist::global(cx).tick_all(true);
                        }))
                        .child(chip_button(t!("smart.select_none"), cx, |cx| {
                            SmartAssist::global(cx).tick_all(false);
                        }))
                        .child(chip_button(t!("smart.apply"), cx, |cx| {
                            // The batch is built here and run by the explorer's queue (see the
                            // report: the hop to `Explorer::run_op` is the next step).
                            let host = empty_host();
                            let steps = SmartAssist::global(cx).take_batch(cx, &host);
                            log::info!("smart assist: {} steps ready", steps.len());
                        })),
                )
                .into_any_element(),
        )
    }
}

impl Render for AssistantPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let note = self.note.clone();
        let lines: Vec<AnyElement> = self
            .lines
            .iter()
            .map(|line| {
                div()
                    .py(theme::s_4())
                    .text_size(theme::fs_12())
                    .when(line.from_user, |d| d.text_color(theme::text_muted()))
                    .child(line.text.clone())
                    .into_any_element()
            })
            .collect();
        let card = self.card(cx);
        div()
            .flex()
            .flex_col()
            .size_full()
            .gap(theme::s_8())
            .p(theme::s_16())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme::s_8())
                    .child(
                        gpui::svg()
                            .path(Icon::Bolt.path())
                            .size(theme::icon())
                            .text_color(theme::text()),
                    )
                    .child(
                        div()
                            .text_size(theme::fs_16())
                            .font_weight(theme::FW_STRONG)
                            .child(t!("smart.title")),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(theme::s_8())
                    .child(chip(cx, t!("smart.chip_tidy"), "رتّب المجلد ده"))
                    .child(chip(cx, t!("smart.chip_big"), "هاتلي الملفات الكبيرة"))
                    .child(chip(cx, t!("smart.chip_shelf"), "جمّعلي الفيديوهات على الرف")),
            )
            .child(
                div()
                    .id("smart-chat")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(lines),
            )
            .children(card)
            .children(note.map(|note| {
                div().text_size(theme::fs_12()).text_color(theme::text_subtle()).child(note)
            }))
            .child(div().flex().gap(theme::s_8()).items_center().child(self.input.clone()))
    }
}

fn input_clear(input: &Entity<TextInput>, cx: &mut App) {
    input.update(cx, |input, cx| input.set_text(String::new(), cx));
}

/// A quick chip: fills the box with what the user is most likely to ask.
fn chip(
    cx: &mut Context<AssistantPage>,
    label: impl Into<SharedString>,
    fills: &'static str,
) -> AnyElement {
    let label = label.into();
    div()
        .id(SharedString::from(format!("smart-chip-{fills}")))
        .px(theme::s_8())
        .py(theme::s_4())
        .rounded(theme::r_8())
        .bg(theme::wash())
        .text_size(theme::fs_12())
        .cursor_pointer()
        .on_click(cx.listener(move |this, _, _, cx| {
            this.input.update(cx, |input, cx| input.set_text(fills.to_owned(), cx));
            cx.notify();
        }))
        .child(label)
        .into_any_element()
}

/// A small button of the card's own.
fn chip_button(
    label: impl Into<SharedString>,
    cx: &mut Context<AssistantPage>,
    on_click: impl Fn(&mut App) + 'static,
) -> AnyElement {
    let label = label.into();
    div()
        .id(SharedString::from(format!("smart-btn-{label}")))
        .px(theme::s_8())
        .py(theme::s_4())
        .rounded(theme::r_8())
        .bg(theme::selection())
        .text_size(theme::fs_12())
        .cursor_pointer()
        .on_click(cx.listener(move |this, _, _, cx| {
            on_click(cx);
            cx.notify();
            let _ = this;
        }))
        .child(label)
        .into_any_element()
}

impl Focusable for AssistantPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// The page's title and icon, as the tab shows them.
pub(super) const TITLE: &str = "smart.title";
pub(super) const ICON: Icon = Icon::Bolt;

/// The kind of page, for the tab's title.
pub(super) const KIND: PageKind = PageKind::Assistant;
