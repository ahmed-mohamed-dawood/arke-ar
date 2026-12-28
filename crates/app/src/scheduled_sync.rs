// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Scheduled folder sync: jobs that run themselves at a time of day (`settings::sync_jobs`).
//!
//! A job is one folder copied into another, one way, at a local time the user set: every day or
//! on one weekday. It runs while Atheer is running (a window open, or in the notification area); a
//! time that went by while Atheer was closed is caught up once, at the first start after, and the
//! job's line says it ran late. Nothing is ever taken from the source: the only thing a run can
//! remove is what only the target has, and only when the job mirrors.
//!
//! The copy itself is the app's own engine ([`Shell::file_op_settled`]) with the replacement
//! settled up front, so a run copies exactly as a paste does, asks nothing, and never writes over
//! something it wasn't told to: an item the engine can't replace is counted as failed and the run
//! goes on with the rest.
//!
//! What each job's last run did is kept in `sync-state.json` under the roaming folder, written
//! after every run, so the Settings page can show it after a restart: the user is told what Atheer
//! did on its own, and when it did it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, SystemTime};

use atheer_core::scheduled_sync::{Item, Repeat, fits, plan};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::shell::{FileOp, Landing, OpProgress, Placed, Seen, SettledOp, Shell, ShellError};

/// How often the thread looks at the clock. A run starts within this of its time.
const TICK: Duration = Duration::from_secs(20);

/// Where the last runs are kept, under the roaming folder.
const STATE_FILE: &str = "sync-state.json";

/// How far behind its time a run has to be to count as late: a look at the clock lands within a
/// tick of the time it was planned for, and Atheer closed over that time is further behind.
const LATE_AFTER: i64 = 300;

/// How deep a run goes into folders. A junction that points back up the tree would otherwise go
/// on for ever; deeper than this is not a folder anyone syncs.
const DEPTH_MAX: usize = 64;

/// A job as the settings hold it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct SyncJob {
    /// Its own id, which the runs' state is kept under; never empty.
    pub(crate) id: String,
    /// The name the user sees.
    pub(crate) name: String,
    /// The folder read from. Never written to.
    pub(crate) source: PathBuf,
    /// The folder written into.
    pub(crate) target: PathBuf,
    /// When it runs: every day or on one weekday, at a local time.
    pub(crate) repeat: Repeat,
    /// Remove from the target what the source doesn't have. Off unless the user says so.
    pub(crate) mirror: bool,
    /// Off: kept, and shown, but never run on its own.
    pub(crate) on: bool,
}

impl Default for SyncJob {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            source: PathBuf::new(),
            target: PathBuf::new(),
            repeat: Repeat::default(),
            mirror: false,
            on: true,
        }
    }
}

/// How a run ended.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Problem {
    /// Nothing went wrong.
    #[default]
    None,
    /// The folder read from isn't there (an unplugged drive, a renamed folder).
    SourceMissing,
    /// The folder written into isn't there.
    TargetMissing,
    /// The folder written into is the one read from, or inside it: a run would copy what the run
    /// before it wrote.
    Overlaps,
    /// The run couldn't go on: the system's own text for why.
    Stopped(String),
    /// Some items couldn't be copied or removed: the first one's text.
    Items(String),
}

impl Problem {
    /// Whether the run left something undone.
    pub(crate) fn is_trouble(&self) -> bool {
        !matches!(self, Self::None)
    }
}

/// What one job's last run did, and when it is due next.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct JobState {
    /// When it last ran, seconds since the epoch; 0 when it never has.
    pub(crate) ran_at: i64,
    /// When it is due next, seconds since the epoch; 0 until it has been planned.
    pub(crate) next: i64,
    /// Files and folders copied.
    pub(crate) copied: u64,
    /// Items removed from the target (a mirroring job).
    pub(crate) removed: u64,
    /// Bytes copied.
    pub(crate) bytes: u64,
    /// Items that couldn't be copied or removed.
    pub(crate) failed: u64,
    /// How it ended.
    pub(crate) problem: Problem,
    /// Its time had already gone (Atheer was closed): this run was the catch-up.
    pub(crate) late: bool,
    /// How long it took, in seconds.
    pub(crate) took: u64,
}

