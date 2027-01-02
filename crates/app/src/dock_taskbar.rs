// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The Windows taskbar while the dock is up: out of the way while it runs, back exactly as it was
//! once it stops — including when this process never got to stop.
//!
//! The state the taskbar had is written to `dock-taskbar.state` before anything is changed, so the
//! next start can undo what a crash left behind: [`restore_leftover`] runs before the dock opens,
//! and the marker is removed once the taskbar is back. Nothing here touches the taskbar unless the
//! settings say the dock may (`dock_taskbar_custom`), and hiding it altogether is its own choice
//! (`dock_hide_taskbar`); the default is auto-hide, which leaves a taskbar the user can still reach
//! at the edge of the screen if this process dies.

use std::io::Write as _;

use crate::settings::SettingsStore;

/// Where the taskbar's state before the dock touched it is kept, under the roaming folder.
const MARKER: &str = "dock-taskbar.state";

fn marker() -> Option<std::path::PathBuf> {
    atheer_platform::paths::roaming_file(MARKER)
}

fn write_marker(state: atheer_platform::dock::taskbar::State) -> bool {
    let Some(path) = marker() else {
        return false;
    };
    let text = format!(
        "autohide={}\nalways_on_top={}\nhidden={}\n",
        u8::from(state.autohide),
        u8::from(state.always_on_top),
        u8::from(state.hidden)
    );
    // The folder is made first: the marker lives beside the settings file, and on a copy whose
    // settings live somewhere else it is not there yet — `File::create` then answered "The system
    // cannot find the path specified" (os error 3) and the taskbar was changed with nothing to put
    // it back from.
    if let Some(dir) = path.parent()
        && let Err(err) = std::fs::create_dir_all(dir)
    {
        log::warn!("dock: the taskbar's state could not be kept: {err}");
        return false;
    }
    match std::fs::File::create(&path).and_then(|mut file| file.write_all(text.as_bytes())) {
        Ok(()) => {
            log::info!("dock: the taskbar's state is kept in {}", path.display());
            true
        }
        Err(err) => {
            log::warn!("dock: the taskbar's state could not be kept: {err}");
            false
        }
    }
}

fn read_marker() -> Option<atheer_platform::dock::taskbar::State> {
    let text = std::fs::read_to_string(marker()?).ok()?;
    let bit = |key: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
            .is_some_and(|value| value.trim() == "1")
    };
    Some(atheer_platform::dock::taskbar::State {
        autohide: bit("autohide"),
        always_on_top: bit("always_on_top"),
        hidden: bit("hidden"),
    })
}

fn clear_marker() {
    if let Some(path) = marker() {
        let _ = std::fs::remove_file(path);
    }
}

/// Puts back a taskbar a previous run left changed, and forgets the marker. Called before the dock
/// opens, so a crash last time costs the user nothing this time.
pub(crate) fn restore_leftover() {
    let Some(state) = read_marker() else {
        return;
    };
    log::info!("dock: a previous run left the taskbar changed; putting it back");
    if put_back_once(state) {
        clear_marker();
        log::info!("dock: the taskbar a previous run changed is back as it was");
        return;
    }
    // The marker stays: it is the only record that this machine's taskbar is not what it was, and
    // the next start reads it. A taskbar left off the screen is a screen with no way to start
    // anything, so this is not a line to forget between runs.
    log::error!(
        "dock: the taskbar a previous run changed did not come back; the marker is kept for the \
         next start to try again"
    );
}

/// Puts the taskbar back once, and says whether it is back.
///
/// The shell's answers are read, and the state afterwards is read back rather than trusted: a
/// taskbar that was off the screen and is still off it leaves a screen with no way to start
/// anything, which is the one thing this file exists to prevent.
fn put_back_once(before: atheer_platform::dock::taskbar::State) -> bool {
    atheer_platform::dock::taskbar::restore(before);
    match atheer_platform::dock::taskbar::state() {
        // No taskbar to put back: nothing is left changed on this session.
        None => true,
        Some(now) => {
            now.autohide == before.autohide
                && now.always_on_top == before.always_on_top
                && now.hidden == before.hidden
        }
    }
}

