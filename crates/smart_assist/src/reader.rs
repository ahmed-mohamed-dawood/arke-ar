// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The reader's order, in one place.
//!
//! The app binds this order to the window (`crates/app/src/basit_reader.rs`) and `read_eval`
//! measures it; when the order lived in both, a change to one was a measurement of the other.
//! Everything here is the order and the words it decides on — the grammar's own reading is handed
//! back as [`Reading::Grammar`], because what a decision becomes (a plan of the app's own rows) is
//! the app's business.

use std::path::{Path, PathBuf};

use basit::{Decision, Parser};

use crate::local::Selection;
use crate::plan::{Action, ActionKind, Plan, PlanItem};

/// Where the reader stopped, and what it had when it stopped there.
///
/// `Compound`, `Registry` and `Named` are a plan the card shows. `Question` and `Shelf` are the
/// assistant's to answer in words. `Grammar` is the grammar's own decision, for the caller to turn
/// into rows or into a question.
pub enum Reading {
    /// Two steps or more, already joined into one plan.
    Compound(Plan),
    /// The sentence asks something; nothing runs.
    Question,
    /// A plan the registry built from the words it knows.
    Registry(Plan),
    /// A plan built around a name the folder holds.
    Named(Plan),
    /// The sentence is about the shelf.
    Shelf,
    /// The grammar's own reading, which the app turns into rows.
    Grammar(Decision),
}

impl Reading {
    /// The plan this reading is, when it is one.
    pub fn plan(self) -> Option<Plan> {
        match self {
            Self::Compound(plan) | Self::Registry(plan) | Self::Named(plan) => Some(plan),
            Self::Question | Self::Shelf | Self::Grammar(_) => None,
        }
    }
}

