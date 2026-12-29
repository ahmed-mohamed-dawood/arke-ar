// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! What Hams explains: one entry per «؟» beside a control, and the mark that opens it.
//!
//! An entry is three short lines in the user's language (`locales/guide.yml`): what the control
//! is, how to use it, and the one thing that is easy to miss. The id an entry is filed under is
//! the same id the mark carries, so a control says which explanation it opens and nothing else
//! has to be kept in step.
//!
//! The mark is a `canvas` that remembers the rectangle it was drawn in: a click hands that
//! rectangle, moved into the screen's own coordinates, to the window that draws Hams
//! ([`super::window`]). Nothing is measured until a mark is clicked, and a mark that is never
//! clicked costs a cell write per frame.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    App, Bounds, ClickEvent, ParentElement, Pixels, SharedString, Styled, Window, canvas, div,
    point, prelude::*, px,
};
use rust_i18n::t;

use super::window;
use crate::theme;

/// One explanation, the three lines of the bubble.
pub(crate) struct Entry {
    /// The id the mark carries.
    pub(crate) id: &'static str,
    /// The control's name.
    pub(crate) title: SharedString,
    /// What it is.
    pub(crate) what: SharedString,
    /// How to use it.
    pub(crate) how: SharedString,
    /// The one thing that is easy to miss.
    pub(crate) tip: SharedString,
}

macro_rules! entries {
    ($($id:literal => $stem:literal),* $(,)?) => {
        /// Every element the window can point at, in the order the guide adds them.
        pub(crate) const ENTRIES: &[&str] = &[$($id),*];

        /// The explanation filed under `id`, or `None` for an id no mark carries.
        pub(crate) fn entry(id: &str) -> Option<Entry> {
            Some(match id {
                $(
                    $id => Entry {
                        id: $id,
                        title: t!(concat!("guide.", $stem, ".title")).into_owned().into(),
                        what: t!(concat!("guide.", $stem, ".what")).into_owned().into(),
                        how: t!(concat!("guide.", $stem, ".how")).into_owned().into(),
                        tip: t!(concat!("guide.", $stem, ".tip")).into_owned().into(),
                    },
                )*
                _ => return None,
            })
        }
    };
}

entries![
    "toolbar.path" => "toolbar_path",
    "toolbar.nav" => "toolbar_nav",
    "toolbar.refresh" => "toolbar_refresh",
    "toolbar.search" => "toolbar_search",
    "search.scope" => "search_scope",
    "filter.bar" => "filter_bar",
    "view.layout" => "view_layout",
    "view.sort" => "view_sort",
    "preview.pane" => "preview_pane",
    "split.view" => "split_view",
    "tabs" => "tabs",
    "sidebar.places" => "sidebar_places",
    "dock.hams" => "dock_hams",
    "about.page" => "about_page",
    "settings.hams" => "settings_hams",
    "status.line" => "status_line",
    "shelf.panel" => "shelf_panel",
];

/// Where a mark stands: the element it belongs to, and that element's rectangle on the screen.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Anchor {
    /// The id of the entry the mark opens.
    pub(crate) id: &'static str,
    /// The element's rectangle, in screen pixels.
    pub(crate) rect: Bounds<Pixels>,
}

impl Anchor {
    /// The point Hams sits at: the bottom edge of the element, a little to its outside, which is
    /// where he can stand without covering what he explains.
    pub(crate) fn seat(self) -> gpui::Point<Pixels> {
        point(
            self.rect.origin.x + self.rect.size.width + px(6.),
            self.rect.origin.y + self.rect.size.height,
        )
    }
}

/// The «؟» beside a control: the same mark everywhere, so the window explains the same element
/// the same way wherever it is asked from.
///
/// `id` is one of [`ENTRIES`]; a mark whose id has no entry is not drawn, so a control wired to a
/// missing explanation shows nothing rather than an empty bubble.
pub(crate) fn badge(id: &'static str) -> impl IntoElement {
    let known = entry(id).is_some();
    let rect: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::new(Cell::new(None));
    let seen = Rc::clone(&rect);
    div()
        .id(id)
        // A mark is a control: a screen reader — and the Windows UI tree a probe reads — finds it by
        // name. Without a role and a label the element was not in the tree at all, and the probe
        // pressed a file called Help instead.
        .role(gpui::Role::Button)
        .aria_label("\u{061F}")
        .flex_none()
        .relative()
        .size(px(17.))
        .rounded(px(9.))
        .bg(theme::wash_strong())
        .flex()
        .items_center()
        .justify_center()
        .text_size(theme::fs_11())
        .text_color(theme::text())
        .cursor_pointer()
        .debug_selector(move || format!("hams-badge {id}"))
        .child("؟")
        .child(
            canvas(
                move |bounds, _window, _cx| {
                    seen.set(Some(bounds));
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .on_click(move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            if !known {
                return;
            }
            let Some(local) = rect.get() else {
                return;
            };
            // The element's rectangle is in the window's coordinates; the window that draws Hams
            // stands on the screen, so it is told where the element is there.
            let origin = window.bounds().origin;
            let rect = Bounds::new(
                point(origin.x + local.origin.x, origin.y + local.origin.y),
                local.size,
            );
            window::explain(Anchor { id, rect }, cx);
        })
}
