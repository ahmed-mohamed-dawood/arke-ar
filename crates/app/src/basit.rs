// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! "بسيط" (Basit): the settings the local reader works by, kept in one place.
//!
//! Nothing here talks to a network and nothing here holds a key: the reader plans a sentence from
//! the open folder and the folder's own names, and every change it plans is shown as a card before
//! it runs. The file is the one the assistant used (`sa_settings.json`, in the app's roaming
//! folder), so a PC that already had these choices keeps them.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use atheer_core::Entry;
use atheer_smart_assist::host::{Found, Host, Listed, Listing};
use atheer_smart_assist::local::{LocalReader as _, Selection};
use atheer_smart_assist::plan::Plan;
use atheer_smart_assist::prompt::Tally;
use atheer_smart_assist::settings::{PermissionMode, Settings};
use gpui::{App, AppContext as _, Context, Entity};
use rust_i18n::t;

use crate::json_store::{self, JsonFile, JsonStore, Parsed};
use crate::shell::KnownFolder;

/// A burst of clicks becomes one write.
const SAVE_DELAY: Duration = Duration::from_millis(400);

/// The file the settings live in: the assistant's own name, so an older PC keeps its choices.
pub(crate) const FILE: &str = "sa_settings.json";

/// The settings, and the file they are written to.
pub(crate) struct BasitStore {
    settings: Settings,
    file: JsonFile<Settings>,
    /// The box a sentence is typed into, on بسيط's page.
    pub(crate) ask: Entity<crate::text_input::TextInput>,
    /// The plan the card is showing, once a sentence has been read.
    pub(crate) plan: Option<Plan>,
    /// The sentence that was read and came back as nothing: said on the page, so a person knows
    /// the words were not understood rather than ignored.
    pub(crate) unknown: Option<String>,
    /// The question the sentence asked, when it asked one: the key of the page's line for it, so
    /// «مش فاهم» is not what a person gets for a sentence the reader understood and needed an
    /// answer to (which files, where to, what name).
    pub(crate) question: Option<crate::basit_reader::Question>,
    /// The sentence that asked, kept while the answer is on its way: the next line typed is read
    /// as the answer to this question and completes this sentence, instead of starting a new one
    /// and leaving the person with «أعمل فيه إيه؟».
    pub(crate) pending: Option<crate::basit_reader::Pending>,
    /// What the last run did: how many of the ticked rows went through, and what stopped it.
    pub(crate) report: Option<String>,
    /// Whether the box under the run button is ticked. Off whenever the plan or a tick changes and
    /// after every run: the confirmation is for the batch in front of the person, not for the last
    /// one.
    pub(crate) confirmed: bool,
    /// The last folder a file tab was looking at. The settings are the open view while بسيط's page
    /// is drawn, and a view of its own has no folder: without this the page had nothing to read a
    /// sentence against and called every sentence one it did not understand.
    pub(crate) last_folder: Option<PathBuf>,
    /// The last sentence was not read at all because no folder was open: the page says that, and
    /// not "not understood", which blames the words.
    pub(crate) no_folder: bool,
}

/// The app-wide store, once it has been set up.
struct GlobalBasit(Entity<BasitStore>);

impl gpui::Global for GlobalBasit {}

/// The reader, built once: the tables travel inside the exe, so there is nothing to install.
fn reader() -> &'static Arc<crate::basit_reader::Basit> {
    static READER: OnceLock<Arc<crate::basit_reader::Basit>> = OnceLock::new();
    READER.get_or_init(crate::basit_reader::Basit::embedded)
}

/// The open folder as the reader asks for it: the entries the window is already showing, never a
/// read of its own. The reader then sees what the person sees, a sentence never waits on a folder,
/// and the window's own thread never touches the disk (which the app forbids).
pub(crate) struct Folder<'a> {
    folder: &'a Path,
    shelf: usize,
    entries: &'a [Entry],
}

