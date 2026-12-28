//! Find and replace over the editor's text: every match, in text order, and the one the caret
//! walks to next.
//!
//! The matches are byte ranges of the text, so a match is found the same way in Arabic as in code:
//! a search is a run of characters, not of glyphs, and the order is the text's own, not the order
//! the line was drawn in.

use std::ops::Range;

/// A search over a text, and where in its matches the caret last went.
pub(crate) struct Find {
    query: String,
    /// Whether a letter's case is part of the match. Arabic has no case, so this only decides
    /// between `main` and `Main`.
    case_sensitive: bool,
    matches: Vec<Range<usize>>,
    /// The match the caret is on, as an index into `matches`.
    at: Option<usize>,
}

impl Find {
    pub(crate) fn new() -> Self {
        Self {
            query: String::new(),
            case_sensitive: false,
            matches: Vec::new(),
            at: None,
        }
    }

    pub(crate) fn query(&self) -> &str {
        &self.query
    }

    pub(crate) fn case_sensitive(&self) -> bool {
        self.case_sensitive
    }

    /// The matches found, in the order they appear in the text.
    pub(crate) fn matches(&self) -> &[Range<usize>] {
        &self.matches
    }

    pub(crate) fn count(&self) -> usize {
        self.matches.len()
    }

    /// Which of the matches the caret is on, from 1, as the counter beside the field shows it.
    pub(crate) fn position(&self) -> Option<usize> {
        self.at.map(|i| i + 1)
    }

    pub(crate) fn set_case_sensitive(&mut self, on: bool, text: &str) {
        self.case_sensitive = on;
        self.rescan(text);
    }

    /// Sets what is looked for, and finds it again in `text`.
    pub(crate) fn set_query(&mut self, query: &str, text: &str) {
        self.query.clear();
        self.query.push_str(query);
        self.rescan(text);
    }

    /// Finds every match again, after the text changed under it.
    pub(crate) fn rescan(&mut self, text: &str) {
        self.matches = scan(text, &self.query, self.case_sensitive);
        self.at = None;
    }

    /// The first match at or after `caret`, wrapping to the top: what Find Next shows.
    pub(crate) fn next(&mut self, caret: usize) -> Option<Range<usize>> {
        if self.matches.is_empty() {
            return None;
        }
        let index = self
            .matches
            .iter()
            .position(|m| m.start >= caret)
            .unwrap_or(0);
        self.at = Some(index);
        self.matches.get(index).cloned()
    }

    /// The last match before `caret`, wrapping to the bottom: what Find Previous shows.
    pub(crate) fn previous(&mut self, caret: usize) -> Option<Range<usize>> {
        if self.matches.is_empty() {
            return None;
        }
        let index = self
            .matches
            .iter()
            .rposition(|m| m.end <= caret)
            .unwrap_or(self.matches.len() - 1);
        self.at = Some(index);
        self.matches.get(index).cloned()
    }
}

/// Replaces every match with `with`, and gives back the text and how many were replaced.
pub(crate) fn replace_all(text: &str, matches: &[Range<usize>], with: &str) -> (String, usize) {
    if matches.is_empty() {
        return (text.to_owned(), 0);
    }
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for m in matches {
        // A match inside one already replaced cannot happen (matches do not overlap), but a text
        // that changed under the list could hand one over: leave it alone rather than panic.
        if m.start < at || m.end > text.len() {
            continue;
        }
        out.push_str(&text[at..m.start]);
        out.push_str(with);
        at = m.end;
    }
    out.push_str(&text[at..]);
    (out, matches.len())
}

