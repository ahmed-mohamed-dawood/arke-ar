// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Where a sentence this PC can carry out on its own plugs in.
//!
//! The Arabic reader that turns "حط الصورة في الشيلف" into a plan is its own feature, and this
//! is the socket it goes into: one trait, one call, and the assistant's own path (local first,
//! then the model, then a plain answer) does not change when it lands. Nothing here calls a
//! model and nothing here reaches the network.

use std::path::{Path, PathBuf};

use crate::plan::Plan;

// How `basit` plugs in (its interface is in `basit-interface-ar.md`, and its crate has no
// dependencies and no network):
//
//   * `Parser::load(tables, name_index)` once, at startup: the two JSON files travel inside the
//     exe (`include_str!`), so there is nothing to install next to it.
//   * `parse_with(raw, context_names, selected_names)`: `context_names` is the open folder's
//     listing (the app already builds one for every message) and `selected_names` is the
//     explorer's selection.
//   * `Decision::Full(ir)` / `Decision::Plan(steps)` with `exec_kind == "plan"` becomes the
//     [`Plan`] this trait returns: `exec_id` picks the [`crate::plan::ActionKind`], `scope` and
//     `name`/`selector` pick the files, `target` is the destination, and `guards` are carried
//     onto the card as they are.
//   * `exec_kind == "tool"` (`stage_to_shelf`, `search_files`) is the app's own work: it comes
//     back as an ask, not a plan.
//   * `exec_kind == "command"` / `"request"` / `"menu"` runs the app's command by `exec_id`; no
//     model is asked and no plan is built.
//   * `Question` and `Out` answer in words: what is missing, or that this is outside the app.
//
// The app owns execution and undo; `basit` owns the words. Nothing above is written yet: it waits
// for the crate.

/// Whether a local plan may run at all, judged by its own words.
///
/// The Arabic reader's tables tie "شيلف" to the Recycle Bin, and "حط الصورة في الشيلف" means the
/// shelf, not the bin. A sentence that talks about the shelf or the tray must never delete
/// anything, whatever the tables say: a deletion only runs when the sentence itself asks for one.
/// This is checked here, in the layer that runs the plan, so a wrong table can cost a refused
/// message and not a file.
#[must_use]
pub fn allowed(text: &str, plan: &Plan) -> bool {
    let deletes = plan
        .items
        .iter()
        .any(|item| item.action.kind == crate::plan::ActionKind::MoveToTrash);
    if !deletes {
        return true;
    }
    let lower = text.to_lowercase();
    let shelf = ["شيلف", "رف ", "الرف", "shelf", "tray"];
    if shelf.iter().any(|word| lower.contains(word)) {
        return false;
    }
    let delete_words = [
        "احذف",
        "امسح",
        "حذف",
        "مسح",
        "زبالة",
        "سلة",
        "delete",
        "trash",
        "remove",
    ];
    delete_words.iter().any(|word| lower.contains(word))
}

/// A reader of commands that needs no network.
/// What a sentence is read in: the folder on screen and the machine that knows its names.
///
/// One value, carried from the page to the reader and down through its stages, so a stage cannot be
/// handed the folder of one sentence and the host of another. It borrows: nothing here owns a path.
#[derive(Clone, Copy)]
pub struct Selection<'a> {
    /// The folder the person is looking at.
    pub folder: &'a Path,
    /// The machine: the folder's listing, the shelf, the names on it.
    pub host: &'a dyn crate::host::Host,
    /// The rows the person has picked in that folder, as the paths the page draws them at. A
    /// sentence about «المحدد» is about these and nothing else; empty means nothing is picked.
    pub chosen: &'a [PathBuf],
}

impl<'a> Selection<'a> {
    /// The folder and the machine it is read against, with nothing picked.
    pub fn new(folder: &'a Path, host: &'a dyn crate::host::Host) -> Self {
        Self {
            folder,
            host,
            chosen: &[],
        }
    }

    /// The same, with the rows the person picked in the folder.
    pub fn with_chosen(
        folder: &'a Path,
        host: &'a dyn crate::host::Host,
        chosen: &'a [PathBuf],
    ) -> Self {
        Self {
            folder,
            host,
            chosen,
        }
    }

    /// The rows the person picked, in the order the page shows them.
    pub fn chosen(&self) -> &'a [PathBuf] {
        self.chosen
    }

    /// Whether `path` is one of the picked rows.
    pub fn is_chosen(&self, path: &Path) -> bool {
        self.chosen.iter().any(|own| own == path)
    }
}

/// What an answer to «the picked rows, or everything of that kind» chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picked {
    /// The rows the person picked in the folder, and nothing else.
    Only,
    /// Everything the sentence's kind resolves to in the folder.
    All,
}

/// Which of the two a line answers, when it answers that at all. Read as an answer, never as a
/// sentence: «الكل» is not a thing to do.
pub fn picked_or_all(text: &str) -> Option<Picked> {
    let said = normalise(text);
    let said = said.trim();
    const ONLY: [&str; 9] = [
        "المنتقى",
        "المنتقي",
        "المحدد",
        "المختار",
        "اللي مختار",
        "اللي مختاره",
        "المظلل",
        "picked",
        "selected",
    ];
    const ALL: [&str; 7] = [
        "الكل",
        "كله",
        "كلهم",
        "كل الملفات",
        "كل حاجة",
        "كل حاجه",
        "all",
    ];
    if ONLY.iter().any(|word| said == *word) {
        return Some(Picked::Only);
    }
    ALL.iter().any(|word| said == *word).then_some(Picked::All)
}

/// Whether the sentence asks for everything in the folder: «كل حاجة», «كل الملفات», «كلهم». A
/// person who said that has already answered the question the picked rows would raise, so the
/// page asks nothing.
pub fn says_everything(text: &str) -> bool {
    let said = normalise(text);
    [
        "كل حاجة",
        "كل حاجه",
        "كل الملفات",
        "كلهم",
        "كله",
        "everything",
        "all of them",
    ]
    .iter()
    .any(|word| said.contains(word))
}

/// Whether the plan is a kind's whole list while the person has picked some of it and not all of
/// it. This is the one case where «الصور» means two things at once: the folder's pictures, or the
/// two of them the person picked. The page asks instead of choosing.
pub fn picked_against_kind(plan: &Plan, chosen: &[PathBuf]) -> bool {
    !chosen.is_empty()
        && chosen.len() < plan.items.len()
        && chosen
            .iter()
            .all(|path| plan.items.iter().any(|item| item.action.path == *path))
}

/// The same plan with only the rows the person picked, or `None` when none of them is on it: a
/// card with nothing on it answers nothing.
pub fn only_picked(plan: &Plan, chosen: &[PathBuf]) -> Option<Plan> {
    let items: Vec<crate::plan::PlanItem> = plan
        .items
        .iter()
        .filter(|item| chosen.iter().any(|path| *path == item.action.path))
        .cloned()
        .collect();
    (!items.is_empty()).then(|| Plan {
        items,
        ..plan.clone()
    })
}

/// A reader this PC runs without a model: it is handed the folder the person is looking at, the
/// machine that folder is on, and the rows they have picked, and answers with a plan or with
/// nothing at all.
pub trait LocalReader: Send + Sync {
    /// The plan `text` asks for, when this PC can work it out on its own: `at` is the folder the
    /// user is looking at and the machine the name in the sentence is looked up on, and `None`
    /// means this is not a command it knows.
    fn read(&self, text: &str, at: &Selection<'_>) -> Option<Plan>;
}

/// A question about what is in the folder, answered without a model: no key, no network, no
/// tokens. Counting is the one thing the app already knows and the model would have to be told
/// the whole folder to work out.
///
/// It fires only on a counting question about a kind it can count, and never on a sentence that
/// asks for something to be done: a verb means a plan, and a plan is not this.
/// Whether a sentence is a question rather than an instruction. The local reader plans changes;
/// a question is never a change, and a plan built out of one is an answer made of the user's own
/// words with a verb glued on.
pub fn is_question(text: &str) -> bool {
    let said = normalise(text);
    [
        "كام",
        "كم",
        "فين",
        "ايه",
        "إيه",
        "ليه",
        "ازاي",
        "هل",
        "مين",
        "امتي",
        "قد ايه",
        "?",
        "؟",
        "how many",
        "where",
        "what",
        "why",
        "which",
        "when",
        "who",
    ]
    .iter()
    .any(|word| said.contains(word))
}

pub fn count_answer(
    text: &str,
    entries: &[crate::host::Listed],
    tally: &crate::prompt::Tally,
    lang: crate::settings::Lang,
) -> Option<String> {
    count_answer_in(text, entries, tally, lang, true)
}

/// The count for a folder the host resolved by name: whether the sentence names another folder is
/// the caller's business there.
pub fn count_answer_in(
    text: &str,
    entries: &[crate::host::Listed],
    tally: &crate::prompt::Tally,
    lang: crate::settings::Lang,
    here_only: bool,
) -> Option<String> {
    let said = normalise(text);
    if !asks_how_many(&said)
        || asks_for_a_change(&said)
        || asks_how(&said)
        || asks_who_or_opinion(&said)
        || asks_outside_the_listing(&said)
        || (here_only && names_another_folder(&said))
    {
        return None;
    }
    let asked = asked_for(&said, tally)?;
    // A bound — a size, a date, "yesterday", "this month" — has to be part of the answer. A count
    // of everything when the question asked for "the ones over 2 MB" is a confident wrong answer,
    // and the model is the better silence.
    let limit = match bound(&said) {
        Limit::None => None,
        Limit::Refuse => return None,
        limit => Some(limit),
    };
    if !tally.seen {
        return Some(unreadable(lang));
    }
    if tally.total == 0 {
        return Some(empty_folder(lang));
    }
    // What the question is about, before the bound narrows it.
    let matching: Vec<&crate::host::Listed> = entries
        .iter()
        .filter(|entry| !entry.folder && matches(&asked, &entry.ext))
        .collect();
    let Some(limit) = limit else {
        return Some(match asked {
            Asked::Ext(ext) => say(
                tally.ext.get(&ext).copied().unwrap_or(0),
                &ext,
                tally,
                lang,
                &said,
            ),
            Asked::Files => say_plain(
                tally.total.saturating_sub(tally.folders),
                "file",
                lang,
                &said,
            ),
            Asked::Kind(kind) => say(
                tally.kinds.get(kind).copied().unwrap_or(0),
                kind,
                tally,
                lang,
                &said,
            ),
            Asked::Folders => say(tally.folders, "folder", tally, lang, &said),
        });
    };
    // A question about the size of the files themselves, not how many there are.
    if limit == Limit::TotalSize {
        let total: u64 = matching.iter().map(|entry| entry.size).sum();
        return Some(size_said(total, &asked, lang, &said));
    }
    let kept: Vec<&&crate::host::Listed> =
        matching.iter().filter(|entry| limit.keeps(entry)).collect();
    Some(narrowed(kept.len(), &asked, lang, &said))
}

/// A bound in a question: a size, a date, or a question about the size itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Limit {
    /// No bound in the sentence.
    None,
    /// A bound this layer cannot work out from the listing.
    Refuse,
    /// A smallest size, in bytes.
    MinSize(u64),
    /// A largest size, in bytes.
    MaxSize(u64),
    /// Changed within this many days.
    Days(u32),
    /// "How big are they": the total size, not a count.
    TotalSize,
}

