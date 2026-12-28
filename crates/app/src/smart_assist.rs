// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Smart Assist in the app: the state the screens share, the transport it sends through, the host
//! it reads the disk through, and the hop from a ticked plan into Atheer's own operations queue.
//!
//! The rules are all in `atheer-smart-assist`; this module is the thin binding the spec asks for:
//! it holds one [`Assist`] for the window, loads it the first time something asks for it (never at
//! startup), and hands the crate what only the app knows — the folder the user is looking at, the
//! index's search, the shelf, and the queue that runs a batch with one Undo.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use gpui::{App, Global};
use serde_json::Value;

use atheer_smart_assist::assist::{Assist, Ctx, Outcome, Step};
use atheer_smart_assist::error_explain::Explanation;
use atheer_smart_assist::host::Host;
use atheer_smart_assist::http::{Reply, Transport, TransportError, TransportKind};
use atheer_smart_assist::plan::{ActionKind, Plan, PlanItem};
use atheer_smart_assist::secret::KeyStore;
use atheer_smart_assist::settings::{Lang, Settings};

use crate::platform::http::HttpError;

use atheer_platform::types::{FileOp, PutBack, Undo};

/// The one assistant a window has.
pub(crate) struct SmartAssist {
    /// Built on first use: opening Settings › Smart Assist or the panel. Nothing here reads a
    /// cache or opens a socket at startup.
    /// Behind a lock, so the network call can run on a background thread while the window keeps
    /// drawing: the panel clones the handle and takes the assistant there.
    assist: Arc<parking_lot::Mutex<Option<Assist>>>,
    /// Where `sa_settings.json` and `sa_model_cache.json` live.
    dir: RefCell<Option<PathBuf>>,
    /// The last plan the model proposed, waiting for the card's ticks.
    plan: RefCell<Option<Plan>>,
    /// The last "explain this error": which job it is about, and the two lines that came back.
    explain: RefCell<Option<(u64, Explanation)>>,
    /// Whether a turn is out on the network right now. The assistant is taken out of its slot
    /// while one is, so nothing may build a second one behind it.
    busy: Cell<bool>,
    /// What the window was last shown. A turn has the assistant out of its slot, and the window
    /// draws on the main thread: these are what it reads then, instead of waiting for a network
    /// answer to finish.
    seen: RefCell<Settings>,
    /// The chain's names, as the settings page's picker shows them: the last copy read, because
    /// the page draws while a turn may hold the assistant.
    models_seen: RefCell<Vec<String>>,
    key_seen: Cell<bool>,
    model_seen: RefCell<Option<String>>,
    /// The wait the settings page writes, where the transport reads it.
    timeout_ms: Arc<AtomicU32>,
    /// The "no internet" switch, where the transport reads it.
    offline: Arc<AtomicBool>,
    /// Bumped for every piece of a streamed answer that arrives. The panel's watchdog reads it:
    /// a reply that is being written is not silence, and must not be thrown away as one.
    progress: Arc<AtomicU64>,
    /// What the transport's last call did, for the error line.
    last: Arc<parking_lot::Mutex<Option<String>>>,
    /// The window's cancel button, where the crate reads it between attempts.
    cancel: Arc<AtomicBool>,
}

impl Global for SmartAssist {}

/// What the settings page last said about the key — "saved in Windows", or why not. It lives here
/// because the buttons get an `App`, not the page (`Page.panel` is a reference, not an entity).
pub(crate) struct Said(pub(crate) RefCell<Option<String>>);

impl Global for Said {}

