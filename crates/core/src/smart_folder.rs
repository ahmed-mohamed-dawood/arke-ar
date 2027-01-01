// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! A saved search that behaves like a folder (#15): a query with a name, kept between runs and
//! run again whenever it is shown.
//!
//! What makes it a folder rather than a search is that nothing about it is a moment: the name, the
//! folder it searches under, and the query text are kept, and asking it again gives the same answer
//! for the same disk. The search box's own syntax is the query (`index_query::Query`: `ext:pdf`,
//! `size:>1mb`, `dm:thisweek`, `tag:work`, wildcards, quoted terms), so there is one language for
//! searching and nothing new to learn.
//!
//! Matching is done over a listing that is already in hand — the index's, or the folder's — so a
//! smart folder costs a comparison and never a walk of its own: the live refresh is the app asking
//! again with the entries it already has. That is why nothing here reads a disk.
//!
//! A query that can't be read is not a crash and not an empty folder that looks broken: the saved
//! search keeps its text, and [`SmartFolder::problem`] says what is wrong with it, which is what
//! the row shows instead of a count.

use std::path::{Path, PathBuf};

use crate::entry::Entry;
use crate::filter::filter_by_query;
use crate::index_query::{Clock, Query};

/// A search kept as a place: its name, the folder it searches under, and what it looks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SmartFolder {
    /// The name the sidebar shows. Empty is allowed while it is being typed; the row falls back
    /// to the query text.
    pub name: String,
    /// The folder searched under. A smart folder is a place on a disk, like any folder.
    pub root: PathBuf,
    /// The query, as it is typed in the search box.
    pub query: String,
}

impl SmartFolder {
    /// A smart folder, with the name it falls back to when it has none of its own.
    #[must_use]
    pub fn new(name: &str, root: PathBuf, query: &str) -> Self {
        Self {
            name: name.to_owned(),
            root,
            query: query.to_owned(),
        }
    }

    /// What the row says: its name, or the query when it has none.
    #[must_use]
    pub fn label(&self) -> &str {
        if self.name.trim().is_empty() {
            &self.query
        } else {
            &self.name
        }
    }

    /// Whether it searches anything at all: a query of nothing but spaces is no search.
    #[must_use]
    pub fn is_blank(&self) -> bool {
        self.query.trim().is_empty()
    }

    /// The query as the search box reads it, at `clock` (dates are read against a moment, so a
    /// saved `dm:today` means today when it is opened, which is what makes it stay useful).
    #[must_use]
    pub fn parsed(&self, clock: Clock) -> Query {
        Query::parse(&self.query, clock)
    }

    /// What is wrong with the query, if anything: the words that couldn't be read. The search box
    /// never refuses text (an unknown `xxx:` is part of the name), so this is about a query that
    /// searches nothing at all rather than one that fails.
    #[must_use]
    pub fn problem(&self) -> Option<&'static str> {
        self.is_blank().then_some("empty")
    }

    /// The entries of `listing` that this smart folder shows, in the listing's own order. `None`
    /// for a query that searches nothing, which is what the caller draws as "no query yet".
    #[must_use]
    pub fn matching(&self, listing: &[Entry], clock: Clock) -> Option<Vec<Entry>> {
        if self.is_blank() {
            return None;
        }
        let query = self.parsed(clock);
        // The same call the search box makes, so a smart folder and the box never disagree about
        // what a query means. Similar names are left out: a place that is meant to be looked at
        // shows what matches, not what nearly does.
        filter_by_query(listing, &query, false).map(|hits| hits.entries)
    }

    /// How many entries of `listing` it shows, for the row's count.
    #[must_use]
    pub fn count(&self, listing: &[Entry], clock: Clock) -> Option<usize> {
        self.matching(listing, clock).map(|entries| entries.len())
    }

    /// Whether `path` could be one of its entries: it is inside the folder searched under. What a
    /// change on disk has to be before the row is worth re-counting.
    #[must_use]
    pub fn covers(&self, path: &Path) -> bool {
        // Read as text with `\\`, so a Windows path is read the same on a system whose own paths
        // are not written that way, and a folder that only starts with the same letters (`C:\\bb`
        // against `C:\\b`) is not inside it.
        let path = shown(path);
        let root = shown(&self.root);
        path == root || path.starts_with(&format!("{root}\\"))
    }
}

/// A path as text, with `/` written as `\\` and a trailing separator taken off.
fn shown(path: &Path) -> String {
    path.to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_owned()
}

/// The smart folders, as the settings keep them: the order is the order of the rows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SmartFolders(Vec<SmartFolder>);

impl SmartFolders {
    /// All of them, in the order they are shown.
    #[must_use]
    pub fn all(&self) -> &[SmartFolder] {
        &self.0
    }

    /// Adds one, unless a folder of that name and query is already there: a second row that shows
    /// the same thing is a mistake, not a feature.
    pub fn add(&mut self, folder: SmartFolder) -> bool {
        if self
            .0
            .iter()
            .any(|one| one.root == folder.root && one.query.trim() == folder.query.trim())
        {
            return false;
        }
        self.0.push(folder);
        true
    }

    /// Removes the one at `at`, and says whether there was one.
    pub fn remove(&mut self, at: usize) -> bool {
        (at < self.0.len()).then(|| self.0.remove(at)).is_some()
    }