impl JobState {
    /// Whether it has ever run.
    pub(crate) fn has_run(&self) -> bool {
        self.ran_at != 0
    }
}

/// The file as it is kept: one state per job id.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    jobs: BTreeMap<String, JobState>,
}

/// What the thread and the page share.
struct Shared {
    /// The jobs, as the settings last had them.
    jobs: Vec<SyncJob>,
    /// Each job's last run and next time, by job id.
    states: BTreeMap<String, JobState>,
    /// Jobs asked to run now from the page ("Run now"), by id.
    asked: Vec<String>,
}

static SHARED: LazyLock<Mutex<Shared>> = LazyLock::new(|| Mutex::new(Shared::empty()));

impl Shared {
    /// Nothing loaded yet: the file is read by [`watch`], which runs once.
    fn empty() -> Self {
        Self {
            jobs: Vec::new(),
            states: BTreeMap::new(),
            asked: Vec::new(),
        }
    }

    /// The state as it is kept: a job that left the settings leaves with its state.
    fn saved(&self) -> Saved {
        Saved {
            jobs: self
                .states
                .iter()
                .filter(|(id, _)| self.jobs.iter().any(|job| &job.id == *id))
                .map(|(id, state)| (id.clone(), state.clone()))
                .collect(),
        }
    }
}

/// Starts the thread that runs the jobs, with the settings' jobs as they were at start. Called
/// once, after the first window: a run waits for the window, so a start doesn't compete with it.
///
/// A job whose time went while Atheer was closed is caught up by the first look at the clock: its
/// kept time is behind now, which is what [`tick`] runs.
pub(crate) fn watch(jobs: Vec<SyncJob>) {
    {
        let mut shared = SHARED.lock();
        shared.states = load();
    }
    set_jobs(jobs);
    atheer_platform::spawn_thread("scheduled-sync", move || {
        loop {
            std::thread::sleep(TICK);
            tick();
        }
    });
}

/// The settings' jobs, as the page last had them: the thread reads them at its next look, and a
/// job that is new or whose time changed gets its next time planned from now.
pub(crate) fn set_jobs(jobs: Vec<SyncJob>) {
    let clock = crate::platform::sys::clock();
    let mut shared = SHARED.lock();
    let before = std::mem::replace(&mut shared.jobs, jobs);
    let ids: Vec<String> = shared.jobs.iter().map(|job| job.id.clone()).collect();
    // A job that left the settings leaves with its state.
    shared.states.retain(|id, _| ids.contains(id));
    let jobs = shared.jobs.clone();
    for job in &jobs {
        let state = shared.states.entry(job.id.clone()).or_default();
        let was = before.iter().find(|old| old.id == job.id);
        let changed = was.is_none_or(|old| old.repeat != job.repeat || old.on != job.on);
        if state.next == 0 || changed {
            state.next = job
                .repeat
                .next_due(clock.now, clock.utc_offset)
                .unwrap_or(0);
            state.late = false;
        }
    }
}

/// Asks for `id` to run now, on the thread's next look. The run is recorded like any other, so
/// the page shows it.
pub(crate) fn run_now(id: &str) {
    let mut shared = SHARED.lock();
    if !shared.asked.iter().any(|asked| asked == id) {
        shared.asked.push(id.to_owned());
    }
}

/// A job's last run, as the page draws it.
pub(crate) fn state_of(id: &str) -> JobState {
    SHARED.lock().states.get(id).cloned().unwrap_or_default()
}

