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
    /// Arke's own back.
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
    /// One of Arke's own commands, by the id `commands.rs` gives it.
    Arke(&'static str),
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
    row(&["شيل من الرف", "شيلهم من الرف", "طلع من الرف", "take off the shelf", "remove from the shelf"], Does::ShelfOff),
    row(&["فضي الرف", "فضّي الرف", "امسح الرف", "empty the shelf", "clear the shelf"], Does::ShelfClear),
    row(&["الرف", "الشيلف", "الشيلت", "shelf", "stage"], Does::ShelfAdd),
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
        Does::Arke("prank_stop"),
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
        Does::Arke("prank_start"),
    ),
    // ---- the system's own verbs ----
    row(&["فك الضغط", "فك ضغط", "استخرج", "extract", "unzip"], Does::Shell("extract")),
    row(&["افتح ببرنامج", "افتح بواسطة", "open with"], Does::Shell("openas")),
    row(&["اطبع", "طباعة", "print"], Does::Shell("print")),
    row(&["شارك", "مشاركة", "share"], Does::Shell("share")),
    row(&["اضغط", "ضغط", "compress", "zip it"], Does::Shell("compress")),
    // ---- Arke's own commands ----
    row(&["ابحث في الجهاز", "بحث في الجهاز", "search computer"], Does::Arke("focus_computer_search")),
    row(&["ابحث", "بحث", "search"], Does::Arke("focus_search")),
    row(&["اعرض المخفي", "المخفية", "المخفيه", "المخفي", "hidden files", "show hidden"], Does::Arke("toggle_hidden")),
    row(&["معاينة", "معاينه", "شوف الملف", "preview"], Does::Arke("toggle_preview_details")),
    row(&["معلومات عن", "خصائص", "properties"], Does::Arke("properties")),
    row(&["حدّث العرض", "حدث العرض", "تحديث العرض", "refresh"], Does::Arke("refresh")),
    row(&["افتح الاعدادات", "الإعدادات", "open settings"], Does::Arke("open_settings")),
    row(&["رتب بالاسم", "ترتيب بالاسم", "sort by name"], Does::Arke("view_list")),
    row(&["رتب بالحجم", "ترتيب بالحجم", "sort by size"], Does::Arke("view_details")),
    row(&["اعرض التفاصيل", "عرض التفاصيل", "view details"], Does::Arke("view_details")),
    row(&["اعرض الايقونات", "الايقونات", "icons"], Does::Arke("view_icons")),
    row(&["اعرض الصور", "عرض الصور", "photos"], Does::Arke("view_photos")),
    row(&["حدد الكل", "اختار الكل", "select all"], Does::Arke("select_all")),
    row(&["اعكس التحديد", "invert selection"], Does::Arke("invert_selection")),
    row(&["قارن الفولدرات", "مقارنة الفولدرات", "compare folders"], Does::Arke("compare_folders")),
    row(&["افتح طرفية", "الطرفية", "terminal"], Does::Arke("open_terminal")),
    row(&["تاب جديد", "new tab"], Does::Arke("new_tab")),
    // ---- where the pane is ----
    row(&["ارجع", "رجّع", "رجوع", "back"], Does::Back),
    row(&["فوق", "اطلع", "up one", "parent folder"], Does::Up),
    row(
        &["الرئيسية", "الرئيسيه", "الريسيه", "الرييسيه", "ريسيه", "رئيسيه", "home"],
        Does::Home,
    ),
    // ---- opening a place ----
    row(
        &[
            "افتح", "افتحلي", "روح", "اروح", "أروح", "اتجه", "أتجه", "اتجهلي", "خدني", "وديني",
            "وريني", "ريّح", "ريح", "روح على", "اتجه على", "ريّح على", "open", "go to", "take me",
            "show me",
        ],
        Does::Open,
    ),
    // ---- changes to files ----
    row(&["اعمل فولدر", "انشئ فولدر", "إنشئ فولدر", "فولدر جديد", "مجلد جديد", "new folder"], Does::NewFolder),
    row(&["امسح", "احذف", "delete", "remove from disk"], Does::Trash),
    row(&["سمّي", "سمي", "غير اسم", "rename"], Does::Rename),
    row(&["رقّم", "رقم", "number", "sequence"], Does::RenameNumbered),
    row(&["انقل", "move"], Does::Move),
    row(&["انسخ", "كوبي", "copy"], Does::Copy),
];

