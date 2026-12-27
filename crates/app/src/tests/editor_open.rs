//! Ctrl+E: the text the preview shows, opened in the editor over the pane (`editor.rs`).

use super::*;
use gpui::{px, size};

/// The preview pane on, as Settings › "Preview pane" turns it on.
fn preview_pane_on(cx: &mut VisualTestContext) {
    cx.simulate_resize(size(px(1500.), px(800.)));
    cx.update(|_, cx| {
        crate::settings::SettingsStore::global(cx)
            .update(cx, |s, cx| s.update(|st| st.preview_pane = true, cx));
    });
    cx.run_until_parked();
}

/// The editor's text, once one is open.
fn edited_text(view: &Entity<Explorer>, cx: &App) -> Option<String> {
    view.read(cx)
        .editing
        .as_ref()
        .map(|editor| editor.read(cx).text().to_owned())
}

#[gpui::test]
fn ctrl_e_edits_the_text_the_preview_shows(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(r"C:\w", vec![file("ملاحظات.txt", 23)]);
    fs.set_content(
        Path::new(r"C:\w").join("ملاحظات.txt"),
        "السلام عليكم".as_bytes().to_vec(),
    );
    let (view, cx) = setup(cx, fs, Arc::new(FakeShell::default()), r"C:\w");
    wait_until(cx, &view, "load", loaded(r"C:\w"));
    preview_pane_on(cx);
    cx.simulate_keystrokes("down");
    wait_until_app(cx, &view, "the text preview", |v, cx| {
        matches!(
            v.preview.read(cx).shown().map(|preview| &preview.body),
            Some(crate::explorer::PreviewBody::Text { .. })
        )
    });
    cx.simulate_keystrokes("ctrl-e");
    wait_until_app(cx, &view, "the editor", |v, _cx| v.editing.is_some());
    assert_eq!(edited_text(&view, cx), Some("السلام عليكم".to_owned()));
    // The keys are the editor's now: what is typed goes into the text at its caret.
    cx.simulate_input("!");
    cx.run_until_parked();
    assert_eq!(edited_text(&view, cx), Some("!السلام عليكم".to_owned()));
}

/// Esc closes the editor while nothing is unsaved, and the list has the keys again.
#[gpui::test]
fn esc_closes_the_editor(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(r"C:\w", vec![file("ملاحظات.txt", 23)]);
    fs.set_content(
        Path::new(r"C:\w").join("ملاحظات.txt"),
        "السلام عليكم".as_bytes().to_vec(),
    );
    let (view, cx) = setup(cx, fs, Arc::new(FakeShell::default()), r"C:\w");
    wait_until(cx, &view, "load", loaded(r"C:\w"));
    preview_pane_on(cx);
    cx.simulate_keystrokes("down");
    wait_until_app(cx, &view, "the text preview", |v, cx| {
        matches!(
            v.preview.read(cx).shown().map(|preview| &preview.body),
            Some(crate::explorer::PreviewBody::Text { .. })
        )
    });
    cx.simulate_keystrokes("ctrl-e");
    wait_until_app(cx, &view, "the editor", |v, _cx| v.editing.is_some());
    cx.simulate_keystrokes("escape");
    wait_until_app(cx, &view, "the editor closed", |v, _cx| v.editing.is_none());
}
