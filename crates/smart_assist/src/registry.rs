// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The commands "بسيط" carries out, as a table: one row per command, the words people say it in,
//! and what it does. Adding a command is adding a row — nothing here is a chain of `if`s, so a
//! later batch grows the list without touching the reader that walks it.
//!
//! A row fires only when the sentence says its word as a word: `نطبع` is `ن` + `طبع` and matches
//! `طبع`, while `مفتاح` never matches `فتح`. That is what keeps the reader from answering a
//! sentence it only half recognised — a wrong change is worse than a question.

use std::path::{Path, PathBuf};

use crate::host::Host;
use crate::plan::{Action, ActionKind, Plan, PlanItem};

/// What a command does. The sentence supplies the arguments; the row says which of them it reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    /// Open a place: one of the usual folders, a drive, or a folder by name.
    Open,
    /// Open the folder above this one.
    Up,
    /// Atheer's own back.
    Back,
    /// The user's folder.
    Home,
    /// Copy the files the sentence names into the folder it names.
    Copy,
    /// Move them there.
    Move,
    /// Move the files the sentence names to the recycle bin.
    Trash,
    /// A folder, named in the sentence.
    NewFolder,
    /// Rename the files it names.
    Rename,
    /// Rename them in a numbered series.
    RenameNumbered,
    /// Put them on the shelf.
    ShelfAdd,
    /// Take them off the shelf.
    ShelfOff,
    /// Empty the shelf.
    ShelfClear,
    /// One of the system's own verbs: print, share, compress, extract, open with.
    Shell(&'static str),
    /// One of Atheer's own commands, by the id `commands.rs` gives it.
    Atheer(&'static str),
}

/// One command: the words that name it, and what it does.
pub struct Row {
    /// What people say it. Any of these words in the sentence names the command.
    pub words: &'static [&'static str],
    pub does: Does,
}

const fn row(words: &'static [&'static str], does: Does) -> Row {
    Row { words, does }
}

/// The commands, in the order they are tried: the narrower a word is, the earlier it stands, so
/// "ابحث في الجهاز" is read before "ابحث" and "شيل من الرف" before "شيل".
pub static ROWS: &[Row] = &[
    // ---- the shelf: three commands on one tray, and never a folder ----
    row(
        &[
            "شيل من الرف",
            "شيلهم من الرف",
            "طلع من الرف",
            "take off the shelf",
            "remove from the shelf",
        ],
        Does::ShelfOff,
    ),
    row(
        &[
            "فضي الرف",
            "فضّي الرف",
            "امسح الرف",
            "empty the shelf",
            "clear the shelf",
        ],
        Does::ShelfClear,
    ),
    row(
        &["الرف", "الشيلف", "الشيلت", "shelf", "stage"],
        Does::ShelfAdd,
    ),
    // ---- the hidden-mode show ----
    // Behind `prank`: the app registers `prank_start` and `prank_stop` only when the other patch's
    // `prank::start()` and `prank::stop()` are in the tree, and a row that runs a command nobody
    // registered is a sentence carried out by doing nothing.
    //
    // The closing rows come first: "اقفل الوضع" holds "افتح" nowhere, but the opening rows hold
    // "الوضع" and a sentence said "اقفل" must never open the show.
    #[cfg(feature = "prank")]
    row(
        &[
            "اقفل الوضع",
            "قفل الوضع",
            "اقفل العرض",
            "قفل العرض",
            "اقفل وضع",
            "قفل وضع",
            "اقفل الشاشه",
            "شيل الوضع",
            "prank off",
            "stop prank",
        ],
        Does::Atheer("prank_stop"),
    ),
    #[cfg(feature = "prank")]
    row(
        &[
            "افتح الوضع",
            "فعّل الوضع",
            "فعل الوضع",
            "شغّل الوضع",
            "شغل الوضع",
            "شغل وضع",
            "فعل وضع",
            "افتح وضع",
            "الوضع الخفي",
            "الوضع السري",
            "وضع الهكر",
            "افتح العرض",
            "شغل العرض",
            "prank",
            "prank on",
        ],
        Does::Atheer("prank_start"),
    ),
    // ---- the system's own verbs ----
    row(
        &["فك الضغط", "فك ضغط", "استخرج", "extract", "unzip"],
        Does::Shell("extract"),
    ),
    row(
        &["افتح ببرنامج", "افتح بواسطة", "open with"],
        Does::Shell("openas"),
    ),
    row(&["اطبع", "طباعة", "print"], Does::Shell("print")),
    row(&["شارك", "مشاركة", "share"], Does::Shell("share")),
    row(
        &["اضغط", "ضغط", "compress", "zip it"],
        Does::Shell("compress"),
    ),
    // ---- Atheer's own commands ----
    row(
        &["ابحث في الجهاز", "بحث في الجهاز", "search computer"],
        Does::Atheer("focus_computer_search"),
    ),
    row(&["ابحث", "بحث", "search"], Does::Atheer("focus_search")),
    row(
        &[
            "اعرض المخفي",
            "المخفية",
            "المخفيه",
            "المخفي",
            "hidden files",
            "show hidden",
        ],
        Does::Atheer("toggle_hidden"),
    ),
    row(
        &["معاينة", "معاينه", "شوف الملف", "preview"],
        Does::Atheer("toggle_preview_details"),
    ),
    row(
        &["معلومات عن", "خصائص", "properties"],
        Does::Atheer("properties"),
    ),
    row(
        &["حدّث العرض", "حدث العرض", "تحديث العرض", "refresh"],
        Does::Atheer("refresh"),
    ),
    row(
        &["افتح الاعدادات", "الإعدادات", "open settings"],
        Does::Atheer("open_settings"),
    ),
    row(
        &["رتب بالاسم", "ترتيب بالاسم", "sort by name"],
        Does::Atheer("view_list"),
    ),
    row(
        &["رتب بالحجم", "ترتيب بالحجم", "sort by size"],
        Does::Atheer("view_details"),
    ),
    row(
        &["اعرض التفاصيل", "عرض التفاصيل", "view details"],
        Does::Atheer("view_details"),
    ),
    row(
        &["اعرض الايقونات", "الايقونات", "icons"],
        Does::Atheer("view_icons"),
    ),
    row(
        &["اعرض الصور", "عرض الصور", "photos"],
        Does::Atheer("view_photos"),
    ),
    row(
        &["حدد الكل", "اختار الكل", "select all"],
        Does::Atheer("select_all"),
    ),
    row(
        &["اعكس التحديد", "invert selection"],
        Does::Atheer("invert_selection"),
    ),
    row(
        &["قارن الفولدرات", "مقارنة الفولدرات", "compare folders"],
        Does::Atheer("compare_folders"),
    ),
    row(
        &["افتح طرفية", "الطرفية", "terminal"],
        Does::Atheer("open_terminal"),
    ),
    row(&["تاب جديد", "new tab"], Does::Atheer("new_tab")),
    // ---- where the pane is ----
    row(&["ارجع", "رجّع", "رجوع", "back"], Does::Back),
    row(&["فوق", "اطلع", "up one", "parent folder"], Does::Up),
    row(&["الرئيسية", "الرئيسيه", "home"], Does::Home),
    // ---- opening a place ----
    row(
        &[
            "افتح",
            "افتحلي",
            "روح",
            "خدني",
            "وديني",
            "وريني",
            "open",
            "go to",
            "take me",
            "show me",
        ],
        Does::Open,
    ),
    // ---- changes to files ----
    row(
        &[
            "اعمل فولدر",
            "انشئ فولدر",
            "إنشئ فولدر",
            "فولدر جديد",
            "مجلد جديد",
            "new folder",
        ],
        Does::NewFolder,
    ),
    row(&["امسح", "احذف", "delete", "remove from disk"], Does::Trash),
    row(&["سمّي", "سمي", "غير اسم", "rename"], Does::Rename),
    row(&["رقّم", "رقم", "number", "sequence"], Does::RenameNumbered),
    row(&["انقل", "move"], Does::Move),
    row(&["انسخ", "كوبي", "copy"], Does::Copy),
];