/// What one row lets a person do, in one phrase. The `match` is exhaustive over [`Does`], so a new
/// command cannot be added without a phrase for it: the list people read and the list the reader
/// walks are the same list, and help can never advertise something the reader rejects.
pub fn phrase(does: Does, lang: crate::settings::Lang) -> &'static str {
    let ar = matches!(lang, crate::settings::Lang::Ar);
    match does {
        Does::Open => if ar { "أفتح فولدر أو ملف أو برنامج بالاسم، وأروح للمكان اللي تقوله" } else { "open a folder, a file or a program by name, and go where you say" },
        Does::Up => if ar { "أطلع للفولدر اللي فوق" } else { "go up one folder" },
        Does::Back => if ar { "أرجع للفولدر اللي قبله" } else { "go back" },
        Does::Home => if ar { "أروح للرئيسية" } else { "go home" },
        Does::Copy => if ar { "أنسخ" } else { "copy" },
        Does::Move => if ar { "أنقل" } else { "move" },
        Does::Trash => if ar { "أحذف لسلة المحذوفات" } else { "delete to the recycle bin" },
        Does::NewFolder => if ar { "أعمل فولدر جديد" } else { "make a new folder" },
        Does::Rename => if ar { "أسمّي أو أغيّر الاسم" } else { "rename" },
        Does::RenameNumbered => if ar { "أرقّم الأسماء بالتسلسل" } else { "number the names in a series" },
        Does::ShelfAdd => if ar { "أحط على الرف" } else { "put on the shelf" },
        Does::ShelfOff => if ar { "أشيل من الرف" } else { "take off the shelf" },
        Does::ShelfClear => if ar { "أفضّي الرف" } else { "empty the shelf" },
        Does::Shell(_) => if ar { "أطبع، أشارك، أضغط، أفك الضغط، أو أفتح ببرنامج" } else { "print, share, compress, extract or open with a program" },
        Does::Arke(_) => if ar { "أنفّذ أوامر البرنامج: بحث، المخفي، معاينة، معلومات، تحديث" } else { "run the app's own commands: search, hidden files, preview, properties, refresh" },
    }
}

/// The sentences people read when they ask what it can do, built from the same table the reader
/// walks — one line per command that is actually in it.
pub fn help_lines(lang: crate::settings::Lang) -> Vec<String> {
    let mut seen: Vec<&'static str> = Vec::new();
    let mut out: Vec<String> = Vec::new();
    for row in ROWS {
        let phrase = phrase(row.does, lang);
        if seen.contains(&phrase) {
            continue;
        }
        seen.push(phrase);
        // The words that reach it, as the table spells them: help shows the ones that work.
        let words: Vec<&str> = row.words.iter().take(2).copied().collect();
        out.push(format!("{} — {}", words.join(" / "), phrase));
    }
    out
}

/// The whole list as one sentence, for the answer to "help".
pub fn help(lang: crate::settings::Lang) -> String {
    let lines = help_lines(lang);
    match lang {
        crate::settings::Lang::Ar => format!("بعرف: {}.", lines.join("؛ ")),
        crate::settings::Lang::En => format!("I can: {}.", lines.join("; ")),
    }
}

/// The one question a sentence needs answered before it can be carried out, when it asks for
/// something and leaves out the one piece that cannot be worked out: a folder with no name.
pub fn question(text: &str) -> Option<String> {
    let said = normalise(text);
    if negated(&said) {
        return None;
    }
    let row = named(&said)?;
    if row.does == Does::NewFolder && folder_named(text).is_none() {
        return Some("اسم الفولدر إيه؟".to_owned());
    }
    None
}