impl Host for Folder<'_> {
    fn listing(&self) -> Listing {
        listing_of(self.entries, self.folder)
    }

    fn search(&self, _filter: &atheer_smart_assist::host::Filter) -> Vec<Found> {
        // The index is the explorer's; a sentence that asks for a search says so, and the reader
        // answers that it does not know rather than searching the wrong folder.
        Vec::new()
    }

    fn stage(&self, _paths: &[PathBuf]) -> usize {
        // Putting things on the shelf goes through the shelf's own store, not through the reader.
        0
    }

    fn exists(&self, path: &Path) -> bool {
        // One stat, not a listing: a destination outside the open folder is still a place this PC
        // can take a file to.
        path.exists()
    }

    fn folders(&self) -> Vec<PathBuf> {
        self.entries
            .iter()
            .filter(|entry| entry.is_dir_like())
            .map(|entry| self.folder.join(&*entry.name))
            .collect()
    }

    fn shelf_count(&self) -> usize {
        self.shelf
    }

    fn place(&self, name: &str) -> Option<PathBuf> {
        // The system's own answer for the place the word names. A profile Windows moved into
        // OneDrive keeps its desktop in `OneDrive\Desktop`, so the reader's own guess
        // (`%USERPROFILE%\Desktop`) is a folder that does not exist — or one nobody sees, which
        // is how a moved picture ends up somewhere the person cannot find it.
        let said = basit::norm(name);
        let folder = if says_place(&said, &["سطح المكتب", "ديسكتوب", "ديستوب", "desktop"])
        {
            KnownFolder::Desktop
        } else if says_place(&said, &["التنزيلات", "تنزيلات", "downloads", "download"])
        {
            KnownFolder::Downloads
        } else if says_place(&said, &["المستندات", "مستندات", "documents"]) {
            KnownFolder::Documents
        } else if says_place(&said, &["الصور", "صور", "pictures"]) {
            KnownFolder::Pictures
        } else if says_place(&said, &["الفيديوهات", "فيديوهات", "videos"]) {
            KnownFolder::Videos
        } else if says_place(&said, &["الموسيقى", "موسيقى", "music"]) {
            KnownFolder::Music
        } else {
            return None;
        };
        crate::platform::place_path(folder)
    }
}

/// Whether the words say the place: the word itself, inside the sentence that names it.
fn says_place(said: &str, words: &[&str]) -> bool {
    words.iter().any(|word| {
        let word = basit::norm(word);
        !word.is_empty() && said.contains(&word)
    })
}

/// The folder a sentence is read against: the open tab's, or the last folder a file tab was
/// looking at. `None` when neither exists, which is the one case the page reports as "no folder"
/// rather than as a sentence it did not understand. Pure.
pub(crate) fn folder_for(open: Option<PathBuf>, remembered: Option<&PathBuf>) -> Option<PathBuf> {
    open.or_else(|| remembered.cloned())
}

/// One sentence, read without a model and without the network: the plan it asks for, or `None`
/// when it is not a change this PC can carry out (a question, or words the reader does not know).
pub(crate) fn read(
    text: &str,
    folder: &Path,
    shelf: usize,
    entries: &[Entry],
    chosen: &[std::path::PathBuf],
) -> Option<Plan> {
    let host = Folder {
        folder,
        shelf,
        entries,
    };
    let at = Selection::with_chosen(folder, &host, chosen);
    reader().read(text, &at)
}

/// The question the sentence asked, as the key of the page's line for it: the same reading `read`
/// makes, kept instead of thrown away. `read` answers `None` for every question, so the page used
/// to say «مش فاهم» to a sentence the reader understood and needed an answer to.
pub(crate) fn question(
    text: &str,
    folder: &Path,
    shelf: usize,
    entries: &[Entry],
    chosen: &[std::path::PathBuf],
) -> Option<crate::basit_reader::Question> {
    let host = Folder {
        folder,
        shelf,
        entries,
    };
    let at = Selection::with_chosen(folder, &host, chosen);
    reader().question(text, &at)
}

/// The sentence the reader understood and could not finish, as the page keeps it: the one answer
/// it still needs, and the reading that asked for it.
pub(crate) fn pending(
    text: &str,
    folder: &Path,
    shelf: usize,
    entries: &[Entry],
    chosen: &[std::path::PathBuf],
) -> Option<crate::basit_reader::Pending> {
    let host = Folder {
        folder,
        shelf,
        entries,
    };
    let at = Selection::with_chosen(folder, &host, chosen);
    reader().pending(text, &at)
}

