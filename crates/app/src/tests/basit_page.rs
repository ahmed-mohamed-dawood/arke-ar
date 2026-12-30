// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! GPUI tests for بسيط's page, pressed the way a person presses it: the sentence goes into the
//! box, «اقراها» is clicked, and then the button on the card is clicked too. Nothing here calls
//! the reader or the batch directly — a test that does that passes while the screen is broken,
//! which is how a crash on «نفذ المختار» reached a build.

use super::*;
use crate::basit::BasitStore;
use crate::shelf::ShelfStore;
use std::path::PathBuf;

/// The folder the sentences are read in, and the one the page keeps as its last.
const AT: &str = r"C:\one";

/// Presses the element with `id` on the page, as a click does. The id is `'static`: the page
/// keeps its own selector for as long as it draws.
fn press(cx: &mut VisualTestContext, id: &'static str) {
    let bounds = cx
        .debug_bounds(id)
        .unwrap_or_else(|| panic!("no \"{id}\" on the page"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
}

/// Says `sentence` in the box and presses «اقراها».
fn say(cx: &mut VisualTestContext, sentence: &str) {
    BasitStore::global(cx).update(cx, |store, cx| {
        store.remember_folder(PathBuf::from(AT));
        store.ask.update(cx, |input, cx| {
            input.set_text(sentence.to_owned(), cx);
        });
    });
    cx.run_until_parked();
    press(cx, "basit-understand");
}

/// The plan the page is showing.
fn plan(cx: &mut VisualTestContext) -> atheer_smart_assist::plan::Plan {
    BasitStore::global(cx)
        .read(cx)
        .plan
        .clone()
        .expect("the page is showing a plan")
}

/// How many items the shelf holds.
fn held(cx: &mut VisualTestContext) -> usize {
    ShelfStore::global(cx).read(cx).shelf().items().len()
}

/// Whether any text on the page holds `want`.
fn has_text(cx: &mut VisualTestContext, want: &str) -> bool {
    let screen = super::screen::Screen::read(cx);
    screen.nodes().any(|node| node.label().contains(want))
}

/// The line the page says when a sentence came back as nothing.
fn said(cx: &mut VisualTestContext) -> Option<String> {
    BasitStore::global(cx).read(cx).report.clone()
}

#[gpui::test]
#[cfg_attr(not(windows), ignore = "written with Windows paths")]
fn an_empty_shelf_says_so_and_shows_no_card(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(AT, vec![file("a.txt", 1)]);
    let shell = Arc::new(FakeShell::default());
    let (view, cx) = setup(cx, fs, Arc::clone(&shell), AT);
    wait_until(cx, &view, "load", loaded(AT));
    cx.dispatch_action(OpenSettings);
    cx.run_until_parked();

    say(cx, "فضي الرف");

    // Nothing to empty: said in a line, with no card and no button to press.
    assert_eq!(held(cx), 0);
    assert!(cx.debug_bounds("basit-run").is_none(), "no card for nothing");
    let line = t!("shelf.nothing_held").into_owned();
    let screen = super::screen::Screen::read(cx);
    assert!(
        screen.with_role("Status").any(|n| n.label() == line),
        "the page says the shelf is empty"
    );
}

#[gpui::test]
#[cfg_attr(not(windows), ignore = "written with Windows paths")]
fn a_shelf_of_two_asks_before_it_is_emptied(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(AT, vec![file("a.txt", 1), file("b.txt", 1)]);
    let shell = Arc::new(FakeShell::default());
    let (view, cx) = setup(cx, fs, Arc::clone(&shell), AT);
    wait_until(cx, &view, "load", loaded(AT));
    ShelfStore::global(cx).update(cx, |shelf, cx| {
        shelf.add(
            [
                (PathBuf::from(r"C:\one\a.txt"), false),
                (PathBuf::from(r"C:\one\b.txt"), false),
            ],
            cx,
        );
    });
    assert_eq!(held(cx), 2);
    cx.dispatch_action(OpenSettings);
    cx.run_until_parked();

    say(cx, "فضي الرف");

    // One item on the shelf is a list somebody was working on: the card asks before it is gone.
    assert!(plan(cx).needs_confirmation(), "two items ask");
    assert_eq!(held(cx), 2, "nothing is emptied until the box is ticked");
    press(cx, "basit-confirm");
    press(cx, "basit-run");
    assert_eq!(held(cx), 0, "the shelf is emptied from the card");
    assert!(said(cx).is_none(), "the page does not report a failure");
}

#[gpui::test]
#[cfg_attr(not(windows), ignore = "written with Windows paths")]
fn a_shelf_of_three_asks_before_it_is_emptied(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(AT, vec![file("a.txt", 1), file("b.txt", 1), file("c.txt", 1)]);
    let shell = Arc::new(FakeShell::default());
    let (view, cx) = setup(cx, fs, Arc::clone(&shell), AT);
    wait_until(cx, &view, "load", loaded(AT));
    ShelfStore::global(cx).update(cx, |shelf, cx| {
        shelf.add(
            [
                (PathBuf::from(r"C:\one\a.txt"), false),
                (PathBuf::from(r"C:\one\b.txt"), false),
                (PathBuf::from(r"C:\one\c.txt"), false),
            ],
            cx,
        );
    });
    assert_eq!(held(cx), 3);
    cx.dispatch_action(OpenSettings);
    cx.run_until_parked();

    say(cx, "فضي الرف");

    assert!(plan(cx).needs_confirmation(), "three items ask");
    press(cx, "basit-confirm");
    press(cx, "basit-run");
    assert_eq!(held(cx), 0);
}

#[gpui::test]
#[cfg_attr(not(windows), ignore = "written with Windows paths")]
fn moving_every_picture_goes_to_the_folder_in_front(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(
        AT,
        vec![
            file("a.jpg", 10),
            file("b.jpg", 10),
            file("c.png", 10),
            file("تقرير.txt", 10),
            dir("الصور"),
        ],
    );
    let shell = Arc::new(FakeShell::default());
    let (view, cx) = setup(cx, fs, Arc::clone(&shell), AT);
    wait_until(cx, &view, "load", loaded(AT));
    cx.dispatch_action(OpenSettings);
    cx.run_until_parked();

    say(cx, "انقل كل الصور لفولدر الصور");

    // Three pictures is every picture: the sentence said «كل», and the folder in front of the
    // person is the one it means, not the Pictures Windows keeps.
    let plan = plan(cx);
    assert_eq!(plan.items.len(), 3, "every picture is a row");
    for item in &plan.items {
        assert_eq!(
            item.action.to.as_deref(),
            Some(std::path::Path::new(r"C:\one\الصور")),
            "the destination is the folder in front, shown in full"
        );
    }
    // The run itself is the explorer's queue: what this test is about is the plan the card shows
    // before it runs, and the destination in it.
    press(cx, "basit-run");
}

#[gpui::test]
#[cfg_attr(not(windows), ignore = "written with Windows paths")]
fn moving_a_kind_the_folder_has_none_of_asks_in_words(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(AT, vec![file("a.txt", 1), dir("الصور")]);
    let shell = Arc::new(FakeShell::default());
    let (view, cx) = setup(cx, fs, Arc::clone(&shell), AT);
    wait_until(cx, &view, "load", loaded(AT));
    cx.dispatch_action(OpenSettings);
    cx.run_until_parked();

    say(cx, "انقل كل الصور لفولدر الصور");

    // No plan, and not «مش فاهم» either: the folder holds no pictures, and the page says that.
    assert!(
        BasitStore::global(cx).read(cx).plan.is_none(),
        "nothing to plan"
    );
    let question = BasitStore::global(cx)
        .read(cx)
        .question
        .expect("the page knows why there is no plan");
    assert_eq!(question, crate::basit_reader::Question::NoFiles);
}

#[gpui::test]
#[cfg_attr(not(windows), ignore = "written with Windows paths")]
fn deleting_every_picture_counts_down_as_rows_are_unticked(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(
        AT,
        vec![
            file("a.jpg", 10),
            file("b.jpg", 10),
            file("c.png", 10),
            file("تقرير.txt", 10),
        ],
    );
    let shell = Arc::new(FakeShell::default());
    let (view, cx) = setup(cx, fs, Arc::clone(&shell), AT);
    wait_until(cx, &view, "load", loaded(AT));
    cx.dispatch_action(OpenSettings);
    cx.run_until_parked();

    say(cx, "امسح الصور كلها");

    // Three pictures, and the card says three before anything goes to the bin.
    assert_eq!(plan(cx).items.len(), 3);
    assert!(
        has_text(cx, &t!("basit.confirm_trash", count = 3).into_owned()),
        "the card counts three"
    );
    // Unticking a row is the number dropping as it happens, not only when the run starts.
    press(cx, "basit-tick-2");
    assert!(
        has_text(cx, &t!("basit.confirm_trash", count = 2).into_owned()),
        "two left after one is unticked"
    );
    press(cx, "basit-tick-1");
    assert!(
        has_text(cx, &t!("basit.confirm_trash", count = 1).into_owned()),
        "one left after another is unticked"
    );
}

#[gpui::test]
#[cfg_attr(not(windows), ignore = "written with Windows paths")]
fn renaming_a_named_file_is_one_row_with_the_new_name(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(AT, vec![file("تقرير.txt", 10), file("b.txt", 10)]);
    let shell = Arc::new(FakeShell::default());
    let (view, cx) = setup(cx, fs, Arc::clone(&shell), AT);
    wait_until(cx, &view, "load", loaded(AT));
    cx.dispatch_action(OpenSettings);
    cx.run_until_parked();

    say(cx, "خلي اسم الملف تقرير 2027");

    let plan = plan(cx);
    assert_eq!(plan.items.len(), 1, "one file is renamed");
    assert!(
        matches!(
            plan.items[0].action.kind,
            atheer_smart_assist::plan::ActionKind::RenameFile
        ),
        "a rename, not a move"
    );
    assert!(
        plan.items[0].action.name.is_some(),
        "the card carries the new name"
    );
}

#[gpui::test]
#[cfg_attr(not(windows), ignore = "written with Windows paths")]
fn moving_the_archive_goes_to_the_archive_folder_in_front(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(
        AT,
        vec![file("backup.zip", 10), file("تقرير.txt", 10), dir("الارشيف")],
    );
    let shell = Arc::new(FakeShell::default());
    let (view, cx) = setup(cx, fs, Arc::clone(&shell), AT);
    wait_until(cx, &view, "load", loaded(AT));
    cx.dispatch_action(OpenSettings);
    cx.run_until_parked();

    say(cx, "انقل الملف المضغوط للارشيف");

    let plan = plan(cx);
    assert_eq!(plan.items.len(), 1, "one archive");
    let to = plan.items[0]
        .action
        .to
        .as_deref()
        .expect("a destination")
        .to_path_buf();
    assert_eq!(
        to.file_name().map(|name| name.to_string_lossy().into_owned()),
        Some("الارشيف".to_owned()),
        "the archive folder in front, not a place Windows keeps"
    );
}
