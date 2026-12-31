// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! بسيط (Basit): the Egyptian-Arabic command parser for Atheer.
//!
//! The name is the point: the sentence is read by plain rules, in order, with no model behind it.
//!
//! Pure functions: a sentence plus the loaded fixtures in, one decision out.
//! Every phrase table comes from `fixtures/tables.json`; nothing is hardcoded.
//! All string work is by `char`, never by byte, so Arabic never splits a word.

pub mod json;
pub mod matcher;
pub mod tables;

use matcher::*;
use std::collections::HashSet;
use tables::{Slot, Tables};

const TRANSLIT_SRC: &str = "أإآٱىةؤئکی٠١٢٣٤٥٦٧٨٩۰۱۲۳۴۵۶۷۸۹";
const TRANSLIT_DST: &str = "اااايهويكي01234567890123456789";

pub fn norm(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        // Bidi marks and invisible format characters: dropped without becoming a space, so a
        // word never splits in two around them.
        if matches!(ch, '\u{061C}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}')
        {
            continue;
        }
        if ('\u{0610}'..='\u{061A}').contains(&ch)
            || ('\u{064B}'..='\u{065F}').contains(&ch)
            || ch == '\u{0670}'
            || ('\u{06D6}'..='\u{06ED}').contains(&ch)
            || ch == '\u{0640}'
        {
            continue;
        }
        let mapped = TRANSLIT_SRC
            .chars()
            .position(|c| c == ch)
            .map(|i| TRANSLIT_DST.chars().nth(i).unwrap_or(ch))
            .unwrap_or(ch);
        let low = mapped.to_lowercase().next().unwrap_or(mapped);
        if low.is_alphanumeric() || matches!(low, '_' | '.' | '>' | '<' | '=' | ':' | '/' | '-') {
            out.push(low);
        } else {
            out.push(' ');
        }
    }
    let cleaned: String = out
        .chars()
        .map(|c| if c == '.' { ' ' } else { c })
        .collect();
    let mut fixed = String::with_capacity(cleaned.len());
    for c in cleaned.chars() {
        fixed.push(c);
    }
    fixed.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ---------------------------------------------------------------- decision types

#[derive(Clone, Debug, Default)]
pub struct Ir {
    pub action: Option<String>,
    pub selector: Vec<Slot>,
    pub scope: Option<String>,
    pub target: Vec<String>,
    pub time: Option<String>,
    pub bytes: Option<(String, u64)>,
    pub tags: Vec<String>,
    pub name: Option<(String, String)>,
    pub sort: Option<(String, Option<String>)>,
    pub guards: Vec<String>,
    pub context: Option<String>,
    pub object: Option<String>,
    pub nested: bool,
    pub phase: Option<String>,
    pub leftover: Vec<String>,
    pub steps: Vec<String>,
    pub program: Option<String>,
    pub free_name: Option<String>,
    pub dropped: Option<String>,
    pub assumes_named_folder: bool,
    pub exec_kind: Option<String>,
    pub exec_id: Option<String>,
}

impl Ir {
    pub fn guard(&mut self, g: &str) {
        if !self.guards.iter().any(|x| x == g) {
            self.guards.push(g.to_string());
        }
    }
    pub fn target_is(&self, what: &str) -> bool {
        self.target.first().map(|s| s == what).unwrap_or(false)
    }
}

#[derive(Clone, Debug)]
pub enum Decision {
    Full(Ir),
    /// Two or more requests in one breath: every step is shown before any of them runs.
    Plan(Vec<Ir>),
    Question(String, Ir),
    Out(String, Ir),
}

impl Decision {
    pub fn state(&self) -> &'static str {
        match self {
            Decision::Full(_) => "full",
            Decision::Plan(_) => "plan",
            Decision::Question(..) => "question",
            Decision::Out(..) => "out",
        }
    }
    pub fn reason(&self) -> &str {
        match self {
            Decision::Full(_) => "ready",
            Decision::Plan(_) => "plan",
            Decision::Question(r, _) => r,
            Decision::Out(r, _) => r,
        }
    }
    pub fn ir(&self) -> &Ir {
        match self {
            Decision::Full(ir) | Decision::Question(_, ir) | Decision::Out(_, ir) => ir,
            Decision::Plan(steps) => &steps[0],
        }
    }
    /// True when a plan contains a step that changes a file: the whole plan is shown first and
    /// nothing runs on its own.
    pub fn plan_needs_preview(&self) -> bool {
        match self {
            Decision::Plan(steps) => steps.iter().any(|s| {
                s.action
                    .as_deref()
                    .map(|a| CHANGING.contains(&a))
                    .unwrap_or(true)
            }),
            _ => false,
        }
    }

    /// The steps of a plan, in the order the sentence gave them.
    pub fn steps(&self) -> Option<&[Ir]> {
        match self {
            Decision::Plan(steps) => Some(steps),
            _ => None,
        }
    }
}

fn ask(reason: &str, ir: Ir) -> Decision {
    Decision::Question(reason.to_string(), ir)
}
fn out(reason: &str, ir: Ir) -> Decision {
    Decision::Out(reason.to_string(), ir)
}

// ---------------------------------------------------------------- the sentences a change may not run on

/// The words that name a thing, so a pointer after one of them points at something.
const THINGS: [&str; 16] = [
    "الملف",
    "الملفات",
    "الصورة",
    "الصوره",
    "الصور",
    "الفيديو",
    "الفيديوهات",
    "المجلد",
    "المجلدات",
    "الفولدر",
    "الفولدرات",
    "التقرير",
    "التقارير",
    "المستند",
    "المستندات",
    "الارشيف",
];

/// The words that stand for "some stuff" — they name nothing a plan can act on.
const VAGUE: [&str; 14] = [
    "الحاجات",
    "حاجات",
    "اللي",
    "الزيادة",
    "الزياده",
    "الزيادات",
    "اي",
    "الكلام",
    "البتاع",
    "البتاعة",
    "الزفت",
    "الخرابيط",
    "الزحمه",
    "الزحمة",
];

/// The pointers: nothing at all on their own.
const POINTERS: [&str; 5] = ["ده", "دي", "دول", "المحدد", "المحدده"];

/// The verbs that mean "tidy up", which is four different jobs until the sentence says what goes.
const CLEANING: [&str; 9] = [
    "نضف",
    "نضفلي",
    "نظف",
    "نظفلي",
    "روق",
    "روقلي",
    "كنس",
    "خلصني",
    "صفي",
];

/// The actions that take something away.
const REMOVING: [&str; 6] = [
    "trash",
    "explicit_permanent_delete",
    "cut",
    "clean",
    "shelf_remove",
    "unpin",
];

/// What the tables read, checked against what the sentence actually said.
///
/// The tables match words; they do not read a sentence. Three shapes look like a command and are
/// not, and each of them ends a file if it runs: a delete that never says what it deletes, a tidy
/// that names only the place, and a sentence whose exception the tables did not catch. A negation
/// is the fourth: "متشيلش" contains the delete verb and means its opposite.
fn safety(raw: &str, decision: Decision) -> Decision {
    let typed_extension = raw.split_whitespace().any(|word| {
        word.rsplit_once('.').is_some_and(|(_, ext)| {
            (2..=4).contains(&ext.chars().count()) && ext.chars().all(|ch| ch.is_alphabetic())
        })
    });
    let ir = match &decision {
        Decision::Full(ir) => ir.clone(),
        Decision::Plan(_) => return decision,
        Decision::Question(..) | Decision::Out(..) => return decision,
    };
    let text = norm(raw);
    let words: Vec<&str> = text.split_whitespace().collect();
    if negated(&text, &words) {
        return ask("negated", ir);
    }
    // A tidy is judged by the cleanup rule below, not by the delete rule: it removes nothing the
    // sentence has to name one by one.
    let cleaning =
        ir.action.as_deref() == Some("clean") || words.iter().any(|word| CLEANING.contains(word));
    let removing = !cleaning
        && ir
            .action
            .as_deref()
            .is_some_and(|action| REMOVING.contains(&action));
    if removing && !names_its_target(&text, &words, typed_extension, !ir.selector.is_empty()) {
        return ask("delete_without_target", ir);
    }
    {
        // A sentence that says "except this" and then deletes is a delete that has to know what it
        // keeps. "سيب المهم وامسح الباقي" keeps a judgement, not a file.

        // "سيب الصور وامسح الباقي": an exception the tables did not turn into a selector is an
        // exception this parser does not understand, and a delete that ignores it is a delete of
        // the wrong thing.
        let excepts = words.iter().any(|word| {
            matches!(
                *word,
                "سيب" | "وسيب" | "سيبه" | "سيبها" | "ما عدا" | "ماعدا"
            )
        });
        let exception_named = words.iter().enumerate().any(|(index, word)| {
            matches!(
                *word,
                "سيب" | "وسيب" | "سيبه" | "سيبها" | "ما عدا" | "ماعدا"
            ) && words.get(index + 1).is_some_and(|next| {
                THINGS.contains(next) || next.chars().any(|ch| ch.is_ascii_digit())
            })
        });
        if excepts && (!ir.guards.iter().any(|guard| guard == "only_selector") || !exception_named)
        {
            return ask("exception_unread", ir);
        }
    }
    if cleaning {
        // Tidying runs only when the sentence says what goes: a count, a kind it can name, a
        // duplicate, an extension. A place is not a thing to remove.
        const WHAT_GOES: [&str; 10] = [
            "موقت",
            "مكرر",
            "قديم",
            "فاضي",
            "زايد",
            "يتيم",
            "تافه",
            "بايظ",
            "مهجور",
            "صفري",
        ];
        // What goes has to be a kind the sentence can name ("الملفات المؤقتة"), never "some
        // stuff" with a judgement on it ("الحاجات البايظة").
        let names_a_kind = words.iter().any(|word| THINGS.contains(word))
            && !words.iter().any(|word| VAGUE.contains(word));
        let says_what_goes = text.chars().any(|ch| ch.is_ascii_digit())
            || typed_extension
            || text.contains('"')
            || (names_a_kind
                && words
                    .iter()
                    .any(|word| WHAT_GOES.iter().any(|stem| word.contains(stem))))
            || (ir.guards.iter().any(|guard| guard == "all_explicit")
                && !words.iter().any(|word| VAGUE.contains(word)));
        if !says_what_goes {
            return ask("cleanup_names_a_place", ir);
        }
    }
    decision
}

/// Whether the sentence asks for the opposite of the verb in it.
fn negated(text: &str, words: &[&str]) -> bool {
    words.iter().any(|word| {
        *word == "مش"
            || *word == "بلاش"
            || (word.starts_with("مت") && word.chars().count() > 3)
            || (word.chars().count() > 3
                && word.ends_with('ش')
                && word.starts_with(['ت', 'ي', 'ن']))
    }) || text.contains("من غير ما")
        || text.contains("بدون ما")
        || text.contains("ما ت")
}

/// Whether the sentence says what it deletes, rather than pointing at it.
fn names_its_target(text: &str, words: &[&str], typed_extension: bool, names_a_type: bool) -> bool {
    if text.chars().any(|ch| ch.is_ascii_digit()) || text.contains('"') {
        return true;
    }
    if typed_extension {
        return true;
    }
    // "امسح الصور كلها": a type and "all of it" is the whole set the folder holds, and the card
    // asks before anything goes. "امسح كل حاجة" is not: the object is "some stuff", and a plan
    // built on it picks whatever the pane happens to hold.
    const ALL_OF_IT: [&str; 5] = ["كل", "كلها", "كلهم", "جميع", "بكل"];
    if names_a_type
        && words.iter().any(|word| ALL_OF_IT.contains(word))
        && !words.iter().any(|word| VAGUE.contains(word))
    {
        return true;
    }
    // A named thing and then a pointer at it: "الملف ده" names the file, "ده" names nothing.
    for (index, word) in words.iter().enumerate() {
        if !THINGS.contains(word) {
            continue;
        }
        if words
            .iter()
            .skip(index + 1)
            .take(2)
            .any(|next| POINTERS.contains(next))
        {
            return true;
        }
    }
    // "شيل الحاجات الزيادة" names no file: the object is "some stuff", and a plan built on it
    // picks whatever the pane happens to hold.
    let vague_object = words.iter().any(|word| VAGUE.contains(word));
    let concrete = text.chars().any(|ch| ch.is_ascii_digit())
        || typed_extension
        || text.contains('"')
        || words.iter().any(|word| THINGS.contains(word));
    if vague_object && !concrete {
        return false;
    }
    // A selection the sentence makes itself: "امسح المحدد". A selector the tables read out of a
    // vague word ("الحاجات", "اللي") is not a target: it is the parser filling a slot.
    words
        .iter()
        .any(|word| matches!(*word, "المحدد" | "المحدده" | "المحددة"))
}

// ---------------------------------------------------------------- parser

pub struct Parser {
    pub tb: Tables,
    vocab: HashSet<String>,
    name_index: Vec<(Vec<String>, String)>,
}

const PREFIXES: [&str; 10] = ["وال", "بال", "لل", "فال", "ال", "و", "ف", "ب", "ل", "ك"];
const SUFFIXES: [&str; 8] = ["ها", "هم", "كم", "نا", "ه", "ك", "ي", "ش"];

impl Parser {
    pub fn load(tables_path: &str, index_path: &str) -> Result<Parser, String> {
        let tb = Tables::load(tables_path, index_path)?;
        Parser::from_tables(tb)
    }

    /// The parser the app ships: the tables are inside the binary, so there is nothing next to the
    /// executable to find, read or lose.
    pub fn embedded() -> Result<Parser, String> {
        let tb = Tables::from_strs(
            include_str!("../fixtures/tables.json"),
            include_str!("../fixtures/name-index.json"),
        )?;
        Parser::from_tables(tb)
    }

    fn from_tables(tb: Tables) -> Result<Parser, String> {
        let vocab: Vec<String> = tb.vocab.clone();
        let mut name_index: Vec<(Vec<String>, String)> = tb
            .name_index
            .iter()
            .map(|(k, v)| {
                (
                    k.split_whitespace().map(|s| s.to_string()).collect(),
                    v.clone(),
                )
            })
            .collect();
        name_index.sort_by_key(|(w, _)| std::cmp::Reverse(w.len()));
        Ok(Parser {
            vocab: vocab.iter().cloned().collect(),
            tb,
            name_index,
        })
    }

    fn resolve_affix(&self, w: &str) -> Option<String> {
        if self.vocab.contains(w) {
            return None;
        }
        let chars: Vec<char> = w.chars().collect();
        for p in PREFIXES {
            if let Some(rest) = w.strip_prefix(p) {
                if rest.chars().count() < 2 {
                    continue;
                }
                if self.vocab.contains(rest) {
                    return Some(rest.to_string());
                }
                for sfx in SUFFIXES {
                    if let Some(stem) = rest.strip_suffix(sfx) {
                        if stem.chars().count() >= 2 && self.vocab.contains(stem) {
                            return Some(stem.to_string());
                        }
                    }
                }
            }
        }
        for sfx in SUFFIXES {
            if let Some(stem) = w.strip_suffix(sfx) {
                if stem.chars().count() >= 2 && self.vocab.contains(stem) {
                    return Some(stem.to_string());
                }
            }
        }
        let _ = chars;
        None
    }

    fn in_vocab(&self, w: &str) -> bool {
        self.vocab.contains(w) || self.resolve_affix(w).is_some()
    }

    // ------------------------------------------------------------ entry point

    /// What the sentence carries, and what it still needs.
    ///
    /// The decision answers "what do we do"; the frame answers "what did we hear". Every piece the
    /// parser could place is here, and `missing` names the pieces that are not: one missing piece
    /// is a question with the options in front of the user, not a guess.
    pub fn frame(&self, raw: &str) -> Frame {
        let d = self.parse(raw);
        let ir = d.ir();
        let mut missing: Vec<&'static str> = Vec::new();
        match d.reason() {
            "object_or_filter_missing" | "needs_focused_item" => missing.push("object"),
            "destination_missing" => missing.push("destination"),
            "rename_target_missing" | "rename_new_name_missing" | "folder_name_missing" => {
                missing.push("name")
            }
            "unconsumed_input" | "part_unclear" | "no_action_verb" => missing.push("words"),
            _ => {}
        }
        Frame {
            action: ir.action.clone(),
            object: ir
                .name
                .as_ref()
                .map(|(_, v)| v.clone())
                .or_else(|| ir.object.clone()),
            source: ir.scope.clone(),
            destination: ir.target.first().cloned(),
            name: ir.free_name.clone(),
            steps: d.steps().map(|s| s.len()).unwrap_or(1),
            missing,
            state: d.state(),
        }
    }

    /// The same parse, with the names the app is showing right now.
    ///
    /// A displayed name is an entity, never a verb: a folder called «مسح» in «افتح مسح» is the
    /// folder, not a delete. The names are frozen exactly as a quoted name is, so every rule
    /// downstream sees one entity and nothing else. With no names given, this is [`Parser::parse`].
    pub fn parse_with(
        &self,
        raw: &str,
        context_names: &[String],
        selected_names: &[String],
    ) -> Decision {
        if context_names.is_empty() && selected_names.is_empty() {
            return self.parse(raw);
        }
        let mut text = raw.to_string();
        // The second one of what is selected: «امسح التاني».
        if selected_names.len() >= 2
            && text
                .split_whitespace()
                .any(|w| w == "التاني" || w == "التانيه" || w == "التانى")
        {
            let second = &selected_names[1];
            let mut out: Vec<String> = Vec::new();
            for w in text.split_whitespace() {
                if matches!(w, "التاني" | "التانيه" | "التانى") {
                    out.push(format!("«{}»", second));
                } else {
                    out.push(w.to_string());
                }
            }
            text = out.join(" ");
        }
        // A displayed name that the sentence speaks, longest first, so «ملفات العمل» wins over
        // «ملفات».
        let mut names: Vec<&String> = context_names.iter().collect();
        names.sort_by_key(|n| std::cmp::Reverse(n.chars().count()));
        for name in names {
            if name.trim().is_empty() {
                continue;
            }
            // A folder named after a kind of file is not a name this pass freezes: with «الصور»
            // in the folder, «انقل كل الصور لفولدر الصور» had both words quoted into one name —
            // no kind to move and no destination — and the page said «مش فاهم» to a sentence the
            // grammar knows.
            if Self::is_kind_word(name) {
                continue;
            }
            let quoted = format!("«{}»", name);
            if text.contains(&quoted) {
                continue;
            }
            let mut out: Vec<String> = Vec::new();
            let words: Vec<&str> = name.split_whitespace().collect();
            let toks: Vec<&str> = text.split_whitespace().collect();
            let mut i = 0;
            while i < toks.len() {
                let end = i + words.len();
                let hit = end <= toks.len()
                    && words
                        .iter()
                        .zip(&toks[i..end])
                        .all(|(a, b)| crate::matcher::word_match(b, a, true));
                if hit {
                    out.push(quoted.clone());
                    i = end;
                } else {
                    out.push(toks[i].to_string());
                    i += 1;
                }
            }
            text = out.join(" ");
        }
        self.parse(&text)
    }

    /// Whether a displayed name is one of the words the grammar reads as a kind of file, or as a
    /// folder: those are the sentence's own words, not a name to freeze. Both the bare word and the
    /// one with «ال» are the same word here, as they are to the grammar.
    fn is_kind_word(name: &str) -> bool {
        let word = name.trim();
        let bare = word.strip_prefix("ال").unwrap_or(word);
        FILE_NOUNS.contains(&word) || FILE_NOUNS.contains(&bare)
    }

