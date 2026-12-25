// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The shortcut card: one sheet, opened with a key, of the commands that answer to a key where the
//! user is standing. Every row comes from the command registry (`commands.rs`), so a key changed in
//! Settings shows changed here, and a command added there appears here without being listed twice.

use gpui::{
    AnyElement, App, Context, FocusHandle, Focusable, KeyBinding, SharedString, Window, actions,
    div, prelude::*,
};
use rust_i18n::t;

use super::Workspace;
use super::ShowShortcuts;
use crate::commands;
use crate::settings::SettingsStore;
use crate::theme;

actions!(shortcut_card, [ShortcutsClose]);

/// The key context the card's own keys are bound in: the card's focus handle carries it while it
/// has the keyboard, so Escape closes it and nothing else hears the key.
const CONTEXT: &str = "ShortcutCard";

pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", ShortcutsClose, Some(CONTEXT))]);
}

/// One line: what the command is called, and the key it answers to now.
pub(super) struct Shortcut {
    pub(super) label: SharedString,
    pub(super) key: SharedString,
}

/// The rows under one heading ("where you are" has more than one set of keys).
pub(super) struct Group {
    pub(super) title: SharedString,
    pub(super) rows: Vec<Shortcut>,
}

/// The card itself: what it lists, and the focus that keeps Escape here.
pub(crate) struct ShortcutCard {
    groups: Vec<Group>,
    pub(crate) scope: FocusHandle,
}

impl ShortcutCard {
    /// The card, made from the rows the window worked out.
    pub(super) fn new(groups: Vec<Group>, cx: &mut Context<Workspace>) -> gpui::Entity<Self> {
        cx.new(|cx| Self {
            groups,
            scope: cx.focus_handle(),
        })
    }
}

impl Focusable for ShortcutCard {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.scope.clone()
    }
}

impl Render for ShortcutCard {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let mut rows: Vec<AnyElement> = Vec::new();
        for group in &self.groups {
            rows.push(
                div()
                    .mt(theme::s_8())
                    .text_size(theme::fs_12())
                    .text_color(theme::text_muted())
                    .child(group.title.clone())
                    .into_any_element(),
            );
            for row in &group.rows {
                rows.push(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(theme::s_16())
                        .py(theme::s_2())
                        .child(
                            div()
                                .min_w_0()
                                .text_size(theme::fs_14())
                                .child(row.label.clone()),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_size(theme::fs_12())
                                .text_color(theme::text_subtle())
                                .child(row.key.clone()),
                        )
                        .into_any_element(),
                );
            }
        }
        div()
            .id("shortcut-card")
            .debug_selector(|| "shortcut-card".to_owned())
            .track_focus(&self.scope)
            .occlude()
            .w(theme::width_for_text(520.))
            .max_h(theme::scaled_px(520.))
            .overflow_y_scroll()
            .p(theme::s_16())
            .flex()
            .flex_col()
            .rounded(theme::r_12())
            .bg(theme::overlay())
            .shadow(theme::elev_3())
            .text_size(theme::fs_14())
            .text_color(theme::text())
            .child(
                div()
                    .text_size(theme::fs_14())
                    .font_weight(theme::FW_STRONG)
                    .child(SharedString::from(t!("shortcuts.title").into_owned())),
            )
            .child(
                div()
                    .mt(theme::s_2())
                    .text_size(theme::fs_12())
                    .text_color(theme::text_subtle())
                    .child(SharedString::from(t!("shortcuts.hint").into_owned())),
            )
            .children(rows)
    }
}

impl Workspace {
    /// The key, and the window's menu row: the sheet of keys that work where the user is.
    pub(super) fn show_shortcuts(
        &mut self,
        _: &ShowShortcuts,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.shortcuts.is_some() {
            self.close_shortcuts(window, cx);
            return;
        }
        let settings = SettingsStore::global(cx).read(cx).settings.clone();
        // What the keyboard can reach from here: the page that covers the tab, or the list, and
        // always the window's own keys.
        let mut areas: Vec<(&'static str, SharedString)> = Vec::new();
        if let Some(context) = self.shown_page_context() {
            areas.push((
                context,
                SharedString::from(t!("shortcuts.group_page").into_owned()),
            ));
        } else {
            let list = SharedString::from(t!("shortcuts.group_list").into_owned());
            areas.push(("FileList", list.clone()));
            areas.push(("Explorer", list));
        }
        areas.push((
            "Workspace",
            SharedString::from(t!("shortcuts.group_window").into_owned()),
        ));
        let mut seen: std::collections::HashSet<&'static str> = std::collections::HashSet::new();
        let mut groups: Vec<Group> = Vec::new();
        for (context, title) in areas {
            let mut rows: Vec<Shortcut> = Vec::new();
            for command in commands::runnable() {
                if !command.contexts().contains(&context) {
                    continue;
                }
                // One row per command: its keys are listed where it was first met.
                let Some(key) = commands::shown_key(command, &settings.shortcuts, cx) else {
                    continue;
                };
                if !seen.insert(command.id) {
                    continue;
                }
                rows.push(Shortcut {
                    label: SharedString::from(command.label(cx)),
                    key: SharedString::from(key),
                });
            }
            if !rows.is_empty() {
                rows.sort_by(|a, b| a.label.cmp(&b.label));
                groups.push(Group { title, rows });
            }
        }
        let card = ShortcutCard::new(groups, cx);
        window.focus(&card.read(cx).scope, cx);
        self.shortcuts = Some(card);
        cx.notify();
    }

    /// Closes the sheet and gives the keyboard back to the list.
    pub(super) fn close_shortcuts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.shortcuts.take().is_none() {
            return;
        }
        self.focus_active(window, cx);
        cx.notify();
    }

    /// The key context of the page that covers the tab, if one does.
    fn shown_page_context(&self) -> Option<&'static str> {
        if self.home_open() {
            Some("HomePage")
        } else if self.settings_open() {
            Some("SettingsPage")
        } else if self.recycle_open() {
            Some("RecycleBin")
        } else if self.whats_new_open() {
            Some("WhatsNewPage")
        } else {
            None
        }
    }
}