/// The reader's order: the plan, or the stage that refused it.
pub fn read_stage(parser: &Parser, text: &str, at: &Selection<'_>) -> Reading {
    let folder = at.folder;
    let host = at.host;
    // A sentence that asks for several things at once comes first: it has its own test for a
    // question, one that reads the words whole — "ملفين" holds "فين" and is not one.
    if let Some(plan) = crate::compound::read(text, folder) {
        return Reading::Compound(plan);
    }
    // A question is not a change. Planning one turns the user's own words into a row with a
    // verb glued on, which is worse than saying nothing and letting the assistant answer.
    if crate::local::is_question(text) {
        return Reading::Question;
    }
    // A sentence that carves something out of what it names is not carried out as if it had not:
    // "امسح كل حاجة ما عدا التقرير" is a question about the report, never a delete of it. It is
    // read before the table, so no row of the folder can take the sentence first.
    if crate::registry::says_exception(text) {
        return Reading::Question;
    }
    // "رقم" is a question as often as an order, and neither is carried out on its own: the question
    // is answered with a count, the order asks which files and which numbering first. It is read
    // here, before the table and before the grammar, because the grammar reads "رقم الملفات" as a
    // rename too — a rename of every file in the folder, made from a word that may have asked how
    // many there are.
    if crate::registry::asks_numbering(text) {
        return Reading::Question;
    }
    // The shelf is a tray, not a folder, and it is read before the folder's own rows: "امسح كل اللي
    // على الرف" empties the shelf and never deletes the files of the folder on screen.
    if let Some(plan) = crate::registry::shelf_read(text, folder, host) {
        return Reading::Registry(plan);
    }
    // The commands the crate knows by rule: one row each in its table, so a later batch grows
    // the list without touching this file.
    if let Some(plan) = crate::registry::read(text, folder, host) {
        return Reading::Registry(plan);
    }
    // A name the sentence gives: "افتح فولدر المسلسل". The whole machine is asked, not this
    // folder: the folder named is rarely the one on screen. One match is opened; more than one
    // is the card, and the next message picks one.
    // A sentence whose own verb is something other than "open" is a command, and a name it
    // happens to carry must not turn it into an open: "امسح فولدر المشاريع" deletes, it does not
    // open. The grammar's own reading says what the verb is; a sentence it reads with no verb at
    // all is still a name being asked for.
    if let Some((name, folders_only)) =
        name_asked(&said_of(text)).filter(|_| asks_for_nothing_else(parser, text))
    {
        let mut found = host.find_name(&name, folders_only);
        found.truncate(9);
        match found.len() {
            0 => {}
            1 => {
                let path = found.remove(0);
                let (kind, name) = opened(&path);
                return Reading::Named(Plan {
                    summary: format!("فتح {}", path.display()),
                    items: vec![row(kind, path, None, name)],
                    folder: Some(folder.to_path_buf()),
                    shelf_count: Some(host.shelf_count()),
                    ..Plan::default()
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
                return Reading::Named(Plan {
                    summary: format!("{many} نتيجة — اختار واحد"),
                    items,
                    choices: found,
                    folder: Some(folder.to_path_buf()),
                    shelf_count: Some(host.shelf_count()),
                    ..Plan::default()
                });
            }
        }
    }
    // The shelf is not a folder: a sentence about it that the rules above did not take is
    // left to the assistant, never read as "make a folder called the shelf".
    if mentions_the_shelf(text) {
        return Reading::Shelf;
    }
    // What is left is the grammar's own reading: the caller decides what a decision becomes.
    Reading::Grammar(parser.parse_with(text, &context_names(folder), &[]))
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
pub fn mentions_the_shelf(text: &str) -> bool {
    let said = text.to_lowercase();
    SHELF_WORDS.iter().any(|word| said.contains(word))
}

/// Whether the sentence asks for a folder in words the user typed: a create verb, and a name that
/// is in the sentence itself. A name that was assembled from somewhere else makes a folder nobody
/// asked for.
pub fn folder_is_asked_for(text: &str, name: Option<&str>) -> bool {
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
        "افتح",
        "فتح",
        "روح",
        "اذهب",
        "لي",
        "على",
        "فولدر",
        "فولدر",
        "مجلد",
        "ملف",
        "اسمه",
        "اسمها",
        "باسم",
        "اسم",
        "اللي",
        "بتاع",
        "open",
        "go",
        "to",
        "folder",
        "file",
        "named",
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
    // A name has to be a part of the sentence, not the whole of it. A sentence the stripping left
    // untouched is a verb the tables do not know next to a noun ("روق الفولدر"), and looking that
    // up on the machine is how a command becomes an open.
    if name.is_empty() || name == said.trim() {
        return None;
    }
    Some((name, folders_only))
}

/// Whether the sentence asks for nothing but the name: the grammar reads no verb at all, or reads
/// one of the two that mean "go there" (`open` for a file, `go_to_folder` for a folder). Anything
/// else is a command that happens to carry a name, and a command is not an open.
fn asks_for_nothing_else(parser: &Parser, text: &str) -> bool {
    matches!(
        parser.parse_with(text, &[], &[]).ir().action.as_deref(),
        None | Some("open" | "go_to_folder")
    )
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
        .filter_map(std::result::Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .take(500)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::asks_for_nothing_else;

    use basit::Parser;

    #[test]
    fn a_name_in_a_command_does_not_turn_it_into_an_open() {
        let parser = Parser::embedded().expect("the embedded basit tables are checked in");
        // A name on its own is still a name being asked for.
        assert!(asks_for_nothing_else(&parser, "فولدر المشاريع"));
        assert!(asks_for_nothing_else(&parser, "افتح فولدر المشاريع"));
        // The grammar reads "افتح فولدر" and "روح فولدر" as `go_to_folder`, not `open`: both are
        // ways of asking for a place, and both have to stay open-by-name.
        assert!(asks_for_nothing_else(&parser, "روح فولدر المشاريع"));
        // A command that carries a name is a command.
        assert!(!asks_for_nothing_else(&parser, "امسح فولدر المشاريع"));
        assert!(!asks_for_nothing_else(
            &parser,
            "انقل ملف التقرير للديسكتوب"
        ));
    }

    #[test]
    fn a_sentence_that_strips_to_itself_names_nothing() {
        // "روق" is not a verb the tables know, so the grammar reads no verb at all — and the
        // stripping leaves the sentence whole. A name that is the whole sentence is not a name.
        assert_eq!(super::name_asked("روق الفولدر"), None);
        assert_eq!(super::name_asked("فضي المجلد"), None);
        assert_eq!(
            super::name_asked("فولدر المشاريع").map(|(name, _)| name),
            Some("المشاريع".to_owned())
        );
    }
}