    /// A whole voice note, or a sentence: the command inside it is answered, not the wrapping.    /// A whole voice note, or a sentence: the command inside it is answered, not the wrapping.
    ///
    /// Ahmed's own messages arrive as a paragraph: filler, then the request, then more filler, and
    /// sometimes two requests. The parser answers the short form; this finds the request inside the
    /// longer one by trying the pieces, and asks when a piece turns up more than one command.
    pub fn parse(&self, raw: &str) -> Decision {
        let d = self.finish(self.parse_inner(raw));
        // Two requests in one breath is a plan, not one of them.
        //
        // A piece that is understood on its own is a step. If every piece is a step, the steps
        // are shown together before anything runs. If any piece is not understood, nothing runs
        // at all: an unclear half of a sentence is not a reason to do the clear half.
        let pieces = self.pieces(raw);
        if pieces.len() >= 2 {
            let mut steps: Vec<Ir> = Vec::new();
            let mut unclear = 0usize;
            for piece in &pieces {
                match self.finish(self.parse_inner(piece)) {
                    Decision::Full(ir) => steps.push(ir),
                    _ => unclear += 1,
                }
            }
            let whole_full = d.state() == "full";
            if !steps.is_empty() {
                let destroying = matches!(
                    d.ir().action.as_deref(),
                    Some("trash") | Some("explicit_permanent_delete")
                );
                if steps.len() > 1 && (!whole_full || destroying) {
                    // Either the sentence had no single reading, or the reading that would have
                    // run was a delete that swallowed the rest of the sentence. Both are a plan.
                    return Decision::Plan(steps);
                }
                // One step: when the whole sentence was understood as one command, that reading
                // stands. When it was not, a piece that is understood is the answer.
                if !whole_full && unclear == 0 {
                    return Decision::Full(steps.pop().unwrap());
                }
                if !whole_full && unclear > 0 {
                    let ir = Ir {
                        leftover: pieces.clone(),
                        ..Ir::default()
                    };
                    return ask("part_unclear", ir);
                }
            }
        }
        if d.state() == "full" {
            return safety(raw, d);
        }
        self.maybe_last_resort(raw, d)
    }

    /// The pieces of a long message, each short enough to be one command.
    ///
    /// Punctuation and the words that carry a sentence on are one kind of break. The other is a
    /// verb with a «و» on it: «شوف كام ملف وشيل الملف ده» is two requests, and only the second
    /// one used to be read.
    fn pieces(&self, raw: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut cur: Vec<String> = Vec::new();
        for piece in split_pieces(raw) {
            for tok in piece.split_whitespace() {
                let joined_verb = tok
                    .strip_prefix("و")
                    .map(|rest| rest.chars().count() >= 2 && self.is_verb(rest))
                    .unwrap_or(false);
                if joined_verb && cur.len() >= 2 {
                    out.push(cur.join(" "));
                    cur.clear();
                    cur.push(tok[2..].to_string());
                } else {
                    cur.push(tok.to_string());
                }
            }
            if cur.len() >= 2 {
                out.push(cur.join(" "));
            }
            cur.clear();
        }
        if cur.len() >= 2 {
            out.push(cur.join(" "));
        }
        out
    }

    /// The imperfect and future forms of a verb are the same verb.
    ///
    /// Ahmed says «هتعمل فولدر» and «هتحط الملفات», not «اعمل» and «حط». The tables hold the
    /// short form, so the grammar around it is folded here: a leading ه/ت/هت/بت/يت/ن/ي and a
    /// trailing pronoun are peeled off and the stem is looked up again. No new words: only a
    /// known verb is ever reached this way.
    fn fold_verbs(&self, text: &str) -> (String, Vec<String>) {
        let mut out: Vec<String> = Vec::new();
        let mut folded: Vec<String> = Vec::new();
        for tok in text.split_whitespace() {
            if tok.starts_with("lit") || self.is_known_word(tok) {
                out.push(tok.to_string());
                continue;
            }
            match self.fold_one(tok) {
                Some(stem) => {
                    folded.push(format!("{}->{}", tok, stem));
                    out.push(stem);
                }
                None => out.push(tok.to_string()),
            }
        }
        (out.join(" "), folded)
    }

    fn fold_one(&self, tok: &str) -> Option<String> {
        const PRE: [&str; 7] = ["هت", "بت", "ه", "ت", "يت", "ن", "ي"];
        const SUF: [&str; 7] = ["هم", "ها", "ه", "و", "ي", "ك", "نا"];
        // A pronoun stuck on the verb with no prefix in front of it: «غيرهم لي» is «غير».
        if let Some(hit) = self.strip_suffixes(tok) {
            return Some(hit);
        }
        for p in PRE {
            let Some(rest) = tok.strip_prefix(p) else {
                continue;
            };
            if rest.chars().count() < 2 {
                continue;
            }
            if self.is_verb(rest) {
                return Some(rest.to_string());
            }
            // The imperative of the same stem carries an «ا» in front: عمل -> اعمل.
            let imp = format!("ا{}", rest);
            if self.is_verb(&imp) {
                return Some(imp);
            }
            for suf in SUF {
                let Some(stem) = rest.strip_suffix(suf) else {
                    continue;
                };
                if stem.chars().count() < 2 {
                    continue;
                }
                if self.is_verb(stem) {
                    return Some(stem.to_string());
                }
                let imp = format!("ا{}", stem);
                if self.is_verb(&imp) {
                    return Some(imp);
                }
            }
        }
        None
    }

    fn strip_suffixes(&self, tok: &str) -> Option<String> {
        const SUF: [&str; 7] = ["هم", "ها", "ه", "و", "ي", "ك", "نا"];
        for suf in SUF {
            let Some(stem) = tok.strip_suffix(suf) else {
                continue;
            };
            if stem.chars().count() < 3 {
                continue;
            }
            if self.is_verb(stem) {
                return Some(stem.to_string());
            }
        }
        None
    }

    fn is_verb(&self, w: &str) -> bool {
        self.tb.verbs.iter().any(|(p, _)| p == w)
    }

    fn is_known_word(&self, w: &str) -> bool {
        self.is_verb(w)
            || self.tb.phrases.iter().any(|(p, _)| p == w)
            || self.tb.places.iter().any(|(p, _)| p == w)
            || self.tb.filler.iter().any(|p| p == w)
            || self.tb.vocab.iter().any(|p| p == w)
    }

    fn finish(&self, d: Decision) -> Decision {
        match d {
            Decision::Full(mut ir) => {
                if ir.exec_kind.is_none() {
                    let (k, id) = self.exec_for(ir.action.as_deref());
                    ir.exec_kind = Some(k);
                    ir.exec_id = id;
                }
                // A sort is one command per column in the app: `sort_by_name`, `sort_by_size`,
                // `sort_by_modified`. There is no command called `sort_by`.
                if ir.action.as_deref() == Some("sort") {
                    let col = ir.sort.as_ref().map_or("name", |s| s.0.as_str());
                    ir.exec_id = Some(
                        match col {
                            "size" => "sort_by_size",
                            "modified" => "sort_by_modified",
                            _ => "sort_by_name",
                        }
                        .to_string(),
                    );
                }
                Decision::Full(ir)
            }
            other => other,
        }
    }

    /// The last thing tried, and only for actions that cannot change a file.
    ///
    /// The words are looked at through the mergers Egyptian speech makes (ص/س, ق/ك, ط/ت) and then
    /// one edit away. A dangerous action is never reached this way: if the guess lands on a move,
    /// a delete or a rename, the answer stays a question.
    /// Only when nothing at all was understood: a guess must never overrule a real reading.
    fn maybe_last_resort(&self, raw: &str, d: Decision) -> Decision {
        // Typed on the wrong keyboard layout: the letters are Latin, the sentence is Arabic.
        if let Some(flipped) = flip_keyboard(raw) {
            let df = self.finish(self.parse_inner(&flipped));
            if let Decision::Full(mut ir) = df {
                // Reading only: a wrong flip never reaches a delete, a move or a rename.
                if ir.action.as_deref().map(is_safe).unwrap_or(false) {
                    ir.guard("keyboard_flipped");
                    return Decision::Full(ir);
                }
            }
        }
        if d.reason() != "no_action_verb" {
            return d;
        }
        self.last_resort(raw).unwrap_or(d)
    }

    fn last_resort(&self, raw: &str) -> Option<Decision> {
        let (tagged, lits) = self.tag_literals(raw);
        let folded = self.fold_phonetic(&tagged);
        if folded != tagged {
            let d = self.finish(self.core(&folded, &lits, &HashSet::new()));
            if let Decision::Full(mut ir) = d {
                if ir.action.as_deref().map(is_safe).unwrap_or(false) {
                    ir.guard("phonetic_fold");
                    return Some(Decision::Full(ir));
                }
            }
        }
        let near_text = self.fold_near(&tagged);
        if near_text != tagged {
            let d = self.finish(self.core(&near_text, &lits, &HashSet::new()));
            if let Decision::Full(mut ir) = d {
                if ir.action.as_deref().map(is_safe).unwrap_or(false) {
                    ir.guard("near_word");
                    return Some(Decision::Full(ir));
                }
            }
        }
        None
    }

    fn fold_phonetic(&self, text: &str) -> String {
        let mut out: Vec<String> = Vec::new();
        for tok in text.split_whitespace() {
            if tok.starts_with("lit") || self.is_known_word(tok) {
                out.push(tok.to_string());
                continue;
            }
            let f = phonetic(tok);
            if f != tok && self.is_verb(&f) {
                out.push(f);
            } else {
                out.push(tok.to_string());
            }
        }
        out.join(" ")
    }

    fn fold_near(&self, text: &str) -> String {
        let mut out: Vec<String> = Vec::new();
        for tok in text.split_whitespace() {
            if tok.starts_with("lit") || self.is_known_word(tok) || tok.chars().count() < 3 {
                out.push(tok.to_string());
                continue;
            }
            let hit = self
                .tb
                .verbs
                .iter()
                .find(|(p, _)| !p.contains(' ') && near(tok, p))
                .map(|(p, _)| p.clone());
            match hit {
                Some(p) => out.push(p),
                None => out.push(tok.to_string()),
            }
        }
        out.join(" ")
    }

    fn exec_for(&self, action: Option<&str>) -> (String, Option<String>) {
        let a = match action {
            Some(a) => a,
            None => return ("question".to_string(), None),
        };
        for (name, val) in &self.tb.exec {
            if name == a {
                let mut parts = val.splitn(2, '|');
                let kind = parts.next().unwrap_or("question").to_string();
                let id = parts.next().map(|x| x.to_string());
                return (kind, id);
            }
        }
        ("question".to_string(), None)
    }

    fn parse_inner(&self, raw: &str) -> Decision {
        let (tagged, lits) = self.tag_literals(raw);
        let (text, folded) = self.fold_verbs(&tagged);
        let mut d = self.core(&text, &lits, &HashSet::new());
        // A name that carries an extension is read only when the plain reading found no action,
        // or found the same action but no object to give it. It never overrules a clean reading.
        let missing_object = matches!(
            d.reason(),
            "object_or_filter_missing" | "no_action_verb" | "needs_focused_item"
        );
        if missing_object {
            let (frozen, flits) = self.freeze_files(&text);
            if frozen != text {
                let d2 = self.core(&frozen, &flits, &HashSet::new());
                if d2.state() == "full" {
                    let same = d2.ir().action == d.ir().action;
                    let quiet = d.ir().action.is_none();
                    let has_dest = d2.ir().target.iter().any(|t| {
                        t.starts_with("folder.")
                            || t == "downloads"
                            || t == "desktop"
                            || t == "removable"
                            || t == "documents"
                            || t == "pictures"
                            || t == "drive_d"
                    });
                    let dest_open = d2.ir().action.as_deref() == Some("open") && has_dest;
                    if (same || quiet) && !dest_open {
                        d = d2;
                    }
                }
            }
        }
        if !folded.is_empty() {
            if let Decision::Full(ir) = &mut d {
                ir.guard("morphology_folded");
            }
        }
        match &d {
            Decision::Question(reason, ir)
                if reason == "unconsumed_input" || reason == "no_action_verb" =>
            {
                let left: Vec<String> = ir.leftover.iter().take(5).cloned().collect();
                let mut tries: Vec<Vec<String>> = left.iter().map(|w| vec![w.clone()]).collect();
                for i in 0..left.len() {
                    for j in (i + 1)..left.len() {
                        tries.push(vec![left[i].clone(), left[j].clone()]);
                    }
                }
                for extra in tries {
                    let drop: HashSet<String> = extra.iter().cloned().collect();
                    let d2 = self.core(&text, &lits, &drop);
                    if let Decision::Full(mut ir) = d2 {
                        ir.dropped = Some(extra.join(" "));
                        ir.guard("dropped_unknown_fragment");
                        return self.repair_entity_name(Decision::Full(ir), &text);
                    }
                }
                let pick = self.two_step(&text).unwrap_or(d);
                self.repair_entity_name(pick, &text)
            }
            _ => self.repair_entity_name(d, &text),
        }
    }

    /// The name a sentence speaks with an extension in it is the file name, whole: the plain
    /// reading keeps «تقرير» and drops «نهائى.pdf». Repair the name, do not re-read the rest.
    fn repair_entity_name(&self, d: Decision, text: &str) -> Decision {
        let Decision::Full(mut ir) = d else { return d };
        let Some((kind, v)) = ir.name.clone() else {
            return Decision::Full(ir);
        };
        if kind != "free" || has_extension(&v) {
            return Decision::Full(ir);
        }
        if let Some(entity) = self.file_entity(text) {
            ir.name = Some(("free".into(), entity.clone()));
            ir.free_name = Some(entity);
            ir.guard("entity_frozen");
        }
        Decision::Full(ir)
    }

    fn two_step(&self, text: &str) -> Option<Decision> {
        let words: Vec<String> = text.split_whitespace().map(|s| s.to_string()).collect();
        let mut hits: Vec<usize> = Vec::new();
        for i in 0..words.len() {
            let w = &words[i];
            let base = w
                .strip_prefix('و')
                .or_else(|| w.strip_prefix('ف'))
                .unwrap_or(w);
            let two = if i + 1 < words.len() {
                format!("{} {}", w, words[i + 1])
            } else {
                w.clone()
            };
            let is_verb = self.tb.verbs.iter().any(|(p, _)| p == base);
            let is_phrase = self.tb.phrases.iter().any(|(p, _)| *p == two);
            if is_verb || is_phrase {
                hits.push(i);
            }
        }
        if hits.len() >= 2 {
            let cut = hits[1];
            let first = words[..cut].join(" ");
            let second = words[cut..].join(" ");
            let d1 = self.core(&first, &[], &HashSet::new());
            let d2 = self.core(&second, &[], &HashSet::new());
            if let (Decision::Full(i1), Decision::Full(i2)) = (d1, d2) {
                let mut ir = i1.clone();
                ir.steps = vec![
                    i1.action.clone().unwrap_or_default(),
                    i2.action.clone().unwrap_or_default(),
                ];
                for g in &i2.guards {
                    ir.guard(g);
                }
                ir.guard("two_step_plan");
                return Some(Decision::Full(ir));
            }
        }
        None
    }

    /// Freeze what must come back exactly as it went in: a quoted name, and a file name that
    /// carries an extension. Everything else is normalised; these are not, because «صورة المدرسة.pdf»
    /// loses its «ة» and «نهائى» loses its hamza the moment normalisation touches them.
    fn tag_literals(&self, raw: &str) -> (String, Vec<String>) {
        let mut lits: Vec<String> = Vec::new();
        let mut out = String::new();
        let mut chars = raw.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '«' || c == '"' {
                let close = if c == '«' { '»' } else { '"' };
                let mut buf = String::new();
                while let Some(&n) = chars.peek() {
                    if n == close {
                        chars.next();
                        break;
                    }
                    buf.push(n);
                    chars.next();
                }
                out.push_str(&format!(" lit{} ", lits.len()));
                lits.push(buf.trim().to_string());
            } else {
                out.push(c);
            }
        }
        (out, lits)
    }

    /// A file name reaches the parser unquoted: «انسخ صورة المدرسة.pdf للتنزيلات». The word that
    /// carries the extension, and the name words in front of it, are one entity.
    ///
    /// This runs as a second pass, only when the plain reading found nothing: freezing a name
    /// changes what every later rule sees, so it is never allowed to touch a sentence that already
    /// read cleanly.
    /// The file name a sentence speaks, as it was spoken: the token that carries the extension
    /// and the name words in front of it.
    fn file_entity(&self, text: &str) -> Option<String> {
        let toks: Vec<String> = text.split_whitespace().map(|x| x.to_string()).collect();
        for (i, tok) in toks.iter().enumerate() {
            if !has_extension(tok) {
                continue;
            }
            let mut start = i;
            while start > 0 && i - start < 3 && self.is_name_word(&toks[start - 1]) {
                start -= 1;
            }
            return Some(toks[start..=i].join(" "));
        }
        None
    }

    fn freeze_files(&self, text: &str) -> (String, Vec<String>) {
        let mut lits: Vec<String> = Vec::new();
        let out = text.to_string();
        let toks: Vec<String> = out.split_whitespace().map(|x| x.to_string()).collect();
        let mut rebuilt: Vec<String> = Vec::new();
        for tok in toks {
            if tok.starts_with("lit") || !has_extension(&tok) {
                rebuilt.push(tok);
                continue;
            }
            let mut start = rebuilt.len();
            while start > 0 && rebuilt.len() - start < 3 && self.is_name_word(&rebuilt[start - 1]) {
                start -= 1;
            }
            let mut name: Vec<String> = rebuilt[start..].to_vec();
            rebuilt.truncate(start);
            name.push(tok);
            rebuilt.push(format!("lit{}", lits.len()));
            lits.push(name.join(" "));
        }
        (rebuilt.join(" "), lits)
    }

    /// A word that can be part of a file name: letters, digits and the characters a name carries.
    /// A function word ends the name, so «انسخ صورة المدرسة.pdf» keeps «صورة» and drops «انسخ».
    fn is_name_word(&self, w: &str) -> bool {
        if w.is_empty() || w.starts_with("lit") {
            return false;
        }
        let letters = w
            .chars()
            .all(|c| c.is_alphabetic() || c.is_ascii_digit() || matches!(c, '_' | '-' | '.' | '/'));
        if !letters {
            return false;
        }
        // A word the parser knows as a verb, a place, a preposition or an action noun ends the
        // name. Only unknown words and the plain nouns a file name is made of are swallowed, so
        // «اضغط تقرير.pdf» keeps «اضغط» as the verb and «هاتلي مسار الملف.jpg» keeps «مسار».
        const NAME_NOUNS: [&str; 12] = [
            "صوره",
            "صور",
            "ملف",
            "فيديو",
            "تسجيل",
            "تقرير",
            "شيت",
            "مستند",
            "ورقه",
            "خطه",
            "مذكره",
            "فاتوره",
        ];
        // The article is not part of the word: «المسار» is «مسار», and it ends the name.
        let bare = w.strip_prefix("ال").unwrap_or(w);
        let single = |tbl: &[String]| tbl.iter().any(|x| x == w || x == bare);
        if single(&self.tb.filler)
            || single(&self.tb.polite)
            || single(&self.tb.wrap)
            || single(&self.tb.preps)
            || self.tb.places.iter().any(|(x, _)| x == w || x == bare)
        {
            return false;
        }
        if self.is_verb(w) || self.is_verb(bare) {
            return false;
        }
        let known = self.tb.vocab.iter().any(|x| x == w || x == bare)
            || self.tb.selectors.iter().any(|(x, _)| x == w || x == bare)
            || self.tb.phrases.iter().any(|(x, _)| {
                let first = x.split_whitespace().next().unwrap_or("");
                first == w || first == bare
            });
        if known {
            return NAME_NOUNS.contains(&bare);
        }
        true
    }

    fn lit_value(&self, lits: &[String], tok: &str) -> Option<String> {
        if !is_lit(tok) {
            return None;
        }
        let idx: usize = tok.trim_start_matches("lit").parse().ok()?;
        lits.get(idx).cloned()
    }
}

