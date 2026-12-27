// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Converting a file into another format: the "Convert to" menu (`explorer/menu/convert.rs`) and
//! the two programs the conversions that Arke can't do itself need (`arke-convert`).
//!
//! Everything here is local. A conversion reads the file, runs the program on it and writes the
//! result beside it; the network is touched only to download one of the two programs, once, and
//! never again (`Engine::download`).
//!
//! The downloads are Arke's own, not Windows' installs: the files go into `%LOCALAPPDATA%\Arke\
//! engines`, are checked against the SHA-256 the build was made with, and are unpacked there. A
//! download that was stopped continues where it stopped (the file it writes stays), and a stopped
//! one is picked up by the same button.
//!
//! A conversion runs on a background thread with a card in the progress center: the fraction done
//! for FFmpeg (which reports it), a bar that only says "working" for LibreOffice (which doesn't),
//! and Cancel on both, which kills the program and deletes what it was writing.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};

use gpui::App;
use parking_lot::Mutex;
use rust_i18n::t;

use arke_convert::engine::Install;
use arke_convert::{Engine, Failure, Problem, Sink};
use arke_platform::types::Work;

use crate::explorer::AppEvent;
use crate::shell::OpProgress;

/// How far an engine's download has got.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum State {
    /// Not on this PC.
    Missing,
    /// Coming down: how much of it is here, of how much (0 in `total` while unknown).
    Downloading { done: u64, total: u64 },
    /// Downloaded, being checked against its SHA-256.
    Checking,
    /// Checked, being unpacked into Arke's folder.
    Unpacking,
    /// Ready to convert with.
    Ready,
    /// It didn't work, and why: the line under the row.
    Failed(String),
}

impl State {
    /// Whether it is on its way: the row shows what it is doing and offers Cancel.
    pub(crate) fn working(&self) -> bool {
        matches!(
            self,
            Self::Downloading { .. } | Self::Checking | Self::Unpacking
        )
    }
}

/// The two engines' state, and what stops each download.
struct Engines {
    states: [State; 2],
    stops: [Option<Arc<AtomicBool>>; 2],
}

/// One for the process: the settings page and the menu both read it, and the download thread
/// writes it.
static ENGINES: LazyLock<Mutex<Engines>> = LazyLock::new(|| {
    // What the disk says: an engine unpacked by an earlier run is ready before anything is
    // clicked.
    let root = root();
    let state = |engine: Engine| {
        if root.as_ref().is_some_and(|root| engine.installed(root)) {
            State::Ready
        } else {
            State::Missing
        }
    };
    Mutex::new(Engines {
        states: [state(Engine::Ffmpeg), state(Engine::LibreOffice)],
        stops: [None, None],
    })
});

/// Where the engines' files are kept.
pub(crate) fn root() -> Option<PathBuf> {
    arke_platform::paths::local_dir().map(|dir| dir.join("engines"))
}

/// Where `engine`'s own files are.
fn engine_of(engine: Engine) -> usize {
    match engine {
        Engine::Ffmpeg => 0,
        Engine::LibreOffice => 1,
    }
}

/// How `engine`'s download is doing.
pub(crate) fn state(engine: Engine) -> State {
    ENGINES.lock().states[engine_of(engine)].clone()
}

/// Whether an engine is being downloaded or unpacked right now.
pub(crate) fn busy() -> bool {
    ENGINES.lock().states.iter().any(State::working)
}

/// Whether Arke is installed with room for a conversion to be made at all: without a folder of its
/// own there is nowhere for an engine to go.
pub(crate) fn available() -> bool {
    root().is_some()
}

/// Whether the menu offers conversions: Settings › Files › Libraries' own switch.
pub(crate) fn enabled(cx: &App) -> bool {
    crate::settings::SettingsStore::try_global(cx)
        .is_some_and(|store| store.read(cx).settings.file_convert)
}

