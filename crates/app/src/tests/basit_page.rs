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
use crate::workspace::OpenSettings;
use std::path::PathBuf;

/// The folder the sentences are read in, and the one the page keeps as its last.
const AT: &str = r"C:\one";

/// Presses the element with `id` on the page, as a click does. The id is `'static`: the page keeps
/// its own selector for as long as it draws.
fn press(cx: &mut VisualTestContext, id: &'static str) {
    press_at(cx, id, false);
}

/// Presses the control at the right end of its row: the run button is laid out against the right
/// edge, and the element the selector names is the row, not the button.
fn press_right(cx: &mut VisualTestContext, id: &'static str) {
    press_at(cx, id, true);
}

/// Presses the selector named `id`. The point is taken from the left (or right) end of what the
/// selector covers rather than its centre: a row stretches the width of the page while the control
/// inside it sits at one end, so the centre of a row is empty space.
fn press_at(cx: &mut VisualTestContext, id: &'static str, right: bool) {
    let bounds = match cx.debug_bounds(id) {
        Some(bounds) => bounds,
        // A missing selector is the one failure that says nothing about what is on the page, so
        // the message carries the whole picture: which of the page's own selectors were found.
        None => {
            let known = [
                "basit-understand",
                "basit-plan",
                "basit-run",
                "basit-confirm",
                "basit-tick-0",
                "basit-tick-1",
                "basit-tick-2",
            ];
            let found: Vec<&str> = known
                .into_iter()
                .filter(|name| cx.debug_bounds(*name).is_some())
                .collect();
            panic!("no \"{id}\" on the page; the page shows {found:?}");
        }
    };
    let x = if right {
        bounds.right() - gpui::px(6.0)
    } else {
        bounds.left() + gpui::px(6.0)
    };
    let point = gpui::point(x, bounds.center().y);
    cx.simulate_click(point, gpui::Modifiers::none());
    cx.run_until_parked();
}

/// Says `sentence` in the box and presses «اقراها».
fn say(cx: &mut VisualTestContext, sentence: &str) {
    let sentence = sentence.to_owned();
    cx.update(|_, cx| {
        BasitStore::global(cx).update(cx, |store, cx| {
            store.remember_folder(PathBuf::from(AT));
            store.ask.update(cx, |input, cx| {
                input.set_text(sentence.clone(), cx);
            });
        });
    });
    cx.run_until_parked();
    press(cx, "basit-understand");
}

/// The plan the page is showing.
fn plan(cx: &mut VisualTestContext) -> atheer_smart_assist::plan::Plan {
    cx.update(|_, cx| {
        BasitStore::global(cx)
            .read(cx)
            .plan
            .clone()
            .expect("the page is showing a plan")
    })
}

/// How many items the shelf holds.
fn held(cx: &mut VisualTestContext) -> usize {
    cx.update(|_, cx| ShelfStore::global(cx).read(cx).shelf().items().len())
}

/// The line the page says after a run.
fn said(cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| BasitStore::global(cx).read(cx).report.clone())
}

/// Whether any text on the page holds `want`.
fn has_text(cx: &mut VisualTestContext, want: &str) -> bool {
    let screen = super::screen::Screen::read(cx);
    screen.nodes().any(|node| node.label().contains(want))
}

/// Puts `paths` on the shelf.
fn hold(cx: &mut VisualTestContext, paths: &[&str]) {
    let paths: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
    cx.update(|_, cx| {
        ShelfStore::global(cx).update(cx, |shelf, cx| {
            shelf.add(paths.into_iter().map(|path| (path, false)), cx);
        });
    });
    cx.run_until_parked();
}

/// Opens بسيط's page in the settings and waits for it to draw.
fn open_the_page(cx: &mut VisualTestContext) {
    cx.dispatch_action(OpenSettings);
    cx.run_until_parked();
}

#[gpui::test]
#[cfg_attr(not(windows), ignore = "written with Windows paths")]
fn an_empty_shelf_says_so_and_shows_no_card(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(AT, vec![file("a.txt", 1)]);
    let shell = Arc::new(FakeShell::default());
    let (view, cx) = setup(cx, fs, Arc::clone(&shell), AT);
    wait_until(cx, &view, "load", loaded(AT));
    open_the_page(cx);

    say(cx, "فضي الرف");

    // Nothing to empty: said in a line, with no card and no button to press.
    assert_eq!(held(cx), 0);
    assert!(
        cx.debug_bounds("basit-run").is_none(),
        "no card for nothing"
    );
    let line = t!("shelf.nothing_held").into_owned();
    assert!(has_text(cx, &line), "the page says the shelf is empty");
}