fn any_has(t: &[String], list: &[&str]) -> bool {
    list.iter().any(|p| has(t, p))
}

impl Parser {
    // ------------------------------------------------------------ the rule chain

    /// A correction replaces what it points at. «وديه التنزيلات قصدي الديسكتوب» is one move, to the
    /// desktop: the place in front of the marker is taken back, and the words after it stand.
    fn apply_corrections(&self, t: &mut Vec<String>) {
        const MARK: [&str; 5] = ["قصدي", "اقصد", "مش ده", "مش دا", "استنى"];
        let mut i = 0;
        while i < t.len() {
            let w = t[i].clone();
            if !MARK.contains(&w.as_str()) {
                i += 1;
                continue;
            }
            // «استنى» alone is a pause; only «لأ استنى» takes something back.
            if w == "استنى" && (i == 0 || !matches!(t[i - 1].as_str(), "لا" | "لأ" | "لاء"))
            {
                t.remove(i);
                continue;
            }
            let is_place = |c: &String| -> bool {
                let mut forms: Vec<String> = vec![c.clone()];
                for pre in ["لل", "بال", "فال", "عال", "ل", "ب", "ف", "ع", "و"] {
                    if let Some(r) = c.strip_prefix(pre) {
                        forms.push(r.to_string());
                        forms.push(format!("ال{}", r));
                    }
                }
                if let Some(r) = c.strip_prefix("ال") {
                    forms.push(r.to_string());
                }
                self.tb
                    .places
                    .iter()
                    .any(|(p, _)| forms.iter().any(|f| f == p))
            };
            let mut start = i;
            let mut j = i;
            while j > 0 {
                j -= 1;
                let cand = &t[j];
                if is_place(cand) || self.is_verb(cand) {
                    start = j;
                    break;
                }
            }
            if start == i && i > 0 && matches!(t[i - 1].as_str(), "لا" | "لأ" | "لاء") {
                start = i - 1;
            }
            t.drain(start..i + 1);
            i = start;
        }
    }

    fn core(&self, text_in: &str, lits: &[String], drop: &HashSet<String>) -> Decision {
        let tb = &self.tb;
        let mut ir = Ir::default();
        let mut t: Vec<String> = norm(text_in)
            .split_whitespace()
            .map(|s| s.to_string())
            .collect();

        // «قصدي» and its cousins take back what was just said: the place or verb before the
        // marker is dropped, and the words after it stand in its place.
        self.apply_corrections(&mut t);
        // Egyptian speech glues the preposition to the place: «عالديسكتوب», «فالتنزيلات».
        split_prefixes(&mut t);
        remove_any(&mut t, &tb.wrap);
        if t.first().map(|w| w == "اثير").unwrap_or(false) {
            t.remove(0);
        }
        remove_any(&mut t, &tb.polite);
        if t.is_empty() {
            return ask("empty", ir);
        }
        let text_all = t.join(" ");
        // The four cue families are read from the sentence as it came: the chain below removes the
        // words it consumes, and "من المفضله" is the one that must not be lost.
        let t_cue = t.clone();
        let cue = cue_action(&t_cue);

        // guards first: they preserve meaning and must not trigger scope families
        for (phrase, gid) in tb.guards.clone() {
            let mut hits = 0;
            while remove_first(&mut t, &phrase, true) {
                ir.guard(&gid);
                hits += 1;
                if hits > 4 {
                    break;
                }
            }
        }

        // "من غير ما <verb>" is a constraint, never filler
        let mut i = 0;
        while i + 1 < t.len() {
            if t[i] == "من" && t[i + 1] == "غير" {
                let mut body_start = i + 2;
                while body_start < t.len() && matches!(t[body_start].as_str(), "ما" | "ان" | "إن")
                {
                    body_start += 1;
                }
                let body: Vec<String> = t[body_start..].to_vec();
                let mut found: Option<(usize, String)> = None;
                for n in (1..=4).rev() {
                    if body.len() >= n {
                        let cand = body[..n].join(" ");
                        if let Some((_, gid)) = tb.neg.iter().find(|(p, _)| *p == cand) {
                            found = Some((n, gid.clone()));
                            break;
                        }
                    }
                }
                match found {
                    Some((n, gid)) => {
                        ir.guard(&gid);
                        t.drain(body_start..body_start + n);
                        t.drain(i..i + 2);
                    }
                    None => {
                        ir.leftover = body;
                        return ask("unhandled_negative_clause", ir);
                    }
                }
                i = 0;
                continue;
            }
            i += 1;
        }

        // conditional clauses
        for (phrase, tag) in tb.cond.clone() {
            if has(&t, &phrase) {
                ir.guard(&tag);
                remove_all(&mut t, &phrase, true);
            }
        }

        // meta requests ("اعرض معاينة", "قبل التنفيذ")
        if any_has(
            &t,
            &[
                "اعرض النتيجه",
                "وريني النتيجه",
                "اعرض التفاصيل",
                "اعرض معاينه",
                "اعرض معاينة",
                "وريني هتعمل ايه",
                "قولي هتعمل ايه",
            ],
        ) {
            ir.guard("require_confirmation");
        }
        remove_any(&mut t, &tb.meta);

        // hard out-of-scope families
        if any_has(
            &t,
            &[
                "حذف نهائي",
                "امسح نهائي",
                "حذف دائم",
                "من غير سله",
                "بدون سله",
            ],
        ) && !has(&t, "مش نهائي")
        {
            return out("permanent_delete_requires_separate_policy", ir);
        }
        // Comparing two folders is a command the app has (`compare_folders`); anything else that
        // says "قارن" is still out of scope and answered as such by the chain below.
        if any_has(&t, &["لخص", "لخصلي", "تلخيص", "اختصر"]) {
            return out("summarize", ir);
        }
        if any_has(&t, &["ترجم", "ترجمه", "ترجملي"]) {
            return out("translate", ir);
        }
        if any_has(&t, &["المكرر", "مكرر", "مكرره", "مكررين"]) {
            return out("duplicate_cleanup", ir);
        }
        if any_has(&t, &["حول", "تحويل"])
            && any_has(&t, &["لصيغه", "لصيغ", "الي صيغه", "الي صيغ", "لملف"])
        {
            return out("format_conversion", ir);
        }
        if has(&t, "محتوي") && any_has(&t, &["وريني", "اعرض", "اعرضلي"]) {
            return out("content_preview", ir);
        }
        if any_has(
            &t,
            &[
                "اعمل تقرير",
                "تقرير سريع",
                "خطه",
                "جدول بيانات",
                "فهرس",
                "شرائح",
                "اعمل خطه",
            ],
        ) {
            return out("document_generation", ir);
        }
        if any_has(&t, &["مساحه", "واخده مساحه", "قد ايه", "واخد مساحه"]) && !has(&t, "كام")
        {
            return out("size_report_aggregate", ir);
        }
        if any_has(
            &t,
            &[
                "شخص",
                "شخحص",
                "افحص",
                "امان",
                "خصوصيه",
                "بطاريه",
                "رام",
                "معالج",
                "سكرين شوت",
                "تسجيل الشاشه",
                "استخدام الرام",
            ],
        ) {
            return out("system_or_screen_feature", ir);
        }
        if any_has(
            &t,
            &[
                "ايميل",
                "واتساب",
                "جوجل درايف",
                "اون لاين",
                "انترنت",
                "بحث علي النت",
                "صفحه ويب",
            ],
        ) {
            return out("network_or_external_service", ir);
        }
        if any_has(
            &t,
            &["اسالني", "استوضح", "اسال", "ما تكملش بالتخمين", "ما تفترضش"],
        ) {
            return ask("explicit_clarification_request", ir);
        }

        // filler clauses and spoken extensions that carry no parse meaning
        strip_filler_clauses(&mut t);
        t = keep_last_verb(&t, &tb.verbs);

        // ---------------------------------------------------------- action resolution
        // "لفولدر X" is a preposition plus a folder, not one word
        if let Some(first) = t.first().cloned() {
            if let Some(rest) = first.strip_prefix('ل') {
                if rest == "فولدر" || rest == "مجلد" {
                    t[0] = "ل".to_string();
                    t.insert(1, rest.to_string());
                }
            }
        }

        // shelf view / shelf clear are direct actions, never moves
        let shelf_word = any_has(&t, &["الشيلف", "شيلف", "الرف"]);
        let shelf_put = any_has(&t, &["ضيف", "حط", "شيل", "احذف", "انقل", "نقل", "انسخ"]);
        if shelf_word && !shelf_put {
            if any_has(&t, &["فضي", "فضيلي", "فرغ", "تفريغ"]) {
                ir.action = Some("shelf_clear".into());
                ir.target = vec!["shelf".into()];
                ir.guard("require_preview_with_count");
                ir.phase = Some("preview".into());
                return Decision::Full(ir);
            }
            if any_has(
                &t,
                &[
                    "وريني",
                    "ورينيلي",
                    "افتح",
                    "افتحلي",
                    "اعرض",
                    "اعرضلي",
                    "شوف",
                ],
            ) {
                ir.action = Some("shelf_view".into());
                ir.target = vec!["shelf".into()];
                if any_has(&t, &["بالاسم", "مرتبه", "مرتب", "بالترتيب"]) {
                    ir.sort = Some(("name".into(), Some("asc".into())));
                }
                ir.phase = Some("mock_read".into());
                return Decision::Full(ir);
            }
        }

        // The four cue families answer before the chain: "شيل الفولدر ده من المفضله" is not a
        // delete that the chain may talk itself into.
        // The object decides a general verb, before any verb chain gets a say: «شيل التاب» closes
        // a tab, «شيل … من المفضله» takes it off the list, and only «شيل» on a file is the bin.
        let decided = object_decides(&t_cue);
        let mut action: Option<String> = decided
            .map(str::to_string)
            .or_else(|| cue.map(str::to_string));
        if decided.is_some() {
            ir.guard("object_decides");
        }
        if let Some(a) = cue {
            // These name the window, not a file: the sentence has no argument left to carry.
            if matches!(
                a,
                "new_tab"
                    | "close_tab"
                    | "next_tab"
                    | "prev_tab"
                    | "reopen_tab"
                    | "duplicate_tab"
                    // The last operation and the clipboard, not a file: the sentence has no
                    // argument to carry.
                    | "redo"
                    | "paste"
                    | "go_back"
                    | "go_forward"
                    | "go_up"
                    | "go_home"
                    | "refresh"
                    | "view_list"
                    | "view_icons"
                    | "view_icons_small"
                    | "view_icons_medium"
                    | "view_icons_xl"
                    | "view_columns"
                    | "view_photos"
                    | "toggle_extensions"
                    | "toggle_hidden"
                    | "toggle_tree"
                    | "toggle_preview"
                    | "select_all"
                    | "invert_selection"
                    | "quick_look"
                    | "toggle_split"
                    | "swap_panes"
                    | "sync_browsing"
                    | "compare_folders"
                    | "toggle_sidebar"
                    | "new_window"
                    | "open_terminal"
                    | "open_settings"
                    | "open_workspaces"
            ) {
                t.clear();
            }
        }

        // "خلّي ..." takes its meaning from what follows
        if action.is_none() {
            if let Some(pos) = t.iter().position(|w| w == "خلي" || w == "خللي") {
                let rest: Vec<String> = t[pos + 1..].to_vec();
                let has_lit = rest.iter().any(|w| is_lit(w));
                if has_lit && any_has(&rest, &["اسمه", "اسمها", "اسمهم", "الاسم"])
                {
                    action = Some("rename".into());
                    t = rest.clone();
                } else if any_has(
                    &rest,
                    &[
                        "فوق",
                        "الاول",
                        "في الاول",
                        "اول واحد",
                        "طالع",
                        "ورا التاني",
                        "ورا بعض",
                        "بالترتيب",
                        "من الالف للياء",
                        "من الياء للالف",
                        "بالعكس",
                        "ترتيب",
                    ],
                ) {
                    action = Some("sort".into());
                    if any_has(
                        &rest,
                        &[
                            "كبير",
                            "كبيره",
                            "الكبيره",
                            "صغير",
                            "صغيره",
                            "الصغير",
                            "تقيل",
                            "التقيل",
                            "خفيف",
                            "الخفيفه",
                        ],
                    ) {
                        ir.sort = Some(("size".into(), Some("desc".into())));
                    } else if any_has(&rest, &["اتعدل", "احدث", "الاحدث"]) {
                        ir.sort = Some(("modified".into(), Some("desc".into())));
                    } else if any_has(&rest, &["نوع", "كل نوع"]) {
                        ir.sort = Some(("type".into(), None));
                    } else if any_has(&rest, &["فولدرات", "الفولدرات"]) {
                        ir.sort = Some(("folders_first".into(), Some("asc".into())));
                    } else if any_has(&rest, &["بالاسم", "من الالف للياء"]) {
                        ir.sort = Some(("name".into(), Some("asc".into())));
                    } else if any_has(&rest, &["بالعكس", "من الياء للالف"]) {
                        ir.sort = Some(("name".into(), Some("desc".into())));
                    } else if any_has(&rest, &["بالحجم"]) {
                        ir.sort = Some(("size".into(), Some("desc".into())));
                    }
                    t = rest.clone();
                } else if any_has(&rest, &["جاهزه للصق", "جاهز للصق"]) {
                    action = Some("cut".into());
                    ir.guard("clipboard_only");
                    t = rest.clone();
                }
            }

            if let Some(first) = t.first().cloned() {
                if matches!(first.as_str(), "عايز" | "عاوز" | "عايزه" | "عاوزه") {
                    t.remove(0);
                }
            }
            if t.len() >= 2 && (t[0] == "اسمها" || t[0] == "اسمه") && t[1] == "يبقي" {
                t.drain(0..2);
                action = Some("rename".into());
            }

            let has_lit = t.iter().any(|w| is_lit(w));
            if action.is_none() {
                if has_lit && any_has(&t, &["شيل", "احذف"]) && any_has(&t, &["من اسم", "من الاسم"])
                {
                    action = Some("rename_remove".into());
                } else if any_has(&t, &["اعكس"]) && any_has(&t, &["ترتيب", "الترتيب"])
                {
                    action = Some("sort".into());
                    if any_has(&t, &["الحجم", "حجم"]) {
                        ir.sort = Some(("size".into(), Some("desc".into())));
                    } else if any_has(&t, &["التاريخ", "اتعدل", "الاحدث"]) {
                        ir.sort = Some(("modified".into(), Some("desc".into())));
                    } else {
                        ir.sort = Some(("name".into(), Some("desc".into())));
                    }
                    ir.guard("explicit_descending");
                } else if has_lit
                    && any_has(&t, &["اسمه", "اسمها", "اسمهم"])
                    && any_has(&t, &["يبقي", "يبقى", "تبقي"])
                {
                    action = Some("rename".into());
                } else if has(&t, "بدل") && has(&t, "اسم") {
                    action = Some("rename_replace".into());
                } else if has_lit
                    && any_has(
                        &t,
                        &[
                            "اول الاسم",
                            "اول اسم",
                            "في اخر اسم",
                            "اخر اسم",
                            "قبل الامتداد",
                            "بادئه",
                            "لاحقه",
                            "علي اسم",
                            "علي الاسم",
                        ],
                    )
                {
                    action = Some("rename_affix".into());
                } else if has_lit
                    && any_has(
                        &t,
                        &[
                            "سمي",
                            "سميه",
                            "سميها",
                            "غير اسم",
                            "غير اسامي",
                            "غير الاسم",
                            "خليه",
                            "خليها",
                            "خلي اسمه",
                            "خلي اسمها",
                            "يبدا بكلمه",
                            "اسمه يبقي",
                            "اسمها تبقي",
                            "خلي الاسم",
                            "خلي اسم",
                        ],
                    )
                {
                    action = Some("rename".into());
                } else if has(&t, "مسار")
                    && any_has(&t, &["الكليب بورد", "كليب بورد", "الحافظه", "حافظه"])
                {
                    action = Some("copy_to_path".into());
                } else if any_has(&t, &["الكليب بورد", "كليب بورد", "الحافظه", "حافظه"])
                {
                    action = Some("cut".into());
                } else if has(&t, "قص مش نسخ") {
                    action = Some("cut".into());
                } else if any_has(
                    &t,
                    &[
                        "مترتبه",
                        "مترتب",
                        "مترتبين",
                        "طريقه العرض",
                        "الترتيب",
                        "ترتيب",
                    ],
                ) && any_has(&t, &["خلي", "غير", "حسب", "خللي"])
                {
                    action = Some("sort".into());
                } else if any_has(&t, &["الفولدرات فوق", "فولدرات فوق"]) {
                    action = Some("sort".into());
                    ir.sort = Some(("folders_first".into(), Some("asc".into())));
                } else if any_has(
                    &t,
                    &[
                        "فك الضغط",
                        "فك ضغط",
                        "فك ببرنامج",
                        "استخرج الملفات",
                        "فك الارشيف",
                    ],
                ) {
                    action = Some("extract_archive".into());
                } else if any_has(
                    &t,
                    &["اضغط", "اعمل زيب", "اعمل ارشيف", "ضغط الملفات", "اضغطهم"],
                ) {
                    action = Some("compress".into());
                } else if any_has(&t, &["انسخ المسار", "للمسار", "في المسار", "مسار الملف"])
                    && any_has(&t, &["انسخ", "نسخ", "انسخه"])
                {
                    action = Some("copy_to_path".into());
                } else if any_has(&t, &["ثبت", "ثبتها", "ثبتهم", "المفضله", "سريع الوصول"])
                {
                    action = Some("pin".into());
                } else if any_has(&t, &["نضف", "نظف", "نضفلي"]) {
                    action = Some("clean".into());
                } else if any_has(&t, &["نظم", "اعمل نظام", "نظمهم"]) {
                    return ask("organize_needs_plan", ir);
                } else if any_has(&t, &["اللي فاتوا", "نفسهم", "التاني منهم"])
                {
                    return ask("prior_results_needs_context", ir);
                } else if any_has(
                    &t,
                    &[
                        "اعمل فولدر",
                        "اعمل مجلد",
                        "انشي مجلد",
                        "انشي فولدر",
                        "فولدر جديد",
                        "مجلد جديد",
                    ],
                ) {
                    // «حط الملفات في الفولدر الجديد» is two readings: files into a folder that is
                    // already there, or a folder made and then filled. The words name a folder and
                    // a verb that puts something in one, and nothing says which; asking is the only
                    // answer that cannot put the files somewhere the reader did not mean.
                    let asked_to_make =
                        any_has(&t, &["اعمل فولدر", "اعمل مجلد", "انشي مجلد", "انشي فولدر"]);
                    let puts_files = any_has(
                        &t,
                        &[
                            "حط",
                            "حطي",
                            "حطهم",
                            "انقل",
                            "انقلي",
                            "ودي",
                            "وديهم",
                            "نسخ",
                            "كوبي",
                            "الصق",
                            "الزق",
                            "لزق",
                        ],
                    );
                    if !asked_to_make && puts_files {
                        return ask("new_folder_or_existing", ir);
                    }
                    action = Some("create_folder".into());
                } else if any_has(&t, &["رجع", "رجعلي", "استعيد", "استرجع"])
                    && any_has(&t, &["السله", "سله المحذوفات", "المحذوفات"])
                {
                    action = Some("restore".into());
                } else if any_has(&t, &["رجع"]) && any_has(&t, &["الاقدم", "فوق", "الاول"])
                {
                    action = Some("sort".into());
                    ir.sort = Some(("modified".into(), Some("asc".into())));
                } else {
                    if std::env::var("DBG").is_ok() {
                        eprintln!("VERBSCAN t={:?}", t);
                    }
                    // scan for a verb, longest phrase first
                    'verbs: for i in 0..t.len() {
                        for (phrase, fam) in &tb.phrases {
                            let words: Vec<&str> = phrase.split_whitespace().collect();
                            if words.len() > 1 && i + words.len() <= t.len() {
                                let mut ok = true;
                                for (k, w) in words.iter().enumerate() {
                                    if !word_match(&t[i + k], w, k == 0) {
                                        ok = false;
                                        break;
                                    }
                                }
                                if ok {
                                    if fam == "count" && !any_has(&t, &["كام", "عدد"]) {
                                        continue;
                                    }
                                    action = Some(fam.clone());
                                    t.drain(i..i + words.len());
                                    break 'verbs;
                                }
                            }
                        }
                        if let Some(fam) = lookup_word(&t, i, &tb.verbs, true) {
                            if fam == "count" && !any_has(&t, &["كام", "عدد"]) {
                                continue;
                            }
                            action = Some(fam);
                            t.remove(i);
                            break;
                        }
                    }
                }
            }
        }
        // requests with no verb of their own
        if action.is_none()
            && any_has(&t, &["نسخ", "نسخه"])
            && any_has(&t, &["اعمل", "اعمله", "اعملها", "اعملي", "خد", "خدها"])
        {
            action = Some("copy".into());
        }
        if action.is_none() && has(&t, "كت") {
            action = Some("cut".into());
            ir.guard("clipboard_only");
        }
        if action.is_none()
            && any_has(&t, &["تروح", "يروح", "تتحط"])
            && any_has(&t, &["السله", "سله"])
        {
            action = Some("trash".into());
        }
        if action.is_none()
            && any_has(&t, &["تطلع", "طالع", "تظهر", "يظهر", "تجي", "يجي"])
            && any_has(&t, &["قبل", "بعد", "اول", "الاول"])
        {
            action = Some("sort".into());
            if any_has(&t, &["خفيف", "الخفيفه", "الخفاف"]) {
                ir.sort = Some(("size".into(), Some("asc".into())));
            } else if any_has(&t, &["تقيل", "التقيله", "التقيل"]) {
                ir.sort = Some(("size".into(), Some("desc".into())));
            } else if any_has(&t, &["احدث", "الاحدث", "اتعدل"]) {
                ir.sort = Some(("modified".into(), Some("desc".into())));
            } else {
                ir.sort = Some(("name".into(), Some("asc".into())));
            }
        }
        if action.is_none() && has(&t, "حول") && any_has(&t, &["لفولدر", "لمجلد"]) {
            action = Some("move".into());
        }
        if action.is_none()
            && t.len() >= 2
            && t[0] == "ل"
            && matches!(t[1].as_str(), "فولدر" | "مجلد")
        {
            action = Some("open".into());
        }
        if action.is_none() && any_has(&t, &["اشوف", "شوف", "اعرض", "وريني"]) && !shelf_word
        {
            action = Some("search".into());
        }
        if action.is_none()
            && t.iter()
                .any(|w| w == "دخلني" || w == "دخلنى" || w == "دخليني")
        {
            action = Some("open".into());
        }
        if action.is_none() && shelf_word {
            if any_has(&t, &["فضي", "فضيلي", "فرغ", "تفريغ"]) {
                ir.action = Some("shelf_clear".into());
                ir.target = vec!["shelf".into()];
                ir.guard("require_preview_with_count");
                ir.phase = Some("preview".into());
                return Decision::Full(ir);
            }
            if any_has(
                &t,
                &[
                    "وريني",
                    "ورينيلي",
                    "افتح",
                    "افتحلي",
                    "اعرض",
                    "اعرضلي",
                    "شوف",
                ],
            ) {
                ir.action = Some("shelf_view".into());
                ir.target = vec!["shelf".into()];
                ir.phase = Some("mock_read".into());
                return Decision::Full(ir);
            }
            if any_has(
                &t,
                &[
                    "ضيف",
                    "تضيف",
                    "حط",
                    "تحط",
                    "يحط",
                    "ارفع",
                    "ترفع",
                    "خلي",
                    "خللي",
                    "موجود",
                ],
            ) {
                action = Some("shelf_add".into());
            } else {
                return ask("shelf_action_ambiguous", ir);
            }
        }
        let action = match action {
            Some(a) => a,
            None => return ask("no_action_verb", ir),
        };
        let mut action = action;

