//! The editor in Arabic: typing through the platform's input path, the caret drawn from the
//! right, the selection, and the letters' clusters, on the RTL layer the rest of the interface
//! uses (#868).

use std::path::PathBuf;

use gpui::{Entity, Modifiers, Pixels, TestAppContext, VisualTestContext, point, px};

use crate::editor::Editor;

/// The line the tests type and measure.
const ARABIC: &str = "السلام عليكم";

/// A window with an editor on a file in `C:\w`, showing `text`.
fn open<'a>(cx: &'a mut TestAppContext, text: &str) -> (Entity<Editor>, &'a mut VisualTestContext) {
    let path = PathBuf::from(r"C:\w\ملاحظات.txt");
    let text = text.to_owned();
    cx.add_window_view(move |window, cx| Editor::new(path, text, window, cx))
}

/// Draws the frames a change needs, so what was typed is on screen (and the input handler
/// registered) before the next step.
fn redraw(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
}

/// Where the caret was drawn last: its x, its line's left edge and its line's width, all from the
/// text area's left edge.
fn caret_place(cx: &mut VisualTestContext, editor: &Entity<Editor>) -> (Pixels, Pixels, Pixels) {
    cx.update(|_, cx| {
        editor
            .read(cx)
            .drawn_caret()
            .expect("the frame drew a caret")
    })
}

/// The width of `text` shaped as one line in a window of its own.
fn line_width(cx: &mut TestAppContext, text: &str) -> Pixels {
    let (editor, cx) = open(cx, text);
    redraw(cx);
    caret_place(cx, &editor).2
}

/// Typing Arabic goes through the platform's text input, as an Arabic keyboard does, and leaves
/// the caret at the end of what was typed: the left edge of an Arabic line.
#[gpui::test]
fn typing_arabic_puts_the_caret_at_the_left_end_of_the_line(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, "");
    redraw(cx);
    cx.simulate_input(ARABIC);
    redraw(cx);
    cx.update(|_, cx| {
        let editor = editor.read(cx);
        assert_eq!(editor.text(), ARABIC);
        assert_eq!(editor.caret(), ARABIC.len());
    });
    let (x, left, width) = caret_place(cx, &editor);
    assert!(
        width > px(10.),
        "the line was shaped, not left empty: {width:?}"
    );
    assert!(
        x - left < px(1.5),
        "the end of an Arabic line is its left edge: caret {x:?}, line {left:?}..{:?}",
        left + width
    );
}

/// Home and End run the other way round in an Arabic line: the start is on the right.
#[gpui::test]
fn the_caret_runs_from_the_right_in_arabic(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, ARABIC);
    redraw(cx);
    cx.simulate_keystrokes("home");
    redraw(cx);
    assert_eq!(cx.update(|_, cx| editor.read(cx).caret()), 0);
    let (x, left, width) = caret_place(cx, &editor);
    assert!(
        x >= left + width - px(1.5),
        "the start of an Arabic line is its right edge: caret {x:?}, line {left:?}..{:?}",
        left + width
    );
    cx.simulate_keystrokes("end");
    redraw(cx);
    assert_eq!(cx.update(|_, cx| editor.read(cx).caret()), ARABIC.len());
    let (x, left, _) = caret_place(cx, &editor);
    assert!(
        x <= left + px(1.5),
        "the end of an Arabic line is its left edge: caret {x:?}, line starts {left:?}"
    );
}

/// A click on the right half of the line lands where the text starts: the caret follows the
/// glyphs, not the order the bytes are in.
#[gpui::test]
fn a_click_on_the_right_puts_the_caret_at_the_start(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, ARABIC);
    redraw(cx);
    let bounds = cx.debug_bounds("editor").expect("the editor was drawn");
    let at = point(bounds.right() - px(4.), bounds.top() + px(4.));
    cx.simulate_click(at, Modifiers::default());
    redraw(cx);
    assert_eq!(
        cx.update(|_, cx| editor.read(cx).caret()),
        0,
        "the right end of an Arabic line is its start"
    );
}

/// Selecting all of an Arabic line draws the selection from the right edge.
#[gpui::test]
fn the_selection_of_arabic_is_drawn_from_the_right(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, ARABIC);
    redraw(cx);
    cx.simulate_keystrokes("ctrl-a");
    redraw(cx);
    cx.update(|_, cx| {
        let editor = editor.read(cx);
        assert_eq!(editor.selected_text(), ARABIC);
    });
    let (_, left, width) = caret_place(cx, &editor);
    let spans = cx.update(|_, cx| editor.read(cx).drawn_selection(0));
    let (start, end) = spans.first().copied().expect("the selection was drawn");
    assert!(
        end >= left + width - px(1.5),
        "the selection starts at the right edge: {start:?}..{end:?}, line {left:?}..{:?}",
        left + width
    );
}

/// A letter and its tashkeel are typed one after the other and deleted together: one Backspace
/// takes the mark with its letter.
#[gpui::test]
fn a_mark_is_typed_and_deleted_with_its_letter(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, "");
    redraw(cx);
    cx.simulate_input("مُحَمَّد");
    redraw(cx);
    cx.update(|_, cx| assert_eq!(editor.read(cx).text(), "مُحَمَّد"));
    cx.simulate_keystrokes("backspace");
    redraw(cx);
    cx.update(|_, cx| assert_eq!(editor.read(cx).text(), "مُحَمَّ"));
    cx.simulate_keystrokes("backspace");
    redraw(cx);
    cx.update(|_, cx| assert_eq!(editor.read(cx).text(), "مُحَ"));
}

