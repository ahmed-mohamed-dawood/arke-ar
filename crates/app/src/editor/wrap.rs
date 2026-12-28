//! Word wrap: the rows a line is drawn as, as byte ranges of the line itself.
//!
//! The rows are the text's own ranges, not new lines: the buffer keeps one line per line break, and
//! a wrapped line is drawn as more than one row. That way the caret's offset never moves when
//! wrapping is turned on or off, and a wrapped row is measured by whoever shapes the text, so the
//! break lands where the letters stop fitting rather than at a character count.
//!
//! Arabic shapes differently at a break: a letter joins the one after it, so a row is cut at a
//! space whenever one is there, and inside a word only when the word is wider than the row on its
//! own.

use std::ops::Range;

/// The rows `text` is drawn as, in order, each covering part of it.
///
/// `width` is how wide a row may be, and `measure` how wide a run of the text is when shaped: the
/// editor passes the same shaping it draws with, so a break is where the drawn text stops fitting.
/// Every byte of the text is in exactly one row, so the caret always has a row to be drawn in.
pub(crate) fn rows(text: &str, width: f32, measure: &dyn Fn(&str) -> f32) -> Vec<Range<usize>> {
    if text.is_empty() {
        return vec![0..0];
    }
    if width <= 0. {
        return vec![0..text.len()];
    }
    let mut out = Vec::new();
    let mut start = 0;
    while start < text.len() {
        let mut fits = start;
        let mut last_space = None;
        for (i, c) in text[start..].char_indices() {
            let end = start + i + c.len_utf8();
            if measure(&text[start..end]) > width {
                break;
            }
            fits = end;
            if c == ' ' {
                last_space = Some(end);
            }
        }
        // Not even one character fits: take it anyway, or the row would never end.
        if fits == start {
            let one = text[start..].chars().next().map_or(0, char::len_utf8);
            out.push(start..start + one);
            start += one;
            continue;
        }
        // A space before the edge is the break, so a word is not cut in the middle.
        let end = match last_space {
            Some(space) if fits < text.len() => space,
            _ => fits,
        };
        out.push(start..end);
        start = end;
    }
    out
}

/// Which of the rows `offset` is drawn in, and whether it is the last row of its line.
pub(crate) fn row_of(rows: &[Range<usize>], offset: usize) -> usize {
    rows.iter()
        .rposition(|row| row.start <= offset)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every character is one unit wide, so a break can be counted.
    fn unit(text: &str) -> f32 {
        text.chars().count() as f32
    }

    /// A line longer than the row is cut at its spaces, and the rows cover it exactly once.
    #[test]
    fn a_long_line_is_cut_at_its_spaces() {
        let text = "الصفحة أربعة كيلوبايت والصفحة نصفها فارغ";
        let rows = rows(text, 14., &unit);
        assert!(rows.len() > 1);
        assert_eq!(rows[0].start, 0);
        assert_eq!(rows.last().expect("a last row").end, text.len());
        for pair in rows.windows(2) {
            assert_eq!(pair[0].end, pair[1].start, "no gap and no overlap");
        }
        // Cut at a space, not inside a word.
        assert!(text[rows[0].clone()].ends_with(' '));
    }

    /// A word wider than the row on its own is broken by characters rather than left hanging.
    #[test]
    fn a_word_wider_than_the_row_is_broken() {
        let text = "المساحةالكليةكافيةلكنهاغيرمتصلة";
        let rows = rows(text, 5., &unit);
        assert!(rows.len() > 1);
        for row in &rows {
            assert!(unit(&text[row.clone()]) <= 5.);
        }
        assert_eq!(rows.last().expect("a last row").end, text.len());
    }

    /// A short line is one row, and an empty line still has a row to draw the caret in.
    #[test]
    fn short_and_empty_lines_are_one_row() {
        assert_eq!(rows("سطر", 40., &unit), vec![0..5]);
        assert_eq!(rows("", 40., &unit), vec![0..0]);
    }

    /// The caret's row is the one its offset falls in, the last one when it is at the end.
    #[test]
    fn the_caret_finds_its_row() {
        let rows = vec![0..5, 5..10];
        assert_eq!(row_of(&rows, 0), 0);
        assert_eq!(row_of(&rows, 5), 1);
        assert_eq!(row_of(&rows, 10), 1);
    }
}