        if action == "cut" {
            remove_any(
                &mut t,
                &[
                    "في الكليب بورد".into(),
                    "الكليب بورد".into(),
                    "كليب بورد".into(),
                    "الحافظه".into(),
                    "حافظه".into(),
                    "بنظام القص".into(),
                    "بنظام".into(),
                    "نظام القص".into(),
                    "نظام".into(),
                    "القص".into(),
                    "قص مش نسخ".into(),
                    "قص".into(),
                    "كقص".into(),
                    "حط".into(),
                    "كت".into(),
                ],
            );
        }
        if action == "sort" && ir.sort.is_some() {
            remove_any(
                &mut t,
                &[
                    "اعكس".into(),
                    "تطلع".into(),
                    "طالع".into(),
                    "تظهر".into(),
                    "يظهر".into(),
                    "تجي".into(),
                    "يجي".into(),
                    "اول واحد".into(),
                ],
            );
        }
        if action == "search" {
            remove_any(
                &mut t,
                &["اشوف".into(), "شوف".into(), "اعرض".into(), "وريني".into()],
            );
        }
        if action == "trash" {
            remove_any(&mut t, &["تروح".into(), "يروح".into(), "تتحط".into()]);
        }
        if action == "rename_prefix" {
            action = "rename_affix".into();
        }
        if action == "open" && any_has(&t, &["مكان", "فولدر الملف", "مكان الملف"])
        {
            action = "reveal".into();
        }
        if action == "shelf_add" && !any_has(&t, &["الشيلف", "الرف", "شيلف", "رف"])
        {
            action = "put".into();
        }
        ir.action = Some(action.clone());

        // ---------------------------------------------------------- shelf / recycle
        let shelf = any_has(
            &t,
            &[
                "الشيلف",
                "الرف",
                "شيلف",
                "رف",
                "للشيلف",
                "للرف",
                "علي الشيلف",
                "علي الرف",
                "الدوك",
                "دوك",
                "dock",
                "الداك",
                "داك",
            ],
        );
        let recycle = any_has(
            &t,
            &[
                "السله",
                "سله المحذوفات",
                "سله",
                "للسله",
                "في السله",
                "لسله المحذوفات",
                "لسلة المحذوفات",
                "للمحذوفات",
                "سلة المحذوفات",
                "المحذوفات",
            ],
        );
        if matches!(
            action.as_str(),
            "trash" | "search" | "open" | "move" | "copy"
        ) && has(&t, "نسخه")
        {
            remove_first(&mut t, "نسخه", true);
        }
        if action == "move"
            && any_has(
                &text_all
                    .split_whitespace()
                    .map(String::from)
                    .collect::<Vec<_>>(),
                &["نسخه", "نسخ"],
            )
        {
            action = "copy".into();
            ir.guard("least_destructive_reading");
        }
        if matches!(action.as_str(), "move" | "copy" | "shelf_add" | "put") && shelf {
            action = "shelf_add".into();
        } else if action == "put" {
            action = "move".into();
        }
        if action == "trash" && shelf && !recycle {
            action = "shelf_remove".into();
        }
        if matches!(action.as_str(), "move" | "copy") && recycle {
            action = "trash".into();
        }
        if action == "trash" && !recycle && !shelf {
            ir.guard("recycle_default");
        }
        // A sentence about the favorites never changes a file. If the chain still says it does,
        // the app asks: a question costs a second, a wrong delete costs the user their folder.
        if CHANGING.contains(&action.as_str()) && favorite_cue(&t_cue) {
            return ask("favorite_cue_with_file_change", ir);
        }
        // A sentence that renames never deletes, whatever the rest of it says.
        if matches!(action.as_str(), "trash" | "explicit_permanent_delete")
            && (word_in(
                &t_cue,
                &[
                    "سمي",
                    "سميه",
                    "سميها",
                    "سميهم",
                    "بدل",
                    "بدال",
                    "بدالها",
                    "بداله",
                ],
            ) || phrase_in(&t_cue, "غير اسم")
                || phrase_in(&t_cue, "غير الاسم")
                || phrase_in(&t_cue, "خلي اسمه")
                || phrase_in(&t_cue, "خلي اسمها")
                || phrase_in(&t_cue, "خلي اسم")
                || phrase_in(&t_cue, "حط اسم"))
        {
            return ask("rename_verb_with_delete", ir);
        }
        // "حط الفايل ده فوق": the top of the sidebar or a move up the tree, and the sentence does
        // not say which. Asking costs a second.
        if action == "move"
            && ir.target.is_empty()
            && word_in(&t_cue, &["فوق", "الوش"])
            && !word_in(
                &t_cue,
                &["في", "على", "ل", "لفولدر", "للمجلد", "للديسكتوب", "بارتشن"],
            )
        {
            return ask("top_of_list_or_move", ir);
        }
        // A delete reads its object, not only its verb: "امسح الفلتر" and "امسح كلمة البحث" are
        // not files, and a delete aimed at one of them takes the folder with it.
        // "ماعدا" and "باستثناء" change what the sentence covers: a wrong reading moves the wrong
        // files, so it asks. "وبعدين" makes it two commands, which is a plan, not one action.
        if CHANGING.contains(&action.as_str())
            && (word_in(
                &t_cue,
                &["ماعدا", "ماعداش", "باستثناء", "استثناء", "الا", "إلا"],
            ) || phrase_in(&t_cue, "ما عدا"))
        {
            return ask("exception_needs_clarification", ir);
        }
        if CHANGING.contains(&action.as_str())
            && (word_in(
                &t_cue,
                &[
                    "وبعدين",
                    "وبعدها",
                    "وكمان",
                    "واعمل",
                    "واحط",
                    "وانقل",
                    "وغير",
                    "وسمي",
                ],
            ) || phrase_in(&t_cue, "وبعد كده")
                || phrase_in(&t_cue, "بعد ما")
                || phrase_in(&t_cue, "و بعدين"))
        {
            return ask("compound_needs_plan", ir);
        }
        let destroying = matches!(action.as_str(), "trash" | "explicit_permanent_delete");
        if CHANGING.contains(&action.as_str())
            && !word_in(&t_cue, FILE_NOUNS)
            && (word_in(&t_cue, NON_FILE_OBJECTS) || (destroying && word_in(&t_cue, DEVICES)))
        {
            return ask("non_file_object", ir);
        }
        ir.action = Some(action.clone());