impl Limit {
    /// Whether an entry is inside the bound.
    fn keeps(&self, entry: &crate::host::Listed) -> bool {
        match self {
            Self::MinSize(min) => entry.size >= *min,
            Self::MaxSize(max) => entry.size <= *max,
            Self::Days(days) => days_ago(&entry.changed).is_some_and(|ago| ago <= *days),
            Self::None | Self::Refuse | Self::TotalSize => true,
        }
    }
}

/// The bound in a sentence, if there is one.
fn bound(said: &str) -> Limit {
    let flat = said.split_whitespace().collect::<Vec<_>>().join(" ");
    let about_size = [
        "حجم",
        "مساح",
        "واخد",
        "واخده",
        "ماخد",
        "بتاخد",
        "شاغل",
        "size",
        "mb",
        "ميجا",
        "كيلو",
        "جيجا",
        "gb",
        "kb",
    ]
    .iter()
    .any(|word| flat.contains(word));
    let bound_word = [
        "فوق", "اكبر", "أكبر", "اكتر", "أكتر", "اقل", "أقل", "تحت", "over", "above", "under",
        "less", "more", "bigger", "smaller", "larger", "than",
    ]
    .iter()
    .any(|word| flat.contains(word));
    if about_size && !bound_word {
        // "how big are they" is answerable; "how big is the biggest" is not.
        if [
            "اكبر", "أكبر", "اصغر", "أصغر", "biggest", "largest", "smallest",
        ]
        .iter()
        .any(|word| flat.contains(word))
        {
            return Limit::Refuse;
        }
        return Limit::TotalSize;
    }
    if about_size && bound_word {
        let Some(amount) = amount(&flat) else {
            return Limit::Refuse;
        };
        let unit = if ["جيجا", "gb"].iter().any(|u| flat.contains(u)) {
            1024 * 1024 * 1024
        } else if ["كيلو", "kb"].iter().any(|u| flat.contains(u)) {
            1024
        } else {
            1024 * 1024
        };
        let bytes = amount.saturating_mul(unit);
        let smaller = ["اقل", "أقل", "تحت", "under", "less"]
            .iter()
            .any(|word| flat.contains(word));
        return if smaller {
            Limit::MaxSize(bytes)
        } else {
            Limit::MinSize(bytes)
        };
    }
    if flat.contains("امبارح") || flat.contains("yesterday") {
        return Limit::Days(1);
    }
    if flat.contains("النهارده") || flat.contains("today") {
        return Limit::Days(0);
    }
    if ["الشهر ده", "هذا الشهر", "this month", "اخر شهر", "آخر شهر"]
        .iter()
        .any(|word| flat.contains(word))
    {
        return Limit::Days(30);
    }
    if ["الاسبوع", "أسبوع", "week"]
        .iter()
        .any(|word| flat.contains(word))
    {
        return Limit::Days(7);
    }
    // A date this layer cannot turn into a filter: "before March", "in 2024".
    if ["قبل", "بعد", "before", "after", "سنة", "year"]
        .iter()
        .any(|word| flat.contains(word))
    {
        return Limit::Refuse;
    }
    Limit::None
}

/// The number in a sentence, Arabic-Indic digits included.
fn amount(said: &str) -> Option<u64> {
    // A number written in words: "اقل من واحد ميجا".
    for (word, value) in [
        ("نص", 1),
        ("واحد", 1),
        ("اتنين", 2),
        ("اثنين", 2),
        ("تلاته", 3),
        ("ثلاثه", 3),
        ("اربعه", 4),
        ("خمسه", 5),
        ("عشره", 10),
    ] {
        if said.split_whitespace().any(|token| token == word) {
            return Some(value);
        }
    }
    let mut digits = String::new();
    for ch in said.chars() {
        match ch {
            '0'..='9' => digits.push(ch),
            '٠'..='٩' => digits.push(char::from(b'0' + (ch as u32 - '٠' as u32) as u8)),
            _ => {
                if !digits.is_empty() {
                    break;
                }
            }
        }
    }
    digits.parse().ok()
}

/// How many days ago a `YYYY-MM-DD` day was, from today in UTC.
fn days_ago(changed: &str) -> Option<u32> {
    let mut parts = changed.split('-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: i64 = parts.next()?.parse().ok()?;
    let day: i64 = parts.next()?.parse().ok()?;
    let then = days_from_civil(year, month, day);
    let today = i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_secs()
            / 86_400,
    )
    .ok()?;
    u32::try_from(today.saturating_sub(then)).ok()
}

/// Days since 1970-01-01 for a civil date (Howard Hinnant's algorithm, the same one the app uses
/// for its own dates).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month_from_march = (month + 9) % 12;
    let day_of_year = (153 * month_from_march + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// Whether an entry is the kind the question asked about.
fn matches(asked: &Asked, ext: &str) -> bool {
    match asked {
        Asked::Ext(wanted) => ext.eq_ignore_ascii_case(wanted),
        Asked::Kind(kind) => crate::prompt::kind_of(ext) == *kind,
        Asked::Files => true,
        Asked::Folders => false,
    }
}

/// The sentence for a count that a bound narrowed: "3 of them".
/// The forms a counted noun takes: many, two, one, and the bare singular that eleven and up go
/// back to. Arabic says two with its own word, three to ten with the plural, and eleven and up
/// with the singular again.
fn forms(what: &str) -> (&'static str, &'static str, &'static str, &'static str) {
    match what {
        "image" => ("صور", "صورتين", "صورة واحدة", "صورة"),
        "video" => ("فيديوهات", "فيديوين", "فيديو واحد", "فيديو"),
        "audio" => ("ملفات صوتية", "ملفين صوت", "ملف صوتي واحد", "ملف صوتي"),
        "document" => ("مستندات", "مستندين", "مستند واحد", "مستند"),
        "archive" => (
            "ملفات مضغوطة",
            "ملفين مضغوطين",
            "ملف مضغوط واحد",
            "ملف مضغوط",
        ),
        "folder" => ("فولدرات", "فولدرين", "فولدر واحد", "فولدر"),
        _ => ("ملفات", "ملفين", "ملف واحد", "ملف"),
    }
}

/// "صورتين" for two, "٥ صور" for five, "٣٠٦ صورة" for three hundred and six: the way a person
/// says it, not a number dropped into a plural.
fn counted(n: usize, what: &str) -> String {
    let (plural, dual, one, singular) = forms(what);
    match n {
        0 => format!("مفيش {plural}"),
        1 => one.to_owned(),
        2 => dual.to_owned(),
        3..=10 => format!("{n} {plural}"),
        _ => format!("{n} {singular}"),
    }
}

/// One of a few ways to say the same thing, chosen by the question itself: the same question
/// always gets the same answer, and two different questions rarely get the same sentence.
fn pick<'a>(seed: &str, variants: &[&'a str]) -> &'a str {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in seed.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    variants[(hash % variants.len() as u64) as usize]
}

fn narrowed(count: usize, asked: &Asked, lang: crate::settings::Lang, seed: &str) -> String {
    let what = match asked {
        Asked::Kind(kind) => *kind,
        Asked::Files => "file",
        Asked::Folders => "folder",
        Asked::Ext(_) => "file",
    };
    let ext = match asked {
        Asked::Ext(ext) => Some(ext.as_str()),
        _ => None,
    };
    match lang {
        crate::settings::Lang::En => match (count, ext) {
            (0, _) => "Nothing in this folder matches that.".to_owned(),
            (1, _) => "There is one that matches.".to_owned(),
            (n, Some(ext)) => format!("There are {n} {ext} files that match."),
            (n, None) => format!("There are {n} {} that match.", words(what).2),
        },
        crate::settings::Lang::Ar => {
            let said = match ext {
                // An extension is named as it is: "٥ ملفات pdf", not "٥ pdf".
                Some(ext) if count > 2 => format!("{count} ملفات {ext}"),
                Some(_ext) if count == 2 => "ملفين".to_owned(),
                Some(ext) => format!("ملف {ext} واحد"),
                None => counted(count, what),
            };
            if count == 0 {
                return "مفيش حاجة بالقيود دي.".to_owned();
            }
            pick(
                seed,
                &[
                    &format!("بالقيود دي: {said}."),
                    &format!("{said} بالقيود دي."),
                    &format!("اللي بالقيود دي {said}."),
                ],
            )
            .to_owned()
        }
    }
}

/// The English singular for a plural, for the "one that matches" sentence.
fn one_en_of(plural: &str) -> &'static str {
    match plural {
        "صور" => "image",
        "فيديوهات" => "video",
        "ملفات صوتية" => "audio file",
        "مستندات" => "document",
        "ملفات مضغوطة" => "archive",
        "فولدرات" => "folder",
        _ => "file",
    }
}

/// The total size of the files the question was about.
fn size_said(total: u64, asked: &Asked, lang: crate::settings::Lang, seed: &str) -> String {
    let what = match asked {
        Asked::Kind(kind) => *kind,
        Asked::Files => "file",
        Asked::Folders => "folder",
        Asked::Ext(_) => "file",
    };
    let size = if total >= 1024 * 1024 * 1024 {
        format!("{:.1} جيجا", total as f64 / (1024.0 * 1024.0 * 1024.0))
    } else if total >= 1024 * 1024 {
        format!("{:.1} ميجا", total as f64 / (1024.0 * 1024.0))
    } else {
        format!("{} كيلو", total / 1024)
    };
    match lang {
        crate::settings::Lang::Ar => pick(
            seed,
            &[
                &format!("واخدين {size} كلهم."),
                &format!("حجمهم كله {size}."),
                &format!("{size} بالظبط."),
                &format!("مجموعهم {size}."),
            ],
        )
        .to_owned(),
        crate::settings::Lang::En => {
            format!("They come to {size} in total ({}).", words(what).2)
        }
    }
}

/// The one sentence for an empty folder.
fn empty_folder(lang: crate::settings::Lang) -> String {
    match lang {
        crate::settings::Lang::Ar => "الفولدر ده فاضي.".to_owned(),
        crate::settings::Lang::En => "This folder is empty.".to_owned(),
    }
}

/// A question whose answer is already in the listing itself: the biggest file, the oldest, what
/// the folder holds, when it last changed. The listing carries a name, a kind, a size and a date
/// per entry, so these are answers this layer can give without asking anyone.
pub fn list_answer(
    text: &str,
    entries: &[crate::host::Listed],
    tally: &crate::prompt::Tally,
    lang: crate::settings::Lang,
) -> Option<String> {
    list_answer_in(text, entries, tally, lang, true)
}