/// The words a sentence uses that say nothing about which command it is: they are skipped when the
/// reader looks for the name a sentence gives something.
const NOISE: [&str; 30] = [
    "لي",
    "لو",
    "من",
    "في",
    "على",
    "عن",
    "الى",
    "إلى",
    "علي",
    "يا",
    "بس",
    "كل",
    "بعد",
    "قبل",
    "دلوقتي",
    "دلوقت",
    "please",
    "the",
    "to",
    "in",
    "on",
    "of",
    "all",
    "me",
    "for",
    "and",
    "with",
    "اللي",
    "هنا",
    "بتاع",
];

/// The sentence as the reader compares it: lower case, and the letters people spell the same way
/// folded together (ة/ه، أإآ/ا، ى/ي، and the diacritics dropped).
pub fn normalise(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            'أ' | 'إ' | 'آ' | 'ٱ' => out.push('ا'),
            'ة' => out.push('ه'),
            'ى' => out.push('ي'),
            'ؤ' => out.push('و'),
            'ئ' => out.push('ي'),
            '\u{064B}'..='\u{065F}' | '\u{0670}' | '\u{0640}' => {}
            other => out.extend(other.to_lowercase()),
        }
    }
    out
}

/// Whether `said` says `word` as a word: the token is the word, or the word with one of the
/// letters Arabic glues in front of it (`و`, `ف`, `ب`, `ل`, `ك`, and `ال` with them). A word inside
/// a longer word is not a match: `مفتاح` is not `فتح`, and `ارشيف` is not `الشيف`. A word of two
/// words ("اعمل فولدر") has to stand whole, with a boundary on each side.
fn says(said: &str, word: &str) -> bool {
    let word = normalise(word);
    if word.contains(' ') {
        let padded = format!(
            " {} ",
            said.split_whitespace().collect::<Vec<_>>().join(" ")
        );
        return ["", "و", "ال", "وال"]
            .iter()
            .any(|prefix| padded.contains(&format!(" {prefix}{word} ")));
    }
    // The letters Arabic glues to the front: the conjunction and prepositions, and the present
    // tense's own letter, because "تمسح" is how an order is often written.
    const PREFIXES: [&str; 13] = [
        "", "و", "ف", "ب", "ل", "ك", "ال", "وال", "بال", "كال", "ت", "ن", "ي",
    ];
    let wanted = word.chars().count();
    said.split(|ch: char| !ch.is_alphanumeric() && ch != '_')
        .filter(|token| !token.is_empty())
        .any(|token| {
            let held = token.chars().count();
            PREFIXES.iter().any(|prefix| {
                held == wanted + prefix.chars().count()
                    && token.starts_with(prefix)
                    && token.ends_with(&word)
            })
        })
}

/// The command a sentence names, if any: the first row whose word the sentence says **as its
/// verb**. An Arabic order puts the verb first, and the words after it are what it works on, so a
/// command word in the first few tokens is the order and the same word later is a thing being
/// talked about: "امسح ملف الإعدادات" deletes, "بسرعة دليت ملف الإعدادات" is not about settings.
pub fn named(said: &str) -> Option<&'static Row> {
    // The politeness in front of an order says nothing about which order it is.
    const LEAD: [&str; 12] = [
        "لو سمحت",
        "من فضلك",
        "ممكن",
        "ياريت",
        "بسرعة",
        "على السريع",
        "ع السريع",
        "please",
        "can you",
        "could you",
        "دلوقتي",
        "بليز",
    ];
    let mut rest = said.trim();
    loop {
        let before = rest.len();
        for lead in LEAD {
            if let Some(tail) = rest.strip_prefix(lead) {
                rest = tail.trim_start();
            }
        }
        if rest.len() == before {
            break;
        }
    }
    let head: String = rest
        .split_whitespace()
        .take(2)
        .collect::<Vec<_>>()
        .join(" ");
    ROWS.iter()
        .find(|row| row.words.iter().any(|word| says(&head, word)))
}

/// The plan a sentence asks for, or `None` when the table has no row for it: a sentence the reader
/// does not know is the assistant's to answer, never a plan made up out of the user's words.
pub fn read(text: &str, folder: &Path, host: &dyn Host) -> Option<Plan> {
    let mut plan = read_row(text, folder, host)?;
    // The folder the sentence was read in, and what the shelf holds: the card's second step reads
    // both, and a row on its own knows neither.
    plan.folder = Some(folder.to_path_buf());
    plan.shelf_count = Some(host.shelf_count());
    Some(plan)
}

