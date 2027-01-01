// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The preview card's data: a batch of changes, checked, with the conflicts named.
//!
//! `propose_changes` never touches the disk. Its arguments become a [`Plan`]: every path through
//! the gate, every command through the mode, every clash with what is already there marked so the
//! card can say "skip it" or "number it". What runs is the ticked items, in the plan's order, as
//! one batch in Atheer's own operations queue — which is what makes one Undo enough.

use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::safety::{Gate, Refusal};
use crate::settings::Lang;

/// The commands. `move_to_trash` is the one the user may switch off in Safe Actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    /// Makes a folder: the parent is where it goes, the name is what it is called.
    CreateFolder,
    /// Makes an empty file: `path` is the file itself. Nothing is written into it, and nothing
    /// that is already there is touched — a name that is taken is a clash like any other.
    CreateFile,
    /// Moves a file or a folder into another folder.
    MoveFile,
    /// Renames in place: the same folder, a new name.
    RenameFile,
    /// Sends to the Recycle Bin. The one command a user may switch off in Safe Actions.
    MoveToTrash,
    /// Copies a file or a folder into another folder. The original stays where it is, which is
    /// what separates it from a move.
    CopyFile,
    /// Puts files on the shelf: a list to work on, not a change to any of them. Undoing it takes
    /// them off the shelf and touches no file.
    AddToShelf,
    /// Takes one thing off the shelf. The file stays where it is.
    RemoveFromShelf,
    /// Empties the shelf. Not one file is touched: the list is the only thing cleared.
    ClearShelf,
    /// Opens a folder in the pane. A place to look at, not a change to anything.
    OpenFolder,
    /// Goes back to the folder before this one. History's, not the disk's.
    GoBack,
    /// Runs a Windows shell verb on a path: print, share, compress, extract, open with. The verb
    /// is in `name`; the system runs it, exactly as the context menu's own item would.
    ShellVerb,
    /// Runs one of the app's own commands by name (preview, properties, hidden files, a new
    /// folder). The command is in `name`; the app dispatches it exactly as its menu does.
    RunCommand,
}

impl ActionKind {
    /// The name the model and the settings file use for it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CreateFolder => "create_folder",
            Self::CreateFile => "create_file",
            Self::MoveFile => "move_file",
            Self::RenameFile => "rename_file",
            Self::MoveToTrash => "move_to_trash",
            Self::CopyFile => "copy_file",
            Self::AddToShelf => "add_to_shelf",
            Self::RemoveFromShelf => "remove_from_shelf",
            Self::ClearShelf => "clear_shelf",
            Self::OpenFolder => "open_folder",
            Self::GoBack => "go_back",
            Self::RunCommand => "run_command",
            Self::ShellVerb => "shell_verb",
        }
    }

    /// Whether the card must ask about this command in a step of its own, whatever it is asked to
    /// do. The bin takes a file out of its folder, and the app cannot promise what a program the
    /// shell verb starts will do with it — so those two are never one tick away from running.
    ///
    /// The other kinds are not safe by being in this list's absence: a plan can be bigger than the
    /// sentence sounds, and that is read from the whole plan in [`Plan::confirmation`], not here.
    pub fn always_confirms(self) -> bool {
        matches!(self, Self::MoveToTrash | Self::ShellVerb)
    }

    /// Whether a plan of this command can be bigger than the sentence sounds, and so asks about
    /// itself only when the batch is: a move that names one file and lands in another drive, or an
    /// emptied shelf of three. The deciding is [`Plan::big_reason`]'s; this is the same set read
    /// from the outside, so a tool that has no plan to look at cannot count a different set than
    /// the gate does. A test holds the two together.
    pub fn can_be_big(self) -> bool {
        matches!(self, Self::ClearShelf | Self::MoveFile)
    }

    /// Whether this command touches a file for good: it asks every time, or it asks when the plan
    /// is bigger than the sentence. **The one definition.** [`Plan::confirmation`] reads it, and so
    /// does everything that measures a model (`route_eval --dump-tiers`, and through it the Python
    /// tools): a second copy of this list is how a candidate looks safe to one tool and dangerous
    /// to the other.
    pub fn destructive(self) -> bool {
        self.always_confirms() || self.can_be_big()
    }

    /// Every command, in the order they are written above.
    pub const ALL: [Self; 13] = [
        Self::CreateFolder,
        Self::CreateFile,
        Self::MoveFile,
        Self::RenameFile,
        Self::MoveToTrash,
        Self::CopyFile,
        Self::AddToShelf,
        Self::RemoveFromShelf,
        Self::ClearShelf,
        Self::OpenFolder,
        Self::GoBack,
        Self::RunCommand,
        Self::ShellVerb,
    ];

    /// The command a tool argument names, or `None` for one that doesn't exist.
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == name)
    }
}

