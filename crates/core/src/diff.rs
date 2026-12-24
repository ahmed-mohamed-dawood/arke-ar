//! A line-by-line difference between two texts (#26), for the preview's comparison of two files:
//! which lines the two have in common, which only the first has (removed) and which only the
//! second has (added).
//!
//! The lines both files start and end with are matched at once, and the part between them is
//! matched with the longest common subsequence. Past [`MAX_CELLS`] cells that table would cost more
//! memory than a comparison is worth, so the rest is reported as removed and then added: a true
//! account of the two files, if not the shortest one.

/// A line of the comparison.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// In both files, at this place.
    Same,
    /// Only in the second file.
    Added,
    /// Only in the first file.
    Removed,
}

/// One line of the comparison.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// Whether the line is in both files, added or removed.
    pub change: Change,
    /// The line's text, without its line break.
    pub text: String,
    /// The line's number in the first file, when it has one there (1-based).
    pub left: Option<u32>,
    /// The line's number in the second file, when it has one there (1-based).
    pub right: Option<u32>,
}

/// Cells the longest-common-subsequence table may have before the rest of the files is reported
/// as removed and added instead (`n × m`; 4 million cells is 16 MB of numbers).
pub const MAX_CELLS: usize = 4_000_000;

/// The two texts' lines, compared. Both are cut at [`MAX_LINES`] lines: a comparison of two whole
/// books would be no use in a preview.
pub fn lines(first: &str, second: &str) -> Vec<Row> {
    let left = split(first);
    let right = split(second);
    let mut rows = Vec::with_capacity(left.len().max(right.len()));
    // The lines both start with, then the ones both end with: matched without a table.
    let mut start = 0;
    while start < left.len() && start < right.len() && left[start] == right[start] {
        start += 1;
    }
    let mut end = 0;
    while end < left.len() - start
        && end < right.len() - start
        && left[left.len() - 1 - end] == right[right.len() - 1 - end]
    {
        end += 1;
    }
    for (ix, line) in left.iter().enumerate().take(start) {
        rows.push(Row {
            change: Change::Same,
            text: (*line).to_owned(),
            left: Some(ix as u32 + 1),
            right: Some(ix as u32 + 1),
        });
    }
    let left_mid = &left[start..left.len() - end];
    let right_mid = &right[start..right.len() - end];
    let mut mid = Vec::new();
    if left_mid.len().saturating_mul(right_mid.len()) > MAX_CELLS {
        for (ix, text) in left_mid.iter().enumerate() {
            mid.push(Row {
                change: Change::Removed,
                text: (*text).to_owned(),
                left: Some((start + ix) as u32 + 1),
                right: None,
            });
        }
        for (ix, text) in right_mid.iter().enumerate() {
            mid.push(Row {
                change: Change::Added,
                text: (*text).to_owned(),
                left: None,
                right: Some((start + ix) as u32 + 1),
            });
        }
    } else {
        mid = common(left_mid, right_mid, start);
    }
    rows.append(&mut mid);
    for ix in 0..end {
        let at = left.len() - end + ix;
        rows.push(Row {
            change: Change::Same,
            text: left[at].to_owned(),
            left: Some(at as u32 + 1),
            right: Some((right.len() - end + ix) as u32 + 1),
        });
    }
    rows
}

/// The middle of the two files, matched by their longest common subsequence, `offset` lines into
/// both files.
fn common(left: &[&str], right: &[&str], offset: usize) -> Vec<Row> {
    let (n, m) = (left.len(), right.len());
    // `table[i][j]`: how many lines the two suffixes have in common.
    let width = m + 1;
    let mut table = vec![0u32; (n + 1) * width];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            table[i * width + j] = if left[i] == right[j] {
                table[(i + 1) * width + j + 1] + 1
            } else {
                table[(i + 1) * width + j].max(table[i * width + j + 1])
            };
        }
    }
    let mut rows = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if left[i] == right[j] {
            rows.push(Row {
                change: Change::Same,
                text: left[i].to_owned(),
                left: Some((offset + i) as u32 + 1),
                right: Some((offset + j) as u32 + 1),
            });
            i += 1;
            j += 1;
        } else if table[(i + 1) * width + j] >= table[i * width + j + 1] {
            rows.push(Row {
                change: Change::Removed,
                text: left[i].to_owned(),
                left: Some((offset + i) as u32 + 1),
                right: None,
            });
            i += 1;
        } else {
            rows.push(Row {
                change: Change::Added,
                text: right[j].to_owned(),
                left: None,
                right: Some((offset + j) as u32 + 1),
            });
            j += 1;
        }
    }
    for (ix, line) in left.iter().enumerate().take(n).skip(i) {
        rows.push(Row {
            change: Change::Removed,
            text: (*line).to_owned(),
            left: Some((offset + ix) as u32 + 1),
            right: None,
        });
    }
    for (ix, line) in right.iter().enumerate().take(m).skip(j) {
        rows.push(Row {
            change: Change::Added,
            text: (*line).to_owned(),
            left: None,
            right: Some((offset + ix) as u32 + 1),
        });
    }
    rows
}

