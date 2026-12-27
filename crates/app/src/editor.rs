//! The editor: a text file's text edited in place (txt, Markdown, code), Arabic included.
//!
//! GPUI has no direction of its own (#868): a line is shaped by the platform's text system, which
//! lays a right-to-left paragraph out from its right, and the direction of each line is read back
//! from its text ([`gpui::paragraph_direction`]). The caret and the selection are placed from the
//! glyphs the line was drawn with ([`arke_ui::text_input::caret_x`],
//! [`arke_ui::text_input::offset_for_x`], [`arke_ui::text_input::selected_spans`]), so in Arabic
//! the caret starts at the right edge of the line and moves left as the offset grows, a click puts
//! it between the two letters under the pointer, and a selection that crosses a left-to-right run
//! (a path, a number) is drawn as more than one span.
//!
//! The text is edited by grapheme cluster: a letter and the tashkeel that shapes it are one step
//! of the caret and one press of Backspace, as they are in any editor.

use std::cell::RefCell;
use std::ops::Range;
use std::path::PathBuf;

use arke_ui::text_input::{CaretSide, caret_x, offset_for_x, selected_spans};
use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, ElementInputHandler, Entity,
    EntityInputHandler, FocusHandle, Focusable, Font, Hsla, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollEvent, SharedString,
    ShapedLine,
    TextAlign, TextRun, UTF16Selection, Window, canvas, div, fill, point, prelude::*, size,
};
use unicode_segmentation::UnicodeSegmentation as _;

use crate::theme;

/// The text of an open file, and where the caret and the selection are in it: byte offsets, every
/// one of them on a character's boundary.
pub(crate) struct TextBuffer {
    text: String,
    /// Where typing goes.
    caret: usize,
    /// Where the selection started; the same as the caret when nothing is selected.
    anchor: usize,
    /// The start of each line, the first at 0.
    starts: Vec<usize>,
    /// Changed since the file was read or written.
    dirty: bool,
    /// The text before each step of editing, and the steps taken back that Redo puts again.
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// The run of edits being made: typing on, or erasing on, is one step.
    step: Option<Step>,
}

/// The text and the caret as they were before a step of editing.
struct Snapshot {
    text: String,
    caret: usize,
    anchor: usize,
}

/// What a run of edits is: typing joins one step, erasing another, and anything else (a paste, a
/// line break) is a step of its own.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Typing,
    Erasing,
}

/// Longest text kept a history of: past this, Undo is off (a snapshot is a copy of the text).
const UNDO_MAX_BYTES: usize = 1 << 20;
/// Most steps kept: the oldest go first.
const UNDO_MAX_STEPS: usize = 200;