impl fmt::Display for ActionKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Action {
    /// Which command it is.
    pub kind: ActionKind,
    /// The file or folder it acts on.
    pub path: PathBuf,
    /// `move_file`'s destination folder (or full new path).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<PathBuf>,
    /// `rename_file`'s new name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// How a name that is already taken is handled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnClash {
    /// Leave the item out.
    #[default]
    Skip,
    /// Add " (1)", " (2)" until the name is free.
    Number,
}

/// What a clash is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clash {
    /// Where it should end up: a folder for a move, a name for a rename.
    pub target: PathBuf,
    /// The name the user picked when the target was taken: "keep both" or "replace".
    pub resolved: Option<PathBuf>,
}

/// One row of the card.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanItem {
    /// The action as the card shows it.
    pub action: Action,
    /// Whether its checkbox is ticked.
    pub selected: bool,
    /// A name that is taken, when one is.
    pub clash: Option<Clash>,
    /// Why the item can't run at all (a refusal from the gate, a command the mode doesn't allow).
    pub refused: Option<String>,
}

impl PlanItem {
    /// Whether ticking it would do something.
    pub fn runnable(&self) -> bool {
        self.selected
            && self.refused.is_none()
            && self
                .clash
                .as_ref()
                .is_none_or(|clash| clash.resolved.is_some())
    }

    /// Whether this row is one the card asks about in a step of its own. A refused row asks
    /// nothing: it cannot run at all.
    pub fn confirms(&self, plan: &Plan) -> bool {
        self.runnable() && (self.action.kind.always_confirms() || plan.asks_because_big(self))
    }
}

/// The batch the card shows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    /// One line saying what the batch does, in the model's own words.
    pub summary: String,
    /// The rows, in the order they run.
    pub items: Vec<PlanItem>,
    /// The places a search found, when there was more than one: the card shows them, and the next
    /// message picks one by its place in this list ("the second one", "the one in D").
    #[serde(default)]
    pub choices: Vec<PathBuf>,
    /// The folder the sentence was read in, when the caller knows it. A plan read from a sentence
    /// in a folder has one; a plan a tool handed over may not, and then "outside this folder"
    /// cannot be said of it — a plan is never called big for something nobody told it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<PathBuf>,
    /// How many things the shelf holds: the one plan whose size is the shelf's, not its own rows'.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shelf_count: Option<usize>,
}

/// Why a plan is bigger than the sentence that asked for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BigReason {
    /// More than one file moves: a sentence that names one and moves five is not the sentence.
    ManyFiles,
    /// The destination is outside the folder the sentence was read in.
    OutsideFolder,
    /// The destination is on another drive.
    OtherDrive,
    /// The destination is a place Windows lives in, not a place a person keeps files.
    SystemPlace,
    /// The shelf holds three or more, and emptying it loses the list they were working on.
    ShelfCount,
}

/// What the user must do before a plan runs: nothing, or a step of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Confirmation {
    /// The plan holds a command that asks every time, whatever it is asked to do.
    Always,
    /// The plan is bigger than the sentence sounds; the card says which way.
    Big(BigReason),
}

/// Why the arguments couldn't become a plan at all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanError {
    /// The model asked for a batch with nothing in it.
    NoActions,
    /// The gate refused an action; `at` is its place in the batch, counting from one.
    Refused {
        /// Its place in the batch, counting from zero.
        at: usize,
        /// What the gate said.
        why: Refusal,
    },
    /// The command is switched off in Settings.
    NotAllowed(ActionKind),
    /// An action that needs a destination has none.
    MissingTarget {
        /// Its place in the batch, counting from zero.
        at: usize,
    },
}

impl PlanError {
    /// The sentence the user reads, in the language the app is showing.
    pub fn text(&self, lang: Lang) -> String {
        if lang == Lang::En {
            return self.to_string();
        }
        match self {
            Self::NoActions => "الخطة مفيهاش أي فعل".to_owned(),
            Self::Refused { at, why } => format!("الفعل {} اترفض: {why}", at + 1),
            Self::NotAllowed(kind) => format!("{kind} متقفل من الإعدادات"),
            Self::MissingTarget { at } => format!("الفعل {} مالوش مسار", at + 1),
        }
    }
}

impl fmt::Display for PlanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoActions => f.write_str("the plan had no actions in it"),
            Self::Refused { at, why } => write!(f, "action {} was refused: {why}", at + 1),
            Self::NotAllowed(kind) => write!(f, "{kind} is switched off in Settings"),
            Self::MissingTarget { at } => write!(f, "action {} has no destination", at + 1),
        }
    }
}

impl std::error::Error for PlanError {}