/// One look at the clock: runs what is due and what was asked for, then writes the state.
fn tick() {
    let clock = crate::platform::sys::clock();
    let mut due: Vec<(SyncJob, bool)> = Vec::new();
    {
        let mut shared = SHARED.lock();
        let asked = std::mem::take(&mut shared.asked);
        for job in &shared.jobs {
            if job.id.is_empty() {
                continue;
            }
            let asked_now = asked.iter().any(|id| id == &job.id);
            // "Run now" runs a job that is switched off too: the button says now, and the next
            // time is planned from the run.
            if !job.on && !asked_now {
                continue;
            }
            let when = shared.states.get(&job.id).map_or(0, |state| state.next);
            // A time that has gone is a run: the one planned, or the one Atheer was closed for.
            if asked_now || when == 0 || when <= clock.now {
                // Late only when it is well behind: a look at the clock lands within a tick of
                // the time it was planned for, which is on time.
                let late = !asked_now && when != 0 && clock.now - when > LATE_AFTER;
                due.push((job.clone(), late));
            }
        }
    }
    if due.is_empty() {
        return;
    }
    let shell = crate::platform::SystemShell;
    for (job, late) in due {
        let started = SystemTime::now();
        let mut state = run_job(&job, &shell);
        state.took = started.elapsed().unwrap_or_default().as_secs();
        state.ran_at = clock.now;
        state.late = late;
        state.next = job
            .repeat
            .next_due(clock.now, clock.utc_offset)
            .unwrap_or(0);
        log::info!(
            "scheduled sync {}: {} copied, {} removed, {} failed, next in {}s",
            job.id,
            state.copied,
            state.removed,
            state.failed,
            state.next.saturating_sub(clock.now)
        );
        let mut shared = SHARED.lock();
        // A job removed while it ran keeps nothing: its state went with it.
        if shared.jobs.iter().any(|other| other.id == job.id) {
            shared.states.insert(job.id.clone(), state);
        }
        save(&shared);
    }
}

/// Runs one job and says what it did.
fn run_job(job: &SyncJob, shell: &dyn Shell) -> JobState {
    let mut state = JobState::default();
    if !fits(&job.source, &job.target) {
        state.problem = Problem::Overlaps;
        return state;
    }
    if !job.source.is_dir() {
        state.problem = Problem::SourceMissing;
        return state;
    }
    if !job.target.is_dir() {
        state.problem = Problem::TargetMissing;
        return state;
    }
    let mut tally = Tally::default();
    sync_folder(&job.source, &job.target, job.mirror, shell, &mut tally, 0);
    state.copied = tally.copied;
    state.removed = tally.removed;
    state.bytes = tally.bytes;
    state.failed = tally.failed;
    state.problem = tally.problem;
    state
}

/// What one run has done so far.
#[derive(Default)]
struct Tally {
    copied: u64,
    removed: u64,
    bytes: u64,
    failed: u64,
    problem: Problem,
}

impl Tally {
    /// Keeps the first thing that went wrong: the line says one, not a list.
    fn went_wrong(&mut self, problem: Problem) {
        if !self.problem.is_trouble() {
            self.problem = problem;
        }
    }
}