/// The same answers for a folder the sentence named: a name that is not this folder is a reason to
/// read that folder's listing, not a reason to refuse the question.
pub fn list_answer_in(
    text: &str,
    entries: &[crate::host::Listed],
    tally: &crate::prompt::Tally,
    lang: crate::settings::Lang,
    here_only: bool,
) -> Option<String> {
    let said = normalise(text);
    if asks_for_a_change(&said) || (here_only && names_another_folder(&said)) {
        return None;
    }
    let answer = list_core(&said, entries, tally, lang)?;
    // "اكبر ملف عندي" is the whole machine, and this listing is one folder in it: the answer says
    // which folder it is about, so a file somewhere else is never read as the biggest on the PC.
    if here_only && names_the_whole_machine(&said) {
        return Some(match lang {
            crate::settings::Lang::Ar => format!("في الفولدر اللي انت فيه: {answer}"),
            crate::settings::Lang::En => format!("In this folder: {answer}"),
        });
    }
    Some(answer)
}

/// The answers themselves, from a sentence already normalised.
fn list_core(
    said: &str,
    entries: &[crate::host::Listed],
    tally: &crate::prompt::Tally,
    lang: crate::settings::Lang,
) -> Option<String> {
    let asks = |words: &[&str]| {
        words.iter().any(|word| {
            let word = normalise(word);
            if word.contains(' ') {
                // A phrase is looked for as it stands: "اللي في" is two words together.
                said.contains(&word)
            } else {
                says_word(said, &word) || fuzzy_has(said, &word)
            }
        })
    };
    // A guard is compared as it is written, never fuzzily: a near-miss here would refuse a
    // question the listing can answer.
    let strict = |words: &[&str]| {
        words.iter().any(|word| {
            let word = normalise(word);
            if word.contains(' ') {
                said.contains(&word)
            } else {
                says_word(said, &word)
            }
        })
    };
    // What the folder should be, whether a file matters, what one is for: the listing has none of
    // that, and an answer made of counts is an answer to a different question.
    if strict(&[
        "محتاج",
        "محتاجه",
        "مهم",
        "رأي",
        "رايه",
        "بتاع",
        "need",
        "important",
        "opinion",
    ]) {
        return None;
    }
    // "what does this file contain" is about one file's insides, which the listing does not have.
    if strict(&["this file", "الملف ده", "الملف دا"]) && strict(&["contain", "بيحتوي", "فيه ايه"])
    {
        return None;
    }
    // What the sentence asks of the listing, in the order the answers are read: the first one it
    // names is the one it gets. Nothing is answered until one is named — an empty folder is a
    // true sentence about every question, and saying it to one the listing has no answer for is a
    // confident wrong answer.
    let changed =
        asks(&["امتى", "إمتى", "when"]) && asks(&["اتعدل", "اتغير", "changed", "modified"]);
    let opened = asks(&["اخر", "آخر", "last"]) && asks(&["فتحت", "فتحته", "opened"]);
    let biggest = asks(&["اكبر", "أكبر", "biggest", "largest"]);
    let smallest = asks(&["اصغر", "أصغر", "smallest"]);
    let oldest = asks(&["اقدم", "أقدم", "oldest"]);
    let newest = asks(&["اجدد", "أجدد", "احدث", "أحدث", "newest", "latest"]);
    // What the folder holds, and a summary of it: the same answer to both questions. Not for
    // "what changed" — that asks about a day, not about the contents.
    let holds = !strict(&["اتغير", "اتغيرت", "changed", "تغير"])
        && asks(&[
            "ايه",
            "إيه",
            "what",
            "summary",
            "summarise",
            "summarize",
            "ملخص",
        ])
        && asks(&[
            "اللي في",
            "في الفولدر",
            "فيه ايه",
            "فيه إيه",
            "فيها ايه",
            "فيها إية",
            "جواه ايه",
            "جواه إيه",
            "in this folder",
            "contains",
            "what's in",
            "what is in",
            "summary",
            "summarise",
            "summarize",
            "ملخص",
            "الجديد",
        ]);
    if !(changed || opened || biggest || smallest || oldest || newest || holds) {
        return None;
    }
    let files: Vec<&crate::host::Listed> = entries.iter().filter(|entry| !entry.folder).collect();
    if files.is_empty() {
        return Some(empty_folder(lang));
    }
    if changed {
        let pick = files.iter().max_by(|a, b| a.changed.cmp(&b.changed))?;
        return Some(match lang {
            crate::settings::Lang::Ar => {
                format!("آخر تعديل هنا {} — {}.", pick.changed, pick.name)
            }
            crate::settings::Lang::En => {
                format!("The last change here was {} — {}.", pick.changed, pick.name)
            }
        });
    }
    // "the last file I opened" is the newest one the listing has.
    if opened {
        let pick = files.iter().max_by(|a, b| a.changed.cmp(&b.changed))?;
        return Some(match lang {
            crate::settings::Lang::Ar => format!("{} — آخر تعديل {}.", pick.name, pick.changed),
            crate::settings::Lang::En => format!("{} — last changed {}.", pick.name, pick.changed),
        });
    }
    if biggest || smallest {
        let pick = files
            .iter()
            .max_by_key(|entry| entry.size)
            .filter(|_| biggest)
            .or_else(|| {
                files
                    .iter()
                    .min_by_key(|entry| entry.size)
                    .filter(|_| smallest)
            })?;
        return Some(match lang {
            crate::settings::Lang::Ar => format!("{} — {}.", pick.name, size_text(pick.size)),
            crate::settings::Lang::En => format!("{} — {}.", pick.name, size_text(pick.size)),
        });
    }
    if oldest || newest {
        let pick = files
            .iter()
            .min_by(|a, b| a.changed.cmp(&b.changed))
            .filter(|_| oldest)
            .or_else(|| {
                files
                    .iter()
                    .max_by(|a, b| a.changed.cmp(&b.changed))
                    .filter(|_| newest)
            })?;
        return Some(match lang {
            crate::settings::Lang::Ar => format!("{} — آخر تعديل {}.", pick.name, pick.changed),
            crate::settings::Lang::En => format!("{} — last changed {}.", pick.name, pick.changed),
        });
    }
    let folders = tally.folders;
    let count = tally.total.saturating_sub(folders);
    let mut names: Vec<&str> = files
        .iter()
        .take(3)
        .map(|entry| entry.name.as_str())
        .collect();
    names.sort_unstable();
    let listed = names.join("، ");
    Some(match lang {
        crate::settings::Lang::Ar => {
            format!("فيه {count} ملف و{folders} فولدر. أولهم: {listed}.")
        }
        crate::settings::Lang::En => {
            format!("{count} files and {folders} folders. First: {listed}.")
        }
    })
}

/// A size as a person reads it.
fn size_text(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        format!("{:.1} جيجا", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    } else if bytes >= 1024 * 1024 {
        format!("{:.1} ميجا", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{} كيلو", bytes / 1024)
    } else {
        format!("{bytes} بايت")
    }
}

/// A question about where something is: the first few names of that kind, answered from the
/// listing. Not a count, and not a reason to wake the model for a folder it already has.
pub fn where_answer(
    text: &str,
    entries: &[crate::host::Listed],
    tally: &crate::prompt::Tally,
    lang: crate::settings::Lang,
) -> Option<String> {
    where_answer_in(text, entries, tally, lang, true)
}

/// The place for a folder the host resolved by name.
pub fn where_answer_in(
    text: &str,
    entries: &[crate::host::Listed],
    tally: &crate::prompt::Tally,
    lang: crate::settings::Lang,
    here_only: bool,
) -> Option<String> {
    let said = normalise(text);
    let said_text = said.clone();
    if asks_for_a_change(&said)
        || asks_how(&said)
        || asks_who_or_opinion(&said)
        || asks_outside_the_listing(&said)
        || (here_only && names_another_folder(&said))
    {
        return None;
    }
    if !["فين", "where"]
        .iter()
        .any(|word| said.contains(*word) || fuzzy_has(&said, word))
    {
        return None;
    }
    let (kind, _) = KINDS
        .iter()
        .find(|(_, words)| words.iter().any(|word| said.contains(word)))?;
    if !tally.seen {
        return Some(unreadable(lang));
    }
    let found: Vec<&crate::host::Listed> = entries
        .iter()
        .filter(|entry| !entry.folder && crate::prompt::kind_of(&entry.ext) == *kind)
        .collect();
    let (plural, one, english) = words(kind);
    let names: Vec<&str> = found
        .iter()
        .take(3)
        .map(|entry| entry.name.as_str())
        .collect();
    Some(match (found.len(), lang) {
        (0, crate::settings::Lang::Ar) => format!("مفيش {plural} في الفولدر ده."),
        (0, crate::settings::Lang::En) => format!("There are no {english} in this folder."),
        (1, crate::settings::Lang::Ar) => format!("{one} اللي هنا اسمه {}.", names[0]),
        (1, crate::settings::Lang::En) => format!("The {} here is {}.", one_en(kind), names[0]),
        (n, crate::settings::Lang::Ar) => {
            let said = counted(n, kind);
            pick(
                &said_text,
                &[
                    &format!("{said}: {}.", names.join("، ")),
                    &format!("أولهم {}.", names.join("، ")),
                    &format!("دول اللي عندي من {said}: {}.", names.join("، ")),
                ],
            )
            .to_owned()
        }
        (n, crate::settings::Lang::En) => {
            format!("There are {n} {english}: {}.", names.join(", "))
        }
    })
}

/// Whether a sentence contains a word, allowing one typo in a whole word of it. Compared word by
/// word, not against every slice of the sentence: a slice lets "الشيف" pass for "ارشيف", and a
/// question about the code in a folder becomes a question about archives.
fn fuzzy_has(said: &str, word: &str) -> bool {
    if said.contains(word) {
        return true;
    }
    let word: Vec<char> = word.chars().collect();
    if word.len() < 3 {
        return false;
    }
    for token in said.split_whitespace() {
        // "الفوللدرات" and "فولدرات" are the same word with the article on it.
        let token = token.strip_prefix("ال").unwrap_or(token);
        let token: Vec<char> = token.chars().collect();
        if token.len().abs_diff(word.len()) > 1 {
            continue;
        }
        if edit_within_one(&token, &word) {
            return true;
        }
    }
    false
}

/// Whether two words are at most one edit apart.
fn edit_within_one(a: &[char], b: &[char]) -> bool {
    if a.len().abs_diff(b.len()) > 1 {
        return false;
    }
    let (mut i, mut j, mut wrong) = (0, 0, 0);
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            i += 1;
            j += 1;
            continue;
        }
        wrong += 1;
        if wrong > 1 {
            return false;
        }
        match a.len().cmp(&b.len()) {
            std::cmp::Ordering::Greater => i += 1,
            std::cmp::Ordering::Less => j += 1,
            std::cmp::Ordering::Equal => {
                i += 1;
                j += 1;
            }
        }
    }
    wrong + usize::from(i < a.len() || j < b.len()) <= 1
}