/// Builds the plan from the tool's arguments. `exists` answers whether a path is taken, which the
/// app knows and a test fakes.
pub fn from_args(
    args: &Value,
    gate: &Gate,
    allows: impl Fn(ActionKind) -> bool,
    exists: impl Fn(&Path) -> bool,
    lang: Lang,
) -> Result<Plan, PlanError> {
    let summary = args
        .get("summary")
        .and_then(|summary| summary.as_str())
        .unwrap_or_default()
        .to_owned();
    let actions = args
        .get("actions")
        .and_then(|actions| actions.as_array())
        .ok_or(PlanError::NoActions)?;
    if actions.is_empty() {
        return Err(PlanError::NoActions);
    }
    let mut plan = Plan {
        summary,
        items: Vec::with_capacity(actions.len()),
        ..Plan::default()
    };
    // Two rows may aim at one name that isn't on the disk yet, so `exists` can't see it: the batch
    // has to remember what it has already claimed, or both would land on the same path.
    let mut claimed: Vec<PathBuf> = Vec::new();
    for (at, action) in actions.iter().enumerate() {
        let kind = action
            .get("op")
            .and_then(|op| op.as_str())
            .and_then(ActionKind::parse)
            .ok_or(PlanError::MissingTarget { at })?;
        let raw = action
            .get("path")
            .and_then(|path| path.as_str())
            .ok_or(PlanError::MissingTarget { at })?;
        let path = gate
            .check(Path::new(raw))
            .map_err(|why| PlanError::Refused { at, why })?;
        let to = action
            .get("to")
            .and_then(|to| to.as_str())
            .map(|to| {
                gate.check(Path::new(to))
                    .map_err(|why| PlanError::Refused { at, why })
            })
            .transpose()?;
        let name = action
            .get("name")
            .and_then(|name| name.as_str())
            .map(str::to_owned)
            .filter(|name| !name.trim().is_empty() && !name.contains(['\\', '/']));
        if matches!(kind, ActionKind::MoveFile | ActionKind::RenameFile)
            && to.is_none()
            && name.is_none()
        {
            return Err(PlanError::MissingTarget { at });
        }
        let allowed = allows(kind);
        let action = Action {
            kind,
            path,
            to,
            name,
        };
        let target = destination(&action);
        let clash = match (&target, allowed) {
            (Some(target), true) if exists(target) || claimed.iter().any(|had| had == target) => {
                Some(Clash {
                    target: target.clone(),
                    resolved: None,
                })
            }
            _ => None,
        };
        if allowed && let Some(target) = &target {
            claimed.push(target.clone());
        }
        plan.items.push(PlanItem {
            action,
            selected: allowed,
            clash,
            refused: (!allowed).then(|| PlanError::NotAllowed(kind).text(lang)),
        });
    }
    Ok(plan)
}

