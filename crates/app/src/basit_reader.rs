// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! "بسيط" (basit) as the assistant's local reader: a sentence this PC can carry out on its own,
//! read without a model and without the network.
//!
//! The crate owns the words; this owns the files. A sentence becomes a [`Plan`] here, out of the
//! open folder and the folder's own names, and everything this reader does not recognise is left
//! to the assistant's own path: a question is answered, never turned into a row with a verb glued
//! on.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use arke_smart_assist::local::LocalReader;
use arke_smart_assist::plan::{Action, ActionKind, Plan, PlanItem};
use basit::tables::Slot;
use basit::{Decision, Ir, Parser};

/// The reader the assistant asks first.
pub(crate) struct Basit {
    parser: Parser,
}

impl Basit {
    /// The tables travel inside the exe: there is nothing to install beside it.
    pub(crate) fn embedded() -> Arc<Self> {
        Arc::new(Self {
            parser: Parser::embedded().expect("the embedded basit tables are checked in"),
        })
    }
}

impl LocalReader for Basit {
    fn read(&self, text: &str, folder: &Path) -> Option<Plan> {
        // A question is not a change. Planning one turns the user's own words into a row with a
        // verb glued on, which is worse than saying nothing and letting the assistant answer.
        if arke_smart_assist::local::is_question(text) {
            return None;
        }
        // The sentences this reader knows: the shelf, a copy from a folder the user names, a
        // numbered rename, a folder, a move, a trash, the system's own verbs, a command and the
        // way back up. Each is a change, so each is a plan the card asks about first.
        if let Some(plan) = spoken_rule(text, folder) {
            return Some(plan);
        }
        // The shelf is not a folder: a sentence about it that the rules above did not take is
        // left to the assistant, never read as "make a folder called the shelf".
        if mentions_the_shelf(text) {
            return None;
        }
        let names = context_names(folder);
        let decision = self.parser.parse_with(text, &names, &[]);
        let steps: Vec<&Ir> = match &decision {
            Decision::Full(ir) => vec![ir],
            Decision::Plan(steps) => steps.iter().collect(),
            // A question is the assistant's to answer in words, and a request for something
            // outside the app is not a change to files.
            Decision::Question(..) | Decision::Out(..) => return None,
        };
        let mut items = Vec::new();
        for ir in steps {
            // Only a change to files is this reader's work: a command, a tool and a menu are the
            // app's own, and they stay on the assistant's path.
            if ir.exec_kind.as_deref() != Some("plan") {
                return None;
            }
            // A folder is only made when the sentence asks for one in words the user typed.
            if ir.exec_id.as_deref() == Some("create_folder")
                && !folder_is_asked_for(text, named(ir))
            {
                return None;
            }
            items.extend(items_for(ir, folder)?);
        }
        if items.is_empty() {
            return None;
        }
        // A move with nowhere to go is not a plan: the card would read "move to" and then the
        // file, with the destination missing.
        if items
            .iter()
            .any(|item| item.action.kind == ActionKind::MoveFile && item.action.to.is_none())
        {
            return None;
        }
        Some(Plan {
            summary: String::new(),
            items,
        })
    }
}

fn item(action: Action) -> PlanItem {
    PlanItem {
        action,
        selected: true,
        clash: None,
        refused: None,
    }
}

/// The verbs that ask for a folder, as people write them.
const CREATE_VERBS: [&str; 11] = [
    "اعمل",
    "انشئ",
    "إنشئ",
    "نشئ",
    "جديد",
    "جديده",
    "ضيف",
    "سوي",
    "سوّي",
    "new folder",
    "create",
];