#[gpui::test]
#[cfg_attr(not(windows), ignore = "written with Windows paths")]
fn a_shelf_of_two_asks_before_it_is_emptied(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(AT, vec![file("a.txt", 1), file("b.txt", 1)]);
    let shell = Arc::new(FakeShell::default());
    let (view, cx) = setup(cx, fs, Arc::clone(&shell), AT);
    wait_until(cx, &view, "load", loaded(AT));
    hold(cx, &[r"C:\one\a.txt", r"C:\one\b.txt"]);
    assert_eq!(held(cx), 2);
    open_the_page(cx);

    say(cx, "فضي الرف");

    // One item on the shelf is a list somebody was working on: the card asks before it is gone.
    assert!(plan(cx).needs_confirmation(), "two items ask");
    assert_eq!(held(cx), 2, "nothing is emptied until the box is ticked");
    press(cx, "basit-confirm");
    press_right(cx, "basit-run");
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
    hold(cx, &[r"C:\one\a.txt", r"C:\one\b.txt", r"C:\one\c.txt"]);
    assert_eq!(held(cx), 3);
    open_the_page(cx);

    say(cx, "فضي الرف");

    assert!(plan(cx).needs_confirmation(), "three items ask");
    press(cx, "basit-confirm");
    press_right(cx, "basit-run");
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
    open_the_page(cx);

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
    press_right(cx, "basit-run");
}

#[gpui::test]
#[cfg_attr(not(windows), ignore = "written with Windows paths")]
fn moving_a_kind_the_folder_has_none_of_asks_in_words(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(AT, vec![file("a.txt", 1), dir("الصور")]);
    let shell = Arc::new(FakeShell::default());
    let (view, cx) = setup(cx, fs, Arc::clone(&shell), AT);
    wait_until(cx, &view, "load", loaded(AT));
    open_the_page(cx);

    say(cx, "انقل كل الصور لفولدر الصور");

    // No plan, and not «مش فاهم» either: the folder holds no pictures, and the page says that.
    let (has_plan, question) = cx.update(|_, cx| {
        let store = BasitStore::global(cx).read(cx);
        (store.plan.is_some(), store.question)
    });
    assert!(!has_plan, "nothing to plan");
    assert_eq!(question, Some(crate::basit_reader::Question::NoFiles));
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
    open_the_page(cx);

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
    open_the_page(cx);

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
    open_the_page(cx);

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

#[gpui::test]
#[cfg_attr(not(windows), ignore = "written with Windows paths")]
fn the_page_says_which_folder_it_reads_against(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(AT, vec![file("a.txt", 1)]);
    let shell = Arc::new(FakeShell::default());
    let (view, cx) = setup(cx, fs, Arc::clone(&shell), AT);
    wait_until(cx, &view, "load", loaded(AT));
    open_the_page(cx);

    // The settings are the open view and have no folder of their own: the page says which one it
    // will read against before anything is typed, not after it answers.
    say(cx, "امسح الصور");

    let line = t!("basit.folder", folder = AT.to_owned()).into_owned();
    assert!(has_text(cx, &line), "the folder is said before the box");
}

#[gpui::test]
#[cfg_attr(not(windows), ignore = "written with Windows paths")]
fn with_no_folder_the_page_says_so_instead_of_blaming_the_words(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(AT, vec![file("a.txt", 1)]);
    let shell = Arc::new(FakeShell::default());
    let (view, cx) = setup(cx, fs, Arc::clone(&shell), AT);
    wait_until(cx, &view, "load", loaded(AT));
    open_the_page(cx);

    // No folder to read against: the page says that rather than calling words it knows ones it
    // does not.
    cx.update(|_, cx| BasitStore::global(cx).update(cx, |store, cx| store.set_no_folder(cx)));
    cx.run_until_parked();

    let said_no_folder = t!("basit.no_folder").into_owned();
    assert!(
        has_text(cx, &said_no_folder),
        "the page blames the folder, not the words"
    );
    let unknown = cx.update(|_, cx| BasitStore::global(cx).read(cx).unknown.is_none());
    assert!(unknown, "the words are not called unknown");
}

#[gpui::test]
#[cfg_attr(not(windows), ignore = "written with Windows paths")]
fn going_back_from_the_card_goes_back(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(r"C:\one", vec![file("a.txt", 1)]);
    fs.insert_dir(r"C:\two", vec![file("b.txt", 1)]);
    let shell = Arc::new(FakeShell::default());
    let (view, cx) = setup(cx, fs, Arc::clone(&shell), r"C:\one");
    wait_until(cx, &view, "load", loaded(r"C:\one"));
    // A second folder, so there is somewhere to go back to.
    view.update(cx, |view, cx| {
        view.navigate(PathBuf::from(r"C:\two"), atheer_core::history::NavKind::New, cx)
    });
    wait_until(cx, &view, "two", loaded(r"C:\two"));
    open_the_page(cx);

    say(cx, "ارجع");

    let plan = plan(cx);
    assert!(
        matches!(
            plan.items[0].action.kind,
            atheer_smart_assist::plan::ActionKind::GoBack
        ),
        "back is its own row"
    );
    press_right(cx, "basit-run");
    let here = cx.update(|_, cx| view.read(cx).current_path().map(|path| path.to_path_buf()));
    assert_eq!(here, Some(PathBuf::from(r"C:\one")), "the pane went back");
}