/// Whether a destination is a place Windows lives in, rather than a place a person keeps files.
/// The gate already refuses `C:\Windows`; this covers the rest, and the root of a drive, which is
/// never where a file is put on purpose.
fn system_place(path: &Path) -> bool {
    let text = path.to_string_lossy().to_lowercase().replace('/', "\\");
    text.starts_with(r"c:\windows")
        || text.starts_with(r"c:\program files")
        || text.starts_with(r"c:\programdata")
        || text.contains(r"\appdata\")
        || {
            let root = text.trim_end_matches('\\');
            root.len() == 2 && root.ends_with(':')
        }
}

/// Whether two paths sit on different drives. False when either has no drive letter to compare,
/// which is every relative path: a comparison that cannot be made is not a reason to ask.
fn other_drive(from: &Path, to: &Path) -> bool {
    let drive = |path: &Path| {
        let text = path.to_string_lossy().to_lowercase();
        let mut chars = text.chars();
        match (chars.next(), chars.next()) {
            (Some(letter), Some(':')) if letter.is_ascii_alphabetic() => Some(letter),
            _ => None,
        }
    };
    match (drive(from), drive(to)) {
        (Some(a), Some(b)) => a != b,
        _ => false,
    }
}

/// A path's parent and its own name, split on either separator.
///
/// `Path::parent` splits on the host's separator only, and these paths are Windows ones even when
/// the tests run on Linux; so the split is done on the text, where both `\\` and `/` count.
fn split_name(path: &Path) -> (PathBuf, Option<String>) {
    let text = path.to_string_lossy().into_owned();
    match text.rfind(['\\', '/']) {
        Some(at) => {
            let name = text[at + 1..].to_owned();
            (
                PathBuf::from(&text[..at]),
                (!name.is_empty()).then_some(name),
            )
        }
        None => (PathBuf::new(), (!text.is_empty()).then_some(text)),
    }
}

/// `parent` with `name` added, keeping the separator the parent already uses: these are Windows
/// paths even when the tests run elsewhere, and a path joined with the host's separator would be
/// a different string from the one the app will hand back (`C:\a/b` against `C:\a\b`), which
/// makes two rows aiming at one name look like two different names.
fn join_name(parent: &Path, name: &str) -> PathBuf {
    let text = parent.to_string_lossy();
    let text = text.trim_end_matches(['\\', '/']);
    if text.is_empty() {
        return PathBuf::from(name);
    }
    let sep = if text.contains('\\') { '\\' } else { '/' };
    PathBuf::from(format!("{text}{sep}{name}"))
}

/// Where an action would land, when that is a name something else may already have.
pub fn destination(action: &Action) -> Option<PathBuf> {
    match action.kind {
        ActionKind::CreateFolder | ActionKind::CreateFile => Some(action.path.clone()),
        ActionKind::RenameFile => {
            let name = action.name.as_deref()?;
            let (parent, _) = split_name(&action.path);
            Some(join_name(&parent, name))
        }
        ActionKind::MoveFile => match (&action.to, split_name(&action.path).1) {
            (Some(to), Some(file)) => {
                // A destination that is a folder keeps the file's name.
                Some(if to.extension().is_some() {
                    to.clone()
                } else {
                    join_name(to, &file)
                })
            }
            _ => None,
        },
        // A copy lands beside the original in the folder it is copied into, so it can clash the
        // same way a move does.
        ActionKind::CopyFile => match (&action.to, split_name(&action.path).1) {
            (Some(to), Some(file)) => Some(if to.extension().is_some() {
                to.clone()
            } else {
                join_name(to, &file)
            }),
            _ => None,
        },
        // A recycle changes nothing on the disk, and neither does anything the shelf does or a
        // folder opened to look at.
        ActionKind::MoveToTrash
        | ActionKind::AddToShelf
        | ActionKind::RemoveFromShelf
        | ActionKind::ClearShelf
        | ActionKind::OpenFolder
        | ActionKind::GoBack
        | ActionKind::RunCommand
        | ActionKind::ShellVerb => None,
    }
}

impl Plan {
    /// What the user must do before this plan runs, or `None` when one tick is enough.
    ///
    /// Read from the plan as a whole, which is why it is here and not on a kind: whether a move is
    /// "big" depends on how many rows it has and where they go, and neither is known until the
    /// batch is assembled.
    pub fn confirmation(&self) -> Option<Confirmation> {
        let rows: Vec<&PlanItem> = self.items.iter().filter(|item| item.runnable()).collect();
        if rows.iter().any(|item| item.action.kind.always_confirms()) {
            return Some(Confirmation::Always);
        }
        // A rename of two files or more is a batch, whatever made it: the card shows it first,
        // every time. One file the sentence named itself is still the plain rename of L0, and a
        // batch that runs on one tick is the rename nobody read before it happened.
        if rows
            .iter()
            .filter(|item| item.action.kind == ActionKind::RenameFile)
            .count()
            >= 2
        {
            return Some(Confirmation::Always);
        }
        rows.iter()
            .find_map(|item| self.big_reason(item))
            .map(Confirmation::Big)
    }

    /// Whether one more step is owed before anything runs.
    pub fn needs_confirmation(&self) -> bool {
        self.confirmation().is_some()
    }

    /// Why this row makes the plan bigger than the sentence sounds, when it does. A sentence that
    /// names one file and moves five, or that says "here" and lands in another drive, is not the
    /// sentence it sounded like — and that is a fact about the batch, not about the command.
    fn big_reason(&self, item: &PlanItem) -> Option<BigReason> {
        match item.action.kind {
            // Emptying a shelf of three is losing a list somebody was working on; one or two is
            // not worth a second step.
            // A shelf whose count the plan does not carry is a shelf we know nothing about, and
            // "nothing" is not "empty": an unknown count asks, because the alternative is emptying
            // a list somebody was working on without a second step.
            // Any item on the shelf is a list somebody was working on, so emptying it always takes
            // the second step — one item or three. Zero is a count and not losing anything.
            ActionKind::ClearShelf => {
                (self.shelf_count.map_or(true, |count| count >= 1)).then_some(BigReason::ShelfCount)
            }
            ActionKind::MoveFile => {
                let moving = self
                    .items
                    .iter()
                    .filter(|row| row.runnable() && row.action.kind == ActionKind::MoveFile)
                    .count();
                if moving > 1 {
                    return Some(BigReason::ManyFiles);
                }
                let to = item.action.to.as_deref()?;
                if system_place(to) {
                    return Some(BigReason::SystemPlace);
                }
                // A plan that does not know the folder it was read in cannot say "outside it", and
                // guessing would put a second step in front of every move.
                let folder = self.folder.as_deref()?;
                if other_drive(&item.action.path, to) {
                    return Some(BigReason::OtherDrive);
                }
                (!to.starts_with(folder)).then_some(BigReason::OutsideFolder)
            }
            _ => None,
        }
    }

    /// Whether this row is one of the rows that makes the plan big.
    fn asks_because_big(&self, item: &PlanItem) -> bool {
        item.runnable() && self.big_reason(item).is_some()
    }

    /// Ticks or unticks every runnable row at once (the card's "select all").
    pub fn select_all(&mut self, selected: bool) {
        for item in &mut self.items {
            if item.refused.is_none() {
                item.selected = selected;
            }
        }
    }

    /// Settles the clashes the way the card's dropdown says, and returns how many moved.
    pub fn resolve(&mut self, on_clash: OnClash, exists: impl Fn(&Path) -> bool) -> usize {
        let mut moved = 0;
        // What this batch has already settled on, so two numbered rows don't pick one name.
        let mut taken: Vec<PathBuf> = Vec::new();
        for item in &mut self.items {
            let Some(clash) = &item.clash else { continue };
            match on_clash {
                OnClash::Skip => {}
                OnClash::Number => {
                    let mut attempt = 1;
                    loop {
                        let candidate = numbered(&clash.target, attempt);
                        if !exists(&candidate) && !taken.iter().any(|had| had == &candidate) {
                            taken.push(candidate.clone());
                            item.clash = Some(Clash {
                                target: clash.target.clone(),
                                resolved: Some(candidate),
                            });
                            moved += 1;
                            break;
                        }
                        attempt += 1;
                        if attempt > 999 {
                            break;
                        }
                    }
                }
            }
        }
        moved
    }

    /// The rows that will run, in order.
    pub fn runnable(&self) -> Vec<&PlanItem> {
        self.items.iter().filter(|item| item.runnable()).collect()
    }

    /// The plan's one-line summary for the card, when the model didn't write one.
    pub fn title(&self) -> String {
        if self.summary.trim().is_empty() {
            format!("{} changes", self.items.len())
        } else {
            self.summary.clone()
        }
    }
}

/// "report.pdf" at attempt 1 is "report (1).pdf".
fn numbered(path: &Path, attempt: u32) -> PathBuf {
    let (parent, name) = split_name(path);
    let name = name.unwrap_or_default();
    let (stem, ext) = match name.rfind('.') {
        Some(at) if at > 0 => (name[..at].to_owned(), name[at..].to_owned()),
        _ => (name, String::new()),
    };
    parent.join(format!("{stem} ({attempt}){ext}"))
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test that cannot set up its own data should fail loudly, not return early"
)]
mod tests {
    use super::*;
    use crate::safety::Scope;

