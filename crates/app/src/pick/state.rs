// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The in-app picker's state: which folder it shows, which rows it offers, where the keyboard is,
//! and the rules the caller gave in its [`PickRequest`] (files or folders, and which extensions).
//!
//! Nothing here reads a folder: the view hands the listing in ([`PickState::set_listing`]), so the
//! picker keeps the same rule as the rest of Atheer — a folder is read off the UI thread, by
//! `DirService`, and never twice. The state is plain data, so the rules of the request (the
//! extension filter, a folder's own rows, the folder that may be chosen) are tested without a
//! window.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use atheer_core::entry::Entry;

use crate::shell::PickRequest;

/// One line of the list: a folder or a file of the folder being shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Row {
    /// The name as the folder lists it (original case).
    pub(crate) name: Arc<str>,
    /// A folder, or a link to one: Enter opens it instead of choosing it.
    pub(crate) is_dir: bool,
    /// The request's filter lets this row be chosen. A row that is not offered is shown dimmed
    /// and the keyboard steps over it.
    pub(crate) offered: bool,
}

/// What Enter does on the row the keyboard is on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Entered {
    /// A folder: the list goes into it.
    Into(PathBuf),
    /// The answer the caller asked for.
    Chosen(PathBuf),
    /// Nothing to do on this row (a file the filter does not offer, or an empty list).
    Nothing,
}

/// The state of one open picker.
pub(crate) struct PickState {
    /// What the caller asked for: its title, files or folders, and its filter.
    request: PickRequest,
    /// The folder the list shows; `None` until the first listing arrives.
    dir: Option<PathBuf>,
    /// The folder's rows, in the listing's own order.
    rows: Vec<Row>,
    /// The row the keyboard is on, in `rows`. Always a row `is_offered`, unless no row is.
    cursor: usize,
    /// Why the folder could not be listed, when it could not.
    error: Option<String>,
    /// The text in the name box (files mode): a name typed rather than clicked.
    typed: String,
}

impl PickState {
    /// A picker for `request`, showing `request.folder` (or the caller's default) once its listing
    /// arrives.
    pub(crate) fn new(request: PickRequest) -> Self {
        Self {
            dir: request.folder.clone(),
            request,
            rows: Vec::new(),
            cursor: 0,
            error: None,
            typed: String::new(),
        }
    }

    /// The dialog's title, from the caller.
    pub(crate) fn title(&self) -> &str {
        &self.request.title
    }

    /// Whether a folder is being chosen rather than a file (the filter says nothing then).
    pub(crate) fn folders(&self) -> bool {
        self.request.folders
    }

    /// The folder the list shows.
    pub(crate) fn dir(&self) -> Option<&Path> {
        self.dir.as_deref()
    }

    /// Why the last folder could not be listed.
    pub(crate) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// The rows, in the order the list shows them.
    pub(crate) fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// The row the keyboard is on.
    pub(crate) fn cursor(&self) -> usize {
        self.cursor
    }

    /// The name typed in the name box.
    pub(crate) fn typed(&self) -> &str {
        &self.typed
    }

    /// Sets the name box's text (files mode).
    pub(crate) fn set_typed(&mut self, text: impl Into<String>) {
        self.typed = text.into();
    }

    /// Takes the listing of `dir`: its rows, with the request's filter applied, and the keyboard on
    /// the first one that may be chosen.
    pub(crate) fn set_listing(&mut self, dir: PathBuf, entries: &[Entry]) {
        self.dir = Some(dir);
        self.error = None;
        self.rows = entries
            .iter()
            .map(|entry| {
                let is_dir = entry.is_dir_like();
                Row {
                    name: Arc::clone(&entry.name),
                    is_dir,
                    offered: self.offers(&entry.name, is_dir),
                }
            })
            .collect();
        self.cursor = self.first_offered().unwrap_or(0);
    }

    /// The folder could not be read: the list is empty and the reason is kept for the dialog.
    pub(crate) fn set_error(&mut self, dir: PathBuf, error: impl Into<String>) {
        self.dir = Some(dir);
        self.rows.clear();
        self.cursor = 0;
        self.error = Some(error.into());
    }

    /// Whether the request lets `name` be chosen: a folder always (files mode opens it, folders mode
    /// chooses it), a file only when the filter's patterns match it.
    pub(crate) fn offers(&self, name: &str, is_dir: bool) -> bool {
        is_dir || (!self.request.folders && matches_patterns(&self.request.patterns, name))
    }

