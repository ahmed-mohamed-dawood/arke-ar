// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Arabic names written the other way (#46): one letter for the hamza forms, no tashkeel, no
//! tatweel, one yaa. `احمد` finds `أحمد`, `مدرسه` finds `مدرسة`, `مسؤليه` finds `مسؤولية`.
//!
//! A name is matched as typed first, and the folded form is one more of its spellings
//! ([`crate::pinyin::spellings`]), so nothing that matched before stops matching and the index
//! keeps the folded form next to the name. The search text is folded the same way before it
//! becomes a pattern, so both sides are written one way and either spelling finds the name.

use std::borrow::Cow;

/// The letter `c` folds to, or `None` when the fold drops it.
// The arms that fold to the same letter stay apart on purpose: each carries the reason for its
// own group of characters, and merging them would lose that.
#[allow(clippy::match_same_arms)]
fn fold_char(c: char) -> Option<char> {
    Some(match c {
        // The hamza forms of alef, and alef wasla.
        '\u{0622}' | '\u{0623}' | '\u{0625}' | '\u{0671}' => '\u{0627}',
        // Hamza on waw, and hamza on yaa.
        '\u{0624}' => '\u{0648}',
        '\u{0626}' => '\u{064A}',
        // Alef maqsura, and the taa marbuta people type as a haa.
        '\u{0649}' => '\u{064A}',
        '\u{0629}' => '\u{0647}',
        // The kaf and yaa of Persian and Urdu names.
        '\u{06A9}' => '\u{0643}',
        '\u{06CC}' => '\u{064A}',
        // The tatweel, the tashkeel, the Quranic marks and the superscript alef.
        '\u{0640}' | '\u{064B}'..='\u{065F}' | '\u{0670}' | '\u{06D6}'..='\u{06ED}' => {
            return None;
        }
        other => other,
    })
}

/// Whether `text` has an Arabic character, which is the only case the fold can change: ASCII names
/// cost one check of their bytes.
pub(crate) fn has_arabic(text: &str) -> bool {
    !text.is_ascii()
        && text
            .chars()
            .any(|c| matches!(c, '\u{0600}'..='\u{06FF}' | '\u{0750}'..='\u{077F}'))
}

/// `text` with its Arabic folded, or `text` itself when nothing changes.
pub(crate) fn fold(text: &str) -> Cow<'_, str> {
    if !has_arabic(text) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if let Some(folded) = fold_char(c) {
            out.push(folded);
        }
    }
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hamza_forms_are_one_alef() {
        assert_eq!(fold("أحمد"), "احمد");
        assert_eq!(fold("إبراهيم"), "ابراهيم");
        assert_eq!(fold("آمنة"), "امنه");
        assert_eq!(fold("مسؤولية"), "مسووليه");
        assert_eq!(fold("رئيس"), "رييس");
    }

    #[test]
    fn the_tashkeel_and_the_tatweel_are_dropped() {
        assert_eq!(fold("مُحَمَّد"), "محمد");
        assert_eq!(fold("كتـــاب"), "كتاب");
        assert_eq!(fold("مَدْرَسَة"), "مدرسه");
    }

    #[test]
    fn the_two_yaas_are_one() {
        assert_eq!(fold("مصطفى"), "مصطفي");
        assert_eq!(fold("هدى"), "هدي");
        assert_eq!(fold("علي"), "علي");
    }

    /// Text with no Arabic is handed back as it is, without a copy.
    #[test]
    fn other_text_is_left_alone() {
        assert!(matches!(fold("Report 12.pdf"), Cow::Borrowed(_)));
        assert!(matches!(fold("写真.jpg"), Cow::Borrowed(_)));
        assert!(!has_arabic("Report 12.pdf"));
        assert!(has_arabic("أحمد.txt"));
    }
}
