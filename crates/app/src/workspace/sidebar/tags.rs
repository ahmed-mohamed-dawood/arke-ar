// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The tags' section: every tag a row, with how many items have it. A row opens a search for that
//! tag across the PC, as typing `tag:work` in the search box does. The tags themselves are
//! `crate::tags`; the rows are only how one is reached. A section with no tags draws nothing at
//! all, heading and all, as the smart folders' does, so a window that never made one looks as it
//! always did.

use atheer_core::tags::TagId;
use gpui::{
    AnyElement, ClickEvent, Context, MouseButton, MouseDownEvent, SharedString, Window, div,
    prelude::*, svg,
};
use rust_i18n::t;

use super::{Sidebar, SidebarAction, Workspace};
use crate::a11y::A11yExt as _;
use crate::assets::Icon;
use crate::explorer::drop_policy::Target as DropTarget;
use crate::explorer::{Added, DropPlace, TakesDrops as _};
use crate::layout::Item;
use crate::theme;

/// How many items have each tag, and the revision of the tagged items they were counted from.
/// Counted again only when the tags on items change: a list of many thousand items is walked once,
/// not once a frame, and never on a thread that has to wait for a disk.
static COUNTS: std::sync::Mutex<Option<(u64, Vec<(u32, usize)>)>> = std::sync::Mutex::new(None);

impl Sidebar {
    /// The tags' rows, or none while there are no tags.
    pub(super) fn render_tags(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let tags = crate::tags::tags(cx);
        if tags.is_empty() {
            return Vec::new();
        }
        let counts = counts_of(cx);
        tags.into_iter()
            .enumerate()
            .map(|(at, tag)| {
                let count = counts
                    .iter()
                    .find(|(id, _)| *id == tag.id.0)
                    .map_or(0, |(_, count)| *count);
                self.render_tag_row(at, &tag, count)
            })
            .collect()
    }

    /// One tag: its icon in its color, its name, and how many items have it. A click searches for
    /// it here, and files let go on the row get it.
    fn render_tag_row(&self, at: usize, tag: &atheer_core::tags::Tag, count: usize) -> AnyElement {
        let label: SharedString = tag.name.clone().into();
        let id = SharedString::from(format!("tag-{at}"));
        let tip = format!("{}  ·  {}", tag.name, t!("tag.holds", count = count));
        let name = tag.name.clone();
        let id_of = tag.id;
        let menu = tag_menu(tag);
        let right_menu = menu.clone();
        // Its name, or the box it is being renamed in.
        let label_child: AnyElement = match self.tag_rename_box(tag.id) {
            Some(input) => div().flex_1().min_w_0().child(input).into_any_element(),
            None => div()
                .flex_1()
                .min_w_0()
                .truncate()
                .pl(theme::s_4())
                .child(label.clone())
                .into_any_element(),
        };
        div()
            .id(id.clone())
            .debug_selector({
                let id = id.clone();
                move || id.to_string()
            })
            .a11y(gpui::Role::TreeItem, label)
            // Where the layout editor finds the section (`layout/marks.rs`).
            .map(|d| crate::layout::marks::mark(d, crate::layout::marks::Mark::Item(Item::Tags)))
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
                    .debug_selector(|| "tag-row-icon".to_owned())
                    .path(Icon::Tag.path())
                    .size(theme::icon())
                    .flex_none()
                    // The tag's own color, from the one place a color is turned into a paint.
                    .text_color(theme::tag(tag.color)),
            )
            .child(label_child)
            .child(
                div()
                    .debug_selector(|| "tag-row-count".to_owned())
                    .flex_none()
                    .text_color(theme::text_muted())
                    .child(SharedString::from(count.to_string())),
            )
            .on_click(self.on_window(move |this, _: &ClickEvent, window, cx| {
                this.run_sidebar_action(
                    SidebarAction::OpenTag {
                        name: name.clone(),
                    },
                    window,
                    cx,
                );
            }))
            .on_mouse_down(
                MouseButton::Right,
                self.on_window(move |this, e: &MouseDownEvent, _, cx| {
                    this.open_sidebar_menu(e.position, right_menu.clone(), cx);
                }),
            )
            // Files let go on it get the tag, as sticking it on them does: the drop policy's
            // place, the same one the list of tags describes.
            .drop_target(tag_place(id_of, self.workspace.clone()))
            .into_any_element()
    }
}

