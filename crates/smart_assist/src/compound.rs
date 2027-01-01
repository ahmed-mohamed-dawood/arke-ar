// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! A sentence that asks for several steps at once: "اعمل فولدر أفق في E وجواه html وjs وcpp".
//!
//! Nothing here is written for one sentence. The words that name an action, a format, a place and
//! a number are four tables under `plan/`, and the reader walks them: a new format or a new way of
//! saying "make" is a new line in a table, never a new branch here. The sentence is cut into
//! clauses on the words that carry it on ("و", "ثم", "بعدين"), each clause is read into an action,
//! the formats it names, a count, a name and a place, and the steps come out in the order they
//! were said: the folder first, then the files inside it.
//!
//! What it refuses: guessing. A clause with a clear action and a missing name or format is not a
//! plan — the readers that ask one question get it instead. A sentence with no create action in it
//! is not this reader's at all, and neither is one with a word that says "no".

use std::path::{Path, PathBuf};

use crate::plan::{Action, ActionKind, Plan, PlanItem};
use crate::registry::normalise;

/// The actions a sentence names, with the words that say them and the words that say what they
/// are about.
const ACTIONS: &str = include_str!(concat!(env!("OUT_DIR"), "/plan/actions.tsv"));
/// The formats: the words people call them, the extension, and the name a new one gets.
const FORMATS: &str = include_str!(concat!(env!("OUT_DIR"), "/plan/formats.tsv"));
/// The places: the words people call them, and the folder each one means.
const PLACES: &str = include_str!(concat!(env!("OUT_DIR"), "/plan/places.tsv"));
/// The numbers: the words, and the count each one is.
const NUMBERS: &str = include_str!(concat!(env!("OUT_DIR"), "/plan/numbers.tsv"));

/// The words that carry a sentence on to its next request.
const JOINERS: [&str; 10] = [
    "و",
    "ثم",
    "بعدين",
    "بعدها",
    "بعد",
    "كمان",
    "وكمان",
    "بعدين",
    ",",
    "،",
];

/// The words a sentence uses that say nothing about what it wants.
const NOISE: [&str; 24] = [
    "لي", "لو", "من", "في", "على", "عن", "الى", "إلى", "يا", "بس", "كل", "عندي", "عندك", "برضه",
    "please", "the", "a", "an", "to", "in", "on", "of", "me", "and",
];

/// What one clause asks for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Act {
    Folder,
    File,
    /// An action this reader does not plan: open, move, copy, delete, rename, find. The clause is
    /// still read, so the sentence is left whole to the readers that own it.
    Other,
}

/// One step before it becomes a plan row.
enum Step {
    Folder(PathBuf),
    File(PathBuf),
}

/// A format the sentence named.
struct Shape {
    ext: String,
    stem: String,
}

/// Where a clause says the work happens.
enum Place {
    /// A real folder, resolved.
    At(PathBuf),
    /// "هنا": the folder on screen, or the one this plan just made.
    Here,
}