    /// Moves the keyboard `delta` rows, over the rows that may be chosen, and stops at the ends
    /// (the list does not wrap, like the explorer's own).
    pub(crate) fn move_cursor(&mut self, delta: isize) {
        if self.rows.is_empty() {
            return;
        }
        let mut at = self.cursor;
        let mut left = delta.unsigned_abs();
        while left > 0 {
            let next = if delta > 0 {
                (at + 1..self.rows.len()).find(|&i| self.rows[i].offered)
            } else {
                (0..at).rev().find(|&i| self.rows[i].offered)
            };
            match next {
                Some(i) => {
                    at = i;
                    left -= 1;
                }
                None => break,
            }
        }
        self.cursor = at;
    }

    /// Puts the keyboard on `index`, when that row may be chosen.
    pub(crate) fn set_cursor(&mut self, index: usize) {
        if self.rows.get(index).is_some_and(|row| row.offered) {
            self.cursor = index;
        }
    }

    /// What Enter does on the row the keyboard is on: a folder is opened, a file is the answer, and
    /// in folders mode there is no file to answer with.
    pub(crate) fn enter(&self) -> Entered {
        let Some(row) = self.rows.get(self.cursor).filter(|row| row.offered) else {
            return Entered::Nothing;
        };
        let Some(dir) = self.dir.as_deref() else {
            return Entered::Nothing;
        };
        let path = dir.join(row.name.as_ref());
        if row.is_dir {
            if self.request.folders {
                Entered::Chosen(path)
            } else {
                Entered::Into(path)
            }
        } else {
            Entered::Chosen(path)
        }
    }

    /// The folder this picker would answer with, in folders mode: the one it shows. `None` for a
    /// file picker, which has nothing to answer with until a file is chosen.
    pub(crate) fn choose_here(&self) -> Option<PathBuf> {
        if !self.request.folders {
            return None;
        }
        self.dir.clone()
    }

    /// The folder above this one, for the "up" button and Backspace.
    pub(crate) fn up(&self) -> Option<PathBuf> {
        self.dir
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
    }

    /// The path the name box names, in files mode: the text resolved against the folder shown. A
    /// name the filter does not offer is not an answer.
    pub(crate) fn choose_typed(&self) -> Option<PathBuf> {
        if self.request.folders {
            return None;
        }
        let typed = self.typed.trim();
        if typed.is_empty() {
            return None;
        }
        let dir = self.dir.as_deref()?;
        let path = dir.join(typed);
        let name = path.file_name()?.to_string_lossy().into_owned();
        self.offers(&name, false).then_some(path)
    }

    /// The folders from the root to the one shown, for the breadcrumb: each with the path to go
    /// back to.
    pub(crate) fn breadcrumb(&self) -> Vec<(Arc<str>, PathBuf)> {
        let Some(dir) = self.dir.as_deref() else {
            return Vec::new();
        };
        let mut trail: Vec<(Arc<str>, PathBuf)> = Vec::new();
        let mut at = Some(dir);
        while let Some(path) = at {
            let name: Arc<str> = match path.file_name() {
                Some(name) => name.to_string_lossy().into_owned().into(),
                // A drive or a share has no name of its own: its whole path is its name.
                None => path.to_string_lossy().into_owned().into(),
            };
            trail.push((name, path.to_path_buf()));
            at = path.parent();
        }
        trail.reverse();
        trail
    }

    /// The first row the keyboard may sit on.
    fn first_offered(&self) -> Option<usize> {
        self.rows.iter().position(|row| row.offered)
    }
}

/// Whether a file's `name` matches the request's `patterns`: `;`-separated (`*.png;*.jpg`), a `*`
/// standing for any run of characters, and `*.*` or an empty pattern for everything. Matching is
/// case-insensitive, as Windows' own dialogs are.
pub(crate) fn matches_patterns(patterns: &str, name: &str) -> bool {
    let patterns = patterns.trim();
    if patterns.is_empty() || patterns == "*" || patterns == "*.*" {
        return true;
    }
    let name = name.to_lowercase();
    patterns
        .split(';')
        .map(str::trim)
        .filter(|pattern| !pattern.is_empty())
        .any(|pattern| matches_pattern(&pattern.to_lowercase(), &name))
}