/// A question about the name of a file rather than how many there are: "which video is here",
/// "what is the video called". Answered from the listing when exactly one file of that kind is in
/// it, which is the case that does not need a model at all.
pub fn name_answer(
    text: &str,
    entries: &[crate::host::Listed],
    tally: &crate::prompt::Tally,
    lang: crate::settings::Lang,
) -> Option<String> {
    name_answer_in(text, entries, tally, lang, true)
}

/// The name for a folder the host resolved by name.
pub fn name_answer_in(
    text: &str,
    entries: &[crate::host::Listed],
    tally: &crate::prompt::Tally,
    lang: crate::settings::Lang,
    here_only: bool,
) -> Option<String> {
    let said = normalise(text);
    let said_text = said.clone();
    if asks_for_a_change(&said)
        || asks_how(&said)
        || asks_who_or_opinion(&said)
        || asks_outside_the_listing(&said)
        || (here_only && names_another_folder(&said))
    {
        return None;
    }
    let asking = ["اسم", "ايه اسم", "which", "name", "called"]
        .iter()
        .any(|word| said.contains(word))
        || said.contains("اي ");
    if !asking {
        return None;
    }
    let (kind, _) = KINDS
        .iter()
        .find(|(_, words)| words.iter().any(|word| said.contains(word)))?;
    if !tally.seen {
        return Some(unreadable(lang));
    }
    let found: Vec<&crate::host::Listed> = entries
        .iter()
        .filter(|entry| !entry.folder && crate::prompt::kind_of(&entry.ext) == *kind)
        .collect();
    let (plural, one, english) = words(kind);
    let named = |name: &str| match lang {
        crate::settings::Lang::Ar => format!("{one} اللي هنا اسمه {name}."),
        crate::settings::Lang::En => format!("The {} here is {name}.", one_en(kind)),
    };
    Some(match found.len() {
        0 => match lang {
            crate::settings::Lang::Ar => format!("مفيش {plural} في الفولدر ده."),
            crate::settings::Lang::En => format!("There are no {english} in this folder."),
        },
        1 => named(&found[0].name),
        n => match lang {
            crate::settings::Lang::Ar => {
                let said = counted(n, kind);
                pick(
                    &said_text,
                    &[
                        &format!("أولهم {}.", found[0].name),
                        &format!("{said}، أولهم {}.", found[0].name),
                        &format!("زي {}.", found[0].name),
                    ],
                )
                .to_owned()
            }
            crate::settings::Lang::En => {
                format!("There are {n} {english}; the first is {}.", found[0].name)
            }
        },
    })
}

/// What the sentence is asking to be counted.
enum Asked {
    /// One extension, named in the sentence.
    Ext(String),
    /// A kind of file, by the words people use for it.
    Kind(&'static str),
    /// Files of any kind.
    Files,
    /// The folders themselves.
    Folders,
}

/// The target of a count, if the sentence names one. An extension named outright wins: "how many
/// pdfs" is about that extension, not about documents.
fn asked_for(said: &str, tally: &crate::prompt::Tally) -> Option<Asked> {
    let mut exts: Vec<&String> = tally.ext.keys().collect();
    exts.sort();
    for ext in exts {
        if said.contains(ext) || fuzzy_has(&said, ext) {
            return Some(Asked::Ext(ext.clone()));
        }
    }
    // An extension spelled out in Arabic letters: "بي دي اف" is a pdf.
    for (spoken, ext) in SPELLED_OUT {
        if said.contains(spoken) && tally.ext.contains_key(ext) {
            return Some(Asked::Ext((*ext).to_owned()));
        }
    }
    if FILES
        .iter()
        .any(|word| said.contains(word) || fuzzy_has(said, word))
    {
        return Some(Asked::Files);
    }
    if let Some(kind) = kind_of_words(said) {
        return Some(Asked::Kind(kind));
    }
    if ["فولدر", "فولدرات", "مجلد", "مجلدات", "folder"]
        .iter()
        .any(|word| said.contains(word) || fuzzy_has(said, word))
    {
        return Some(Asked::Folders);
    }
    None
}

/// Whether the sentence is a "how many" question.
fn asks_how_many(said: &str) -> bool {
    // Two-letter words are matched whole: "عد" is not inside "عدّل" (changed).
    let whole = ["كم", "عد"];
    if said.split_whitespace().any(|token| whole.contains(&token)) {
        return true;
    }
    [
        "كام",
        "عدد",
        "احسب",
        "قدايه",
        "حجمهم",
        "howmany",
        "howbig",
        "howmuch",
        "count",
    ]
    .iter()
    .any(|word| said.contains(word) || flat(said).contains(word) || fuzzy_has(said, word))
}

/// The sentence without spaces: "كا م" and "كام" are one word typed two ways.
fn flat(said: &str) -> String {
    said.chars().filter(|ch| !ch.is_whitespace()).collect()
}

/// A candidate word without its spaces, for matching against the flat sentence.
fn flat_of(word: &str) -> String {
    word.chars().filter(|ch| !ch.is_whitespace()).collect()
}

/// The kind a sentence names, allowing a typo in the word itself.
fn kind_of_words(said: &str) -> Option<&'static str> {
    KINDS
        .iter()
        .find(|(_, words)| {
            words
                .iter()
                .any(|word| said.contains(word) || fuzzy_has(said, word))
        })
        .map(|(kind, _)| *kind)
}

/// Whether the sentence asks how to do something. "How do I find the big videos" is a question
/// about method, and counting the videos in this folder is not an answer to it.
fn asks_how(said: &str) -> bool {
    ["ازاي", "إزاي", "كيف", "how do", "how can", "how to"]
        .iter()
        .any(|word| said.contains(normalise(word).as_str()))
}

/// Whether the sentence asks for something the folder listing does not carry: a full path, a
/// duration, a date, a quality, the properties of one entry, or entries filtered by a word in
/// their name. The listing has a name, a kind, a size and a date per entry and nothing else, so
/// answering one of these with a count or a name is an answer to a different question.
fn asks_outside_the_listing(said: &str) -> bool {
    // "في المكان ده" is how people say "here": the word "مكان" in it names no other place.
    let here_place = ["المكان ده", "المكان دا", "المكان هذا", "this place"]
        .iter()
        .any(|phrase| said.contains(phrase));
    [
        "مسار",
        "path",
        "مكان",
        "مده",
        "ساعات",
        "دقايق",
        "دقيقه",
        "تاريخ",
        "اتفتح",
        "فتحته",
        "اخر تعديل",
        "اخر ملف",
        "جوده",
        "دقه",
        "ريزوليوشن",
        "resolution",
        "خصائص",
        "تفاصيل",
        "معلومات",
        "properties",
        "عمق",
        "مستوي",
        "بالطول",
        "بالعرض",
        "اسمه فيه",
        "اسمها فيه",
        "اللي اسمها",
        "باسم",
        "مكرر",
        "تكرار",
        "مخفي",
        "مخفيه",
        "فاضي",
        "فاضيه",
        "فاض يه",
        "اقدم",
        "احدث",
        "اكبر ملف",
        "اصغر ملف",
        "اكبر فولدر",
        "اصغر فولدر",
        "الجهاز",
        "البارتيشن",
        "الهارد",
        "الديسك",
        "ابعاد",
        "اللي قبل",
        "اللي بعد",
        "دور على",
        "فين الملف",
        "فين ملف",
        "في المية",
        "نسبة امتلاء",
        "قارن",
        "anywhere",
        "find ",
        // "موجود" is not a topic of its own: "كام صورة موجودة هنا" counts this folder. What asks
        // about the machine carries "الجهاز" or "البارتيشن" instead.
        "هل فيه",
        "فيه ملف",
        "في ملف اسمه",
        "فاضل",
        "متاح",
        "free space",
        "حجمه صفر",
        "حجمها صفر",
        "صفر",
        // Facts about the machine, not about this folder.
        "بطاريه",
        "بطارية",
        "نسخه",
        "نسخة",
        "اصدار",
        "إصدار",
        "فيرجن",
        "version",
        "battery",
        "رام",
        "معالج",
        "ويندوز",
        "النظام",
    ]
    .iter()
    .filter(|word| !(here_place && **word == "مكان"))
    .any(|word| says_word(said, word))
}

/// Whether a sentence says a topic word as a word. A short word is compared whole — "جوده" is not
/// inside "موجوده" — with the article Arabic glues in front taken off; a long one is looked for
/// anywhere, because a topic of six letters and more does not turn up inside another word.
fn says_word(said: &str, word: &str) -> bool {
    let word = normalise(word);
    if word.chars().count() >= 6 {
        return said.contains(&word) || squeeze(said).contains(&squeeze(&word));
    }
    said.split_whitespace().any(|token| {
        let token = token.trim_matches(|ch: char| !ch.is_alphanumeric());
        token == word || token.strip_prefix("ال") == Some(word.as_str())
    })
}

/// The folder a sentence names, when it names one: "فولدر الصوت" is "الصوت", and "في المستندات"
/// is "مستندات". The name comes back without its article and without the words around it, so the
/// host can look for exactly one folder that answers to it.
pub fn folder_named(text: &str) -> Option<String> {
    let said = normalise(text);
    let words: Vec<&str> = said.split_whitespace().collect();
    let here = [
        "ده", "دي", "دى", "دة", "هنا", "هذا", "هذه", "this", "here", "دول",
    ];
    let skip = [
        "اسمه",
        "اسمها",
        "باسم",
        "اللي",
        "اللى",
        "بتاع",
        "الجديد",
        "جديد",
    ];
    for (index, word) in words.iter().enumerate() {
        let bare = word.trim_matches(|ch: char| !ch.is_alphanumeric());
        let bare = bare.strip_prefix("ال").unwrap_or(bare);
        if !["فولدر", "فولدرات", "مجلد", "مجلدات", "folder", "folders"].contains(&bare)
        {
            continue;
        }
        // The name is the next word that is not a pointer to this folder and not a filler.
        for next in words.iter().skip(index + 1).take(3) {
            let next = next.trim_matches(|ch: char| !ch.is_alphanumeric());
            if next.is_empty() || here.contains(&next) || skip.contains(&next) {
                continue;
            }
            let name = next.strip_prefix("ال").unwrap_or(next);
            return Some(name.to_owned());
        }
    }
    // "في المستندات" names the Documents folder.
    for (index, word) in words.iter().enumerate() {
        let bare = word.trim_matches(|ch: char| !ch.is_alphanumeric());
        if !["في", "فى", "in"].contains(&bare) {
            continue;
        }
        let Some(next) = words.get(index + 1) else {
            continue;
        };
        let next = next.trim_matches(|ch: char| !ch.is_alphanumeric());
        if let Some(bare) = next.strip_prefix("ال")
            && kind_of_words(bare).is_some()
        {
            return Some(bare.to_owned());
        }
    }
    None
}

