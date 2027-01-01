// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! What "بسيط" knows beyond the folder it is standing in: a knowledge base of short entries, kept
//! as data (`kb/**/*.tsv`, packed into the executable) and grown by what the user teaches it.
//!
//! Nothing here asks a model or a network. An entry is four columns — the words it answers to, the
//! question, the answer, and why it is there — and a lookup is a walk over an index built once.
//! The rule is the same as everywhere else in this crate: an answer that is not the answer is
//! worse than saying "I don't know", so a lookup that is not sure enough says nothing.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use crate::registry::normalise;

/// The entries that travel with the program, packed from `kb/` at build time.
const SHIPPED: &str = include_str!(concat!(env!("OUT_DIR"), "/kb.tsv"));

/// How many words of a question have to land on an entry before it answers: one word is a guess,
/// two are a subject.
const ENOUGH: u32 = 2;

/// One entry: what it answers to, what it says, and why it is there.
struct Entry {
    /// The words the question has to hold.
    keys: Vec<String>,
    /// The question it answers, when it was learned as a pair. Empty for a fact.
    question: String,
    /// What it says.
    answer: String,
    /// Why it is there: a corpus question, a request, a fact that stops a wrong change, or the
    /// user teaching it.
    reason: String,
    /// Taught by the user: it outranks anything shipped, because his words are the ones that
    /// matter here.
    learned: bool,
}

/// The entries and the index over them.
struct Kb {
    entries: Vec<Entry>,
    index: HashMap<String, Vec<usize>>,
}

impl Kb {
    /// The shipped entries and the user's own, in one index.
    fn load() -> Self {
        let mut kb = Self {
            entries: Vec::new(),
            index: HashMap::new(),
        };
        for line in SHIPPED.lines() {
            kb.push(Entry::parse(line, false));
        }
        if let Some(path) = learned_path()
            && let Ok(text) = std::fs::read_to_string(path)
        {
            for line in text.lines() {
                if line.trim().is_empty() {
                    continue;
                }
                kb.push(Entry::parse(line, true));
            }
        }
        kb
    }

    /// Adds an entry and the words it answers to.
    fn push(&mut self, entry: Entry) {
        let at = self.entries.len();
        for key in &entry.keys {
            self.index.entry(key.clone()).or_default().push(at);
        }
        self.entries.push(entry);
    }

    /// The entry a question lands on, when it lands on one clearly enough.
    fn find(&self, text: &str) -> Option<&Entry> {
        let words = words_of(text);
        if words.is_empty() {
            return None;
        }
        let mut scored: HashMap<usize, u32> = HashMap::new();
        for word in &words {
            if let Some(at) = self.index.get(word) {
                for id in at {
                    *scored.entry(*id).or_default() += 1;
                }
            }
        }
        let (id, score) = scored
            .into_iter()
            .max_by_key(|(id, score)| (u32::from(self.entries[*id].learned), *score))?;
        // A learned entry the user taught is his answer even on one word; a shipped one needs the
        // subject to land, or it is a guess.
        if score >= ENOUGH || (self.entries[id].learned && score >= 1) {
            return Some(&self.entries[id]);
        }
        None
    }
}

impl Entry {
    /// One line of the file: `words \t question \t answer \t reason`.
    fn parse(line: &str, learned: bool) -> Self {
        let mut parts = line.split('\t');
        let written: Vec<String> = parts
            .next()
            .unwrap_or_default()
            .split(',')
            .map(|key| normalise(key.trim()))
            .filter(|key| !key.is_empty())
            .collect();
        let question = parts.next().unwrap_or_default().trim().to_owned();
        let answer = parts.next().unwrap_or_default().trim().to_owned();
        let reason = parts.next().unwrap_or_default().trim().to_owned();
        // The words it answers to are the ones written for it and the words of its own question:
        // a question asked in other words still lands on it.
        let mut keys = written;
        for word in words_of(&question) {
            if !keys.contains(&word) {
                keys.push(word);
            }
        }
        Self {
            keys,
            question,
            answer,
            reason,
            learned,
        }
    }

    /// The line it is written as.
    fn line(&self) -> String {
        format!(
            "{}\t{}\t{}\t{}",
            self.keys.join(","),
            self.question,
            self.answer,
            self.reason
        )
    }
}

/// The index, built the first time something asks, and kept for the run.
fn kb() -> &'static Mutex<Kb> {
    static KB: OnceLock<Mutex<Kb>> = OnceLock::new();
    KB.get_or_init(|| Mutex::new(Kb::load()))
}

/// Where the tests keep their entries, so a run never writes into the real file and never reads
/// what an earlier run left there.
static LEARNED_FOR_TEST: OnceLock<PathBuf> = OnceLock::new();

/// Points the learned file somewhere else, for a test.
#[cfg(test)]
pub(crate) fn learn_into(path: PathBuf) {
    let _ = LEARNED_FOR_TEST.set(path);
}

/// The file the user's own entries are kept in: beside the settings, under his profile.
pub fn learned_path() -> Option<PathBuf> {
    if let Some(path) = LEARNED_FOR_TEST.get() {
        return Some(path.clone());
    }
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(base.join("Atheer").join("basit-learned.tsv"))
}

