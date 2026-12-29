// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Tests for the smart folders' settings (`smart_folders.rs`, #15). The rows are what the sidebar
//! draws and what a change on disk is measured against, so an edit that would lose one has to be
//! refused rather than applied: the same search twice is one row, and a row that vanishes under a
//! typed query is a row the user has to make again.

use super::*;
use crate::settings::SettingsStore;

fn rows(cx: &mut TestAppContext) -> Vec<(String, String, String)> {
    cx.update(|cx| {
        SettingsStore::global(cx)
            .read(cx)
            .settings
            .smart_folders
            .clone()
    })
}

fn kept(cx: &mut TestAppContext, name: &str, root: &str, query: &str) -> (String, String, String) {
    (name.to_owned(), root.to_owned(), query.to_owned())
}

/// Two saved searches, as the sidebar keeps them.
fn two_rows(cx: &mut TestAppContext) {
    cx.update(|cx| {
        SettingsStore::init(None, cx);
        SettingsStore::global(cx).update(cx, |store, cx| {
            store.update(
                |settings| {
                    // The same name on the same folder, so a query the other row keeps would
                    // make them one row. A query another row keeps under another folder is the
                    // user's own business (`ext:pdf` in two folders).
                    settings.smart_folders = vec![
                        ("Big".into(), r"D:\video".into(), "ext:pdf".into()),
                        ("Big".into(), r"D:\video".into(), "size:>1gb".into()),
                    ];
                },
                cx,
            );
        });
    });
}

/// A query that would make the row the one another row already is, on the same folder and with the
/// same name, is refused: the edit that would have merged them leaves the sidebar alone.
#[gpui::test]
fn an_edited_query_that_another_row_keeps_changes_nothing(cx: &mut TestAppContext) {
    two_rows(cx);
    let before = rows(cx);
    assert!(!cx.update(|cx| crate::smart_folders::set_query(0, "size:>1gb", cx)));
    assert_eq!(rows(cx), before);
}

/// A query of its own goes in where the row is, and the others keep their order.
#[gpui::test]
fn an_edited_query_of_its_own_replaces_only_that_row(cx: &mut TestAppContext) {
    two_rows(cx);
    assert!(cx.update(|cx| crate::smart_folders::set_query(0, "ext:docx", cx)));
    assert_eq!(
        rows(cx),
        vec![
            kept(cx, "PDFs", r"C:\docs", "ext:docx"),
            kept(cx, "Big", r"D:\video", "size:>1gb"),
        ]
    );
}

/// A row that isn't there changes nothing, and says so.
#[gpui::test]
fn a_query_for_a_row_that_is_not_there_changes_nothing(cx: &mut TestAppContext) {
    two_rows(cx);
    let before = rows(cx);
    assert!(!cx.update(|cx| crate::smart_folders::set_query(9, "ext:png", cx)));
    assert_eq!(rows(cx), before);
}