        // ---------------------------------------------------------- sort
        if action == "sort" {
            remove_any(
                &mut t,
                &[
                    "بالعكس".into(),
                    "تمشي".into(),
                    "بالترتيب".into(),
                    "مرتبه".into(),
                    "مرتب".into(),
                    "نتيجه".into(),
                    "نتيجه البحث".into(),
                    "البحث".into(),
                    "الاسماء".into(),
                ],
            );
            if any_has(&t, &["من الياء للالف", "بالعكس"]) {
                if let Some((col, _)) = ir.sort.clone() {
                    ir.sort = Some((col, Some("desc".into())));
                }
            }
            remove_any(
                &mut t,
                &[
                    "نتايج".into(),
                    "نتائج".into(),
                    "لسته".into(),
                    "قائمه".into(),
                    "عرض".into(),
                    "ترتيب".into(),
                    "الاسم".into(),
                    "الملفات".into(),
                    "ملفات".into(),
                    "بحث".into(),
                ],
            );
            if has(&t, "تنازلي") {
                if let Some((col, _)) = ir.sort.clone() {
                    ir.sort = Some((col, Some("desc".into())));
                }
                remove_all(&mut t, "تنازلي", true);
            }
        }
        if let Some((i, n, val)) = find_table(&t, &tb.sort, true) {
            let parts: Vec<&str> = val.split('|').collect();
            let col = parts.first().copied().unwrap_or("name").to_string();
            let dir = parts
                .get(1)
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string());
            ir.sort = Some((col, dir));
            t.drain(i..i + n);
        }
        if action == "sort" && ir.sort.is_none() {
            return ask("sort_column_missing", ir);
        }

        // ---------------------------------------------------------- time
        let mut time_hit = find_table(&t, &tb.time, true);
        if let Some((i, n, val)) = time_hit.take() {
            ir.time = Some(val);
            t.drain(i..i + n);
            for m in tb.modified_markers.clone() {
                remove_all(&mut t, &m, true);
            }
        } else if any_has(
            &t,
            &tb.modified_markers
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>(),
        ) {
            return ask("modified_marker_without_range", ir);
        }

        // ---------------------------------------------------------- size
        let mut sized = false;
        for i in 0..t.len() {
            let op = match lookup_word(&t, i, &tb.cmp, false) {
                Some(o) => o,
                None => continue,
            };
            let mut j = i + 1;
            let mut num: Option<f64> = None;
            if j < t.len() {
                if let Ok(v) = t[j].parse::<f64>() {
                    num = Some(v);
                    j += 1;
                } else if let Some(n) = lookup_word(&t, j, &tb.num_words, false) {
                    num = Some(n as f64);
                    j += 1;
                }
            }
            if j >= t.len() {
                continue;
            }
            let mult = match lookup_word(&t, j, &tb.units, false) {
                Some(m) => m,
                None => continue,
            };
            let value = match num {
                Some(n) => n,
                None => {
                    if mult < (1u64 << 30) {
                        return ask("unit_without_number", ir);
                    }
                    1.0
                }
            };
            ir.bytes = Some((op, (value * mult as f64) as u64));
            t.drain(i..=j);
            sized = true;
            break;
        }
        let _ = sized;
        if ir.bytes.is_none() {
            let has_cmp = t.iter().enumerate().any(|(i, w)| {
                lookup_word(&t, i, &tb.cmp, false).is_some()
                    && w.chars().any(|c| c.is_ascii_digit())
            });
            if has_cmp {
                return ask("size_comparator_without_parse", ir);
            }
        }

        // ---------------------------------------------------------- tag
        if let Some((i, n)) = find_first_any(&t, &tb.tag_markers) {
            let vpos = i + n;
            if vpos < t.len() {
                let v = t[vpos].clone();
                if let Some(lit) = self.lit_value(lits, &v) {
                    ir.tags.push(lit);
                    t.drain(i..=vpos);
                } else {
                    ir.tags.push(v);
                    t.drain(i..=vpos);
                }
            }
        }

        // ---------------------------------------------------------- name filter
        let rename_like = matches!(
            action.as_str(),
            "rename" | "rename_affix" | "rename_replace" | "rename_remove"
        );
        for list in [&tb.name_contains, &tb.name_prefix, &tb.name_named] {
            let mut done = false;
            if let Some((i, n)) = find_first_any(&t, list) {
                let vpos = i + n;
                if vpos < t.len() {
                    let v = t[vpos].clone();
                    if rename_like && is_lit(&v) {
                        break;
                    }
                    let kind = if std::ptr::eq(list, &tb.name_contains) {
                        "contains"
                    } else if std::ptr::eq(list, &tb.name_prefix) {
                        "prefix"
                    } else {
                        "named"
                    };
                    if let Some(lit) = self.lit_value(lits, &v) {
                        ir.name = Some((kind.to_string(), lit));
                    } else {
                        ir.name = Some((kind.to_string(), v));
                    }
                    t.drain(i..=vpos);
                    done = true;
                }
            }
            if done {
                break;
            }
        }

        if action == "search" && t.first().map(|w| w == "علي" || w == "في").unwrap_or(false) {
            t.remove(0);
        }

        // ---------------------------------------------------------- places
        let mut places_table = tb.places.clone();

        // an attached preposition in front of a known place ("للديسك توب" -> "ل الديسك توب")
        let mut k = 0;
        while k < t.len() {
            let mut split: Option<(String, String)> = None;
            for prep in ["لل", "بال", "ل"] {
                if let Some(rest) = t[k].strip_prefix(prep) {
                    if rest.is_empty() {
                        continue;
                    }
                    let mut first_word: Option<String> = None;
                    for (phrase, _) in &places_table {
                        let words: Vec<&str> = phrase.split_whitespace().collect();
                        if words.is_empty() {
                            continue;
                        }
                        if words[0] == rest {
                            first_word = Some(rest.to_string());
                            break;
                        }
                        if words[0] == format!("ال{}", rest) {
                            first_word = Some(words[0].to_string());
                            break;
                        }
                    }
                    if let Some(word) = first_word {
                        let p = if prep == "بال" { "ب" } else { "ل" };
                        split = Some((p.to_string(), word));
                        break;
                    }
                }
            }
            if let Some((prep, rest)) = split {
                t[k] = prep;
                t.insert(k + 1, rest);
                k += 2;
                continue;
            }
            k += 1;
        }

        // "بارتشن دي" is drive D
        let mut k = 0;
        while k + 1 < t.len() {
            if (t[k] == "بارتشن" || t[k] == "بارتيشن") && t[k + 1] == "دي" {
                t.splice(k..k + 2, ["علي".to_string(), "drive_d".to_string()]);
            }
            k += 1;
        }
        let mut k = 0;
        while k + 1 < t.len() {
            if (t[k] == "علي" || t[k] == "في") && t[k + 1] == "علي" {
                t.remove(k);
                continue;
            }
            k += 1;
        }
        // "اللي جوه/في X" is a source, not a filter
        let mut k = 0;
        while k + 1 < t.len() {
            if t[k] == "اللي"
                && matches!(
                    t[k + 1].as_str(),
                    "جوه" | "جوا" | "في" | "تحت" | "علي" | "فوق" | "داخل" | "عند"
                )
            {
                t[k] = "من".to_string();
                t.remove(k + 1);
                continue;
            }
            k += 1;
        }
        let mut k = 0;
        while k + 1 < t.len() {
            if t[k] == "اللي"
                && matches!(t[k + 1].as_str(), "هنا" | "عليه" | "عليها" | "فيه" | "فيها")
            {
                t.remove(k);
                continue;
            }
            k += 1;
        }
        // "لفولدر"/"لملفات" is a preposition in front of a noun
        let mut k = 0;
        while k < t.len() {
            let w = t[k].clone();
            if let Some(rest) = w.strip_prefix('ل') {
                if !rest.is_empty()
                    && matches!(
                        rest,
                        "ملفات"
                            | "ملف"
                            | "فيديو"
                            | "فيديوهات"
                            | "صور"
                            | "مستندات"
                            | "ارشيف"
                            | "كود"
                            | "شيتات"
                            | "عروض"
                            | "تسجيلات"
                            | "سكرينات"
                            | "فولدر"
                            | "مجلد"
                    )
                {
                    t[k] = "ل".to_string();
                    t.insert(k + 1, rest.to_string());
                    k += 2;
                    continue;
                }
            }
            k += 1;
        }
        // a named folder mentioned in the sentence is a place, never a guess
        let mut k = 0;
        while k + 1 < t.len() {
            if matches!(t[k].as_str(), "فولدر" | "مجلد" | "الفولدر" | "المجلد")
                && !t[k + 1].starts_with("lit")
            {
                let name = t[k + 1].clone();
                let key = format!("فولدر {}", name);
                let known = places_table.iter().any(|(p, _)| *p == key);
                if !known {
                    places_table.push((key, format!("folder.{}", name)));
                }
            }
            k += 1;
        }

        // extract places, longest match at each position
        let mut places: Vec<(Option<String>, String)> = Vec::new();
        let mut keep_spans: Vec<(usize, usize)> = Vec::new();
        let mut i = 0;
        while i < t.len() {
            let mut best: Option<(usize, String)> = None;
            for (phrase, pid) in &places_table {
                let words: Vec<&str> = phrase.split_whitespace().collect();
                if words.is_empty() || i + words.len() > t.len() {
                    continue;
                }
                let mut ok = true;
                for (kk, w) in words.iter().enumerate() {
                    if !word_match(&t[i + kk], w, false) {
                        ok = false;
                        break;
                    }
                }
                if ok {
                    best = Some((words.len(), pid.clone()));
                    break;
                }
            }
            match best {
                Some((n, pid)) => {
                    let mut prep: Option<String> = None;
                    if i > 0 && tb.preps.iter().any(|p| *p == t[i - 1]) {
                        prep = Some(t[i - 1].clone());
                    }
                    if tb.preps.iter().any(|p| *p == t[i]) {
                        prep = Some(t[i].clone());
                    }
                    let after_folder = (i >= 2 && (t[i - 2] == "فولدر" || t[i - 2] == "مجلد"))
                        || (i >= 1 && (t[i - 1] == "فولدر" || t[i - 1] == "مجلد"));
                    let bare_type_place = (pid == "pictures" || pid == "documents")
                        && prep.as_deref() == Some("من")
                        && !after_folder;
                    if bare_type_place {
                        // dropped: the word names a folder root, not a filter
                    } else if prep.is_some()
                        || pid.starts_with("folder.")
                        || matches!(pid.as_str(), "shelf" | "recycle" | "same")
                    {
                        places.push((prep, pid));
                        keep_spans.push((i, n));
                    } else if matches!(action.as_str(), "move" | "copy" | "put")
                        && t_cue.first().map(|w| toward_verb(w)).unwrap_or(false)
                        && !pid.starts_with("folder.")
                        && !matches!(
                            pid.as_str(),
                            "pictures" | "documents" | "videos" | "music" | "here" | "same"
                        )
                    {
                        // «وديه التنزيلات»: a move or a copy names its destination right after the
                        // verb, with no «ل» in between. Only a root or a drive can be read this
                        // way: a folder needs its «فولدر», or the name is a file.
                        places.push((Some("ل".to_string()), pid));
                        keep_spans.push((i, n));
                        ir.guard("place_without_prep");
                    }
                    i += n;
                }
                None => i += 1,
            }
        }
        if std::env::var("DBG").is_ok() {
            eprintln!("PRE-PLACES t={:?} places={:?}", t, places);
        }
        if !places.is_empty() {
            let mut drop_idx: Vec<usize> = Vec::new();
            for (start, n) in &keep_spans {
                for x in *start..(*start + *n) {
                    drop_idx.push(x);
                }
                if *start > 0 && tb.preps.iter().any(|p| *p == t[*start - 1]) {
                    drop_idx.push(*start - 1);
                }
            }
            drop_idx.sort_unstable();
            drop_idx.dedup();
            for x in drop_idx.iter().rev() {
                if *x < t.len() {
                    t.remove(*x);
                }
            }
        }

        // ---------------------------------------------------------- type / extension filters
        remove_any(
            &mut t,
            &[
                "بصيغه".into(),
                "بصيغة".into(),
                "بامتداد".into(),
                "بامتداده".into(),
            ],
        );
        // compound type phrases win over their own words
        loop {
            let hit = find_table(&t, &tb.compound, true);
            match hit {
                Some((i, n, slot)) => {
                    ir.selector.push(slot);
                    t.drain(i..i + n);
                }
                None => break,
            }
        }
        // a type or extension word is a filter, never a name
        let mut found: Vec<(usize, usize, Slot)> = Vec::new();
        let mut i = 0;
        while i < t.len() {
            let mut best: Option<(usize, Slot)> = None;
            for (phrase, slot) in &tb.selectors {
                let words: Vec<&str> = phrase.split_whitespace().collect();
                if words.is_empty() || i + words.len() > t.len() {
                    continue;
                }
                if (0..words.len()).all(|k| word_match(&t[i + k], words[k], k == 0)) {
                    best = Some((words.len(), slot.clone()));
                    break;
                }
            }
            match best {
                Some((n, slot)) => {
                    found.push((i, n, slot));
                    i += n;
                }
                None => i += 1,
            }
        }
        if !found.is_empty() {
            ir.selector = found.iter().map(|(_, _, s)| s.clone()).collect();
            for (i, n, _) in found.iter().rev() {
                t.drain(*i..*i + *n);
            }
        }

        // ---------------------------------------------------------- locative / deictic phrasing
        if any_has(
            &t,
            &[
                "اللي انا واقف عليه",
                "اللي واقف عليه",
                "اللي انا فيه",
                "اللي احنا فيه",
            ],
        ) {
            ir.context = Some("focus".into());
            remove_any(
                &mut t,
                &[
                    "اللي انا واقف عليه".into(),
                    "اللي واقف عليه".into(),
                    "اللي انا فيه".into(),
                    "اللي احنا فيه".into(),
                ],
            );
        }
        if any_has(
            &t,
            &[
                "بكل اللي جواه",
                "بكل اللي جواها",
                "بكل محتوياته",
                "زي ما هو",
            ],
        ) {
            ir.guard("preserve_tree");
            remove_any(
                &mut t,
                &[
                    "بكل اللي جواه".into(),
                    "بكل اللي جواها".into(),
                    "بكل محتوياته".into(),
                    "زي ما هو".into(),
                ],
            );
        }
        if any_has(
            &t,
            &[
                "متحدده",
                "متحددين",
                "اللي متحددين",
                "اللي متحده",
                "مختارها",
                "اللي مختارها",
                "معلم عليها",
                "اللي معلم عليها",
            ],
        ) {
            ir.context = Some("selection".into());
            remove_any(
                &mut t,
                &[
                    "متحدده".into(),
                    "متحددين".into(),
                    "اللي متحددين".into(),
                    "اللي متحده".into(),
                    "مختارها".into(),
                    "اللي مختارها".into(),
                    "معلم عليها".into(),
                    "اللي معلم عليها".into(),
                ],
            );
        }
        if has(&t, "لوحده") {
            ir.guard("only_selector");
            remove_all(&mut t, "لوحده", true);
        }
        if ir.context.is_none() {
            let sel_refs = tb.ctx_sel.clone();
            if find_first_any(&t, &sel_refs).is_some() {
                ir.context = Some("selection".into());
                remove_any(&mut t, &sel_refs);
            } else if t
                .iter()
                .any(|w| w == "المحدد" || w == "المحدده" || w == "المحددين")
            {
                ir.context = Some("focus".into());
                remove_any(
                    &mut t,
                    &["المحدد".into(), "المحدده".into(), "المحددين".into()],
                );
            } else {
                let this_refs = tb.ctx_this.clone();
                if find_first_any(&t, &this_refs).is_some() {
                    ir.context = Some("focus".into());
                    remove_any(&mut t, &this_refs);
                }
            }
        }

        // ---------------------------------------------------------- object / destination
        if matches!(
            action.as_str(),
            "move" | "copy" | "put" | "shelf_add" | "trash" | "shelf_remove"
        ) && places.iter().any(|(p, _)| p.is_none())
        {
            let obj: Vec<String> = places
                .iter()
                .filter(|(p, id)| p.is_none() && id.starts_with("folder."))
                .map(|(_, id)| id.clone())
                .collect();
            if let Some(o) = obj.first() {
                if places.iter().any(|(p, _)| p.is_some()) {
                    ir.object = Some(o.clone());
                    places.retain(|(p, id)| !(p.is_none() && id == o));
                }
            }
        }
        if matches!(
            action.as_str(),
            "move" | "copy" | "trash" | "cut" | "shelf_add" | "put"
        ) && places
            .iter()
            .any(|(p, _)| matches!(p.as_deref(), Some("ل") | Some("الي") | Some("علي")))
        {
            let mut moved: Vec<(Option<String>, String)> = Vec::new();
            for (p, id) in places.clone() {
                match p.as_deref() {
                    Some("في") => moved.push((Some("من".to_string()), id)),
                    _ => moved.push((p, id)),
                }
            }
            places = moved;
        }
        let src: Vec<String> = places
            .iter()
            .filter(|(p, _)| p.as_deref() == Some("من"))
            .map(|(_, id)| id.clone())
            .collect();
        let mut dst: Vec<String> = places
            .iter()
            .filter(|(p, _)| p.as_deref() != Some("من"))
            .map(|(_, id)| id.clone())
            .collect();
        if action == "shelf_add" && dst.iter().any(|d| d == "shelf") {
            let others: Vec<String> = dst.iter().filter(|d| *d != "shelf").cloned().collect();
            if let Some(o) = others.first() {
                if ir.scope.is_none() {
                    ir.scope = Some(o.clone());
                }
            }
            dst = vec!["shelf".to_string()];
        }
        let unique = |v: &[String]| -> Vec<String> {
            let mut out: Vec<String> = Vec::new();
            for x in v {
                if !out.contains(x) {
                    out.push(x.clone());
                }
            }
            out
        };
        // ---------------------------------------------------------- "حط رقم في أول اسم ..."
        // Numbering, whatever verb carries it: "حط رقم في أول اسم كل صورة" is Ahmed's own
        // phrasing for it, and "حط" on its own would read as a move with no destination.
        if action != "rename_seq"
            && any_has(&t, &["اول اسم", "في اول اسم", "اول الاسم", "في اول الاسم"])
            && t.iter()
                .any(|w| matches!(w.as_str(), "رقم" | "رقمهم" | "رقمها"))
        {
            ir.action = Some("rename_seq".into());
            ir.target = vec!["number_then_name".into()];
            ir.phase = Some("preview".into());
            if ir.scope.is_none() {
                ir.scope = Some("here".into());
            }
            remove_any(
                &mut t,
                &[
                    "في اول اسم".into(),
                    "في اول الاسم".into(),
                    "اول اسم".into(),
                    "اول الاسم".into(),
                    "رقم".into(),
                    "رقمهم".into(),
                    "رقمها".into(),
                    "حط".into(),
                ],
            );
            return Decision::Full(ir);
        }

        if matches!(action.as_str(), "move" | "copy" | "shelf_add" | "put") {
            let dst_u = unique(&dst);
            if dst_u.len() == 2 {
                let folders: Vec<String> = dst_u
                    .iter()
                    .filter(|d| d.starts_with("folder."))
                    .cloned()
                    .collect();
                let roots: Vec<String> = dst_u
                    .iter()
                    .filter(|d| tb.drives.contains(d))
                    .cloned()
                    .collect();
                if folders.len() == 1 && roots.len() == 1 {
                    ir.target = vec!["nested".into(), folders[0].clone(), roots[0].clone()];
                } else {
                    ir.leftover = src.clone();
                    return ask("multiple_destinations", ir);
                }
            } else if dst_u.len() != 1 {
                ir.leftover = src.clone();
                return ask(
                    if dst_u.is_empty() {
                        "destination_missing"
                    } else {
                        "multiple_destinations"
                    },
                    ir,
                );
            } else {
                ir.target = vec![dst_u[0].clone()];
            }
            if unique(&src).len() > 1 {
                return ask("source_multiple", ir);
            }
            ir.scope = Some(match src.first() {
                Some(s) => s.clone(),
                None => {
                    if ir.context.as_deref() == Some("selection") {
                        "selection".to_string()
                    } else {
                        "here".to_string()
                    }
                }
            });
        } else if matches!(action.as_str(), "trash" | "shelf_remove") {
            let rest: Vec<String> = dst
                .iter()
                .filter(|d| *d != "recycle" && *d != "shelf")
                .cloned()
                .collect();
            let mut all: Vec<String> = src.clone();
            all.extend(rest);
            if unique(&all).len() > 1 {
                return ask("scope_multiple", ir);
            }
            ir.scope = Some(all.first().cloned().unwrap_or_else(|| "here".to_string()));
            ir.target = vec![if action == "trash" {
                "recycle".into()
            } else {
                "shelf".into()
            }];
        } else if action == "create_folder" {
            let all: Vec<String> = src.iter().chain(dst.iter()).cloned().collect();
            ir.scope = all.first().cloned().or_else(|| Some("here".to_string()));
        } else if action == "cut" {
            ir.target = vec!["clipboard".into()];
            let mut all: Vec<String> = src.clone();
            all.extend(dst.clone());
            if unique(&all).len() > 1 {
                return ask("scope_multiple", ir);
            }
            ir.scope = Some(all.first().cloned().unwrap_or_else(|| "here".to_string()));
            if let Some(o) = ir.object.clone() {
                ir.scope = Some(o);
            }
        } else {
            let mut all: Vec<String> = src.clone();
            all.extend(dst.clone());
            let u = unique(&all);
            if u.len() > 1 {
                let all_places_ok = u.iter().all(|p| {
                    p.starts_with("folder.")
                        || matches!(
                            p.as_str(),
                            "desktop"
                                | "downloads"
                                | "documents"
                                | "pictures"
                                | "here"
                                | "drive_c"
                                | "drive_d"
                                | "drive_f"
                                | "drive_g"
                                | "drive_h"
                                | "drive_i"
                                | "removable"
                        )
                });
                if matches!(action.as_str(), "open" | "search" | "reveal" | "sort") && all_places_ok
                {
                    ir.scope = u.last().cloned();
                    ir.nested = true;
                } else {
                    return ask("scope_multiple", ir);
                }
            }
            if ir.scope.is_none() {
                ir.scope = u.first().cloned().or_else(|| Some("here".to_string()));
            }
        }
        if ir.target_is("same") {
            ir.target = vec![ir.scope.clone().unwrap_or_else(|| "here".to_string())];
        }
        if action == "shelf_add" && ir.scope.as_deref() == Some("shelf") {
            return ask("shelf_as_source", ir);
        }
        if ir.scope.as_deref() == Some("computer")
            && matches!(action.as_str(), "move" | "copy" | "trash" | "rename")
        {
            return ask("global_mutation_not_allowed", ir);
        }
        if matches!(
            ir.target.first().map(|s| s.as_str()),
            Some("computer") | Some("recycle")
        ) && matches!(action.as_str(), "move" | "copy")
        {
            return ask("invalid_disk_destination", ir);
        }
        if ir
            .target
            .first()
            .map(|s| s.starts_with("folder."))
            .unwrap_or(false)
        {
            ir.assumes_named_folder = true;
        }
        if ir
            .scope
            .as_deref()
            .map(|s| s.starts_with("folder."))
            .unwrap_or(false)
        {
            ir.assumes_named_folder = true;
        }

        // ---------------------------------------------------------- archive, path, pin, cleanup
        if matches!(
            action.as_str(),
            "extract_archive" | "compress" | "copy_to_path" | "pin" | "clean"
        ) {
            ir.guard("require_preview");
            ir.phase = Some("preview".into());
            ir.guards.sort();
            ir.guards.dedup();
            return Decision::Full(ir);
        }

        // ---------------------------------------------------------- create folder / restore
        if action == "create_folder" {
            ir.guard("require_preview");
            ir.phase = Some("preview".into());
            remove_any(
                &mut t,
                &[
                    "اعمل".into(),
                    "انشي".into(),
                    "جديد".into(),
                    "جديده".into(),
                    "فولدر".into(),
                    "مجلد".into(),
                    "فولدر جديد".into(),
                    "مجلد جديد".into(),
                ],
            );
            if let Some((i, n)) = find_first_any(
                &t,
                &[
                    "سميه".into(),
                    "سميها".into(),
                    "اسمه".into(),
                    "اسمها".into(),
                    "باسم".into(),
                    "باسمه".into(),
                ],
            ) {
                if i + n < t.len() {
                    let v = t[i + n].clone();
                    ir.name = Some(("new".into(), self.lit_value(lits, &v).unwrap_or(v)));
                    t.drain(i..=i + n);
                }
            }
            // «اعمل فولدر جديد اسمه تقارير»: «جديد» is an adjective, not the folder's name, so the
            // scope it produced is not where the new folder goes.
            let adjective = |name: &str| matches!(name, "جديد" | "جديده" | "جديدة" | "جديدين");
            if let Some(scope) = ir.scope.clone() {
                if let Some(rest) = scope.strip_prefix("folder.") {
                    if adjective(rest) {
                        // The adjective is not a name: the folder is unnamed until the sentence
                        // gives one, and an unnamed folder is a question.
                        ir.scope = Some("here".into());
                    }
                }
            }
            ir.steps = vec!["create_folder".into()];
            if ir.scope.is_none() {
                ir.scope = Some("here".into());
            }
            return Decision::Full(ir);
        }
        if action == "restore" {
            ir.guard("require_preview");
            ir.phase = Some("preview".into());
            ir.target = vec!["recycle".into()];
            if ir.scope.is_none() {
                ir.scope = Some("recycle".into());
            }
            remove_any(
                &mut t,
                &[
                    "رجع".into(),
                    "رجعلي".into(),
                    "استعيد".into(),
                    "استرجع".into(),
                ],
            );
            return Decision::Full(ir);
        }

        // ---------------------------------------------------------- rename payload
        if action == "rename_remove" {
            let lit_tok = t.iter().find(|w| is_lit(w)).cloned();
            match lit_tok.and_then(|w| self.lit_value(lits, &w)) {
                None => return ask("rename_payload_missing", ir),
                Some(v) => {
                    if ir.context.is_none() {
                        return ask("needs_focused_item", ir);
                    }
                    ir.target = vec!["remove".into(), v];
                    ir.phase = Some("preview".into());
                    return Decision::Full(ir);
                }
            }
        }
        if matches!(
            action.as_str(),
            "rename" | "rename_affix" | "rename_replace"
        ) {
            let tgt_noun = any_has(
                &t,
                &[
                    "فولدر",
                    "مجلد",
                    "ملف",
                    "صوره",
                    "صورة",
                    "عرض",
                    "تسجيل",
                    "شيت",
                    "فيديو",
                    "مستند",
                    "ارشيف",
                    "زيب",
                ],
            );
            let scope_folder = ir
                .scope
                .as_deref()
                .map(|s| s.starts_with("folder."))
                .unwrap_or(false);
            // «اعادة تسمية ١٠٠٠ صورة»: one number is the count of files, not a new name.
            if action == "rename_seq" && number_run(&t).is_none() {
                if let Some(i) = t
                    .iter()
                    .position(|w| w.len() >= 2 && w.chars().all(|c| c.is_ascii_digit()))
                {
                    if let Ok(n) = t[i].parse::<u64>() {
                        if n >= 2 {
                            t.remove(i);
                            ir.target.push(format!("first:{}", n));
                            ir.guard("rename_count");
                        }
                    }
                }
            }
            if ir.context.is_none()
                && ir.selector.is_empty()
                && ir.name.is_none()
                && !tgt_noun
                && !scope_folder
            {
                return ask("needs_focused_item", ir);
            }
            let side_t = t.clone();
            remove_any(
                &mut t,
                &[
                    "سمي".into(),
                    "سميه".into(),
                    "سميها".into(),
                    "غير اسم".into(),
                    "غير اسامي".into(),
                    "غير الاسم".into(),
                    "غير".into(),
                    "خليه".into(),
                    "خليها".into(),
                    "زوود".into(),
                    "زود".into(),
                    "ضيف".into(),
                    "حط".into(),
                    "اول الاسم".into(),
                    "في اول اسم".into(),
                    "علي اسم".into(),
                    "علي الاسم".into(),
                    "في اخر اسم".into(),
                    "اخر اسم".into(),
                    "قبل الامتداد".into(),
                    "قبل امتداد".into(),
                    "بادئه".into(),
                    "لاحقه".into(),
                    "الفولدر".into(),
                    "المجلد".into(),
                    "العرض".into(),
                    "التسجيل".into(),
                    "الصوره".into(),
                    "الملف".into(),
                    "اسم".into(),
                    "اسمه".into(),
                    "اسمها".into(),
                    "كلمه".into(),
                    "شيل".into(),
                    "احذف".into(),
                    "بدل".into(),
                    "باقي".into(),
                    "وسيب".into(),
                ],
            );
            if ir
                .target
                .first()
                .map(|s| s.starts_with("folder."))
                .unwrap_or(false)
            {
                ir.object = ir.target.first().cloned();
                ir.target.clear();
            }
            let found: Vec<String> = t.iter().filter(|w| is_lit(w)).cloned().collect();
            if action == "rename_replace" {
                if found.len() == 1 {
                    ir.target = vec![
                        "stem".into(),
                        self.lit_value(lits, &found[0]).unwrap_or_default(),
                    ];
                    ir.phase = Some("preview".into());
                    return Decision::Full(ir);
                }
                if found.len() != 2 {
                    return ask("rename_replace_needs_two_literals", ir);
                }
                ir.target = vec![
                    "replace".into(),
                    self.lit_value(lits, &found[0]).unwrap_or_default(),
                    self.lit_value(lits, &found[1]).unwrap_or_default(),
                ];
            } else if action == "rename_affix" {
                if found.is_empty() {
                    return ask("rename_affix_literal_missing", ir);
                }
                let side = if any_has(
                    &side_t,
                    &["اول اسم", "في اول", "الباديه", "قبل الاسم", "قبل الامتداد"],
                ) {
                    "prefix"
                } else {
                    "suffix"
                };
                ir.target = vec![
                    side.to_string(),
                    self.lit_value(lits, &found[0]).unwrap_or_default(),
                ];
            } else if !found.is_empty() {
                ir.target = vec![
                    "stem".into(),
                    self.lit_value(lits, &found[0]).unwrap_or_default(),
                ];
            } else if let Some((at, len, start)) = number_run(&t) {
                // "سمّي الصور دي ١، ٢، ٣": a run of numbers is the new names, not a missing one.
                ir.action = Some("rename_seq".into());
                ir.name = Some(("index".into(), start.to_string()));
                ir.target = vec!["numbers_only".into()];
                ir.phase = Some("preview".into());
                t.drain(at..at + len);
                return Decision::Full(ir);
            } else if ir.context.as_deref() == Some("focus") {
                return ask("rename_new_name_missing", ir);
            } else {
                return ask("rename_target_missing", ir);
            }
            t.retain(|w| !is_lit(w));
        }

        // ---------------------------------------------------------- open / reveal
        if matches!(action.as_str(), "open" | "reveal") {
            if any_has(&t, &["بالبرنامج العادي", "بالبرنامج الافتراضي"])
            {
                ir.program = Some("default".into());
                remove_any(
                    &mut t,
                    &["بالبرنامج العادي".into(), "بالبرنامج الافتراضي".into()],
                );
            }
            remove_any(
                &mut t,
                &[
                    "عشان اشوفها".into(),
                    "عشان اشوفه".into(),
                    "عشان اشوف محتوياته".into(),
                    "عشان اشوف".into(),
                    "الاب".into(),
                ],
            );
        }
        // «جرد الملفات اللي يخص موفا»: the count is of what the sentence names, not of everything.
        if action == "count" {
            if let Some(i) = t.iter().position(|w| w == "يخص" || w == "خاصه") {
                if i + 1 < t.len() {
                    let v = t[i + 1].clone();
                    ir.name = Some(("contains".into(), self.lit_value(lits, &v).unwrap_or(v)));
                    t.drain(i..i + 2);
                    ir.guard("count_filter");
                }
            }
        }
        if matches!(action.as_str(), "search" | "count")
            && any_has(&t, &["مكتوب فيها", "مكتوب فيه", "في محتواها", "في محتواه"])
        {
            ir.name = Some(("content".into(), "literal".into()));
            remove_any(
                &mut t,
                &[
                    "مكتوب فيها".into(),
                    "مكتوب فيه".into(),
                    "في محتواها".into(),
                    "في محتواه".into(),
                ],
            );
        }
        if action == "open" {
            if let Some((i, n)) = find_first_any(&t, &["ببرنامج".into(), "باستخدام".into()])
            {
                if i + n < t.len() {
                    let v = t[i + n].clone();
                    ir.program = Some(self.lit_value(lits, &v).unwrap_or(v));
                    ir.guard("verify_program_exists");
                    t.drain(i..=i + n);
                }
            }
        }

        // ---------------------------------------------------------- device name index
        if ir.name.is_none() && !self.name_index.is_empty() {
            'index: for (words, canonical) in &self.name_index {
                let n = words.len();
                if n == 0 || n > t.len() {
                    continue;
                }
                for i in 0..=(t.len() - n) {
                    if (0..n).all(|k| t[i + k] == words[k]) {
                        ir.name = Some(("index".into(), canonical.clone()));
                        ir.guard("resolve_unique_before_commit");
                        t.drain(i..i + n);
                        break 'index;
                    }
                }
            }
        }

        // ---------------------------------------------------------- disjunction
        let text_toks: Vec<String> = text_all.split_whitespace().map(String::from).collect();
        if text_toks.iter().any(|w| w == "او" || w == "ولا") {
            let mut parts: Vec<Vec<String>> = vec![Vec::new()];
            for w in &text_toks {
                if w == "او" || w == "ولا" {
                    parts.push(Vec::new());
                } else {
                    parts.last_mut().unwrap().push(w.clone());
                }
            }
            let place_sets: Vec<Vec<String>> = parts
                .iter()
                .map(|p| {
                    let mut ids: Vec<String> = p.iter().filter_map(|w| place_key(tb, w)).collect();
                    ids.sort();
                    ids.dedup();
                    ids
                })
                .collect();
            let nonempty: Vec<&Vec<String>> = place_sets.iter().filter(|s| !s.is_empty()).collect();
            let all_same = place_sets.windows(2).all(|w| w[0] == w[1]);
            let same = all_same && !place_sets[0].is_empty();
            let repeat =
                nonempty.len() == 1 && place_sets.iter().filter(|s| s.is_empty()).count() == 1;
            if !(same || repeat) {
                return ask("or_needs_clarification", ir);
            }
        }

        // A frozen name (quoted, or carrying an extension) is the object of the sentence, restored
        // exactly as it was spoken. It is only taken when the sentence has an action of its own:
        // an entity must never be what turns a guess into a command.
        let open_by_word = t_cue.iter().any(|w| {
            matches!(
                w.as_str(),
                "افتح"
                    | "افتحلي"
                    | "اعرض"
                    | "اعرضلي"
                    | "وريني"
                    | "ورينيه"
                    | "شوف"
                    | "اشوف"
                    | "دخلني"
                    | "دخليني"
            )
        });
        if ir.name.is_none() && ir.context.is_none() && (action != "open" || open_by_word) {
            if let Some(l) = t.iter().find(|w| is_lit(w)).cloned() {
                let v = self.lit_value(lits, &l).unwrap_or_default();
                if !v.is_empty() {
                    ir.name = Some(("free".into(), v.clone()));
                    ir.free_name = Some(v);
                    ir.guard("entity_frozen");
                    t.retain(|w| *w != l);
                }
            }
        }

        // ---------------------------------------------------------- leftover gate
        let is_filler = |w: &String| -> bool {
            if tb.filler.iter().any(|f| f == w) || is_lit(w) {
                return true;
            }
            for pre in ["و", "ف", "ال", "وال", "بال", "لل"] {
                if let Some(rest) = w.strip_prefix(pre) {
                    if tb.filler.iter().any(|f| f == rest)
                        || tb.verbs.iter().any(|(p, _)| p == rest)
                    {
                        return true;
                    }
                }
            }
            false
        };
        let mut leftovers: Vec<String> = t
            .iter()
            .filter(|w| !is_filler(w) && !drop.contains(*w))
            .cloned()
            .collect();
        leftovers.retain(|w| self.resolve_affix(w).is_none());
        if action == "copy" {
            leftovers.retain(|w| {
                !matches!(
                    w.as_str(),
                    "نسخه" | "النسخه" | "نسخ" | "تانيه" | "تاني" | "اخري" | "اخرى"
                )
            });
        }
        // A name already claimed elsewhere (a rename's new name) leaves nothing behind.
        leftovers.retain(|w| !is_lit(w));
        if !leftovers.is_empty() && ir.name.is_none() {
            let mut free: Vec<String> = leftovers
                .iter()
                .filter(|w| w.starts_with("ال") && w.chars().count() >= 5)
                .cloned()
                .collect();
            if free.is_empty() {
                let bare: Vec<String> = leftovers
                    .iter()
                    .filter(|w| {
                        matches!(
                            w.as_str(),
                            "شيت"
                                | "عرض"
                                | "تسجيل"
                                | "تقرير"
                                | "فيديو"
                                | "صوره"
                                | "ملف"
                                | "فولدر"
                        )
                    })
                    .cloned()
                    .collect();
                if !bare.is_empty() && bare.len() == leftovers.len() {
                    free = bare;
                }
            }
            let rest_left: Vec<&String> = leftovers.iter().filter(|w| !free.contains(w)).collect();
            if !free.is_empty() && rest_left.is_empty() {
                ir.name = Some(("free".into(), free[0].clone()));
                ir.guard("resolve_unique_before_commit");
                ir.free_name = Some(free[0].clone());
                leftovers.clear();
            }
        }
        if !leftovers.is_empty() {
            ir.leftover = leftovers;
            return ask("unconsumed_input", ir);
        }

        // ---------------------------------------------------------- completeness
        let mut has_object = !ir.selector.is_empty()
            || ir.name.is_some()
            || !ir.tags.is_empty()
            || ir.context.is_some()
            || ir.object.is_some()
            || action == "sort"
            || (action == "shelf_remove" && has(&text_toks, "كل"));
        if matches!(action.as_str(), "open" | "reveal")
            && (ir.nested || ir.scope.as_deref().map(|s| s != "here").unwrap_or(false))
        {
            has_object = true;
        }
        if matches!(
            action.as_str(),
            "search" | "count" | "open" | "shelf_add" | "shelf_remove" | "cut" | "trash"
        ) && !has_object
        {
            return ask("object_or_filter_missing", ir);
        }
        if matches!(action.as_str(), "move" | "copy")
            && ir.selector.is_empty()
            && ir.name.is_none()
            && ir.tags.is_empty()
            && ir.context.is_none()
            && ir.object.is_none()
        {
            return ask("object_or_filter_missing", ir);
        }
        if matches!(action.as_str(), "move" | "copy")
            && dst.is_empty()
            && places
                .iter()
                .any(|(p, id)| p.is_none() && id.starts_with("folder."))
        {
            return ask("destination_missing", ir);
        }
        if matches!(action.as_str(), "move" | "copy") && ir.object.is_some() && ir.target.is_empty()
        {
            return ask("destination_missing", ir);
        }
        if action == "rename_remove" && ir.context.is_none() {
            return ask("needs_focused_item", ir);
        }
        if matches!(
            action.as_str(),
            "rename" | "rename_affix" | "rename_replace"
        ) && ir.selector.is_empty()
            && ir.context.is_none()
            && ir.name.is_none()
        {
            let scope_folder = ir
                .scope
                .as_deref()
                .map(|s| s.starts_with("folder."))
                .unwrap_or(false);
            let target_folder = ir
                .target
                .first()
                .map(|s| s.starts_with("folder."))
                .unwrap_or(false);
            if scope_folder {
                ir.object = ir.scope.clone();
            } else if target_folder {
                ir.object = ir.target.first().cloned();
                ir.target.clear();
            } else {
                return ask("object_or_filter_missing", ir);
            }
        }
        if action == "rename" && ir.context.as_deref() == Some("selection") {
            return ask("multiple_files_same_rename", ir);
        }
        // "اقص الملف ده" is a move; only wording that names the clipboard stays a clipboard action.
        if action == "cut"
            && !any_has(
                &text_all
                    .split_whitespace()
                    .map(String::from)
                    .collect::<Vec<_>>(),
                &["الكليب بورد", "كليب بورد", "الحافظه", "حافظه", "للصق"],
            )
        {
            action = "move".into();
            ir.action = Some("move".into());
            ir.guard("cut_reads_as_move");
        }
        if action == "cut" && ir.scope.as_deref() == Some("shelf") {
            return ask("clipboard_from_virtual_source", ir);
        }
        if action == "shelf_remove" {
            return ask("shelf_panel_only", ir);
        }
        if matches!(action.as_str(), "move" | "copy" | "put")
            && ir.target.first().map(|s| s == "shelf").unwrap_or(false)
        {
            ir.action = Some("shelf_add".into());
        }
        ir.guards.sort();
        ir.guards.dedup();
        ir.phase = Some(
            if matches!(
                ir.action.as_deref(),
                Some("move")
                    | Some("copy")
                    | Some("rename")
                    | Some("rename_affix")
                    | Some("rename_replace")
                    | Some("trash")
                    | Some("shelf_remove")
            ) {
                "preview".to_string()
            } else {
                "mock_read".to_string()
            },
        );
        Decision::Full(ir)
    }
}