/// The words that carry no subject: they are in every other sentence, so they never decide which
/// entry answers, and a question made only of them is answered with nothing.
const STOP: [&str; 30] = [
    "في", "من", "علي", "على", "الي", "عن", "مع", "هل", "ايه", "إيه", "ازاي", "إزاي", "كام", "ولا",
    "او", "أو", "و", "ان", "إن", "انا", "هو", "هي", "يا", "ده", "دي", "دا", "the", "is", "a", "of",
];

/// The words a sentence is looked up by: the ones that say what it is about.
fn words_of(text: &str) -> Vec<String> {
    normalise(text)
        .split(|ch: char| !ch.is_alphanumeric() && ch != '_')
        .filter(|word| word.chars().count() > 1 && !STOP.contains(word))
        .map(str::to_owned)
        .collect()
}

/// The answer to `text` from the knowledge base, or `None` when it does not know: the caller then
/// does whatever it did before, so nothing that works today changes.
pub fn answer(text: &str, last_question: Option<&str>) -> Option<String> {
    if let Some(said) = teach(text, last_question) {
        return Some(said);
    }
    let kb = kb().lock().ok()?;
    kb.find(text).map(|entry| entry.answer.clone())
}

/// The words that open a teaching order.
const TEACH: [&str; 6] = [
    "اتعلم",
    "تعلم",
    "خزن القاعده",
    "خزن القاعدة",
    "سجل القاعده",
    "سجل القاعدة",
];

/// Handles "اتعلم إن …" and says what it did. Three shapes, in the order they are tried: a pair
/// written with `=`, the answer to the question just asked, and a fact standing on its own.
fn teach(text: &str, last_question: Option<&str>) -> Option<String> {
    // The order is read off the text as it was written: what he teaches is kept in his own words,
    // not folded into the spelling the index uses.
    let raw = text.trim();
    let lower = raw.to_lowercase();
    let rest = TEACH.iter().find_map(|word| {
        lower
            .starts_with(word)
            .then(|| raw.get(word.len()..))
            .flatten()
    })?;
    let body = rest.trim();
    let body = ["ان", "إن", "أن"]
        .iter()
        .find_map(|lead| body.strip_prefix(lead))
        .unwrap_or(body)
        .trim();
    if body.is_empty() {
        return Some(
            "أتعلّم إيه؟ اكتب: اتعلم إن <السؤال> = <الجواب>، أو اسألني الأول وبعدين قول: اتعلم إن <الجواب>."
                .to_owned(),
        );
    }
    let (question, answer) = match body.split_once('=') {
        Some((question, answer)) => (question.trim().to_owned(), answer.trim().to_owned()),
        None => match last_question {
            Some(question) => (question.to_owned(), body.to_owned()),
            // A fact with no question: it answers to its own words, and says itself.
            None => (String::new(), body.to_owned()),
        },
    };
    if answer.is_empty() {
        return Some("الجواب فاضي. اكتب: اتعلم إن <السؤال> = <الجواب>.".to_owned());
    }
    let entry = Entry {
        keys: words_of(&format!("{question} {answer}")),
        question: question.clone(),
        answer: answer.clone(),
        reason: "تعلّم من المستخدم".to_owned(),
        learned: true,
    };
    let mut kb = kb().lock().ok()?;
    if let Some(path) = learned_path() {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let mut line = entry.line();
        line.push('\n');
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
        {
            use std::io::Write as _;
            let _ = file.write_all(line.as_bytes());
        }
    }
    let said = if question.is_empty() {
        format!("تمام، اتعلمت. هفتكر: {answer}")
    } else {
        format!("تمام، اتعلمت. {question} → {answer}")
    };
    kb.push(entry);
    Some(said)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One learned file for the whole test run, in a folder of its own.
    fn sandbox() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            let dir = std::env::temp_dir().join(format!("atheer-kb-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("a temp folder");
            learn_into(dir.join("learned.tsv"));
        });
    }

    #[test]
    fn the_shipped_entries_answer_their_own_questions() {
        sandbox();
        let said = answer("إزاي أعرف خدمة شغالة ولا لأ", None).expect("the services entry");
        assert!(said.contains("sc query"), "{said}");
    }

    #[test]
    fn a_question_it_does_not_know_answers_nothing() {
        sandbox();
        assert!(answer("إيه أحسن نوع سمك في السوق", None).is_none());
        assert!(answer("كام الساعة", None).is_none());
    }

    #[test]
    fn a_teaching_order_with_an_equals_sign_stores_the_pair() {
        sandbox();
        let said = teach(
            "اتعلم إن الشغل بيبدأ الساعة تسعة = الشغل بيبدأ ٩ الصبح",
            None,
        )
        .expect("an answer");
        assert!(said.contains("اتعلمت"), "{said}");
        assert!(answer("الشغل بيبدأ الساعة كام", None).is_some());
    }

    #[test]
    fn a_teaching_order_without_a_question_asks_one() {
        sandbox();
        let said = teach("اتعلم إن", None).expect("an answer");
        assert!(said.contains("أتعلّم إيه"), "{said}");
    }

    #[test]
    fn a_fact_with_no_question_is_still_answered() {
        sandbox();
        let said = teach("اتعلم إن الورشة بتفتح الصبح", None).expect("an answer");
        assert!(said.contains("الورشة"), "{said}");
        assert!(answer("الورشة بتفتح إمتى", None).is_some());
    }
}
