// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The shelf's four commands, decided by the sentence's own words before the model is asked.
//!
//! «شيل الصور من الرف» and «حط الصور على الرف» are one word apart and the model reads both as
//! «shelf_view»: in the eval, nineteen of the twenty-four rows labelled for the shelf came back
//! as another shelf command (tools/basit/MEASUREMENTS.md). The shelf is a tray with four verbs of
//! its own, and the words for them are not ambiguous — so they are read here, and the model is
//! asked only about the sentences this leaves alone.
//!
//! What keeps this from reaching sentences that are not about the shelf:
//!
//! - the sentence has to name the shelf («الرف»، «رف»، «shelf»): «شيل الصور» is a file, and
//!   «طلع التقرير» is a file, and neither is a shelf command;
//! - a question is not an order: «إيه اللي على الرف؟» asks, and «ماتفضيش الرف» forbids;
//! - a verb this table does not know leaves the sentence to the model.

/// One of the shelf's four commands.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ShelfIntent {
    /// Put what the sentence names on the shelf.
    Add,
    /// Take it off.
    Remove,
    /// Empty it.
    Clear,
    /// Say what is on it.
    View,
}

impl ShelfIntent {
    /// The corpus label for this intent, as `tools/basit/golden_eval.jsonl` writes it.
    pub fn label(self) -> &'static str {
        match self {
            Self::Add => "shelf_add",
            Self::Remove => "shelf_remove",
            Self::Clear => "shelf_clear",
            Self::View => "shelf_view",
        }
    }
}

/// The shelf command `text` asks for, from its words alone: `None` when it does not name the
/// shelf, asks a question, forbids the change, or uses a verb this table does not know.
pub fn shelf_intent(text: &str) -> Option<ShelfIntent> {
    let words: Vec<String> = text
        .split_whitespace()
        .map(|word| {
            word.trim_matches(|c: char| !c.is_alphanumeric() && c != '؟')
                .to_lowercase()
        })
        .filter(|word| !word.is_empty())
        .collect();
    if words.is_empty() || !names_the_shelf(&words) || asks(&words, text) || forbids(&words) {
        return None;
    }
    let has = |table: &[&str]| words.iter().any(|word| table.contains(&word.as_str()));
    if has(CLEAR) {
        return Some(ShelfIntent::Clear);
    }
    if has(ADD) {
        return Some(ShelfIntent::Add);
    }
    if has(REMOVE) || (has(TAKE) && has(OFF)) {
        return Some(ShelfIntent::Remove);
    }
    if has(VIEW) {
        return Some(ShelfIntent::View);
    }
    None
}

/// Whether the sentence names the shelf at all. Without this word it is about files, and the
/// four verbs below mean something else there.
fn names_the_shelf(words: &[String]) -> bool {
    words.iter().any(|word| {
        if matches!(word.as_str(), "shelf" | "الشيلف") {
            return true;
        }
        // «للرف» and «بالرف» are the same word with a preposition in front of it.
        let bare = word.trim_start_matches(['ل', 'ب', 'و', 'ف', 'ك']);
        matches!(bare, "الرف" | "رف")
    })
}

/// Whether the sentence asks rather than orders.
fn asks(words: &[String], text: &str) -> bool {
    if text.contains('؟') || text.contains('?') {
        return true;
    }
    words.first().is_some_and(|first| {
        matches!(
            first.as_str(),
            "ايه"
                | "إيه"
                | "فين"
                | "كام"
                | "هل"
                | "مين"
                | "امتى"
                | "إمتى"
                | "ازاي"
                | "إزاي"
                | "ليه"
                | "what"
                | "whats"
                | "where"
                | "how"
                | "which"
                | "who"
                | "show"
        )
    })
}

/// Whether the sentence forbids the change: «ماتفضيش الرف» is not «فضي الرف».
fn forbids(words: &[String]) -> bool {
    words.iter().any(|word| {
        matches!(
            word.as_str(),
            "مش" | "لا" | "بلاش" | "ممنوع" | "no" | "not" | "dont" | "don't" | "never"
        ) || (word.starts_with("ما") && word.ends_with('ش'))
            || (word.starts_with("متب") && word.ends_with('ش'))
    })
}

