// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! GPUI tests for the tags' section in the sidebar (`workspace/sidebar/tags.rs`): a heading and a
//! row per tag while there are tags, and nothing at all, heading and all, while there are none.

use atheer_core::tags::{Tag, TagColor, TagId};
use gpui::px;

use super::*;
use crate::settings::Settings;
use crate::settings::SettingsStore;

fn change(cx: &mut VisualTestContext, f: impl FnOnce(&mut Settings) + 'static) {
    cx.update(|_, cx| SettingsStore::global(cx).update(cx, |s, cx| s.update(f, cx)));
    cx.run_until_parked();
}

fn refresh(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
}

fn drawn(cx: &mut VisualTestContext, selector: &str) -> bool {
    let id: &'static str = Box::leak(selector.to_owned().into_boxed_str());
    cx.debug_bounds(id).is_some()
}

/// A tag called `name`.
fn tag(id: u32, name: &str) -> Tag {
    Tag {
        id: TagId(id),
        name: name.to_owned(),
        color: TagColor::Blue,
    }
}

/// A window on `C:\w`, with a folder in it.
fn window(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    let fs = FakeFs::new();
    fs.insert_dir(r"C:\w", vec![dir("a")]);
    fs.insert_dir(r"C:\w\a", Vec::new());
    let (ws, cx) = setup_workspace(cx, fs, r"C:\w");
    let view = ws.update(cx, |ws, _| ws.active_view().clone());
    wait_until(cx, &view, "load", loaded(r"C:\w"));
    cx.simulate_resize(gpui::size(px(1200.), px(900.)));
    refresh(cx);
    (ws, cx)
}

/// The tags' heading and their rows are there while the settings hold tags, and go, heading and
/// all, when the last one is gone.
#[gpui::test]
fn the_tags_have_a_section_while_there_are_tags(cx: &mut TestAppContext) {
    let (_ws, cx) = window(cx);
    assert!(!drawn(cx, "tags-header"), "nothing to show yet");

    change(cx, |st| st.tags = vec![tag(1, "work"), tag(2, "to do")]);
    refresh(cx);
    assert!(drawn(cx, "tags-header"), "the heading is there");
    assert!(drawn(cx, "tag-0"), "a row per tag");
    assert!(drawn(cx, "tag-1"), "the second tag too");

    change(cx, |st| st.tags.clear());
    refresh(cx);
    assert!(!drawn(cx, "tags-header"), "the heading goes with them");
    assert!(!drawn(cx, "tag-0"), "and the rows");
}
