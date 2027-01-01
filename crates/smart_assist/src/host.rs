// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The local work the crate asks the app for: what is in the folder, a search of the index, and
//! the shelf.
//!
//! The crate never reads a disk itself. Atheer already has the folder listing, the NTFS/MFT index
//! and the shelf; asking through this trait keeps the crate free of file IO and makes every tool
//! testable with a stub.

use std::path::{Path, PathBuf};

use serde_json::Value;

/// One item of the current folder, as the app knows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listed {
    /// The file's name, without its folder.
    pub name: String,
    /// Whether it is a folder (or a link to one).
    pub folder: bool,
    /// Its size in bytes; 0 for a folder.
    pub size: u64,
    /// `YYYY-MM-DD`, empty when unknown.
    pub changed: String,
    /// Its extension, lowercased and without the dot; empty when it has none.
    pub ext: String,
}

/// The current folder, cut to what a panel can send.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    /// The entries that fit, in the list's own order.
    pub entries: Vec<Listed>,
    /// How many were left out.
    pub more: usize,
    /// Counts over the whole folder, so a question about "how many" is answered with numbers
    /// rather than with every path in it.
    pub tally: crate::prompt::Tally,
    /// The folder these entries belong to. The app reads the pane's view, and a pane that has
    /// not caught up yet hands over the folder the user just left: a count of that folder said
    /// about this one is a confident wrong answer, so the path travels with the count and the
    /// two have to agree.
    pub folder: Option<PathBuf>,
}

/// A file the index found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// The absolute path the index matched.
    pub path: PathBuf,
    /// Its size in bytes.
    pub size: u64,
    /// `YYYY-MM-DD`, empty when the time isn't known.
    pub changed: String,
}

/// What `search_files` was asked for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    /// Only files with this extension.
    pub ext: Option<String>,
    /// Only files at least this many megabytes.
    pub min_size_mb: Option<u64>,
    /// Only files changed within this many days.
    pub modified_days: Option<u64>,
    /// Only names containing this text.
    pub name_contains: Option<String>,
    /// Only files under this folder.
    pub folder: Option<PathBuf>,
    /// How many to bring back at most.
    pub limit: usize,
}

impl Filter {
    /// The tool's arguments, read without trusting them: a limit over 200 is cut, and an
    /// extension with a dot in it loses the dot.
    pub fn from_args(args: &Value) -> Self {
        let text = |key: &str| {
            args.get(key)
                .and_then(|value| value.as_str())
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
        };
        let number = |key: &str| args.get(key).and_then(serde_json::Value::as_u64);
        Self {
            ext: text("ext").map(|ext| ext.trim_start_matches('.').to_lowercase()),
            min_size_mb: number("min_size_mb"),
            modified_days: number("modified_days"),
            name_contains: text("name_contains"),
            folder: text("folder").map(PathBuf::from),
            limit: number("limit").unwrap_or(50).clamp(1, 200) as usize,
        }
    }
}

/// What the app gives the crate.
pub trait Host {
    /// The folder the user is looking at.
    fn listing(&self) -> Listing;
    /// A search of the local index.
    fn search(&self, filter: &Filter) -> Vec<Found>;
    /// Puts paths on the shelf; returns how many were added.
    fn stage(&self, paths: &[PathBuf]) -> usize;
    /// Whether something is already at this path (for the card's clash marks).
    fn exists(&self, path: &Path) -> bool;

    /// Every folder a question could be naming: the subfolders of this one, then the well-known
    /// folders of the profile. The crate picks the one that matches, and refuses when two do.
    fn folders(&self) -> Vec<PathBuf> {
        Vec::new()
    }

    /// How many things are on the shelf. The shelf is the app's, and the crate only counts it.
    fn shelf_count(&self) -> usize {
        0
    }

    /// Everything on this PC whose name matches `name`, wherever it is: the whole index, not the
    /// folder on screen. `folders_only` asks for folders. The default is nothing found, which the
    /// reader reads as "ask", never as "there is nothing there".
    fn find_name(&self, _name: &str, _folders_only: bool) -> Vec<PathBuf> {
        Vec::new()
    }

    /// The listing of another folder, read the same way as this one. `None` when it cannot be
    /// read: a count of a folder that was not read is worse than no answer.
    fn listing_at(&self, _path: &Path) -> Option<Listing> {
        None
    }

    /// Where a well-known place really is on this PC, as the system itself says: the desktop a
    /// Windows profile moved into OneDrive lives in `OneDrive\Desktop`, not in
    /// `%USERPROFILE%\Desktop`, and the guess the crate makes on its own is the wrong one there.
    /// `None` leaves the crate's own reading of the word (`registry::place_named`).
    fn place(&self, _name: &str) -> Option<PathBuf> {
        None
    }
}

/// A host with nothing in it: for tests and for a build with no window open.
#[derive(Default)]
pub struct Empty;

impl Host for Empty {
    fn listing(&self) -> Listing {
        Listing::default()
    }

    fn search(&self, _filter: &Filter) -> Vec<Found> {
        Vec::new()
    }

    fn stage(&self, _paths: &[PathBuf]) -> usize {
        0
    }

    fn exists(&self, _path: &Path) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_filter_is_read_without_trusting_it() {
        let filter = Filter::from_args(&json!({
            "ext": ".PDF", "min_size_mb": 200, "modified_days": 180,
            "name_contains": "trip", "limit": 5000
        }));
        assert_eq!(filter.ext.as_deref(), Some("pdf"));
        assert_eq!(filter.min_size_mb, Some(200));
        assert_eq!(filter.modified_days, Some(180));
        assert_eq!(filter.name_contains.as_deref(), Some("trip"));
        assert_eq!(filter.limit, 200);
    }

    #[test]
    fn an_empty_filter_is_a_search_for_anything() {
        let filter = Filter::from_args(&json!({}));
        assert_eq!(filter.ext, None);
        assert_eq!(filter.limit, 50);
    }
}
