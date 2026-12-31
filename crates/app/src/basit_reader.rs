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
use atheer_smart_assist::reader::folder_is_asked_for;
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
    fn read(&self, text: &str, folder: &Path, host: &dyn Host) -> Option<Plan> {
        // A rename the sentence gives in its own words: the tables read the verb and not the name
        // («خلي اسم الملف تقرير 2027» comes back with no target and no name), so the name is read
        // here, off the folder the person is looking at.
        if let Some(plan) = rename_asked(text, folder, host) {
            return Some(plan);
        }
        // The order is `atheer_smart_assist::reader`, the same one `read_eval` measures: one copy,
        // so a measurement cannot describe an order the app no longer reads.
        match atheer_smart_assist::reader::read_stage(&self.parser, text, folder, host) {
            atheer_smart_assist::reader::Reading::Grammar(decision) => {
                grammar(decision, text, folder, host)
            }
            reading => reading.plan(),
        }
    }
}

impl Basit {
    /// The question the sentence asked, as the key of the page's line for it, or `None` when it
    /// asked none. A question is not a plan: `read` answers `None` for every one of them, and the
    /// page then called a sentence it had understood one it had not («مش فاهم»). This is the same
    /// reading, kept so the page can ask the question in words.
    pub(crate) fn question(&self, text: &str, folder: &Path, host: &dyn Host) -> Option<Question> {
        match atheer_smart_assist::reader::read_stage(&self.parser, text, folder, host) {
            atheer_smart_assist::reader::Reading::Grammar(Decision::Question(reason, _)) => {
                Some(question_key(&reason))
            }
            // The sentence read as a change to files, and still made no plan: the folder holds
            // nothing of the kind, or the destination is not a folder this PC has. Said in words,
            // because neither is a sentence the reader failed to understand.
            atheer_smart_assist::reader::Reading::Grammar(Decision::Full(ir)) => {
                no_plan_reason(&ir, folder, host, text)
            }
            _ => None,
        }
    }
}

/// Why a sentence that read as a change to files made no plan, in the page's words.
fn no_plan_reason(ir: &Ir, folder: &Path, host: &dyn Host, text: &str) -> Option<Question> {
    let exec = ir.exec_id.as_deref()?;
    if !matches!(exec, "move_file" | "move_to_trash" | "rename_file") {
        return None;
    }
    // Counted with the rule that takes every file of a kind: a rename of several is still several
    // files the sentence is about.
    let found = files_for(ir, folder, ActionKind::MoveFile, host);
    let Some(found) = found else {
        return Some(Question::NoFiles);
    };
    if exec == "rename_file" && found.len() > 1 {
        return Some(Question::Which);
    }
    if exec == "move_file" && destination(ir, folder, host, text).is_none() {
        return Some(Question::NoWhere);
    }
    None
}

/// What a question the reader asked is about: the one thing the person has to answer. The reader
/// has 42 reasons and the page needs one line for each of them, so they are grouped by the answer
/// that settles them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Question {
    /// Which files: the sentence named none, or named more than one thing at once.
    Which,
    /// Where: the destination is missing, unclear, or is not a place this PC can take a file to.
    Where,
    /// What name: a rename with no new name, or two names where one was needed.
    NewName,
    /// The shelf: it is the sidebar's, and this page only empties it.
    Shelf,
    /// Not this page's work at all: something that is not a file, or a change this page never makes.
    NotMine,
    /// Something the sentence left out that no single answer settles.
    More,
    /// The folder holds nothing of the kind the sentence names.
    NoFiles,
    /// The destination the sentence names is not in this folder and is no place this PC has.
    NoWhere,
}

impl Question {
    /// The page's line for it, as a key of the interface texts.
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Which => "basit.q_which",
            Self::Where => "basit.q_where",
            Self::NewName => "basit.q_new_name",
            Self::Shelf => "basit.q_shelf",
            Self::NotMine => "basit.q_not_mine",
            Self::More => "basit.q_more",
            Self::NoFiles => "basit.q_no_files",
            Self::NoWhere => "basit.q_no_where",
        }
    }
}

fn question_key(reason: &str) -> Question {
    match reason {
        "object_or_filter_missing"
        | "delete_without_target"
        | "needs_focused_item"
        | "source_multiple"
        | "scope_multiple"
        | "multiple_files_same_rename"
        | "part_unclear"
        | "top_of_list_or_move" => Question::Which,
        "destination_missing"
        | "multiple_destinations"
        | "new_folder_or_existing"
        | "invalid_disk_destination" => Question::Where,
        "rename_target_missing"
        | "rename_new_name_missing"
        | "rename_payload_missing"
        | "rename_affix_literal_missing"
        | "rename_replace_needs_two_literals"
        | "rename_verb_with_delete" => Question::NewName,
        "shelf_panel_only" | "shelf_as_source" | "shelf_action_ambiguous" => Question::Shelf,
        "non_file_object"
        | "global_mutation_not_allowed"
        | "favorite_cue_with_file_change"
        | "prior_results_needs_context" => Question::NotMine,
        _ => Question::More,
    }
}

