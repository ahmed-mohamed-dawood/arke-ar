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

/// The window's accessibility tree, as the debug JSON GPUI keeps of the last frame: the same
/// route `a11y_tree` uses, because a control is found there by what a screen reader reads, not by
/// a selector the page has to remember to set.
fn tree(cx: &mut VisualTestContext) -> serde_json::Value {
    for _ in 0..3 {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
    let json = cx
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("the tree is built once a screen reader is connected");
    serde_json::from_str(&json).unwrap()
}

fn nodes(tree: &serde_json::Value) -> impl Iterator<Item = &serde_json::Value> {
    tree["nodes"].as_object().unwrap().values()
}

fn role(node: &serde_json::Value) -> &str {
    node["aria"]["role"].as_str().unwrap_or_default()
}

fn label(node: &serde_json::Value) -> &str {
    node["aria"]["label"].as_str().unwrap_or_default()
}

fn node_id(node: &serde_json::Value) -> accesskit::NodeId {
    accesskit::NodeId(node["accesskit_id"].as_str().unwrap().parse().unwrap())
}

/// Presses the control a screen reader reads as `name`. A name that is not on the page says what
/// is, so a failing run is a diagnosis and not a guess.
fn press_named(cx: &mut VisualTestContext, name: &str) {
    let tree = tree(cx);
    let node = nodes(&tree)
        .find(|node| label(node) == name)
        .unwrap_or_else(|| {
            let shown: Vec<String> = nodes(&tree)
                .filter(|node| !label(node).trim().is_empty())
                .map(|node| format!("{} {:?}", role(node), label(node)))
                .collect();
            // The run summary keeps the lines that name basit_page, and drops the text after a
            // panic location, so the names are said here as well as in the panic.
            eprintln!("basit_page press: no {name:?}; the page shows {shown:?}");
            panic!("no control named {name:?}; the page shows {shown:?}");
        });
    cx.simulate_a11y_action(node_id(node), gpui::AccessibleAction::Click);
    cx.run_until_parked();
}

/// Presses the checkbox at `ix` in tree order: the rows of the card have no name of their own, and
/// what a row says is the line the plan wrote.
fn press_checkbox(cx: &mut VisualTestContext, ix: usize) {
    let tree = tree(cx);
    let boxes: Vec<_> = nodes(&tree)
        .filter(|node| role(node) == "CheckBox")
        .collect();
    let node = boxes.get(ix).unwrap_or_else(|| {
        panic!(
            "{} checkboxes on the page, wanted #{ix}: {:?}",
            boxes.len(),
            boxes.iter().map(|node| label(node)).collect::<Vec<_>>()
        )
    });
    cx.simulate_a11y_action(node_id(node), gpui::AccessibleAction::Click);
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
    press_named(cx, &t!("basit.understand"));
    // Reading a sentence lists the folder through the host, so the answer lands a beat later: the
    // page is given that beat before a test reads it.
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        cx.run_until_parked();
        let answered = cx.update(|_, cx| {
            let store = BasitStore::global(cx).read(cx);
            store.plan.is_some()
                || store.unknown.is_some()
                || store.question.is_some()
                || store.report.is_some()
                || store.no_folder
        });
        if answered || Instant::now() > deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The plan the page is showing.
fn plan(cx: &mut VisualTestContext) -> atheer_smart_assist::plan::Plan {
    cx.update(|_, cx| {
        let store = BasitStore::global(cx).read(cx);
        let Some(plan) = store.plan.clone() else {
            // The run summary drops the text after a panic location, so the page's own state is
            // said here as well as in the panic.
            eprintln!(
                "basit_page plan: none; unknown={:?} question={:?} report={:?} no_folder={} folder={:?}",
                store.unknown,
                store.question.as_ref().map(|q| format!("{q:?}")),
                store.report,
                store.no_folder,
                store.last_folder,
            );
            panic!("the page is showing a plan");
        };
        plan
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

/// Whether any text on the page holds `want`. A miss says what the page does show, so a failing
/// run is a diagnosis and not a guess.
fn has_text(cx: &mut VisualTestContext, want: &str) -> bool {
    // Read from the accessibility tree, the same route the controls are pressed through: this page
    // is drawn by the window, and what it says is a label there.
    let tree = tree(cx);
    // A line the page writes is a Label whose text is its value, not its name: the same field
    // `a11y_tree` reads for a control's value. A button says what it does in its name, so both
    // are read here.
    let said = |node: &serde_json::Value| -> String {
        let value = node["aria"]["value"].as_str().unwrap_or_default();
        if value.trim().is_empty() {
            label(node).to_owned()
        } else {
            value.to_owned()
        }
    };
    let found = nodes(&tree).any(|node| said(node).contains(want));
    if !found {
        let shown: Vec<String> = nodes(&tree)
            .map(|node| said(node))
            .filter(|label| !label.trim().is_empty())
            .collect();
        eprintln!("basit_page text: no {want:?}; the page says {shown:?}");
    }
    found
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

/// The window with a real Workspace in it, which is what Settings needs: `setup` draws a bare
/// pane, and Settings is a tab of the window, so a page opened in it is never on that screen.
fn window_for<'a>(
    cx: &'a mut TestAppContext,
    fs: Arc<FakeFs>,
    shell: Arc<FakeShell>,
    start: &str,
) -> (Entity<Explorer>, &'a mut VisualTestContext) {
    // What the shell did lands in the fake file system, so the page's own check (that a moved
    // file is really in its new folder and gone from the old one) has a disk to look at.
    apply_to_fake_fs(&fs, &shell);
    let (workspace, cx) = setup_workspace_with(cx, fs, shell, start);
    let view = workspace.update(cx, |workspace, _| workspace.active_view().clone());
    (view, cx)
}

/// Opens بسيط's page in the settings and waits for it to draw.
///
/// A screen reader is connected first: the page is pressed through the accessibility tree, and the
/// tree is only built while one is connected (`a11y_tree::window` does the same before it reads).
/// The window is given a size a settings page fits in, so a control is on screen and not clipped.
fn open_the_page(cx: &mut VisualTestContext) {
    cx.simulate_resize(gpui::size(gpui::px(1200.), gpui::px(900.)));
    cx.simulate_a11y_activation();
    // Settings opens as its own tab of the window, on the page it was last left on; the reader's
    // page is then pressed by the name a screen reader reads for its category (`basit.title`).
    cx.dispatch_action(OpenSettings);
    cx.run_until_parked();
    let tree = tree(cx);
    let title = t!("basit.title");
    let node = nodes(&tree)
        .find(|node| role(node) == "Tab" && label(node) == title.as_ref())
        .unwrap_or_else(|| {
            let shown: Vec<String> = nodes(&tree)
                .filter(|node| role(node) == "Tab")
                .map(|node| label(node).to_owned())
                .collect();
            // The run summary drops the text after a panic location, so the tabs are said here too.
            eprintln!("basit_page open: no category {title:?}; the tabs are {shown:?}");
            panic!("no settings category named {title:?}; the tabs are {shown:?}");
        });
    cx.simulate_a11y_action(node_id(node), gpui::AccessibleAction::Click);
    cx.run_until_parked();
}

#[gpui::test]
#[cfg_attr(not(windows), ignore = "written with Windows paths")]
fn an_empty_shelf_says_so_and_shows_no_card(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(AT, vec![file("a.txt", 1)]);
    let shell = Arc::new(FakeShell::default());
    let (view, cx) = window_for(cx, fs, Arc::clone(&shell), AT);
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
    let (view, cx) = window_for(cx, fs, Arc::clone(&shell), AT);
    wait_until(cx, &view, "load", loaded(AT));
    hold(cx, &[r"C:\one\a.txt", r"C:\one\b.txt"]);
    assert_eq!(held(cx), 2);
    open_the_page(cx);

    say(cx, "فضي الرف");

    // One item on the shelf is a list somebody was working on: the card asks before it is gone.
    assert!(plan(cx).needs_confirmation(), "two items ask");
    assert_eq!(held(cx), 2, "nothing is emptied until the box is ticked");
    press_named(cx, &t!("basit.confirm_box"));
    press_named(cx, &t!("basit.run"));
    assert_eq!(held(cx), 0, "the shelf is emptied from the card");
    assert!(said(cx).is_none(), "the page does not report a failure");
}

#[gpui::test]
#[cfg_attr(not(windows), ignore = "written with Windows paths")]
fn a_shelf_of_three_asks_before_it_is_emptied(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(
        AT,
        vec![file("a.txt", 1), file("b.txt", 1), file("c.txt", 1)],
    );
    let shell = Arc::new(FakeShell::default());
    let (view, cx) = window_for(cx, fs, Arc::clone(&shell), AT);
    wait_until(cx, &view, "load", loaded(AT));
    hold(cx, &[r"C:\one\a.txt", r"C:\one\b.txt", r"C:\one\c.txt"]);
    assert_eq!(held(cx), 3);
    open_the_page(cx);

    say(cx, "فضي الرف");

    assert!(plan(cx).needs_confirmation(), "three items ask");
    press_named(cx, &t!("basit.confirm_box"));
    press_named(cx, &t!("basit.run"));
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
    let (view, cx) = window_for(cx, fs, Arc::clone(&shell), AT);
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
    press_named(cx, &t!("basit.run"));
}

#[gpui::test]
#[cfg_attr(not(windows), ignore = "written with Windows paths")]
fn moving_a_kind_the_folder_has_none_of_asks_in_words(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(AT, vec![file("a.txt", 1), dir("الصور")]);
    let shell = Arc::new(FakeShell::default());
    let (view, cx) = window_for(cx, fs, Arc::clone(&shell), AT);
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
    let (view, cx) = window_for(cx, fs, Arc::clone(&shell), AT);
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
    press_checkbox(cx, 2);
    assert!(
        has_text(cx, &t!("basit.confirm_trash", count = 2).into_owned()),
        "two left after one is unticked"
    );
    press_checkbox(cx, 1);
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
    let (view, cx) = window_for(cx, fs, Arc::clone(&shell), AT);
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
    let (view, cx) = window_for(cx, fs, Arc::clone(&shell), AT);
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
        to.file_name()
            .map(|name| name.to_string_lossy().into_owned()),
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
    let (view, cx) = window_for(cx, fs, Arc::clone(&shell), AT);
    wait_until(cx, &view, "load", loaded(AT));
    open_the_page(cx);

    // The settings are the open view and have no folder of their own: the page says which one it
    // will read against before anything is typed, not after it answers.
    say(cx, "امسح الصور");

    let line = t!("basit.folder", folder = AT.to_owned()).into_owned();
    assert!(has_text(cx, &line), "the folder is said before the box");
}

/// «انسخ الصور لفولدر الصور» with two of the folder's three pictures picked: the kind resolves to
/// three and the screen says two are picked, so the page asks which was meant instead of drawing a
/// card of the whole folder. «المنتقى» then answers it, and the card is the two rows.
#[gpui::test]
#[cfg_attr(not(windows), ignore = "written with Windows paths")]
fn picking_two_of_three_pictures_makes_the_page_ask_which_ones(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(
        AT,
        vec![
            file("a.jpg", 10),
            file("b.jpg", 10),
            file("c.png", 10),
            dir("الصور"),
        ],
    );
    let shell = Arc::new(FakeShell::default());
    let (view, cx) = window_for(cx, fs, Arc::clone(&shell), AT);
    wait_until(cx, &view, "load", loaded(AT));
    open_the_page(cx);

    // The two rows the person marked in the folder, out of its three pictures.
    view.update(cx, |view, cx| {
        view.selection.clear();
        view.selection.select_names(
            ["a.jpg", "b.jpg"]
                .iter()
                .map(|name| Arc::<str>::from(*name)),
        );
        cx.notify();
    });
    cx.run_until_parked();

    say(cx, "انسخ الصور لفولدر الصور");

    assert_eq!(
        said(cx).unwrap_or_default(),
        t!("basit.q_picked_or_all").into_owned(),
        "two rows picked and three pictures in the folder: the page asks which was meant"
    );
    assert!(
        cx.debug_bounds("basit-run").is_none(),
        "no card while the question is waiting"
    );

    say(cx, "المنتقى");

    let rows: Vec<String> = plan(cx)
        .items
        .iter()
        .map(|item| {
            item.action
                .path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default()
        })
        .collect();
    assert_eq!(
        rows,
        vec!["a.jpg".to_owned(), "b.jpg".to_owned()],
        "the two rows picked, not the folder's three pictures"
    );
}

#[gpui::test]
#[cfg_attr(not(windows), ignore = "written with Windows paths")]
fn with_no_folder_the_page_says_so_instead_of_blaming_the_words(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(AT, vec![file("a.txt", 1)]);
    let shell = Arc::new(FakeShell::default());
    let (view, cx) = window_for(cx, fs, Arc::clone(&shell), AT);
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
    let (view, cx) = window_for(cx, fs, Arc::clone(&shell), r"C:\one");
    wait_until(cx, &view, "load", loaded(r"C:\one"));
    // A second folder, so there is somewhere to go back to.
    view.update(cx, |view, cx| {
        view.navigate(
            PathBuf::from(r"C:\two"),
            atheer_core::history::NavKind::New,
            cx,
        )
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
    press_named(cx, &t!("basit.run"));
    // Back is a navigation, not a store update: the row lists the folder on the next tick, the
    // same way a double-click does, so the path is read once it has landed.
    wait_until(cx, &view, "back", loaded(r"C:\one"));
    let here = cx.update(|_, cx| view.read(cx).current_path().map(|path| path.to_path_buf()));
    assert_eq!(here, Some(PathBuf::from(r"C:\one")), "the pane went back");
}

/// A move the sentence left without a destination: the page asks where, keeps the sentence, and
/// the answer finishes it — the files the first sentence named, in the folder the answer gave.
#[gpui::test]
#[cfg_attr(not(windows), ignore = "written with Windows paths")]
fn a_move_with_no_destination_waits_for_the_answer(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(AT, vec![file("a.jpg", 10), file("b.jpg", 10), dir("الصور")]);
    let shell = Arc::new(FakeShell::default());
    let (view, cx) = window_for(cx, fs, Arc::clone(&shell), AT);
    wait_until(cx, &view, "load", loaded(AT));
    open_the_page(cx);

    say(cx, "انقل الصور");
    // Nothing to run yet: the page is waiting for the one thing the sentence left out, and says so
    // with the way out beside it.
    assert!(
        cx.debug_bounds("basit-run").is_none(),
        "no card before the answer"
    );
    let waiting = t!("basit.pending_cancel").into_owned();
    assert!(
        has_text(cx, &waiting),
        "the page says a question is waiting"
    );

    say(cx, "الصور");

    let plan = plan(cx);
    assert_eq!(plan.items.len(), 2, "the pictures the first sentence named");
    for item in &plan.items {
        assert_eq!(
            item.action.to.as_deref(),
            Some(std::path::Path::new(r"C:\one\الصور")),
            "the destination is the folder the answer named"
        );
    }
    // «نفّذ» is not pressed here: the batch goes to the window's background executor, and the
    // test's own executor never runs it to the end, so «تم» would be waited for in vain. What the
    // run does with these rows — the files really land and leave — is proved on a real disk in
    // `basit_reader::slot_tests::an_answer_finishes_the_move_on_a_real_disk`.
}

/// «خلي اسم الملف تقرير 2027»: the new name replaces the old one whole, and the extension stays.
#[gpui::test]
#[cfg_attr(not(windows), ignore = "written with Windows paths")]
fn a_rename_replaces_the_whole_name(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(AT, vec![file("تقرير 2026.txt", 10)]);
    let shell = Arc::new(FakeShell::default());
    let (view, cx) = window_for(cx, fs, Arc::clone(&shell), AT);
    wait_until(cx, &view, "load", loaded(AT));
    open_the_page(cx);

    say(cx, "خلي اسم الملف تقرير 2027");

    let plan = plan(cx);
    eprintln!(
        "basit_page rename: items={} path={:?} name={:?}",
        plan.items.len(),
        plan.items.first().map(|item| &item.action.path),
        plan.items
            .first()
            .and_then(|item| item.action.name.as_deref())
    );
    assert_eq!(plan.items.len(), 1);
    assert_eq!(
        plan.items[0].action.name.as_deref(),
        Some("تقرير 2027.txt"),
        "the whole stem is replaced, and .txt stays"
    );
    // The run is proved on a real disk in `slot_tests::a_rename_replaces_the_whole_name_on_a_real
    // _disk`: the test's executor never finishes the batch, so the page's line is not read here.
}

/// «غير اسم الملف اللي اسمه تقرير 2026 إلى تقرير 2027»: the file is named in the sentence and the
/// name after «إلى» is the whole new name.
#[gpui::test]
#[cfg_attr(not(windows), ignore = "written with Windows paths")]
fn a_rename_names_the_file_and_the_name(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(AT, vec![file("تقرير 2026.txt", 10), file("صور.txt", 10)]);
    let shell = Arc::new(FakeShell::default());
    let (view, cx) = window_for(cx, fs, Arc::clone(&shell), AT);
    wait_until(cx, &view, "load", loaded(AT));
    open_the_page(cx);

    say(cx, "غير اسم الملف اللي اسمه تقرير 2026 إلى تقرير 2027");

    let plan = plan(cx);
    assert_eq!(plan.items.len(), 1, "the one file the sentence named");
    eprintln!(
        "basit_page rename: path={:?} name={:?}",
        plan.items[0].action.path, plan.items[0].action.name
    );
    assert_eq!(
        plan.items[0].action.path.as_os_str(),
        std::ffi::OsStr::new(r"C:\one\تقرير 2026.txt")
    );
    assert_eq!(plan.items[0].action.name.as_deref(), Some("تقرير 2027.txt"));
}

/// «إلغاء» drops the question that is waiting, and says so: a person who answers nothing is not
/// left with a page that keeps asking.
#[gpui::test]
#[cfg_attr(not(windows), ignore = "written with Windows paths")]
fn cancelling_a_waiting_question_drops_it(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(AT, vec![file("a.jpg", 10), dir("الصور")]);
    let shell = Arc::new(FakeShell::default());
    let (view, cx) = window_for(cx, fs, Arc::clone(&shell), AT);
    wait_until(cx, &view, "load", loaded(AT));
    open_the_page(cx);

    say(cx, "انقل الصور");
    say(cx, "كنسل");

    let line = said(cx).unwrap_or_default();
    let cancelled = t!("basit.pending_cancelled").into_owned();
    assert_eq!(line, cancelled, "the page says the question was cancelled");
    assert!(
        cx.debug_bounds("basit-run").is_none(),
        "no card after the question is dropped"
    );
}