/// The rows themselves, before the plan is told where it was read.
fn read_row(text: &str, folder: &Path, _host: &dyn Host) -> Option<Plan> {
    let said = normalise(text);
    // "ومتحذفوش" is the opposite of an order: a sentence that says not to is never carried out,
    // and a sentence that points at another drive is not about this folder.
    if negated(&said) || elsewhere(&said) {
        return None;
    }
    // The shelf is a tray, not a folder: a sentence about it is read by `shelf_read` and by no row
    // of this table, so "امسح كل اللي على الرف" empties the shelf and never deletes the files of
    // the folder on screen. Its scope is the shelf itself (Ahmed, 30 Dec 2026).
    if says_shelf(&said) {
        return None;
    }
    // Fail-closed: a word that narrows the target and that no row here binds (the old ones, the
    // duplicates, the temporary ones) means no plan at all, not a plan over everything.
    if unbound(&said).is_some() {
        return None;
    }
    let row = named(&said)?;
    // A carve-out belongs to the rows that pick a target out of the folder. A sentence that carves
    // something out of a command with no target is not a sentence this table reads.
    if says_exception(&said)
        && !matches!(
            row.does,
            Does::Trash | Does::Rename | Does::RenameNumbered | Does::ShelfAdd | Does::ShelfOff
        )
    {
        return None;
    }
    match row.does {
        Does::Back => Some(one(
            "رجوع",
            ActionKind::GoBack,
            folder.to_path_buf(),
            None,
            None,
        )),
        Does::Up => {
            // "فوق" on its own means the folder above; anywhere else it is "above" something.
            let plain = said.split_whitespace().count() <= 2;
            if !plain && !says(&said, "فولدر") && !says(&said, "مجلد") && !says(&said, "folder")
            {
                return None;
            }
            let parent = folder.parent()?.to_path_buf();
            Some(one("فوق", ActionKind::OpenFolder, parent, None, None))
        }
        Does::Home => {
            let home = home()?;
            Some(one("الرئيسية", ActionKind::OpenFolder, home, None, None))
        }
        Does::Open => {
            let path = place_named(&said, folder)?;
            Some(one("فتح فولدر", ActionKind::OpenFolder, path, None, None))
        }
        Does::NewFolder => {
            let name = folder_named(text)?;
            Some(one(
                "فولدر جديد",
                ActionKind::CreateFolder,
                folder.join(name),
                None,
                None,
            ))
        }
        Does::Trash => {
            let items: Vec<PlanItem> = targets(folder, &said)?
                .into_iter()
                .map(|path| item(ActionKind::MoveToTrash, path, None, None))
                .collect();
            // Nothing to delete is not a plan: an empty card is a confident answer to a sentence
            // that named nothing this folder holds.
            (!items.is_empty()).then(|| plan("نقل لسلة المحذوفات", items))
        }
        Does::ShelfAdd => {
            let items: Vec<PlanItem> = targets(folder, &said)?
                .into_iter()
                .map(|path| item(ActionKind::AddToShelf, path, None, None))
                .collect();
            (!items.is_empty()).then(|| plan("إضافة للرف", items))
        }
        Does::ShelfOff => {
            let items: Vec<PlanItem> = targets(folder, &said)?
                .into_iter()
                .map(|path| item(ActionKind::RemoveFromShelf, path, None, None))
                .collect();
            (!items.is_empty()).then(|| plan("شيل من الرف", items))
        }
        Does::ShelfClear => Some(one(
            "فضّي الرف",
            ActionKind::ClearShelf,
            folder.to_path_buf(),
            None,
            None,
        )),
        Does::Copy => {
            let (source, files) = copy_of(&said, folder)?;
            let items = files
                .into_iter()
                .map(|path| item(ActionKind::CopyFile, path, Some(source.clone()), None))
                .collect();
            Some(plan("نسخ", items))
        }
        Does::Move => {
            let (source, files) = copy_of(&said, folder)?;
            let items = files
                .into_iter()
                .map(|path| item(ActionKind::MoveFile, path, Some(source.clone()), None))
                .collect();
            Some(plan("نقل", items))
        }
        Does::Rename => {
            let name = rename_to(text)?;
            let items: Vec<PlanItem> = targets(folder, &said)?
                .into_iter()
                .map(|path| item(ActionKind::RenameFile, path, None, Some(name.clone())))
                .collect();
            (!items.is_empty()).then(|| plan("تسمية", items))
        }
        Does::RenameNumbered => {
            // "رقم" is a question as often as it is an order: "رقم الملفات في الفولدر ده" asks how
            // many, "رقّم الملفات" says number them, and folding the diacritics makes the two the
            // same word. Neither is carried out on its own — the question is answered with a
            // count, the order asks which files and which numbering first (`asks_numbering`). A
            // scheme and a target in the sentence are what make a rename of every file a plan,
            // and the plan asks before it runs (`Plan::confirmation`, batch rename).
            if !names_a_scheme(&said) || (named_things(&said).is_empty() && !names_a_kind(&said)) {
                return None;
            }
            let mut files = files_of(folder, &said)?;
            if files.len() < 2 {
                return None;
            }
            files.sort();
            let stem = rename_stem(text);
            let items = files
                .into_iter()
                .enumerate()
                .map(|(at, path)| {
                    let ext = path
                        .extension()
                        .map_or_else(String::new, |ext| format!(".{}", ext.to_string_lossy()));
                    let name = format!("{stem} {:03}{ext}", at + 1);
                    item(ActionKind::RenameFile, path, None, Some(name))
                })
                .collect();
            Some(plan("إعادة تسمية بالتسلسل", items))
        }
        Does::Shell(verb) => {
            let target = files_of(folder, &said)
                .and_then(|files| files.into_iter().next())
                .unwrap_or_else(|| folder.to_path_buf());
            Some(one(
                "أمر النظام",
                ActionKind::ShellVerb,
                target,
                None,
                Some(verb.to_owned()),
            ))
        }
        Does::Atheer(id) => Some(one(
            "أمر البرنامج",
            ActionKind::RunCommand,
            folder.to_path_buf(),
            None,
            Some(id.to_owned()),
        )),
    }
}

/// A plan of one row.
fn one(
    summary: &str,
    kind: ActionKind,
    path: PathBuf,
    to: Option<PathBuf>,
    name: Option<String>,
) -> Plan {
    plan(summary, vec![item(kind, path, to, name)])
}

fn plan(summary: &str, items: Vec<PlanItem>) -> Plan {
    Plan {
        summary: summary.to_owned(),
        items,
        ..Plan::default()
    }
}

