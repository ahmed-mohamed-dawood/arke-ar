// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The dock's engine: [OpenTaskBar], the open-source dock Arke ships instead of the one drawn in
//! `dock.rs`.
//!
//! The dock is a program of its own: `OpenTaskBar.exe`, MIT, from
//! <https://github.com/alztrk/opentaskbar>, the `v0.3.8-stable` release, unmodified. Arke starts it
//! beside Windows' own taskbar (`--no-hide-taskbar`), stops it cleanly (`--command quit`, which puts
//! the taskbar back), opens its settings window (`--command open-settings`) and puts the taskbar
//! back by hand (`--restore`).
//!
//! Its settings are its own file, `%LOCALAPPDATA%\OpenTaskbar\settings.json`. The rows of Settings ›
//! الدوك write the ones they show (where the dock stands, its height, its width, the gap under it,
//! its glass and its clock) into that file, and a dock that is up reads it again
//! (`--command reload-settings`) without a restart. Every other setting is OpenTaskBar's own, in its
//! own window.
//!
//! Where the program is: beside `atheer.exe` (the installer's copy, or `dock/` under it), else the
//! copy the release build builds into the exe (`bundled-dock`), unpacked into Arke's local folder
//! the first time it is wanted.
//!
//! [OpenTaskBar]: https://github.com/alztrk/opentaskbar

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Map, Value};

use crate::paths;
use crate::settings::{DockGlass, DockPlace, Settings};

/// The dock drawn in `dock.rs` is kept in the tree and not started: OpenTaskBar is the engine, and
/// two docks on the screen at once is the bug it replaces. The switch in Settings › الدوك and
/// `--dock` both start OpenTaskBar instead.
pub(crate) const BUILTIN_DOCK_ENABLED: bool = false;

/// The program's file name: as it is put beside `atheer.exe`, and as the copy built into the exe is
/// unpacked.
const EXE_NAME: &str = "OpenTaskBar.exe";

/// The copy of OpenTaskBar the release build builds into `atheer.exe`. Without that feature the
/// program has to be beside `atheer.exe` already.
#[cfg(feature = "bundled-dock")]
const BUNDLED_EXE: &[u8] = include_bytes!("../assets/dock/OpenTaskBar.exe");

/// Its licence and its notices, written beside the copy unpacked from the exe: MIT asks for the
/// copyright notice and the permission notice wherever the program goes.
#[cfg(feature = "bundled-dock")]
const BUNDLED_LICENCE: &str = include_str!("../assets/dock/LICENSE");
#[cfg(feature = "bundled-dock")]
const BUNDLED_NOTICE: &str = include_str!("../assets/dock/NOTICE");

/// Whether the dock that is up is the one Arke started: the settings are only sent to that one.
static STARTED: AtomicBool = AtomicBool::new(false);

/// OpenTaskBar's own settings file, where it keeps it
/// (`crates/opentaskbar-core/src/paths.rs` in its tree).
fn settings_path() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(base).join("OpenTaskbar").join("settings.json"))
}

