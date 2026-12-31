// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The answer to a question: one slot, read out of what the user said.
//!
//! The card asks one thing at a time — «فين أنقله؟», «اسمه إيه؟», «كام واحد؟» — and the reply is a
//! sentence fragment, not a command: «الصور», «على الديسكتوب», «خليه تقرير نهائي», «تلاتة»,
//! «التاني». This reads that fragment into the one slot the question was about.
//!
//! # What it does
//!
//! - [`Asked::Destination`] — where a move goes: the place as it was said, with the prepositions
//!   in front of it taken off («على الديسكتوب» is `الديسكتوب`).
//! - [`Asked::Name`] — a new name: the words after «خليه»/«سميه»/«اسمه», or the whole answer when
//!   it names nothing else.
//! - [`Asked::Count`] — how many: the Arabic-Indic digits, the Latin ones, and the words the
//!   plan tables already hold («تلاتة», «ملفين»).
//! - [`Asked::Which`] — one of the choices the question offered: by its number («التاني», «٢») or
//!   by its name.
//! - A refusal — «بلاش», «سيبها», «لا» — is [`Slot::Refused`], not a slot: the caller stops.
//!
//! # What it does not do
//!
//! - **It never touches the disk.** No name is resolved to a path, no folder is checked, and a
//!   place it returns is the words the user said, not a location. Resolving one is the caller's,
//!   and it is where a wrong answer becomes a wrong file.
//! - **It decides nothing about safety.** A slot is not a plan and not a confirmation: the gate
//!   still asks, and what runs still runs through `Plan::confirmation`.
//! - **One slot per answer.** A reply that answers two questions gives the one that was asked; the
//!   rest of it is not read and not kept.
//! - **It does not guess a spelling.** The fold is the app's own ([`normalise`]), so «الديسكتوب»
//!   and «ديسكتوب» fold together, and franco or a typo is not guessed at beyond that.
//! - **An answer that is itself a command is not an answer.** «امسح الصور» is a new sentence, and
//!   this returns `None` so the caller can hand it to the reader instead of reading a place out of
//!   it.
//! - **It is not wired to anything yet.** No card, no plan, no model calls it: this module is the
//!   reading of an answer on its own, and the wiring is a later change with its own tests.

use crate::registry::normalise;

/// The verbs the plan tables know, which a reply is checked against: a word from here makes the
/// reply a sentence of its own rather than an answer.
const ACTIONS: &str = include_str!(concat!(env!("OUT_DIR"), "/plan/actions.tsv"));
/// The numbers, as words: the same table the plan readers use.
const NUMBERS: &str = include_str!(concat!(env!("OUT_DIR"), "/plan/numbers.tsv"));

/// What the card asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    /// Where something goes.
    Destination,
    /// What something is called.
    Name,
    /// How many.
    Count,
    /// Which of the choices the question offered.
    Which,
}

/// What the user answered with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Slot {
    /// A place, as it was said. Not a path: nothing was resolved and nothing was checked.
    Place(String),
    /// A new name, as it was said.
    Name(String),
    /// How many.
    Count(usize),
    /// One of the choices offered, by its position in that list (0 is the first).
    Picked(usize),
    /// A no: «بلاش», «سيبها».
    Refused,
}

/// The words that say no to the question.
const REFUSED: [&str; 8] = [
    "بلاش",
    "لا",
    "متعملش",
    "سيبها",
    "سيبه",
    "الغى",
    "إلغاء",
    "cancel",
];

/// The prepositions a place is said with, longest first so «جوه في» is not read as «في».
const PREPOSITIONS: [&str; 10] = [
    "جوه في",
    "على",
    "علي",
    "الى",
    "إلى",
    "لـ",
    "في",
    "جوه",
    "داخل",
    "ل",
];

/// The words a new name is said with: what is left after them is the name.
const NAMING: [&str; 8] = [
    "خليه",
    "خليها",
    "خلي",
    "سميه",
    "سميها",
    "سمي",
    "اسمه",
    "اسمها",
];

/// The ordinals, for «التاني» and its neighbours.
const ORDINALS: [(&str, usize); 6] = [
    ("الاول", 1),
    ("اول", 1),
    ("التاني", 2),
    ("تاني", 2),
    ("التالت", 3),
    ("تالت", 3),
];

