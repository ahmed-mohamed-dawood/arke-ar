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

use atheer_smart_assist::host::Host;
use atheer_smart_assist::local::LocalReader;
use atheer_smart_assist::plan::{Action, ActionKind, Plan, PlanItem};
use basit::tables::Slot;
use basit::{Decision, Ir, Parser};

/// Why the last sentence was not read, for the test that keeps the page's own examples readable:
/// the reader answers `None` for six different reasons and a bare `None` says none of them.
static WHY: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// The reason as it is written in the test's failure message.
pub(crate) fn why_text(code: u8) -> &'static str {
    match code {
        1 => "compound: the sentence asks for more than one thing",
        2 => "is_question: it was read as a question",
        3 => "registry: a rule's command did not take it",
        4 => "name_asked: a name was taken as something to open",
        5 => "shelf: it was read as a sentence about the shelf",
        6 => "parse: the parser made no plan of it",
        7 => "plan: the plan's rows came back empty",
        8 => "kind: a row is not a change to files",
        9 => "folder: a folder was not asked for in words",
        _ => "read: no reason recorded",
    }
}

/// Says why this sentence is not a plan, and answers `None` as the reader does.
fn no(code: u8) -> Option<Plan> {
    WHY.store(code, std::sync::atomic::Ordering::Relaxed);
    None
}

/// Why the last sentence read here was not a plan.
pub(crate) fn why_last() -> &'static str {
    why_text(WHY.load(std::sync::atomic::Ordering::Relaxed))
}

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
    fn read(&self, text: &str, folder: &Path, host: &dyn Host) -> Option<Plan> {
        // A sentence that asks for several things at once comes first: it has its own test for a
        // question, one that reads the words whole — "ملفين" holds "فين" and is not one.
        if let Some(plan) = atheer_smart_assist::compound::read(text, folder) {
            return Some(plan);
        }
        // A question is not a change. Planning one turns the user's own words into a row with a
        // verb glued on, which is worse than saying nothing and letting the assistant answer.
        if atheer_smart_assist::local::is_question(text) {
            return no(2);
        }
        // The sentences this reader knows: the shelf, a copy from a folder the user names, a
        // numbered rename, a folder, a move, a trash, the system's own verbs, a command and the
        // way back up. Each is a change, so each is a plan the card asks about first.
        // The commands the crate knows by rule: one row each in its table, so a later batch grows
        // the list without touching this file.
        if let Some(plan) = atheer_smart_assist::registry::read(text, folder, host) {
            return Some(plan);
        }
        // A name the sentence gives: "افتح فولدر المسلسل". The whole machine is asked, not this
        // folder: the folder named is rarely the one on screen. One match is opened; more than one
        // is the card, and the next message picks one.
        if let Some((name, folders_only)) = name_asked(&said_of(text)) {
            let mut found = host.find_name(&name, folders_only);
            found.truncate(9);
            match found.len() {
                0 => {}
                1 => {
                    let path = found.remove(0);
                    let (kind, name) = opened(&path);
                    return Some(Plan {
                        summary: format!("فتح {}", path.display()),
                        items: vec![row(kind, path, None, name)],
                        choices: Vec::new(),
                    });
                }
                many => {
                    let items = found
                        .iter()
                        .map(|path| {
                            let (kind, name) = opened(path);
                            PlanItem {
                                action: Action {
                                    kind,
                                    path: path.clone(),
                                    to: None,
                                    name,
                                },
                                selected: false,
                                clash: None,
                                refused: None,
                            }
                        })
                        .collect();
                    return Some(Plan {
                        summary: format!("{many} نتيجة — اختار واحد"),
                        items,
                        choices: found,
                    });
                }
            }
        }
        // The shelf is not a folder: a sentence about it that the rules above did not take is
        // left to the assistant, never read as "make a folder called the shelf".
        if mentions_the_shelf(text) {
            return no(5);
        }
        let names = context_names(folder);
        let decision = self.parser.parse_with(text, &names, &[]);
        let steps: Vec<&Ir> = match &decision {
            Decision::Full(ir) => vec![ir],
            Decision::Plan(steps) => steps.iter().collect(),
            // A question is the assistant's to answer in words, and a request for something
            // outside the app is not a change to files.
            Decision::Question(..) | Decision::Out(..) => return no(6),
        };
        let mut items = Vec::new();
        for ir in steps {
            // Only a change to files is this reader's work: a command, a tool and a menu are the
            // app's own, and they stay on the assistant's path.
            if ir.exec_kind.as_deref() != Some("plan") {
                return no(8);
            }
            // A folder is only made when the sentence asks for one in words the user typed.
            if ir.exec_id.as_deref() == Some("create_folder")
                && !folder_is_asked_for(text, named(ir))
            {
                return no(9);
            }
            items.extend(items_for(ir, folder)?);
        }
        if items.is_empty() {
            return no(7);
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

            choices: Vec::new(),})
    }
}

