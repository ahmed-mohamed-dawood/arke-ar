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
use atheer_smart_assist::local::{
    LocalReader, Picked, Selection, only_picked, picked_against_kind, picked_or_all,
    says_everything,
};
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
    fn read(&self, text: &str, at: &Selection<'_>) -> Option<Plan> {
        let plan = self.read_the_sentence(text, at)?;
        // The sentence named a kind and the person picked some of it, not all of it: the card
        // would carry the folder's whole list while the screen says two rows are picked. The page
        // asks which was meant instead of choosing for them, and a question is not a plan.
        if picked_against_kind(&plan, at.chosen) && !says_everything(text) {
            return None;
        }
        Some(plan)
    }
}

impl Basit {
    /// The plan the sentence makes on its own, before the picked rows are weighed against it: the
    /// one reading the page, the question and the answer all share, so the question cannot be
    /// asked about a sentence that would not have made this plan.
    fn read_the_sentence(&self, text: &str, at: &Selection<'_>) -> Option<Plan> {
        let folder = at.folder;
        let host = at.host;
        // A rename the sentence gives in its own words: the tables read the verb and not the name
        // («خلي اسم الملف تقرير 2027» comes back with no target and no name), so the name is read
        // here, off the folder the person is looking at.
        match rename_asked(text, folder, host) {
            Rename::Plan(plan) => return Some(plan),
            // A rename that gives the new name and not the file is the page's question, never the
            // grammar's: the grammar glues the old name to the new one, and a glued name is not a
            // rename.
            Rename::Ask { .. } => return None,
            Rename::NotMine => {}
        }
        // The order is `atheer_smart_assist::reader`, the same one `read_eval` measures: one copy,
        // so a measurement cannot describe an order the app no longer reads.
        match atheer_smart_assist::reader::read_stage(&self.parser, text, at) {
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
    pub(crate) fn question(&self, text: &str, at: &Selection<'_>) -> Option<Question> {
        let folder = at.folder;
        let host = at.host;
        // The picked rows and the kind disagree: that is the question, and the sentence itself was
        // understood, so nothing else is asked about it.
        if let Some(plan) = self.read_the_sentence(text, at) {
            return (picked_against_kind(&plan, at.chosen) && !says_everything(text))
                .then_some(Question::PickedOrAll);
        }
        // A rename the page reads itself: the name it gives is known, and the file it is about is
        // the one thing left.
        if let Rename::Ask { question, .. } = rename_asked(text, folder, host) {
            return Some(question);
        }
        match atheer_smart_assist::reader::read_stage(&self.parser, text, at) {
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

/// A sentence the reader understood and could not finish: the one answer it still needs, the words
/// that asked it, the folder they were said in, and the reading they made. The page keeps it until
/// an answer comes, so the answer continues that sentence instead of starting a new one.
#[derive(Clone, Debug)]
pub(crate) struct Pending {
    /// The sentence as it was typed.
    pub(crate) said: String,
    /// What it still needs.
    pub(crate) question: Question,
    /// The folder it was said in.
    pub(crate) folder: PathBuf,
    /// The rows the person had picked when it was said: «المنتقى» answers with these, so the page
    /// does not have to remember them until the answer comes.
    pub(crate) chosen: Vec<PathBuf>,
    /// The reading it made: the files it named and the verb it asked for.
    pub(crate) ir: Ir,
}

/// What a line typed while a question is waiting turned out to be.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Reply {
    /// The question is dropped.
    Cancel,
    /// An order of its own: the waiting question is dropped and this one is read.
    Order,
    /// The answer to the question that is waiting.
    Answer,
}

/// The words that drop a waiting question.
const CANCEL_WORDS: [&str; 12] = [
    "الغاء",
    "إلغاء",
    "الغي",
    "الغيه",
    "كنسل",
    "كانسل",
    "cancel",
    "لا خلاص",
    "خلاص كده",
    "سيبه",
    "سيبها",
    "بلاش",
];

/// The verbs an order of its own starts with. An answer never starts with one — a folder is not
/// named «انقل» — so a line that does is a new thing to do, not the answer to an old question, and
/// the question it interrupts is dropped rather than mixed into it.
const ORDER_VERBS: [&str; 24] = [
    "انقل", "نقل", "انسخ", "نسخ", "امسح", "مسح", "احذف", "حذف", "فضي", "فضّي", "اعمل", "ضيف", "حط",
    "افتح", "غير", "غيّر", "خلي", "رتب", "فرز", "سمي", "بدل", "روح", "احول", "حول",
];

/// What a line typed while a question is waiting is: the answer, a cancellation, or an order of its
/// own. Pure.
pub(crate) fn reply(text: &str) -> Reply {
    let said = basit::norm(text);
    let said = said.trim();
    if said.is_empty() {
        return Reply::Answer;
    }
    if CANCEL_WORDS.iter().any(|word| said == *word) {
        return Reply::Cancel;
    }
    let first = said.split_whitespace().next().unwrap_or_default();
    if ORDER_VERBS.iter().any(|verb| first == *verb) {
        return Reply::Order;
    }
    Reply::Answer
}

/// What the answer to a waiting question became.
#[derive(Clone, Debug)]
pub(crate) enum Answered {
    /// The sentence is complete: this is the plan it makes.
    Plan(Plan),
    /// Still open, with the reason said in the page's own line.
    Still(Question),
}

impl Basit {
    /// The sentence the reader understood and could not finish, with the reading kept, or `None`
    /// when it finished (a plan), when it was not understood at all, or when what it is missing is
    /// not something one answer settles.
    pub(crate) fn pending(&self, text: &str, at: &Selection<'_>) -> Option<Pending> {
        let folder = at.folder;
        let host = at.host;
        // The page's own rename: the new name is kept, so the answer only says which file it is
        // about and the same rename completes.
        if let Rename::Ask { question, name } = rename_asked(text, folder, host) {
            let answerable = matches!(question, Question::Which | Question::NewName);
            if answerable && !name.is_empty() {
                return Some(Pending {
                    said: text.to_owned(),
                    question,
                    folder: folder.to_path_buf(),
                    chosen: at.chosen.to_vec(),
                    ir: Ir {
                        action: Some("rename".to_owned()),
                        exec_id: Some("rename_file".to_owned()),
                        exec_kind: Some("plan".to_owned()),
                        name: Some(("named".to_owned(), name)),
                        ..Ir::default()
                    },
                });
            }
            return None;
        }
        // A plan the picked rows disagree with is a question one answer settles, so it is kept
        // like the grammar's own: the sentence was understood, only the line differs.
        // `if let` and not `?`: a sentence with no plan of its own may still be a question the
        // grammar asked, and that one is kept below like any other.
        if let Some(plan) = self.read_the_sentence(text, at)
            && picked_against_kind(&plan, at.chosen)
            && !says_everything(text)
        {
            return Some(Pending {
                said: text.to_owned(),
                question: Question::PickedOrAll,
                folder: folder.to_path_buf(),
                chosen: at.chosen.to_vec(),
                ir: Ir::default(),
            });
        }
        let (question, ir) = match atheer_smart_assist::reader::read_stage(&self.parser, text, at) {
            atheer_smart_assist::reader::Reading::Grammar(Decision::Question(reason, ir)) => {
                (question_key(&reason), ir)
            }
            atheer_smart_assist::reader::Reading::Grammar(Decision::Full(ir)) => {
                (no_plan_reason(&ir, folder, host, text)?, ir)
            }
            _ => return None,
        };
        // A question one answer cannot settle is said in words and left there: asking for a line
        // that would only bring the same question back is worse than saying nothing.
        matches!(
            question,
            Question::Which
                | Question::Where
                | Question::NoWhere
                | Question::NewName
                | Question::PickedOrAll
        )
        .then(|| Pending {
            said: text.to_owned(),
            question,
            folder: folder.to_path_buf(),
            chosen: at.chosen.to_vec(),
            ir,
        })
    }

    /// The answer to a waiting question: the sentence completed, or the question still open with
    /// the reason it is. The files are the ones the first sentence named; the answer fills the one
    /// thing it left out, and nothing else.
    pub(crate) fn answer(&self, pending: &Pending, said: &str, host: &dyn Host) -> Answered {
        let folder = pending.folder.as_path();
        let kind = kind_of(&pending.ir);
        match pending.question {
            Question::Where | Question::NoWhere => {
                // The question is where to put things, so the sentence is a move whatever the
                // reading called the action: the destination is the one thing it left out.
                let kind = kind.unwrap_or(ActionKind::MoveFile);
                // A folder in front of the person is there by the listing's own word, so the disk
                // is not asked about it a second time. A place the system names is asked for with
                // one stat before it is taken as a destination.
                let dest = match folder_named(folder, said, host) {
                    Some(local) => local,
                    None => {
                        let Some(place) = place_elsewhere(said, folder, host) else {
                            return Answered::Still(Question::NoWhere);
                        };
                        if !host.exists(&place) {
                            return Answered::Still(Question::NoWhere);
                        }
                        place
                    }
                };
                match plan_of(&pending.ir, kind, folder, host, Some(dest), None) {
                    Some(plan) => Answered::Plan(plan),
                    None => Answered::Still(Question::Which),
                }
            }
            Question::Which => {
                let Some(kind) = kind else {
                    return Answered::Still(Question::NotMine);
                };
                let Some(targets) = named_targets(said, folder, host) else {
                    return Answered::Still(Question::Which);
                };
                let name = match kind {
                    ActionKind::RenameFile => match named(&pending.ir) {
                        Some(name) => Some(name.to_owned()),
                        None => return Answered::Still(Question::NewName),
                    },
                    _ => None,
                };
                match plan_of_targets(kind, &targets, None, name, folder, host) {
                    Some(plan) => Answered::Plan(plan),
                    None => Answered::Still(Question::Which),
                }
            }
            Question::NewName => {
                let Some(kind) = kind else {
                    return Answered::Still(Question::NotMine);
                };
                if kind != ActionKind::RenameFile {
                    return Answered::Still(Question::NotMine);
                }
                let Some(targets) = files_for(&pending.ir, folder, kind, host) else {
                    return Answered::Still(Question::Which);
                };
                let Some(target) = targets.first() else {
                    return Answered::Still(Question::Which);
                };
                let name = with_extension(said.trim(), target);
                if name.is_empty() {
                    return Answered::Still(Question::NewName);
                }
                match plan_of_targets(kind, &targets, None, Some(name), folder, host) {
                    Some(plan) => Answered::Plan(plan),
                    None => Answered::Still(Question::NewName),
                }
            }
            Question::PickedOrAll => {
                let Some(choice) = picked_or_all(said) else {
                    return Answered::Still(Question::PickedOrAll);
                };
                // The sentence is read again as it was said: the answer only decides which of its
                // two readings the card carries, the folder's whole kind or the picked rows.
                let at = Selection::with_chosen(folder, host, &pending.chosen);
                let Some(plan) = self.read_the_sentence(&pending.said, &at) else {
                    return Answered::Still(Question::Which);
                };
                match choice {
                    Picked::All => Answered::Plan(plan),
                    Picked::Only => match only_picked(&plan, &pending.chosen) {
                        Some(only) => Answered::Plan(only),
                        None => Answered::Still(Question::Which),
                    },
                }
            }
            other => Answered::Still(other),
        }
    }
}

/// The kind of change a reading asks for, when it is one this page carries out.
fn kind_of(ir: &Ir) -> Option<ActionKind> {
    match ir.exec_id.as_deref() {
        Some("move_file") => Some(ActionKind::MoveFile),
        Some("move_to_trash") => Some(ActionKind::MoveToTrash),
        Some("rename_file") => Some(ActionKind::RenameFile),
        Some("create_folder") => Some(ActionKind::CreateFolder),
        _ => None,
    }
}

/// Where an answer says to put things when the folder in front of the person does not hold one of
/// that name: a folder this one holds whose name the sentence says, then a place the system knows
/// (the desktop, the pictures), then a folder on this PC with that name. `None` when it names no
/// place this PC has.
fn place_elsewhere(said: &str, folder: &Path, host: &dyn Host) -> Option<PathBuf> {
    if let Some(local) = folder_in_front(folder, said, host) {
        return Some(local);
    }
    if let Some(place) = host.place(said) {
        return Some(place);
    }
    atheer_smart_assist::registry::place_named(said, folder)
}

/// The plan a reading makes once its one missing piece is filled.
fn plan_of(
    ir: &Ir,
    kind: ActionKind,
    folder: &Path,
    host: &dyn Host,
    to: Option<PathBuf>,
    name: Option<String>,
) -> Option<Plan> {
    let targets = files_for(ir, folder, kind, host).or_else(|| {
        // The word the sentence named is the place it is going to, not a file: «انقل الصور» names
        // the pictures by kind and «الصور» says where they go. Read again without it, so the kind
        // is what picks the files.
        files_for(
            &Ir {
                name: None,
                ..ir.clone()
            },
            folder,
            kind,
            host,
        )
    })?;
    plan_of_targets(kind, &targets, to, name, folder, host)
}

/// The rows those files make with the destination or the new name the answer gave.
fn plan_of_targets(
    kind: ActionKind,
    targets: &[PathBuf],
    to: Option<PathBuf>,
    name: Option<String>,
    folder: &Path,
    host: &dyn Host,
) -> Option<Plan> {
    if targets.is_empty() {
        return None;
    }
    let mut items = Vec::new();
    for path in targets {
        let action = match kind {
            ActionKind::MoveFile => Action {
                kind,
                path: path.clone(),
                to: to.clone(),
                name: None,
            },
            ActionKind::RenameFile => Action {
                kind,
                path: path.clone(),
                to: None,
                // The extension of the file it is about, kept: a rename that drops ".txt" is a
                // different file to every program that opens it.
                name: name.clone().map(|name| with_extension(&name, path)),
            },
            _ => Action {
                kind,
                path: path.clone(),
                to: None,
                name: None,
            },
        };
        items.push(item(action));
    }
    Some(Plan {
        summary: String::new(),
        items,
        folder: Some(folder.to_path_buf()),
        shelf_count: Some(host.shelf_count()),
        ..Plan::default()
    })
}

/// The files an answer names: the one whose own name it says, or the one whose name it is part of.
/// Several is not a guess this reader makes: the question is asked again instead.
fn named_targets(said: &str, folder: &Path, host: &dyn Host) -> Option<Vec<PathBuf>> {
    let wanted = basit::norm(said);
    if wanted.is_empty() {
        return None;
    }
    let listing = host.listing();
    let exact: Vec<PathBuf> = listing
        .entries
        .iter()
        .filter(|entry| !entry.folder)
        .filter(|entry| basit::norm(&entry.name) == wanted)
        .map(|entry| folder.join(&entry.name))
        .collect();
    if exact.len() == 1 {
        return Some(exact);
    }
    if !exact.is_empty() {
        return None;
    }
    let found: Vec<PathBuf> = listing
        .entries
        .iter()
        .filter(|entry| !entry.folder)
        .filter(|entry| {
            let own = basit::norm(&entry.name);
            !own.is_empty() && (own.contains(&wanted) || wanted.contains(&own))
        })
        .map(|entry| folder.join(&entry.name))
        .collect();
    (found.len() == 1).then_some(found)
}

/// `name` with the extension of `target`: a rename that drops ".txt" is a different file to every
/// program that opens it.
fn with_extension(name: &str, target: &Path) -> String {
    if name.is_empty() {
        return String::new();
    }
    let ext = target
        .extension()
        .map(|ext| ext.to_string_lossy().into_owned())
        .unwrap_or_default();
    if ext.is_empty() || Path::new(name).extension().is_some() {
        return name.to_owned();
    }
    format!("{name}.{ext}")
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
    /// The sentence named a kind and the person picked some of it, not all of it: the picked rows,
    /// or everything of that kind.
    PickedOrAll,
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
            Self::PickedOrAll => "basit.q_picked_or_all",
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
    // A move or a copy with nowhere to go is not a plan: the card would read "to" and then the
    // file, with the destination missing.
    if items.iter().any(|item| {
        matches!(
            item.action.kind,
            ActionKind::MoveFile | ActionKind::CopyFile
        ) && item.action.to.is_none()
    }) {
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
        // Copy: the original stays where it is and the rows are the copies, in the destination the
        // sentence named. It is a change to files like a move, so it is built the same way.
        Some("copy_file") => ActionKind::CopyFile,
        // A name the app has no arm for is not a plan it can build.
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
            ActionKind::MoveFile | ActionKind::CopyFile => Action {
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

/// What a sentence about a rename turned out to be.
enum Rename {
    /// Not a rename this reader reads: the grammar's own path has it.
    NotMine,
    /// One file, renamed to the name the sentence gave.
    Plan(Plan),
    /// Which file, and the name it is to take: the sentence named the name and not the file, and
    /// the folder holds more than one it could be.
    Ask { question: Question, name: String },
}

/// «خلي اسم الملف تقرير 2027» and «غير اسم الملف اللي اسمه تقرير 2026 إلى تقرير 2027»: a rename the
/// sentence gives in its own words.
///
/// The name the sentence gives is the whole new name: the old one is replaced, never glued to it
/// («تقرير 2026» renamed to «تقرير 2027» is «تقرير 2027.txt», not «تقرير 2026 2027.txt»), and the
/// extension is kept, because a rename that drops ".txt" is a different file to every program that
/// opens it. When the sentence names no file, or names one the folder does not settle, the page
/// asks which, and the answer completes the same rename with the same new name.
fn rename_asked(text: &str, folder: &Path, host: &dyn Host) -> Rename {
    const VERBS: [&str; 6] = ["خلي", "غير", "سمي", "سميه", "سميها", "بدل"];
    const OBJECTS: [&str; 4] = ["اسم", "الاسم", "اسمه", "اسمها"];
    const FILLER: [&str; 9] = [
        "الملف",
        "ملف",
        "الملفات",
        "الملفين",
        "اللي",
        "الذي",
        "اسمه",
        "اسمها",
        "اسم",
    ];
    // «إلى» comes back from the normaliser as «الي», so the marker is listed in both shapes.
    const TO: [&str; 5] = ["الى", "إلى", "الي", "لـ", "ل"];
    let said = basit::norm(text);
    let words: Vec<&str> = said.split_whitespace().collect();
    let Some(verb) = words.iter().position(|word| VERBS.contains(word)) else {
        return Rename::NotMine;
    };
    let after: Vec<&str> = words[verb + 1..].to_vec();
    if !after.iter().any(|word| OBJECTS.contains(word)) {
        return Rename::NotMine;
    }
    let (source, new_name) = split_rename(&after, &FILLER, &TO);
    if new_name.is_empty() {
        return Rename::NotMine;
    }
    let listing = host.listing();
    let files: Vec<(PathBuf, String, String)> = listing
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
            (!stem.is_empty()).then(|| (folder.join(&entry.name), stem, ext))
        })
        .collect();
    let wanted = basit::norm(&source.join(" "));
    let found: Vec<(PathBuf, String, String)> = if wanted.is_empty() {
        // No file named: the one whose own name the new name is made of («تقرير» in
        // «تقرير 2027»), and a folder holding one file has no other to mean.
        let by_stem: Vec<_> = files
            .iter()
            .filter(|(_, stem, _)| new_name.contains(stem.as_str()))
            .cloned()
            .collect();
        if by_stem.len() == 1 {
            by_stem
        } else if files.len() == 1 {
            files.clone()
        } else {
            return Rename::Ask {
                question: Question::Which,
                name: new_name,
            };
        }
    } else {
        let exact: Vec<_> = files
            .iter()
            .filter(|(path, stem, _)| {
                let own = path
                    .file_name()
                    .map(|name| basit::norm(&name.to_string_lossy()))
                    .unwrap_or_default();
                own == wanted || *stem == wanted
            })
            .cloned()
            .collect();
        if exact.len() == 1 {
            exact
        } else if !exact.is_empty() {
            return Rename::Ask {
                question: Question::Which,
                name: new_name,
            };
        } else {
            let near: Vec<_> = files
                .iter()
                .filter(|(_, stem, _)| {
                    stem.contains(wanted.as_str()) || wanted.contains(stem.as_str())
                })
                .cloned()
                .collect();
            match near.len() {
                1 => near,
                0 => {
                    return Rename::Ask {
                        question: Question::NoFiles,
                        name: new_name,
                    };
                }
                _ => {
                    return Rename::Ask {
                        question: Question::Which,
                        name: new_name,
                    };
                }
            }
        }
    };
    let Some((path, _, ext)) = found.first() else {
        return Rename::Ask {
            question: Question::Which,
            name: new_name,
        };
    };
    let name = if ext.is_empty() {
        new_name
    } else {
        format!("{new_name}.{ext}")
    };
    Rename::Plan(Plan {
        summary: String::new(),
        items: vec![item(Action {
            kind: ActionKind::RenameFile,
            path: path.clone(),
            to: None,
            name: Some(name),
        })],
        folder: Some(folder.to_path_buf()),
        shelf_count: Some(host.shelf_count()),
        ..Plan::default()
    })
}

/// The two halves of a rename: the file it names (when it names one) and the name it gives.
fn split_rename<'a>(after: &[&'a str], filler: &[&str], to: &[&str]) -> (Vec<&'a str>, String) {
    // «... إلى Y»: everything after the marker is the new name.
    if let Some(at) = after.iter().position(|word| to.contains(word))
        && at + 1 < after.len()
    {
        let source: Vec<&str> = after[..at]
            .iter()
            .copied()
            .filter(|word| !filler.contains(word))
            .collect();
        return (source, after[at + 1..].join(" ").trim().to_owned());
    }
    // «خلي X اسمه Y»: the marker is «اسمه» itself.
    if let Some(at) = after
        .iter()
        .position(|word| *word == "اسمه" || *word == "اسمها")
        && at + 1 < after.len()
    {
        let source: Vec<&str> = after[..at]
            .iter()
            .copied()
            .filter(|word| !filler.contains(word))
            .collect();
        return (source, after[at + 1..].join(" ").trim().to_owned());
    }
    // «خلي اسم الملف Y»: no file named, and the rest is the name.
    let name: Vec<&str> = after
        .iter()
        .copied()
        .skip_while(|word| filler.contains(word))
        .collect();
    (Vec::new(), name.join(" ").trim().to_owned())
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
            // The place the system itself names: a desktop Windows moved into OneDrive is not
            // `%USERPROFILE%\Desktop`, and the app asks the shell where it really is.
            if let Some(place) = host.place(name) {
                return Some(place);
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

/// The page's sentences against a real folder on a real disk: the plan it makes is carried out
/// here by hand (the explorer's queue does it in the app), and the disk is asked afterwards whether
/// the file is where the card said and gone from where it was. These run everywhere, Linux
/// included, because nothing here is a Windows path or a fake file system.
#[cfg(test)]
mod slot_tests {
    use super::*;
    use atheer_smart_assist::host::{Filter, Found, Listed, Listing};

    /// A host that reads one real folder.
    struct Dir(PathBuf);

    impl Host for Dir {
        fn listing(&self) -> Listing {
            let mut entries = Vec::new();
            if let Ok(read) = std::fs::read_dir(&self.0) {
                for entry in read.flatten() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    let folder = entry.path().is_dir();
                    let ext = Path::new(&name)
                        .extension()
                        .map(|ext| ext.to_string_lossy().to_lowercase())
                        .unwrap_or_default();
                    entries.push(Listed {
                        name,
                        folder,
                        size: 0,
                        changed: String::new(),
                        ext,
                    });
                }
            }
            entries.sort_by(|a, b| a.name.cmp(&b.name));
            Listing {
                entries,
                folder: Some(self.0.clone()),
                ..Listing::default()
            }
        }

        fn search(&self, _filter: &Filter) -> Vec<Found> {
            Vec::new()
        }

        fn stage(&self, _paths: &[PathBuf]) -> usize {
            0
        }

        fn exists(&self, path: &Path) -> bool {
            path.exists()
        }
    }

    /// A folder of its own for one test, removed when it goes.
    fn folder() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let path = dir.path().to_path_buf();
        (dir, path)
    }

    /// «خلي اسم الملف تقرير 2027»: the whole stem is replaced and the extension stays, and the file
    /// really is at the new name afterwards, with the old one gone.
    #[test]
    fn a_rename_replaces_the_whole_name_on_a_real_disk() {
        let (_keep, at) = folder();
        let before = at.join("تقرير 2026.txt");
        std::fs::write(&before, b"x").expect("the file");
        let host = Dir(at.clone());
        let reader = Basit::embedded();

        let plan = reader
            .read("خلي اسم الملف تقرير 2027", &Selection::new(&at, &host))
            .unwrap_or_else(|| {
                eprintln!("slot_tests: no rename plan in {at:?}");
                panic!("a plan")
            });
        let action = &plan.items[0].action;
        eprintln!(
            "slot_tests rename: path={:?} name={:?}",
            action.path, action.name
        );
        assert_eq!(
            action.name.as_deref(),
            Some("تقرير 2027.txt"),
            "the new name is the whole name, with the old extension"
        );

        let after = action
            .path
            .parent()
            .unwrap()
            .join(action.name.clone().unwrap());
        std::fs::rename(&action.path, &after).expect("the rename the card promised");
        assert!(after.exists(), "the file is at the new name");
        assert!(!before.exists(), "and gone from the old one");
    }

    /// «غير اسم الملف اللي اسمه تقرير 2026 إلى تقرير 2027»: the file is named in the sentence and
    /// the name after «إلى» replaces its stem whole.
    #[test]
    fn a_rename_names_the_file_and_the_name_on_a_real_disk() {
        let (_keep, at) = folder();
        let before = at.join("تقرير 2026.txt");
        std::fs::write(&before, b"x").expect("the file");
        std::fs::write(at.join("صور.txt"), b"y").expect("the other file");
        let host = Dir(at.clone());
        let reader = Basit::embedded();

        let plan = reader
            .read(
                "غير اسم الملف اللي اسمه تقرير 2026 إلى تقرير 2027",
                &Selection::new(&at, &host),
            )
            .expect("a plan");
        assert_eq!(plan.items.len(), 1, "the one file the sentence named");
        let action = &plan.items[0].action;
        assert_eq!(action.path, before, "the file it is about");
        assert_eq!(action.name.as_deref(), Some("تقرير 2027.txt"));
    }

    /// «انسخ الصور لمشروع»: the pictures are copied into the folder the sentence named and the
    /// originals stay where they are. Before this, `copy_file` was a kind the plan had and nothing
    /// produced, so the row could never appear on a card.
    #[test]
    fn a_copy_names_the_pictures_and_the_folder_they_go_to() {
        let (_keep, at) = folder();
        std::fs::create_dir(at.join("مشروع")).expect("the destination folder");
        let picture = at.join("صورة.png");
        std::fs::write(&picture, b"x").expect("the picture");
        std::fs::write(at.join("تقرير.txt"), b"y").expect("a file the copy is not about");
        let host = Dir(at.clone());
        let reader = Basit::embedded();

        let plan = reader
            .read("انسخ الصور لمشروع", &Selection::new(&at, &host))
            .expect("a plan");
        assert_eq!(plan.items.len(), 1, "the one picture in the folder");
        let action = &plan.items[0].action;
        assert_eq!(action.kind, ActionKind::CopyFile, "a copy, not a move");
        assert_eq!(action.path, picture, "the file the sentence is about");
        let to = action
            .to
            .as_ref()
            .and_then(|to| to.file_name())
            .map(|name| name.to_string_lossy().into_owned());
        assert_eq!(
            to.as_deref(),
            Some("مشروع"),
            "the folder the sentence named"
        );
        assert!(
            action.path.exists(),
            "a copy leaves the original where it is"
        );
    }

    /// «انسخ تقرير.txt لمشروع»: the sentence any person would write — one file named, a folder in
    /// front of them as the destination. The grammar reads it as `copy_file` with the file's name
    /// (`free`) and `folder.المشروع` as the place, and the card is the copy of that one file.
    #[test]
    fn a_copy_of_a_named_file_lands_in_the_folder_the_sentence_names() {
        let (_keep, at) = folder();
        std::fs::create_dir(at.join("المشروع")).expect("the destination folder");
        let report = at.join("تقرير.txt");
        std::fs::write(&report, b"x").expect("the file");
        std::fs::write(at.join("صور.txt"), b"y").expect("a file the copy is not about");
        let host = Dir(at.clone());
        let reader = Basit::embedded();

        let plan = reader
            .read("انسخ تقرير.txt لمشروع", &Selection::new(&at, &host))
            .expect("a plan");
        assert_eq!(plan.items.len(), 1, "the one file the sentence named");
        let action = &plan.items[0].action;
        assert_eq!(action.kind, ActionKind::CopyFile, "a copy, not a move");
        assert_eq!(action.path, report, "the file it names");
        assert!(
            action.to.is_some(),
            "the folder it named is the destination, not a copy with nowhere to go"
        );
    }

    /// «انقل الصور» then «الصور»: the answer finishes the sentence the question was asked about, and
    /// the pictures really move into that folder.
    #[test]
    fn an_answer_finishes_the_move_on_a_real_disk() {
        let (_keep, at) = folder();
        let pictures = at.join("الصور");
        std::fs::create_dir(&pictures).expect("the folder");
        for name in ["a.jpg", "b.png"] {
            std::fs::write(at.join(name), b"x").expect("a picture");
        }
        std::fs::write(at.join("تقرير.txt"), b"y").expect("not a picture");
        let host = Dir(at.clone());
        let reader = Basit::embedded();

        // The sentence names no destination: the page asks, and keeps what it read.
        assert!(
            reader
                .read("انقل الصور", &Selection::new(&at, &host))
                .is_none(),
            "a move with nowhere to go is not a plan"
        );
        let waiting = reader
            .pending("انقل الصور", &Selection::new(&at, &host))
            .expect("a question");
        assert_eq!(waiting.question, Question::Where);

        let answered = reader.answer(&waiting, "الصور", &host);
        let Answered::Plan(plan) = answered else {
            eprintln!(
                "slot_tests answer: {answered:?} question={:?} pictures={pictures:?}",
                waiting.question
            );
            panic!("slot_tests: the answer finishes the sentence");
        };
        assert_eq!(plan.items.len(), 2, "the pictures the first sentence named");
        for item in &plan.items {
            assert_eq!(item.action.to.as_deref(), Some(pictures.as_path()));
        }

        // What the explorer's queue does with the rows, done here on the real disk.
        for item in &plan.items {
            let dest = item
                .action
                .to
                .clone()
                .unwrap()
                .join(item.action.path.file_name().unwrap());
            std::fs::rename(&item.action.path, &dest).expect("the move the card promised");
            assert!(
                dest.exists(),
                "the picture is in the folder the answer named"
            );
            assert!(!item.action.path.exists(), "and gone from where it was");
        }
    }

    /// «إلغاء» and a whole order of its own both drop the question that is waiting.
    #[test]
    fn a_question_is_dropped_by_cancel_and_by_a_new_order() {
        assert_eq!(reply("كنسل"), Reply::Cancel);
        assert_eq!(reply("إلغاء"), Reply::Cancel);
        assert_eq!(reply("فضي الرف"), Reply::Order);
        assert_eq!(reply("الصور"), Reply::Answer);
        assert_eq!(reply("المشاريع"), Reply::Answer);
    }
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