impl TextBuffer {
    pub(crate) fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        Self {
            starts: line_starts(&text),
            text,
            caret: 0,
            anchor: 0,
            dirty: false,
            undo: Vec::new(),
            redo: Vec::new(),
            step: None,
        }
    }

    /// The text as it was before this edit, unless it joins the step before it. `None`: a step of
    /// its own.
    fn remember(&mut self, step: Option<Step>) {
        if self.text.len() > UNDO_MAX_BYTES {
            return;
        }
        if step.is_some() && self.step == step {
            return;
        }
        self.undo.push(Snapshot {
            text: self.text.clone(),
            caret: self.caret,
            anchor: self.anchor,
        });
        if self.undo.len() > UNDO_MAX_STEPS {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.step = Some(step);
    }

    /// Takes the last step back; `false` when there is none.
    pub(crate) fn undo(&mut self) -> bool {
        let Some(previous) = self.undo.pop() else {
            return false;
        };
        let now = Snapshot {
            text: std::mem::replace(&mut self.text, previous.text),
            caret: self.caret,
            anchor: self.anchor,
        };
        self.redo.push(now);
        self.starts = line_starts(&self.text);
        self.caret = previous.caret.min(self.text.len());
        self.anchor = previous.anchor.min(self.text.len());
        self.step = None;
        self.dirty = true;
        true
    }

    /// Puts back the last step taken back; `false` when there is none.
    pub(crate) fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        let now = Snapshot {
            text: std::mem::replace(&mut self.text, next.text),
            caret: self.caret,
            anchor: self.anchor,
        };
        self.undo.push(now);
        self.starts = line_starts(&self.text);
        self.caret = next.caret.min(self.text.len());
        self.anchor = next.anchor.min(self.text.len());
        self.step = None;
        self.dirty = true;
        true
    }

    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    pub(crate) const fn caret(&self) -> usize {
        self.caret
    }

    pub(crate) const fn anchor(&self) -> usize {
        self.anchor
    }

    /// The selected bytes (empty: the caret).
    pub(crate) fn selection(&self) -> Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }

    pub(crate) fn selected_text(&self) -> &str {
        &self.text[self.selection()]
    }

    pub(crate) const fn dirty(&self) -> bool {
        self.dirty
    }

    pub(crate) fn mark_saved(&mut self) {
        self.dirty = false;
    }

    pub(crate) fn line_count(&self) -> usize {
        self.starts.len()
    }

    /// The byte the line starts at (`text.len()` past the last one).
    pub(crate) fn line_start(&self, line: usize) -> usize {
        self.starts.get(line).copied().unwrap_or(self.text.len())
    }

    /// The line `offset` is on.
    pub(crate) fn line_of(&self, offset: usize) -> usize {
        self.starts
            .partition_point(|&start| start <= offset)
            .saturating_sub(1)
    }

    /// `line`'s text, its line break left out.
    pub(crate) fn line_text(&self, line: usize) -> &str {
        &self.text[self.line_start(line)..self.line_end(line)]
    }

    /// The byte the line's text ends at, before its line break.
    pub(crate) fn line_end(&self, line: usize) -> usize {
        let start = self.line_start(line);
        let mut end = self.line_start(line + 1).min(self.text.len());
        if end > start && self.text.as_bytes()[end - 1] == b'\n' {
            end -= 1;
        }
        if end > start && self.text.as_bytes()[end - 1] == b'\r' {
            end -= 1;
        }
        end
    }

    /// Replaces `range` with `text` and puts the caret after it.
    pub(crate) fn replace(&mut self, range: Range<usize>, text: &str) {
        // One step of the history: a run of typing, a run of erasing, or a step of its own (a
        // paste, a word deleted at once).
        let step = if text.is_empty() {
            Some(Step::Erasing)
        } else if text.chars().count() > 1 {
            None
        } else {
            Some(Step::Typing)
        };
        self.remember(step);
        self.replace_now(range, text);
    }

    /// [`TextBuffer::replace`] without a step of its own: what every edit ends up doing.
    fn replace_now(&mut self, range: Range<usize>, text: &str) {
        let start = floor_boundary(&self.text, range.start.min(self.text.len()));
        let end = floor_boundary(&self.text, range.end.min(self.text.len())).max(start);
        self.text.replace_range(start..end, text);
        self.starts = line_starts(&self.text);
        self.caret = start + text.len();
        self.anchor = self.caret;
        self.dirty = true;
    }

    /// Types `text` over the selection.
    pub(crate) fn insert(&mut self, text: &str) {
        self.replace(self.selection(), text);
    }

    pub(crate) fn backspace(&mut self) {
        let selection = self.selection();
        if !selection.is_empty() {
            self.replace(selection, "");
            return;
        }
        let before = previous_grapheme(&self.text, self.caret);
        self.replace(before..self.caret, "");
    }

    pub(crate) fn delete_forward(&mut self) {
        let selection = self.selection();
        if !selection.is_empty() {
            self.replace(selection, "");
            return;
        }
        let after = next_grapheme(&self.text, self.caret);
        self.replace(self.caret..after, "");
    }

    /// Deletes the word before the caret (Ctrl+Backspace).
    pub(crate) fn delete_word(&mut self) {
        let selection = self.selection();
        if !selection.is_empty() {
            self.replace(selection, "");
            return;
        }
        let before = arke_ui::text_input::previous_word(&self.text, self.caret);
        self.replace(before..self.caret, "");
    }

    /// Puts the caret at `offset`; `extend` keeps the other end of the selection where it was.
    pub(crate) fn set_caret(&mut self, offset: usize, extend: bool) {
        let offset = floor_boundary(&self.text, offset.min(self.text.len()));
        self.caret = offset;
        if !extend {
            self.anchor = offset;
        }
        // Moving the caret ends the run: what is typed next is a step of its own.
        self.step = None;
    }

    /// The start and the end of the whole text (Ctrl+Home and Ctrl+End).
    pub(crate) fn home_all(&mut self, extend: bool) {
        self.set_caret(0, extend);
    }

    pub(crate) fn end_all(&mut self, extend: bool) {
        self.set_caret(self.text.len(), extend);
    }

    pub(crate) fn select_all(&mut self) {
        self.anchor = 0;
        self.caret = self.text.len();
    }

    pub(crate) fn left(&mut self, extend: bool) {
        let selection = self.selection();
        if !extend && !selection.is_empty() {
            self.set_caret(selection.start, false);
            return;
        }
        let before = previous_grapheme(&self.text, self.caret);
        self.set_caret(before, extend);
    }

    pub(crate) fn right(&mut self, extend: bool) {
        let selection = self.selection();
        if !extend && !selection.is_empty() {
            self.set_caret(selection.end, false);
            return;
        }
        let after = next_grapheme(&self.text, self.caret);
        self.set_caret(after, extend);
    }

    pub(crate) fn word_left(&mut self, extend: bool) {
        let before = arke_ui::text_input::previous_word(&self.text, self.caret);
        self.set_caret(before, extend);
    }

    pub(crate) fn word_right(&mut self, extend: bool) {
        let after = arke_ui::text_input::next_word(&self.text, self.caret);
        self.set_caret(after, extend);
    }

    pub(crate) fn up(&mut self, extend: bool) {
        self.move_line(-1, extend);
    }

    pub(crate) fn down(&mut self, extend: bool) {
        self.move_line(1, extend);
    }

    /// Up or down one line, keeping the place in the line by characters.
    fn move_line(&mut self, delta: isize, extend: bool) {
        let line = self.line_of(self.caret);
        let column = self.text[self.line_start(line)..self.caret].chars().count();
        let target = if delta < 0 {
            line.saturating_sub(delta.unsigned_abs())
        } else {
            (line + delta.unsigned_abs()).min(self.line_count().saturating_sub(1))
        };
        let start = self.line_start(target);
        let text = self.line_text(target);
        self.set_caret(start + byte_at_char(text, column), extend);
    }

    pub(crate) fn home(&mut self, extend: bool) {
        let line = self.line_of(self.caret);
        self.set_caret(self.line_start(line), extend);
    }

    pub(crate) fn end(&mut self, extend: bool) {
        let line = self.line_of(self.caret);
        self.set_caret(self.line_end(line), extend);
    }
}