/// The sentence as a plan, or `None` when it is not this reader's to plan.
pub fn read(text: &str, folder: &Path) -> Option<Plan> {
    if asks(text) || refused(text) {
        return None;
    }
    let toks = tokens(text);
    if toks.is_empty() {
        return None;
    }
    let mut steps: Vec<Step> = Vec::new();
    let mut made: Option<PathBuf> = None;
    let mut made_name: Option<String> = None;
    let mut files = 0usize;
    let mut any_file = false;
    for clause in clauses(&toks) {
        let read = read_clause(&clause);
        // A word this reader does not plan means the sentence belongs to another reader: a plan
        // made of half of it would carry out half of what was asked.
        if read.other {
            return None;
        }
        if !read.folder && read.formats.is_empty() {
            continue;
        }
        let place = match &read.place {
            Some(Place::At(path)) => Some(path.clone()),
            Some(Place::Here) => Some(made.clone().unwrap_or_else(|| folder.to_path_buf())),
            None => None,
        };
        if read.folder {
            // A folder with no name is a question, not a folder called nothing — unless the
            // sentence spelled the path out, and the path is its name.
            let path = match (&read.name, &place) {
                (Some(name), Some(parent)) => {
                    let same = parent
                        .file_name()
                        .is_some_and(|last| spoken(&last.to_string_lossy()) == spoken(name));
                    if same {
                        parent.clone()
                    } else {
                        parent.join(name)
                    }
                }
                (Some(name), None) => folder.join(name),
                (None, Some(parent)) if parent.file_name().is_some() => parent.clone(),
                _ => return None,
            };
            made_name = path
                .file_name()
                .map(|last| last.to_string_lossy().into_owned());
            made = Some(path.clone());
            steps.push(Step::Folder(path));
        }
        // The format names what the sentence asked for, and only where it asked for something: a
        // clause that creates, or one that carries on a folder the sentence already made
        // ("اعمل فولدر أفق وجواه html"). A sentence that merely mentions a format — "الصور",
        // "الجو حلو النهاردة" — asks for no file, and a plan made of it creates one nobody wanted.
        if !read.formats.is_empty() && (read.creates || made.is_some()) {
            // A file with no format is a question too: "ملف" alone is not an extension. Files made
            // beside a folder this clause makes go inside it, never beside it.
            let parent = if read.folder {
                made.clone().unwrap_or_else(|| folder.to_path_buf())
            } else {
                place
                    .or_else(|| made.clone())
                    .unwrap_or_else(|| folder.to_path_buf())
            };
            let shapes = spread(&read.formats, read.count);
            for (at, shape) in shapes.iter().enumerate() {
                let name = if at < read.formats.len() {
                    format!("{}.{}", shape.stem, shape.ext)
                } else {
                    format!("{}{}.{}", shape.stem, at + 1, shape.ext)
                };
                files += 1;
                steps.push(Step::File(parent.join(name)));
            }
            any_file = true;
        }
    }
    // A folder on its own is the single-folder command's row, not a plan: this reader exists for
    // the sentence that asks for more than one thing.
    if !any_file || steps.is_empty() {
        return None;
    }
    let folders = steps
        .iter()
        .filter(|step| matches!(step, Step::Folder(_)))
        .count();
    let summary = match (folders, files) {
        (0, files) => format!("{files} ملفات"),
        (1, 1) => format!("فولدر {} وملف جواه", made_name.unwrap_or_default()),
        (folders, files) => format!("{folders} فولدر و{files} ملفات"),
    };
    let items = steps
        .into_iter()
        .map(|step| match step {
            Step::Folder(path) => row(ActionKind::CreateFolder, path),
            Step::File(path) => row(ActionKind::CreateFile, path),
        })
        .collect();
    Some(Plan {
        summary,
        items,
        folder: Some(folder.to_path_buf()),
        ..Plan::default()
    })
}

/// Whether a path already ends in a folder's own name: "E:\\أفق" does, a drive root does not.
fn names_a_folder(path: &Path) -> bool {
    let shown = path.to_string_lossy();
    shown
        .trim_end_matches(['\\', '/'])
        .trim_end_matches(':')
        .chars()
        .count()
        > 1
}

/// The one question a sentence needs answered before it can be a plan, when it has a clear
/// action and a missing piece: a folder with no name, or files with no format. One question, not
/// a list, and `None` when the sentence needs no answer — either it is already a plan, or it is
/// not this reader's at all.
pub fn question(text: &str, folder: &Path) -> Option<String> {
    if read(text, folder).is_some() || asks(text) || refused(text) {
        return None;
    }
    let toks = tokens(text);
    let mut wanted_name = false;
    let mut wanted_format = false;
    for clause in clauses(&toks) {
        let read = read_clause(&clause);
        if read.other {
            return None;
        }
        // The place can name the folder itself ("في E:\أفق"); a bare drive cannot.
        let place_names_it = matches!(&read.place, Some(Place::At(path)) if names_a_folder(path));
        if read.folder && read.name.is_none() && !place_names_it {
            wanted_name = true;
        }
        let mentions_files = read.formats.is_empty()
            && clause
                .iter()
                .any(|tok| is_file_noun(&tok.norm) || is_folder_noun(&tok.norm));
        if mentions_files && read.formats.is_empty() {
            wanted_format = true;
        }
    }
    if wanted_name {
        return Some("اسم الفولدر إيه؟".to_owned());
    }
    if wanted_format {
        return Some("الملفات تكون بأي صيغة؟ (html، js، css، py…)".to_owned());
    }
    None
}

fn row(kind: ActionKind, path: PathBuf) -> PlanItem {
    PlanItem {
        action: Action {
            kind,
            path,
            to: None,
            name: None,
        },
        selected: true,
        clash: None,
        refused: None,
    }
}

/// One clause, as the reader heard it.
#[derive(Default)]
struct Read {
    folder: bool,
    /// Whether the clause asked for something to be made at all. A format alone is not a request:
    /// "الجو حلو النهاردة" names one and asks for nothing.
    creates: bool,
    formats: Vec<Shape>,
    count: Option<usize>,
    name: Option<String>,
    place: Option<Place>,
    /// A word for an action this reader does not plan.
    other: bool,
}