/// Most lines compared from each file.
pub const MAX_LINES: usize = 20_000;

/// A text's lines, without their breaks (`\n`, `\r\n`, a lone `\r`), up to [`MAX_LINES`].
fn split(text: &str) -> Vec<&str> {
    let mut lines: Vec<&str> = text
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .take(MAX_LINES)
        .collect();
    // A file ending with a line break ends with an empty line that isn't one.
    if lines.last() == Some(&"") && text.ends_with('\n') {
        lines.pop();
    }
    lines
}

/// How many lines were added and removed, for the summary line.
pub fn counts(rows: &[Row]) -> (usize, usize) {
    let mut added = 0;
    let mut removed = 0;
    for row in rows {
        match row.change {
            Change::Added => added += 1,
            Change::Removed => removed += 1,
            Change::Same => {}
        }
    }
    (added, removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn changes(rows: &[Row]) -> Vec<(Change, &str)> {
        rows.iter()
            .map(|row| (row.change, row.text.as_str()))
            .collect()
    }

    #[test]
    fn the_same_text_has_no_difference() {
        let rows = lines("one\ntwo\nthree\n", "one\ntwo\nthree\n");
        assert_eq!(rows.len(), 3);
        assert!(rows.iter().all(|row| row.change == Change::Same));
    }

    #[test]
    fn an_added_line_is_marked() {
        let rows = lines("one\nthree\n", "one\ntwo\nthree\n");
        assert_eq!(
            changes(&rows),
            vec![
                (Change::Same, "one"),
                (Change::Added, "two"),
                (Change::Same, "three"),
            ]
        );
        assert_eq!(rows[1].right, Some(2));
        assert_eq!(rows[1].left, None);
    }

    #[test]
    fn a_removed_line_is_marked() {
        let rows = lines("one\ntwo\nthree\n", "one\nthree\n");
        assert_eq!(
            changes(&rows),
            vec![
                (Change::Same, "one"),
                (Change::Removed, "two"),
                (Change::Same, "three"),
            ]
        );
    }

    #[test]
    fn a_changed_line_is_a_removal_and_an_addition() {
        let rows = lines("a\nold\nz\n", "a\nnew\nz\n");
        assert_eq!(
            changes(&rows),
            vec![
                (Change::Same, "a"),
                (Change::Removed, "old"),
                (Change::Added, "new"),
                (Change::Same, "z"),
            ]
        );
        assert_eq!(counts(&rows), (1, 1));
    }

    #[test]
    fn line_numbers_follow_each_file() {
        let rows = lines("a\nb\nc\n", "a\nx\ny\nc\n");
        let last = rows.last().expect("a last row");
        assert_eq!(last.text, "c");
        assert_eq!((last.left, last.right), (Some(3), Some(4)));
    }

    #[test]
    fn windows_line_breaks_are_understood() {
        let rows = lines("one\r\ntwo\r\n", "one\ntwo\n");
        assert!(rows.iter().all(|row| row.change == Change::Same));
        assert_eq!(rows.len(), 2);
    }

    #[test]
    fn a_long_file_is_still_compared() {
        let first = "same\n".repeat(3);
        let second = format!("{first}{}", "x\n".repeat(4));
        let rows = lines(&first, &second);
        assert_eq!(counts(&rows), (4, 0));
    }
}