/// The one folder that answers to a name. `None` when none does, and when two do: two folders
/// called "الصور" cannot be told apart by a name, and a count of the wrong one is a wrong answer.
pub fn folder_by_name(folders: &[std::path::PathBuf], name: &str) -> Option<std::path::PathBuf> {
    // The article is how the sentence says "the", not part of the folder's name: "الصوت" and
    // "صوت" are the same folder.
    let wanted = normalise(name);
    let wanted = wanted.strip_prefix("ال").unwrap_or(&wanted).to_owned();
    let mut found: Vec<&std::path::PathBuf> = folders
        .iter()
        .filter(|path| {
            path.file_name()
                .map(|leaf| {
                    let leaf = normalise(&leaf.to_string_lossy());
                    leaf.strip_prefix("ال").unwrap_or(&leaf) == wanted
                })
                .unwrap_or(false)
        })
        .collect();
    found.dedup();
    if found.len() == 1 {
        Some(found[0].clone())
    } else {
        None
    }
}

/// Whether the sentence names a folder that is not this one. The listing is the folder he is
/// standing in, so "how many files in the voice folder" has no answer here even though the words
/// are the ones this layer knows.
fn names_another_folder(said: &str) -> bool {
    let words: Vec<&str> = said.split_whitespace().collect();
    for (index, word) in words.iter().enumerate() {
        let bare = word.strip_prefix("ال").unwrap_or(word);
        if !["فولدر", "فولدرات", "مجلد", "مجلدات", "folder", "folders"].contains(&bare)
        {
            continue;
        }
        match words.get(index + 1) {
            None => {}
            Some(next) => {
                let next = next.trim_matches(|ch: char| !ch.is_alphanumeric());
                // "في الفولدر ده" and "جوه الفولدر": the word after it carries the sentence on,
                // it does not name a second folder.
                let carries_on = [
                    "في",
                    "جوه",
                    "جوا",
                    "على",
                    "من",
                    "بتاع",
                    "اللي",
                    "هو",
                    "عن",
                    "مع",
                    "عندي",
                    "عندك",
                    "معايا",
                    "كام",
                    "كم",
                    "عدد",
                    "موجود",
                    "موجوده",
                    "متاح",
                    "are",
                    "is",
                ];
                if carries_on.contains(&next) {
                    continue;
                }
                let here = [
                    "ده", "دي", "هنا", "هذا", "هذه", "this", "here", "دول", "دى", "دة",
                ];
                if !here.contains(&next) && !next.is_empty() {
                    return true;
                }
            }
        }
    }
    // "في المستندات" is the Documents folder, not the documents here: a definite kind of entry
    // after "in" names a folder.
    for (index, word) in words.iter().enumerate() {
        let bare = word.trim_matches(|ch: char| !ch.is_alphanumeric());
        if !["في", "فى", "in"].contains(&bare) {
            continue;
        }
        if let Some(next) = words.get(index + 1) {
            let next = next.trim_matches(|ch: char| !ch.is_alphanumeric());
            if let Some(bare) = next.strip_prefix("ال")
                && kind_of_words(bare).is_some()
            {
                return true;
            }
        }
    }
    false
}

/// Whether the sentence asks about the whole machine rather than this folder: "اكبر ملف عندي".
/// The listing in hand is one folder, and its answer says so.
fn names_the_whole_machine(said: &str) -> bool {
    let words: Vec<&str> = said.split_whitespace().collect();
    words.iter().any(|word| {
        let bare = word.trim_matches(|ch: char| !ch.is_alphanumeric());
        let bare = bare.strip_prefix("ال").unwrap_or(bare);
        [
            "جهاز",
            "كمبيوتر",
            "لاب",
            "device",
            "pc",
            "computer",
            "laptop",
        ]
        .contains(&bare)
    }) || said.contains("عندي")
        || said.contains("عندى")
        || said.contains("on my")
        || said.contains("كل حاجة")
        || said.contains("كل حاجه")
}

/// Whether the sentence asks who, when, why or what the assistant thinks. None of that is in the
/// folder listing, so counting or naming an entry would be an answer to a different question.
fn asks_who_or_opinion(said: &str) -> bool {
    [
        "مين",
        "امتى",
        "إمتى",
        "ليه",
        "رأيك",
        "رايك",
        "بتفكر",
        "who",
        "when",
        "why",
        "think",
    ]
    .iter()
    .any(|word| said.contains(word))
}

/// A word with its doubled letters collapsed: "نضضفلي" is "نضفلي", and "كاام" is "كام". A slip on
/// the doubled letter is the commonest typo in Arabic typing, and it does not change the word.
fn squeeze(word: &str) -> String {
    let mut out = String::with_capacity(word.len());
    for ch in word.chars() {
        if !out.ends_with(ch) {
            out.push(ch);
        }
    }
    out
}

/// Whether the sentence asks for something to be done. A change is never answered as a count.
fn asks_for_a_change(said: &str) -> bool {
    // A sentence that opens with "كام" or "عدد" is a question about what is there, not an order:
    // "كام صورة شوفتها في الفولدر" holds "شوف", and "شوف" on its own is an order.
    let opens_as_a_question = said
        .split_whitespace()
        .next()
        .is_some_and(|first| ["كام", "كم", "عدد", "how", "بكام"].contains(&first));
    if opens_as_a_question {
        return false;
    }
    let words: Vec<&str> = said
        .split_whitespace()
        .map(|token| token.strip_prefix("ال").unwrap_or(token))
        .collect();
    // "اللي" is "ال" + "لي", and "لي" is one of the verbs: the relative pronoun is not an order.
    let words: Vec<&str> = words
        .into_iter()
        .filter(|word| !["لي", "اللي", "اللى", "الذي", "التي"].contains(word))
        .collect();
    VERBS.iter().any(|verb| {
        let verb = squeeze(verb);
        words.iter().any(|word| squeeze(word).starts_with(&verb))
    }) || (!asks_how_many(said)
        && [
            "rename", "move", "delete", "create", "copy", "zip", "unzip", "install", "download",
            "compress", "extract", "replace",
        ]
        .iter()
        .any(|verb| said.contains(verb)))
}

/// The verbs that ask for something to be done. A sentence that says one of them is an order, and
/// an order answered with a count is the wrong answer to a question nobody asked.
const VERBS: [&str; 98] = [
    "اعمل",
    "كريت",
    "انشئ",
    "أنشئ",
    "سطب",
    "نزل",
    "حمل",
    "ثبت",
    "انسخ",
    "انقل",
    "نقل",
    "احذف",
    "امسح",
    "شيل",
    "حدف",
    "احدف",
    "نضف",
    "نظف",
    "نظم",
    "رتب",
    "اضغط",
    "فك",
    "حول",
    "حدث",
    "شارك",
    "افتح",
    "اقفل",
    "ضيف",
    "زود",
    "خد",
    "قسم",
    "غير",
    "عدل",
    "عدل",
    "رقم",
    "صغر",
    "كبر",
    "ابحث",
    "سيرش",
    "ضع",
    "ارفع",
    "احفظ",
    "الغي",
    "جميع",
    "فصل",
    "دمج",
    "استخرج",
    "اتاكد",
    "حط",
    "بعت",
    "رجع",
    "نقلهم",
    "حمله",
    "سيب",
    "خلي",
    "سجل",
    "وضح",
    "اظهر",
    "اعرض",
    "نزلهم",
    "افصل",
    "قلل",
    "سمي",
    "نضف",
    "ظبط",
    "اضبط",
    "صلح",
    "شوف",
    "حدد",
    "ارمي",
    "امل",
    "دليت",
    "ديلت",
    "هات",
    "هاتلي",
    "رص",
    "سيب",
    "ضيع",
    "الغى",
    "مسح",
    "قص",
    "ابعت",
    "كونفرت",
    "ترجم",
    "نضضف",
    "ادمج",
    "اضط",
    "اكستراكت",
    "نل",
    "انل",
    "استخرج",
    "كرر",
    "بدل",
    "ودي",
    "موف",
    "لم",
    "اجمع",
    "جمع",
];

/// What a talk-mode answer may be built from: this folder, this program, and the list of things
/// the assistant can do. Nothing else — there is no encyclopedia behind it.
pub struct ChatFacts<'a> {
    /// The folder the pane is showing, by name.
    pub folder: &'a str,
    /// Its entries, as the panel knows them.
    pub entries: &'a [crate::host::Listed],
    /// The counts over the whole folder.
    pub tally: &'a crate::prompt::Tally,
    /// The mode the conversation is in, as the panel writes it.
    pub mode: &'a str,
    /// What is on the shelf.
    pub shelf: usize,
}

/// The list of things this assistant can do, said as operations rather than as features.
pub fn capabilities(lang: crate::settings::Lang) -> String {
    match lang {
        crate::settings::Lang::Ar => "بعرف أعمل الحاجات دي:\n\
             • عدّ الملفات: «كام صورة هنا»\n\
             • أسماء الملفات: «اسم الملف إيه»\n\
             • مكانها: «فين الصور»\n\
             • حجمها: «حجم الصور كام»\n\
             • فتح فولدر: «افتح التنزيلات»\n\
             • تنقّل: «ارجع»، «فوق»، «الرئيسية»\n\
             • نسخ: «انسخ صور التنزيلات هنا»\n\
             • تسمية: «سمّي الصور بالتسلسل»\n\
             • الرف: «حطهم في الرف»، «شيل من الرف»، «فضّي الرف»\n\
             • معاينة ومعلومات: «اعرض الملف»، «معلومات الملف»\n\
             • المخفي: «خبّي الملفات المخفية»\n\
             • امسح: «امسح الملف» (لسلة المحذوفات)"
            .to_owned(),
        crate::settings::Lang::En => "I can do these:\n\
             • count: \"how many images here\"\n\
             • names: \"what is the file called\"\n\
             • where: \"where are the images\"\n\
             • size: \"how big are the images\"\n\
             • open a folder: \"open Downloads\"\n\
             • move around: \"back\", \"up\", \"home\"\n\
             • copy: \"copy the images from Downloads here\"\n\
             • rename: \"number the images\"\n\
             • the shelf: \"put them on the shelf\", \"empty the shelf\"\n\
             • preview and info: \"preview the file\", \"file info\"\n\
             • hidden files: \"show hidden files\"\n\
             • delete: \"delete the file\" (to the recycle bin)"
            .to_owned(),
    }
}

/// The sentence for a talk-mode question with no answer here.
pub fn chat_dont_know(lang: crate::settings::Lang) -> String {
    match lang {
        crate::settings::Lang::Ar => "مش عارف. أنا بعرف حاجات الجهاز والبرنامج بس.".to_owned(),
        crate::settings::Lang::En => {
            "I don't know. I only know about this machine and this app.".to_owned()
        }
    }
}