fn item(kind: ActionKind, path: PathBuf, to: Option<PathBuf>, name: Option<String>) -> PlanItem {
    PlanItem {
        action: Action {
            kind,
            path,
            to,
            name,
        },
        selected: true,
        clash: None,
        refused: None,
    }
}

/// The user's folder.
fn home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

/// The places everybody has, and the drives: the folder a sentence sends the pane to.
pub fn place_named(said: &str, folder: &Path) -> Option<PathBuf> {
    const PLACES: [(&[&str], &str); 6] = [
        (
            &["التنزيلات", "تنزيلات", "downloads", "download"],
            "Downloads",
        ),
        (&["سطح المكتب", "desktop"], "Desktop"),
        (&["المستندات", "مستندات", "documents"], "Documents"),
        (&["الصور", "صور", "pictures"], "Pictures"),
        (&["الفيديوهات", "فيديوهات", "videos"], "Videos"),
        (&["الموسيقى", "موسيقى", "music"], "Music"),
    ];
    for (words, real) in PLACES {
        if words.iter().any(|word| says(said, word)) {
            let path = home()?.join(real);
            return path.is_dir().then_some(path);
        }
    }
    // A drive: "روح على D" or "افتح C".
    for token in said.split(|ch: char| !ch.is_alphanumeric()) {
        let mut chars = token.chars();
        if let (Some(letter), None) = (chars.next(), chars.next())
            && letter.is_ascii_alphabetic()
        {
            let drive = PathBuf::from(format!("{}:\\", letter.to_ascii_uppercase()));
            if drive.is_dir() {
                return Some(drive);
            }
        }
    }
    // A folder inside this one, named as it is on the disk.
    for token in said.split_whitespace() {
        if NOISE.contains(&token) || token.chars().count() < 2 {
            continue;
        }
        for candidate in [folder.join(token), folder.join(format!("ال{token}"))] {
            if candidate.is_dir() {
                return Some(candidate);
            }
        }
    }
    None
}

/// The folder a copy or a move starts from: the one the sentence names, when it names one that is
/// not the folder on screen. `None` when the sentence names no other folder — copying inside one
/// folder is not a copy.
fn copy_of(said: &str, folder: &Path) -> Option<(PathBuf, Vec<PathBuf>)> {
    let source = place_named(said, folder)?;
    if source == folder {
        return None;
    }
    let files = files_of(&source, said)?;
    if files.is_empty() {
        return None;
    }
    Some((source, files))
}

/// Whether the sentence says not to do it: "ومتحذفوش", "من غير ما تمسح", "متشيلش". A negated
/// sentence is the opposite of an order, and the reader has nothing to do with it.
fn negated(said: &str) -> bool {
    const NO: [&str; 17] = [
        "متحذفش",
        "متحذفوش",
        "متمسحش",
        "متمسحوش",
        "متشيلش",
        "متشيلوش",
        "متنقلش",
        "متغيرش",
        "من غير ما",
        "بدون ما",
        "مش عايز",
        "مش من",
        "مش على",
        "بلاش",
        "don't",
        "do not",
        "without",
    ];
    NO.iter().any(|word| says(said, word))
}

/// Whether the sentence sends the change somewhere this reader cannot see: another drive, or a
/// folder that is not the one on screen. Acting on this folder for a sentence about another one is
/// the wrong change, confidently made.
fn elsewhere(said: &str) -> bool {
    for token in said.split(|ch: char| !ch.is_alphanumeric() && ch != ':' && ch != '\\') {
        let token = token.trim_end_matches(':');
        let mut chars = token.chars();
        if let (Some(letter), None) = (chars.next(), chars.next())
            && letter.is_ascii_alphabetic()
        {
            return true;
        }
    }
    false
}

/// What a change may touch: the files of the kind the sentence names, or all of them when it says
/// "كل", or the ones it names and that are here. A sentence that names something this folder does
/// not hold gets no plan at all — deleting every file because the user said "delete the report" is
/// the worst answer the reader could give.
fn targets(folder: &Path, said: &str) -> Option<Vec<PathBuf>> {
    // A change in another folder, on another disk or under a size or date condition is not this
    // reader's: it changes the folder on screen and nothing else, so it says nothing rather than
    // change the wrong files.
    const ELSEWHERE: [&str; 12] = [
        "فولدر",
        "مجلد",
        "هارد",
        "بارتيشن",
        "درايف",
        "بارتشن",
        "partition",
        "drive",
        "folder",
        "أكبر من",
        "اكبر من",
        "أقدم من",
    ];
    if ELSEWHERE.iter().any(|word| says(said, word)) {
        return None;
    }
    // "في التنزيلات" is a change in another folder; "امسح الصور" is a change here, of the pictures.
    const IN: [&str; 6] = ["في", "جوه", "داخل", "على", "in", "inside"];
    let tokens: Vec<&str> = said.split_whitespace().collect();
    for (at, token) in tokens.iter().enumerate() {
        if IN.contains(token)
            && let Some(next) = tokens.get(at + 1)
            && let Some(place) = place_named(next, folder)
            && place != folder
        {
            return None;
        }
    }
    let files = files_of(folder, said)?;
    if files.is_empty() {
        return None;
    }
    // "ما عدا التقرير" carves a name out of what the sentence names. Dropping the word deletes the
    // report; reading it as the target deletes only the report. Both are the wrong change, so the
    // carve-out is subtracted from the rows here, and a carve-out this folder cannot answer is no
    // plan at all — the card asks instead of guessing.
    let (body, kept_out) = match split_exception(said) {
        None => (said.to_owned(), Vec::new()),
        Some((body, names)) if !names.is_empty() => (body, names),
        Some(_) => return None,
    };
    let said = body.as_str();
    let kind = kind_exts(said);
    let names = named_things(said);
    let chosen: Vec<PathBuf> = if !names.is_empty() {
        files
            .into_iter()
            .filter(|path| {
                let own = path
                    .file_name()
                    .map_or_else(String::new, |name| normalise(&name.to_string_lossy()));
                names.iter().any(|name| own.contains(name))
            })
            .collect()
    } else if kind.is_some() && !names_files_only(said) {
        // The kind the sentence named, "كل" over it or not: a kind is a target.
        files
    } else {
        // A sentence that names nothing narrower than "files" is not a target the reader may pick:
        // "امسح كل ملفات السيستم القديمة" would take every document in the folder with it, and a
        // plan over them is one the person has to read their way out of. No plan: the card asks
        // which files instead (`asks_which_files`).
        return None;
    };
    let chosen: Vec<PathBuf> = if kept_out.is_empty() {
        chosen
    } else {
        let kept: Vec<PathBuf> = chosen
            .into_iter()
            .filter(|path| {
                let own = path
                    .file_name()
                    .map_or_else(String::new, |name| normalise(&name.to_string_lossy()));
                !kept_out.iter().any(|name| own.contains(name))
            })
            .collect();
        // Nothing left once the carve-out is taken out is not "change nothing": it is a sentence
        // this reader did not understand well enough to change anything.
        if kept.is_empty() {
            return None;
        }
        kept
    };
    (!chosen.is_empty()).then_some(chosen)
}