    /// One row of a plan, as a sentence would have made it.
    fn row(kind: ActionKind, path: &str) -> PlanItem {
        PlanItem {
            action: Action {
                kind,
                path: PathBuf::from(path),
                to: None,
                name: None,
            },
            selected: true,
            clash: None,
            refused: None,
        }
    }

    fn plan_of(items: Vec<PlanItem>) -> Plan {
        Plan {
            summary: String::new(),
            items,
            ..Plan::default()
        }
    }

    fn move_row(from: &str, to: &str) -> PlanItem {
        PlanItem {
            action: Action {
                kind: ActionKind::MoveFile,
                path: PathBuf::from(from),
                to: Some(PathBuf::from(to)),
                name: None,
            },
            selected: true,
            clash: None,
            refused: None,
        }
    }

    fn plan_in(folder: &str, items: Vec<PlanItem>) -> Plan {
        Plan {
            items,
            folder: Some(PathBuf::from(folder)),
            ..Plan::default()
        }
    }

    const HERE: &str = r"C:\Users\ahmed\Downloads";

    /// One set, and it is the gate's own: a rename is not destructive (the file is still there
    /// under a new name), and a copy is not either (the original never moves).
    #[test]
    fn the_destructive_set_is_the_gates_two_tiers_and_nothing_else() {
        let destructive: Vec<ActionKind> = ActionKind::ALL
            .into_iter()
            .filter(|kind| kind.destructive())
            .collect();
        assert_eq!(
            destructive,
            vec![
                ActionKind::MoveFile,
                ActionKind::MoveToTrash,
                ActionKind::ClearShelf,
                ActionKind::ShellVerb
            ]
        );
        for kind in ActionKind::ALL {
            assert!(
                !(kind.always_confirms() && kind.can_be_big()),
                "{kind} is in both tiers"
            );
        }
    }

    /// `can_be_big` is a claim about [`Plan::big_reason`], and this holds it to the claim: every
    /// kind it names can make a plan ask, and no kind it leaves out ever does. The plan here is
    /// built to be big for any command that could be (two rows, another drive, a shelf of five).
    #[test]
    fn can_be_big_is_what_big_reason_does() {
        for kind in ActionKind::ALL {
            let row = |name: &str| PlanItem {
                action: Action {
                    kind,
                    path: PathBuf::from(format!(r"C:\Users\ahmed\Downloads\{name}.txt")),
                    to: Some(PathBuf::from(r"D:\backup")),
                    name: Some(name.to_string()),
                },
                selected: true,
                clash: None,
                refused: None,
            };
            let mut plan = plan_in(HERE, vec![row("a"), row("b")]);
            plan.shelf_count = Some(5);
            let asks = plan
                .items
                .iter()
                .any(|item| plan.big_reason(item).is_some());
            assert_eq!(asks, kind.can_be_big(), "{kind}");
        }
    }