/// The words for the shelf, which is a tray for one later operation and never a folder.
/// The verbs that ask for a copy, and the words that ask for a numbered rename.
const OPEN_VERBS: [&str; 10] = [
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
];
/// The system's own verbs, as people ask for them: the words, and the verb Windows runs.
const VERBS_SHELL: [(&[&str], &str); 5] = [
    (&["اطبع", "طباعة", "print"], "print"),
    (&["شارك", "مشاركة", "share"], "share"),
    (&["اضغط", "ضغط", "compress", "zip"], "compress"),
    (
        &["فك الضغط", "فك ضغط", "استخرج", "extract", "unzip"],
        "extract",
    ),
    (&["افتح ببرنامج", "افتح بواسطة", "open with"], "openas"),
];

/// The app's own commands, as people ask for them: the words, and the command id they run.
const COMMANDS: [(&[&str], &str); 5] = [
    (
        &["اعرض", "معاينه", "معاينة", "شوف الملف", "preview"],
        "toggle_preview_details",
    ),
    (
        &["معلومات", "خصائص", "تفاصيل", "properties", "info"],
        "properties",
    ),
    (
        &[
            "المخفيه",
            "المخفية",
            "المخفي",
            "hidden files",
            "show hidden",
            "hide hidden",
        ],
        "toggle_hidden",
    ),
    (
        &["جديد مجلد", "فولدر جديد", "مجلد جديد", "new folder"],
        "new_folder",
    ),
    (&["الرف", "الشيلف", "shelf"], "show_shelf"),
];

const BACK_WORDS: [&str; 5] = ["ارجع", "رجّع", "رجوع", "back", "go back"];
const UP_WORDS: [&str; 4] = ["فوق", "اطلع", "up one", "parent folder"];
const HOME_WORDS: [&str; 4] = ["الرئيسية", "الرئيسيه", "home", "الصفحة الرئيسية"];
const EMPTY_WORDS: [&str; 8] = [
    "فضي",
    "فضّي",
    "امسح كل",
    "شيل كل",
    "اشيل كل",
    "empty",
    "clear all",
    "remove all",
];
const OFF_SHELF_WORDS: [&str; 6] = [
    "شيل من الرف",
    "شيلهم من الرف",
    "طلع من الرف",
    "take off the shelf",
    "remove from the shelf",
    "off the shelf",
];
const COPY_VERBS: [&str; 8] = ["انسخ", "انقل", "اسحب", "هات", "جيب", "copy", "pull", "drag"];
const RENAME_WORDS: [&str; 8] = [
    "سمي", "سمّي", "رتب", "رقم", "رقّم", "rename", "number", "sequence",
];
const ORDER_WORDS: [&str; 6] = [
    "بالتسلسل",
    "بالترتيب",
    "تسلسلي",
    "بترقيم",
    "sequentially",
    "in order",
];