/// Talk mode, answered from what this program actually holds: the folder, the shelf, the mode,
/// and the list of operations. A question about anything else gets [`chat_dont_know`].
pub fn chat_answer(text: &str, facts: &ChatFacts<'_>, lang: crate::settings::Lang) -> String {
    let said = normalise(text);
    // What can you do?
    let asking_what = [
        "تقدر تعمل",
        "بتعرف تعمل",
        "تعمل ايه",
        "what can you do",
        "help",
        "مساعده",
        "مساعدة",
    ]
    .iter()
    .any(|word| said.contains(word));
    if asking_what {
        return capabilities(lang);
    }
    // What is on the shelf, and where am I?
    if ["الرف", "الشيلف", "shelf"]
        .iter()
        .any(|word| said.contains(word))
    {
        return match lang {
            crate::settings::Lang::Ar => format!(
                "على الرف {} حاجة.",
                crate::local::counted_plain(facts.shelf)
            ),
            crate::settings::Lang::En => format!("The shelf has {} items.", facts.shelf),
        };
    }
    if ["الوضع", "mode"].iter().any(|word| said.contains(word)) {
        return match lang {
            crate::settings::Lang::Ar => format!("الوضع الحالي: {}.", facts.mode),
            crate::settings::Lang::En => format!("Mode: {}.", facts.mode),
        };
    }
    if ["اسم الفولدر", "فولدر ايه", "which folder", "what folder"]
        .iter()
        .any(|word| said.contains(word))
    {
        return match lang {
            crate::settings::Lang::Ar => format!(
                "إنت في «{}» وفيه {}.",
                facts.folder,
                crate::local::counted_plain(facts.tally.total)
            ),
            crate::settings::Lang::En => format!(
                "You are in \"{}\", with {} items.",
                facts.folder, facts.tally.total
            ),
        };
    }
    // The folder's own questions are the same ones the question layer answers.
    if let Some(said) = count_answer(text, facts.entries, facts.tally, lang)
        .or_else(|| name_answer(text, facts.entries, facts.tally, lang))
        .or_else(|| where_answer(text, facts.entries, facts.tally, lang))
    {
        return said;
    }
    chat_dont_know(lang)
}

/// A number as a person says it: "حاجة واحدة", "حاجتين", "٥ حاجات".
pub fn counted_plain(n: usize) -> String {
    match n {
        0 => "مفيش حاجة".to_owned(),
        1 => "حاجة واحدة".to_owned(),
        2 => "حاجتين".to_owned(),
        3..=10 => format!("{n} حاجات"),
        _ => format!("{n} حاجة"),
    }
}

/// The sentence for a sentence the assistant cannot carry out: plain, and about itself, with
/// nothing about a model, a key or a network in it.
/// The sentence for a question this PC cannot answer: shorter than the order's, and just as plain.
pub fn dont_know_ask(lang: crate::settings::Lang) -> String {
    match lang {
        crate::settings::Lang::Ar => "مش عارف.".to_owned(),
        crate::settings::Lang::En => "I don't know.".to_owned(),
    }
}

/// What the assistant says when the order it was given is not one it knows: one plain sentence,
/// and where the list of what it does know is. A guess is worse than asking.
pub fn dont_know_command(lang: crate::settings::Lang) -> String {
    match lang {
        crate::settings::Lang::En => {
            "I don't understand that order. Say \"help\" to see what I know.".to_owned()
        }
        crate::settings::Lang::Ar => "مش فاهم الأمر. قول «مساعدة» تشوف اللي أعرفه.".to_owned(),
    }
}

/// Whether the message is asking for the list of what it can do.
pub fn asks_help(text: &str) -> bool {
    let said = text.to_lowercase();
    ["مساعدة", "مساعده", "help", "بتعرف تعمل ايه", "بتعرف ايه"]
        .iter()
        .any(|word| said.contains(word))
}

/// Everything it carries out, in the words people say it: the answer to "help".
pub fn help(lang: crate::settings::Lang) -> String {
    match lang {
        crate::settings::Lang::En => "I can: open a folder or a file by its name, go to Downloads, Desktop, Documents, Pictures, Videos, Music or a drive, copy, move, rename, delete to the recycle bin, make a folder, go back or up or home, print, share, compress, extract, open with a program, the shelf (put on, take off, empty), count the files in a folder, and run the app's own commands (preview, properties, hidden files, refresh, search).".to_owned(),
        crate::settings::Lang::Ar => "بعرف: أفتح فولدر أو ملف باسمه، أروح للتنزيلات أو سطح المكتب أو المستندات أو الصور أو الفيديوهات أو الموسيقى أو لمشغل أقراص، أنسخ، أنقل، أسمّي، أحذف لسلة المحذوفات، أعمل فولدر، أرجع أو أطلع أو أروح للرئيسية، أطبع، أشارك، أضغط، أفك الضغط، أفتح ببرنامج، الرف (ضيف/شيل/فضّي)، أحسب عدد الملفات، وأنفّذ أوامر البرنامج (معاينة، معلومات، الملفات المخفية، تحديث، بحث).".to_owned(),
    }
}

pub fn dont_know(lang: crate::settings::Lang) -> String {
    match lang {
        crate::settings::Lang::Ar => "مش عارف أعمل ده.".to_owned(),
        crate::settings::Lang::En => "I can't do that.".to_owned(),
    }
}

/// The one sentence for a folder that could not be read: the local layer says it cannot, rather
/// than answering zero or saying nothing at all.
fn unreadable(lang: crate::settings::Lang) -> String {
    match lang {
        crate::settings::Lang::Ar => "مقدرتش أقرأ الفولدر ده دلوقتي. جرّب تفتحه تاني.".to_owned(),
        crate::settings::Lang::En => {
            "I could not read this folder just now. Try opening it again.".to_owned()
        }
    }
}

/// The words that mean a file of any kind.
const FILES: [&str; 21] = [
    "ملفات",
    "ملف",
    "فايلات",
    "فايل",
    "فايلز",
    "الملفات",
    "الملف",
    "الفايلات",
    "الفايل",
    "files",
    "file",
    "items",
    "حاجات",
    "حاجه",
    "عناصر",
    "عنصر",
    "واحد",
    "واحده",
    "things",
    "thing",
    "stuff",
];

/// Extensions as people spell them out in Arabic letters.
const SPELLED_OUT: [(&str, &str); 6] = [
    ("بي دي اف", "pdf"),
    ("بي دي إف", "pdf"),
    ("جي بي جي", "jpg"),
    ("جي بي إي جي", "jpg"),
    ("بي ان جي", "png"),
    ("ام بي فور", "mp4"),
];

/// The words that name one kind. Every list is in the normalised spelling (see [`normalise`]).
const KINDS: [(&str, &[&str]); 6] = [
    (
        "image",
        &[
            "صور",
            "صوره",
            "صورات",
            "الصورات",
            "الصور",
            "ايميج",
            "image",
            "picture",
            "photo",
        ],
    ),
    (
        "video",
        &[
            "فيديو",
            "فيديوهات",
            "فديو",
            "فديوهات",
            "فيديوز",
            "الفيديو",
            "الفيديوهات",
            "مقاطع",
            "video",
            "clip",
        ],
    ),
    (
        "audio",
        &[
            "صوت",
            "اغاني",
            "اغنيه",
            "الاغاني",
            "الاغنيات",
            "اغنيات",
            "صوتيات",
            "audio",
            "song",
        ],
    ),
    (
        "document",
        &["مستند", "مستندات", "المستندات", "ورق", "document", "doc"],
    ),
    ("archive", &["ارشيف", "الارشيف", "مضغوط", "archive", "zip"]),
    ("other", &["غيرها", "تاني", "other"]),
];

/// The text as it is matched: no diacritics, and one spelling of the letters people type two
/// ways. `صورة` and `صوره` are the same question.
pub(crate) fn normalise(text: &str) -> String {
    text.chars()
        .filter(|ch| !matches!(ch, '\u{0640}' | '\u{064b}'..='\u{0652}' | '\u{0670}'))
        .map(|ch| match ch {
            'أ' | 'إ' | 'آ' => 'ا',
            'ى' => 'ي',
            'ة' => 'ه',
            other => other,
        })
        .collect::<String>()
        .to_lowercase()
}

/// The English singular of a kind, for "there is one …".
fn one_en(what: &str) -> &'static str {
    match what {
        "image" => "image",
        "video" => "video",
        "audio" => "audio file",
        "document" => "document",
        "archive" => "archive",
        "folder" => "folder",
        _ => "file",
    }
}

/// The plural, the "one" phrase and the English plural of a kind.
fn words(what: &str) -> (&'static str, &'static str, &'static str) {
    match what {
        "image" => ("صور", "صورة واحدة", "images"),
        "video" => ("فيديوهات", "فيديو واحد", "videos"),
        "audio" => ("ملفات صوتية", "ملف صوتي واحد", "audio files"),
        "document" => ("مستندات", "مستند واحد", "documents"),
        "archive" => ("ملفات مضغوطة", "ملف مضغوط واحد", "archives"),
        "folder" => ("فولدرات", "فولدر واحد", "folders"),
        _ => ("ملفات", "ملف واحد", "files"),
    }
}

/// The sentence, in the language the app is showing. A zero on a folder that is not empty is
/// said with what is actually in it, so that "none" is never the whole answer.
/// The sentence for a kind, without the breakdown: used where the count is the whole answer.
fn say_plain(count: usize, what: &str, lang: crate::settings::Lang, seed: &str) -> String {
    match lang {
        crate::settings::Lang::En => {
            let english = words(what).2;
            match count {
                0 => "There are no files here.".to_owned(),
                1 => "There is one file here.".to_owned(),
                n => format!("There are {n} {english} files here."),
            }
        }
        crate::settings::Lang::Ar => match count {
            0 => pick(
                seed,
                &[
                    "مفيش ملفات هنا.",
                    "مافيش ولا ملف في الفولدر ده.",
                    "الفولدر مفيهوش ملفات.",
                ],
            )
            .to_owned(),
            _ => {
                let said = counted(count, what);
                pick(
                    seed,
                    &[
                        &format!("فيه {said} هنا."),
                        &format!("{said} في الفولدر ده."),
                        &format!("حسبتهم: {said}."),
                        &format!("لقيت {said}."),
                    ],
                )
                .to_owned()
            }
        },
    }
}