/// A tag's row as a place the drop policy knows: files let go there get the tag.
fn tag_place(id: TagId, ws: gpui::WeakEntity<Workspace>) -> DropPlace {
    DropPlace::new(DropTarget::Tag, Workspace::tab_target(&ws))
        .key(format!("tag-row:{}", id.0))
        .on_add(move |added, _, cx| {
            if let Added::Tagged(paths) = added {
                let _ = ws.update(cx, |ws, cx| ws.tag_dropped(id, &paths, cx));
            }
        })
}

impl Workspace {
    /// Files let go on a tag's row get it.
    pub(in crate::workspace) fn tag_dropped(
        &mut self,
        id: TagId,
        paths: &[std::path::PathBuf],
        cx: &mut Context<Self>,
    ) {
        if paths.is_empty() {
            return;
        }
        if let Some(store) = crate::tags::TagStore::try_global(cx) {
            store.update(cx, |store, cx| store.stick(paths, true, cx));
        }
    }

    /// Searches for everything that has the tag `name`, across the PC: what typing it in the
    /// search box does. The folder the tab is on doesn't narrow it, as for a saved search.
    pub(in crate::workspace) fn open_tag(
        &mut self,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = atheer_core::index_query::tag_term(&t!("tag.word"), [name.as_str()]);
        let search = crate::settings::SessionSearch {
            text,
            scope: crate::explorer::scope::Scope::default(),
            within: None,
        };
        let view = self.active_view().clone();
        view.update(cx, |explorer, cx| explorer.keep_search(search, cx));
        self.run_kept_searches(cx);
    }
}

/// How many items have each tag, counted from the tagged items once per change of them.
fn counts_of(cx: &gpui::App) -> Vec<(u32, usize)> {
    let Some(store) = crate::tags::TagStore::try_global(cx) else {
        return Vec::new();
    };
    let items = store.read(cx).items();
    let revision = items.revision();
    if let Ok(held) = COUNTS.lock()
        && let Some((seen, counts)) = held.as_ref()
        && *seen == revision
    {
        return counts.clone();
    }
    let counts = count_from(items);
    if let Ok(mut held) = COUNTS.lock() {
        *held = Some((revision, counts.clone()));
    }
    counts
}

/// One pass over the tagged items: how many have each tag. Items that are gone count for nothing,
/// as they do everywhere else.
fn count_from(items: &atheer_core::tags::TagItems) -> Vec<(u32, usize)> {
    let mut counts: Vec<(u32, usize)> = Vec::new();
    for (_, item) in items.iter() {
        if item.gone {
            continue;
        }
        for tag in &item.tags {
            match counts.iter_mut().find(|(id, _)| *id == tag.0) {
                Some((_, count)) => *count += 1,
                None => counts.push((tag.0, 1)),
            }
        }
    }
    counts
}

/// A tag's right-click menu: opening it, naming it, its colors, and deleting it.
pub(super) fn tag_menu(tag: &atheer_core::tags::Tag) -> Vec<(SharedString, SidebarAction)> {
    let mut menu: Vec<(SharedString, SidebarAction)> = vec![
        (
            t!("sidebar.open_in_new_tab").to_string().into(),
            SidebarAction::OpenTag {
                name: tag.name.clone(),
            },
        ),
        (
            t!("tag.rename").to_string().into(),
            SidebarAction::RenameTag(tag.id),
        ),
    ];
    for color in atheer_core::tags::TagColor::SET {
        menu.push((
            crate::explorer::tagging::color_name(color).into(),
            SidebarAction::SetTagColor { id: tag.id, color },
        ));
    }
    menu.push((
        t!("tag.delete").to_string().into(),
        SidebarAction::DeleteTag(tag.id),
    ));
    menu
}