/// The start of every line of `text`, the first at 0.
fn line_starts(text: &str) -> Vec<usize> {
    let mut starts = vec![0];
    for (at, byte) in text.bytes().enumerate() {
        if byte == b'\n' {
            starts.push(at + 1);
        }
    }
    starts
}

/// The start of the grapheme cluster before `offset`: a letter and its tashkeel are one step.
fn previous_grapheme(text: &str, offset: usize) -> usize {
    let offset = offset.min(text.len());
    text[..offset]
        .grapheme_indices(true)
        .next_back()
        .map_or(0, |(at, _)| at)
}

/// The end of the grapheme cluster at `offset`.
fn next_grapheme(text: &str, offset: usize) -> usize {
    let offset = offset.min(text.len());
    text[offset..]
        .graphemes(true)
        .next()
        .map_or(offset, |grapheme| offset + grapheme.len())
}

/// The byte of the character `count` characters into `text` (the end of it, past that).
fn byte_at_char(text: &str, count: usize) -> usize {
    text.char_indices()
        .nth(count)
        .map_or(text.len(), |(at, _)| at)
}

/// `offset` moved back to the character boundary before it, when it is inside a character.
fn floor_boundary(text: &str, offset: usize) -> usize {
    let mut offset = offset.min(text.len());
    while offset > 0 && !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

/// How many lines a scroll of `delta` covers, at least one.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a scroll covers a few whole lines, and a line is many pixels"
)]
fn lines_of(delta: Pixels, line_height: Pixels) -> usize {
    let lines = (delta / line_height).round();
    if lines < 1. { 1 } else { lines as usize }
}

/// Where the caret at `offset` of `line`'s text is drawn, from the line's left edge.
pub(crate) fn caret_place(line: &ShapedLine, offset: usize) -> Pixels {
    caret_x(line, offset, CaretSide::AfterPrevious)
}

/// An open file being edited: its text, the caret, the selection and the keys.
pub(crate) struct Editor {
    focus: FocusHandle,
    buffer: TextBuffer,
    path: PathBuf,
    /// The first line drawn: the scroll position, in lines.
    first: usize,
    /// A selection being dragged out with the mouse.
    dragging: bool,
    /// The frame drawn last, for clicks and for the input method's caret.
    drawn: RefCell<Option<Drawn>>,
    /// An input method's composition, still being written.
    marked: Option<Range<usize>>,
}