/// What the grammar's own reading becomes: the app's rows, or nothing.
fn grammar(decision: Decision, text: &str, folder: &Path, host: &dyn Host) -> Option<Plan> {
    let steps: Vec<&Ir> = match &decision {
        Decision::Full(ir) => vec![ir],
        Decision::Plan(steps) => steps.iter().collect(),
        // A question is the assistant's to answer in words, and a request for something outside
        // the app is not a change to files.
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
        if ir.exec_id.as_deref() == Some("create_folder") && !folder_is_asked_for(text, named(ir)) {
            return None;
        }
        items.extend(items_for(ir, folder, host, text)?);
    }
    if items.is_empty() {
        return None;
    }
    // A move with nowhere to go is not a plan: the card would read "move to" and then the file,
    // with the destination missing.
    if items
        .iter()
        .any(|item| item.action.kind == ActionKind::MoveFile && item.action.to.is_none())
    {
        return None;
    }
    Some(Plan {
        summary: String::new(),
        items,
        // The folder the sentence was read in and what the shelf holds: the card's second step
        // reads both, and a sentence read here always knows them.
        folder: Some(folder.to_path_buf()),
        shelf_count: Some(host.shelf_count()),
        ..Plan::default()
    })
}

fn item(action: Action) -> PlanItem {
    PlanItem {
        action,
        selected: true,
        clash: None,
        refused: None,
    }
}