/// One row of a plan, ticked: the card shows it and the gate decides whether it runs.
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
const SHELF_WORDS: [&str; 5] = ["شيلت", "شيلف", "شيت", "shelf", "stage"];

/// Whether the sentence mentions the shelf. A sentence about it that the table did not take is
/// left to the assistant, never read as "make a folder called the shelf".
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

/// The sentence as the reader compares it.
fn said_of(text: &str) -> String {
    text.to_lowercase()
}

/// The name a sentence gives for something to open, and whether it wants a folder: "افتح فولدر
/// المسلسل" is a folder called المسلسل, "افتح ملف التقرير" a file. `None` when the sentence names
/// nothing of its own — an order about this folder, not about a name on the machine.
fn name_asked(said: &str) -> Option<(String, bool)> {
    const FOLDER_WORDS: [&str; 5] = ["فولدر", "فولدر", "مجلد", "folder", "directory"];
    const FILE_WORDS: [&str; 2] = ["ملف", "file"];
    const NOISE: [&str; 22] = [
        "افتح", "فتح", "روح", "اذهب", "لي", "على", "فولدر", "فولدر", "مجلد", "ملف", "اسمه",
        "اسمها", "باسم", "اسم", "اللي", "بتاع", "open", "go", "to", "folder", "file", "named",
    ];
    let folders_only = FOLDER_WORDS.iter().any(|word| said.contains(word));
    let files_only = FILE_WORDS.iter().any(|word| said.contains(word));
    if !folders_only && !files_only {
        return None;
    }
    let name = said
        .split_whitespace()
        .filter(|word| !NOISE.contains(word))
        .collect::<Vec<_>>()
        .join(" ");
    let name = name.trim().to_owned();
    (!name.is_empty()).then_some((name, folders_only))
}

/// How a place is opened: a folder in the pane, a file by the program Windows opens it with.
fn opened(path: &Path) -> (ActionKind, Option<String>) {
    if path.is_dir() {
        (ActionKind::OpenFolder, None)
    } else {
        (ActionKind::ShellVerb, Some("open".to_owned()))
    }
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
    /// The page's own examples have to be sentences this reader understands: the note under the
    /// field names them, so a reader that answers «مش فاهم» to them teaches the user a sentence it
    /// cannot read. When this fails, the message names which of the reader's six answers it was.
    #[test]
    fn the_pages_own_examples_are_read() {
        let folder = std::env::temp_dir();
        // Every sentence the page's own note names, each read on its own: one that fails does not
        // hide the ones after it, and the table says which of them the reader could not plan.
        let examples = ["انقل الصور", "اعمل فولدر جديد"];
        let mut rows = Vec::new();
        let mut failed = 0;
        for said in examples {
            let plan = crate::basit::read(said, &folder, 0);
            let answer: String = if plan.is_some() {
                "a plan".to_owned()
            } else {
                super::why_last().to_owned()
            };
            if plan.is_none() {
                failed += 1;
            }
            rows.push(format!(
                "  {:<22} {:<6} {}",
                said,
                if plan.is_some() { "ok" } else { "FAIL" },
                answer
            ));
        }
        let table = format!(
            "the page's own examples, one by one:\n  {:<22} {:<6} {}\n{}\n{}/{} read",
            "example",
            "result",
            "answer",
            rows.join("\n"),
            examples.len() - failed,
            examples.len()
        );
        eprintln!("{table}");
        assert!(failed == 0, "{table}");
    }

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