/// The lam-alef is one glyph of two letters: the caret between them is drawn inside it.
#[gpui::test]
fn the_caret_inside_a_ligature_sits_between_its_letters(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, "لا");
    redraw(cx);
    cx.simulate_keystrokes("home right");
    redraw(cx);
    assert_eq!(cx.update(|_, cx| editor.read(cx).caret()), 2);
    let (x, left, width) = caret_place(cx, &editor);
    assert!(
        x > left && x < left + width,
        "the caret is inside the lam-alef glyph: {x:?} in {left:?}..{:?}",
        left + width
    );
}

/// Each line runs in its own direction: the Arabic line starts on the right, the path line on
/// the left, in one file.
#[gpui::test]
fn each_line_runs_in_its_own_direction(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, "مرحبا\nC:\\Windows\nالسلام");
    redraw(cx);
    cx.simulate_keystrokes("down down");
    redraw(cx);
    assert_eq!(
        cx.update(|_, cx| editor.read(cx).caret()),
        "مرحبا\nC:\\Windows\n".len()
    );
    let (x, left, width) = caret_place(cx, &editor);
    assert!(
        x >= left + width - px(1.5),
        "the third line is Arabic and starts on the right: caret {x:?}, line {left:?}..{:?}",
        left + width
    );
}

/// Ctrl+S writes what was typed back to the file.
#[gpui::test]
fn ctrl_s_writes_the_file(cx: &mut TestAppContext) {
    let path = std::env::temp_dir().join("arke-editor-save-test.txt");
    std::fs::write(&path, "").expect("a file to edit");
    let (editor, cx) = {
        let path = path.clone();
        cx.add_window_view(move |window, cx| Editor::new(path, "", window, cx))
    };
    redraw(cx);
    cx.simulate_input(ARABIC);
    redraw(cx);
    cx.simulate_keystrokes("ctrl-s");
    redraw(cx);
    assert_eq!(
        std::fs::read_to_string(&path).expect("the file was written"),
        ARABIC
    );
    let _ = std::fs::remove_file(&path);
}

/// The caret of an Arabic line steps left, offset by offset, from the right edge to the left:
/// the whole line, through the space between the words too.
#[gpui::test]
fn the_caret_steps_left_through_an_arabic_line(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, ARABIC);
    redraw(cx);
    cx.simulate_keystrokes("home");
    let mut xs = Vec::new();
    for _ in 0..=ARABIC.chars().count() {
        redraw(cx);
        xs.push(caret_place(cx, &editor).0);
        cx.simulate_keystrokes("right");
    }
    // The spike's numbers, for the report: what the caret is drawn at, offset by offset.
    println!("caret x by offset of {ARABIC}: {xs:?}");
    assert_eq!(xs.len(), ARABIC.chars().count() + 1, "one place per offset");
    assert!(
        xs.windows(2).all(|pair| pair[1] < pair[0]),
        "each offset is drawn further left than the one before it: {xs:?}"
    );
}

/// Arabic letters join where Latin ones would not: three beh take less room than three beh with
/// spaces between them, and lam-alef is one glyph, narrower than the two letters apart.
#[gpui::test]
fn arabic_letters_join(cx: &mut TestAppContext) {
    let joined = line_width(cx, "ببب");
    let apart = line_width(cx, "ب ب ب");
    assert!(
        joined < apart,
        "the letters join and take less room: {joined:?} against {apart:?}"
    );
    let ligature = line_width(cx, "لا");
    let letters = line_width(cx, "ل ا");
    assert!(
        ligature < letters,
        "lam-alef is one glyph: {ligature:?} against {letters:?}"
    );
}

/// Ctrl+F opens the find bar, and what is typed there looks for a word without touching the text
/// under it: the first match is selected, and the line reads as it did.
#[gpui::test]
fn ctrl_f_finds_arabic_without_changing_the_text(cx: &mut TestAppContext) {
    let line = "الذاكرة مورد محدود، والذاكرة مشتركة";
    let (editor, cx) = open(cx, line);
    redraw(cx);
    cx.simulate_keystrokes("ctrl-f");
    redraw(cx);
    cx.simulate_input("الذاكرة");
    redraw(cx);
    assert_eq!(editor.read_with(cx, |editor, _| editor.text().to_owned()), line);
    assert_eq!(
        editor.read_with(cx, |editor, _| editor.selected_text().to_owned()),
        "الذاكرة"
    );
}

/// Ctrl+H replaces every match at once, and the Arabic around them stays whole: the letters either
/// side of a replaced word join as they did before.
#[gpui::test]
fn replace_all_keeps_the_arabic_whole(cx: &mut TestAppContext) {
    let (editor, cx) = open(cx, "الصفحة أربعة كيلوبايت، والصفحة نصفها فارغ");
    redraw(cx);
    cx.simulate_keystrokes("ctrl-h");
    redraw(cx);
    cx.simulate_input("الصفحة");
    redraw(cx);
    cx.simulate_keystrokes("tab");
    cx.simulate_input("الإطار");
    redraw(cx);
    cx.simulate_keystrokes("ctrl-enter");
    redraw(cx);
    assert_eq!(
        editor.read_with(cx, |editor, _| editor.text().to_owned()),
        "الإطار أربعة كيلوبايت، والإطار نصفها فارغ"
    );
}