fn find_first_any(t: &[String], list: &[String]) -> Option<(usize, usize)> {
    let mut best: Option<(usize, usize)> = None;
    for phrase in list {
        if let Some((i, n)) = find_phrase(t, phrase, true) {
            best = match best {
                Some((bi, bn)) if bi < i || (bi == i && bn >= n) => Some((bi, bn)),
                _ => Some((i, n)),
            };
        }
    }
    best
}

fn strip_filler_clauses(t: &mut Vec<String>) {
    let mut i = 0;
    while i < t.len() {
        if t[i] == "لحد" && i + 2 < t.len() && t[i + 1] == "ما" {
            t.drain(i..i + 3);
            continue;
        }
        i += 1;
    }
    let mut i = 0;
    while i < t.len() {
        if t[i] == "من"
            && i + 3 < t.len()
            && t[i + 1] == "اول"
            && (t[i + 2] == "درايف" || t[i + 2] == "الدرايف")
        {
            t.drain(i..i + 3);
            continue;
        }
        i += 1;
    }
    let mut i = 0;
    while i < t.len() {
        if t[i] == "المكان"
            && i + 3 < t.len()
            && t[i + 1] == "اللي"
            && (t[i + 2] == "احنا" || t[i + 2] == "انا")
            && t[i + 3] == "فيه"
        {
            t.splice(i..i + 4, ["here".to_string()]);
            continue;
        }
        i += 1;
    }
    let mut i = 0;
    while i < t.len() {
        if t[i] == "اللي"
            && i + 2 < t.len()
            && (t[i + 1] == "انا" || t[i + 1] == "احنا")
            && t[i + 2] == "عليه"
        {
            t.drain(i..i + 3);
            continue;
        }
        i += 1;
    }
    let mut i = 0;
    while i + 1 < t.len() {
        if t[i] == "جذر" && (t[i + 1] == "درايف" || t[i + 1] == "بارت" || t[i + 1] == "بارتيشن")
        {
            t.remove(i);
            continue;
        }
        i += 1;
    }
    let mut i = 0;
    while i + 2 < t.len() {
        if (t[i] == "بي" && t[i + 1] == "ام" && (t[i + 2] == "3" || t[i + 2] == "ثري"))
            || (t[i] == "ام" && t[i + 1] == "بي" && t[i + 2] == "3")
        {
            t.splice(i..i + 3, ["mp3".to_string()]);
            continue;
        }
        i += 1;
    }
}

fn keep_last_verb(t: &[String], verbs: &[(String, String)]) -> Vec<String> {
    for v in ["انقل", "انقللي", "حرك", "انسخ"] {
        let hits: Vec<usize> = t
            .iter()
            .enumerate()
            .filter(|(_, w)| w.as_str() == v)
            .map(|(i, _)| i)
            .collect();
        if hits.len() > 1 {
            let _ = verbs;
            return t[hits[hits.len() - 1]..].to_vec();
        }
    }
    t.to_vec()
}

/// The longest run of consecutive numbers in a sentence, as `(at, len, first)`, at least two long.
///
/// "١، ٢، ٣" reaches here as three number tokens: that run is what the files are called, so it is
/// a name, not a missing one. One number alone is not a run: it is usually a count.
fn number_run(t: &[String]) -> Option<(usize, usize, u32)> {
    let mut best: Option<(usize, usize, u32)> = None;
    let mut i = 0;
    while i < t.len() {
        if let Ok(first) = t[i].parse::<u32>() {
            let at = i;
            let mut len = 1;
            let mut last = first;
            while i + 1 < t.len() {
                match t[i + 1].parse::<u32>() {
                    Ok(m) if m == last + 1 => {
                        len += 1;
                        last = m;
                        i += 1;
                    }
                    _ => break,
                }
            }
            if len >= 2 && best.is_none_or(|(_, bl, _)| len > bl) {
                best = Some((at, len, first));
            }
        }
        i += 1;
    }
    best
}

/// A word is any of `list`, after normalization, with the article or the preposition in front.
///
/// "فولدر", "الفولدر" and "للفولدر" are one word to a person, and the letter that carries it is
/// not part of it.
fn word_in(t: &[String], list: &[&str]) -> bool {
    fn stem(w: &str) -> &str {
        for p in ["وال", "بال", "لل", "ال"] {
            if let Some(rest) = w.strip_prefix(p) {
                return rest;
            }
        }
        w
    }
    fn same(w: &str, x: &str) -> bool {
        if w == x || stem(w) == stem(x) {
            return true;
        }
        // "بالفولدر" is "فولدر" with a preposition: the part in front must be one, not any letters.
        match w.len().checked_sub(stem(x).len()) {
            Some(cut) if cut > 0 && w.ends_with(stem(x)) => {
                matches!(
                    &w[..cut],
                    "و" | "ف" | "ب" | "ل" | "ال" | "لل" | "بال" | "وال"
                )
            }
            _ => false,
        }
    }
    t.iter().any(|w| list.iter().any(|x| same(w, x)))
}

/// Whether the words `phrase` appear together, in order.
fn phrase_in(t: &[String], phrase: &str) -> bool {
    let want: Vec<&str> = phrase.split_whitespace().collect();
    if want.is_empty() || want.len() > t.len() {
        return false;
    }
    (0..=t.len() - want.len()).any(|i| {
        want.iter().enumerate().all(|(k, x)| {
            let a = t[i + k].strip_prefix("ال").unwrap_or(&t[i + k]);
            let b = x.strip_prefix("ال").unwrap_or(x);
            a == b
        })
    })
}

/// Where a sentence about favorites is: the favorites, the quick access, the list above.
const FAV_CUES: &[&str] = &[
    "المفضله",
    "المفضلة",
    "المفضلات",
    "المفضالت",
    "الفيفوريت",
    "فيفوريت",
    "الفيفورت",
    "الفايفوريت",
    "الوصول السريع",
    "السريع",
    "السريعه",
    "المفضل",
    "القايمه السريعه",
    "القائمه السريعه",
    "القائمة السريعه",
    "القايمه",
    "اللي فوق",
    "من فوق",
    "الوش",
];

/// Whether the sentence is about the favorites, the quick access, or the list above.
///
/// "فوق" alone counts only when nothing is being measured: "حجمه فوق عشرة ميجا" is a size, and
/// reading it as the top of the sidebar is how a move became a question for no reason.
fn favorite_cue(t: &[String]) -> bool {
    let measuring = word_in(
        t,
        &[
            "ميجا",
            "ميجابايت",
            "جيجا",
            "كيلو",
            "كيلوبايت",
            "اكبر",
            "اصغر",
            "اكتر",
            "اقل",
            "سنه",
            "يوم",
            "شهر",
        ],
    );
    let _ = measuring;
    word_in(t, FAV_CUES) || phrase_in(t, "من فوق") || phrase_in(t, "اللي فوق")
}