/// One of the three changes this reader can build on its own. Every one of them is a real change
/// to the disk, so it comes back as a plan: the card shows it, and nothing runs until it is
/// ticked and confirmed.
fn spoken_rule(text: &str, folder: &Path) -> Option<Plan> {
    let said = text.to_lowercase();
    if mentions_the_shelf(text) {
        let files = files_of(folder, &said)?;
        if files.is_empty() {
            return None;
        }
        let items = files
            .into_iter()
            .map(|path| row(ActionKind::AddToShelf, path, None, None))
            .collect();
        return Some(Plan {
            summary: "إضافة للرف".to_owned(),
            items,
        });
    }
    if COPY_VERBS.iter().any(|verb| said.contains(verb))
        && let Some(source) = copy_source(&said, folder)
    {
        let files = files_of(&source, &said)?;
        if files.is_empty() {
            return None;
        }
        let items = files
            .into_iter()
            .map(|path| row(ActionKind::CopyFile, path, Some(folder.to_path_buf()), None))
            .collect();
        return Some(Plan {
            summary: "نسخ من فولدر تاني".to_owned(),
            items,
        });
    }
    // The system's own verbs, asked for in words: print, share, compress, extract, open with.
    for (words, verb) in VERBS_SHELL {
        if words.iter().any(|word| said.contains(word)) {
            let target = files_of(folder, &said)
                .and_then(|files| files.into_iter().next())
                .unwrap_or_else(|| folder.to_path_buf());
            return Some(Plan {
                summary: format!("أمر النظام: {verb}"),
                items: vec![row(
                    ActionKind::ShellVerb,
                    target,
                    None,
                    Some((*verb).to_owned()),
                )],
            });
        }
    }
    // The app's own commands, asked for in words: each runs exactly as its menu item does, and
    // none of them is guessed — a sentence that names none of these goes on to the parser.
    for (words, command) in COMMANDS {
        if words.iter().any(|word| said.contains(word)) {
            return Some(Plan {
                summary: format!("أمر: {command}"),
                items: vec![item(
                    ActionKind::RunCommand,
                    folder.to_path_buf(),
                    None,
                    Some((*command).to_owned()),
                )],
            });
        }
    }
    // Back, up and home are about where the pane already is, not about a folder it names.
    if BACK_WORDS.iter().any(|word| said.contains(word)) {
        return Some(Plan {
            summary: "رجوع".to_owned(),
            items: vec![row(ActionKind::GoBack, folder.to_path_buf(), None, None)],
        });
    }
    if UP_WORDS.iter().any(|word| said.contains(word)) {
        let parent = folder.parent()?.to_path_buf();
        return Some(Plan {
            summary: "فوق".to_owned(),
            items: vec![row(ActionKind::OpenFolder, parent, None, None)],
        });
    }
    if HOME_WORDS.iter().any(|word| said.contains(word))
        && let Some(home) = std::env::var_os("USERPROFILE").map(std::path::PathBuf::from)
    {
        return Some(Plan {
            summary: "الرئيسية".to_owned(),
            items: vec![row(ActionKind::OpenFolder, home, None, None)],
        });
    }
    if OPEN_VERBS.iter().any(|verb| said.contains(verb))
        && let Some(path) = place_named(&said, folder)
    {
        return Some(Plan {
            summary: "فتح فولدر".to_owned(),
            items: vec![row(ActionKind::OpenFolder, path, None, None)],
        });
    }
    if EMPTY_WORDS.iter().any(|word| said.contains(word)) && mentions_the_shelf(text) {
        return Some(Plan {
            summary: "فضّي الرف".to_owned(),
            items: vec![item(
                ActionKind::ClearShelf,
                folder.to_path_buf(),
                None,
                None,
            )],
        });
    }
    if OFF_SHELF_WORDS.iter().any(|word| said.contains(word)) && mentions_the_shelf(text) {
        let files = files_of(folder, &said)?;
        if files.is_empty() {
            return None;
        }
        let items = files
            .into_iter()
            .map(|path| row(ActionKind::RemoveFromShelf, path, None, None))
            .collect();
        return Some(Plan {
            summary: "شيل من الرف".to_owned(),
            items,
        });
    }
    if RENAME_WORDS.iter().any(|word| said.contains(word))
        && ORDER_WORDS.iter().any(|word| said.contains(word))
    {
        let mut files = files_of(folder, &said)?;
        if files.len() < 2 {
            return None;
        }
        files.sort();
        let stem = rename_stem(&said);
        let items = files
            .into_iter()
            .enumerate()
            .map(|(index, path)| {
                let ext = path
                    .extension()
                    .map(|ext| format!(".{}", ext.to_string_lossy()))
                    .unwrap_or_default();
                let name = format!("{stem} {:03}{ext}", index + 1);
                row(ActionKind::RenameFile, path, None, Some(name))
            })
            .collect();
        return Some(Plan {
            summary: "إعادة تسمية بالتسلسل".to_owned(),
            items,
        });
    }
    None
}