impl SmartAssist {
    /// The window's assistant, made empty. Nothing is read until [`Self::ready`] is asked for.
    pub(crate) fn new() -> Self {
        Self {
            assist: Arc::new(parking_lot::Mutex::new(None)),
            dir: RefCell::new(None),
            plan: RefCell::new(None),
            explain: RefCell::new(None),
            busy: Cell::new(false),
            seen: RefCell::new(Settings::default()),
            models_seen: RefCell::new(Vec::new()),
            key_seen: Cell::new(false),
            model_seen: RefCell::new(None),
            timeout_ms: Arc::new(AtomicU32::new(45_000)),
            offline: Arc::new(AtomicBool::new(false)),
            progress: Arc::new(AtomicU64::new(0)),
            last: Arc::new(parking_lot::Mutex::new(None)),
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Puts the assistant in the app's globals, once per app, with the folder its two files live
    /// in. Nothing is read here: the settings, the cache and the kept chat wait for
    /// [`Self::ready`], so opening Atheer never touches the disk for this feature.
    pub(crate) fn init(cx: &mut App, dir: Option<PathBuf>) {
        if !cx.has_global::<Self>() {
            let assist = Self::new();
            *assist.dir.borrow_mut() = dir;
            cx.set_global(assist);
        }
    }

    pub(crate) fn global(cx: &App) -> &Self {
        cx.global::<Self>()
    }

    /// The assistant itself, for a background thread: the panel takes it there so a slow answer
    /// never holds the window.
    pub(crate) fn handle(&self) -> Arc<parking_lot::Mutex<Option<Assist>>> {
        Arc::clone(&self.assist)
    }

    /// The assistant, built the first time something asks for it: the panel opening, its settings
    /// page, or "explain this error". Every other method answers with defaults until then, and
    /// nothing is read at startup.
    pub(crate) fn ready(&self) {
        // A turn has the assistant out of its slot. Building another one now would read the
        // settings, the key and the kept chat again on the main thread, and then throw the
        // running conversation away when it put the new one back.
        if self.busy.get() {
            return;
        }
        let built = self.assist.lock().is_some();
        if built {
            return;
        }
        let Some(dir) = self.dir.borrow().clone() else {
            return;
        };
        // The real parts, not `Assist::new`'s session-only ones: the key goes to Windows'
        // Credential Manager and the calls go through Atheer's own HTTPS.
        let mut assist = Assist::with_parts(
            spoken(atheer_smart_assist::cache::load_settings(&dir)),
            key_store(),
            Arc::new(AppTransport {
                offline: Arc::clone(&self.offline),
                progress: Arc::clone(&self.progress),
                timeout_ms: Arc::clone(&self.timeout_ms),
                last: Arc::clone(&self.last),
            }),
        );
        assist.set_cancel(Arc::clone(&self.cancel));
        // The local reader is asked before any model, every time.
        assist.set_local(crate::basit_reader::Basit::embedded());
        self.remember_timeout(assist.settings());
        self.remember_offline(assist.settings());
        assist.attach_dir(dir);
        // The kept chat comes back with the settings that asked for it.
        assist.restore_history();
        *self.assist.lock() = Some(assist);
    }

    /// Says something on the Smart Assist settings page, and redraws it.
    pub(crate) fn say(cx: &mut App, text: String) {
        if !cx.has_global::<Said>() {
            cx.set_global(Said(RefCell::new(None)));
        }
        *cx.global::<Said>().0.borrow_mut() = Some(text);
        cx.refresh_windows();
    }

    /// The last thing said there, if anything has been.
    pub(crate) fn said(cx: &App) -> Option<String> {
        cx.try_global::<Said>()
            .and_then(|said| said.0.borrow().clone())
    }

    /// The settings, as the page draws them. A copy: the page edits through [`Self::change`].
    /// This is called while the window draws, so it never waits: a turn holds the assistant for
    /// as long as the network takes, and waiting for it here froze the whole window.
    pub(crate) fn settings(&self) -> Settings {
        let Some(slot) = self.assist.try_lock() else {
            return self.seen.borrow().clone();
        };
        let Some(assist) = slot.as_ref() else {
            return self.seen.borrow().clone();
        };
        let settings = assist.settings().clone();
        drop(slot);
        *self.seen.borrow_mut() = settings.clone();
        settings
    }

    /// Whether the assistant is set to work without the internet. The settings row reads it
    /// here, from the same atomic the transport does, rather than from the copy the window took
    /// before the turn: a row drawn mid-turn shows what the assistant will actually do, and a
    /// click on it is never measured against a state that has moved.
    pub(crate) fn offline(&self) -> bool {
        self.offline.load(Ordering::Relaxed)
    }

    /// The models the chain would try, for the picker. Never waits: a turn holds the assistant
    /// for as long as the network takes, and the page draws while it does.
    pub(crate) fn models(&self) -> Vec<String> {
        let Some(slot) = self.assist.try_lock() else {
            return self.models_seen.borrow().clone();
        };
        let Some(assist) = slot.as_ref() else {
            return self.models_seen.borrow().clone();
        };
        let names = assist.models();
        drop(slot);
        *self.models_seen.borrow_mut() = names.clone();
        names
    }

    /// How many pieces of a streamed answer have arrived so far. It only ever goes up: the panel
    /// compares it with the last number it saw, so a change means the reply is still being
    /// written, however long the whole of it takes.
    pub(crate) fn progress(&self) -> u64 {
        self.progress.load(Ordering::Relaxed)
    }

    /// Changes the settings and writes them next to the cache.
    pub(crate) fn change(&self, f: impl FnOnce(&mut Settings)) {
        let mut slot = self.assist.lock();
        let Some(assist) = slot.as_mut() else { return };
        let mut settings = assist.settings().clone();
        f(&mut settings);
        let settings = spoken(settings);
        self.remember_timeout(&settings);
        self.remember_offline(&settings);
        assist.set_settings(settings);
    }

    /// The key, as the page shows it: saved or not.
    /// The model the crate will try first, once it has a list of them: the settings page's status
    /// line, and what makes a report like "no answer" diagnosable.
    pub(crate) fn active_model(&self) -> Option<String> {
        let Some(slot) = self.assist.try_lock() else {
            return self.model_seen.borrow().clone();
        };
        let Some(assist) = slot.as_ref() else {
            return self.model_seen.borrow().clone();
        };
        let model = assist.active_model().map(str::to_owned);
        drop(slot);
        *self.model_seen.borrow_mut() = model.clone();
        model
    }

    pub(crate) fn has_key(&self) -> bool {
        let Some(slot) = self.assist.try_lock() else {
            return self.key_seen.get();
        };
        let Some(assist) = slot.as_ref() else {
            return self.key_seen.get();
        };
        let has = assist.has_key();
        drop(slot);
        self.key_seen.set(has);
        has
    }

    pub(crate) fn save_key(&self, key: &str) -> Result<(), String> {
        let mut slot = self.assist.lock();
        let Some(assist) = slot.as_mut() else {
            return Err("the assistant isn't ready yet".to_owned());
        };
        assist.save_key(key)
    }

    pub(crate) fn delete_key(&self) -> Result<(), String> {
        let mut slot = self.assist.lock();
        let Some(assist) = slot.as_mut() else {
            return Err("the assistant isn't ready yet".to_owned());
        };
        assist.delete_key()
    }

    /// Starts a message. The panel feeds it what the app found until it is answered.
    pub(crate) fn begin(&self, text: &str, ctx: &Ctx, host: &dyn Host) -> Step {
        // Taken out of the slot, not locked inside it: a turn waits on the network, and the
        // window draws on the main thread. Holding the lock across that wait is what froze the
        // whole window in 0.17.8 — every reader on the main thread waited with it.
        // A new message is a new intent: whatever the last cancel button set is done with.
        self.cancel.store(false, Ordering::Relaxed);
        let Some(mut assist) = self.assist.lock().take() else {
            return Step::Failed(Outcome::Error("the assistant isn't ready yet".to_owned()));
        };
        self.busy.set(true);
        let step = self.with_last_attempt(assist.begin(text, ctx, host));
        *self.assist.lock() = Some(assist);
        self.busy.set(false);
        if let Step::Done(answer) = &step
            && let Some(plan) = &answer.plan
        {
            *self.plan.borrow_mut() = Some(plan.clone());
        }
        step
    }

    /// The app's answer to a step's ask.
    pub(crate) fn feed(&self, result: serde_json::Value, host: &dyn Host) -> Step {
        // As in [`Self::begin`]: out of the slot for the length of the call.
        let Some(mut assist) = self.assist.lock().take() else {
            return Step::Failed(Outcome::Error("the assistant isn't ready yet".to_owned()));
        };
        self.busy.set(true);
        let step = self.with_last_attempt(assist.feed(result, host));
        *self.assist.lock() = Some(assist);
        self.busy.set(false);
        if let Step::Done(answer) = &step
            && let Some(plan) = &answer.plan
        {
            *self.plan.borrow_mut() = Some(plan.clone());
        }
        step
    }

    /// What the transport's last call did, if anything has been asked yet. Never waits.
    pub(crate) fn last_attempt(&self) -> Option<String> {
        let slot = self.last.try_lock();
        let held = slot.as_ref()?;
        held.as_ref().cloned()
    }

    /// The window's error line says what the last call did, so a report like "it just failed" can
    /// be read without opening a log file.
    fn with_last_attempt(&self, step: Step) -> Step {
        match step {
            Step::Failed(Outcome::Error(said)) => {
                let said = match self.last_attempt() {
                    Some(last) => format!("{said} · آخر محاولة: {last}"),
                    None => said,
                };
                Step::Failed(Outcome::Error(said))
            }
            other => other,
        }
    }

    /// Puts the "no internet" switch where the transport reads it.
    fn remember_offline(&self, settings: &Settings) {
        self.offline.store(settings.offline, Ordering::Relaxed);
    }

    /// Puts the settings' wait where the transport reads it.
    fn remember_timeout(&self, settings: &Settings) {
        self.timeout_ms
            .store(settings.timeout_s.saturating_mul(1000), Ordering::Relaxed);
    }

    /// The window's cancel button. The call already on the wire cannot be interrupted (the HTTP
    /// stack is inside a blocking read), but nothing is started after it: no retry, no next
    /// model, no next round, and the answer that lands is dropped by the panel's generation.
    /// Never waits, so a click cannot freeze the window.
    pub(crate) fn cancel_turn(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// Stops waiting out a quota window: the next message goes out as soon as it is asked for.
    /// A click on the window's thread never waits for a turn that is out on the network.
    pub(crate) fn cancel_wait(&self) {
        let Some(mut slot) = self.assist.try_lock() else {
            return;
        };
        if let Some(assist) = slot.as_mut() {
            assist.cancel_wait();
        }
    }

    /// "Explain this error": what the queue's own message means, and what to do that is safe.
    pub(crate) fn set_explanation(&self, job: u64, explanation: Explanation) {
        *self.explain.borrow_mut() = Some((job, explanation));
    }

    /// The explanation for this job, if the model has given one.
    pub(crate) fn explanation(&self, job: u64) -> Option<Explanation> {
        self.explain
            .borrow()
            .as_ref()
            .filter(|(about, _)| *about == job)
            .map(|(_, lines)| lines.clone())
    }

    /// Hands the card the plan the answer carried. The panel's steps come back on a thread that
    /// holds the assistant itself, so this is the one place the window can file them: a plan left
    /// in the answer alone is a note promising a card that never comes.
    pub(crate) fn set_plan(&self, plan: Plan) {
        *self.plan.borrow_mut() = Some(plan);
    }

    /// The plan the card is showing.
    pub(crate) fn plan(&self) -> Option<Plan> {
        self.plan.borrow().clone()
    }

    /// Ticks or unticks one row of the card.
    pub(crate) fn tick(&self, at: usize, on: bool) {
        if let Some(plan) = self.plan.borrow_mut().as_mut()
            && let Some(item) = plan.items.get_mut(at)
            && item.refused.is_none()
        {
            item.selected = on;
        }
    }

    /// The card's "select all" / "clear".
    pub(crate) fn tick_all(&self, on: bool) {
        if let Some(plan) = self.plan.borrow_mut().as_mut() {
            plan.select_all(on);
        }
    }

    /// The card's clash choice.
    pub(crate) fn settle_clashes(&self, number: bool, host: &dyn Host) {
        if let Some(plan) = self.plan.borrow_mut().as_mut() {
            plan.resolve(
                if number {
                    atheer_smart_assist::plan::OnClash::Number
                } else {
                    atheer_smart_assist::plan::OnClash::Skip
                },
                |path| host.exists(path),
            );
        }
    }

    pub(crate) fn forget_plan(&self) {
        *self.plan.borrow_mut() = None;
    }

    /// The mode the conversation is in, as the line above the box says it. `None` when the user
    /// has not chosen one: the layer reads each message on its own.
    pub(crate) fn say_label(&self) -> Option<String> {
        let slot = self.assist.try_lock()?;
        let assist = slot.as_ref()?;
        let say = assist.say()?;
        let lang = if rust_i18n::locale().to_string() == "en" {
            Lang::En
        } else {
            Lang::Ar
        };
        Some(say.label(lang).to_owned())
    }

    /// The plan the card is showing, taken out so the caller can build its batch without
    /// holding a borrow of the global while it uses the `App`.
    pub(crate) fn take_plan(&self) -> Option<Plan> {
        self.plan.borrow_mut().take()
    }
}

/// "Test the connection and find the model", on whichever thread the caller is on: the settings
/// page runs it on a background one, so a slow network never holds the window.
pub(crate) fn test_connection_on(
    handle: &Arc<parking_lot::Mutex<Option<Assist>>>,
) -> Result<Vec<String>, String> {
    let mut slot = handle.lock();
    let Some(assist) = slot.as_mut() else {
        return Err("the assistant isn't ready yet".to_owned());
    };
    assist.test_connection().map_err(|err| err.to_string())
}

/// "Explain this error", on whichever thread the caller is on: the queue's button calls it on a
/// background one, so the window keeps drawing while the model answers.
pub(crate) fn explain_on(
    handle: &Arc<parking_lot::Mutex<Option<Assist>>>,
    error: &str,
) -> Result<Explanation, String> {
    let mut slot = handle.lock();
    let Some(assist) = slot.as_mut() else {
        return Err("the assistant isn't ready yet".to_owned());
    };
    assist.explain_error(error)
}

/// "Suggest a pattern" for Batch Rename, on whichever thread the caller is on: the picked names
/// go out, the pattern comes back, and the names it makes of the whole selection come back with
/// it. The crate compiled and ran the pattern over them before this returned.
pub(crate) fn suggest_pattern_on(
    handle: &Arc<parking_lot::Mutex<Option<Assist>>>,
    samples: &[String],
    names: &[String],
) -> Result<(String, String, Vec<String>), String> {
    let mut slot = handle.lock();
    let Some(assist) = slot.as_mut() else {
        return Err("the assistant isn't ready yet".to_owned());
    };
    let suggestion = assist.suggest_regex(samples)?;
    let renumbered = atheer_smart_assist::regex_samples::renumber(&suggestion, names)?;
    Ok((suggestion.pattern, suggestion.note, renumbered))
}

/// Turns a plan's ticked rows into the operations the queue runs, and records one Undo for the
/// whole batch. The steps are returned rather than run here: running them is the explorer's job
/// (it owns the queue, the progress and the failure dialogs).
pub(crate) fn batch_ops(
    cx: &mut App,
    mut plan: Plan,
    exists: impl Fn(&std::path::Path) -> bool,
) -> Vec<FileOp> {
    plan.resolve(atheer_smart_assist::plan::OnClash::Skip, &exists);
    let mut steps = Vec::new();
    let mut put_back = Vec::new();
    let mut created = Vec::new();
    // The shelf is not a change to any file: the rows that only put things on it are done here,
    // and the rest go through the queue as one batch.
    let shelved: Vec<(std::path::PathBuf, bool)> = plan
        .runnable()
        .into_iter()
        .filter(|item| item.action.kind == ActionKind::AddToShelf)
        .map(|item| (item.action.path.clone(), false))
        .collect();
    let taken_off: Vec<std::path::PathBuf> = plan
        .runnable()
        .into_iter()
        .filter(|item| item.action.kind == ActionKind::RemoveFromShelf)
        .map(|item| item.action.path.clone())
        .collect();
    // A shell verb is the system's own: print, share, compress, open with. It runs here, on the
    // path the row names, and it is not a file operation this app queues.
    let verbs: Vec<(std::path::PathBuf, String)> = plan
        .runnable()
        .into_iter()
        .filter(|item| item.action.kind == ActionKind::ShellVerb)
        .filter_map(|item| {
            item.action
                .name
                .clone()
                .map(|verb| (item.action.path.clone(), verb))
        })
        .collect();
    for (path, verb) in verbs {
        run_shell_verb(&path, &verb);
    }
    let emptied = plan
        .runnable()
        .into_iter()
        .any(|item| item.action.kind == ActionKind::ClearShelf);
    if !shelved.is_empty() || !taken_off.is_empty() || emptied {
        let shelf = crate::shelf::ShelfStore::global(cx);
        shelf.update(cx, |shelf, cx| {
            if emptied {
                shelf.clear(cx);
            }
            if !shelved.is_empty() {
                shelf.add(shelved, cx);
            }
            for path in taken_off {
                shelf.remove(&path, cx);
            }
        });
    }
    for item in plan.runnable() {
        if matches!(
            item.action.kind,
            ActionKind::AddToShelf
                | ActionKind::RemoveFromShelf
                | ActionKind::ClearShelf
                | ActionKind::ShellVerb
        ) {
            continue;
        }
        if let Some((op, undo)) = to_op(item) {
            match undo {
                Some(BatchUndo::PutBack(item)) => put_back.push(item),
                Some(BatchUndo::Remove(path)) => created.push(path),
                // A recycle is undone from the Recycle Bin itself, which Atheer already does.
                None => {}
            }
            steps.push(op);
        }
    }
    if steps.is_empty() {
        return steps;
    }
    let undo = if put_back.is_empty() {
        Undo::Remove(created)
    } else {
        Undo::PutBack(put_back)
    };
    crate::explorer::ops::UndoHistory::push(cx, "op.smart_assist", undo, None, true);
    steps
}

/// The system's verb, where the system has one: print, share, compress, extract, open with. The
/// call is Windows-only, so the other platforms take the row and do nothing with it.
fn run_shell_verb(path: &std::path::Path, verb: &str) {
    #[cfg(windows)]
    {
        let _ = crate::platform::sys::run_shell_verb(path.to_path_buf(), verb.to_owned());
    }
    #[cfg(not(windows))]
    {
        let _ = (path, verb);
    }
}

/// What undoing one step means, before the batch's entry is built.
enum BatchUndo {
    PutBack(PutBack),
    Remove(PathBuf),
}

/// One plan row as the queue's operation, with what undoing it means.
fn to_op(item: &PlanItem) -> Option<(FileOp, Option<BatchUndo>)> {
    let action = &item.action;
    let name = |path: &std::path::Path| {
        path.file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let parent = |path: &std::path::Path| path.parent().map(std::path::Path::to_path_buf);
    match action.kind {
        ActionKind::CreateFolder => {
            let parent = parent(&action.path)?;
            Some((
                FileOp::NewFolder {
                    parent,
                    name: name(&action.path),
                },
                Some(BatchUndo::Remove(action.path.clone())),
            ))
        }
        ActionKind::CreateFile => {
            let parent = parent(&action.path)?;
            Some((
                FileOp::NewFile {
                    parent,
                    name: name(&action.path),
                },
                Some(BatchUndo::Remove(action.path.clone())),
            ))
        }
        ActionKind::MoveFile => {
            let dest = action.to.clone()?;
            let from = action.path.clone();
            let back = PutBack {
                now: from.to_string_lossy().into_owned(),
                parent: parent(&from)?,
                name: name(&from),
            };
            Some((
                FileOp::Move {
                    sources: vec![from],
                    dest,
                },
                Some(BatchUndo::PutBack(back)),
            ))
        }
        ActionKind::RenameFile => {
            let new_name = action.name.clone()?;
            let back = PutBack {
                now: action.path.to_string_lossy().into_owned(),
                parent: parent(&action.path)?,
                name: name(&action.path),
            };
            Some((
                FileOp::Rename {
                    path: action.path.clone(),
                    new_name,
                },
                Some(BatchUndo::PutBack(back)),
            ))
        }
        // A recycle is undone from the Recycle Bin itself, which Atheer already does; the batch
        // entry here covers the rest of the steps.
        ActionKind::MoveToTrash => Some((
            FileOp::Delete {
                paths: vec![action.path.clone()],
                recycle: true,
            },
            None,
        )),
        ActionKind::CopyFile => {
            let dest = action.to.clone()?;
            let copy = dest.join(name(&action.path));
            Some((
                FileOp::Copy {
                    sources: vec![action.path.clone()],
                    dest,
                },
                // Undoing a copy is taking the copy away: the original never moved.
                Some(BatchUndo::Remove(copy)),
            ))
        }
        // Handled before the queue is built: the shelf is not a file operation, and a folder that
        // is opened is navigation.
        ActionKind::AddToShelf
        | ActionKind::RemoveFromShelf
        | ActionKind::ClearShelf
        | ActionKind::OpenFolder
        | ActionKind::ShellVerb
        | ActionKind::GoBack
        | ActionKind::RunCommand => None,
    }
}

/// The headers as the system's HTTP call wants them: one `Name: value` line each. It takes whole
/// lines — a bare name and a bare value on their own are not headers, and Windows answers that
/// with "the parameter is incorrect" before anything leaves the machine.
fn header_lines(headers: &[(&str, &str)]) -> Vec<String> {
    headers
        .iter()
        .map(|(name, value)| format!("{name}: {}", value.trim()))
        .collect()
}

/// Where the key is kept: Windows' Credential Manager (DPAPI-sealed, per user), or the session's
/// own store where there is no vault — there the key lasts as long as Atheer runs.
/// The crate writes its own sentences (a refused key, a spent quota, a name Google doesn't have):
/// it is told which language the app is showing so those arrive in it.
fn spoken(mut settings: Settings) -> Settings {
    settings.lang = if rust_i18n::locale().to_string() == "en" {
        Lang::En
    } else {
        Lang::Ar
    };
    settings
}

fn key_store() -> Box<dyn KeyStore> {
    #[cfg(windows)]
    {
        Box::new(atheer_smart_assist::secret::WindowsVault::new())
    }
    #[cfg(not(windows))]
    {
        Box::new(atheer_smart_assist::secret::MemoryStore::new())
    }
}

/// The app's HTTPS, as the crate wants it.
///
/// Atheer's own HTTPS: a GET for the model list, a POST for a turn, both through
/// `platform::http` so Windows' certificate store and proxy settings apply.
pub(crate) struct AppTransport {
    /// The "no internet" switch: nothing leaves this PC while it is on.
    offline: Arc<AtomicBool>,
    /// The panel's sign that the answer is still coming, one step per piece received.
    progress: Arc<AtomicU64>,
    /// The wait the settings page writes, in milliseconds. The transport is built once and the
    /// number changes under it, so it is read on every call.
    timeout_ms: Arc<AtomicU32>,
    /// What the last call did: the status, how long it took and the model. The window shows it
    /// under a failure, so a report like "it just failed" can be read without opening a log file.
    /// No key, no header, no body.
    last: Arc<parking_lot::Mutex<Option<String>>>,
}

/// The model a call was for, taken from the URL it went to.
fn model_in(url: &str) -> &str {
    url.rsplit_once("/models/")
        .map_or("", |(_, rest)| rest)
        .split(':')
        .next()
        .unwrap_or("")
}

/// The model, for a log line that has to say which one failed even when the address is
/// redacted on its way to whoever reads the log. `-` for a call that names no model.
fn model_label(url: &str) -> &str {
    let model = model_in(url);
    if model.is_empty() { "-" } else { model }
}

/// The URL as it may be written down: no query string, which is where a key would ride if one
/// ever did. The key itself travels in a header and never reaches a log line.
fn shown_url(url: &str) -> &str {
    url.split('?').next().unwrap_or(url)
}

/// The first words of a reply on one line: Google's own reason, capped so a log line stays a log
/// line. The request's body never goes to a log, and the key travels in a header.
fn head_of(text: &str) -> String {
    let flat: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(200)
        .collect();
    flat.trim().to_owned()
}

/// Which kind of failure an HTTP error is. The user is told a different thing for each, because
/// the thing to do about it is different: check the connection, wait longer, fix the key, or
/// report the app. The system's own code decides it for a system failure, since that code is the
/// only thing that tells a short wait from a dead line.
fn kind_of(err: &HttpError) -> TransportKind {
    match err {
        // Something answered, and it wasn't Google: a proxy's 407, a captive portal's page.
        HttpError::Status(_) => TransportKind::Refused,
        // Nothing to do with the network: the URL was wrong, the HTTP stack wasn't there, or the
        // system wouldn't take the request.
        HttpError::NotHttps { .. }
        | HttpError::BadUrl { .. }
        | HttpError::Write(_)
        | HttpError::NotText(_)
        | HttpError::Stopped => TransportKind::Local,
        // A model answers in one piece at the end, so 12002 is the wait running out on an answer
        // that was still coming, not a dead line. The rest of WinHTTP's own codes are the
        // network's (no such host, can't connect, TLS); the ones left over are the request the
        // app built (87 is a parameter WinHTTP wouldn't take).
        HttpError::System(_) => match err.code() {
            Some(12002) => TransportKind::Slow,
            Some(12007 | 12029 | 12037 | 12038 | 12044 | 12045 | 12057 | 12169 | 12175) => {
                TransportKind::Network
            }
            Some(_) => TransportKind::Local,
            // Nothing to read a code from: the network is the one worth assuming, because it is
            // the one the user can do something about.
            None => TransportKind::Network,
        },
    }
}

/// A failed call: written down by its reason and how long it waited, and handed to the crate as
/// the kind of failure it is. The log line holds the address without its query string, the
/// elapsed time and the system's own words: no key, no header, no request body.
fn failed(verb: &str, url: &str, err: HttpError, began: std::time::Instant) -> TransportError {
    log::warn!(
        "smart assist: {verb} model={} {} failed after {} ms: {err}",
        model_label(url),
        shown_url(url),
        began.elapsed().as_millis()
    );
    TransportError::of(kind_of(&err), err.to_string())
}

impl Transport for AppTransport {
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<Reply, TransportError> {
        if self.offline.load(Ordering::Relaxed) {
            return Err(offline_error());
        }
        let lines = header_lines(headers);
        let flat: Vec<&str> = lines.iter().map(String::as_str).collect();
        let began = std::time::Instant::now();
        let (status, body) = crate::platform::http::get_text_with_status(url, &flat)
            .map_err(|err| failed("GET", url, err, began))?;
        // The URL carries no key (it goes in a header), so it is safe to write down; the status
        // is what tells a 403 from a dead network, and the time says whether the wait was long.
        log::info!(
            "smart assist: GET model={} {} -> {status} in {} ms",
            model_label(url),
            shown_url(url),
            began.elapsed().as_millis()
        );
        Ok(Reply::new(status, body))
    }

    fn post_json(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        body: &str,
    ) -> Result<Reply, TransportError> {
        if self.offline.load(Ordering::Relaxed) {
            return Err(offline_error());
        }
        let lines = header_lines(headers);
        let flat: Vec<&str> = lines.iter().map(String::as_str).collect();
        let began = std::time::Instant::now();
        // A wait of zero means "no timeout" to the HTTP stack: the settings page never writes
        // one, and this keeps a hand-edited file from turning a message into a call that never
        // ends.
        let wait = i32::try_from(self.timeout_ms.load(Ordering::Relaxed))
            .unwrap_or(45_000)
            .max(15_000);
        let (status, text) = crate::platform::http::post_json(url, &flat, body, wait)
            .map_err(|err| failed("POST", url, err, began))?;
        // The status, how long the answer took and Google's own first words: a refused request,
        // a slow answer and a dead line all read the same in the panel, and this is the line that
        // tells them apart.
        log::info!(
            "smart assist: POST model={} {} -> {status} in {} ms: {}",
            model_label(url),
            shown_url(url),
            began.elapsed().as_millis(),
            head_of(&text)
        );
        self.note(url, status, began.elapsed().as_millis(), &text);
        Ok(Reply::new(status, text))
    }

    fn post_json_stream(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        body: &str,
        on_chunk: &mut dyn FnMut(&str),
    ) -> Result<Reply, TransportError> {
        if self.offline.load(Ordering::Relaxed) {
            return Err(offline_error());
        }
        let lines = header_lines(headers);
        let flat: Vec<&str> = lines.iter().map(String::as_str).collect();
        let began = std::time::Instant::now();
        // A wait of zero means "no timeout" to the HTTP stack: the settings page never writes
        // one, and this keeps a hand-edited file from turning a message into a call that never
        // ends.
        let wait = i32::try_from(self.timeout_ms.load(Ordering::Relaxed))
            .unwrap_or(45_000)
            .max(15_000);
        // Every piece that arrives is written down before it goes on: this is what tells the
        // panel the reply is still being written, so its watchdog measures silence rather than
        // the length of an answer.
        let progress = Arc::clone(&self.progress);
        let mut ticks = |chunk: &str| {
            progress.fetch_add(1, Ordering::Relaxed);
            on_chunk(chunk);
        };
        let (status, text) =
            crate::platform::http::post_json_stream(url, &flat, body, wait, &mut ticks)
                .map_err(|err| failed("POST", url, err, began))?;
        log::info!(
            "smart assist: POST (stream) model={} {} -> {status} in {} ms: {}",
            model_label(url),
            shown_url(url),
            began.elapsed().as_millis(),
            head_of(&text)
        );
        self.note(url, status, began.elapsed().as_millis(), &text);
        Ok(Reply::new(status, text))
    }
}

/// What a call answers while the "no internet" switch is on: the app's own refusal, said plainly,
/// and never a network failure, because the network was never tried.
fn offline_error() -> TransportError {
    TransportError::of(
        TransportKind::Local,
        "the assistant is set to work without the internet",
    )
}

impl AppTransport {
    /// Writes down what the last call did, for the window's error line.
    fn note(&self, url: &str, status: u16, ms: u128, text: &str) {
        let line = format!(
            "{status} في {ms} مللي · الموديل {} · {}",
            model_in(url),
            head_of(text)
        );
        *self.last.lock() = Some(line);
    }
}