    /// Renames the one at `at`.
    pub fn rename(&mut self, at: usize, name: &str) -> bool {
        match self.0.get_mut(at) {
            Some(folder) => {
                name.clone_into(&mut folder.name);
                true
            }
            None => false,
        }
    }

    /// The one that shows `path`'s folder, when a change under `path` is one its rows care about:
    /// every smart folder whose root holds it.
    #[must_use = "an iterator does nothing until it is read"]
    pub fn watching(&self, path: &Path) -> impl Iterator<Item = &SmartFolder> {
        self.0.iter().filter(move |folder| folder.covers(path))
    }
}

#[cfg(test)]
mod tests {
    use super::{SmartFolder, SmartFolders};
    use crate::entry::{Entry, EntryKind};
    use crate::index_query::Clock;
    use std::path::PathBuf;
    use std::time::{Duration, SystemTime};

    fn file(name: &str, size: u64) -> Entry {
        Entry::new(name, EntryKind::File, size, None, 0)
    }

    fn folder(name: &str) -> Entry {
        Entry::new(name, EntryKind::Dir, 0, None, 0)
    }

    fn listing() -> Vec<Entry> {
        vec![
            file("report.pdf", 3_000_000),
            file("notes.pdf", 1000),
            file("photo.jpg", 5_000_000),
            folder("reports"),
        ]
    }

    /// A saved search shows the entries the same query in the search box would: no second
    /// language, and no second answer.
    #[test]
    fn a_smart_folder_shows_what_its_query_matches() {
        let pdfs = SmartFolder::new("PDFs", PathBuf::from(r"C:\docs"), "ext:pdf");
        let hits = pdfs
            .matching(&listing(), Clock::default())
            .expect("a query");
        let names: Vec<&str> = hits.iter().map(|e| e.name.as_ref()).collect();
        assert_eq!(names, vec!["report.pdf", "notes.pdf"]);

        let big = SmartFolder::new("Big PDFs", PathBuf::from(r"C:\docs"), "ext:pdf size:>1mb");
        let names: Vec<String> = big
            .matching(&listing(), Clock::default())
            .expect("a query")
            .iter()
            .map(|e| e.name.to_string())
            .collect();
        assert_eq!(names, vec!["report.pdf"]);
        assert_eq!(big.count(&listing(), Clock::default()), Some(1));
    }

    /// A smart folder with no query searches nothing, and says so instead of showing the folder.
    #[test]
    fn a_blank_query_is_no_search() {
        let blank = SmartFolder::new("", PathBuf::from(r"C:\docs"), "   ");
        assert!(blank.is_blank());
        assert_eq!(blank.problem(), Some("empty"));
        assert!(blank.matching(&listing(), Clock::default()).is_none());
        // The row falls back to the query when it has no name, and to nothing when neither.
        assert_eq!(blank.label(), "   ");
        let named = SmartFolder::new("Recent", PathBuf::from(r"C:\docs"), "dm:today");
        assert_eq!(named.label(), "Recent");
        assert_eq!(named.problem(), None);
    }

    /// The list keeps the order of the rows, refuses a second copy of the same search, and knows
    /// which of its folders a path falls under.
    #[test]
    fn the_list_keeps_its_rows() {
        let mut all = SmartFolders::default();
        assert!(all.add(SmartFolder::new("A", PathBuf::from(r"C:\a"), "ext:pdf")));
        assert!(all.add(SmartFolder::new("B", PathBuf::from(r"C:\b"), "ext:png")));
        // The same search again: no second row.
        assert!(!all.add(SmartFolder::new(
            "A again",
            PathBuf::from(r"C:\a"),
            " ext:pdf "
        )));
        assert_eq!(all.all().len(), 2);
        assert!(all.rename(1, "Pictures"));
        assert_eq!(all.all()[1].name, "Pictures");
        assert!(!all.rename(9, "nowhere"));

        let watched: Vec<&str> = all
            .watching(std::path::Path::new(r"C:\b\holiday\a.png"))
            .map(|folder| folder.name.as_str())
            .collect();
        assert_eq!(watched, vec!["Pictures"]);
        assert_eq!(
            all.watching(std::path::Path::new(r"C:\elsewhere\a.png"))
                .count(),
            0
        );
        // A folder whose name only starts the same way is not inside it.
        assert_eq!(
            all.watching(std::path::Path::new(r"C:\bb\a.png")).count(),
            0
        );

        assert!(all.remove(0));
        // One row left, which goes too; then there is nothing to remove.
        assert!(all.remove(0));
        assert!(!all.remove(0));
    }

    /// A date in a saved query is read when the search runs, so `dm:today` is today when the
    /// folder is opened rather than the day it was saved.
    #[test]
    fn a_date_is_read_when_it_runs() {
        let day = 24 * 60 * 60;
        let today = SmartFolder::new("Today", PathBuf::from(r"C:\a"), "dm:today");
        let now = Clock {
            now: 1_798_000_000,
            utc_offset: 0,
        };
        // One entry written a minute ago, one a week ago.
        let recent = Entry::new(
            "new.txt",
            EntryKind::File,
            10,
            Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1_798_000_000 - 60)),
            0,
        );
        let old = Entry::new(
            "old.txt",
            EntryKind::File,
            10,
            Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1_798_000_000 - 7 * day)),
            0,
        );
        let hits = today
            .matching(&[recent, old], now)
            .expect("a query")
            .iter()
            .map(|e| e.name.to_string())
            .collect::<Vec<_>>();
        assert_eq!(hits, vec!["new.txt"]);
    }
}