/// The words a sentence uses that say nothing about which command it is: they are skipped when the
/// reader looks for the name a sentence gives something.
const NOISE: [&str; 30] = [
    "لي", "لو", "من", "في", "على", "عن", "الى", "إلى", "علي", "يا", "بس", "كل", "بعد", "قبل",
    "دلوقتي", "دلوقت", "please", "the", "to", "in", "on", "of", "all", "me", "for", "and", "with",
    "اللي", "هنا", "بتاع",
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
        return ["", "و", "ال", "وال"].iter().any(|prefix| {
            padded.contains(&format!(" {prefix}{word} "))
        });
    }
    // The letters Arabic glues to the front: the conjunction and prepositions, and the present
    // tense's own letter, because "تمسح" is how an order is often written.
    const PREFIXES: [&str; 15] = [
        "", "و", "ف", "ب", "ل", "ك", "لل", "ال", "وال", "بال", "كال", "لل", "ت", "ن", "ي",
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
        "لو سمحت", "من فضلك", "ممكن", "ياريت", "بسرعة", "على السريع", "ع السريع", "please",
        "can you", "could you", "دلوقتي", "بليز",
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
    // The words a row is said in can be three ("شيل من الرف") or four: the head has to hold them,
    // or a row that is in the table can never be reached — a capability that only looks like one.
    let head: String = rest.split_whitespace().take(4).collect::<Vec<_>>().join(" ");
    ROWS.iter()
        .find(|row| row.words.iter().any(|word| says(&head, word)))
}