/// Moves the taskbar out of the dock's way, if the settings allow it, keeping what it had.
pub(crate) fn put_aside(cx: &mut gpui::App) {
    let settings = &SettingsStore::global(cx).read(cx).settings;
    if !settings.dock_taskbar_custom {
        return;
    }
    // Already moved aside: a copy started with `--dock` and the settings load both reach here, and
    // the second one used to put the taskbar back only to move it again, which is the taskbar
    // blinking twice in the first seconds of a run (`is back as it was` right after `hides
    // itself`). `put_back` clears the marker, so a switch that changes the taskbar still lands.
    if read_marker().is_some() {
        return;
    }
    let Some(before) = atheer_platform::dock::taskbar::state() else {
        log::warn!("dock: there is no taskbar to move");
        return;
    };
    if !write_marker(before) {
        // Nothing to put it back from: the taskbar is left exactly as it is. A taskbar moved aside
        // without a marker was one that no later run — this one included — could give back.
        log::warn!("dock: the taskbar is left alone: its state could not be kept");
        return;
    }
    // The shell's answer is not the taskbar's state: `ABM_SETSTATE` answers whether the message
    // was taken, and a session whose shell refuses it (a server policy, a shell that rebuilds its
    // bar a moment later) answers the same as one that took it. The state is read back instead,
    // and the line says only what is there now — with the bits that were sent and the error the
    // thread carried afterwards, so a refusal is one line of log rather than another round.
    // The window these calls speak for is named by [`name_window`], once the dock has one.
    if settings.dock_hide_taskbar {
        // Auto-hide first: if the hide below is the last thing that happens, the taskbar is still
        // a taskbar the user can reach.
        let auto = atheer_platform::dock::taskbar::set_autohide(true, before.always_on_top);
        let hid = atheer_platform::dock::taskbar::set_hidden(true);
        match atheer_platform::dock::taskbar::state() {
            Some(now) if now.hidden => {
                log::info!("dock: the taskbar is off the screen while the dock runs");
            }
            Some(now) if now.autohide => log::warn!(
                "dock: the taskbar is on auto-hide, not off the screen: the hide did not take \
                 (took={} flags={:#x} last error={} hide={hid})",
                auto.took,
                auto.flags,
                auto.error
            ),
            _ => log::warn!(
                "dock: the shell would not move the taskbar aside: ABM_SETSTATE took={} \
                 flags={:#x} last error={} hide={hid}",
                auto.took,
                auto.flags,
                auto.error
            ),
        }
    } else {
        let auto = atheer_platform::dock::taskbar::set_autohide(true, before.always_on_top);
        match atheer_platform::dock::taskbar::state() {
            Some(now) if now.autohide => {
                log::info!("dock: the taskbar is on auto-hide while the dock runs");
            }
            Some(_) => log::warn!(
                "dock: the shell would not put the taskbar on auto-hide: ABM_SETSTATE took={} \
                 flags={:#x} last error={}",
                auto.took,
                auto.flags,
                auto.error
            ),
            None => log::warn!("dock: the taskbar went away while it was being moved aside"),
        }
    }
}

/// The dock's window is up, so the shell's appbar calls can name it.
///
/// [`put_aside`] runs before the dock opens, because the taskbar has to be out of the way before
/// the strip arrives: its first request went out naming no window, which a shell is free to refuse.
/// The taskbar is asked again on behalf of the dock's own handle, and the line says what is there
/// afterwards — not what was asked for.
pub(crate) fn name_window(hwnd: isize) {
    atheer_platform::dock::taskbar::set_window(hwnd);
    let Some(before) = read_marker() else {
        return;
    };
    let auto = atheer_platform::dock::taskbar::set_autohide(true, before.always_on_top);
    match atheer_platform::dock::taskbar::state() {
        Some(now) if now.hidden => {
            log::info!("dock: the taskbar is off the screen while the dock runs");
        }
        Some(now) if now.autohide => {
            log::info!("dock: the taskbar is on auto-hide while the dock runs");
        }
        _ => log::warn!(
            "dock: the shell still would not move the taskbar aside: ABM_SETSTATE took={} \
             flags={:#x} last error={}",
            auto.took,
            auto.flags,
            auto.error
        ),
    }
}

/// Puts the taskbar back, and forgets the marker. Called when the app is about to stop.
pub(crate) fn put_back() {
    let Some(before) = read_marker() else {
        return;
    };
    // Twice, and the marker goes only when the taskbar is really back. A marker kept is a next
    // start that tries again ([`restore_leftover`]); a marker cleared over a taskbar still off the
    // screen is a machine with no bar at all.
    if put_back_once(before) {
        clear_marker();
        log::info!("dock: the taskbar is back as it was");
        return;
    }
    log::warn!("dock: the taskbar is not back yet; asking once more");
    if put_back_once(before) {
        clear_marker();
        log::info!("dock: the taskbar is back as it was");
        return;
    }
    let auto = atheer_platform::dock::taskbar::set_autohide(before.autohide, before.always_on_top);
    let hid = atheer_platform::dock::taskbar::set_hidden(before.hidden);
    log::error!(
        "dock: the taskbar may still be changed: ABM_SETSTATE took={} flags={:#x} last error={} \
         hide={hid}; the marker is kept and the next start tries again",
        auto.took,
        auto.flags,
        auto.error
    );
}