fn say(
    count: usize,
    what: &str,
    tally: &crate::prompt::Tally,
    lang: crate::settings::Lang,
    seed: &str,
) -> String {
    // An extension is named as it is: "١٢ ملف pdf", not "١٢ ملفات".
    let known = matches!(
        what,
        "image" | "video" | "audio" | "document" | "archive" | "folder" | "file"
    );
    if !known {
        return match (count, lang) {
            (0, crate::settings::Lang::Ar) => {
                format!("مفيش ملفات {what} هنا. {}", breakdown(tally, lang))
            }
            (1, crate::settings::Lang::Ar) => format!("فيه ملف {what} واحد."),
            (n, crate::settings::Lang::Ar) => format!("فيه {n} ملف {what}."),
            (0, crate::settings::Lang::En) => {
                format!("There are no {what} files here. {}", breakdown(tally, lang))
            }
            (1, crate::settings::Lang::En) => format!("There is one {what} file here."),
            (n, crate::settings::Lang::En) => format!("There are {n} {what} files here."),
        };
    }
    match lang {
        crate::settings::Lang::En => {
            let english = words(what).2;
            match count {
                0 if tally.total > 0 => {
                    format!("There are no {english} here. {}", breakdown(tally, lang))
                }
                0 => format!("There are no {english} here."),
                1 => "There is one here.".to_owned(),
                n => format!("There are {n} {english} here."),
            }
        }
        crate::settings::Lang::Ar => match count {
            0 if tally.total > 0 => {
                let (plural, _, _, singular) = forms(what);
                format!(
                    "{}{}",
                    pick(
                        seed,
                        &[
                            &format!("مفيش {plural} هنا. "),
                            &format!("مافيش ولا {singular} في الفولدر ده. "),
                            &format!("مش لاقي {plural} هنا. "),
                        ]
                    ),
                    breakdown(tally, lang)
                )
            }
            0 => pick(
                seed,
                &[
                    "مفيش حاجة من دي هنا.",
                    "مافيش ولا واحد في الفولدر ده.",
                    "مش لاقي حاجة زي دي هنا.",
                ],
            )
            .to_owned(),
            _ => {
                let said = counted(count, what);
                pick(
                    seed,
                    &[
                        &format!("فيه {said} هنا."),
                        &format!("{said} في الفولدر ده."),
                        &format!("حسبتهم: {said}."),
                        &format!("لقيت {said}."),
                        &format!("{said} بالظبط."),
                    ],
                )
                .to_owned()
            }
        },
    }
}

/// What the folder does hold, by kind, biggest first: "فيه 201 ملف: 150 صورة، 40 مستند، 11 غيرها."
fn breakdown(tally: &crate::prompt::Tally, lang: crate::settings::Lang) -> String {
    let mut kinds: Vec<(&str, usize)> = tally
        .kinds
        .iter()
        .filter(|(_, count)| **count > 0)
        .map(|(kind, count)| (*kind, *count))
        .collect();
    // The folders are part of the count the sentence gives, so they are part of the list too:
    // "17 things: 12 images, 4 documents" left the reader adding up to 16.
    if tally.folders > 0 {
        kinds.push(("folder", tally.folders));
    }
    kinds.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    // Three is a sentence; a folder with eight kinds is a table, and the panel has no room for
    // one.
    kinds.truncate(3);
    let parts: Vec<String> = kinds
        .iter()
        .map(|(kind, count)| match lang {
            crate::settings::Lang::Ar => format!("{count} {}", words(kind).0),
            crate::settings::Lang::En => format!("{count} {}", words(kind).2),
        })
        .collect();
    if parts.is_empty() {
        return String::new();
    }
    match lang {
        crate::settings::Lang::Ar => {
            format!("بس فيه {} حاجة جواه: {}.", tally.total, parts.join("، "))
        }
        crate::settings::Lang::En => {
            format!("It holds {} items: {}.", tally.total, parts.join(", "))
        }
    }
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    reason = "a test that cannot set up its own data should fail loudly, not return early"
)]
#[cfg(test)]
mod selection_tests {
    use super::Selection;
    use crate::host::Empty;
    use std::path::{Path, PathBuf};

    /// The rows the person picked travel to the reader with the folder, and a sentence about
    /// «المحدد» is about exactly these: two picked rows, and one in the folder that is not.
    #[test]
    fn a_selection_carries_the_rows_the_person_picked() {
        let picked = [
            PathBuf::from("/tmp/at/صورة.png"),
            PathBuf::from("/tmp/at/تقرير.txt"),
        ];
        let at = Selection::with_chosen(Path::new("/tmp/at"), &Empty, &picked);
        assert_eq!(
            at.chosen(),
            picked.as_slice(),
            "both rows, in the page's order"
        );
        assert!(at.is_chosen(Path::new("/tmp/at/صورة.png")));
        assert!(
            !at.is_chosen(Path::new("/tmp/at/ملف.txt")),
            "a row nobody picked"
        );
        assert_eq!(
            at.folder,
            Path::new("/tmp/at"),
            "and the folder it was read in"
        );
    }

    /// Nothing picked is nothing picked: a reader handed a plain selection must not be given a row
    /// the person never marked.
    #[test]
    fn a_selection_with_nothing_picked_carries_no_rows() {
        let at = Selection::new(Path::new("/tmp/at"), &Empty);
        assert!(at.chosen().is_empty());
        assert!(!at.is_chosen(Path::new("/tmp/at/صورة.png")));
    }

    /// A plan of pictures, for the two tests below.
    fn pictures(paths: &[&str]) -> crate::plan::Plan {
        use crate::plan::{Action, ActionKind, PlanItem};
        crate::plan::Plan {
            summary: "نقل لسلة المحذوفات".to_owned(),
            items: paths
                .iter()
                .map(|path| PlanItem {
                    action: Action {
                        kind: ActionKind::MoveToTrash,
                        path: PathBuf::from(path),
                        to: None,
                        name: None,
                    },
                    selected: true,
                    clash: None,
                    refused: None,
                })
                .collect(),
            ..crate::plan::Plan::default()
        }
    }

    /// «امسح الصور» with two of the folder's three pictures picked: the kind resolves to three and
    /// the person marked two, so the page asks which was meant instead of choosing.
    #[test]
    fn two_of_three_picked_asks_which_ones_the_sentence_meant() {
        let plan = pictures(&["/tmp/at/a.jpg", "/tmp/at/b.jpg", "/tmp/at/c.png"]);
        let picked = [
            PathBuf::from("/tmp/at/a.jpg"),
            PathBuf::from("/tmp/at/b.jpg"),
        ];
        assert!(
            super::picked_against_kind(&plan, &picked),
            "two picked of the kind's three is the case the page asks about"
        );
        let all = [
            PathBuf::from("/tmp/at/a.jpg"),
            PathBuf::from("/tmp/at/b.jpg"),
            PathBuf::from("/tmp/at/c.png"),
        ];
        assert!(
            !super::picked_against_kind(&plan, &all),
            "everything picked is no disagreement: the card is the plan as it is"
        );
        assert!(
            !super::picked_against_kind(&plan, &[]),
            "nothing picked is the kind's plain reading"
        );
        assert!(
            !super::picked_against_kind(&plan, &[PathBuf::from("/tmp/at/تقرير.txt")]),
            "a row the plan is not about: the sentence named something else"
        );
        assert!(
            super::says_everything("امسح كل حاجة"),
            "«كل حاجة» is the person's own answer, so nothing is asked"
        );
        assert!(!super::says_everything("امسح الصور"));
    }