/// `OpenTaskBar.exe`: the copy beside Arke's own exe, the one in `dock/` under it, or the copy built
/// into the exe, unpacked into Arke's local folder.
pub(crate) fn exe() -> Option<PathBuf> {
    if let Ok(own) = paths::own_exe() {
        if let Some(dir) = own.parent() {
            for candidate in [dir.join(EXE_NAME), dir.join("dock").join(EXE_NAME)] {
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    unpacked()
}

/// The copy built into the exe, unpacked beside Arke's own files: `%LOCALAPPDATA%\Arke\dock`, or
/// the `data` folder of a portable copy. `None` when this build has no copy in it.
#[cfg(feature = "bundled-dock")]
fn unpacked() -> Option<PathBuf> {
    let dir = paths::local_dir()?.join("dock");
    let path = dir.join(EXE_NAME);
    let current = std::fs::metadata(&path).is_ok_and(|file| file.len() == BUNDLED_EXE.len() as u64);
    if current {
        return Some(path);
    }
    std::fs::create_dir_all(&dir).ok()?;
    // Written beside it and renamed: a copy half written is never the one that runs.
    let part = path.with_extension("exe.part");
    std::fs::write(&part, BUNDLED_EXE).ok()?;
    std::fs::rename(&part, &path).ok()?;
    for (name, text) in [("LICENSE", BUNDLED_LICENCE), ("NOTICE", BUNDLED_NOTICE)] {
        if let Err(err) = std::fs::write(dir.join(name), text) {
            log::warn!("could not write OpenTaskBar's {name}: {err}");
        }
    }
    Some(path)
}

/// Nothing built into this exe: the program has to be beside `atheer.exe`.
#[cfg(not(feature = "bundled-dock"))]
fn unpacked() -> Option<PathBuf> {
    None
}

/// A command line for the program, with nothing of Arke's on its input or output.
fn command() -> Option<Command> {
    let mut cmd = Command::new(exe()?);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        // `CREATE_NO_WINDOW`: the program is a windows program, and a console must never flash up
        // over Arke's window when it is started.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    Some(cmd)
}

/// Starts or stops the dock.
///
/// Starting writes Arke's dock rows into OpenTaskBar's settings first, so it comes up as they say,
/// then runs it with `--no-hide-taskbar`: the dock stands beside Windows' own taskbar, which is left
/// exactly as it is. Stopping is the program's own clean exit (`--command quit`), which puts the
/// taskbar back.
pub(crate) fn set_running(on: bool, settings: &Settings) {
    if !on {
        // Sent even when this Arke did not start it: a dock left up by an earlier Arke is the one
        // the switch is about.
        STARTED.store(false, Ordering::Relaxed);
        run(&["--command", "quit"]);
        return;
    }
    mirror(settings);
    let Some(mut cmd) = command() else {
        log::warn!("the dock is on but {EXE_NAME} is not beside atheer.exe");
        return;
    };
    cmd.arg("--no-hide-taskbar");
    match cmd.spawn() {
        Ok(_) => STARTED.store(true, Ordering::Relaxed),
        Err(err) => log::warn!("could not start {EXE_NAME}: {err}"),
    }
}

/// Opens OpenTaskBar's own settings window: every setting it has, which the rows here do not cover.
pub(crate) fn open_settings() -> bool {
    run(&["--command", "open-settings"])
}

/// Puts Windows' own taskbar back and closes the dock: the program's `--restore`, which is what its
/// own "Restore taskbar" runs. It waits up to three seconds for a dock that is running, so call it
/// off the UI thread.
pub(crate) fn restore_taskbar() -> bool {
    run(&["--restore"])
}

/// Runs the program with `args` and says whether it succeeded. The program answers a command it
/// cannot deliver with a message of its own and a successful exit, so this is about the program
/// starting at all.
fn run(args: &[&str]) -> bool {
    let Some(mut cmd) = command() else {
        log::warn!("{EXE_NAME} is not there: {args:?} was not run");
        return false;
    };
    cmd.args(args);
    match cmd.status() {
        Ok(status) => status.success(),
        Err(err) => {
            log::warn!("{EXE_NAME} {args:?} failed: {err}");
            false
        }
    }
}

/// What Arke's dock rows say, as OpenTaskBar's file last got them: a change in any of them is a
/// change to write.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Essentials {
    place: DockPlace,
    height: u16,
    width: u16,
    gap: u16,
    glass: DockGlass,
    opacity: u8,
    full_width: bool,
    clock: bool,
}

impl Essentials {
    /// The rows of Settings › الدوك that OpenTaskBar's file carries.
    pub(crate) fn of(settings: &Settings) -> Self {
        Self {
            place: settings.dock_place,
            height: settings.dock_height,
            width: settings.dock_width,
            gap: settings.dock_gap,
            glass: settings.dock_glass,
            opacity: settings.dock_opacity,
            full_width: settings.dock_full_width,
            clock: settings.dock_clock,
        }
    }
}

/// Writes the dock rows into OpenTaskBar's own settings file, keeping every other key it holds (its
/// own window's settings, and anything a later version added), and asks a dock Arke started to read
/// the file again.
///
/// Only keys that exist in its schema are written: `DockSettings` in
/// `crates/opentaskbar-core/src/settings/model.rs`, `v0.3.8-stable`, whose JSON keys are the Rust
/// field names in `PascalCase`:
///
/// - `Position` (`Center`/`Left`/`Right`) from where the dock stands;
/// - `DockHeightMode` (`Pixels`) and `DockHeightPixels` from the dock's height;
/// - `DockWidthMode` (`Fill`/`Pixels`/`Auto`) and `DockWidthPixels` from filling the screen and the
///   dock's width;
/// - `DockBottomGapUnit` (`Pixels`) and `DockBottomGapPixels` from the gap;
/// - `DockBackground` (`Glass`/`None`) and `Theme` (`Dark`/`Light`, when the glass says which) from
///   the glass; the app's own overlay leaves `DockBackground` alone, since OpenTaskBar has no name
///   for it;
/// - `DockOpacity`, 0 to 1, from the glass's opacity, which Arke keeps as a percentage;
/// - `ShowClockWidget` from the clock.
pub(crate) fn mirror(settings: &Settings) {
    let Some(path) = settings_path() else {
        return;
    };
    let mut root = match std::fs::read(&path) {
        Ok(bytes) => match serde_json::from_slice::<Value>(&bytes) {
            Ok(Value::Object(map)) => map,
            Ok(_) => Map::new(),
            Err(err) => {
                // Its own file, and one it can read: written over, every setting in it would be
                // lost, its own window's included. Left alone, and said so in the log.
                log::warn!("OpenTaskBar's settings were left as they are: {err}");
                return;
            }
        },
        // No file yet: the dock's first start, which takes every other value from its defaults.
        Err(_) => Map::new(),
    };
    let place = match settings.dock_place {
        DockPlace::Center => "Center",
        DockPlace::Start => "Left",
        DockPlace::End => "Right",
    };
    root.insert("Position".to_owned(), Value::from(place));
    root.insert("DockHeightMode".to_owned(), Value::from("Pixels"));
    root.insert(
        "DockHeightPixels".to_owned(),
        Value::from(settings.dock_height),
    );
    if settings.dock_full_width {
        root.insert("DockWidthMode".to_owned(), Value::from("Fill"));
    } else if settings.dock_width == 0 {
        root.insert("DockWidthMode".to_owned(), Value::from("Auto"));
    } else {
        root.insert("DockWidthMode".to_owned(), Value::from("Pixels"));
        root.insert(
            "DockWidthPixels".to_owned(),
            Value::from(settings.dock_width),
        );
    }
    root.insert("DockBottomGapUnit".to_owned(), Value::from("Pixels"));
    root.insert(
        "DockBottomGapPixels".to_owned(),
        Value::from(settings.dock_gap),
    );
    root.insert(
        "DockOpacity".to_owned(),
        Value::from(f64::from(settings.dock_opacity) / 100.0),
    );
    root.insert("ShowClockWidget".to_owned(), Value::Bool(settings.dock_clock));
    match settings.dock_glass {
        DockGlass::None => {
            root.insert("DockBackground".to_owned(), Value::from("None"));
        }
        DockGlass::Dark => {
            root.insert("DockBackground".to_owned(), Value::from("Glass"));
            root.insert("Theme".to_owned(), Value::from("Dark"));
        }
        DockGlass::Light => {
            root.insert("DockBackground".to_owned(), Value::from("Glass"));
            root.insert("Theme".to_owned(), Value::from("Light"));
        }
        // The app's own overlay, which OpenTaskBar has no name for: its `DockBackground` is left
        // as the dock's own window set it rather than written over with the nearest thing.
        DockGlass::Theme => {}
    }
    if let Err(err) = write(&path, &root) {
        log::warn!("could not write OpenTaskBar's settings: {err}");
        return;
    }
    if STARTED.load(Ordering::Relaxed) {
        run(&["--command", "reload-settings"]);
    }
}

/// Writes the settings file: beside it and renamed, so the dock never reads half of one.
fn write(path: &Path, root: &Map<String, Value>) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = serde_json::to_vec_pretty(root).map_err(std::io::Error::other)?;
    let part = path.with_extension("json.part");
    std::fs::write(&part, text)?;
    std::fs::rename(&part, path)
}