    #[test]
    fn a_move_inside_the_folder_asks_nothing() {
        let plan = plan_in(
            HERE,
            vec![move_row(r"C:\Users\ahmed\Downloads\a.txt", HERE)],
        );
        assert_eq!(plan.confirmation(), None);
    }

    #[test]
    fn a_move_out_of_the_folder_asks() {
        let plan = plan_in(
            HERE,
            vec![move_row(
                r"C:\Users\ahmed\Downloads\a.txt",
                r"C:\Users\ahmed\Desktop",
            )],
        );
        assert_eq!(
            plan.confirmation(),
            Some(Confirmation::Big(BigReason::OutsideFolder))
        );
    }

    #[test]
    fn more_than_one_file_moved_at_once_asks() {
        let plan = plan_in(
            HERE,
            vec![
                move_row(r"C:\Users\ahmed\Downloads\a.txt", HERE),
                move_row(r"C:\Users\ahmed\Downloads\b.txt", HERE),
            ],
        );
        assert_eq!(
            plan.confirmation(),
            Some(Confirmation::Big(BigReason::ManyFiles))
        );
        // Every row of the batch is in the batch that was confirmed.
        assert!(plan.items.iter().all(|row| row.confirms(&plan)));
    }

    #[test]
    fn a_move_to_another_drive_asks() {
        let plan = plan_in(
            HERE,
            vec![move_row(r"C:\Users\ahmed\Downloads\a.txt", r"D:\backup")],
        );
        assert_eq!(
            plan.confirmation(),
            Some(Confirmation::Big(BigReason::OtherDrive))
        );
    }

    #[test]
    fn a_move_into_a_place_windows_lives_in_asks() {
        for to in [
            r"C:\Program Files\Atheer",
            r"C:\ProgramData\Atheer",
            r"C:\Users\ahmed\AppData\Roaming\Atheer",
            r"C:\",
        ] {
            let plan = plan_in(HERE, vec![move_row(r"C:\Users\ahmed\Downloads\a.txt", to)]);
            assert_eq!(
                plan.confirmation(),
                Some(Confirmation::Big(BigReason::SystemPlace)),
                "{to}"
            );
        }
    }

    #[test]
    fn a_move_from_a_plan_that_does_not_know_its_folder_asks_nothing_extra() {
        // A plan handed over by a tool may not say where it was read. Guessing "outside" would put
        // a second step in front of every move; not guessing puts it in front of none.
        let plan = Plan {
            items: vec![move_row(
                r"C:\Users\ahmed\Downloads\a.txt",
                r"C:\Users\ahmed\Desktop",
            )],
            ..Plan::default()
        };
        assert_eq!(plan.confirmation(), None);
    }