/// The ranges of `text` that read as `query`.
fn scan(text: &str, query: &str, case_sensitive: bool) -> Vec<Range<usize>> {
    if query.is_empty() || text.is_empty() {
        return Vec::new();
    }
    let needle: Vec<char> = query.chars().collect();
    let mut found = Vec::new();
    let mut starts = text.char_indices().map(|(i, _)| i).peekable();
    while let Some(start) = starts.next() {
        let Some(len) = width_at(text, start, &needle, case_sensitive) else {
            continue;
        };
        found.push(start..start + len);
        // Past this match: a match inside a match is not a second result.
        while starts.peek().is_some_and(|next| *next < start + len) {
            starts.next();
        }
    }
    found
}

/// How many bytes of `text` from `at` the needle covers, when it matches there.
fn width_at(text: &str, at: usize, needle: &[char], case_sensitive: bool) -> Option<usize> {
    let mut len = 0;
    let mut chars = text[at..].chars();
    for &want in needle {
        let got = chars.next()?;
        let same = if case_sensitive {
            got == want
        } else {
            fold(got) == fold(want)
        };
        if !same {
            return None;
        }
        len += got.len_utf8();
    }
    Some(len)
}

/// A character as a case-insensitive search sees it: ASCII letters fold, everything else is itself.
/// Arabic letters have one form, so they fold to themselves.
fn fold(c: char) -> char {
    if c.is_ascii() {
        c.to_ascii_lowercase()
    } else {
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The whole word, not part of it, and in the text's order.
    #[test]
    fn every_match_is_found_in_order() {
        let text = "الصفحة أربعة كيلوبايت، والصفحة نصفها فارغ";
        let found = scan(text, "الصفحة", false);
        assert_eq!(found.len(), 2);
        assert_eq!(&text[found[0].clone()], "الصفحة");
        assert_eq!(&text[found[1].clone()], "الصفحة");
        assert!(found[0].start < found[1].start);
    }

    /// A match that runs across the Arabic and a number is still one range of bytes.
    #[test]
    fn a_match_across_scripts_is_one_range() {
        let text = "الصفحة 4096 بايت";
        let found = scan(text, "4096", false);
        assert_eq!(found.len(), 1);
        assert_eq!(&text[found[0].clone()], "4096");
    }

    /// Case is ignored until it is asked for.
    #[test]
    fn case_is_ignored_until_it_is_not() {
        let text = "fn main() { let Main = main; }";
        assert_eq!(scan(text, "main", false).len(), 3);
        assert_eq!(scan(text, "main", true).len(), 2);
    }

    /// Find Next starts at the caret and wraps; Find Previous goes the other way.
    #[test]
    fn next_and_previous_walk_and_wrap() {
        let text = "أ ب أ ب أ";
        let mut find = Find::new();
        find.set_query("أ", text);
        assert_eq!(find.count(), 3);
        let first = find.next(0).expect("a match");
        assert_eq!(first.start, 0);
        assert_eq!(find.position(), Some(1));
        let second = find.next(first.end).expect("a match");
        assert_eq!(second.start, 4);
        assert_eq!(find.position(), Some(2));
        // Past the last one, it wraps to the first.
        let wrapped = find.next(text.len()).expect("a match");
        assert_eq!(wrapped.start, 0);
        // And back before the first, it wraps to the last.
        let back = find.previous(0).expect("a match");
        assert_eq!(back.start, 8);
    }

    /// Replacing puts the text together again, and counts what it replaced.
    #[test]
    fn replace_all_rebuilds_the_text() {
        let text = "الصفحة أربعة كيلوبايت، والصفحة نصفها فارغ";
        let found = scan(text, "الصفحة", false);
        let (out, n) = replace_all(text, &found, "الإطار");
        assert_eq!(n, 2);
        assert_eq!(out, "الإطار أربعة كيلوبايت، والإطار نصفها فارغ");
    }

    /// Nothing to look for finds nothing, and does not hang on an empty text.
    #[test]
    fn an_empty_query_finds_nothing() {
        assert!(scan("", "", false).is_empty());
        assert!(scan("نص", "", false).is_empty());
        assert!(scan("", "نص", false).is_empty());
    }
}