/// Whether `path` is a file the "Convert to" menu has something to offer for.
pub(crate) fn convertible(path: &Path) -> bool {
    let Some(name) = path.file_name() else {
        return false;
    };
    arke_convert::format_of_name(&name.to_string_lossy())
        .is_some_and(|format| !arke_convert::targets(format).is_empty())
}

fn set(engine: Engine, state: State) {
    let mut engines = ENGINES.lock();
    engines.states[engine_of(engine)] = state;
    if !engines.states[engine_of(engine)].working() {
        engines.stops[engine_of(engine)] = None;
    }
}

/// Starts `engine`'s download (or continues one that was stopped), and says so as it goes.
pub(crate) fn download(engine: Engine) {
    let Some(root) = root() else {
        set(engine, State::Failed(t!("convert.no_folder").into_owned()));
        return;
    };
    let download = engine.download();
    let folder = engine.folder(&root);
    {
        let mut engines = ENGINES.lock();
        let at = engine_of(engine);
        if engines.states[at].working() || engines.states[at] == State::Ready {
            return;
        }
        // Room is checked before a byte is asked for: 119 MB and then 366 MB are not started on a
        // disk that can't hold them, and the row says what is needed and what there is.
        if std::fs::create_dir_all(&folder).is_ok()
            && let Some(free) = crate::platform::sys::free_space(&folder)
            && free < engine.room_needed()
        {
            engines.states[at] = State::Failed(
                t!(
                    "convert.no_room",
                    need = size_text(engine.room_needed()),
                    free = size_text(free)
                )
                .into_owned(),
            );
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        engines.stops[at] = Some(Arc::clone(&stop));
        engines.states[at] = State::Downloading {
            done: 0,
            total: download.bytes,
        };
    }
    log::info!(
        "conversion: downloading {} from {}",
        engine.id(),
        download.url
    );
    std::thread::spawn(move || fetch(engine, root, stop));
}

/// Stops `engine`'s download where it is. What came down stays, so the next one continues.
pub(crate) fn stop(engine: Engine) {
    let engines = ENGINES.lock();
    if let Some(stop) = &engines.stops[engine_of(engine)] {
        stop.store(true, Ordering::Relaxed);
    }
}

/// The download and unpacking themselves: on a thread of its own.
fn fetch(engine: Engine, root: PathBuf, stop: Arc<AtomicBool>) {
    let download = engine.download();
    let folder = engine.folder(&root);
    let archive = folder.join(download.file);
    let stopped = || stop.load(Ordering::Relaxed);
    // The file is opened for reading as well as writing: a download that was stopped continues
    // after what it already holds.
    let mut file = match std::fs::OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(&archive)
    {
        Ok(file) => file,
        Err(err) => return set(engine, State::Failed(err.to_string())),
    };
    let mut progress = |done: u64, total: Option<u64>| {
        set(
            engine,
            State::Downloading {
                done,
                total: total.unwrap_or(download.bytes),
            },
        );
        !stopped()
    };
    let got = crate::platform::http::get_resumed_via(download.url, &mut file, &mut progress, None);
    drop(file);
    if stopped() {
        return set(engine, State::Missing);
    }
    match got {
        Ok(()) => {}
        Err(crate::platform::http::HttpError::Stopped) => return set(engine, State::Missing),
        Err(err) => return set(engine, State::Failed(err.to_string())),
    }
    set(engine, State::Checking);
    let checksum = match arke_convert::engine::sha256_of(&archive) {
        Ok(checksum) => checksum,
        Err(err) => return set(engine, State::Failed(err.to_string())),
    };
    if checksum != download.sha256 {
        // Not the bytes this build was made for: a mirror that serves something else, or a
        // download that went wrong. It is thrown away rather than run.
        let _ = std::fs::remove_file(&archive);
        log::warn!(
            "conversion: {} came down as {checksum}, not {}",
            engine.id(),
            download.sha256
        );
        return set(
            engine,
            State::Failed(t!("convert.bad_checksum").into_owned()),
        );
    }
    set(engine, State::Unpacking);
    let program = engine.program(&root);
    let unpacked = match download.how {
        Install::Zip { member } => arke_convert::engine::take_from_zip(&archive, member, &program),
        Install::Msi => lay_out(&archive, &folder),
    };
    match unpacked {
        Ok(()) => {}
        Err(err) => return set(engine, State::Failed(err.to_string())),
    }
    // The archive is 37 MB to 350 MB the program doesn't need again.
    let _ = std::fs::remove_file(&archive);
    log::info!("conversion: {} is ready", engine.id());
    set(engine, State::Ready);
}

/// LibreOffice's MSI laid out into `folder` without installing it: no administrator, no registry,
/// no Start menu entry, and nothing of a LibreOffice the user already has is touched.
#[cfg(windows)]
fn lay_out(msi: &Path, folder: &Path) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt as _;
    /// `CREATE_NO_WINDOW`: no console window flashes while it works.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let log = folder.join("unpack.log");
    let mut command = std::process::Command::new("msiexec.exe");
    command
        .arg("/a")
        .arg(msi)
        .arg("/qn")
        // The property takes its value quoted: the folder is under a user's own, which may have a
        // space in it.
        .arg(format!("TARGETDIR=\"{}\"", folder.display()))
        .arg("/L*v")
        .arg(&log)
        .creation_flags(CREATE_NO_WINDOW);
    let status = command.status()?;
    if !status.success() {
        return Err(std::io::Error::other(format!(
            "msiexec finished with {:?}: {}",
            status.code(),
            log.display()
        )));
    }
    Ok(())
}