/// The names a sentence spells out: a word with a dot in it (`backup.zip`), or what stands between
/// quotes. Folded the way the folder's own names are, so `Backup.ZIP` finds `backup.zip`.
fn named_things(said: &str) -> Vec<String> {
    let mut out = Vec::new();
    for token in said.split_whitespace() {
        let clean = token.trim_matches(|ch: char| {
            ch == '"' || ch == '\u{201c}' || ch == '\u{201d}' || ch == '\''
        });
        if clean.contains('.') && clean.chars().any(|ch| ch.is_ascii_alphabetic()) {
            out.push(clean.trim_matches('.').to_owned());
        }
    }
    out
}

/// The files in `folder` the sentence is talking about: the kind it named, or all of them. A folder
/// is not a file and is left out; nothing here is guessed.
fn files_of(folder: &Path, said: &str) -> Option<Vec<PathBuf>> {
    let entries = std::fs::read_dir(folder).ok()?;
    let wanted = kind_exts(said);
    let mut files: Vec<PathBuf> = entries
        .filter_map(std::result::Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .filter(|path| match &wanted {
            None => true,
            Some(exts) => path
                .extension()
                .is_some_and(|ext| exts.contains(&ext.to_string_lossy().to_lowercase())),
        })
        .collect();
    files.sort();
    Some(files)
}

/// The extensions the sentence names, or `None` when it names no kind and means them all.
fn kind_exts(said: &str) -> Option<Vec<String>> {
    // An extension said by name is the kind: "امسح الـ PDF" is about the PDFs in the folder. Read
    // first, so "فيديوهات mp4" narrows to the mp4s rather than taking every video.
    if let Some(ext) = named_extension(said) {
        return Some(vec![ext.to_owned()]);
    }
    const TABLE: [(&[&str], &[&str]); 5] = [
        (
            &["صور", "صورة", "صوره", "images", "photos"],
            &["jpg", "jpeg", "png", "gif", "webp", "bmp", "heic"],
        ),
        (
            &["فيديو", "فيديوهات", "videos"],
            &["mp4", "mkv", "mov", "avi", "webm"],
        ),
        (
            &["صوت", "اغاني", "mp3", "audio"],
            &["mp3", "wav", "m4a", "flac", "ogg"],
        ),
        (
            &["مستندات", "ملفات", "files", "documents"],
            &[
                "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "csv", "md",
            ],
        ),
        (
            &["ضغط", "ارشيف", "archives"],
            &["zip", "rar", "7z", "tar", "gz"],
        ),
    ];
    for (words, exts) in TABLE {
        if words.iter().any(|word| says(said, word)) {
            return Some(exts.iter().map(|ext| (*ext).to_owned()).collect());
        }
    }
    None
}

/// The extension a sentence says by name: "pdf", "docx", "png". `None` when it names none. Every
/// extension the kinds above carry, and the ones people say on their own.
fn named_extension(said: &str) -> Option<&'static str> {
    const EXTENSIONS: [&str; 32] = [
        "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "csv", "md", "jpg", "jpeg",
        "png", "gif", "webp", "bmp", "heic", "mp4", "mkv", "mov", "avi", "webm", "mp3", "wav",
        "m4a", "flac", "ogg", "zip", "rar", "7z", "tar", "gz",
    ];
    EXTENSIONS.into_iter().find(|ext| says(said, ext))
}

/// Whether the sentence names a kind in so many words: "الصور", "المستندات", "الفيديوهات", "الـ PDF".
/// "ملفات" is not one of them: it is the word for every file in the folder, so a target it names is
/// the reader picking for the person.
fn names_a_kind(said: &str) -> bool {
    const KINDS: [&[&str]; 5] = [
        &["صور", "صوره", "images", "photos"],
        &["فيديو", "فيديوهات", "videos"],
        &["صوت", "اغاني", "audio"],
        &["مستندات", "documents"],
        &["ضغط", "ارشيف", "archives"],
    ];
    KINDS
        .iter()
        .any(|words| words.iter().any(|word| says(said, word)))
        || named_extension(said).is_some()
}

/// The sentence asks for "files" and names nothing narrower: no name, no kind, no extension.
fn names_files_only(said: &str) -> bool {
    const FILES: [&str; 4] = ["ملفات", "ملف", "files", "file"];
    named_things(said).is_empty()
        && !names_a_kind(said)
        && FILES.iter().any(|word| says(said, word))
}

/// Whether the card should ask which files instead of showing a plan: the sentence asks for files
/// and names none. `read` makes no plan of it, and this says why, so the card asks the question the
/// sentence left open rather than "I don't understand this sentence".
pub fn asks_which_files(text: &str) -> bool {
    let said = normalise(text);
    if negated(&said) || elsewhere(&said) {
        return false;
    }
    let Some(row) = named(&said) else {
        return false;
    };
    // Only the rows that take their target out of the folder: a sentence about opening a place is
    // not the one this question is for.
    matches!(
        row.does,
        Does::Trash | Does::ShelfAdd | Does::ShelfOff | Does::Rename
    ) && names_files_only(&said)
}

/// The name a sentence gives a new folder: the word after "اسمه"/"باسم", or the words that are
/// left once the verb and the noise are gone. `None` when it names nothing.
fn folder_named(text: &str) -> Option<String> {
    let said = normalise(text);
    let tokens: Vec<&str> = said.split_whitespace().collect();
    for (at, token) in tokens.iter().enumerate() {
        if ["اسمه", "اسمها", "باسم", "اسم", "named", "called"].contains(token)
            && let Some(name) = tokens.get(at + 1)
        {
            return Some((*name).to_owned());
        }
    }
    None
}