/// What the last frame drew.
struct Drawn {
    bounds: Bounds<Pixels>,
    line_height: Pixels,
    lines: Vec<DrawnLine>,
    /// Where the caret was drawn, when the view had the keys.
    caret: Option<Point<Pixels>>,
}

/// One line as drawn.
struct DrawnLine {
    /// The line's bytes in the buffer, its line break left out.
    range: Range<usize>,
    /// Where the line's own left edge is: right to left, the line starts on the right.
    left: Pixels,
    /// The line's top, from the text area's top.
    top: Pixels,
    shaped: ShapedLine,
}

impl Editor {
    /// An editor on the file at `path`, showing `text` (what was read from it).
    pub(crate) fn new(
        path: PathBuf,
        text: impl Into<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            focus,
            buffer: TextBuffer::new(text),
            path,
            first: 0,
            dragging: false,
            drawn: RefCell::new(None),
            marked: None,
        }
    }

    /// Whether the text changed since it was read or written.
    pub(crate) fn dirty(&self) -> bool {
        self.buffer.dirty()
    }

    /// The file's name, as the pane's header names it.
    pub(crate) fn file_name(&self) -> String {
        self.path.file_name().map_or_else(
            || self.path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        )
    }

    /// Writes the text back to the file.
    pub(crate) fn save(&mut self, cx: &mut Context<Self>) -> std::io::Result<()> {
        if !self.buffer.dirty() {
            return Ok(());
        }
        std::fs::write(&self.path, self.buffer.text())?;
        self.buffer.mark_saved();
        cx.notify();
        Ok(())
    }

    /// Keeps the caret's line on screen, scrolling by whole lines.
    fn follow_caret(&mut self) {
        let line = self.buffer.line_of(self.buffer.caret());
        let rows = {
            let drawn = self.drawn.borrow();
            (*drawn).as_ref().map_or(0, |drawn| drawn.lines.len())
        };
        if line < self.first {
            self.first = line;
        } else if rows > 0 && line >= self.first + rows {
            self.first = line + 1 - rows;
        }
    }

    /// The buffer offset the pointer at `position` is over.
    fn offset_at(&self, position: Point<Pixels>) -> usize {
        let drawn = self.drawn.borrow();
        let Some(drawn) = (*drawn).as_ref() else {
            return self.buffer.caret();
        };
        let Some(row) = drawn.row_at(position.y - drawn.bounds.top()) else {
            return self.buffer.text().len();
        };
        let Some(line) = drawn.lines.get(row) else {
            return self.buffer.text().len();
        };
        let x = position.x - drawn.bounds.left() - line.left;
        let (offset, _side) = offset_for_x(&line.shaped, x);
        (line.range.start + offset).min(line.range.end)
    }

    /// Where the caret at `offset` is drawn, in the frame drawn last.
    fn caret_bounds(&self, offset: usize) -> Option<Bounds<Pixels>> {
        let drawn = self.drawn.borrow();
        let drawn = (*drawn).as_ref()?;
        let line = drawn
            .lines
            .iter()
            .rev()
            .find(|line| offset >= line.range.start)?;
        let x = drawn.bounds.left()
            + line.left
            + caret_place(&line.shaped, offset - line.range.start);
        Some(Bounds::new(
            point(x, drawn.bounds.top() + line.top),
            size(theme::scaled_px(1.5), drawn.line_height),
        ))
    }

    /// The byte offset for `units` UTF-16 code units into the text: what the platform counts in.
    fn byte_at_utf16(&self, units: usize) -> usize {
        let text = self.buffer.text();
        let mut counted = 0;
        for (at, ch) in text.char_indices() {
            if counted >= units {
                return at;
            }
            counted += ch.len_utf16();
        }
        text.len()
    }

    /// `range` as UTF-16 code units.
    fn utf16_range(&self, range: &Range<usize>) -> Range<usize> {
        let text = self.buffer.text();
        let start = text[..range.start.min(text.len())].encode_utf16().count();
        let end = text[..range.end.min(text.len())].encode_utf16().count();
        start..end
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let shift = keystroke.modifiers.shift;
        let command = keystroke.modifiers.control || keystroke.modifiers.platform;
        let word = command || keystroke.modifiers.alt;
        let handled = match keystroke.key.as_str() {
            "left" if word => {
                self.buffer.word_left(shift);
                true
            }
            "left" => {
                self.buffer.left(shift);
                true
            }
            "right" if word => {
                self.buffer.word_right(shift);
                true
            }
            "right" => {
                self.buffer.right(shift);
                true
            }
            "up" => {
                self.buffer.up(shift);
                true
            }
            "down" => {
                self.buffer.down(shift);
                true
            }
            "home" if command => {
                self.buffer.home_all(shift);
                true
            }
            "home" => {
                self.buffer.home(shift);
                true
            }
            "end" if command => {
                self.buffer.end_all(shift);
                true
            }
            "end" => {
                self.buffer.end(shift);
                true
            }
            "pageup" => {
                self.page(-1, shift);
                true
            }
            "pagedown" => {
                self.page(1, shift);
                true
            }
            "z" if command => {
                if shift {
                    self.buffer.redo();
                } else {
                    self.buffer.undo();
                }
                true
            }
            "y" if command => {
                self.buffer.redo();
                true
            }
            "backspace" if word => {
                self.buffer.delete_word();
                true
            }
            "backspace" => {
                self.buffer.backspace();
                true
            }
            "delete" => {
                self.buffer.delete_forward();
                true
            }
            "enter" => {
                self.buffer.insert("\n");
                true
            }
            "a" if command => {
                self.buffer.select_all();
                true
            }
            "c" if command => {
                self.copy(cx);
                true
            }
            "x" if command => {
                self.copy(cx);
                self.buffer.insert("");
                true
            }
            "v" if command => {
                self.paste(cx);
                true
            }
            "s" if command => {
                if let Err(err) = self.save(cx) {
                    log::warn!("saving {} failed: {err}", self.path.display());
                }
                true
            }
            _ => false,
        };
        if handled {
            self.follow_caret();
            cx.notify();
            cx.stop_propagation();
        }
    }

    /// A screenful of lines up or down (PageUp, PageDown).
    fn page(&mut self, direction: isize, extend: bool) {
        let rows = {
            let drawn = self.drawn.borrow();
            (*drawn).as_ref().map_or(1, |drawn| drawn.lines.len().max(1))
        };
        for _ in 0..rows {
            if direction < 0 {
                self.buffer.up(extend);
            } else {
                self.buffer.down(extend);
            }
        }
    }

    /// The wheel: the text scrolls by whole lines, the caret stays where it is.
    fn on_scroll_wheel(
        &mut self,
        event: &ScrollEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (line_height, rows) = {
            let drawn = self.drawn.borrow();
            match (*drawn).as_ref() {
                Some(drawn) => (drawn.line_height, drawn.lines.len().max(1)),
                None => (Pixels::ZERO, 1),
            }
        };
        if line_height <= Pixels::ZERO {
            return;
        }
        let delta = event.delta.pixel_delta(line_height).y;
        if delta == Pixels::ZERO {
            return;
        }
        let max_first = self.buffer.line_count().saturating_sub(rows);
        if delta > Pixels::ZERO {
            self.first = self.first.saturating_sub(lines_of(delta, line_height));
        } else {
            self.first = self
                .first
                .saturating_add(lines_of(-delta, line_height))
                .min(max_first);
        }
        cx.notify();
    }

    /// The selection to the clipboard.
    fn copy(&mut self, cx: &mut Context<Self>) {
        let selected = self.buffer.selected_text();
        if !selected.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(selected.to_owned()));
        }
    }

    /// The clipboard over the selection, its line breaks as the file keeps them.
    fn paste(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.buffer.insert(&text.replace("\r\n", "\n"));
        }
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        let at = self.offset_at(event.position);
        self.buffer.set_caret(at, event.modifiers.shift);
        self.dragging = true;
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.dragging {
            return;
        }
        let at = self.offset_at(event.position);
        self.buffer.set_caret(at, true);
        cx.notify();
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _window: &mut Window, _cx: &mut Context<Self>) {
        self.dragging = false;
    }

    /// The lines of `text` from `first` down that fit in `bounds`, each shaped with `font` and
    /// laid where its direction puts it.
    fn shape_lines(
        text: &str,
        first: usize,
        bounds: Bounds<Pixels>,
        font: Font,
        font_size: Pixels,
        color: Hsla,
        line_height: Pixels,
        window: &mut Window,
    ) -> Vec<DrawnLine> {
        let mut lines: Vec<DrawnLine> = Vec::new();
        let mut top = Pixels::ZERO;
        let mut offset = 0;
        for (ix, raw) in text.split_inclusive('\n').enumerate() {
            let start = offset;
            offset += raw.len();
            if ix < first {
                continue;
            }
            if top >= bounds.size.height {
                break;
            }
            let end = start + raw.trim_end_matches('\n').trim_end_matches('\r').len();
            let line_text = &text[start..end];
            let run = TextRun {
                len: line_text.len(),
                font: font.clone(),
                color,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let shaped = window.text_system().shape_line(
                SharedString::from(line_text.to_owned()),
                font_size,
                &[run],
                None,
            );
            // The line runs where its first strong character does: Arabic from the right, a path
            // or a number from the left.
            let left = if gpui::paragraph_direction(line_text).is_rtl() {
                (bounds.size.width - shaped.width()).max(Pixels::ZERO)
            } else {
                Pixels::ZERO
            };
            lines.push(DrawnLine {
                range: start..end,
                left,
                top,
                shaped,
            });
            top += line_height;
        }
        if lines.is_empty() {
            let run = TextRun {
                len: 0,
                font,
                color,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let shaped =
                window
                    .text_system()
                    .shape_line(SharedString::default(), font_size, &[run], None);
            lines.push(DrawnLine {
                range: 0..0,
                left: Pixels::ZERO,
                top: Pixels::ZERO,
                shaped,
            });
        }
        lines
    }

    /// Paints the lines, the selection and the caret; the caret's place, when it was drawn.
    fn draw(
        lines: &[DrawnLine],
        selection: Range<usize>,
        caret: usize,
        bounds: Bounds<Pixels>,
        line_height: Pixels,
        focused: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Point<Pixels>> {
        let mut drawn_caret = None;
        window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
            for line in lines {
                let origin = point(bounds.left() + line.left, bounds.top() + line.top);
                if let Err(err) =
                    line.shaped
                        .paint(origin, line_height, TextAlign::Left, None, window, cx)
                {
                    log::warn!("text paint failed: {err}");
                }
                // The part of the selection on this line, in the spans the glyphs put it in.
                let from = selection.start.max(line.range.start);
                let to = selection.end.min(line.range.end);
                if from >= to {
                    continue;
                }
                let local = (from - line.range.start)..(to - line.range.start);
                let (first, rest) = selected_spans(&line.shaped, local);
                for span in first.into_iter().chain(rest) {
                    window.paint_quad(fill(
                        Bounds::from_corners(
                            point(origin.x + span.start, origin.y),
                            point(origin.x + span.end, origin.y + line_height),
                        ),
                        theme::text_selection(),
                    ));
                }
            }
            if !focused {
                return;
            }
            let Some(line) = lines.iter().rev().find(|line| caret >= line.range.start) else {
                return;
            };
            let x = bounds.left() + line.left + caret_place(&line.shaped, caret - line.range.start);
            let y = bounds.top() + line.top;
            window.paint_quad(fill(
                Bounds::new(point(x, y), size(theme::scaled_px(1.5), line_height)),
                theme::signal(),
            ));
            drawn_caret = Some(point(x, y));
        });
        drawn_caret
    }

    /// Draws the frame, and records where everything went for the clicks and the input method.
    fn paint(entity: &Entity<Self>, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let (focus, text, caret, selection, first) = {
            let editor = entity.read(cx);
            (
                editor.focus.clone(),
                editor.buffer.text().to_owned(),
                editor.buffer.caret(),
                editor.buffer.selection(),
                editor.first,
            )
        };
        // Typing, the input method and the clipboard come here while this view has the keys.
        window.handle_input(&focus, ElementInputHandler::new(bounds, entity.clone()), cx);

        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let color = style.color;
        let font = Font {
            family: theme::mono_font(),
            ..style.font()
        };
        let line_height = window.line_height();
        let lines = Self::shape_lines(
            &text,
            first,
            bounds,
            font,
            font_size,
            color,
            line_height,
            window,
        );
        let focused = focus.is_focused(window);
        let drawn_caret = Self::draw(
            &lines,
            selection,
            caret,
            bounds,
            line_height,
            focused,
            window,
            cx,
        );
        entity.update(cx, |editor, _cx| {
            *editor.drawn.borrow_mut() = Some(Drawn {
                bounds,
                line_height,
                lines,
                caret: drawn_caret,
            });
        });
    }
}