/// Syncs one folder: what the source has and the target doesn't (or has older) is copied, and a
/// mirroring job removes what only the target has. Folders on both sides are gone into.
fn sync_folder(
    source: &Path,
    target: &Path,
    mirror: bool,
    shell: &dyn Shell,
    tally: &mut Tally,
    depth: usize,
) {
    if depth > DEPTH_MAX {
        log::warn!(
            "scheduled sync: {} is deeper than {DEPTH_MAX} folders, left as it is",
            source.display()
        );
        return;
    }
    let (source_items, target_items) = match (read_items(source), read_items(target)) {
        (Ok(source), Ok(target)) => (source, target),
        (Err(err), _) | (_, Err(err)) => {
            tally.failed += 1;
            tally.went_wrong(Problem::Stopped(err.to_string()));
            return;
        }
    };
    let work = plan(&source_items, &target_items, mirror);
    for name in &work.copy {
        let from = source.join(name);
        let to = target.join(name);
        let Some(item) = source_items.iter().find(|item| &item.name == name) else {
            continue;
        };
        if item.is_dir {
            if let Err(err) = std::fs::create_dir_all(&to) {
                tally.failed += 1;
                tally.went_wrong(Problem::Items(err.to_string()));
                continue;
            }
            tally.copied += 1;
            sync_folder(&from, &to, mirror, shell, tally, depth + 1);
        } else {
            match copy_file(shell, &from, target) {
                Ok(()) => {
                    tally.copied += 1;
                    tally.bytes += item.size;
                }
                Err(err) => {
                    tally.failed += 1;
                    tally.went_wrong(Problem::Items(err));
                }
            }
        }
    }
    for name in &work.remove {
        let path = target.join(name);
        let removed = if path.is_dir() {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
        match removed {
            Ok(()) => tally.removed += 1,
            Err(err) => {
                tally.failed += 1;
                tally.went_wrong(Problem::Items(err.to_string()));
            }
        }
    }
}

/// Copies one file over the target's copy of the same name, through the app's copy engine with
/// the replacement settled: no dialog, no name picked by the system, and an item that can't be
/// written over is refused rather than written somewhere else.
fn copy_file(shell: &dyn Shell, source: &Path, target: &Path) -> Result<(), String> {
    let Some(name) = source.file_name() else {
        return Err(format!("{} has no name", source.display()));
    };
    let dest = target.join(name);
    let mut replaced = Vec::new();
    if let Ok(meta) = std::fs::metadata(&dest) {
        replaced.push(Seen {
            path: dest.clone(),
            size: meta.len(),
            modified: meta.modified().ok(),
        });
    }
    let settled = SettledOp {
        op: FileOp::Copy {
            sources: vec![source.to_path_buf()],
            dest: target.to_path_buf(),
        },
        items: vec![Placed {
            source: source.to_path_buf(),
            folder: target.to_path_buf(),
            landing: Landing::Replaces,
        }],
        replaced,
        emptied: Vec::new(),
        drop_properties: false,
    };
    let progress = std::sync::Arc::new(OpProgress::default());
    // A run takes its turn with the window's own copies (`op_queue.rs`): two large transfers on
    // one drive are slower together than in turn, and a run is a large transfer.
    let claim = crate::op_queue::Claim::new(
        crate::op_queue::drive_keys(shell, [source, target]),
        [source, dest.as_path()],
        crate::op_queue::Load::Sized,
    );
    let Some(_turn) = crate::op_queue::enter(claim, true, &progress, || false) else {
        return Err("the copy was cancelled while it waited".to_owned());
    };
    match shell.file_op_settled(&settled, None, &progress).0 {
        Ok(_) => Ok(()),
        Err(ShellError::Items { failed }) => Err(failed.first().map_or_else(
            || "an item could not be written".to_owned(),
            |one| one.detail.clone(),
        )),
        Err(err) => Err(err.to_string()),
    }
}

/// One folder's items as a run sees them: the name, whether it is a folder, its size and when it
/// was last written. A folder that can't be read is an error; an item that can't is left out.
fn read_items(folder: &Path) -> std::io::Result<Vec<Item>> {
    let mut items = Vec::new();
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let is_dir = meta.is_dir();
        items.push(Item {
            name: entry.file_name().to_string_lossy().into_owned(),
            is_dir,
            size: if is_dir { 0 } else { meta.len() },
            modified: meta.modified().ok(),
        });
    }
    Ok(items)
}

/// Where the last runs are kept.
fn state_file() -> Option<PathBuf> {
    atheer_platform::paths::roaming_file(STATE_FILE)
}

/// The last runs as they were left, or nothing when the file is missing or unreadable.
fn load() -> BTreeMap<String, JobState> {
    let Some(path) = state_file() else {
        return BTreeMap::new();
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return BTreeMap::new();
    };
    match serde_json::from_str::<Saved>(&text) {
        Ok(saved) => saved.jobs,
        Err(err) => {
            log::warn!("scheduled sync: {} can't be read ({err})", path.display());
            BTreeMap::new()
        }
    }
}

/// Writes the last runs, through a temporary file so a crash can't leave half a file.
fn save(shared: &Shared) {
    let Some(path) = state_file() else {
        return;
    };
    let Ok(text) = serde_json::to_vec_pretty(&shared.saved()) else {
        return;
    };
    let tmp = path.with_extension("json.tmp");
    if let Err(err) = atheer_core::fs::replace_file(&path, &tmp, &text) {
        log::warn!("scheduled sync: the state could not be kept: {err}");
    }
}