/// One row, ticked, with nothing refused yet: the gate and the clashes are the plan's own work.
fn row(kind: ActionKind, path: PathBuf, to: Option<PathBuf>, name: Option<String>) -> PlanItem {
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

/// The files in `folder` the sentence is talking about: the kind it named, or all of them. A
/// folder is not a file and is left out; nothing here is guessed.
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
    let table: [(&[&str], &[&str]); 4] = [
        (
            &["صور", "صورة", "صوره", "images", "photos"],
            &["jpg", "jpeg", "png", "gif", "webp", "bmp", "heic"],
        ),
        (
            &["فيديو", "فيديوهات", "videos", "video"],
            &["mp4", "mkv", "mov", "avi", "webm"],
        ),
        (
            &["صوت", "اغاني", "أغاني", "mp3", "audio"],
            &["mp3", "wav", "m4a", "flac", "ogg"],
        ),
        (
            &["مستندات", "ملفات", "files", "documents"],
            &[
                "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "csv", "md",
            ],
        ),
    ];
    for (words, exts) in table {
        if words.iter().any(|word| said.contains(word)) {
            return Some(exts.iter().map(|ext| (*ext).to_owned()).collect());
        }
    }
    None
}

/// The folder the sentence copies from: the one it names, when it names one this PC has.
fn copy_source(said: &str, folder: &Path) -> Option<PathBuf> {
    let after = said
        .split("من ")
        .nth(1)
        .or_else(|| said.split("from ").nth(1))?;
    let name = after.split_whitespace().next()?;
    let name = name.trim_matches(|ch: char| !ch.is_alphanumeric() && ch != '_' && ch != '-');
    if name.is_empty() {
        return None;
    }
    let bare = name.strip_prefix("ال").unwrap_or(name);
    let known = [
        ("تنزيلات", "Downloads"),
        ("downloads", "Downloads"),
        ("سطح المكتب", "Desktop"),
        ("desktop", "Desktop"),
        ("مستندات", "Documents"),
        ("documents", "Documents"),
        ("صور", "Pictures"),
        ("pictures", "Pictures"),
        ("فيديوهات", "Videos"),
        ("videos", "Videos"),
    ];
    if let Some((_, real)) = known.iter().find(|(word, _)| *word == bare) {
        let home = std::env::var_os("USERPROFILE")?;
        let path = std::path::PathBuf::from(home).join(real);
        return path.is_dir().then_some(path);
    }
    let inside = folder.join(name);
    if inside.is_dir() {
        return Some(inside);
    }
    let parent = folder.parent()?.join(name);
    parent.is_dir().then_some(parent)
}

/// The folder a sentence sends the pane to: one of the places everybody has, or a folder inside
/// this one. `None` when it names nothing this PC has, because opening the wrong folder is worse
/// than not opening one.
fn place_named(said: &str, folder: &Path) -> Option<PathBuf> {
    let places = [
        (["التنزيلات", "تنزيلات", "downloads", "download"], "Downloads"),
        (["سطح المكتب", "desktop"], "Desktop"),
        (["المستندات", "مستندات", "documents"], "Documents"),
        (["الصور", "صور", "pictures"], "Pictures"),
        (["الفيديوهات", "فيديوهات", "videos"], "Videos"),
        (["الموسيقى", "موسيقى", "music"], "Music"),
    ];
    for (words, real) in places {
        if words.iter().any(|word| said.contains(word)) {
            let home = std::env::var_os("USERPROFILE")?;
            let path = std::path::PathBuf::from(home).join(real);
            return path.is_dir().then_some(path);
        }
    }
    // A drive: "روح على D" or "افتح C".
    for letter in 'c'..='z' {
        let drive = format!("{letter}:\\");
        let spoken = format!("{letter}:");
        if said.split_whitespace().any(|word| word == spoken) && Path::new(&drive).is_dir() {
            return Some(PathBuf::from(drive));
        }
    }
    // "افتح فولدر الشغل" is a folder next to this one, or inside it.
    for word in said.split_whitespace() {
        let name = word.trim_matches(|ch: char| !ch.is_alphanumeric() && ch != '_' && ch != '-');
        let name = name.strip_prefix("ال").unwrap_or(name);
        if name.chars().count() < 3 {
            continue;
        }
        for candidate in [folder.join(name), folder.join(format!("ال{name}"))] {
            if candidate.is_dir() {
                return Some(candidate);
            }
        }
    }
    None
}

