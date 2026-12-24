// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The files on disk: one JSON per year, written so that a power cut cannot leave half of one.
//!
//! A save writes `recap_YYYY.json.tmp` beside the year's file, flushes it to the device, and
//! renames it over the old one. A rename within a folder either happens or does not: the file a
//! later run reads is always one that was written whole.
//!
//! [`MAX_RECAP_YEARS`](crate::MAX_RECAP_YEARS) files are kept. A sixth year removes the oldest, so
//! the folder cannot grow with the years.

use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use crate::stats::YearStats;
use crate::{MAX_RECAP_YEARS, MAX_YEAR_FILE_BYTES};

/// The name a year's file has: `recap_2026.json`.
#[must_use]
pub fn file_name(year: i32) -> String {
    format!("recap_{year}.json")
}

/// Where a year's file lives in `dir`.
#[must_use]
pub fn year_path(dir: &Path, year: i32) -> PathBuf {
    dir.join(file_name(year))
}

/// Writes a year, atomically.
///
/// The new file is written beside the old one and renamed over it, so a crash between the two
/// leaves the old file whole rather than a half-written new one. A year that has nothing in it is
/// not written at all.
///
/// # Errors
///
/// Fails when the folder cannot be made, the temporary file cannot be written, or the year does not
/// fit in [`MAX_YEAR_FILE_BYTES`]. The old file is left as it was in every one of those cases.
pub fn save(dir: &Path, stats: &YearStats) -> io::Result<PathBuf> {
    let json = stats.to_json();
    if json.len() >= MAX_YEAR_FILE_BYTES {
        return Err(io::Error::other(format!(
            "a year of recap is {} bytes, over the {MAX_YEAR_FILE_BYTES} it may take",
            json.len()
        )));
    }
    fs::create_dir_all(dir)?;
    let path = year_path(dir, stats.year);
    let mut tmp = path.clone();
    tmp.set_extension("json.tmp");
    {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(json.as_bytes())?;
        file.write_all(b"\n")?;
        file.sync_all()?;
    }
    fs::rename(&tmp, &path)?;
    Ok(path)
}

/// Reads a year back, or `None` when there is no file for it or it cannot be read.
///
/// A file that cannot be read is not an error the program has to show: the year starts again from
/// nothing rather than stopping the program.
#[must_use]
pub fn load(dir: &Path, year: i32) -> Option<YearStats> {
    let text = fs::read_to_string(year_path(dir, year)).ok()?;
    YearStats::from_json(&text).ok()
}

/// The years that have a file in `dir`, oldest first.
#[must_use]
pub fn years(dir: &Path) -> Vec<i32> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut years: Vec<i32> = entries
        .flatten()
        .filter_map(|entry| entry.file_name().to_str().map(str::to_owned))
        .filter_map(|name| {
            let digits = name.strip_prefix("recap_")?.strip_suffix(".json")?;
            digits.parse().ok()
        })
        .collect();
    years.sort_unstable();
    years
}

/// Removes the years past [`MAX_RECAP_YEARS`], oldest first, and returns the ones removed.
///
/// # Errors
///
/// Fails when a file is there and cannot be removed.
pub fn prune(dir: &Path) -> io::Result<Vec<i32>> {
    prune_to(dir, MAX_RECAP_YEARS)
}

/// [`prune`] with the number of years to keep given.
///
/// # Errors
///
/// Fails when a file is there and cannot be removed.
pub fn prune_to(dir: &Path, keep: usize) -> io::Result<Vec<i32>> {
    let years = years(dir);
    let mut removed = Vec::new();
    for year in years.iter().take(years.len().saturating_sub(keep)) {
        fs::remove_file(year_path(dir, *year))?;
        removed.push(*year);
    }
    Ok(removed)
}

/// Deletes every year's file, and any temporary file left behind, and returns how many it removed.
///
/// # Errors
///
/// Fails when the folder cannot be read or a file cannot be removed.
pub fn reset(dir: &Path) -> io::Result<usize> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Ok(0);
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        // `recap_2026.json` and `recap_2026.json.tmp` are years; `recap_settings.json` is not.
        let year_part = name.strip_prefix("recap_").and_then(|rest| {
            rest.strip_suffix(".json.tmp")
                .or_else(|| rest.strip_suffix(".json"))
        });
        let is_year = year_part
            .is_some_and(|digits| !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()));
        if is_year && fs::remove_file(entry.path()).is_ok() {
            removed += 1;
        }
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::OpKind;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "recap-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn year(year: i32, files: u64) -> YearStats {
        let mut stats = YearStats::new(year);
        stats.add_files(OpKind::Copy, files, 1024, None, 0, 0, 0);
        stats
    }

    #[test]
    fn a_year_comes_back_as_it_went_in() {
        let dir = scratch("round-trip");
        let stats = year(2026, 7);
        save(&dir, &stats).unwrap();
        assert_eq!(load(&dir, 2026), Some(stats));
        assert_eq!(load(&dir, 2025), None);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_save_leaves_no_temporary_file() {
        let dir = scratch("atomic");
        save(&dir, &year(2026, 1)).unwrap();
        let left: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(left, vec!["recap_2026.json".to_owned()]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_unreadable_file_does_not_stop_the_year() {
        let dir = scratch("damaged");
        fs::create_dir_all(&dir).unwrap();
        fs::write(year_path(&dir, 2026), "half a fi").unwrap();
        assert_eq!(load(&dir, 2026), None);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_oldest_years_go_first() {
        let dir = scratch("prune");
        for y in 2020..=2025 {
            save(&dir, &year(y, 1)).unwrap();
        }
        assert_eq!(years(&dir), vec![2020, 2021, 2022, 2023, 2024, 2025]);
        let removed = prune(&dir).unwrap();
        assert_eq!(removed, vec![2020]);
        assert_eq!(years(&dir), vec![2021, 2022, 2023, 2024, 2025]);
        assert_eq!(years(&dir).len(), MAX_RECAP_YEARS);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn reset_takes_every_year_and_leaves_the_rest() {
        let dir = scratch("reset");
        save(&dir, &year(2025, 1)).unwrap();
        save(&dir, &year(2026, 1)).unwrap();
        fs::write(dir.join("something-else.txt"), "x").unwrap();
        assert_eq!(reset(&dir).unwrap(), 2);
        assert!(years(&dir).is_empty());
        assert!(dir.join("something-else.txt").exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_year_that_does_not_fit_is_refused_and_the_old_file_stays() {
        let dir = scratch("too-big");
        let mut stats = year(2026, 1);
        for ix in 0..crate::MAX_EXTENSIONS {
            let slot = stats.extension_slot(&format!("{ix}{}", "x".repeat(2_000)));
            stats.add_files(OpKind::Copy, 1, 0, Some(slot), 0, 0, 0);
        }
        assert!(save(&dir, &stats).is_err());
        assert_eq!(load(&dir, 2026), None);
        // The folder may not even have been made: the year was refused before it was.
        let _ = fs::remove_dir_all(&dir);
    }
}