    #[test]
    fn a_shelf_with_anything_on_it_asks() {
        let shelf = |count: usize| Plan {
            items: vec![row(ActionKind::ClearShelf, r"C:\")],
            shelf_count: Some(count),
            ..Plan::default()
        };
        for count in 1..=3 {
            assert_eq!(
                shelf(count).confirmation(),
                Some(Confirmation::Big(BigReason::ShelfCount)),
                "a shelf of {count} asks before it is emptied"
            );
        }
    }

    #[test]
    fn an_empty_shelf_asks_nothing() {
        // Zero is a count, and a shelf of nothing is not losing a list: the card shows it and one
        // tick runs it.
        let plan = Plan {
            items: vec![row(ActionKind::ClearShelf, r"C:\")],
            shelf_count: Some(0),
            ..Plan::default()
        };
        assert_eq!(plan.confirmation(), None);
    }

    #[test]
    fn a_shelf_that_does_not_say_how_many_asks_anyway() {
        // `None` is not zero. A plan built without the count (an older saved plan, a tool that did
        // not fill it in) must not read as "the shelf is empty" — that is the fail-closed side of
        // the same number.
        let plan = Plan {
            items: vec![row(ActionKind::ClearShelf, r"C:\")],
            shelf_count: None,
            ..Plan::default()
        };
        assert_eq!(
            plan.confirmation(),
            Some(Confirmation::Big(BigReason::ShelfCount))
        );
    }

    #[test]
    fn a_plan_saved_before_the_two_fields_still_loads() {
        let json = r#"{"summary":"","items":[],"choices":[]}"#;
        let plan: Plan = serde_json::from_str(json).expect("an older plan");
        assert_eq!(plan.folder, None);
        assert_eq!(plan.shelf_count, None);
    }

    #[test]
    fn a_trash_row_is_never_one_tick_from_running() {
        // His rule: the bin is not a tick and a button. It is a step of its own.
        let plan = plan_of(vec![row(ActionKind::MoveToTrash, r"C:\a.txt")]);
        assert_eq!(plan.confirmation(), Some(Confirmation::Always));
        assert!(plan.needs_confirmation());
        assert!(plan.items[0].confirms(&plan));
    }

    #[test]
    fn a_shell_verb_asks_every_time() {
        // A verb is a program's own work: the app cannot say what "compress" or "open with" will
        // write, so it is never one tick from running.
        let plan = plan_of(vec![row(ActionKind::ShellVerb, r"C:\a.txt")]);
        assert_eq!(plan.confirmation(), Some(Confirmation::Always));
        assert!(plan.items[0].confirms(&plan));
    }

    #[test]
    fn an_ordinary_row_asks_nothing() {
        for kind in [
            ActionKind::MoveFile,
            ActionKind::RenameFile,
            ActionKind::CopyFile,
            ActionKind::CreateFolder,
            ActionKind::CreateFile,
        ] {
            let plan = plan_of(vec![row(kind, r"C:\a.txt")]);
            assert_eq!(plan.confirmation(), None, "{kind}");
            assert!(!plan.items[0].confirms(&plan), "{kind}");
        }
    }

    #[test]
    fn a_trash_row_that_cannot_run_asks_nothing() {
        // A row the gate refused or the switch closed has no tick and no button: a confirmation
        // step in front of a row that cannot run is noise.
        let mut refused = row(ActionKind::MoveToTrash, r"C:\a.txt");
        refused.refused = Some("move_to_trash is switched off in Settings".to_owned());
        assert_eq!(plan_of(vec![refused]).confirmation(), None);

        let mut unticked = row(ActionKind::MoveToTrash, r"C:\a.txt");
        unticked.selected = false;
        assert_eq!(plan_of(vec![unticked]).confirmation(), None);
    }

    #[test]
    fn one_asking_row_makes_the_whole_plan_ask() {
        // The card asks about the plan, not the row: what runs is the batch.
        let plan = plan_of(vec![
            row(ActionKind::MoveFile, r"C:\a.txt"),
            row(ActionKind::MoveToTrash, r"C:\b.txt"),
        ]);
        assert_eq!(plan.confirmation(), Some(Confirmation::Always));
        assert!(plan.items[1].confirms(&plan));
        assert!(
            !plan.items[0].confirms(&plan),
            "the move itself asks nothing"
        );
    }

    fn gate() -> Gate {
        Gate::new(Scope::folder(r"C:\Users\ahmed\Downloads"), &[])
    }

    fn args() -> Value {
        serde_json::json!({
            "summary": "رتّب مجلد التنزيلات",
            "actions": [
                {"op": "create_folder", "path": r"C:\Users\ahmed\Downloads\PDFs"},
                {"op": "move_file", "path": r"C:\Users\ahmed\Downloads\a.pdf", "to": r"C:\Users\ahmed\Downloads\PDFs"},
                {"op": "rename_file", "path": r"C:\Users\ahmed\Downloads\b.pdf", "name": "b-final.pdf"},
                {"op": "move_to_trash", "path": r"C:\Users\ahmed\Downloads\old.zip"}
            ]
        })
    }

    fn plan() -> Plan {
        from_args(&args(), &gate(), |_| true, |_| false, Lang::En).expect("a plan")
    }

    #[test]
    fn a_plan_complaint_is_worded_in_the_language_the_app_shows() {
        let arabic = PlanError::NoActions.text(Lang::Ar);
        assert!(
            arabic
                .chars()
                .any(|c| ('\u{0600}'..='\u{06FF}').contains(&c)),
            "{arabic}"
        );
        assert_eq!(
            PlanError::NoActions.text(Lang::En),
            PlanError::NoActions.to_string()
        );
    }

    #[test]
    fn two_rows_aiming_at_one_name_are_marked_before_anything_runs() {
        // Neither name is on the disk, so only the batch itself can see the collision.
        let args = serde_json::json!({
            "summary": "سمّي الاتنين نفس الاسم",
            "actions": [
                {"op": "rename_file", "path": r"C:\Users\ahmed\Downloads\a.pdf", "name": "same.pdf"},
                {"op": "rename_file", "path": r"C:\Users\ahmed\Downloads\b.pdf", "name": "same.pdf"}
            ]
        });
        let plan = from_args(&args, &gate(), |_| true, |_| false, Lang::En).expect("a plan");
        assert!(
            plan.items[0].clash.is_none(),
            "the first one claims the name"
        );
        let second = plan.items[1].clash.as_ref().expect("the second is marked");
        assert!(second.target.to_string_lossy().ends_with("same.pdf"));
    }

    #[test]
    fn numbering_skips_a_name_the_batch_already_took() {
        let args = serde_json::json!({
            "summary": "نفس الاسم تاني",
            "actions": [
                {"op": "rename_file", "path": r"C:\Users\ahmed\Downloads\a.pdf", "name": "same.pdf"},
                {"op": "rename_file", "path": r"C:\Users\ahmed\Downloads\b.pdf", "name": "same.pdf"}
            ]
        });
        let mut plan = from_args(&args, &gate(), |_| true, |_| false, Lang::En).expect("a plan");
        // Nothing on the disk: only the batch's own first row stands in the way.
        let moved = plan.resolve(OnClash::Number, |_| false);
        assert_eq!(moved, 1);
        let resolved = plan.items[1]
            .clash
            .as_ref()
            .and_then(|c| c.resolved.clone());
        assert!(resolved.is_some(), "the second row got a name of its own");
        assert_ne!(
            resolved,
            plan.items[0]
                .clash
                .as_ref()
                .and_then(|c| c.resolved.clone())
        );
    }

    #[test]
    fn a_long_path_inside_the_folder_is_allowed_and_kept() {
        let deep = format!(r"C:\Users\ahmed\Downloads\{}\file.pdf", "d".repeat(240));
        let args = serde_json::json!({
            "summary": "ملف جوه مجلد طويل",
            "actions": [{"op": "move_to_trash", "path": deep}]
        });
        let plan = from_args(&args, &gate(), |_| true, |_| false, Lang::En).expect("a plan");
        assert_eq!(plan.items[0].action.path.to_string_lossy(), deep);
    }

    #[test]
    fn an_arabic_name_survives_the_plan_whole() {
        let path = r"C:\Users\ahmed\Downloads\تقرير الإجازة.pdf";
        let args = serde_json::json!({
            "summary": "رتّب",
            "actions": [{"op": "rename_file", "path": path, "name": "تقرير-نهائي.pdf"}]
        });
        let plan = from_args(&args, &gate(), |_| true, |_| false, Lang::En).expect("a plan");
        assert_eq!(plan.items[0].action.path.to_string_lossy(), path);
        assert_eq!(
            destination(&plan.items[0].action).map(|p| p.to_string_lossy().into_owned()),
            Some(r"C:\Users\ahmed\Downloads\تقرير-نهائي.pdf".to_owned())
        );
    }

    #[test]
    fn the_arguments_become_rows_and_nothing_runs_yet() {
        let plan = plan();
        assert_eq!(plan.items.len(), 4);
        assert_eq!(plan.items[0].action.kind, ActionKind::CreateFolder);
        assert!(plan.items.iter().all(|item| item.selected));
        assert!(plan.items.iter().all(|item| item.clash.is_none()));
        assert_eq!(plan.title(), "رتّب مجلد التنزيلات");
    }

    #[test]
    fn a_path_outside_the_folder_stops_the_whole_plan() {
        let mut args = args();
        args["actions"][1]["to"] = serde_json::json!(r"C:\Windows\System32");
        let error = from_args(&args, &gate(), |_| true, |_| false, Lang::En).unwrap_err();
        assert!(matches!(error, PlanError::Refused { .. }));
    }

    #[test]
    fn a_command_switched_off_is_shown_but_cannot_run() {
        let plan = from_args(
            &args(),
            &gate(),
            |kind| kind != ActionKind::MoveToTrash,
            |_| false,
            Lang::En,
        )
        .expect("a plan");
        let trash = &plan.items[3];
        assert!(!trash.selected);
        assert!(trash.refused.is_some());
        assert_eq!(plan.runnable().len(), 3);
    }

    #[test]
    fn a_name_that_is_taken_is_marked_and_can_be_numbered() {
        let taken = |path: &Path| path.to_string_lossy().ends_with("Downloads\\PDFs");
        let mut plan = from_args(&args(), &gate(), |_| true, taken, Lang::En).expect("a plan");
        assert!(plan.items[0].clash.is_some());
        assert_eq!(plan.resolve(OnClash::Number, taken), 1);
        let resolved = plan.items[0]
            .clash
            .as_ref()
            .unwrap()
            .resolved
            .clone()
            .unwrap();
        assert!(
            resolved.to_string_lossy().ends_with("PDFs (1)"),
            "{resolved:?}"
        );
        assert!(plan.items[0].runnable());
    }

    #[test]
    fn a_clash_left_to_skip_keeps_the_row_out() {
        let taken = |path: &Path| path.to_string_lossy().ends_with("b-final.pdf");
        let mut plan = from_args(&args(), &gate(), |_| true, taken, Lang::En).expect("a plan");
        assert_eq!(plan.resolve(OnClash::Skip, taken), 0);
        assert!(!plan.items[2].runnable());
    }

    #[test]
    fn select_all_leaves_a_refused_row_alone() {
        let mut plan = from_args(
            &args(),
            &gate(),
            |kind| kind != ActionKind::MoveToTrash,
            |_| false,
            Lang::En,
        )
        .expect("a plan");
        plan.select_all(false);
        assert_eq!(plan.runnable().len(), 0);
        plan.select_all(true);
        assert_eq!(plan.runnable().len(), 3);
    }

    #[test]
    fn an_empty_plan_is_an_error() {
        assert_eq!(
            from_args(
                &serde_json::json!({"actions": []}),
                &gate(),
                |_| true,
                |_| false,
                Lang::En
            ),
            Err(PlanError::NoActions)
        );
    }
}