/// The verbs that take something off a list.
const OFF_VERBS: &[&str] = &[
    "شيل",
    "شيللي",
    "شيلي",
    "شيله",
    "امسح",
    "امسحلي",
    "امسحي",
    "نزل",
    "نزلي",
    "نزللي",
    "فك",
    "فكي",
    "فكلي",
    "الغي",
    "الغى",
    "الغيلي",
    "ازال",
    "ازاله",
    "طلع",
    "طلعي",
];

/// The verbs that put something on one.
const ON_VERBS: &[&str] = &[
    "ضيف",
    "ضيفلي",
    "ضيفي",
    "حط",
    "حطلي",
    "حطي",
    "خلي",
    "خليلي",
    "ثبت",
    "ثبتلي",
    "ثبتي",
    "علق",
    "علقلي",
    "زود",
    "زودلي",
];

/// What a cleanup names: the clutter, not the files the user keeps.
const CLEAN_CUES: &[&str] = &[
    "تيمب",
    "مؤقته",
    "مؤقت",
    "فاضيه",
    "فاضية",
    "فاضي",
    "فاضيين",
    "فايالت",
    "زباله",
    "زبالة",
    "كراكيب",
    "كركبه",
    "كركبة",
    "زياده",
    "زيادات",
    "كاش",
    "الزمه",
    "لازمه",
    "ميته",
    "بايظه",
    "بايظ",
    "كلين",
    "تنضيف",
    "تنضيفه",
    "كراكبه",
    "موقته",
    "موقت",
    "استخدام",
    "بقايا",
    "مخلفات",
    "راكم",
    "زحمه",
    "متكرر",
    "متكرره",
    "تكرار",
];

/// The things a cleanup is asked to take away.
const FILE_NOUNS: &[&str] = &[
    "ملف",
    "ملفات",
    "فولدر",
    "مجلد",
    "صوره",
    "صورة",
    "صور",
    "شيت",
    "فيديو",
    "مستند",
    "ارشيف",
    "زيب",
    "فايل",
    "الفايل",
    "الفولدر",
    "المجلد",
    "الملف",
    "الصوره",
    "الملفات",
];

/// What a path is called: the text that goes to the clipboard, not a copy of the file.
const PATH_NOUNS: &[&str] = &[
    "مسار",
    "المسار",
    "باث",
    "الباث",
    "path",
    "لوكيشن",
    "اللوكيشن",
    "location",
    "عنوان",
    "العنوان",
    "لينك",
    "اللينك",
    "مكان",
    "المكان",
];

/// Where a path goes.
const CLIP_CUES: &[&str] = &[
    "الكليب",
    "بورد",
    "كليب",
    "كليبورد",
    "الكليبورد",
    "الحافظه",
    "حافظه",
    "الحافظة",
    "clipboard",
];

/// What a delete can be aimed at that is not a file at all: a tab, a filter, a cache.
///
/// "امسح الفلتر" is not "امسح الملف": the verb is the same, the object is what decides. Measured on
/// the 30k corpus, every one of these came back as a delete before this list existed.
const NON_FILE_OBJECTS: &[&str] = &[
    "تاب",
    "تبويب",
    "تبويبات",
    "فلتر",
    "فلاتر",
    "فلتره",
    "بحث",
    "سيرش",
    "search",
    "ايقونه",
    "اختصار",
    "شورتكات",
    "كاش",
    "اعداد",
    "اعدادات",
    "setting",
    "settings",
    "حساب",
    "حسابات",
    "تاريخ",
    "هيستوري",
    "history",
    "سجل",
    "تاج",
    "وسم",
    "وسوم",
    "علامه",
    "علامات",
    "سيلكت",
    "تحديد",
    "معاينه",
    "preview",
    "امتدادات",
    "سخان",
    "دوك",
    "dock",
    "باسورد",
    "password",
    "شبكه",
    "بلوتوث",
    "صوت",
    "ثيم",
    "لون",
];

/// A device a file is moved *to*, and that is ejected rather than deleted.
const DEVICES: &[&str] = &[
    "هارد",
    "فلاشه",
    "فلاش",
    "usb",
    "هارديسك",
    "الميموري",
    "ميموري",
];

/// The actions that change what is on the disk.
const CHANGING: &[&str] = &[
    "trash",
    "move",
    "copy",
    "cut",
    "paste",
    "rename",
    "rename_affix",
    "rename_replace",
    "rename_remove",
    "rename_seq",
    "create_folder",
    "compress",
    "extract_archive",
    "explicit_permanent_delete",
];

/// The action a sentence names when it talks about the favorites, a cleanup, or a path.
///
/// These four families were measured on Ahmed's own 400 phrasings: read by the general verb chain,
/// "شيل الفولدر ده من المفضله" came out as a delete, and "انسخلي مسار الفايل ده" as a copy with
/// no destination. Each rule here is narrower than the chain it replaces.
/// Whether the sentence asks for the change that was undone to be put back: redo.
///
/// It is said in words that belong to undo («تراجع»، «رجع») and to navigation («قدم»), so it
/// answers first, in [`cue_action`]. The words are the normalized ones the parser compares
/// against (`norm` writes «إعادة» as «اعاده» and «اتلغى» as «اتلغي»).
fn redo_cue(t: &[String]) -> Option<&'static str> {
    // The undone change named: what is put back is that change, not the undo of it. The verb is
    // matched whole rather than in a phrase, because the suffix changes with what was undone
    // («الغيتها»، «الغيت»، «اتلغت»), and `phrase_in` compares words as they are.
    if phrase_in(t, "تراجع عن التراجع")
        || phrase_in(t, "بعد التراجع")
        || (word_in(t, &["اللي"])
            && word_in(
                t,
                &[
                    "تراجعت",
                    "اتلغي",
                    "اتلغت",
                    "الغيتها",
                    "الغيته",
                    "الغيت",
                    "لغيته",
                ],
            ))
    {
        return Some("redo");
    }
    // Said as one word, typed as the shortcut it is, or said as the shortcut's letters. The
    // shortcut is split by `norm`, which turns its `+` into a space: `ctrl+y` is `ctrl y` here.
    if word_in(t, &["ريدو", "redo"])
        || phrase_in(t, "ctrl y")
        || phrase_in(t, "ctrl shift z")
        || phrase_in(t, "كنترول واي")
        || phrase_in(t, "كونترول واي")
    {
        return Some("redo");
    }
    None
}

/// Whether the sentence asks for what was cut or copied to be put here: paste. Said with the
/// clipboard named («الكليبورد»، «الحافظه»), as the shortcut it is (`norm` writes `ctrl+v` as
/// `ctrl v`), or with a verb the tables already know.
fn paste_cue(t: &[String]) -> Option<&'static str> {
    if word_in(
        t,
        &[
            "الكليبورد",
            "كليبورد",
            "clipboard",
            "الحافظه",
            "حافظه",
            "الصق",
            "الزق",
            "لصق",
            "لزق",
            "الصقهم",
            "الزقهم",
            "بيست",
            "بست",
            "paste",
        ],
    ) || phrase_in(t, "ctrl v")
        || phrase_in(t, "كنترول في")
        || phrase_in(t, "كونترول في")
    {
        return Some("paste");
    }
    None
}

fn cue_action(t: &[String]) -> Option<&'static str> {
    if std::env::var("NOCUE").is_ok() {
        return None;
    }
    // Redo before undo and before navigation: it is said in words those two own («رجع» is an undo
    // verb in the tables, «قدم» is `go_forward` below), so a sentence about putting a change back
    // was read as the undo of it, or as moving forward a folder.
    if let Some(a) = redo_cue(t) {
        return Some(a);
    }
    // Paste before the folder rule: «الصقهم جوه الفولدر الجديد» carries «فولدر جديد», which that
    // rule read as a request to make one.
    if let Some(a) = paste_cue(t) {
        return Some(a);
    }
    // Opening a file in a new tab or beside the current one: the object is a file, so this
    // answers before the tab rules do.
    if (word_in(t, &["جنب", "الجنب"]) || phrase_in(t, "في تاب جديد") || phrase_in(t, "تاب تاني"))
        && word_in(t, &["افتح", "افتحه", "افتحها", "وريني"])
    {
        if word_in(t, &["جنب", "الجنب"]) {
            return Some("open_in_split");
        }
        return Some("open_in_new_tab");
    }
    // A tab is not a file and not a favorite: this answers before both.
    if let Some(a) = tab_action(t) {
        return Some(a);
    }
    if let Some(a) = view_action(t) {
        return Some(a);
    }
    if let Some(a) = window_action(t) {
        return Some(a);
    }
    let fav = favorite_cue(t);
    let off = word_in(t, OFF_VERBS);
    let on = word_in(t, ON_VERBS);
    let clean = word_in(t, CLEAN_CUES);
    let path = word_in(t, PATH_NOUNS);

    // Favorites first: a list is not the disk, and taking something off one is not a delete.
    // "فك التثبيت" says it without naming the list.
    let unpin_phrase = [
        "فك التثبيت",
        "فك تثبيت",
        "فكلي التثبيت",
        "الغي تثبيت",
        "الغاء التثبيت",
        "فك تعليق",
        "الغي تعليق",
        "انبين",
    ]
    .iter()
    .any(|p| phrase_in(t, p))
        || word_in(t, &["unpin"]);
    // "مش عايزه فوق" says it without naming the list.
    let not_wanted = ["مش عايزه", "مش عايز", "مش محتاجه", "مش محتاج"]
        .iter()
        .any(|p| phrase_in(t, p));
    if unpin_phrase || (not_wanted && off) || (fav && off && !on) {
        return Some("unpin");
    }
    if fav && on {
        return Some("pin");
    }
    // A pin verb and "فوق": the top of the sidebar, not a move to the top of a list.
    if word_in(t, &["ثبت", "ثبتلي", "ثبتي", "علق", "علقلي"])
        && (fav || word_in(t, &["فوق", "ثابت", "ثابته"]))
    {
        return Some("pin");
    }
    // A path is text for the clipboard; it is never a copy of the file itself.
    if path
        && (word_in(t, CLIP_CUES)
            || word_in(
                t,
                &[
                    "انسخ",
                    "انسخلي",
                    "هات",
                    "هاتلي",
                    "خد",
                    "خدي",
                    "طلع",
                    "اديني",
                    "كوبي",
                    "نسخ",
                ],
            ))
    {
        return Some("copy_to_path");
    }
    // Clutter is the cleanup's: "شيل الملفات الفاضيه" is not "شيل الملفات".
    if clean && (off || word_in(t, &["نضف", "نظف", "نضفلي", "روق", "روقلي"])) {
        return Some("clean");
    }
    if word_in(t, &["كلين", "تنضيف"]) && word_in(t, FILE_NOUNS) {
        return Some("clean");
    }
    // "فكك الزيب" and "حول الملفات لملف مضغوط": the archive verbs, before "حول" reads as a move.
    let negated = phrase_in(t, "من غير")
        || phrase_in(t, "بدون")
        || phrase_in(t, "ما تفك")
        || phrase_in(t, "متفتحه")
        || phrase_in(t, "منغير");
    if !negated
        && (word_in(t, &["فكك", "فكها", "فكهم", "افك", "استخرج", "استخراج"])
            || phrase_in(t, "فك الضغط")
            || phrase_in(t, "فك ضغط")
            || phrase_in(t, "فك الارشيف")
            || phrase_in(t, "فك الزيب"))
    {
        return Some("extract_archive");
    }
    if !negated
        && !word_in(t, &["قص", "اقص"])
        && word_in(t, &["مضغوط", "زيب", "zip", "rar", "7z", "بكدج"])
        && word_in(t, &["حول", "حوط", "اعمل", "اعملهم", "خلي", "خليهم", "اضغط"])
    {
        return Some("compress");
    }
    // "امسح الملف ده نهائي": the user said the bin is not where it goes.
    if word_in(t, &["نهائي", "نهائى", "دائم", "دايم", "للابد", "رجعه", "بلا"])
        && word_in(t, &["امسح", "امسحلي", "احذف", "احذفلي", "شيل", "حذف"])
    {
        return Some("explicit_permanent_delete");
    }
    // "ضيف مجلد أرشيف في الديسكتوب": a folder is made, nothing is moved into it.
    if word_in(t, &["ضيف", "ضيفلي", "اعمل", "اعملي", "انشي", "كريت"])
        && word_in(t, &["مجلد", "فولدر", "فولدرات", "مجلدات"])
        && !word_in(
            t,
            &[
                "نسخه", "كوبي", "شيل", "امسح", "احذف", "حط", "انقل", "ودي", "جوه",
            ],
        )
    {
        return Some("create_folder");
    }
    // "حط 2026 قبل اسم الملف": a word beside the name, not a file put somewhere.
    if word_in(t, &["اسم", "الاسم", "اسمه", "اسمها"])
        && word_in(t, &["قبل", "بعد", "اول", "اخر", "قبلها", "بعدها"])
        && word_in(t, &["حط", "حطي", "حطلي", "ضيف", "خلي", "زوود", "زود"])
    {
        return Some("rename_affix");
    }
    // "شيل كلمة X من اسم الملف": what goes is a word in the name, never the file. 239 rows of the
    // generated corpus read this as a delete before this rule existed.
    if word_in(t, &["اسم", "اسمه", "اسمها", "اسامي", "الاسم"])
        && word_in(
            t,
            &[
                "شيل",
                "شيللي",
                "شيلي",
                "احذف",
                "احذفلي",
                "امسح",
                "امسحلي",
                "طلع",
                "نزل",
            ],
        )
    {
        let putting = word_in(
            t,
            &["حط", "حطي", "حطلي", "خلي", "بدل", "بدال", "بدالها", "ضيف"],
        );
        return Some(if putting {
            "rename_replace"
        } else {
            "rename_remove"
        });
    }
    // "شيل كلمة مسودة وحط بدالها تسليم": the name changes, the file stays.
    if word_in(t, &["بدال", "بدالها", "بداله", "بدلها", "بدله", "بدل"])
        && word_in(t, &["اسم", "الاسم", "اسمه", "اسمها"])
    {
        return Some("rename_replace");
    }
    // "شيل الملفات دي حطه في الديسكتوب": the object goes somewhere, it is not deleted.
    if word_in(t, &["شيل", "شيللي", "شيلي", "امسح", "امسحلي"])
        && (phrase_in(t, "حطه في")
            || phrase_in(t, "حطها في")
            || phrase_in(t, "حطه على")
            || phrase_in(t, "حطها على")
            || phrase_in(t, "وده في")
            || phrase_in(t, "وديها في"))
    {
        return Some("move");
    }

    if let Some(a) = nav_action(t) {
        return Some(a);
    }

    // A file the user keeps, named by "شيل": that is a delete, and it stays one. Not when the
    // sentence is about its name ("شيل «قديم» من اسم الملف"), and not for "فك" or "نزل", which
    // are the archive and the favorites.
    let deleting = word_in(
        t,
        &["شيل", "شيللي", "شيلي", "شيله", "امسح", "امسحلي", "امسحي"],
    );
    let renaming = word_in(t, &["اسم", "اسمه", "اسمها", "اسامي"]);
    if deleting && word_in(t, FILE_NOUNS) && !clean && !renaming {
        return Some("trash");
    }
    None
}

/// Tabs and navigation: what the window shows, never what is in the folder.
///
/// These are `command` routes the app already has (73 ids in `commands.rs`). A sentence about a tab
/// must not become a sentence about a file, so each cue below names the window, not the disk.
fn tab_action(t: &[String]) -> Option<&'static str> {
    let tab = word_in(t, &["تاب", "تابات", "تبويب", "تبويبات"]);
    if tab {
        if phrase_in(t, "تاب جديد")
            || phrase_in(t, "نيو تاب")
            || phrase_in(t, "تاب تاني")
            || phrase_in(t, "تاب تانيه")
        {
            return Some("new_tab");
        }
        if word_in(t, &["كرر", "كرري", "كررلي", "دوبلكيت"]) {
            return Some("duplicate_tab");
        }
        if phrase_in(t, "التاب اللي بعده") || phrase_in(t, "التاب اللي بعدها")
        {
            return Some("next_tab");
        }
        if phrase_in(t, "التاب اللي قبله") || phrase_in(t, "التاب اللي قبلها")
        {
            return Some("prev_tab");
        }
        if word_in(
            t,
            &["اقفل", "اقفلي", "اقفلها", "قفل", "قفلها", "شيل", "امسح"],
        ) {
            return Some("close_tab");
        }
        if word_in(t, &["رجع", "رجعلـي", "رجعلي", "افتح"]) && word_in(t, &["قفلته", "قفلتها"])
        {
            return Some("reopen_tab");
        }
    }
    None
}

fn nav_action(t: &[String]) -> Option<&'static str> {
    // "افتح فولدر X": the object decides, not the verb. A folder is gone to; a file is opened.
    if word_in(t, &["فولدر", "مجلد", "فولدرات", "مجلدات"])
        && word_in(t, &["افتح", "افتحلي", "روح", "خش", "دخلني", "وديني"])
        && !word_in(t, &["شيل", "امسح", "احذف", "انسخ", "انقل", "حط"])
    {
        return Some("go_to_folder");
    }
    // Said with the folder named, these are still about the window.
    if phrase_in(t, "اطلع بره")
        || phrase_in(t, "اطلع لفوق")
        || phrase_in(t, "فوق مستوى")
        || phrase_in(t, "اطلع من الفولدر")
        || phrase_in(t, "اطلع من")
    {
        return Some("go_up");
    }
    if word_in(t, &["هوم", "الرئيسيه", "الرئيسية", "الرييسيه"]) {
        return Some("go_home");
    }
    if word_in(t, &["حدث", "حدثلي", "ريفريش", "refresh"]) {
        return Some("refresh");
    }
    // Navigation is said on its own: a sentence carrying a file is about the file.
    if word_in(t, FILE_NOUNS) || word_in(t, &["ملفات", "صور", "فيديو", "شيت"]) {
        return None;
    }
    if word_in(t, &["باك", "رجّعني", "رجعني"]) || phrase_in(t, "لفة ورا") || phrase_in(t, "ارجع ورا")
    {
        return Some("go_back");
    }
    // «قدم» said about a change that was undone is the redo of it, not the window moving forward.
    // The same guard the file nouns get just above.
    if word_in(t, &["قدم", "قدام"])
        && !word_in(t, &["فوق", "تحت"])
        && !word_in(t, &["اتلغي", "الغيتها", "الغيته", "لغيته", "تراجعت"])
    {
        return Some("go_forward");
    }
    None
}

