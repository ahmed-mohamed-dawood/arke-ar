// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The keeper in practice: moving what a copy or move is about to write over into the folder on
//! its drive, and putting it back when the operation doesn't write there after all.
//!
//! The rules are [`arke_core::replaced`]'s; this is the part that touches the disk. It runs on the
//! operation's own background thread, before and after the engine is handed the items, so nothing
//! of it is on the UI thread and nothing of it can stop an operation: a file that can't be kept
//! (in use, read-only, too big, on a path with no drive) is replaced as it was before, and the log
//! says why.
//!
//! A file is moved, not copied: the keeper is on the same drive as the file, so keeping one is one
//! rename, and an operation with ten replaced files in it is as quick as one with none. That is
//! also why the way back is free: the file is where it was, one rename away.

use std::path::PathBuf;
use std::time::SystemTime;

use crate::shell::SettledOp;

/// One file kept before it was written over: where it was, and where it waits.
pub(crate) struct Kept {
    /// The path it was at, which is where it goes back to.
    pub(crate) was: PathBuf,
    /// The path it waits at now, inside the keeper.
    pub(crate) now: PathBuf,
}

/// Moves the files this operation will write over into the keeper on their own drive, and says
/// which ones it kept: the caller tells the user once the operation is done, and puts back what it
/// didn't write over.
pub(crate) fn keep(settled: &SettledOp) -> Vec<Kept> {
    if settled.replaced.is_empty() {
        return Vec::new();
    }
    let at = SystemTime::now();
    let mut kept = Vec::new();
    for seen in &settled.replaced {
        if !arke_core::replaced::worth_keeping(seen.size) {
            continue;
        }
        let Some(now) = arke_core::replaced::place(&seen.path, at) else {
            continue;
        };
        let now = free(now);
        if let Some(folder) = now.parent()
            && let Err(err) = std::fs::create_dir_all(folder)
        {
            log::warn!("the keeper's folder can't be made: {err}");
            continue;
        }
        match std::fs::rename(&seen.path, &now) {
            Ok(()) => kept.push(Kept {
                was: seen.path.clone(),
                now,
            }),
            Err(err) => log::warn!(
                "{} is replaced as it was, not kept: {err}",
                seen.path.display()
            ),
        }
    }
    kept
}

/// Puts back what the operation didn't write over after all: a cancel, a failure, a drive that
/// filled, an item the engine refused because something else took its name meanwhile. A file the
/// operation did land on keeps the old one in the keeper, which is what it is for; a file that is
/// back at its place is left where it is.
pub(crate) fn put_back(kept: &[Kept]) {
    for kept in kept {
        if kept.was.exists() {
            continue;
        }
        if let Some(folder) = kept.was.parent()
            && let Err(err) = std::fs::create_dir_all(folder)
        {
            log::warn!("{} couldn't be put back: {err}", kept.was.display());
            continue;
        }
        if let Err(err) = std::fs::rename(&kept.now, &kept.was) {
            log::warn!(
                "{} is still in the keeper: {err}",
                kept.now.display()
            );
        }
    }
}

/// The path asked for, with a number after its name while one is taken: two operations in the same
/// second write over two files of the same name in the same folder, and the second mustn't lose
/// what the first kept.
fn free(wanted: PathBuf) -> PathBuf {
    if !wanted.exists() {
        return wanted;
    }
    let name = wanted
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    for n in 2..=9 {
        let mut other = wanted.clone();
        other.set_file_name(format!("{name} ({n})"));
        if !other.exists() {
            return other;
        }
    }
    wanted
}