/// The name the numbered files start from: the kind the sentence names, in Arabic.
fn rename_stem(said: &str) -> String {
    if said.contains("فيديو") {
        "فيديو".to_owned()
    } else if said.contains("صور") || said.contains("صورة") {
        "صورة".to_owned()
    } else if said.contains("صوت") || said.contains("اغني") || said.contains("أغني") {
        "أغنية".to_owned()
    } else {
        "ملف".to_owned()
    }
}

const SHELF_WORDS: [&str; 5] = ["شيلت", "شيلف", "شيت", "shelf", "stage"];

/// Whether the sentence mentions the shelf. Nothing here plans a change for it.
fn mentions_the_shelf(text: &str) -> bool {
    let said = text.to_lowercase();
    SHELF_WORDS.iter().any(|word| said.contains(word))
}

/// Whether the sentence asks for a folder in words the user typed: a create verb, and a name that
/// is in the sentence itself. A name that was assembled from somewhere else makes a folder nobody
/// asked for.
fn folder_is_asked_for(text: &str, name: Option<&str>) -> bool {
    let said = text.to_lowercase();
    if !CREATE_VERBS.iter().any(|verb| said.contains(verb)) {
        return false;
    }
    let Some(name) = name.map(str::trim).filter(|name| !name.is_empty()) else {
        return false;
    };
    text.contains(name)
}

/// The folder's own names, which the reader treats as things rather than as verbs: a folder
/// called "مسح" in "افتح مسح" is the folder.
fn context_names(folder: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .take(500)
        .collect()
}

/// One step as the card's rows, or `None` when the step cannot be made into files this PC can
/// name exactly: a plan that guesses is worse than a question.
fn items_for(ir: &Ir, folder: &Path) -> Option<Vec<PlanItem>> {
    let kind = match ir.exec_id.as_deref() {
        Some("move_file") => ActionKind::MoveFile,
        Some("move_to_trash") => ActionKind::MoveToTrash,
        Some("rename_file") => ActionKind::RenameFile,
        Some("create_folder") => ActionKind::CreateFolder,
        // Copy is not a kind the assistant's plan has yet, and a name it does not know is not a
        // plan it can build.
        _ => return None,
    };
    if kind == ActionKind::CreateFolder {
        let name = named(ir)?;
        let parent = scope_path(ir, folder)?;
        return Some(vec![item(Action {
            kind,
            path: parent.join(name),
            to: None,
            name: None,
        })]);
    }
    let targets = files_for(ir, folder)?;
    let to = destination(ir, folder);
    let mut items = Vec::new();
    for path in targets {
        let action = match kind {
            ActionKind::RenameFile => Action {
                kind,
                path,
                to: None,
                name: Some(named(ir)?.to_owned()),
            },
            ActionKind::MoveFile => Action {
                kind,
                path,
                to: to.clone(),
                name: None,
            },
            _ => Action {
                kind,
                path,
                to: None,
                name: None,
            },
        };
        items.push(item(action));
    }
    Some(items)
}

/// The name the sentence gave, when it gave one.
fn named(ir: &Ir) -> Option<&str> {
    match &ir.name {
        Some((how, name)) if how == "named" || how == "free" => Some(name),
        _ => None,
    }
}

/// Where a step starts: the open folder, or a folder named in the sentence.
fn scope_path(ir: &Ir, folder: &Path) -> Option<PathBuf> {
    match ir.scope.as_deref() {
        None | Some("here") => Some(folder.to_path_buf()),
        Some(scope) => Some(folder.join(scope.strip_prefix("folder.")?)),
    }
}

/// Where a move goes: a folder named in the sentence, or the Recycle Bin.
fn destination(ir: &Ir, folder: &Path) -> Option<PathBuf> {
    let target = ir.target.first()?;
    match target.as_str() {
        "recycle" => None,
        other => Some(folder.join(other.strip_prefix("folder.").unwrap_or(other))),
    }
}