/// One step as the card's rows, or `None` when the step cannot be made into files this PC can
/// name exactly: a plan that guesses is worse than a question.
fn items_for(ir: &Ir, folder: &Path, host: &dyn Host, text: &str) -> Option<Vec<PlanItem>> {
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
    let targets = files_for(ir, folder, kind, host)?;
    let to = destination(ir, folder, host, text);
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

/// «خلي اسم الملف تقرير 2027»: one file, renamed to a name the sentence says. The file is the one
/// whose own name the new name is made of («تقرير» in «تقرير 2027»), and its extension is kept:
/// a rename that drops ".txt" is a different file to every program that opens it. No match, or
/// more than one, is not a guess this reader makes: the sentence goes on to the question the page
/// asks in words.
fn rename_asked(text: &str, folder: &Path, host: &dyn Host) -> Option<Plan> {
    const VERBS: [&str; 6] = ["خلي", "غير", "سمي", "سميه", "سميها", "بدل"];
    const OBJECTS: [&str; 4] = ["اسم", "الاسم", "اسمه", "اسمها"];
    const OF_THE_FILE: [&str; 4] = ["الملف", "ملف", "الملفات", "الملفين"];
    let said = basit::norm(text);
    let words: Vec<&str> = said.split_whitespace().collect();
    if !words.iter().any(|word| VERBS.contains(word)) {
        return None;
    }
    let at = words.iter().position(|word| OBJECTS.contains(word))?;
    let new_name = words[at + 1..]
        .iter()
        .skip_while(|word| OF_THE_FILE.contains(*word))
        .copied()
        .collect::<Vec<_>>()
        .join(" ");
    let new_name = new_name.trim().to_owned();
    if new_name.is_empty() {
        return None;
    }
    let listing = host.listing();
    let mut found: Vec<(PathBuf, String)> = listing
        .entries
        .iter()
        .filter(|entry| !entry.folder)
        .filter_map(|entry| {
            let own = Path::new(&entry.name);
            let stem = basit::norm(&own.file_stem()?.to_string_lossy());
            let ext = own
                .extension()
                .map(|ext| ext.to_string_lossy().into_owned())
                .unwrap_or_default();
            (!stem.is_empty() && new_name.contains(&stem))
                .then(|| (folder.join(&entry.name), ext))
        })
        .collect();
    if found.len() != 1 {
        return None;
    }
    let (path, ext) = found.pop()?;
    let name = if ext.is_empty() {
        new_name
    } else {
        format!("{new_name}.{ext}")
    };
    Some(Plan {
        summary: String::new(),
        items: vec![item(Action {
            kind: ActionKind::RenameFile,
            path,
            to: None,
            name: Some(name),
        })],
        folder: Some(folder.to_path_buf()),
        shelf_count: Some(host.shelf_count()),
        ..Plan::default()
    })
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
fn destination(ir: &Ir, folder: &Path, host: &dyn Host, text: &str) -> Option<PathBuf> {
    let target = ir.target.first()?;
    match target.as_str() {
        "recycle" => None,
        other => {
            let name = other.strip_prefix("folder.").unwrap_or(other);
            // A folder in front of the person wins over the one Windows keeps: «لفولدر الصور»
            // said in a folder that holds «الصور» means that one. The table reads «الصور» as the
            // place it names ("pictures"), so the sentence's own word is looked for as well: the
            // folder the person can see is the one they meant. With no such folder the place the
            // word names is the real one (Pictures, Documents), and only then is the word taken
            // as a name inside this folder.
            if let Some(local) = folder_named(folder, name, host) {
                return Some(local);
            }
            if let Some(local) = folder_in_front(folder, text, host) {
                return Some(local);
            }
            if let Some(place) = atheer_smart_assist::registry::place_named(name, folder) {
                return Some(place);
            }
            // Nothing of that name in front of the person and no place of that name either: a row
            // pointing at a folder this PC does not have is not a plan, it is a question.
            None
        }
    }
}

/// The folder in `folder` whose name is `name`, compared the way the grammar reads Arabic: «الصور»
/// finds «الصور», and «صور» finds it too.
fn folder_named(folder: &Path, name: &str, host: &dyn Host) -> Option<PathBuf> {
    let wanted = basit::norm(name);
    if wanted.is_empty() {
        return None;
    }
    let listing = host.listing();
    for entry in listing.entries.iter().filter(|entry| entry.folder) {
        if basit::norm(&entry.name) == wanted {
            return Some(folder.join(&entry.name));
        }
    }
    None
}

/// The folder in front of the person whose own name the sentence says: «لفولدر الصور» in a folder
/// that holds «الصور» means that folder, whatever the table called the place it names. The listing
/// is the window's, so nothing here reads the disk on the window's thread.
fn folder_in_front(folder: &Path, text: &str, host: &dyn Host) -> Option<PathBuf> {
    let said = basit::norm(text);
    let listing = host.listing();
    listing
        .entries
        .iter()
        .filter(|entry| entry.folder)
        .find(|entry| {
            let name = basit::norm(&entry.name);
            if name.is_empty() {
                return false;
            }
            // A spoken sentence glues the article and the preposition to the name:
            // «الارشيف» in the listing is «للارشيف» in the sentence. Compare the bare name too.
            let stem = bare_name(&name);
            said.contains(&name) || (stem.chars().count() >= 2 && said.contains(&stem))
        })
        .map(|entry| folder.join(&entry.name))
}

/// The name without the article and the preposition a spoken sentence puts in front of it.
fn bare_name(name: &str) -> String {
    let mut s = name;
    loop {
        let rest = s
            .strip_prefix("لل")
            .or_else(|| s.strip_prefix("ال"))
            .or_else(|| s.strip_prefix('ل'));
        match rest {
            Some(r) if !r.is_empty() => s = r,
            _ => break,
        }
    }
    s.to_string()
}

/// The files the sentence names, exactly: one name, one extension, or one type. A sentence that
/// could mean several files is not read here: the model (or a question) does that better than a
/// guess that touches the wrong file.
fn files_for(ir: &Ir, folder: &Path, kind: ActionKind, host: &dyn Host) -> Option<Vec<PathBuf>> {
    // The files the window is showing for that folder: the same list the page draws, so a sentence
    // is read against what the person can see and nothing reads the disk on the window's thread.
    let listing = host.listing();
    let names: Vec<PathBuf> = listing
        .entries
        .iter()
        .filter(|entry| !entry.folder)
        .map(|entry| folder.join(&entry.name))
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
    let mut found: Vec<PathBuf> = names
        .into_iter()
        .filter(|path| {
            path.extension()
                .map(|ext| ext.to_string_lossy().to_lowercase())
                .is_some_and(|ext| extensions.iter().any(|wanted| *wanted == ext))
        })
        .collect();
    found.sort();
    // A kind is every file of that kind: «انقل الصور» is the pictures in this folder, and «كل»,
    // «كلها» and «جميع» say the same thing in other words, so all of them are the plan. A rename
    // is the one that stays a single file: one new name over several files is a guess at what the
    // person meant, and the card cannot show which one wins.
    if kind == ActionKind::RenameFile {
        return (found.len() == 1).then_some(found);
    }
    (!found.is_empty()).then_some(found)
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
    use atheer_smart_assist::reader::{folder_is_asked_for, mentions_the_shelf};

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