impl Drawn {
    /// The row at `y` from the text area's top, or `None` below the last one drawn.
    fn row_at(&self, y: Pixels) -> Option<usize> {
        self.lines
            .iter()
            .position(|line| y < line.top + self.line_height)
            .or_else(|| self.lines.len().checked_sub(1))
    }
}

impl Focusable for Editor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl EntityInputHandler for Editor {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.byte_at_utf16(range_utf16.start)..self.byte_at_utf16(range_utf16.end);
        *adjusted_range = Some(self.utf16_range(&range));
        Some(self.buffer.text()[range].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.utf16_range(&self.buffer.selection()),
            reversed: self.buffer.caret() < self.buffer.anchor(),
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked.as_ref().map(|range| self.utf16_range(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .map(|range| self.byte_at_utf16(range.start)..self.byte_at_utf16(range.end))
            .or_else(|| self.marked.clone())
            .unwrap_or_else(|| self.buffer.selection());
        // What the platform types carries the line breaks the clipboard had: the file keeps its
        // own, `\n`.
        let new_text = new_text.replace("\r\n", "\n");
        self.buffer.replace(range, &new_text);
        self.marked = None;
        self.follow_caret();
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _new_selected_range: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .map(|range| self.byte_at_utf16(range.start)..self.byte_at_utf16(range.end))
            .or_else(|| self.marked.clone())
            .unwrap_or_else(|| self.buffer.selection());
        let start = range.start;
        self.buffer.replace(range, new_text);
        self.marked = Some(start..start + new_text.len());
        self.follow_caret();
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        _element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        self.caret_bounds(self.byte_at_utf16(range_utf16.start))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let offset = self.offset_at(point);
        Some(self.utf16_range(&(offset..offset)).start)
    }
}

impl Render for Editor {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.entity();
        div()
            .id("editor")
            .debug_selector(|| "editor".to_owned())
            .size_full()
            .bg(theme::paper())
            .cursor(CursorStyle::IBeam)
            .track_focus(&self.focus)
            // Captured before the pane's own keys: the editor owns Ctrl+C, Ctrl+V, Delete
            // and the rest while it has the keyboard (`edit_text.rs` opens it).
            .capture_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_scroll_wheel(cx.listener(Self::on_scroll_wheel))
            .child(
                canvas(
                    |bounds, _window, _cx| bounds,
                    move |bounds, _, window, cx| Self::paint(&entity, bounds, window, cx),
                )
                .size_full(),
            )
    }
}

#[cfg(test)]
impl Editor {
    pub(crate) fn text(&self) -> &str {
        self.buffer.text()
    }

