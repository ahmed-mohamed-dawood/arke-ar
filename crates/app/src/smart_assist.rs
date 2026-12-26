// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Smart Assist in the app: the state the screens share, the transport it sends through, the host
//! it reads the disk through, and the hop from a ticked plan into Atheer's own operations queue.
//!
//! The rules are all in `arke-smart-assist`; this module is the thin binding the spec asks for:
//! it holds one [`Assist`] for the window, loads it the first time something asks for it (never at
//! startup), and hands the crate what only the app knows — the folder the user is looking at, the
//! index's search, the shelf, and the queue that runs a batch with one Undo.

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{App, Global};
use serde_json::Value;

use arke_smart_assist::assist::{Assist, Ctx, Outcome, Step};
use arke_smart_assist::error_explain::Explanation;
use arke_smart_assist::host::Host;
use arke_smart_assist::http::{Reply, Transport, TransportError};
use arke_smart_assist::plan::{ActionKind, Plan, PlanItem};
use arke_smart_assist::secret::KeyStore;
use arke_smart_assist::settings::{Lang, Settings};

use arke_platform::types::{FileOp, PutBack, Undo};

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
        }
    }

    /// Puts the assistant in the app's globals, once per app, with the folder its two files live
    /// in. Nothing is read here: the settings, the cache and the kept chat wait for
    /// [`Self::ready`], so opening Arke never touches the disk for this feature.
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
        let built = self.assist.lock().is_some();
        if built {
            return;
        }
        let Some(dir) = self.dir.borrow().clone() else {
            return;
        };
        // The real parts, not `Assist::new`'s session-only ones: the key goes to Windows'
        // Credential Manager and the calls go through Arke's own HTTPS.
        let mut assist = Assist::with_parts(
            spoken(arke_smart_assist::cache::load_settings(&dir)),
            key_store(),
            Arc::new(AppTransport),
        );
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
    pub(crate) fn settings(&self) -> Settings {
        match self.assist.lock().as_ref() {
            Some(assist) => assist.settings().clone(),
            None => Settings::default(),
        }
    }

    /// Changes the settings and writes them next to the cache.
    pub(crate) fn change(&self, f: impl FnOnce(&mut Settings)) {
        let mut slot = self.assist.lock();
        let Some(assist) = slot.as_mut() else { return };
        let mut settings = assist.settings().clone();
        f(&mut settings);
        assist.set_settings(spoken(settings));
    }

    /// The key, as the page shows it: saved or not.
    /// The model the crate will try first, once it has a list of them: the settings page's status
    /// line, and what makes a report like "no answer" diagnosable.
    pub(crate) fn active_model(&self) -> Option<String> {
        self.assist
            .lock()
            .as_ref()
            .and_then(|assist| assist.active_model().map(str::to_owned))
    }

    pub(crate) fn has_key(&self) -> bool {
        self.assist
            .lock()
            .as_ref()
            .is_some_and(|assist| assist.has_key())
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
        let mut slot = self.assist.lock();
        let Some(assist) = slot.as_mut() else {
            return Step::Failed(Outcome::Error("the assistant isn't ready yet".to_owned()));
        };
        let step = assist.begin(text, ctx, host);
        if let Step::Done(answer) = &step
            && let Some(plan) = &answer.plan
        {
            *self.plan.borrow_mut() = Some(plan.clone());
        }
        step
    }

    /// The app's answer to a step's ask.
    pub(crate) fn feed(&self, result: serde_json::Value, host: &dyn Host) -> Step {
        let mut slot = self.assist.lock();
        let Some(assist) = slot.as_mut() else {
            return Step::Failed(Outcome::Error("the assistant isn't ready yet".to_owned()));
        };
        let step = assist.feed(result, host);
        if let Step::Done(answer) = &step
            && let Some(plan) = &answer.plan
        {
            *self.plan.borrow_mut() = Some(plan.clone());
        }
        step
    }

    /// Stops waiting out a quota window: the next message goes out as soon as it is asked for.
    pub(crate) fn cancel_wait(&self) {
        let mut slot = self.assist.lock();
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
                    arke_smart_assist::plan::OnClash::Number
                } else {
                    arke_smart_assist::plan::OnClash::Skip
                },
                |path| host.exists(path),
            );
        }
    }

    pub(crate) fn forget_plan(&self) {
        *self.plan.borrow_mut() = None;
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
    let renumbered = arke_smart_assist::regex_samples::renumber(&suggestion, names)?;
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
    plan.resolve(arke_smart_assist::plan::OnClash::Skip, &exists);
    let mut steps = Vec::new();
    let mut put_back = Vec::new();
    let mut created = Vec::new();
    for item in plan.runnable() {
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
/// own store where there is no vault — there the key lasts as long as Arke runs.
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
        Box::new(arke_smart_assist::secret::WindowsVault::new())
    }
    #[cfg(not(windows))]
    {
        Box::new(arke_smart_assist::secret::MemoryStore::new())
    }
}

/// The app's HTTPS, as the crate wants it.
///
/// Atheer's facade can GET a page as text but not POST one, and every Smart Assist call is a
/// POST. So this transport says so plainly instead of pretending the network is down; the POST
/// it needs is the second piece of this file still to be wired (`platform::http`).
pub(crate) struct AppTransport;

impl Transport for AppTransport {
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<Reply, TransportError> {
        let lines = header_lines(headers);
        let flat: Vec<&str> = lines.iter().map(String::as_str).collect();
        let (status, body) = crate::platform::http::get_text_with_status(url, &flat)
            .map_err(|err| TransportError::new(err.to_string()))?;
        // The URL carries no key (it goes in a header), so it is safe to write down; the status
        // is what tells a 403 from a dead network.
        log::info!("smart assist: GET {url} -> {status}");
        Ok(Reply::new(status, body))
    }

    fn post_json(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        body: &str,
    ) -> Result<Reply, TransportError> {
        let lines = header_lines(headers);
        let flat: Vec<&str> = lines.iter().map(String::as_str).collect();
        let (status, text) = crate::platform::http::post_json(url, &flat, body)
            .map_err(|err| TransportError::new(err.to_string()))?;
        Ok(Reply::new(status, text))
    }
}