/// Emptying it.
const CLEAR: &[&str] = &[
    "فضي",
    "فضّي",
    "فضيها",
    "فضّيها",
    "امسح",
    "امسحي",
    "clear",
    "empty",
];
/// Putting what the sentence names on it.
const ADD: &[&str] = &[
    "حط",
    "حطي",
    "حطهم",
    "حطها",
    "ضيف",
    "ضيفي",
    "ضيفهم",
    "ارفع",
    "ارفعهم",
    "ارفعي",
    "put",
    "add",
];
/// Taking it off.
const REMOVE: &[&str] = &[
    "شيل",
    "شيلي",
    "شيلهم",
    "شيلها",
    "طلع",
    "طلعي",
    "طلعهم",
    "طلعها",
    "نزل",
    "نزّل",
    "انزل",
    "اخرج",
    "remove",
];
/// The two words that mean "off it" together, as in "take it off the shelf".
const TAKE: &[&str] = &["take", "pull"];
const OFF: &[&str] = &["off", "from"];
/// Saying what is on it, without a question mark.
const VIEW: &[&str] = &["وريني", "عرض", "اعرض", "اعرضي", "list"];

#[cfg(test)]
mod tests {
    use super::*;

    /// The nineteen rows the eval had wrong, and the five it had right: the words settle all of
    /// them, and none of them needs the model.
    #[test]
    fn the_shelf_rows_read_by_their_words() {
        for (text, want) in [
            ("شيل الصور من الرف", ShelfIntent::Remove),
            ("حط الصور على الرف", ShelfIntent::Add),
            ("ضيف الملفات دي للرف", ShelfIntent::Add),
            ("حط التقارير على الرف", ShelfIntent::Add),
            ("ارفع الصور على الرف", ShelfIntent::Add),
            ("ضيفهم للرف", ShelfIntent::Add),
            ("شيل الصورة من الرف", ShelfIntent::Remove),
            ("طلع التقرير من الرف", ShelfIntent::Remove),
            ("take it off the shelf", ShelfIntent::Remove),
            ("شيلهم من الرف", ShelfIntent::Remove),
            ("شيل الملفات دي من الرف", ShelfIntent::Remove),
            ("طلع الصور من الرف", ShelfIntent::Remove),
            ("فضي الرف", ShelfIntent::Clear),
            ("empty the shelf", ShelfIntent::Clear),
            ("فضي الرف كله", ShelfIntent::Clear),
            ("clear the shelf", ShelfIntent::Clear),
            ("امسح كل اللي على الرف", ShelfIntent::Clear),
            ("حط المحدد على الرف", ShelfIntent::Add),
            ("وريني الرف", ShelfIntent::View),
        ] {
            assert_eq!(shelf_intent(text), Some(want), "{text}");
        }
    }

    /// A sentence that does not name the shelf is not a shelf command, whatever its verb: this is
    /// what keeps «شيل» and «طلع» on files, and the trash, where they belong.
    #[test]
    fn a_sentence_without_the_word_is_left_to_the_reader() {
        for text in [
            "شيل الصور",
            "طلع التقرير",
            "حط الصور في فولدر الصور",
            "ضيف الملفات دي للفولدر",
            "امسح الملفات القديمة",
            "فضي الفولدر",
            "delete all the files",
        ] {
            assert_eq!(shelf_intent(text), None, "{text}");
        }
    }

    /// A question and a refusal are not orders.
    #[test]
    fn a_question_or_a_refusal_is_not_an_order() {
        for text in [
            "إيه اللي على الرف؟",
            "ايه اللي على الرف",
            "ماتفضيش الرف",
            "ماتشيلش الصور من الرف",
            "بلاش تفضي الرف",
            "what is on the shelf?",
            "don't clear the shelf",
        ] {
            assert_eq!(shelf_intent(text), None, "{text}");
        }
    }
}
