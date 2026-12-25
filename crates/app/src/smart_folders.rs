// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The smart folders the sidebar shows (#15): a saved search kept between runs.
//!
//! They live in the settings file, beside everything else the user set up, as three strings each:
//! the name, the folder searched under, and the query. The rules of a smart folder are
//! `arke_core::smart_folder`; this module is only how they get there and back, so the sidebar can
//! draw them and a change on disk can be told whether it falls under one.
//!
//! Paths are this computer's, like the folder limits and the favorites: a smart folder is a place
//! on a disk, not a setting that travels.

use arke_core::smart_folder::{SmartFolder, SmartFolders};

use crate::settings::{Settings, SettingsStore};

/// The smart folders as the settings hold them, in the order the rows are drawn.
#[must_use]
#[allow(dead_code, reason = "the sidebar rows that read these come in the next phases")]
pub(crate) fn all(settings: &Settings) -> SmartFolders {
    let mut folders = SmartFolders::default();
    for (name, root, query) in &settings.smart_folders {
        folders.add(SmartFolder::new(name, std::path::PathBuf::from(root), query));
    }
    folders
}

/// Keeps `folders` in the settings, in the order they are drawn, and lets the window know: the
/// sidebar redraws from the store, and the file is written by the settings' own writer.
#[allow(dead_code, reason = "the sidebar rows that read these come in the next phases")]
pub(crate) fn keep(folders: &SmartFolders, cx: &mut gpui::App) {
    let rows: Vec<(String, String, String)> = folders
        .all()
        .iter()
        .map(|folder| {
            (
                folder.name.clone(),
                folder.root.to_string_lossy().into_owned(),
                folder.query.clone(),
            )
        })
        .collect();
    SettingsStore::global(cx).update(cx, |store, cx| {
        store.update(|settings| settings.smart_folders = rows, cx);
    });
}

/// Adds one, unless the same search is already kept. Returns whether it was added.
#[allow(dead_code, reason = "the sidebar rows that read these come in the next phases")]
pub(crate) fn add(folder: SmartFolder, cx: &mut gpui::App) -> bool {
    let settings = &SettingsStore::global(cx).read(cx).settings;
    let mut folders = all(settings);
    if !folders.add(folder) {
        return false;
    }
    keep(&folders, cx);
    true
}

/// Removes the one drawn at `at`, and says whether there was one.
#[allow(dead_code, reason = "the sidebar rows that read these come in the next phases")]
pub(crate) fn remove(at: usize, cx: &mut gpui::App) -> bool {
    let settings = &SettingsStore::global(cx).read(cx).settings;
    let mut folders = all(settings);
    if !folders.remove(at) {
        return false;
    }
    keep(&folders, cx);
    true
}

/// Renames the one drawn at `at`, and says whether there was one.
#[allow(dead_code, reason = "the sidebar rows that read these come in the next phases")]
pub(crate) fn rename(at: usize, name: &str, cx: &mut gpui::App) -> bool {
    let settings = &SettingsStore::global(cx).read(cx).settings;
    let mut folders = all(settings);
    if !folders.rename(at, name) {
        return false;
    }
    keep(&folders, cx);
    true
}

/// Gives the one drawn at `at` a new query, and says whether there was one.
pub(crate) fn set_query(at: usize, query: &str, cx: &mut gpui::App) -> bool {
    let settings = &SettingsStore::global(cx).read(cx).settings;
    let folders = all(settings);
    let Some(folder) = folders.all().get(at) else {
        return false;
    };
    let mut next = SmartFolders::default();
    for (ix, f) in folders.all().iter().enumerate() {
        if ix == at {
            next.add(SmartFolder::new(&folder.name, folder.root.clone(), query));
        } else {
            next.add(f.clone());
        }
    }
    keep(&next, cx);
    true
}

/// The smart folders a change on `path` falls under: the ones whose row is worth re-counting.
#[must_use]
#[allow(dead_code, reason = "the sidebar rows that read these come in the next phases")]
pub(crate) fn watching<'a>(folders: &'a SmartFolders, path: &std::path::Path) -> Vec<&'a SmartFolder> {
    folders.watching(path).collect()
}

#[cfg(test)]
mod tests {
    use super::all;
    use crate::settings::Settings;

    /// What the settings hold comes back as smart folders, in their order, and a row that was
    /// saved before any of this existed is just an empty list.
    #[test]
    fn the_settings_come_back_as_rows() {
        let mut settings = Settings::default();
        assert!(all(&settings).all().is_empty());
        settings.smart_folders = vec![
            ("PDFs".into(), r"C:\docs".into(), "ext:pdf".into()),
            ("Big".into(), r"D:\video".into(), "size:>1gb".into()),
        ];
        let folders = all(&settings);
        assert_eq!(folders.all().len(), 2);
        assert_eq!(folders.all()[0].name, "PDFs");
        assert_eq!(folders.all()[1].query, "size:>1gb");
        assert_eq!(folders.all()[1].root, std::path::PathBuf::from(r"D:\video"));
    }
}