/// The files the sentence names, exactly: one name, one extension, or one type. A sentence that
/// could mean several files is not read here: the model (or a question) does that better than a
/// guess that touches the wrong file.
fn files_for(ir: &Ir, folder: &Path) -> Option<Vec<PathBuf>> {
    let entries = std::fs::read_dir(folder).ok()?;
    let names: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .collect();
    if let Some((how, name)) = &ir.name {
        match how.as_str() {
            "free" | "named" => {
                let found: Vec<PathBuf> = names
                    .into_iter()
                    .filter(|path| {
                        path.file_name()
                            .is_some_and(|own| own.to_string_lossy() == name.as_str())
                    })
                    .collect();
                return (found.len() == 1).then_some(found);
            }
            "contains" => {
                let found: Vec<PathBuf> = names
                    .into_iter()
                    .filter(|path| {
                        path.file_name()
                            .is_some_and(|own| own.to_string_lossy().contains(name.as_str()))
                    })
                    .collect();
                return (found.len() == 1).then_some(found);
            }
            _ => return None,
        }
    }
    let extensions = extensions_for(ir)?;
    let found: Vec<PathBuf> = names
        .into_iter()
        .filter(|path| {
            path.extension()
                .map(|ext| ext.to_string_lossy().to_lowercase())
                .is_some_and(|ext| extensions.iter().any(|wanted| *wanted == ext))
        })
        .collect();
    (found.len() == 1).then_some(found)
}

/// The extensions a selector stands for. A type the app has no list for is not a filter this
/// reader will guess at.
fn extensions_for(ir: &Ir) -> Option<Vec<String>> {
    let mut out = Vec::new();
    for slot in &ir.selector {
        match slot {
            Slot::Ext(list) => out.extend(list.iter().map(|ext| ext.to_lowercase())),
            Slot::Type(kind) => {
                let list: &[&str] = match kind.as_str() {
                    "image" => &[
                        "png", "jpg", "jpeg", "gif", "webp", "bmp", "heic", "tif", "tiff",
                    ],
                    "video" => &["mp4", "mkv", "mov", "avi", "webm"],
                    "audio" => &["mp3", "wav", "flac", "m4a", "ogg"],
                    "document" => &["pdf", "doc", "docx", "txt", "md", "rtf", "xls", "xlsx"],
                    "archive" => &["zip", "rar", "7z", "tar", "gz"],
                    _ => return None,
                };
                out.extend(list.iter().map(|ext| (*ext).to_owned()));
            }
        }
    }
    (!out.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::{folder_is_asked_for, mentions_the_shelf};

    #[test]
    fn a_shelf_sentence_never_becomes_a_plan() {
        // From his machine: "حط انشر 10 صور في الشيلت" came back as a new folder called "الشيلت".
        assert!(mentions_the_shelf("حط انشر 10 صور في الشيلت"));
        assert!(mentions_the_shelf("حط الصورة في الشيلف"));
        assert!(!mentions_the_shelf("اعمل فولدر اسمه تقارير"));
    }

    #[test]
    fn a_folder_is_made_only_when_the_sentence_asks_for_one_by_name() {
        assert!(folder_is_asked_for(
            "اعمل فولدر اسمه تقارير",
            Some("تقارير")
        ));
        assert!(folder_is_asked_for(
            "ضيف فولدر جديد اسمه صور 2026",
            Some("صور 2026")
        ));
        // A name that is not in the sentence is a name the user did not give.
        assert!(!folder_is_asked_for("اعمل فولدر", Some("مجلد جديد")));
        // No create verb: "حط" is not "make a folder".
        assert!(!folder_is_asked_for("حط الصور هنا", Some("الصور")));
        assert!(!folder_is_asked_for("اعمل فولدر", None));
    }
}