/// Reads one clause: what it makes, how many, what it is called, and where.
fn read_clause(clause: &[Tok]) -> Read {
    let mut read = Read::default();
    let mut at = 0;
    while at < clause.len() {
        let norm = &clause[at].norm;
        if NOISE.iter().any(|word| same(norm, word)) || JOINERS.iter().any(|word| same(norm, word))
        {
            at += 1;
            continue;
        }
        // A format, longest phrase first: "سي بلس بلس" is one format, not three words.
        if let Some((shape, used)) = shape_at(clause, at) {
            // The same format named twice in one clause — "صورة png" is one picture, not two: the
            // word and the extension are the same answer, and two rows would make the file twice.
            let seen = read
                .formats
                .iter()
                .any(|had| had.ext == shape.ext && had.stem == shape.stem);
            if !seen {
                read.formats.push(shape);
            }
            at += used;
            continue;
        }
        if let Some(count) = count_at(clause, at) {
            read.count = Some(count);
            at += 1;
            continue;
        }
        if let Some(place) = place_at(clause, at) {
            // "جواه" says where inside the work goes, not which drive it is on: a place already
            // named is the one that stands.
            if read.place.is_none() || !matches!(place, Place::Here) {
                read.place = Some(place);
            }
            at += 1;
            continue;
        }
        if let Some((name, used)) = name_at(clause, at) {
            if read.name.is_none() {
                read.name = Some(name);
            }
            at += used;
            continue;
        }
        if let Some(act) = action_at(clause, at) {
            match act {
                Act::Folder => {
                    read.folder = true;
                    read.creates = true;
                }
                Act::File => read.creates = true,
                Act::Other => read.other = true,
            }
            at += 1;
            continue;
        }
        at += 1;
    }
    read
}

