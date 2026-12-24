// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The two things the user controls: whether Recap records at all, and whether what it recorded
//! goes away.
//!
//! Both are the user's to change, and both take effect at once: turning it off stops the events and
//! the writing, and resetting deletes the files and starts the year again from zero.

use std::io;
use std::path::Path;

use crate::store;

/// What the user chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecapSettings {
    /// Whether Recap records anything.
    pub enabled: bool,
}

impl Default for RecapSettings {
    fn default() -> Self {
        // Recording is on out of the box: a summary nobody switched on has nothing to show, and the
        // settings page says plainly what it keeps and what it never keeps.
        Self { enabled: true }
    }
}

impl RecapSettings {
    /// The name of the file these live in, beside the years.
    pub const FILE: &'static str = "recap_settings.json";

    /// Reads the settings, or the default when there are none or they cannot be read.
    #[must_use]
    pub fn load(dir: &Path) -> Self {
        let Ok(text) = std::fs::read_to_string(dir.join(Self::FILE)) else {
            return Self::default();
        };
        Self {
            enabled: !text.contains("\"enabled\": false"),
        }
    }

    /// Writes the settings, atomically, as the years are written.
    ///
    /// # Errors
    ///
    /// Fails when the file cannot be written.
    pub fn save(&self, dir: &Path) -> io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let path = dir.join(Self::FILE);
        let mut tmp = path.clone();
        tmp.set_extension("json.tmp");
        let text = format!(
            "{{\n  \"v\": 1,\n  \"enabled\": {}\n}}\n",
            if self.enabled { "true" } else { "false" }
        );
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, &path)
    }
}

/// Deletes every year's file, and reports how many it removed.
///
/// The counters in memory are the caller's to clear: the recorder owns them, and
/// [`crate::recorder::Recorder`] starts a fresh year after this.
///
/// # Errors
///
/// Fails when a file is there and cannot be removed.
pub fn reset(dir: &Path) -> io::Result<usize> {
    store::reset(dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::OpKind;
    use crate::stats::YearStats;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "recap-set-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn recording_is_on_until_it_is_turned_off() {
        let dir = scratch("default");
        assert!(RecapSettings::load(&dir).enabled);
        fs_create(&dir);
        RecapSettings { enabled: false }.save(&dir).unwrap();
        assert!(!RecapSettings::load(&dir).enabled);
        RecapSettings { enabled: true }.save(&dir).unwrap();
        assert!(RecapSettings::load(&dir).enabled);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn fs_create(dir: &std::path::Path) {
        std::fs::create_dir_all(dir).unwrap();
    }

    #[test]
    fn a_damaged_settings_file_leaves_recording_on() {
        let dir = scratch("damaged");
        fs_create(&dir);
        std::fs::write(dir.join(RecapSettings::FILE), "not json").unwrap();
        assert!(RecapSettings::load(&dir).enabled);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_reset_takes_the_years_and_leaves_the_settings() {
        let dir = scratch("reset");
        fs_create(&dir);
        RecapSettings::default().save(&dir).unwrap();
        let mut stats = YearStats::new(2026);
        stats.add_files(OpKind::Copy, 1, 0, None, 0, 0, 0);
        crate::store::save(&dir, &stats).unwrap();
        assert_eq!(reset(&dir).unwrap(), 1);
        assert!(crate::store::years(&dir).is_empty());
        assert!(dir.join(RecapSettings::FILE).exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
