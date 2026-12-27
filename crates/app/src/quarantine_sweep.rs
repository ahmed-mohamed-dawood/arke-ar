// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Emptying the two bins: the quarantine bin (#35), where what was deleted for good waits, and the
//! keeper, where what a copy or move wrote over waits ([`arke_core::replaced`]). What has been in
//! either longer than its own setting keeps it is removed for real.
//!
//! A little after Arke starts, so it doesn't compete with the window and the first listing, and
//! then once a day while Arke keeps running (it can stay in the notification area for days). Each
//! drive is swept on its own: one that was unplugged, or a folder that went while the sweep was
//! looking at it, is logged and left; a bin that couldn't be emptied today is emptied tomorrow,
//! and a sweep that stopped at the first trouble would leave every other drive's bin filling up.
//!
//! The two are swept apart because they are kept for different times: a delete for good is worth a
//! month of room, a file that went over another is worth a week.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use arke_core::{quarantine, replaced};

/// How long after Arke starts the first sweep runs.
const FIRST: Duration = Duration::from_secs(90);

/// How often after that. A day: the setting is counted in days, and the bin is not in a hurry.
const EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// Starts the sweep, on a thread of its own: `days` and `replaced_days` are the settings as they
/// were when Arke started, and a change to either takes effect at the next start, which is soon
/// enough for something counted in days.
pub(crate) fn watch(days: u32, replaced_days: u32) {
    arke_platform::spawn_thread("quarantine-sweep", move || {
        std::thread::sleep(FIRST);
        loop {
            let removed = sweep(days) + sweep_replaced(replaced_days);
            if removed > 0 {
                log::info!("the bins: {removed} emptied");
            }
            std::thread::sleep(EVERY);
        }
    });
}

/// Empties what each local drive's quarantine bin has held longer than `days`, and says how many
/// items went.
pub(crate) fn sweep(days: u32) -> usize {
    sweep_in(quarantine::folder_of, quarantine::expired, days)
}

/// Empties what each local drive's keeper has held longer than `days`, and says how many items
/// went: the files a copy or move wrote over.
pub(crate) fn sweep_replaced(days: u32) -> usize {
    sweep_in(replaced::folder_of, replaced::expired, days)
}

/// Empties the bin `bin_of` names on each local drive, of what `expired` says is old enough. A
/// drive, a bin or an item that can't be read or removed is logged and skipped: the rest of the
/// sweep goes on.
fn sweep_in(
    bin_of: fn(&Path) -> Option<PathBuf>,
    expired: fn(&[(PathBuf, Option<SystemTime>)], SystemTime, u32) -> Vec<PathBuf>,
    days: u32,
) -> usize {
    let mut removed = 0;
    for drive in crate::global_search::local_drives(&crate::platform::SystemShell) {
        let Some(bin) = bin_of(&drive) else {
            continue;
        };
        // A drive with no bin was never deleted into: nothing to do, and nothing to log.
        let Ok(batches) = std::fs::read_dir(&bin) else {
            continue;
        };
        let mut items: Vec<(PathBuf, Option<SystemTime>)> = Vec::new();
        for batch in batches.flatten() {
            let path = batch.path();
            if !path.is_dir() {
                // Something put beside the batches by hand: aged by its own time, and left when
                // that time isn't known.
                items.push((path, batch.metadata().ok().and_then(|m| m.modified().ok())));
                continue;
            }
            let at = path
                .file_name()
                .and_then(|name| name.to_str())
                .and_then(quarantine::time_of_name);
            items.push((path, at));
        }
        for path in expired(&items, SystemTime::now(), days) {
            match remove(&path) {
                Ok(()) => removed += 1,
                // Gone already, or never there: not a failure.
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => log::warn!("a bin: {} stayed: {err}", path.display()),
            }
        }
    }
    removed
}

/// Removes one item of the bin, folder or file.
fn remove(path: &Path) -> std::io::Result<()> {
    if path.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    }
}

#[cfg(test)]
mod tests {
    use super::remove;

    /// A folder is removed with what is in it, and a file on its own; an item that isn't there is
    /// the same as one that went.
    #[test]
    fn an_item_is_removed_whole() {
        let root = std::env::temp_dir().join(format!("arke-sweep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let batch = root.join("20261225-160000");
        std::fs::create_dir_all(batch.join("inside")).expect("a folder to remove");
        std::fs::write(batch.join("inside").join("a.txt"), b"x").expect("a file to remove");
        remove(&batch).expect("the folder goes with what is in it");
        assert!(!batch.exists());

        let one = root.join("b.txt");
        std::fs::write(&one, b"x").expect("a file to remove");
        remove(&one).expect("the file goes");
        assert!(!one.exists());

        assert_eq!(
            remove(&one).map_err(|err| err.kind()),
            Err(std::io::ErrorKind::NotFound)
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