    pub(crate) fn caret(&self) -> usize {
        self.buffer.caret()
    }

    pub(crate) fn selected_text(&self) -> &str {
        self.buffer.selected_text()
    }

    /// Where the caret was drawn in the frame drawn last: its x, its line's left edge and the
    /// line's width, all from the text area's left edge.
    pub(crate) fn drawn_caret(&self) -> Option<(Pixels, Pixels, Pixels)> {
        let drawn = self.drawn.borrow();
        let drawn = (*drawn).as_ref()?;
        let caret = drawn.caret?;
        let line = drawn
            .lines
            .iter()
            .rev()
            .find(|line| caret.y - drawn.bounds.top() >= line.top)?;
        Some((caret.x - drawn.bounds.left(), line.left, line.shaped.width()))
    }

    /// The spans the selection was drawn in on `line`, from the text area's left edge.
    pub(crate) fn drawn_selection(&self, line: usize) -> Vec<(Pixels, Pixels)> {
        let drawn = self.drawn.borrow();
        let Some(drawn) = (*drawn).as_ref() else {
            return Vec::new();
        };
        let selection = self.buffer.selection();
        let Some(line) = drawn.lines.get(line) else {
            return Vec::new();
        };
        let from = selection.start.max(line.range.start);
        let to = selection.end.min(line.range.end);
        if from >= to {
            return Vec::new();
        }
        let local = (from - line.range.start)..(to - line.range.start);
        let (first, rest) = selected_spans(&line.shaped, local);
        first
            .into_iter()
            .chain(rest)
            .map(|span| (line.left + span.start, line.left + span.end))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backspace_takes_the_mark_with_the_letter() {
        let mut buffer = TextBuffer::new("مُحَمَّد");
        buffer.set_caret(buffer.text().len(), false);
        buffer.backspace();
        assert_eq!(buffer.text(), "مُحَمَّ");
        buffer.backspace();
        assert_eq!(buffer.text(), "مُحَ");
        assert!(buffer.dirty());
    }

    /// Every offset the buffer hands out is on a character's boundary: typing and deleting in
    /// Arabic never leave half a character behind.
    #[test]
    fn offsets_stay_on_characters() {
        let mut buffer = TextBuffer::new("لا مرحبا");
        buffer.set_caret(3, false);
        buffer.insert("ب");
        assert_eq!(buffer.text(), "لاب مرحبا");
        assert!(buffer.text().is_char_boundary(buffer.caret()));
        buffer.backspace();
        assert_eq!(buffer.text(), "لا مرحبا");
    }

    /// Up and down keep the place in the line by characters, in Arabic lines too.
    #[test]
    fn up_and_down_keep_the_place() {
        let mut buffer = TextBuffer::new("مرحبا\nالسلام عليكم\nلا");
        buffer.set_caret("مرحبا\nالس".len(), false);
        buffer.down(false);
        assert_eq!(buffer.line_of(buffer.caret()), 2);
        assert_eq!(buffer.caret(), "مرحبا\nالسلام عليكم\nلا".len());
    }

    #[test]
    fn enter_makes_a_line() {
        let mut buffer = TextBuffer::new("مرحبا");
        buffer.set_caret(buffer.text().len(), false);
        buffer.insert("\n");
        buffer.insert("بك");
        assert_eq!(buffer.line_count(), 2);
        assert_eq!(buffer.line_text(0), "مرحبا");
        assert_eq!(buffer.line_text(1), "بك");
    }

    #[test]
    fn saving_clears_the_change() {
        let mut buffer = TextBuffer::new("مرحبا");
        buffer.insert("!");
        assert!(buffer.dirty());
        buffer.mark_saved();
        assert!(!buffer.dirty());
    }
}

/// Zed's sum tree (`sum_tree`, through gpui-pre), tried on the shape the editor's line index will
/// take: one item per chunk of the file, summing its bytes and lines, so a line is found by byte
/// offset without walking the file. The buffer keeps its lines in a `Vec` for now (a file is read
/// up to `EDIT_MAX`); the tree is what lets a bigger one be edited.
#[cfg(test)]
mod sum_tree_ready {
    use sum_tree::{Bias, ContextLessSummary, Dimension, Item, SumTree};