/// The answer to `asked`, or `None` when the answer does not answer it.
///
/// `offered` is the list the question showed, for [`Asked::Which`] and for an answer that picks a
/// name the question already named. Empty when the question showed nothing.
pub fn read(asked: Asked, said: &str, offered: &[String]) -> Option<Slot> {
    let text = said.trim();
    if text.is_empty() {
        return None;
    }
    // Two spellings of the same reply: the words as they were typed, and the app's fold of them.
    // Matching is done on the fold, and what comes back is **as typed** — a name the user wrote is
    // the name the file gets, and folding it would write «نهائي» as «نهايي».
    let raw: Vec<&str> = text.split_whitespace().collect();
    let words: Vec<String> = raw.iter().map(|word| normalise(word)).collect();
    if words
        .iter()
        .any(|word| REFUSED.iter().any(|no| *no == word))
    {
        return Some(Slot::Refused);
    }
    match asked {
        Asked::Destination => place(&words, &raw).map(Slot::Place),
        Asked::Name => name(&words, &raw).map(Slot::Name),
        Asked::Count => count(&words).map(Slot::Count),
        Asked::Which => which(&words, offered).map(Slot::Picked),
    }
}

/// The place, with the prepositions in front of it taken off. `None` when the reply is a command
/// rather than a place: «امسح الصور» names an action, so it is not an answer to «فين؟».
fn place(words: &[String], raw: &[&str]) -> Option<String> {
    if words.iter().any(|word| is_verb(word)) {
        return None;
    }
    let mut at = 0;
    while at < words.len() {
        let rest = words[at..].join(" ");
        match PREPOSITIONS
            .iter()
            .find(|prep| rest == **prep || rest.starts_with(&format!("{prep} ")))
        {
            Some(prep) => at += prep.split_whitespace().count(),
            None => break,
        }
    }
    let left = raw[at..].join(" ");
    (!left.is_empty()).then_some(left)
}

/// The new name: the words after a naming word, or the whole reply when it has none.
fn name(words: &[String], raw: &[&str]) -> Option<String> {
    let mut at = 0;
    while at < words.len()
        && (NAMING.iter().any(|word| *word == words[at]) || is_filler(&words[at]))
    {
        at += 1;
    }
    let left = raw[at..].join(" ");
    (!left.is_empty()).then_some(left)
}

/// How many: the digits first, then the words the plan tables hold.
fn count(words: &[String]) -> Option<usize> {
    for word in words {
        if let Some(number) = digits(word) {
            return Some(number);
        }
        if let Some(number) = number_word(word) {
            return Some(number);
        }
    }
    None
}

/// Which of the choices: an ordinal, a number, or the name of one of them.
fn which(words: &[String], offered: &[String]) -> Option<usize> {
    for word in words {
        if let Some((_, place)) = ORDINALS.iter().find(|(said, _)| said == word) {
            return offered
                .is_empty()
                .then_some(place - 1)
                .or_else(|| (*place >= 1 && *place <= offered.len()).then_some(place - 1));
        }
        if let Some(number) = digits(word) {
            return (number >= 1 && number <= offered.len()).then_some(number - 1);
        }
    }
    let said = words.join(" ");
    offered
        .iter()
        .position(|choice| normalise(choice) == said || normalise(choice).contains(&said))
}

/// The number in a word, Latin or Arabic-Indic.
fn digits(word: &str) -> Option<usize> {
    let ascii: String = word
        .chars()
        .map(|ch| match ch {
            '\u{0660}'..='\u{0669}' => {
                char::from_u32(ch as u32 - 0x0660 + '0' as u32).unwrap_or(ch)
            }
            other => other,
        })
        .filter(char::is_ascii_digit)
        .collect();
    if ascii.is_empty()
        || ascii.len()
            != word
                .chars()
                .filter(|ch| ch.is_ascii_digit() || ('\u{0660}'..='\u{0669}').contains(ch))
                .count()
    {
        return None;
    }
    ascii.parse().ok()
}

/// The number a word stands for, from the table the plan readers use.
fn number_word(word: &str) -> Option<usize> {
    for line in NUMBERS.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut cols = line.split('\t');
        let said = normalise(cols.next().unwrap_or_default().trim());
        let number = cols.next().unwrap_or_default().trim();
        if said == word {
            return number.parse().ok();
        }
    }
    None
}