/// Where there is no Windows installer to lay the MSI out with, there is no LibreOffice either:
/// the settings' rows for it are Windows' own (`libraries.rs`).
#[cfg(not(windows))]
fn lay_out(_: &Path, _: &Path) -> std::io::Result<()> {
    Err(std::io::Error::other(
        "LibreOffice is laid out by Windows' own installer",
    ))
}

/// Converts `path` into the format `target` names, with a card in the progress center. What it
/// needs but doesn't have is said in the corner rather than half way through.
pub(crate) fn convert(
    target: &'static str,
    path: PathBuf,
    events: flume::Sender<AppEvent>,
    cx: &mut App,
) {
    let Some(to) = arke_convert::format_of(target) else {
        return;
    };
    let Some(root) = root() else {
        let _ = events.send(AppEvent::Notice(Err(t!("convert.no_folder").into_owned())));
        return;
    };
    // A folder of its own for this job: LibreOffice writes the input's name into it, and its
    // profile must not be the one of a LibreOffice the user has open.
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let scratch = root
        .join("temp")
        .join(format!("job-{}", NEXT.fetch_add(1, Ordering::Relaxed)));
    let name = path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    match arke_convert::plan(&path, to, &root, &scratch) {
        Ok(job) => {
            let (id, progress) =
                crate::op_center::OpCenter::begin(cx, "op.convert", Some((name.clone(), 1)));
            let work = scratch.clone();
            crate::explorer::spawn_thread("convert", move || {
                // The file it made is the one the plan picked beside the input.
                let made = job.output.clone();
                let result = arke_convert::run(&job, &JobSink { progress }).map(|()| made);
                // Whatever it made of its own folder goes: the result is beside the input.
                let _ = std::fs::remove_dir_all(&work);
                let _ = events.send(AppEvent::ConvertDone {
                    job: id,
                    name,
                    result,
                });
            });
        }
        Err(Problem::Missing(engine)) => {
            // The download is the settings page's, once, and after it the conversion works with
            // no network at all.
            let _ = events.send(AppEvent::Notice(Err(t!(
                "convert.needs_engine",
                engine = engine.name(),
                size = size_text(engine.download().bytes)
            )
            .into_owned())));
        }
        Err(Problem::NoRoom { need, free }) => {
            let _ = events.send(AppEvent::Notice(Err(t!(
                "convert.no_room",
                need = size_text(need),
                free = size_text(free)
            )
            .into_owned())));
        }
        Err(Problem::Unsupported) | Err(Problem::NoName) => {
            let _ = events.send(AppEvent::Notice(
                Err(t!("convert.unsupported").into_owned()),
            ));
        }
    }
}