    /// What a run of chunks adds up to.
    #[derive(Clone, Default, PartialEq, Eq, Debug)]
    struct Totals {
        bytes: usize,
        lines: usize,
    }

    impl ContextLessSummary for Totals {
        fn zero() -> Self {
            Self::default()
        }

        fn add_summary(&mut self, summary: &Self) {
            self.bytes += summary.bytes;
            self.lines += summary.lines;
        }
    }

    /// One chunk of the file.
    #[derive(Clone)]
    struct Chunk {
        bytes: usize,
        lines: usize,
    }

    impl Item for Chunk {
        type Summary = Totals;

        fn summary(&self, _: ()) -> Self::Summary {
            Totals { bytes: self.bytes, lines: self.lines }
        }
    }

    /// A byte offset to seek to.
    #[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
    struct Bytes(usize);

    impl<'a> Dimension<'a, Totals> for Bytes {
        fn zero(_: ()) -> Self {
            Self(0)
        }

        fn add_summary(&mut self, summary: &'a Totals, _: ()) {
            self.0 += summary.bytes;
        }
    }

    fn three_chunks() -> SumTree<Chunk> {
        let mut tree = SumTree::default();
        tree.push(Chunk { bytes: 10, lines: 1 }, ());
        tree.push(Chunk { bytes: 20, lines: 2 }, ());
        tree.push(Chunk { bytes: 5, lines: 1 }, ());
        tree
    }

    #[test]
    fn the_tree_adds_up_what_it_holds() {
        let tree = three_chunks();
        assert_eq!(tree.extent::<Bytes>(()), Bytes(35));
        assert_eq!(tree.extent::<Totals>(()), Totals { bytes: 35, lines: 4 });
        assert_eq!(tree.items(()).len(), 3);
    }

    #[test]
    fn a_byte_offset_finds_the_chunk_that_holds_it() {
        let tree = three_chunks();
        let mut cursor = tree.cursor::<Bytes>(());
        assert!(cursor.seek(&Bytes(15), Bias::Right));
        assert_eq!(*cursor.start(), Bytes(10));
        assert_eq!(cursor.item().map_or(0, |chunk| chunk.bytes), 20);
    }
}
