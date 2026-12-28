// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The smart folders' section (#15): the saved searches the settings keep, drawn as folders.
//!
//! A row opens its search in a tab: a tab on the folder the search runs under, with the query in
//! its search box, as if it had been typed there. Its menu renames it, types a new query for it,
//! or forgets it, the way a favorite's menu does. The rules of a search are
//! `atheer_core::smart_folder`; the rows are only how one is reached. A section with nothing saved
//! draws nothing at all, heading and all, so a window that never made one looks as it always did.

use gpui::{
    AnyElement, ClickEvent, Context, MouseButton, MouseDownEvent, SharedString, Window, div,
    prelude::*, svg,
};
use rust_i18n::t;

use super::{Sidebar, SidebarAction};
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
            .map(|(at, folder)| {
                // Its name, or its query, being typed in its row (#15).
                let boxed = self
                    .smart_rename_box(at, false)
                    .or_else(|| self.smart_rename_box(at, true));
                self.render_smart_row(at, folder, boxed)
            })
            .collect()
    }

    /// One saved search: its name, with its query as the row's tooltip. A click opens it here,
    /// Ctrl or the middle click in a tab behind, and the right click its menu.
    fn render_smart_row(
        &self,
        at: usize,
        folder: &atheer_core::smart_folder::SmartFolder,
        boxed: Option<gpui::Entity<crate::text_input::TextInput>>,
    ) -> AnyElement {
        let label: SharedString = folder.label().to_owned().into();
        let tip = format!("{}  ·  {}", folder.label(), folder.query);
        let id = SharedString::from(format!("smart-folder-{at}"));
        let menu = smart_menu(at);
        let row_menu = menu.clone();
        let middle_menu = menu.clone();
        let label_child: AnyElement = match boxed {
            Some(input) => div().flex_1().min_w_0().child(input).into_any_element(),
            None => div()
                .flex_1()
                .min_w_0()
                .truncate()
                .pl(theme::s_4())
                .child(label.clone())
                .into_any_element(),
        };
        let row = div()
            .id(id.clone())
            .debug_selector({
                let id = id.clone();
                move || id.to_string()
            })
            .a11y(gpui::Role::TreeItem, label)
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
            .child(label_child)
            .on_click(self.on_window(move |this, e: &ClickEvent, window, cx| {
                // Ctrl opens it behind, as the favorites' rows do.
                let action = SidebarAction::OpenSmartFolder {
                    at,
                    behind: e.modifiers().control,
                };
                this.run_sidebar_action(action, window, cx);
            }))
            .on_mouse_down(
                MouseButton::Middle,
                self.on_window(move |this, _: &MouseDownEvent, window, cx| {
                    this.run_sidebar_action(
                        SidebarAction::OpenSmartFolder { at, behind: true },
                        window,
                        cx,
                    );
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                self.on_window(move |this, e: &MouseDownEvent, _, cx| {
                    this.open_sidebar_menu(e.position, middle_menu.clone(), cx);
                }),
            );
        self.nav_row(
            row,
            id,
            false,
            move || crate::workspace::sidebar_keys::NavRow {
                depth: 1,
                expanded: None,
                open: std::rc::Rc::new(move |this, window, cx| {
                    this.run_sidebar_action(
                        SidebarAction::OpenSmartFolder { at, behind: false },
                        window,
                        cx,
                    );
                }),
                expand: None,
                menu: Some(std::rc::Rc::new(move |_, _| row_menu.clone())),
                pin: None,
                section: None,
            },
            self.workspace.clone(),
        )
        .into_any_element()
    }
}

impl Workspace {
    /// Opens the saved search drawn at `at`: a tab on the folder it searches under, asked for its
    /// query. `behind`: the tab goes behind the one in front and runs once it is shown.
    pub(in crate::workspace) fn open_smart_folder(
        &mut self,
        at: usize,
        behind: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let folders = crate::smart_folders::all(&SettingsStore::global(cx).read(cx).settings);
        let Some(folder) = folders.all().get(at) else {
            return;
        };
        let (root, query) = (folder.root.clone(), folder.query.clone());
        let slot = self.end_of_tabs();
        self.open_folder_tab(root, slot, !behind, window, cx);
        if behind {
            return;
        }
        let search = crate::settings::SessionSearch {
            text: query,
            scope: crate::explorer::scope::Scope::default(),
            within: None,
        };
        let view = self.active_view().clone();
        view.update(cx, |explorer, cx| explorer.keep_search(search, cx));
        self.run_kept_searches(cx);
    }
}

/// A saved search's right-click menu (#15): opening it in a tab of its own, naming it, typing a
/// new query for it, and forgetting it.
pub(super) fn smart_menu(at: usize) -> Vec<(SharedString, SidebarAction)> {
    vec![
        (
            t!("sidebar.open_in_new_tab").to_string().into(),
            SidebarAction::OpenSmartFolder { at, behind: false },
        ),
        (
            t!("sidebar.smart_rename").to_string().into(),
            SidebarAction::RenameSmartFolder(at),
        ),
        (
            t!("sidebar.smart_edit_query").to_string().into(),
            SidebarAction::EditSmartFolderQuery(at),
        ),
        (
            t!("sidebar.forget_smart_folder").to_string().into(),
            SidebarAction::ForgetSmartFolder(at),
        ),
    ]
}