/// One pattern: `*` anywhere, everything else literal.
fn matches_pattern(pattern: &str, name: &str) -> bool {
    if pattern == "*" || pattern == "*.*" {
        return true;
    }
    match pattern.split_once('*') {
        // No wildcard: the whole name.
        None => pattern == name,
        Some((before, after)) => {
            name.len() >= before.len() + after.len()
                && name.starts_with(before)
                && name.ends_with(after)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use atheer_core::entry::EntryKind;

    /// A folder entry, as a listing hands it over.
    fn dir(name: &str) -> Entry {
        Entry::new(name, EntryKind::Dir, 0, None, 0)
    }

    /// A file entry, as a listing hands it over.
    fn file(name: &str) -> Entry {
        Entry::new(name, EntryKind::File, 0, None, 0)
    }

    fn request(folders: bool, patterns: &str) -> PickRequest {
        PickRequest {
            folders,
            title: "Open".to_owned(),
            filter_name: "Images".to_owned(),
            patterns: patterns.to_owned(),
            folder: Some(PathBuf::from("/one")),
        }
    }

    fn rows(state: &PickState) -> Vec<(&str, bool, bool)> {
        state
            .rows()
            .iter()
            .map(|row| (row.name.as_ref(), row.is_dir, row.offered))
            .collect()
    }

    /// `*.*` and an empty filter offer every file, as Windows' dialogs do.
    #[test]
    fn everything_matches_all_and_an_empty_filter() {
        for patterns in ["*.*", "*", "", "  "] {
            assert!(matches_patterns(patterns, "notes.txt"), "{patterns:?}");
            assert!(matches_patterns(patterns, "no extension"), "{patterns:?}");
        }
    }

    /// The patterns are a list, and each one is its own rule.
    #[test]
    fn a_list_matches_any_of_its_patterns() {
        assert!(matches_patterns("*.png;*.jpg", "photo.PNG"));
        assert!(matches_patterns("*.png;*.jpg", "photo.jpg"));
        assert!(!matches_patterns("*.png;*.jpg", "photo.gif"));
        // Spaces around a pattern are not part of it.
        assert!(matches_patterns("*.png ; *.jpg", "a.jpg"));
    }

    /// A pattern's `*` is the only wildcard, and it stands for any run of characters.
    #[test]
    fn a_star_is_the_only_wildcard() {
        assert!(matches_patterns("readme*", "readme.md"));
        assert!(matches_patterns("*report*", "annual-report-2026.pdf"));
        assert!(!matches_patterns("readme*", "a-readme.md"));
        assert!(
            !matches_patterns("*.p?g", "a.png"),
            "? is literal, not a wildcard"
        );
        assert!(matches_patterns("exact.txt", "exact.txt"));
        assert!(!matches_patterns("exact.txt", "exact.txt.bak"));
    }

    /// A folder may always be chosen or opened; a file only when the filter offers it, and not at
    /// all when a folder is what was asked for.
    #[test]
    fn the_request_decides_which_rows_may_be_chosen() {
        let mut files = PickState::new(request(false, "*.png"));
        files.set_listing(
            PathBuf::from("/one"),
            &[dir("pictures"), file("photo.png"), file("notes.txt")],
        );
        assert_eq!(
            rows(&files),
            [
                ("pictures", true, true),
                ("photo.png", false, true),
                ("notes.txt", false, false),
            ]
        );

        let mut folders = PickState::new(request(true, "*.png"));
        folders.set_listing(PathBuf::from("/one"), &[dir("pictures"), file("photo.png")]);
        assert_eq!(
            rows(&folders),
            [("pictures", true, true), ("photo.png", false, false)],
            "a folder is what is being chosen: a file is never an answer"
        );
    }

    /// The keyboard starts on the first row that may be chosen, and steps over the others without
    /// wrapping at either end.
    #[test]
    fn the_keyboard_steps_over_the_rows_it_may_not_choose() {
        let mut state = PickState::new(request(false, "*.png"));
        state.set_listing(
            PathBuf::from("/one"),
            &[
                file("notes.txt"),
                file("photo.png"),
                file("readme.md"),
                file("second.png"),
            ],
        );
        assert_eq!(state.cursor(), 1, "the first file the filter offers");

        state.move_cursor(1);
        assert_eq!(state.cursor(), 3);
        state.move_cursor(1);
        assert_eq!(state.cursor(), 3, "the end of the list does not wrap");
        state.move_cursor(-1);
        assert_eq!(
            state.cursor(),
            1,
            "and the file it may not choose is stepped over"
        );
        state.move_cursor(-1);
        assert_eq!(state.cursor(), 1, "the start does not wrap either");

        // A row the filter does not offer cannot be put under the keyboard by a click.
        state.set_cursor(0);
        assert_eq!(state.cursor(), 1);
    }

    /// Enter opens a folder and answers with a file; in folders mode a folder is the answer.
    #[test]
    fn enter_opens_folders_and_chooses_files() {
        let mut files = PickState::new(request(false, "*.png"));
        files.set_listing(PathBuf::from("/one"), &[dir("pictures"), file("photo.png")]);
        assert_eq!(files.enter(), Entered::Into(PathBuf::from("/one/pictures")));
        files.move_cursor(1);
        assert_eq!(
            files.enter(),
            Entered::Chosen(PathBuf::from("/one/photo.png"))
        );
        assert_eq!(
            files.choose_here(),
            None,
            "a file picker answers with a file"
        );

        let mut folders = PickState::new(request(true, ""));
        folders.set_listing(PathBuf::from("/one"), &[dir("pictures"), file("photo.png")]);
        assert_eq!(
            folders.enter(),
            Entered::Chosen(PathBuf::from("/one/pictures")),
            "the folder under the keyboard is chosen, not opened"
        );
        assert_eq!(folders.choose_here(), Some(PathBuf::from("/one")));
    }

    /// Up goes to the parent folder and stops at the root.
    #[test]
    fn up_stops_at_the_root() {
        let mut state = PickState::new(request(false, ""));
        state.set_listing(PathBuf::from("/one/two"), &[]);
        assert_eq!(state.up(), Some(PathBuf::from("/one")));
        state.set_listing(PathBuf::from("/"), &[]);
        assert_eq!(state.up(), None);
    }

    /// The breadcrumb runs from the root to the folder shown, each with the path back to it.
    #[test]
    fn the_breadcrumb_runs_from_the_root() {
        let mut state = PickState::new(request(false, ""));
        state.set_listing(PathBuf::from("/one/two/three"), &[]);
        let trail: Vec<(String, PathBuf)> = state
            .breadcrumb()
            .into_iter()
            .map(|(name, path)| (name.to_string(), path))
            .collect();
        assert_eq!(
            trail,
            [
                ("/".to_owned(), PathBuf::from("/")),
                ("one".to_owned(), PathBuf::from("/one")),
                ("two".to_owned(), PathBuf::from("/one/two")),
                ("three".to_owned(), PathBuf::from("/one/two/three")),
            ]
        );
    }

    /// A name typed in the box is an answer only when the filter offers it, and never in folders
    /// mode.
    #[test]
    fn a_typed_name_is_an_answer_only_when_it_may_be_chosen() {
        let mut state = PickState::new(request(false, "*.png"));
        state.set_listing(PathBuf::from("/one"), &[]);
        state.set_typed("photo.png");
        assert_eq!(state.choose_typed(), Some(PathBuf::from("/one/photo.png")));
        state.set_typed("notes.txt");
        assert_eq!(state.choose_typed(), None);
        state.set_typed("   ");
        assert_eq!(state.choose_typed(), None);

        let mut folders = PickState::new(request(true, ""));
        folders.set_listing(PathBuf::from("/one"), &[]);
        folders.set_typed("pictures");
        assert_eq!(folders.choose_typed(), None);
    }

    /// A folder that could not be read keeps the reason for the dialog and offers no rows.
    #[test]
    fn a_folder_that_cannot_be_read_keeps_its_reason() {
        let mut state = PickState::new(request(false, ""));
        state.set_listing(PathBuf::from("/one"), &[file("a.txt")]);
        state.set_error(PathBuf::from("/locked"), "access denied");
        assert_eq!(state.error(), Some("access denied"));
        assert!(state.rows().is_empty());
        assert_eq!(state.cursor(), 0);
        assert_eq!(state.enter(), Entered::Nothing);
        // The next folder that reads clears it.
        state.set_listing(PathBuf::from("/one"), &[file("a.txt")]);
        assert_eq!(state.error(), None);
    }
}