/// The plan a sentence asks for, or `None` when the table has no row for it: a sentence the reader
/// does not know is the assistant's to answer, never a plan made up out of the user's words.
pub fn read(text: &str, folder: &Path, host: &dyn Host) -> Option<Plan> {
    let said = normalise(text);
    // "ومتحذفوش" is the opposite of an order: a sentence that says not to is never carried out,
    // and a sentence that points at another drive is not about this folder.
    if negated(&said) || elsewhere(&said) {
        return None;
    }
    let row = named(&said)?;
    match row.does {
        Does::Back => Some(one("رجوع", ActionKind::GoBack, folder.to_path_buf(), None, None)),
        Does::Up => {
            // "فوق" on its own means the folder above; anywhere else it is "above" something.
            let plain = said.split_whitespace().count() <= 2;
            if !plain && !says(&said, "فولدر") && !says(&said, "مجلد") && !says(&said, "folder") {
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
                        .map(|ext| format!(".{}", ext.to_string_lossy()))
                        .unwrap_or_default();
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
        Does::Arke(id) => Some(one(
            "أمر البرنامج",
            ActionKind::RunCommand,
            folder.to_path_buf(),
            None,
            Some(id.to_owned()),
        )),
    }
}

/// A plan of one row.
fn one(summary: &str, kind: ActionKind, path: PathBuf, to: Option<PathBuf>, name: Option<String>) -> Plan {
    plan(summary, vec![item(kind, path, to, name)])
}

fn plan(summary: &str, items: Vec<PlanItem>) -> Plan {
    Plan {
        summary: summary.to_owned(),
        items,
        choices: Vec::new(),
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
fn place_named(said: &str, folder: &Path) -> Option<PathBuf> {
    const PLACES: [(&[&str], &str); 6] = [
        (&["التنزيلات", "تنزيلات", "downloads", "download"], "Downloads"),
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
        "متحذفش", "متحذفوش", "متمسحش", "متمسحوش", "متشيلش", "متشيلوش", "متنقلش", "متغيرش",
        "من غير ما", "بدون ما", "مش عايز", "مش من", "مش على", "بلاش", "don't", "do not",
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
        "فولدر", "مجلد", "هارد", "بارتيشن", "درايف", "بارتشن", "partition", "drive", "folder",
        "أكبر من", "اكبر من", "أقدم من",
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
    let all = says(said, "كل") || says(said, "all") || says(said, "جميع");
    let kind = kind_exts(said);
    let names = named_things(said);
    let chosen: Vec<PathBuf> = if !names.is_empty() {
        files
            .into_iter()
            .filter(|path| {
                let own = path
                    .file_name()
                    .map(|name| normalise(&name.to_string_lossy()))
                    .unwrap_or_default();
                names.iter().any(|name| own.contains(name))
            })
            .collect()
    } else if kind.is_some() || all {
        files
    } else {
        return None;
    };
    (!chosen.is_empty()).then_some(chosen)
}

/// The names a sentence spells out: a word with a dot in it (`backup.zip`), or what stands between
/// quotes. Folded the way the folder's own names are, so `Backup.ZIP` finds `backup.zip`.
fn named_things(said: &str) -> Vec<String> {
    let mut out = Vec::new();
    for token in said.split_whitespace() {
        let clean = token.trim_matches(|ch: char| ch == '"' || ch == '\u{201c}' || ch == '\u{201d}' || ch == '\'');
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
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .filter(|path| match &wanted {
            None => true,
            Some(exts) => path
                .extension()
                .map(|ext| exts.contains(&ext.to_string_lossy().to_lowercase()))
                .unwrap_or(false),
        })
        .collect();
    files.sort();
    Some(files)
}

/// The extensions the sentence names, or `None` when it names no kind and means them all.
fn kind_exts(said: &str) -> Option<Vec<String>> {
    const TABLE: [(&[&str], &[&str]); 5] = [
        (&["صور", "صورة", "صوره", "images", "photos"], &["jpg", "jpeg", "png", "gif", "webp", "bmp", "heic"]),
        (&["فيديو", "فيديوهات", "videos"], &["mp4", "mkv", "mov", "avi", "webm"]),
        (&["صوت", "اغاني", "mp3", "audio"], &["mp3", "wav", "m4a", "flac", "ogg"]),
        (&["مستندات", "ملفات", "files", "documents"], &["pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "csv", "md"]),
        (&["ضغط", "ارشيف", "archives"], &["zip", "rar", "7z", "tar", "gz"]),
    ];
    for (words, exts) in TABLE {
        if words.iter().any(|word| says(said, word)) {
            return Some(exts.iter().map(|ext| (*ext).to_owned()).collect());
        }
    }
    None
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder with a few files and a subfolder, thrown away when the test ends.
    struct Temp(PathBuf);

    impl Temp {
        fn new(tag: &str) -> Self {
            let at = std::env::temp_dir().join(format!(
                "arke-registry-{tag}-{}",
                std::process::id()
            ));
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
        let empty = std::env::temp_dir().join(format!("arke-registry-empty-{}", std::process::id()));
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
                matches!(row.does, Does::Arke("prank_start")),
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
                matches!(row.does, Does::Arke("prank_stop")),
                "{said} did not close"
            );
        }
    }

    /// Help is built from the table, so every line names a word that reaches a row: the two can
    /// never drift, because there is only one of them.
    #[test]
    fn help_names_only_commands_the_reader_accepts() {
        for lang in [crate::settings::Lang::Ar, crate::settings::Lang::En] {
            let lines = help_lines(lang);
            assert!(!lines.is_empty());
            for line in lines {
                let word = line
                    .split(" — ")
                    .next()
                    .unwrap_or_default()
                    .split(" / ")
                    .next()
                    .unwrap_or_default();
                assert!(
                    named(&normalise(word)).is_some(),
                    "help names a command the reader does not know: {line}"
                );
            }
        }
    }

    /// Every row answers to its own first word: a row nobody can reach is a capability that only
    /// looks like one.
    #[test]
    fn every_row_is_reached_by_its_own_words() {
        for row in ROWS {
            let first = row.words[0];
            let found = named(&normalise(first)).expect(first);
            assert_eq!(found.does, row.does, "{first}");
        }
    }

    /// A folder asked for with no name is one question, not "not understood".
    #[test]
    fn a_folder_with_no_name_asks_its_name() {
        assert_eq!(
            question("اعمل فولدر").as_deref(),
            Some("اسم الفولدر إيه؟")
        );
        assert!(question("اعمل فولدر اسمه مشاريع").is_none());
        assert!(question("افتح التنزيلات").is_none());
    }

    /// The sentences from his screenshots reach the command they mean.
    #[test]
    fn the_sentences_from_the_panel_reach_their_command() {
        for (said, want) in [
            ("اعمل فولدر", Does::NewFolder),
            ("اعمل فولدر جديد", Does::NewFolder),
            ("انشئ فولدر", Does::NewFolder),
            ("افتح الرئيسيه", Does::Home),
            ("روح للريسيه", Does::Home),
            ("افتح فوتوشوب", Does::Open),
            ("اتجه للفوتوشوب", Does::Open),
        ] {
            let found = named(&normalise(said)).expect(said);
            assert_eq!(found.does, want, "{said}");
        }
    }
}