/// The name a rename gives: the word after "الى"/"لـ", or the last word of the sentence.
fn rename_to(text: &str) -> Option<String> {
    let said = normalise(text);
    let tokens: Vec<&str> = said.split_whitespace().collect();
    for (at, token) in tokens.iter().enumerate() {
        if ["الى", "إلى", "ل", "to", "as"].contains(token)
            && let Some(name) = tokens.get(at + 1)
        {
            return Some((*name).to_owned());
        }
    }
    None
}

/// The stem a numbered rename uses: the word the sentence names, or "ملف".
fn rename_stem(text: &str) -> String {
    let said = normalise(text);
    let tokens: Vec<&str> = said.split_whitespace().collect();
    for (at, token) in tokens.iter().enumerate() {
        if ["اسم", "باسم", "اسمه", "name", "named"].contains(token)
            && let Some(name) = tokens.get(at + 1)
        {
            return (*name).to_owned();
        }
    }
    "ملف".to_owned()
}

/// Whether the sentence is about the shelf itself. The word alone is not enough — a file called
/// "الرف" is a file — so it is the scope form that says the shelf ("على الرف", "من الرف", "في
/// الرف"), or one of the shelf's own verbs beside it. Read over the whole sentence, not the first
/// two words: the scope comes after the order ("امسح كل اللي على الرف").
pub fn says_shelf(text: &str) -> bool {
    const SCOPE: [&str; 8] = [
        "على الرف",
        "من الرف",
        "في الرف",
        "على الشيلف",
        "من الشيلف",
        "على الشيلت",
        "من الشيلت",
        "في الشيلت",
    ];
    const VERBS: [&str; 6] = [
        "فضي الرف",
        "فضّي الرف",
        "فرغ الرف",
        "شيل من الرف",
        "طلع من الرف",
        "حط على الرف",
    ];
    let said = normalise(text);
    SCOPE.iter().any(|phrase| says(&said, phrase)) || VERBS.iter().any(|phrase| says(&said, phrase))
}

/// The shelf's own commands, read before any row of the folder: emptying it, taking something off
/// it, putting something on it. `None` when the sentence is not about the shelf, so the caller goes
/// on to the rest of the table; and `None` for a shelf sentence that names nothing this folder
/// holds, because an empty card is not an answer.
pub fn shelf_read(text: &str, folder: &Path, host: &dyn Host) -> Option<Plan> {
    let said = normalise(text);
    if !says_shelf(&said) || negated(&said) || elsewhere(&said) {
        return None;
    }
    // Emptying it: "فضّي الرف", "امسح كل اللي على الرف". A clear verb plus the shelf is the shelf
    // being emptied, and never the folder's files being deleted.
    const CLEAR: [&str; 9] = [
        "فضي", "فضّي", "فرغ", "فره", "امسح", "احذف", "نضف", "clear", "empty",
    ];
    if CLEAR.iter().any(|word| says(&said, word)) {
        let mut plan = one(
            "فضّي الرف",
            ActionKind::ClearShelf,
            folder.to_path_buf(),
            None,
            None,
        );
        plan.folder = Some(folder.to_path_buf());
        plan.shelf_count = Some(host.shelf_count());
        return Some(plan);
    }
    // Taking something off it. The object sits between the verb and the scope ("شيل الصورة من
    // الرف"), so the verb and the scope are matched apart, not as one run of words.
    const OFF: [&str; 6] = [
        "شيل من الرف",
        "شيلهم من الرف",
        "طلع من الرف",
        "take off the shelf",
        "remove from the shelf",
        "شيل من الشيلف",
    ];
    const REMOVE_VERBS: [&str; 7] = ["شيل", "طلع", "اخرج", "نزل", "اسحب", "remove", "take"];
    const FROM: [&str; 4] = ["من الرف", "من الشيلف", "من الشيلت", "from the shelf"];
    let off = OFF.iter().any(|word| says(&said, word))
        || (FROM.iter().any(|place| says(&said, place))
            && REMOVE_VERBS.iter().any(|verb| says(&said, verb)));
    if off {
        let items: Vec<PlanItem> = targets(folder, &said)?
            .into_iter()
            .map(|path| item(ActionKind::RemoveFromShelf, path, None, None))
            .collect();
        let mut plan = plan("شيل من الرف", items);
        plan.folder = Some(folder.to_path_buf());
        plan.shelf_count = Some(host.shelf_count());
        return Some(plan);
    }
    // Putting something on it.
    let items: Vec<PlanItem> = targets(folder, &said)?
        .into_iter()
        .map(|path| item(ActionKind::AddToShelf, path, None, None))
        .collect();
    let mut plan = plan("إضافة للرف", items);
    plan.folder = Some(folder.to_path_buf());
    plan.shelf_count = Some(host.shelf_count());
    Some(plan)
}

/// The words that carve something out of what a sentence names.
const EXCEPT: [&str; 8] = [
    "ما عدا",
    "ماعدا",
    "ما عادا",
    "الا",
    "بدون",
    "من غير",
    "سيب",
    "خلي",
];

/// Whether the sentence carves something out of what it names.
pub fn says_exception(text: &str) -> bool {
    split_exception(&normalise(text)).is_some()
}

/// The sentence split at its carve-out: the words before it, and the names after it. `None` when
/// the sentence carves nothing out.
fn split_exception(said: &str) -> Option<(String, Vec<String>)> {
    let tokens: Vec<&str> = said.split_whitespace().collect();
    let mut at = None;
    let mut marker = 0usize;
    'look: for (index, token) in tokens.iter().enumerate() {
        for (order, words) in EXCEPT.iter().enumerate() {
            if words.split_whitespace().next() != Some(*token) {
                continue;
            }
            let parts: Vec<&str> = words.split_whitespace().collect();
            let ends = index + parts.len();
            if ends <= tokens.len() && tokens[index..ends] == parts[..] {
                at = Some(index);
                marker = order;
                break 'look;
            }
        }
    }
    let at = at?;
    // "خلي اسم الملف تقرير" is a rename, not a carve-out: the marker only carves something out
    // when what follows it names a thing, not when it is the naming word itself.
    const NAMING: [&str; 4] = ["اسم", "الاسم", "name", "called"];
    if matches!(EXCEPT[marker], "خلي" | "غير")
        && tokens.get(at + 1).is_some_and(|next| NAMING.contains(next))
    {
        return None;
    }
    let body = tokens[..at].join(" ");
    let names: Vec<String> = tokens[at + EXCEPT[marker].split_whitespace().count()..]
        .iter()
        .map(|token| normalise(token))
        .filter(|token| !token.is_empty() && !NOISE.contains(&token.as_str()))
        .collect();
    Some((body, names))
}