/// What a running conversion tells the progress center, and what it asks it.
struct JobSink {
    progress: Arc<OpProgress>,
}

impl Sink for JobSink {
    fn progress(&self, fraction: Option<f32>) {
        match fraction {
            // A thousandth of the work, which is all a bar needs and keeps it whole.
            Some(fraction) => self.progress.set_work(Work {
                done: thousandths(fraction),
                total: 1000,
                in_bytes: false,
            }),
            // Unknown: the bar says "working" and no share of anything.
            None => self.progress.set_work(Work {
                done: 0,
                total: 0,
                in_bytes: false,
            }),
        }
    }

    fn stopped(&self) -> bool {
        self.progress.cancel.load(Ordering::Relaxed)
    }
}

/// A share of the work, between 0 and 1, in thousandths.
fn thousandths(fraction: f32) -> u64 {
    let fraction = fraction.clamp(0.0, 1.0);
    // The cast lints are off for the app (`Cargo.toml`): a share of a file is never negative nor
    // past the whole.
    (fraction * 1000.0) as u64
}

/// `done` of `total` as a whole percentage, 0 while the total isn't known yet.
fn percent(done: u64, total: u64) -> u32 {
    if total == 0 {
        return 0;
    }
    u32::try_from(done.saturating_mul(100) / total).unwrap_or(100)
}

/// A size as the settings and the messages say it (`349 MB`).
pub(crate) fn size_text(bytes: u64) -> String {
    arke_core::format::format_size(bytes)
}

/// The line under an engine's row: what it is doing, or why it isn't there.
pub(crate) fn state_text(engine: Engine) -> String {
    let download = engine.download();
    match state(engine) {
        State::Ready => t!("settings.library_installed").into_owned(),
        State::Missing => t!(
            "settings.library_not_installed",
            size = format!(
                "{} / {}",
                size_text(download.bytes),
                size_text(download.installed)
            )
        )
        .into_owned(),
        State::Downloading { done, total } => t!(
            "settings.library_downloading",
            percent = percent(done, total)
        )
        .into_owned(),
        State::Checking => t!("settings.library_checking").into_owned(),
        State::Unpacking => t!("settings.library_unpacking").into_owned(),
        State::Failed(why) => t!("settings.library_failed", error = why).into_owned(),
    }
}

/// What a conversion's failure is said as.
pub(crate) fn failure_text(failure: &Failure) -> String {
    match failure {
        Failure::Missing(engine) => t!(
            "convert.needs_engine",
            engine = engine.name(),
            size = size_text(engine.download().bytes)
        )
        .into_owned(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_is_written_the_way_the_settings_write_one() {
        assert_eq!(size_text(119_467_219), "114 MB");
        assert!(size_text(366_170_112).ends_with("MB"));
    }

    #[test]
    fn working_states_are_the_ones_with_something_to_stop() {
        assert!(State::Downloading { done: 1, total: 2 }.working());
        assert!(State::Checking.working());
        assert!(State::Unpacking.working());
        assert!(!State::Ready.working());
        assert!(!State::Missing.working());
        assert!(!State::Failed(String::new()).working());
    }

    #[test]
    fn an_engine_that_is_not_there_is_not_convertible_to() {
        // A picture's own formats need nothing, so they are always convertible.
        assert!(convertible(Path::new("photo.png")));
        assert!(!convertible(Path::new("song.unknownext")));
        assert!(!convertible(Path::new("no-extension")));
    }
}