/// The sentence's clauses: a break at every joiner, and at a "و" glued to a verb or a name of a
/// thing being made ("واعمل", "وملف").
fn clauses(toks: &[Tok]) -> Vec<Vec<Tok>> {
    let mut out: Vec<Vec<Tok>> = Vec::new();
    let mut cur: Vec<Tok> = Vec::new();
    for tok in toks {
        let plain = JOINERS.contains(&tok.norm.as_str());
        let glued = tok
            .norm
            .strip_prefix('و')
            .filter(|rest| !rest.is_empty())
            .is_some_and(|rest| verb(&Tok::of(rest)) || noun(&Tok::of(rest)));
        if (plain || glued) && !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
            if plain {
                continue;
            }
        }
        cur.push(tok.clone());
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// One word: as it was written, and as the reader compares it.
#[derive(Clone)]
struct Tok {
    raw: String,
    norm: String,
    /// The same word with the letters Arabic glues in front taken off: "وجواه" is "جواه", and
    /// "الـE" is "e". A prefix is only taken off when a word is left, so a short word is itself.
    bare: String,
    /// The same word with only the one-letter conjunctions taken off ("و", "ف", "ب", "ك", "ل"):
    /// what the format table is matched against. `ال` is not one of them: "الجو" is the weather and
    /// "جو" is the Go language, and folding the article away made one the other.
    glued: String,
}

impl Tok {
    fn of(text: &str) -> Self {
        let norm = normalise(text);
        let bare = ["وال", "بال", "كال", "ال", "و", "ف"]
            .iter()
            .find_map(|prefix| {
                norm.strip_prefix(prefix)
                    .filter(|rest| rest.chars().count() >= 2)
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| norm.clone());
        let glued = ["و", "ف", "ب", "ك", "ل"]
            .iter()
            .find_map(|prefix| {
                norm.strip_prefix(prefix)
                    .filter(|rest| rest.chars().count() >= 2)
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| norm.clone());
        Self {
            raw: text.to_owned(),
            norm,
            bare,
            glued,
        }
    }

    /// Whether the word is one the table names, with or without its glued prefix.
    fn is(&self, word: &str) -> bool {
        same(&self.norm, word) || same(&self.bare, word)
    }
}

fn tokens(text: &str) -> Vec<Tok> {
    text.split_whitespace().map(Tok::of).collect()
}

/// The format a clause names at `at`, with how many words it took.
fn shape_at(clause: &[Tok], at: usize) -> Option<(Shape, usize)> {
    for len in (1..=4).rev() {
        if at + len > clause.len() {
            continue;
        }
        let phrase: Vec<&str> = clause[at..at + len]
            .iter()
            .map(|tok| tok.norm.as_str())
            .collect();
        let phrase = phrase.join(" ");
        // A format with the "و" of the sentence glued to it: "وjs" is js. The article is not
        // folded away here: "الجو" must not read as "جو".
        let bare = if len == 1 {
            clause[at].glued.clone()
        } else {
            phrase.clone()
        };
        for line in table(FORMATS) {
            let mut cols = line.split('\t');
            let words = cols.next().unwrap_or_default();
            let ext = cols.next().unwrap_or_default().trim();
            let stem = cols.next().unwrap_or_default().trim();
            if ext.is_empty() {
                continue;
            }
            for word in words.split(',') {
                if same(&phrase, word) || same(&bare, word) {
                    return Some((
                        Shape {
                            ext: ext.to_owned(),
                            stem: stem.to_owned(),
                        },
                        len,
                    ));
                }
            }
        }
    }
    None
}

/// The digits as a computer reads them: ٠١٢ are 012.
fn digits(text: &str) -> String {
    text.chars()
        .map(|ch| match ch {
            '\u{0660}'..='\u{0669}' => char::from(b'0' + (ch as u32 - 0x0660) as u8),
            '\u{06F0}'..='\u{06F9}' => char::from(b'0' + (ch as u32 - 0x06F0) as u8),
            other => other,
        })
        .collect()
}

/// The number a clause names at `at`: a digit, or a word from the table.
fn count_at(clause: &[Tok], at: usize) -> Option<usize> {
    let norm = &digits(&clause[at].norm);
    if let Ok(number) = norm.parse::<usize>()
        && number > 0
    {
        return Some(number);
    }
    for line in table(NUMBERS) {
        let mut cols = line.split('\t');
        let word = cols.next().unwrap_or_default();
        let number = cols.next().unwrap_or_default().trim();
        if clause[at].is(word) {
            return number.parse().ok();
        }
    }
    None
}

/// The place a clause names at `at`.
fn place_at(clause: &[Tok], at: usize) -> Option<Place> {
    let norm = &clause[at].norm;
    let raw = &clause[at].raw;
    // A path spelled out: "E:\أفق".
    if let Some(rest) = drive_path(raw) {
        return Some(Place::At(rest));
    }
    for line in table(PLACES) {
        let mut cols = line.split('\t');
        let words = cols.next().unwrap_or_default();
        let place = cols.next().unwrap_or_default().trim();
        if !words.split(',').any(|word| clause[at].is(word)) {
            continue;
        }
        if place == "here" {
            return Some(Place::Here);
        }
        if place == "drive" {
            // "بارتيشن الـE": the letter follows the word.
            return next_drive(clause, at + 1).map(Place::At);
        }
        if let Some(real) = place.strip_prefix("home:") {
            return home().map(|home| Place::At(home.join(real)));
        }
    }
    // A drive said by its letter alone: "في E", "على الـE". A letter that is also a format is the
    // format: "ملف C" is a C file, not the C drive.
    if shape_at(clause, at).is_none()
        && let Some(letter) = drive_letter(norm)
    {
        return Some(Place::At(root(letter)));
    }
    None
}

/// The drive letter a word is, with the letters Arabic glues in front taken off: "الـE" is "e".
fn drive_letter(norm: &str) -> Option<char> {
    const GLUE: [&str; 8] = ["وال", "بال", "كال", "ال", "و", "ف", "ب", "ل"];
    if let Some(letter) = single_letter(norm) {
        return Some(letter);
    }
    for prefix in GLUE {
        if let Some(rest) = norm.strip_prefix(prefix)
            && let Some(letter) = single_letter(rest)
        {
            return Some(letter);
        }
    }
    None
}

/// A drive the clause names on its own: "E", "e:", "على الديسك E".
fn next_drive(clause: &[Tok], from: usize) -> Option<PathBuf> {
    for tok in clause.iter().skip(from) {
        if let Some(path) = drive_path(&tok.raw) {
            return Some(path);
        }
        if let Some(letter) = single_letter(&tok.norm) {
            return Some(root(letter));
        }
    }
    None
}

/// "E:\أفق" or "e:" as a path. A bare "e" is not a path: it is a letter that might be a drive.
fn drive_path(raw: &str) -> Option<PathBuf> {
    let mut chars = raw.chars();
    let first = chars.next()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    let rest: String = chars.collect();
    if !(rest.starts_with(':') || rest.starts_with(":\\") || rest.starts_with(":/")) {
        return None;
    }
    let after = rest.trim_start_matches(':').trim_start_matches(['\\', '/']);
    let drive = root(first);
    if after.is_empty() {
        Some(drive)
    } else {
        Some(drive.join(after))
    }
}

fn single_letter(norm: &str) -> Option<char> {
    let mut chars = norm.chars();
    let first = chars.next()?;
    (chars.next().is_none() && first.is_ascii_alphabetic()).then_some(first)
}

fn root(letter: char) -> PathBuf {
    PathBuf::from(format!("{}:\\", letter.to_ascii_uppercase()))
}

/// The name a clause gives at `at`: after "اسمه" and its sisters, in quotes, or a word the tables
/// do not know — which is how "فولدر أفق" names itself.
fn name_at(clause: &[Tok], at: usize) -> Option<(String, usize)> {
    const MARKERS: [&str; 8] = [
        "اسمه",
        "اسمها",
        "باسم",
        "بإسم",
        "سميه",
        "يسمى",
        "تسمى",
        "called",
    ];
    // In quotes first: «أُفق» or "My Site" — a name with spaces is one name.
    let mut joined = String::new();
    let mut ends: Vec<usize> = Vec::new();
    for (step, tok) in clause[at..].iter().enumerate() {
        joined.push_str(&tok.raw);
        joined.push(' ');
        ends.push(at + step + 1);
    }
    for (open, close) in [('«', '»'), ('"', '"'), ('\u{201C}', '\u{201D}')] {
        if let Some(start) = joined.find(open)
            && let Some(end) = joined[start + open.len_utf8()..].find(close)
        {
            let name = joined[start + open.len_utf8()..start + open.len_utf8() + end].trim();
            if !name.is_empty() {
                // How many words the quotes covered.
                let covered = joined[..start + open.len_utf8() + end]
                    .split_whitespace()
                    .count();
                let used = ends
                    .iter()
                    .position(|end_at| *end_at >= at + covered)
                    .map_or(1, |at_step| at_step + 1);
                return Some((spoken(name), used));
            }
        }
    }
    let norm = &clause[at].norm;
    if MARKERS.iter().any(|marker| same(norm, marker)) {
        // The name is every word after the marker that no table knows: "اسمه My Site" is one
        // name, and the first word the tables do know ends it.
        let mut words: Vec<String> = Vec::new();
        let mut used = 1;
        for tok in clause.iter().skip(at + 1).take(3) {
            let stop = known(tok)
                || NOISE.iter().any(|word| same(&tok.norm, word))
                || JOINERS.iter().any(|word| same(&tok.norm, word));
            if stop {
                break;
            }
            words.push(spoken(&tok.raw));
            used += 1;
        }
        if words.is_empty() {
            return None;
        }
        return Some((words.join(" "), used));
    }
    // A word no table knows, in a clause that is making something: that is the name.
    if at == 0 || !making(clause) {
        return None;
    }
    if known(&clause[at]) || NOISE.iter().any(|word| same(norm, word)) || norm.chars().count() < 2 {
        return None;
    }
    Some((spoken(&clause[at].raw), 1))
}

/// Whether the clause asks for something to be made at all.
fn making(clause: &[Tok]) -> bool {
    clause.iter().any(|tok| verb(tok) || noun(tok))
}

/// The action a word names: what this reader makes, or a word that belongs to another reader.
fn action_at(clause: &[Tok], at: usize) -> Option<Act> {
    let tok = clause.get(at)?;
    if is_file_noun(&tok.norm) {
        return Some(Act::File);
    }
    if is_folder_noun(&tok.norm) {
        return Some(Act::Folder);
    }
    if verb(tok) {
        return Some(Act::File);
    }
    if other_verb(&tok.norm) {
        return Some(Act::Other);
    }
    None
}

/// A word for an action this reader does not plan. It is read only so the sentence is left whole
/// to the readers that own it, never half-planned here.
fn other_verb(norm: &str) -> bool {
    let tok = Tok::of(norm);
    ["open", "move", "copy", "delete", "rename", "find"]
        .iter()
        .any(|action| words_of(action, 1).iter().any(|word| tok.is(word)))
}

fn table(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
}

/// The words of one column of the actions table, for an action.
fn words_of(action: &str, column: usize) -> Vec<String> {
    for line in table(ACTIONS) {
        let mut cols = line.split('\t');
        if cols.next().unwrap_or_default().trim() != action {
            continue;
        }
        return cols
            .nth(column - 1)
            .unwrap_or_default()
            .split(',')
            .map(|word| normalise(word.trim()))
            .filter(|word| !word.is_empty())
            .collect();
    }
    Vec::new()
}

/// Whether a word says "make" — the only verb this reader plans.
fn verb(tok: &Tok) -> bool {
    ["folder", "file"]
        .iter()
        .any(|action| words_of(action, 1).iter().any(|word| tok.is(word)))
}

/// Whether a word names a thing being made: "فولدر", "ملف".
fn noun(tok: &Tok) -> bool {
    is_folder_noun(&tok.norm) || is_file_noun(&tok.norm)
}

fn is_folder_noun(norm: &str) -> bool {
    let tok = Tok::of(norm);
    words_of("folder", 2).iter().any(|word| tok.is(word))
}

fn is_file_noun(norm: &str) -> bool {
    let tok = Tok::of(norm);
    words_of("file", 2).iter().any(|word| tok.is(word))
}

/// Whether any table knows the word, which is what keeps it from being read as a name.
fn known(tok: &Tok) -> bool {
    let one = [tok.clone()];
    verb(tok)
        || noun(tok)
        || count_at(&one, 0).is_some()
        || place_at(&one, 0).is_some()
        || shape_at(&one, 0).is_some()
        || other_verb(&tok.norm)
}

/// The files a clause asks for: the formats it named, and the count it gave. A count past the
/// formats repeats them in order, numbered, so "خمس ملفات" with one format is five files.
fn spread(formats: &[Shape], count: Option<usize>) -> Vec<Shape> {
    let count = count.unwrap_or(formats.len()).max(1);
    (0..count)
        .map(|at| {
            let shape = &formats[at % formats.len()];
            Shape {
                ext: shape.ext.clone(),
                stem: shape.stem.clone(),
            }
        })
        .collect()
}

/// The word as a person says it: the diacritics off, the letters as they were written.
fn spoken(text: &str) -> String {
    text.chars()
        .filter(|ch| !matches!(ch, '\u{064B}'..='\u{065F}' | '\u{0670}' | '\u{0640}'))
        .collect()
}

/// Whether a sentence is a question rather than an order. The words are compared whole: "ملفين"
/// holds "فين" and is not a question, and a sentence that ends in a question mark is one whatever
/// its words say.
fn asks(text: &str) -> bool {
    const ASKS: [&str; 14] = [
        "كام", "كم", "فين", "ايه", "ليه", "ازاي", "هل", "مين", "امتي", "how", "where", "what",
        "why", "which",
    ];
    text.trim_end().ends_with('?')
        || text.trim_end().ends_with('؟')
        || tokens(text)
            .iter()
            .any(|tok| ASKS.iter().any(|word| tok.is(word)))
}

/// Whether a sentence says not to: "متعملش", "بلاش", "لا تعمل".
fn refused(text: &str) -> bool {
    let said = normalise(text);
    said.split_whitespace().any(|word| {
        word.starts_with("متعمل")
            || word.starts_with("متضيف")
            || word.starts_with("متنشئ")
            || word == "بلاش"
            || word == "لا"
            || word == "مش"
    })
}

/// Two words as the tables compare them: folded the same way, equal, and with the punctuation a
/// sentence leaves on a word ("js," in a list) taken off. `+` and `#` stay: they are in `c++`.
fn same(a: &str, b: &str) -> bool {
    const EDGES: [char; 10] = [',', '.', ';', ':', '!', '?', '،', '؛', '«', '»'];
    let fold = |text: &str| {
        normalise(text)
            .trim_matches(|ch: char| EDGES.contains(&ch) || ch == '"' || ch.is_whitespace())
            .to_owned()
    };
    fold(a) == fold(b)
}

/// The user's folder.
fn home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test that cannot set up its own data should fail loudly, not return early"
)]
mod tests {
    #![allow(clippy::print_stdout)]
    use super::*;

    /// The folder the tests stand in, so a name that comes from the open folder is predictable.
    const HERE: &str = r"C:\Users\ahmed\Desktop";

    /// The plan as a list of rows: `F:` a folder, `f:` a file.
    fn plan_of(text: &str) -> Option<Vec<String>> {
        read(text, Path::new(HERE)).map(|plan| {
            plan.items
                .iter()
                .map(|item| {
                    // One separator in the tests, whatever the machine running them uses.
                    let path = item
                        .action
                        .path
                        .display()
                        .to_string()
                        .replace("\\/", "\\")
                        .replace('/', "\\");
                    match item.action.kind {
                        ActionKind::CreateFolder => format!("F:{path}"),
                        ActionKind::CreateFile => format!("f:{path}"),
                        other => format!("?{other}"),
                    }
                })
                .collect()
        })
    }

    /// A format on its own is not a request. Three sentences that name one and ask for nothing:
    /// the reader made a file out of each of them (`صورة.png`, `main.go`, `صورة.png`) and the plan
    /// ran on one tick, because a create asks nothing.
    #[test]
    fn a_format_alone_is_not_a_request() {
        for said in ["الصور", "ظبط الصور", "الجو حلو النهاردة", "امسخ الصور"]
        {
            assert_eq!(plan_of(said), None, "{said} asked for no file");
        }
    }

    /// «جو» is the Go language and «الجو» is the weather: the article is not folded away for the
    /// format table, so one is not read as the other.
    #[test]
    fn the_weather_is_not_the_go_language() {
        assert_eq!(plan_of("الجو حلو النهاردة"), None);
        assert_eq!(
            plan_of("اعمل ملف جو"),
            Some(vec![r"f:C:\Users\ahmed\Desktop\main.go".to_owned()])
        );
    }

    /// The legitimate ones stay: a sentence that asks for a file still gets one.
    #[test]
    fn a_sentence_that_asks_for_a_file_still_makes_it() {
        assert_eq!(
            plan_of("انشئ صورة png"),
            Some(vec![r"f:C:\Users\ahmed\Desktop\صورة.png".to_owned()])
        );
        assert_eq!(
            plan_of("اعمل ملف js"),
            Some(vec![r"f:C:\Users\ahmed\Desktop\app.js".to_owned()])
        );
    }

    /// The plan the whole batch is judged by: أفق on E, with html, js and cpp inside it.
    fn the_one() -> Vec<String> {
        vec![
            r"F:E:\أفق".to_owned(),
            r"f:E:\أفق\index.html".to_owned(),
            r"f:E:\أفق\app.js".to_owned(),
            r"f:E:\أفق\main.cpp".to_owned(),
        ]
    }

    /// The same intent, said ten ways: every one of them is the same four steps.
    #[test]
    fn the_same_intent_in_ten_phrasings_is_one_plan() {
        let said = [
            "اعمل فولدر اسمه أفق في البارتشن E وجواه ملف HTML وملف JavaScript وملف C++",
            "اعمل فولدر أفق في E وجواه html وjs وcpp",
            "عايز مجلد اسمه أفق على الديسك E فيه تلات ملفات html وjavascript وcpp",
            "انشئ فولدر وثلاث ملفات: html, js, cpp في E:\\أفق",
            "سوّي مجلد أفق في القرص E وحط فيه ملف اتش تي ام ال وملف جافاسكريبت وملف سي بلس بلس",
            "محتاج فولدر اسمه أفق على درايف E فيه ملف html وملف js وملف cpp",
            "اعمللي فولدر أفق في الـE وفيه ملفات html وjs وcpp",
            "انشئ مجلد أفق في E ثم اعمل جواه ملف html وملف js وملف cpp",
            "اعمل مجلد باسم أفق في بارتيشن E وجواه ٣ ملفات: html وjs وcpp",
            "create folder أفق on drive E with html and js and cpp files",
        ];
        for one in said {
            assert_eq!(plan_of(one).as_deref(), Some(the_one().as_slice()), "{one}");
        }
    }

    /// Ten other intents, each read as its own plan.
    #[test]
    fn ten_other_intents_read_as_their_own_plan() {
        let cases: [(&str, &[&str]); 10] = [
            (
                "اعمل فولدر اسمه مشاريع في بارتيشن D وجواه ملف python",
                &[r"F:D:\مشاريع", r"f:D:\مشاريع\main.py"],
            ),
            (
                "اعمل خمس ملفات json في فولدر اسمه داتا في E",
                &[
                    r"F:E:\داتا",
                    r"f:E:\داتا\data.json",
                    r"f:E:\داتا\data2.json",
                    r"f:E:\داتا\data3.json",
                    r"f:E:\داتا\data4.json",
                    r"f:E:\داتا\data5.json",
                ],
            ),
            (
                "انشئ فولدر اسمه اوراقي في E وجواه ملف docx وملف xlsx",
                &[
                    r"F:E:\اوراقي",
                    r"f:E:\اوراقي\مستند.docx",
                    r"f:E:\اوراقي\جدول.xlsx",
                ],
            ),
            (
                "اعمل ملفين html في E:\\موقع",
                &[r"f:E:\موقع\index.html", r"f:E:\موقع\index2.html"],
            ),
            (
                "سوّي فولدر اسمه كود في D وجواه ملف c وملف cs",
                &[r"F:D:\كود", r"f:D:\كود\main.c", r"f:D:\كود\Program.cs"],
            ),
            (
                "اعمل فولدر اسمه My Site في E وجواه ملف css",
                &[r"F:E:\My Site", r"f:E:\My Site\style.css"],
            ),
            (
                "انشئ مجلد اسمه تجارب في E وجواه ملف md وملف txt",
                &[
                    r"F:E:\تجارب",
                    r"f:E:\تجارب\README.md",
                    r"f:E:\تجارب\notes.txt",
                ],
            ),
            (
                "اعمل فولدر اسمه ارشيف في E وجواه ملف ps1",
                &[r"F:E:\ارشيف", r"f:E:\ارشيف\script.ps1"],
            ),
            (
                "اعمل فولدر اسمه عرض في E وجواه ملف pptx",
                &[r"F:E:\عرض", r"f:E:\عرض\عرض.pptx"],
            ),
            (
                "اعمل فولدر اسمه مقاطع في E وجواه ملفين mp4",
                &[
                    r"F:E:\مقاطع",
                    r"f:E:\مقاطع\فيديو.mp4",
                    r"f:E:\مقاطع\فيديو2.mp4",
                ],
            ),
        ];
        for (said, want) in cases {
            let want: Vec<String> = want.iter().map(|row| (*row).to_owned()).collect();
            assert_eq!(plan_of(said).as_deref(), Some(want.as_slice()), "{said}");
        }
    }

    /// Ten sentences this reader must not plan: another reader owns them, or a piece is missing.
    #[test]
    fn ten_sentences_left_to_the_other_readers() {
        let cases = [
            "امسح الملفات اللي في الفولدر ده وانقل الباقي لـ D",
            "اعمل فولدر أفق في E",
            "اعمل فولدر في E وجواه ملف",
            "متعملش فولدر في E وجواه ملف html",
            "إيه الفرق بين HTML و JavaScript",
            "اعمل فولدر اسمه أفق في E وجواه ملفات",
            "انقل ملفات html لـ E",
            "سمّي الملف ده index.html",
            "كام ملف html عندي",
            "اعمل فولدر اسمه فيديو في E وجواه ملفين mp4",
        ];
        for said in cases {
            assert!(plan_of(said).is_none(), "{said}");
        }
    }

    /// The plan is carried out on a real folder: the folder is made, then the files inside it.
    #[test]
    fn the_plan_runs_on_a_real_folder() {
        let root = std::env::temp_dir().join("atheer-compound-test");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let plan = read(
            "اعمل فولدر اسمه أفق في بارتيشن D وجواه ملف HTML وملف JavaScript وملف C++",
            &root,
        )
        .unwrap();
        assert_eq!(plan.items.len(), 4);
        for item in &plan.items {
            let shown = item
                .action
                .path
                .display()
                .to_string()
                .replace("\\/", "\\")
                .replace('/', "\\");
            let path = shown.strip_prefix("D:\\").unwrap().replace('\\', "/");
            let real = root.join(path);
            match item.action.kind {
                ActionKind::CreateFolder => std::fs::create_dir_all(&real).unwrap(),
                ActionKind::CreateFile => {
                    std::fs::File::create(&real).unwrap();
                    assert!(real.is_file(), "{}", real.display());
                }
                other => panic!("a step that is not a create: {other}"),
            }
        }
        assert!(root.join("أفق/index.html").is_file());
        assert!(root.join("أفق/app.js").is_file());
        assert!(root.join("أفق/main.cpp").is_file());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A sentence with a clear action and a missing piece gets one question, not silence.
    #[test]
    fn a_missing_piece_is_one_question() {
        let folder = Path::new(HERE);
        assert_eq!(
            question("اعمل فولدر في E وجواه ملف", folder).as_deref(),
            Some("اسم الفولدر إيه؟")
        );
        assert_eq!(
            question("اعمل فولدر اسمه أفق في E وجواه ملفات", folder).as_deref(),
            Some("الملفات تكون بأي صيغة؟ (html، js، css، py…)")
        );
        // A plan needs no question, and a sentence that is not this reader's gets none either.
        assert!(question("اعمل فولدر أفق في E وجواه html وjs وcpp", folder).is_none());
        assert!(question("امسح الملفات اللي في الفولدر ده", folder).is_none());
        assert!(question("إيه الفرق بين HTML و JavaScript", folder).is_none());
    }

    /// The table the report is written from: every phrasing and the plan it came out as.
    #[test]
    fn the_phrasings_and_their_plans() {
        let cases = [
            "اعمل فولدر اسمه أفق في البارتشن E وجواه ملف HTML وملف JavaScript وملف C++",
            "اعمل فولدر أفق في E وجواه html وjs وcpp",
            "عايز مجلد اسمه أفق على الديسك E فيه تلات ملفات html وjavascript وcpp",
            "انشئ فولدر وثلاث ملفات: html, js, cpp في E:\\أفق",
            "سوّي مجلد أفق في القرص E وحط فيه ملف اتش تي ام ال وملف جافاسكريبت وملف سي بلس بلس",
            "محتاج فولدر اسمه أفق على درايف E فيه ملف html وملف js وملف cpp",
            "اعمللي فولدر أفق في الـE وفيه ملفات html وjs وcpp",
            "انشئ مجلد أفق في E ثم اعمل جواه ملف html وملف js وملف cpp",
            "اعمل مجلد باسم أفق في بارتيشن E وجواه ٣ ملفات: html وjs وcpp",
            "create folder أفق on drive E with html and js and cpp files",
            "اعمل فولدر اسمه مشاريع في بارتيشن D وجواه ملف python",
            "اعمل خمس ملفات json في فولدر اسمه داتا في E",
            "اعمل ملفين html في E:\\موقع",
            "امسح الملفات اللي في الفولدر ده وانقل الباقي لـ D",
            "اعمل فولدر أفق في E",
            "اعمل فولدر في E وجواه ملف",
            "متعملش فولدر في E وجواه ملف html",
            "إيه الفرق بين HTML و JavaScript",
            "كام ملف html عندي",
        ];
        for said in cases {
            println!("{said}\t{:?}", plan_of(said));
        }
    }
}