/// The words a numbering has to be said in before a numbered rename is a plan: "بالتسلسل",
/// "بالترقيم". The bare "رقم" is the question and the order at once, and neither is a plan.
fn names_a_scheme(said: &str) -> bool {
    const SCHEME: [&str; 8] = [
        "بالتسلسل",
        "تسلسل",
        "بالترقيم",
        "ترقيم",
        "بالارقام",
        "sequence",
        "numbered",
        "by number",
    ];
    SCHEME.iter().any(|word| says(said, word))
}

/// Whether the card should ask which files and which numbering instead of showing a plan: the
/// sentence said "رقم" and nothing that says what to number or how. `read` makes no plan of it, and
/// this says why, so the card asks the question the sentence left open.
pub fn asks_numbering(text: &str) -> bool {
    let said = normalise(text);
    if negated(&said) || elsewhere(&said) || says_shelf(&said) || says_exception(&said) {
        return false;
    }
    let Some(row) = named(&said) else {
        return false;
    };
    row.does == Does::RenameNumbered
        && (!names_a_scheme(&said) || (named_things(&said).is_empty() && !names_a_kind(&said)))
}

/// The words that narrow what a sentence names and that no row of this table binds: the old ones,
/// the temporary ones, the duplicates, the big ones. The gate is fail-closed — a plan made from a
/// sentence that said one of them is a plan over more than the sentence named, so there is no plan
/// at all and the sentence is left to the grammar or to a question.
fn unbound(said: &str) -> Option<&'static str> {
    const NARROWING: [&str; 14] = [
        "المؤقتة",
        "المؤقته",
        "المكررة",
        "المكرره",
        "القديمة",
        "القديمه",
        "الكبيرة",
        "الكبيره",
        "الجديدة",
        "الجديده",
        "الصغيرة",
        "الصغيره",
        "المشابهة",
        "المشابهه",
    ];
    NARROWING.iter().find(|word| says(said, word)).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder with a few files and a subfolder, thrown away when the test ends.
    struct Temp(PathBuf);

    impl Temp {
        fn new(tag: &str) -> Self {
            let at =
                std::env::temp_dir().join(format!("atheer-registry-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&at);
            std::fs::create_dir_all(at.join("تقارير")).expect("a temp folder");
            std::fs::write(at.join("تقارير").join("report.pdf"), b"x").expect("a temp file");
            for name in ["one.png", "two.png", "note.txt", "backup.zip"] {
                std::fs::write(at.join(name), b"x").expect("a temp file");
            }
            Self(at)
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A host with no index: the table is what these tests are about.
    struct NoHost;

    impl Host for NoHost {
        fn listing(&self) -> crate::host::Listing {
            crate::host::Listing::default()
        }
        fn search(&self, _filter: &crate::host::Filter) -> Vec<crate::host::Found> {
            Vec::new()
        }
        fn stage(&self, _paths: &[PathBuf]) -> usize {
            0
        }
        fn exists(&self, _path: &Path) -> bool {
            false
        }
    }

    #[test]
    fn a_word_is_matched_as_a_word_not_as_a_piece_of_another() {
        assert!(says(&normalise("افتح التنزيلات"), "افتح"));
        assert!(says(&normalise("وافتح التنزيلات"), "افتح"));
        assert!(says(&normalise("نطبع الصور"), "اطبع") == false);
        assert!(!says(&normalise("مفتاح"), "فتح"));
        assert!(!says(&normalise("ارشيف"), "الشيف"));
        assert!(!says(&normalise("مسحوب"), "مسح"));
    }

    #[test]
    fn the_table_reads_the_commands_it_names() {
        let temp = Temp::new("names");
        let at = temp.0.clone();
        let cases: [(&str, ActionKind); 8] = [
            ("افتح تقارير", ActionKind::OpenFolder),
            ("ارجع", ActionKind::GoBack),
            ("فوق", ActionKind::OpenFolder),
            ("انسخ تقارير", ActionKind::CopyFile),
            ("انقل تقارير", ActionKind::MoveFile),
            ("امسح الصور", ActionKind::MoveToTrash),
            ("اطبع الصور", ActionKind::ShellVerb),
            ("اعرض المخفي", ActionKind::RunCommand),
        ];
        for (text, kind) in cases {
            let plan = read(text, &at, &NoHost).unwrap_or_else(|| panic!("no plan for {text}"));
            assert_eq!(plan.items[0].action.kind, kind, "{text}");
        }
    }

    #[test]
    fn a_sentence_the_table_does_not_know_is_left_alone() {
        let temp = Temp::new("unknown");
        for text in [
            "إيه أخبار الشغل النهاردة",
            "امتى المعاد",
            "اكتبلي رسالة لمديري",
        ] {
            assert!(read(text, &temp.0, &NoHost).is_none(), "{text}");
        }
    }

    #[test]
    fn a_change_with_nothing_to_change_is_no_plan() {
        let empty =
            std::env::temp_dir().join(format!("atheer-registry-empty-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&empty);
        std::fs::create_dir_all(&empty).expect("a temp folder");
        assert!(read("امسح الصور", &empty, &NoHost).is_none());
        let _ = std::fs::remove_dir_all(&empty);
    }

    #[test]
    fn a_new_folder_takes_its_name_from_the_sentence() {
        let temp = Temp::new("folder");
        let plan = read("اعمل فولدر اسمه تقارير", &temp.0, &NoHost).expect("a plan");
        assert_eq!(plan.items[0].action.kind, ActionKind::CreateFolder);
        assert!(plan.items[0].action.path.ends_with("تقارير"));
        // No name in the sentence: no folder nobody asked for.
        assert!(read("اعمل فولدر", &temp.0, &NoHost).is_none());
    }

    #[test]
    fn a_numbered_rename_numbers_what_the_folder_holds() {
        let temp = Temp::new("rename");
        let plan = read("رقّم الصور بالتسلسل", &temp.0, &NoHost).expect("a plan");
        assert!(plan.items.len() >= 2);
        assert!(
            plan.items
                .iter()
                .all(|item| item.action.kind == ActionKind::RenameFile)
        );
        assert_eq!(plan.items[0].action.name.as_deref(), Some("ملف 001.png"));
    }

    /// The hidden-mode show is a row only when the feature is on: without it the sentence falls to
    /// the readers that ask, and nothing is carried out by doing nothing.
    #[cfg(feature = "prank")]
    #[test]
    fn the_hidden_mode_opens_and_closes_in_any_phrasing() {
        for said in [
            "افتح الوضع الخفي",
            "فعّل الوضع الخفي",
            "فعّل الوضع السري",
            "شغّل وضع الهكر",
            "prank",
        ] {
            let row = named(&normalise(said)).expect(said);
            assert!(
                matches!(row.does, Does::Atheer("prank_start")),
                "{said} opened nothing"
            );
        }
        for said in [
            "اقفل الوضع الخفي",
            "قفل الوضع السري",
            "اقفل العرض",
            "قفل وضع الهكر",
            "prank off",
        ] {
            let row = named(&normalise(said)).expect(said);
            assert!(
                matches!(row.does, Does::Atheer("prank_stop")),
                "{said} did not close"
            );
        }
    }

    /// "ملفات" is every document in the folder, so a sentence that names nothing narrower gets no
    /// plan: the card asks which files, and nothing is deleted.
    #[test]
    fn the_word_files_alone_is_a_question_not_a_plan() {
        let temp = Temp::new("vague");
        for said in [
            "امسح كل ملفات السيستم القديمة",
            "احذف ملفات النظام اللي ملهاش لازمة",
            "امسح الملفات القديمة",
            "امسح كل الملفات",
            "delete all the files",
        ] {
            assert!(read(said, &temp.0, &NoHost).is_none(), "{said} made a plan");
            assert!(asks_which_files(said), "{said} is not the question");
        }
    }

    /// A sentence that names a kind, an extension or a file is a target: the plan is made, and the
    /// card's confirmation is in front of it.
    #[test]
    fn a_named_target_still_makes_its_plan() {
        let temp = Temp::new("named-target");
        for said in [
            "امسح الصور",
            "امسح المستندات",
            "امسح الـ txt",
            "امسح note.txt",
            "delete the png files",
        ] {
            let plan = read(said, &temp.0, &NoHost).unwrap_or_else(|| panic!("no plan for {said}"));
            assert_eq!(plan.items[0].action.kind, ActionKind::MoveToTrash, "{said}");
            assert!(!asks_which_files(said), "{said} asked instead of planning");
        }
    }

    /// The extension the sentence names is the filter: the PDFs are the PDFs, not every document.
    #[test]
    fn an_extension_said_by_name_narrows_the_plan_to_it() {
        let temp = Temp::new("extension");
        let txt = read("امسح الـ txt", &temp.0, &NoHost).expect("a plan");
        assert_eq!(txt.items.len(), 1, "one txt in the folder");
        assert!(txt.items[0].action.path.ends_with("note.txt"));
        let png = read("امسح الـ PNG", &temp.0, &NoHost).expect("a plan");
        assert_eq!(png.items.len(), 2, "two pngs in the folder");
    }

    /// A vague sentence that does not even say "files" is not the which-files question: the card
    /// still says it did not understand, and nothing is planned either way.
    #[test]
    fn the_word_number_is_never_a_silent_rename() {
        let temp = Temp::new("number");
        for said in [
            "رقم الملفات في الفولدر ده",
            "رقّم الملفات",
            "رقم الصور",
            "رقم الملفات في الفولدر ده؟",
        ] {
            assert!(read(said, &temp.0, &NoHost).is_none(), "{said} made a plan");
            assert!(asks_numbering(said), "{said} did not ask");
        }
        // The sentence that says both things is a plan, and it asks before it runs.
        let plan = read("رقّم الصور بالتسلسل", &temp.0, &NoHost).expect("a plan");
        assert!(plan.items.len() >= 2);
        assert_eq!(plan.confirmation(), Some(crate::plan::Confirmation::Always));
    }

    #[test]
    fn an_exception_is_never_dropped() {
        let temp = Temp::new("except");
        // The carve-out names something this folder does not hold: no plan at all.
        assert!(read("امسح كل حاجة ما عدا التقرير", &temp.0, &NoHost).is_none());
        assert!(says_exception("امسح كل حاجة ما عدا التقرير"));
        // A carve-out the folder can answer takes that file out of the rows, and only that file.
        let plan = read("امسح الصور ما عدا one.png", &temp.0, &NoHost).expect("a plan");
        assert!(
            plan.items
                .iter()
                .all(|item| !item.action.path.ends_with("one.png")),
            "the carved-out file is in the rows"
        );
        assert_eq!(plan.items.len(), 1, "two.png is the only picture left");
        // And the sentence that names every file with one carved out is not a plan over the rest.
        assert!(read("امسح الملفات ما عدا note.txt", &temp.0, &NoHost).is_none());
    }

    #[test]
    fn the_shelf_is_never_this_folder() {
        let temp = Temp::new("shelf-scope");
        let plan = shelf_read("امسح كل اللي على الرف", &temp.0, &NoHost).expect("a plan");
        assert_eq!(plan.items.len(), 1);
        assert_eq!(plan.items[0].action.kind, ActionKind::ClearShelf);
        assert!(
            plan.items
                .iter()
                .all(|item| item.action.kind != ActionKind::MoveToTrash),
            "the folder's files are in a shelf sentence's rows"
        );
        // The table itself never reads a shelf sentence as a change to this folder.
        assert!(read("امسح كل اللي على الرف", &temp.0, &NoHost).is_none());
        assert!(says_shelf("امسح كل اللي على الرف"));
    }

    #[test]
    fn a_word_that_narrows_the_target_with_no_row_to_read_it_makes_no_plan() {
        let temp = Temp::new("narrow");
        for said in [
            "امسح الملفات القديمة",
            "امسح الصور المكررة",
            "احذف الملفات المؤقتة",
            "امسح الصور الكبيرة",
        ] {
            assert!(read(said, &temp.0, &NoHost).is_none(), "{said} made a plan");
        }
        // The same sentence with nothing narrowing it is still a plan.
        assert!(read("امسح الصور", &temp.0, &NoHost).is_some());
    }

    #[test]
    fn a_vague_sentence_that_names_no_files_is_still_no_plan() {
        let temp = Temp::new("vague-other");
        for said in ["امسح كل حاجة", "احذف القديم"] {
            assert!(read(said, &temp.0, &NoHost).is_none(), "{said} made a plan");
            assert!(
                !asks_which_files(said),
                "{said} is the which-files question"
            );
        }
    }
}