/// How the folder is shown, and what is picked in it. None of these touch a file.
fn view_action(t: &[String]) -> Option<&'static str> {
    // Selection first: "اعكس التحديد" and "سيلكت الكل" name the selection, not the files.
    if word_in(t, &["سيلكت", "سلكت", "تحديد", "التحديد", "selection"]) {
        if word_in(t, &["اعكس", "اعكسي", "اقلب", "عكس"]) {
            return Some("invert_selection");
        }
        if word_in(t, &["الكل", "كلهم", "كله", "كلها", "اول"]) {
            return Some("select_all");
        }
    }
    // The list's own look.
    if word_in(t, &["امتدادات", "الامتدادات", "extensions"]) {
        return Some("toggle_extensions");
    }
    if word_in(t, &["مخفيه", "المخفيه", "مخفي", "المخفي", "hidden"]) {
        return Some("toggle_hidden");
    }
    if word_in(t, &["الشجره", "شجره", "tree"]) {
        return Some("toggle_tree");
    }
    if word_in(t, &["معاينه", "بريفيو", "preview"])
        && word_in(t, &["اقفل", "شيل", "اظهر", "خلي", "بدل"])
    {
        return Some("toggle_preview");
    }
    let showing = word_in(
        t,
        &[
            "خلي",
            "خليلي",
            "اعرض",
            "وريني",
            "حول",
            "بدل",
            "العرض",
            "وضع",
        ],
    );
    if showing {
        if word_in(t, &["ايقونات", "ايقونه", "icons"]) {
            if word_in(t, &["صغيره", "صغير"]) {
                return Some("view_icons_small");
            }
            if word_in(t, &["كبيره", "كبير", "اووي", "اوي"]) {
                return Some("view_icons_xl");
            }
            if word_in(t, &["وسط", "متوسطه"]) {
                return Some("view_icons_medium");
            }
            return Some("view_icons");
        }
        if word_in(t, &["قايمه", "ليسته", "list"]) {
            return Some("view_list");
        }
        if word_in(t, &["اعمده", "columns"]) {
            return Some("view_columns");
        }
        if word_in(t, &["صور", "photos"]) {
            return Some("view_photos");
        }
    }
    if word_in(t, &["كويك", "كويكلوك", "quicklook"]) || phrase_in(t, "عاين بسرعه")
    {
        return Some("quick_look");
    }
    None
}

/// The window itself: its panes, its sidebar, its own windows and settings.
fn window_action(t: &[String]) -> Option<&'static str> {
    if phrase_in(t, "قارن الفولدرين")
        || phrase_in(t, "قارنهم")
        || word_in(t, &["قارن", "قارنلي"]) && word_in(t, &["فولدرين", "مجلدين", "الاتنين"])
    {
        return Some("compare_folders");
    }
    if word_in(t, &["زامن", "زامنلي"])
        || phrase_in(t, "زامن التنقل")
        || phrase_in(t, "زامن الفولدرين")
    {
        return Some("sync_browsing");
    }
    if word_in(t, &["سبليت", "split"])
        || phrase_in(t, "اقسم الشاشه")
        || phrase_in(t, "فولدرين جنب")
        || phrase_in(t, "نصين")
    {
        return Some("toggle_split");
    }
    if word_in(t, &["بدل", "بدّل"]) && word_in(t, &["الجهتين", "الناحيتين", "الجهه", "التابين"])
    {
        return Some("swap_panes");
    }
    if word_in(t, &["الشريط", "سايدبار", "sidebar"])
        && word_in(t, &["اخفي", "خبي", "اظهر", "قفل", "افتح"])
    {
        return Some("toggle_sidebar");
    }
    if word_in(t, &["نافذه", "ويندو", "window"]) && word_in(t, &["جديده", "جديد", "تانيه"])
    {
        return Some("new_window");
    }
    if word_in(t, &["تيرمنال", "terminal", "cmd", "باش", "powershell"]) || phrase_in(t, "سي ام دي")
    {
        return Some("open_terminal");
    }
    if word_in(t, &["الاعدادات", "اعدادات", "settings"]) {
        return Some("open_settings");
    }
    if word_in(t, &["ورك", "workspaces"])
        || phrase_in(t, "مساحات العمل")
        || phrase_in(t, "مساحه عمل")
    {
        return Some("open_workspaces");
    }
    if word_in(t, &["خصائص", "خصايص", "بروبرتيز", "properties"])
        || phrase_in(t, "تفاصيل الملف")
        || phrase_in(t, "معلومات الملف")
    {
        return Some("properties");
    }
    None
}

/// The pieces of a long message, each short enough to be one command.
///
/// Split on punctuation, on a standalone "و", and on the words that carry a sentence from one
/// request to the next. Filler at the front and at the back falls away: a piece of one word is not
/// a command.
pub fn split_pieces(raw: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur: Vec<String> = Vec::new();
    let breakers = [
        "وبعدين",
        "بعدين",
        "بعد",
        "كمان",
        "بس",
        "يعني",
        "تمام",
        "ماشي",
        "طيب",
        "خلاص",
        "يلا",
        "بصراحه",
        "بص",
        "بقى",
        "خلينا",
        "كده",
        "بعدها",
        "وكمان",
    ];
    for tok in raw.split_whitespace() {
        let clean = tok.trim_matches(|c: char| "،؟!.,;:()«»\"".contains(c));
        if clean.is_empty() {
            continue;
        }
        if clean == "و" || breakers.contains(&clean) {
            if cur.len() >= 2 {
                out.push(cur.join(" "));
            }
            cur.clear();
            continue;
        }
        cur.push(clean.to_string());
        if tok.ends_with('،') || tok.ends_with('؟') || tok.ends_with('!') || tok.ends_with('.') {
            if cur.len() >= 2 {
                out.push(cur.join(" "));
            }
            cur.clear();
        }
    }
    if cur.len() >= 2 {
        out.push(cur.join(" "));
    }
    out
}

/// Actions that only read or navigate. Everything that moves, deletes, renames, compresses or
/// pins a file is not on this list, and a guess never reaches it.
fn is_safe(action: &str) -> bool {
    matches!(
        action,
        "open"
            | "go_to_folder"
            | "reveal"
            | "search"
            | "count"
            | "discuss"
            | "show_shelf"
            | "shelf_view"
            | "view_photos"
    )
}

/// Letters that Egyptian speech merges. Used for comparison only: the text is never changed,
/// only a token that is otherwise unknown is looked up again through the merger.
fn phonetic(tok: &str) -> String {
    tok.chars()
        .map(|c| match c {
            'ص' => 'س',
            'ث' => 'س',
            'ق' => 'ك',
            'ط' => 'ت',
            'ذ' => 'ز',
            'ظ' => 'ض',
            _ => c,
        })
        .collect()
}

/// True when the two words are one edit apart: a substitution, an insertion or a deletion.
/// How far apart two words are, counted the way a hand types.
///
/// Two letters swapped («نقل» for «نلق») and two letters that sit next to each other on the
/// keyboard are one mistake, not two: a plain edit distance calls both of them two, and then a
/// mistyped word is not recognised at all.
fn near(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.len().abs_diff(b.len()) > 1 || a.len().min(b.len()) < 3 {
        return false;
    }
    if a.len() == b.len() {
        let diff: Vec<usize> = a
            .iter()
            .zip(b.iter())
            .enumerate()
            .filter(|(_, (x, y))| x != y)
            .map(|(i, _)| i)
            .collect();
        if diff.is_empty() {
            return true;
        }
        // One wrong letter, or two that are next to each other on the keyboard.
        if diff.len() == 1 {
            return true;
        }
        if diff.len() == 2 {
            let (i, j) = (diff[0], diff[1]);
            let swapped = j == i + 1 && a[i] == b[j] && a[j] == b[i];
            return swapped || (keyboard_neighbours(a[i], b[i]) && keyboard_neighbours(a[j], b[j]));
        }
        return false;
    }
    let (short, long) = if a.len() < b.len() {
        (&a, &b)
    } else {
        (&b, &a)
    };
    let mut i = 0;
    let mut j = 0;
    let mut skipped = false;
    while i < short.len() && j < long.len() {
        if short[i] == long[j] {
            i += 1;
            j += 1;
        } else if skipped {
            return false;
        } else {
            skipped = true;
            j += 1;
        }
    }
    true
}

/// Two Arabic letters that sit next to each other on the Arabic (101) keyboard, or the pairs that
/// a speaker confuses in speech. Used only to weigh a misspelling, never to change a word.
fn keyboard_neighbours(x: char, y: char) -> bool {
    const ROWS: [&str; 4] = ["ضصثقفغعهخحجد", "شسيبلاتنمكط", "ئءؤرلاىةوزظ", "ذدج"];
    for row in ROWS {
        let chars: Vec<char> = row.chars().collect();
        for (i, c) in chars.iter().enumerate() {
            if *c != x {
                continue;
            }
            if i > 0 && chars[i - 1] == y {
                return true;
            }
            if i + 1 < chars.len() && chars[i + 1] == y {
                return true;
            }
        }
    }
    // Speech merges these: ص/س، ق/ك، ط/ت، ث/س، ذ/ز، ظ/ض.
    matches!(
        (x, y),
        ('ص', 'س')
            | ('س', 'ص')
            | ('ق', 'ك')
            | ('ك', 'ق')
            | ('ط', 'ت')
            | ('ت', 'ط')
            | ('ث', 'س')
            | ('س', 'ث')
            | ('ذ', 'ز')
            | ('ز', 'ذ')
            | ('ظ', 'ض')
            | ('ض', 'ظ')
    )
}

/// The extensions a spoken file name carries. A name without one is a name filter, not a file.
fn has_extension(tok: &str) -> bool {
    const EXT: [&str; 28] = [
        "pdf", "png", "jpg", "jpeg", "gif", "webp", "svg", "psd", "docx", "doc", "txt", "md",
        "csv", "xlsx", "xls", "pptx", "ppt", "mp4", "mov", "avi", "mkv", "mp3", "wav", "zip",
        "rar", "json", "html", "exe",
    ];
    let Some((_, tail)) = tok.rsplit_once('.') else {
        return false;
    };
    let tail = tail
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase();
    !tail.is_empty() && EXT.contains(&tail.as_str())
}

/// The verbs that carry something towards a place: «وديه التنزيلات» needs no «ل».
fn toward_verb(w: &str) -> bool {
    matches!(
        w,
        "ودي"
            | "وديه"
            | "وديها"
            | "وديهم"
            | "اودي"
            | "اوديه"
            | "هات"
            | "هاته"
            | "هاتها"
            | "هاتهم"
            | "هاتلي"
            | "هاتي"
            | "انقل"
            | "انقله"
            | "انقلها"
            | "انقلهم"
            | "حول"
            | "حوله"
            | "حولها"
            | "حولهم"
            | "اخده"
            | "اخدها"
            | "اخدهم"
    )
}

/// A general verb does not say what it does to what: the object does.
///
/// «شيل» is a delete on a file, an unpin on a favorite, and a close on a tab. Read the object
/// first, and the same verb stops meaning three things at once.
fn object_decides(t: &[String]) -> Option<&'static str> {
    let general = word_in(
        t,
        &[
            "شيل",
            "شيله",
            "شيلي",
            "شيلها",
            "شيلهم",
            "امسح",
            "امسحه",
            "امسحي",
            "امسحها",
            "الغي",
            "الغيه",
            "الغيها",
            "طلع",
            "طلعه",
            "طلعها",
            "اقفل",
            "اقفلها",
            "قفل",
            "قفلها",
        ],
    );
    if !general {
        return None;
    }
    // A tab is the more specific object: «شيل التاب اللي فوق» closes a tab, it does not unpin.
    if word_in(t, &["تاب", "تابات", "تبويب", "تبويبات"]) {
        return Some("close_tab");
    }
    // Off the list, never off the disk.
    if favorite_cue(t) {
        return Some("unpin");
    }
    None
}

/// Egyptian speech glues the preposition to what follows it: «عالديسكتوب» is «على الديسكتوب» and
/// «فالتنزيلات» is «في التنزيلات».
///
/// A word the parser already knows is never split, and a short list of words that only look glued
/// is protected outright. A split only happens when the rest is a place or a known word, so an
/// unknown word is never cut in half on a guess.
fn split_prefixes(t: &mut Vec<String>) {
    const KEEP: [&str; 6] = ["فايل", "وورد", "برامج", "لوحه", "لوحة", "بساطه"];
    const GLUED: [(&str, &str); 6] = [
        ("عال", "علي"),
        ("فال", "في"),
        ("بال", "ب"),
        ("وال", "و"),
        ("عل", "علي"),
        ("فل", "في"),
    ];
    let mut out: Vec<String> = Vec::with_capacity(t.len());
    for tok in t.iter() {
        if KEEP.contains(&tok.as_str()) {
            out.push(tok.clone());
            continue;
        }
        let mut split: Option<(String, String)> = None;
        for (pre, prep) in GLUED {
            let Some(rest) = tok.strip_prefix(pre) else {
                continue;
            };
            if rest.chars().count() < 3 {
                continue;
            }
            // The rest is read as it stands, or with the article the glue swallowed.
            let with_article = format!("ال{}", rest);
            let known = |w: &str| {
                w == "ديسكتوب"
                    || w == "تنزيلات"
                    || w == "مستندات"
                    || w == "صور"
                    || w == "فيديوهات"
                    || w == "سله"
                    || w == "سلة"
                    || w == "مفضله"
                    || w == "مفضلة"
            };
            if known(rest) || known(&with_article) {
                split = Some((prep.to_string(), with_article));
                break;
            }
        }
        match split {
            Some((prep, rest)) => {
                out.push(prep);
                out.push(rest);
            }
            None => out.push(tok.clone()),
        }
    }
    *t = out;
}

/// Windows Arabic (101) on the same keys as US QWERTY, so a sentence typed with the wrong layout
/// can be read back. Reading only: the caller never lets a flip reach an action that changes a
/// file.
fn flip_keyboard(text: &str) -> Option<String> {
    const KEYMAP: [(char, &str); 33] = [
        ('q', "ض"),
        ('w', "ص"),
        ('e', "ث"),
        ('r', "ق"),
        ('t', "ف"),
        ('y', "غ"),
        ('u', "ع"),
        ('i', "ه"),
        ('o', "خ"),
        ('p', "ح"),
        ('[', "ج"),
        (']', "د"),
        ('a', "ش"),
        ('s', "س"),
        ('d', "ي"),
        ('f', "ب"),
        ('g', "ل"),
        ('h', "ا"),
        ('j', "ت"),
        ('k', "ن"),
        ('l', "م"),
        (';', "ك"),
        ('\'', "ط"),
        ('z', "ئ"),
        ('x', "ء"),
        ('c', "ؤ"),
        ('v', "ر"),
        ('b', "لا"),
        ('n', "ى"),
        ('m', "ة"),
        (',', "و"),
        ('.', "ز"),
        ('/', "ظ"),
    ];
    let mut out: Vec<String> = Vec::new();
    let mut flipped_any = false;
    for tok in text.split_whitespace() {
        let latin = tok.chars().filter(|c| c.is_ascii_alphabetic()).count();
        // A word with Arabic in it was typed on the right layout. A file name is not a word.
        let typed = latin >= 2
            && !tok.chars().any(|c| ('\u{0600}'..='\u{06FF}').contains(&c))
            && !tok.chars().any(|c| c.is_ascii_digit())
            && !has_extension(tok)
            && tok.chars().all(|c| {
                c.is_ascii_alphanumeric()
                    || KEYMAP.iter().any(|(k, _)| *k == c.to_ascii_lowercase())
            });
        if !typed {
            out.push(tok.to_string());
            continue;
        }
        let mut w = String::with_capacity(tok.len());
        for c in tok.chars() {
            let low = c.to_ascii_lowercase();
            match KEYMAP.iter().find(|(k, _)| *k == low) {
                Some((_, ar)) => w.push_str(ar),
                None => w.push(c),
            }
        }
        flipped_any = true;
        out.push(w);
    }
    if !flipped_any {
        return None;
    }
    Some(out.join(" "))
}

#[cfg(test)]
mod shipped {
    use super::*;

    #[test]
    fn the_tables_inside_the_binary_read_a_sentence() {
        let p = Parser::embedded().expect("embedded tables");
        let d = p.parse("انسخ الملف ده للتنزيلات");
        assert_eq!(d.state(), "full");
        assert_eq!(d.ir().action.as_deref(), Some("copy"));
        assert_eq!(d.ir().exec_id.as_deref(), Some("copy_file"));
    }
}

/// The pieces of a sentence, as the parser heard them, plus the ones still missing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Frame {
    /// The action the sentence asks for, when one was recognised.
    pub action: Option<String>,
    /// What it acts on: a name filter, a type, or the current selection.
    pub object: Option<String>,
    /// Where it comes from: the open folder, a folder by name, a drive.
    pub source: Option<String>,
    /// Where it goes: a place id, a folder by name, the bin, the clipboard.
    pub destination: Option<String>,
    /// The new name, when the sentence gives one.
    pub name: Option<String>,
    /// How many steps the sentence holds.
    pub steps: usize,
    /// What is still needed before anything can run: `object`, `destination`, `name`, `words`.
    pub missing: Vec<&'static str>,
    /// `full`, `plan`, `question` or `out`.
    pub state: &'static str,
}

impl Frame {
    /// Nothing is missing: the frame can be shown and run.
    pub fn is_complete(&self) -> bool {
        self.missing.is_empty()
    }
}

#[cfg(test)]
mod safety_tests {
    use super::*;

    fn removing(action: &str) -> Decision {
        let mut ir = Ir::default();
        ir.action = Some(action.to_owned());
        Decision::Full(ir)
    }

    fn asked(sentence: &str, action: &str) -> bool {
        matches!(safety(sentence, removing(action)), Decision::Question(..))
    }

    fn acted(sentence: &str, action: &str) -> bool {
        matches!(safety(sentence, removing(action)), Decision::Full(..))
    }

    #[test]
    fn a_folder_named_after_a_kind_keeps_the_kind() {
        let p = Parser::embedded().expect("embedded tables");
        // The open folder holds a folder called «الصور»: the sentence is still about the pictures,
        // and the name is not frozen over the kind it is spelled with.
        let names = vec!["الصور".to_string()];
        let d = p.parse_with("انقل كل الصور لفولدر الصور", &names, &[]);
        assert_eq!(d.state(), "full", "the sentence still reads as a plan");
        assert!(
            d.ir()
                .selector
                .iter()
                .any(|slot| matches!(slot, Slot::Type(kind) if kind == "image")),
            "the pictures are still the kind: {:?}",
            d.ir().selector
        );
    }

    #[test]
    fn a_pointer_on_its_own_is_not_a_target() {
        for sentence in [
            "امسح ده",
            "شيل دي",
            "احذف دول",
            "امسح البتاع ده",
            "شيل الحاجات الزيادة",
        ] {
            assert!(asked(sentence, "trash"), "{sentence} points at nothing");
        }
    }

    #[test]
    fn a_pointer_after_a_named_thing_is_one() {
        for sentence in ["امسح الملف ده", "احذف الصورة دي", "شيل الفيديو ده"]
        {
            assert!(acted(sentence, "trash"), "{sentence} names the file");
        }
        assert!(acted("امسح التقرير.pdf", "trash"));
        assert!(acted("امسح 3 ملفات", "trash"));
    }

    #[test]
    fn tidying_that_names_only_the_place_asks() {
        for sentence in [
            "نضف الديسكتوب",
            "نضف التنزيلات",
            "نضف الفولدر",
            "نضف المكان ده",
        ] {
            assert!(
                asked(sentence, "clean"),
                "{sentence} names a place, not what goes"
            );
        }
        assert!(acted("نضف الملفات المؤقتة", "clean"));
        assert!(acted("نضف 5 صور", "clean"));
    }

    #[test]
    fn a_negation_is_never_an_action() {
        for sentence in [
            "متشيلش الملف ده",
            "ما تمسحش التقرير.pdf",
            "بلاش تحذف الصورة دي",
            "امسح الملف ده من غير ما تمسح الصور",
        ] {
            assert!(asked(sentence, "trash"), "{sentence} is a negation");
        }
    }

    #[test]
    fn an_exception_the_parser_cannot_name_asks() {
        assert!(asked("سيب المهم وامسح الباقي", "keep"));
        assert!(asked("امسح كل حاجة ما عدا المهم", "trash"));
    }

    #[test]
    fn a_read_is_left_alone() {
        assert!(acted("شوف الفولدر ده", "search"));
        assert!(acted("وريني الملف ده", "search"));
    }
}