/// The answer to a waiting question, read against the folder the question was asked in: the
/// sentence completed, or the question still open with the reason it is.
pub(crate) fn answer(
    pending: &crate::basit_reader::Pending,
    said: &str,
    shelf: usize,
    entries: &[Entry],
) -> crate::basit_reader::Answered {
    let folder = pending.folder.clone();
    let host = Folder {
        folder: folder.as_path(),
        shelf,
        entries,
    };
    reader().answer(pending, said, &host)
}

/// What the plan's ticked rows become: the queue's operations, the undo for the batch, and the
/// rows that cannot run at all. Pure.
pub(crate) struct Batch {
    pub(crate) ops: Vec<crate::platform::types::FileOp>,
    pub(crate) undo: Option<crate::platform::types::Undo>,
    /// The rows this build cannot carry out: named on the card, never run.
    pub(crate) unsupported: Vec<String>,
}

/// The plan as one batch for the explorer's queue. Only ticked, runnable rows are in it; a row
/// whose kind has no operation here is named in `unsupported` rather than guessed at.
pub(crate) fn batch_of(plan: &Plan) -> Batch {
    use crate::platform::types::{FileOp, PutBack, Undo};
    let mut ops = Vec::new();
    let mut unsupported = Vec::new();
    let mut put_back: Vec<PutBack> = Vec::new();
    let mut created: Vec<PathBuf> = Vec::new();
    let name = |path: &Path| {
        path.file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    for item in plan.runnable() {
        let action = &item.action;
        let parent = || action.path.parent().map(Path::to_path_buf);
        match action.kind {
            atheer_smart_assist::plan::ActionKind::CreateFolder => {
                let (Some(parent), n) = (parent(), name(&action.path)) else {
                    unsupported.push(name(&action.path));
                    continue;
                };
                created.push(action.path.clone());
                ops.push(FileOp::NewFolder { parent, name: n });
            }
            atheer_smart_assist::plan::ActionKind::CreateFile => {
                let (Some(parent), n) = (parent(), name(&action.path)) else {
                    unsupported.push(name(&action.path));
                    continue;
                };
                created.push(action.path.clone());
                ops.push(FileOp::NewFile { parent, name: n });
            }
            atheer_smart_assist::plan::ActionKind::MoveFile => {
                let (Some(dest), Some(parent)) = (action.to.clone(), parent()) else {
                    unsupported.push(name(&action.path));
                    continue;
                };
                put_back.push(PutBack {
                    now: action.path.to_string_lossy().into_owned(),
                    parent,
                    name: name(&action.path),
                });
                ops.push(FileOp::Move {
                    sources: vec![action.path.clone()],
                    dest,
                });
            }
            atheer_smart_assist::plan::ActionKind::RenameFile => {
                let (Some(new_name), Some(parent)) = (action.name.clone(), parent()) else {
                    unsupported.push(name(&action.path));
                    continue;
                };
                put_back.push(PutBack {
                    now: action.path.to_string_lossy().into_owned(),
                    parent,
                    name: name(&action.path),
                });
                ops.push(FileOp::Rename {
                    path: action.path.clone(),
                    new_name,
                });
            }
            atheer_smart_assist::plan::ActionKind::MoveToTrash => ops.push(FileOp::Delete {
                paths: vec![action.path.clone()],
                recycle: true,
            }),
            atheer_smart_assist::plan::ActionKind::CopyFile => {
                let Some(dest) = action.to.clone() else {
                    unsupported.push(name(&action.path));
                    continue;
                };
                created.push(dest.join(name(&action.path)));
                ops.push(FileOp::Copy {
                    sources: vec![action.path.clone()],
                    dest,
                });
            }
            // Paste and redo are the window's own actions: the explorer does them, with its own
            // clipboard and its own undo history. They are not file operations of this batch, and
            // they are not unsupported either.
            // The window's own commands: paste and redo go through the explorer, and any other is
            // the app's command by id. One this build does not have is named, not guessed at.
            atheer_smart_assist::plan::ActionKind::RunCommand => {
                if crate::commands::find(action.name.as_deref().unwrap_or_default()).is_none() {
                    unsupported.push(name(&action.path));
                }
            }
            // The shelf is not a change to a file: putting a row on it, taking one off and
            // emptying it are the sidebar's own commands, run at the call site so they land
            // exactly as its buttons do. Not rows this batch can carry out, and not ones to call
            // unsupported either.
            atheer_smart_assist::plan::ActionKind::ClearShelf
            | atheer_smart_assist::plan::ActionKind::AddToShelf
            | atheer_smart_assist::plan::ActionKind::RemoveFromShelf
            // Navigation, a shell verb and the app's own commands are the page's work too, run at
            // the call site through the same paths their own buttons use. Every kind in
            // `ActionKind` is now either a file operation of this batch or carried out there: the
            // `_` arm is left for a kind added later, which is a row to name and not to guess at.
            | atheer_smart_assist::plan::ActionKind::OpenFolder
            | atheer_smart_assist::plan::ActionKind::GoBack
            | atheer_smart_assist::plan::ActionKind::ShellVerb => {}
            // Not a change to a file: a folder that opens is navigation, and any other command or
            // shell verb is the window's own work.
            _ => unsupported.push(name(&action.path)),
        }
    }
    let undo = if ops.is_empty() {
        None
    } else if put_back.is_empty() {
        Some(Undo::Remove(created))
    } else {
        Some(Undo::PutBack(put_back))
    };
    Batch {
        ops,
        undo,
        unsupported,
    }
}

/// Runs the batch through the explorer's own queue: one operation at a time, stopping at the first
/// failure, and one undo entry for what ran. Nothing here changes a file itself.
pub(crate) fn run(batch: Batch, env: crate::explorer::ops::JobEnv, cx: &mut Context<BasitStore>) {
    let Batch { ops, undo, .. } = batch;
    let total = ops.len();
    // The batch is never empty here: the page checks `batch.ops` before calling and says the
    // nothing-ticked line itself. Updating the store from inside its own update is what hung the
    // page on «نفذ المختار».
    if ops.is_empty() {
        return;
    }
    // What the batch is about to do, in the log before it does it: a move that ends somewhere
    // unexpected is traceable afterwards, and a silent «تم» is not.
    for op in &ops {
        log::info!("basit: {} {:?}", op.verb(), op);
    }
    let progress = Arc::new(crate::shell::OpProgress::default());
    cx.spawn(async move |store, cx| {
        let report = cx
            .background_executor()
            .spawn({
                let progress = Arc::clone(&progress);
                async move {
                    let mut done = 0usize;
                    let mut stopped = None;
                    let mut where_to: Vec<PathBuf> = Vec::new();
                    let mut missing: Option<PathBuf> = None;
                    for op in &ops {
                        // The queue's own answer: a job that finished, or what stopped it. The
                        // batch stops on the first row that did not finish, so the page can say
                        // what ran and what did not.
                        let (result, ..) = env.run(op, &progress);
                        if !matches!(result, Ok(crate::shell::OpOutcome::Done)) {
                            stopped = Some(op.verb());
                            break;
                        }
                        // A job saying it finished is a report, not a look at the disk: «تم» is
                        // only said over a file that is really where the row said it would go,
                        // and over a source that is really gone from where it was.
                        match env.landed(op) {
                            Ok(paths) => {
                                for path in paths {
                                    if !where_to.contains(&path) {
                                        where_to.push(path);
                                    }
                                }
                                done += 1;
                            }
                            Err(path) => {
                                missing = Some(path);
                                break;
                            }
                        }
                    }
                    (done, stopped, where_to, missing)
                }
            })
            .await;
        let (done, stopped, where_to, missing) = report;
        let _ = store.update(cx, |store, cx| {
            if let Some(undo) = undo
                && done > 0
            {
                // The batch is one entry in the undo history, the same as any explorer operation.
                crate::explorer::UndoHistory::push(cx, "op.basit", undo, None, true);
            }
            store.plan = None;
            // Ran, stopped or failed: the next batch needs its own confirmation.
            store.confirmed = false;
            store.report = Some(match (stopped, missing) {
                // Not done, whatever the job said: the row is not where it was meant to go.
                (_, Some(path)) => t!(
                    "basit.report_missing",
                    done = done,
                    total = total,
                    path = path.display().to_string()
                )
                .into_owned(),
                (Some(verb), None) => t!(
                    "basit.report_stopped",
                    done = done,
                    total = total,
                    verb = verb
                )
                .into_owned(),
                // The full path is in the line itself, not only on the card: a person reading
                // «تم» should know where the file is without opening anything.
                (None, None) => t!(
                    "basit.report_done_at",
                    done = done,
                    total = total,
                    paths = where_to
                        .iter()
                        .map(|path| path.display().to_string())
                        .collect::<Vec<_>>()
                        .join(" · ")
                )
                .into_owned(),
            });
            cx.notify();
        });
    })
    .detach();
}

/// The folder as the crate wants it: the entries the window shows, and the counts a question about
/// them needs. The listing the explorer holds is the folder, so nothing is read here.
fn listing_of(entries: &[Entry], folder: &Path) -> Listing {
    let mut listing = Listing {
        folder: Some(folder.to_path_buf()),
        ..Listing::default()
    };
    let mut tally = Tally {
        seen: true,
        ..Tally::default()
    };
    for entry in entries {
        let name = entry.name.to_string();
        let ext = Path::new(&name)
            .extension()
            .map(|ext| ext.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let is_folder = entry.is_dir_like();
        tally.add(is_folder, &ext);
        if listing.entries.len() < LISTED_MAX {
            listing.entries.push(Listed {
                name,
                folder: is_folder,
                size: entry.size,
                changed: String::new(),
                ext,
            });
        } else {
            listing.more += 1;
        }
    }
    listing.tally = tally;
    listing
}

/// How many of a folder's entries travel with a sentence: the counts cover the whole folder.
const LISTED_MAX: usize = 200;

impl BasitStore {
    /// Sets the store up with the folder its file lives in. Nothing is read here: the file is read
    /// on its own thread and the page draws what it finds when it arrives.
    pub(crate) fn init(dir: Option<PathBuf>, cx: &mut App) -> Entity<Self> {
        // Safe actions, said here and not left to the crate's `Default`: a sentence that names a
        // deletion runs only after the person ticks it on the card, and nothing in the page may
        // start anywhere else.
        let mut settings = Settings::default();
        settings.mode = PermissionMode::SafeActions;
        settings.quick_apply_enabled = false;
        let store = cx.new(|cx| Self {
            settings,
            file: JsonFile::default(),
            ask: cx.new(|cx| {
                crate::text_input::TextInput::new(t!("basit.ask_placeholder").to_string(), cx)
                    .key_stop()
            }),
            plan: None,
            confirmed: false,
            unknown: None,
            question: None,
            pending: None,
            report: None,
            last_folder: None,
            no_folder: false,
        });
        cx.set_global(GlobalBasit(store.clone()));
        json_store::open(&store, dir.map(|dir| dir.join(FILE)), cx);
        store
    }

    /// The app-wide store; in memory only if nothing set it up (tests, benchmarks).
    pub(crate) fn global(cx: &mut App) -> Entity<Self> {
        match cx.try_global::<GlobalBasit>() {
            Some(global) => global.0.clone(),
            None => Self::init(None, cx),
        }
    }

    /// The store, if one was set up: a page drawing before startup has finished draws defaults.
    pub(crate) fn global_ref(cx: &App) -> Option<&Self> {
        cx.try_global::<GlobalBasit>()
            .map(|global| global.0.read(cx))
    }

    /// The settings as the page draws them: a copy, changed through [`Self::change`].
    pub(crate) fn settings(&self) -> Settings {
        self.settings.clone()
    }

    /// The sentence was read: the plan the card shows, and the words if it came back as nothing.
    pub(crate) fn set_plan(
        &mut self,
        plan: Option<Plan>,
        said: String,
        question: Option<crate::basit_reader::Question>,
        cx: &mut Context<Self>,
    ) {
        self.plan = plan;
        self.confirmed = false;
        self.no_folder = false;
        self.unknown = self.plan.is_none().then_some(said);
        self.question = question;
        cx.notify();
    }

    /// The sentence was not read at all: there is no folder to read it against. Said as its own
    /// state, so the page does not blame words the reader may well know.
    pub(crate) fn set_no_folder(&mut self, cx: &mut Context<Self>) {
        self.plan = None;
        self.confirmed = false;
        self.unknown = None;
        self.question = None;
        self.no_folder = true;
        cx.notify();
    }

    /// Drops the question that is waiting: said in a line of its own, so a person who answered
    /// nothing gets an answer and not silence.
    pub(crate) fn cancel_pending(&mut self, cx: &mut Context<Self>) {
        self.pending = None;
        self.question = None;
        self.unknown = None;
        self.plan = None;
        self.confirmed = false;
        self.report = Some(t!("basit.pending_cancelled").into_owned());
        cx.notify();
    }

    /// Remembers the folder a sentence was read against, for while the settings are the open view.
    pub(crate) fn remember_folder(&mut self, folder: PathBuf) {
        self.last_folder = Some(folder);
    }

    /// The words the box shows while it is empty, read again in the interface's own language. The
    /// box is made once at startup with the text it had then, and a language switched after that
    /// left it in the language the app started in: English under an Arabic interface.
    pub(crate) fn refresh_placeholder(&self, cx: &mut Context<Self>) {
        self.ask.update(cx, |input, cx| {
            input.set_placeholder(t!("basit.ask_placeholder").to_string(), cx)
        });
    }

    /// [`Self::refresh_placeholder`] for the language switch, when a box may not have been made.
    pub(crate) fn follow_language(cx: &mut App) {
        if let Some(global) = cx.try_global::<GlobalBasit>() {
            let store = global.0.clone();
            store.update(cx, |store, cx| store.refresh_placeholder(cx));
        }
    }

    /// Ticks or unticks one row of the card. A refused row never ticks: it cannot run.
    pub(crate) fn tick(&mut self, at: usize, on: bool, cx: &mut Context<Self>) {
        if let Some(plan) = self.plan.as_mut()
            && let Some(item) = plan.items.get_mut(at)
            && item.refused.is_none()
        {
            item.selected = on;
        }
        // What was confirmed was the batch as it was: a tick changed it.
        self.confirmed = false;
        cx.notify();
    }

    /// Ticks or unticks the one box the card asks before a plan that needs it runs. A plan that
    /// needs nothing keeps it unticked: the box is only ever about the batch on screen.
    pub(crate) fn confirm(&mut self, on: bool, cx: &mut Context<Self>) {
        self.confirmed = on && self.plan.as_ref().is_some_and(Plan::needs_confirmation);
        cx.notify();
    }

    /// The plan the card is showing, taken out so the caller can build its batch without holding
    /// a borrow of the store.
    pub(crate) fn take_plan(&mut self, cx: &mut Context<Self>) -> Option<Plan> {
        self.unknown = None;
        let plan = self.plan.take();
        cx.notify();
        plan
    }

    /// Changes the settings, keeps them within what the crate allows, and writes them soon.
    pub(crate) fn change(&mut self, f: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        f(&mut self.settings);
        self.settings.clamp();
        json_store::changed(self, cx);
        cx.notify();
    }
}

impl JsonStore for BasitStore {
    const NAME: &'static str = "basit";
    const SAVE_DELAY: Option<Duration> = Some(SAVE_DELAY);
    type Read = Settings;
    type Written = Settings;

    fn parse(file: serde_json::Map<String, serde_json::Value>) -> Parsed<Settings> {
        match serde_json::from_value(serde_json::Value::Object(file)) {
            Ok(settings) => Parsed {
                value: settings,
                whole: true,
            },
            // A file this version does not understand: the defaults, and a write will replace it.
            Err(_) => Parsed {
                value: Settings::default(),
                whole: false,
            },
        }
    }

    fn file(&mut self) -> &mut JsonFile<Settings> {
        &mut self.file
    }

    fn to_write(&self) -> Settings {
        self.settings.clone()
    }

    fn was_read(&mut self, read: Settings, cx: &mut Context<Self>) {
        self.settings = read;
        json_store::loaded(self, cx);
    }
}

#[cfg(test)]
mod folder_tests {
    use super::folder_for;
    use std::path::PathBuf;

    /// The settings are the open view, so they have no folder of their own: the last file tab's is
    /// used, and with no folder anywhere the page gets `None` and says so.
    #[test]
    fn the_last_folder_is_used_while_the_settings_are_open() {
        let last = PathBuf::from(r"C:\Users\u\Pictures");
        let open = PathBuf::from(r"C:\Users\u\Desktop");
        assert_eq!(folder_for(None, Some(&last)), Some(last.clone()));
        assert_eq!(folder_for(None, None), None);
        assert_eq!(folder_for(Some(open.clone()), Some(&last)), Some(open));
    }
}