    /// «المنتقى» keeps the picked rows and «الكل» keeps the plan whole; a word that is neither
    /// answers neither.
    #[test]
    fn the_answer_keeps_the_picked_rows_or_the_whole_kind() {
        let plan = pictures(&["/tmp/at/a.jpg", "/tmp/at/b.jpg", "/tmp/at/c.png"]);
        let picked = [
            PathBuf::from("/tmp/at/a.jpg"),
            PathBuf::from("/tmp/at/b.jpg"),
        ];
        assert_eq!(super::picked_or_all("المنتقى"), Some(super::Picked::Only));
        assert_eq!(super::picked_or_all(" الكل "), Some(super::Picked::All));
        assert_eq!(super::picked_or_all("مش عارف"), None);
        let only = super::only_picked(&plan, &picked).expect("two rows are a card");
        assert_eq!(
            only.items.len(),
            2,
            "the picked rows, not the folder's three"
        );
        assert_eq!(only.summary, plan.summary, "and the sentence's own line");
        assert!(
            super::only_picked(&plan, &[PathBuf::from("/tmp/at/تقرير.txt")]).is_none(),
            "a card with nothing on it is not an answer"
        );
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::print_stdout)]
    use super::*;
    use crate::plan::{Action, ActionKind, PlanItem};

    fn plan(kind: ActionKind) -> Plan {
        Plan {
            summary: String::new(),
            items: vec![PlanItem {
                action: Action {
                    kind,
                    path: "C:/pictures/one.png".into(),
                    to: None,
                    name: None,
                },
                selected: true,
                clash: None,
                refused: None,
            }],
            ..Plan::default()
        }
    }

    /// The shelf is not the bin: a sentence about the shelf never deletes, even when the tables
    /// say `move_to_trash`, and a sentence that does ask to delete still may.
    /// A tally the app built from a folder it could read.
    fn seen() -> crate::prompt::Tally {
        crate::prompt::Tally {
            seen: true,
            ..crate::prompt::Tally::default()
        }
    }

    #[test]
    fn a_folder_of_images_asked_about_with_the_word_file_does_not_answer_zero() {
        // His folder: 201 pictures and nothing else. "فين كام ملف هنا" is a question about the
        // files in it, and the answer is 201, not none.
        let mut tally = seen();
        for _ in 0..201 {
            tally.add(false, "jpg");
        }
        let said = count_answer("فين كام ملف هنا", &[], &tally, crate::settings::Lang::Ar)
            .expect("a count, not a model call");
        assert!(
            said.contains("201"),
            "the answer left the folder's own files out: {said}"
        );
        assert!(!said.contains("مفيش ملفات هنا."), "{said}");
        // The other spelling of the same question is a count word too.
        let said = count_answer("في كام فايل هنا", &[], &tally, crate::settings::Lang::Ar)
            .expect("a count, not a model call");
        assert!(said.contains("201"), "{said}");
        // And a kind that really is absent says what is there instead of a bare zero.
        let said =
            count_answer("كام فيديو هنا", &[], &tally, crate::settings::Lang::Ar).expect("a count");
        assert!(
            said.contains("فيديوهات") || said.contains("فيديو "),
            "{said}"
        );
        assert!(said.contains("201"), "the breakdown is missing: {said}");
    }

    #[test]
    fn a_folder_that_was_not_read_and_an_empty_one_are_different_answers() {
        let mut unseen = crate::prompt::Tally::default();
        unseen.add(false, "jpg");
        // Not silence: an empty screen reads as a broken app, so the layer says it could not
        // read the folder instead of answering zero or saying nothing.
        assert_eq!(
            count_answer("كام صورة هنا", &[], &unseen, crate::settings::Lang::Ar)
                .expect("a sentence"),
            "مقدرتش أقرأ الفولدر ده دلوقتي. جرّب تفتحه تاني."
        );
        let empty = seen();
        assert_eq!(
            count_answer("كام صورة هنا", &[], &empty, crate::settings::Lang::Ar).expect("a count"),
            "الفولدر ده فاضي."
        );
    }

    #[test]
    fn a_counting_question_is_answered_without_a_model() {
        let mut tally = seen();
        for _ in 0..12 {
            tally.add(false, "jpg");
        }
        tally.add(false, "pdf");
        tally.add(true, "");
        let said = count_answer("فين كام صورة هنا", &[], &tally, crate::settings::Lang::Ar)
            .expect("a count, not a model call");
        assert!(said.contains("12"), "the count is missing: {said}");
        assert!(!said.contains("؟"), "a question came back: {said}");
        assert!(
            count_answer(
                "how many images are here",
                &[],
                &tally,
                crate::settings::Lang::En,
            )
            .expect("a count")
            .contains("12"),
            "the English count is missing its number"
        );
        let said = count_answer("كام pdf هنا", &[], &tally, crate::settings::Lang::Ar)
            .expect("by extension");
        assert!(said.contains("pdf"), "the extension is missing: {said}");
        let said =
            count_answer("كام فولدر هنا", &[], &tally, crate::settings::Lang::Ar).expect("folders");
        assert!(
            said.contains("فولدر واحد"),
            "the folder count is missing: {said}"
        );
    }

    #[test]
    fn an_unrecognised_question_is_not_answered_at_all() {
        // From his machine: a question about a folder of four PDFs, in words the layer does not
        // know. The right answer is no answer, not the question with a verb glued on.
        let mut tally = seen();
        for _ in 0..4 {
            tally.add(false, "pdf");
        }
        tally.add(true, "");
        for text in ["في كام دي اي اف الشيفرة", "في كام دي اي هنا", "فين التقرير"]
        {
            assert!(
                count_answer(text, &[], &tally, crate::settings::Lang::Ar).is_none(),
                "answered a question it did not understand: {text}"
            );
        }
    }

    #[test]
    fn no_answer_echoes_the_question_and_every_answer_is_a_known_shape() {
        let mut tally = seen();
        for _ in 0..12 {
            tally.add(false, "jpg");
        }
        for _ in 0..4 {
            tally.add(false, "pdf");
        }
        tally.add(true, "");
        // Commands (which must not be answered) and questions (which may be), in both languages.
        let corpus = [
            "افتح مسح",
            "امسح التاني",
            "افتح الديسكتوب",
            "حط الصورة في الشيلف",
            "اعمل فولدر اسمه تقارير",
            "انقل التقرير للديسكتوب",
            "سمي الملف تقرير",
            "رتب التنزيلات",
            "احذف الصور القديمة",
            "فين كام صورة هنا",
            "في كام فايل هنا",
            "كام pdf هنا",
            "كام فولدر هنا",
            "كام فيديو هنا",
            "كام صوت هنا",
            "في كام دي اي اف الشيفرة",
            "في كام دي اي هنا",
            "إيه الجديد هنا؟",
            "الملف اللي عدّلته امبارح اسمه ايه",
            "ليه الملف مش بيفتح",
            "ازاي ألاقي الفيديوهات الكبيرة",
            "مين عدّل الملف",
            "امتى اتعدل",
            "هل فيه صور هنا",
            "how many images are here",
            "how many pdf files",
            "where is the report",
            "delete the old pictures",
            "count the videos",
        ];
        let shapes = [
            "فيه ",
            "حسبتهم: ",
            "لقيت ",
            "بالقيود دي: ",
            "اللي بالقيود دي ",
            "مفيش ",
            "مافيش ",
            "مش لاقي ",
            "في ",
            "مفيش ",
            "الفولدر ده فاضي.",
            "بس فيه ",
            "There are ",
            "There is ",
            "This folder is empty.",
            "It holds ",
        ];
        let mut answered = 0;
        for text in corpus {
            for lang in [crate::settings::Lang::Ar, crate::settings::Lang::En] {
                let Some(said) = count_answer(text, &[], &tally, lang) else {
                    continue;
                };
                answered += 1;
                assert!(
                    !said.contains(text) && !text.contains(said.as_str()),
                    "the answer echoes the question: {text} -> {said}"
                );
                assert!(
                    shapes.iter().any(|shape| said.starts_with(shape))
                        || said.chars().next().is_some_and(|ch| ch.is_ascii_digit())
                        || said.ends_with("في الفولدر ده."),
                    "not one of the known shapes: {said}"
                );
                assert!(
                    !said.contains("؟"),
                    "a question came back as an answer: {said}"
                );
            }
        }
        println!(
            "answered {answered} of {} sentence-language pairs",
            corpus.len() * 2
        );
    }

    #[test]
    fn a_question_about_the_name_is_answered_from_the_listing() {
        // His folder: one png and one mp4. "اي الفيديو ال هنا" is about the name, not the count.
        let mut tally = crate::prompt::Tally {
            seen: true,
            ..crate::prompt::Tally::default()
        };
        let listed = |name: &str, ext: &str| crate::host::Listed {
            name: name.to_owned(),
            ext: ext.to_owned(),
            ..crate::host::Listed::default()
        };
        let entries = vec![
            listed("ar logo[00_00_04][20230326-231611].png", "png"),
            listed("ar logo.mp4", "mp4"),
        ];
        tally.add(false, "png");
        tally.add(false, "mp4");
        assert_eq!(
            name_answer(
                "اي الفيديو ال هنا",
                &entries,
                &tally,
                crate::settings::Lang::Ar
            )
            .expect("a name, not a model call"),
            "فيديو واحد اللي هنا اسمه ar logo.mp4."
        );
        assert_eq!(
            name_answer(
                "what is the video called",
                &entries,
                &tally,
                crate::settings::Lang::En
            )
            .expect("a name"),
            "The video here is ar logo.mp4."
        );
    }

    #[test]
    fn the_plurals_people_actually_type_are_understood() {
        let mut tally = crate::prompt::Tally {
            seen: true,
            ..crate::prompt::Tally::default()
        };
        for _ in 0..3 {
            tally.add(false, "png");
        }
        for _ in 0..2 {
            tally.add(false, "mp4");
        }
        let said = count_answer(
            "كام عدد الصورات هنا",
            &[],
            &tally,
            crate::settings::Lang::Ar,
        )
        .expect("a count");
        assert!(said.contains('3'), "the count is missing: {said}");
        let said = count_answer("في كام فيديو هنا", &[], &tally, crate::settings::Lang::Ar)
            .expect("a count");
        assert!(said.contains("فيديوين"), "the dual is missing: {said}");
        let said = count_answer("كام الملفات هنا", &[], &tally, crate::settings::Lang::Ar)
            .expect("a count");
        assert!(said.contains("5 ملفات"), "the count is missing: {said}");
    }

    #[test]
    fn a_bound_is_part_of_the_answer_or_there_is_no_answer() {
        let mut tally = crate::prompt::Tally {
            seen: true,
            ..crate::prompt::Tally::default()
        };
        let listed = |name: &str, size: u64| crate::host::Listed {
            name: name.to_owned(),
            size,
            ext: "jpg".to_owned(),
            changed: "2026-12-20".to_owned(),
            ..crate::host::Listed::default()
        };
        let entries = vec![
            listed("big.jpg", 3 * 1024 * 1024),
            listed("small.jpg", 1024 * 1024),
            listed("huge.jpg", 5 * 1024 * 1024),
        ];
        for _ in 0..3 {
            tally.add(false, "jpg");
        }
        // A count that ignores the bound is a wrong answer: this one counts only what fits.
        let said = count_answer(
            "كام صورة فوق 2 ميجا هنا",
            &entries,
            &tally,
            crate::settings::Lang::Ar,
        )
        .expect("a narrowed count");
        assert!(
            said.contains("صورتين"),
            "the narrowed count is missing: {said}"
        );
        let said = count_answer(
            "كام صورة أقل من 2 ميجا هنا",
            &entries,
            &tally,
            crate::settings::Lang::Ar,
        )
        .expect("a narrowed count");
        assert!(
            said.contains("صورة واحدة") || said.contains("صوره واحده"),
            "the narrowed count is missing: {said}"
        );
        // The size itself, when that is what was asked.
        assert!(
            count_answer(
                "كام صورة هنا وحجمهم قد ايه",
                &entries,
                &tally,
                crate::settings::Lang::Ar
            )
            .expect("a size")
            .contains("9.0 ميجا"),
        );
        // A bound this layer cannot work out is no answer at all, not a count of everything.
        assert!(
            count_answer(
                "كام صورة قبل 2024 هنا",
                &entries,
                &tally,
                crate::settings::Lang::Ar
            )
            .is_none()
        );
    }

    #[test]
    fn a_typo_or_a_split_word_is_still_understood() {
        let mut tally = crate::prompt::Tally {
            seen: true,
            ..crate::prompt::Tally::default()
        };
        for _ in 0..3 {
            tally.add(false, "jpg");
        }
        for text in ["كام صوررة هنا", "في كا م صورة هنا", "كام صورات هنا"]
        {
            assert!(
                count_answer(text, &[], &tally, crate::settings::Lang::Ar).is_some(),
                "a typo lost the question: {text}"
            );
        }
    }

    #[test]
    fn a_where_question_names_the_first_few() {
        let mut tally = crate::prompt::Tally {
            seen: true,
            ..crate::prompt::Tally::default()
        };
        let listed = |name: &str| crate::host::Listed {
            name: name.to_owned(),
            ext: "png".to_owned(),
            ..crate::host::Listed::default()
        };
        let entries = vec![
            listed("a.png"),
            listed("b.png"),
            listed("c.png"),
            listed("d.png"),
        ];
        for _ in 0..4 {
            tally.add(false, "png");
        }
        let said = where_answer("فين الصور", &entries, &tally, crate::settings::Lang::Ar)
            .expect("a where answer");
        assert!(
            said.contains("a.png") && said.contains("b.png") && said.contains("c.png"),
            "the names are missing: {said}"
        );
        assert!(!said.contains("d.png"), "a fourth name got in: {said}");
    }

    #[test]
    fn a_change_is_never_answered_as_a_count() {
        let mut tally = seen();
        tally.add(false, "jpg");
        assert!(
            count_answer(
                "اعمل فولدر اسمه صور",
                &[],
                &tally,
                crate::settings::Lang::Ar
            )
            .is_none()
        );
        assert!(
            count_answer("امسح الصور القديمة", &[], &tally, crate::settings::Lang::Ar).is_none()
        );
        assert!(count_answer("إيه الجديد هنا؟", &[], &tally, crate::settings::Lang::Ar).is_none());
    }

    #[test]
    fn the_shelf_never_deletes() {
        let trash = plan(ActionKind::MoveToTrash);
        assert!(!allowed("حط الصورة في الشيلف", &trash));
        assert!(!allowed("حطها في الرف", &trash));
        assert!(!allowed("put it on the shelf", &trash));
        assert!(allowed("امسح الصورة", &trash));
        assert!(allowed("حطها في السلة", &trash));
        // A move is not a deletion, and nothing about it is refused.
        assert!(allowed("حط الصورة في الشيلف", &plan(ActionKind::MoveFile)));
    }
}