/// Whether the word is one of the plan tables' verbs: a reply that carries one is a sentence.
fn is_verb(word: &str) -> bool {
    ACTIONS
        .lines()
        .filter(|line| !line.starts_with('#'))
        .any(|line| {
            line.split('\t')
                .skip(1)
                .take(1)
                .flat_map(|verbs| verbs.split(','))
                .any(|verb| normalise(verb.trim()) == word)
        })
}

/// The words that carry nothing: «يا», «بس», «كده».
fn is_filler(word: &str) -> bool {
    ["يا", "بس", "كده", "كدا", "لو", "سمحت", "please"].contains(&word)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A place as it is said in the corpus: «انقل الصور للفولدر الجديد» asks «فين؟», and the answer
    /// is the place alone.
    #[test]
    fn a_place_is_the_place() {
        for (said, want) in [
            ("الصور", "الصور"),
            ("التنزيلات", "التنزيلات"),
            ("الديسكتوب", "الديسكتوب"),
            ("على الديسكتوب", "الديسكتوب"),
            ("في فولدر الصور", "فولدر الصور"),
            ("جوه في المشروع", "المشروع"),
        ] {
            assert_eq!(
                read(Asked::Destination, said, &[]),
                Some(Slot::Place(want.to_owned())),
                "{said}"
            );
        }
    }

    /// A new name: the words after the naming word, and the whole answer when there is none.
    #[test]
    fn a_name_is_what_follows_the_naming_word() {
        for (said, want) in [
            ("خليه تقرير نهائي", "تقرير نهائي"),
            ("سميها صور ٢٠٢٧", "صور ٢٠٢٧"),
            ("اسمه خطة", "خطة"),
            ("تقرير نهائي", "تقرير نهائي"),
        ] {
            assert_eq!(
                read(Asked::Name, said, &[]),
                Some(Slot::Name(want.to_owned())),
                "{said}"
            );
        }
    }

    /// How many, in digits and in the words the plan tables already hold.
    #[test]
    fn a_count_is_a_number() {
        for (said, want) in [
            ("٣", 3),
            ("3", 3),
            ("٣ ملفات", 3),
            ("تلاتة", 3),
            ("ملفين", 2),
        ] {
            assert_eq!(
                read(Asked::Count, said, &[]),
                Some(Slot::Count(want)),
                "{said}"
            );
        }
        assert_eq!(read(Asked::Count, "مش عارف", &[]), None);
    }

    /// Which one, by its number or by its name, out of the list the question showed.
    #[test]
    fn a_choice_is_one_of_the_ones_offered() {
        let offered = vec![
            "الصور".to_owned(),
            "الفيديوهات".to_owned(),
            "المستندات".to_owned(),
        ];
        for (said, want) in [("التاني", 1), ("٢", 1), ("الفيديوهات", 1), ("الاول", 0)]
        {
            assert_eq!(
                read(Asked::Which, said, &offered),
                Some(Slot::Picked(want)),
                "{said}"
            );
        }
        // A choice that was never offered is not a choice.
        assert_eq!(read(Asked::Which, "الخامس", &offered), None);
    }

    /// A no is a no, whatever the question was.
    #[test]
    fn a_refusal_stops_the_question() {
        for said in ["بلاش", "لا", "سيبها", "متعملش"] {
            assert_eq!(
                read(Asked::Destination, said, &[]),
                Some(Slot::Refused),
                "{said}"
            );
        }
    }

    /// An answer that is itself a command is not an answer: «امسح الصور» is a sentence, and the
    /// reader should get it, not this.
    #[test]
    fn a_command_is_not_an_answer() {
        assert_eq!(read(Asked::Destination, "امسح الصور", &[]), None);
        assert_eq!(
            read(Asked::Destination, "انقل الملفات للديسكتوب", &[]),
            None
        );
    }

    /// Nothing said is nothing to read.
    #[test]
    fn an_empty_answer_is_none() {
        assert_eq!(read(Asked::Destination, "  ", &[]), None);
        assert_eq!(read(Asked::Name, "", &[]), None);
    }
}
