// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The smart folders' section (#15): the saved searches the settings keep, drawn as folders.
//!
//! A row opens its search in a tab: a tab on the folder the search runs under, with the query in
//! its search box, as if it had been typed there. The rules of a search are
//! `arke_core::smart_folder`; the rows are only how one is reached. A section with nothing saved
//! draws nothing at all, heading and all, so a window that never made one looks as it always did.

use std::path::PathBuf;

use arke_core::smart_folder::SmartFolder;
use gpui::{
    AnyElement, ClickEvent, Context, MouseButton, MouseDownEvent, SharedString, Window, div,
    prelude::*, svg,
};

use super::Sidebar;
use crate::a11y::A11yExt as _;
use crate::assets::Icon;
use crate::layout::Item;
use crate::settings::SettingsStore;
use crate::theme;
use crate::workspace::Workspace;

impl Sidebar {
    /// The smart folders' rows, or none when nothing is saved.
    pub(super) fn render_smart(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let folders = crate::smart_folders::all(&SettingsStore::global(cx).read(cx).settings);
        folders
            .all()
            .iter()
            .enumerate()
            .map(|(at, folder)| self.render_smart_row(at, folder))
            .collect()
    }

    /// One saved search: its name, with its query as the row's tooltip. A click opens it here,
    /// Ctrl or the middle click in a tab behind.
    fn render_smart_row(&self, at: usize, folder: &SmartFolder) -> AnyElement {
        let label: SharedString = folder.label().to_owned().into();
        let tip = format!("{}  ·  {}", folder.label(), folder.query);
        let root: PathBuf = folder.root.clone();
        let query: String = folder.query.clone();
        let id = SharedString::from(format!("smart-folder-{at}"));
        let click_root = root.clone();
        let click_query = query.clone();
        let middle_root = root.clone();
        let middle_query = query.clone();
        let row = div()
            .id(id.clone())
            .debug_selector({
                let id = id.clone();
                move || id.to_string()
            })
            .a11y(gpui::Role::TreeItem, label.clone())
            // Where the layout editor finds the section (`layout/marks.rs`).
            .map(|d| crate::layout::marks::mark(d, crate::layout::marks::Mark::Item(Item::Smart)))
            .h(theme::h_row_side())
            .flex()
            .flex_none()
            .items_center()
            .gap(theme::s_4())
            .pl(theme::s_8())
            .pr(theme::s_8())
            .rounded(theme::r_8())
            .cursor_pointer()
            .hover(|s| s.bg(theme::wash()))
            .tooltip(crate::workspace::tooltip(tip))
            .child(
                svg()
                    .debug_selector(|| "smart-folder-icon".to_owned())
                    .path(Icon::Search.path())
                    .size(theme::icon())
                    .flex_none()
                    .text_color(theme::text_muted()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .pl(theme::s_4())
                    .child(label),
            )
            .on_click(self.on_window(move |this, e: &ClickEvent, window, cx| {
                // Ctrl opens it behind, as the favorites' rows do.
                open_search(this, click_root.clone(), click_query.clone(), e.modifiers().control, window, cx);
            }))
            .on_mouse_down(
                MouseButton::Middle,
                self.on_window(move |this, _: &MouseDownEvent, window, cx| {
                    open_search(this, middle_root.clone(), middle_query.clone(), true, window, cx);
                }),
            );
        self.nav_row(
            row,
            id.clone(),
            false,
            move || crate::workspace::sidebar_keys::NavRow {
                depth: 1,
                expanded: None,
                open: std::rc::Rc::new(move |this, window, cx| {
                    open_search(this, root.clone(), query.clone(), false, window, cx);
                }),
                expand: None,
                menu: None,
                pin: None,
                section: None,
            },
            self.workspace.clone(),
        )
        .into_any_element()
    }
}

/// Opens the search kept at `root` and `query`: a tab on that folder, its search box asked for
/// what the smart folder keeps. `behind`: the tab goes behind the one in front and is not
/// searched until it is shown (`Workspace::run_kept_searches`).
fn open_search(
    this: &mut Workspace,
    root: PathBuf,
    query: String,
    behind: bool,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let at = this.end_of_tabs();
    this.open_folder_tab(root, at, !behind, window, cx);
    if behind {
        return;
    }
    let search = crate::settings::SessionSearch {
        text: query,
        scope: crate::explorer::scope::Scope::default(),
        within: None,
    };
    let view = this.active_view().clone();
    view.update(cx, |explorer, cx| explorer.keep_search(search, cx));
    this.run_kept_searches(cx);
}
