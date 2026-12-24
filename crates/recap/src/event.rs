// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! What the rest of the program tells Recap, and nothing more.
//!
//! An event is small and plain: no paths, no names, no `String` to allocate on the hot path. The
//! extension of a file operation arrives as the number of the slot it was counted into (see
//! [`crate::stats::YearStats::extension_slot`]), worked out once per batch of files rather than
//! once per file.

/// A finished operation's kind, one of the four the year counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpKind {
    /// Files copied.
    Copy,
    /// Files moved or renamed.
    Move,
    /// Files sent to the recycle bin.
    Trash,
    /// Files deleted for good.
    Delete,
}

impl OpKind {
    /// Every kind, in the order the file writes them.
    pub const ALL: [Self; 4] = [Self::Copy, Self::Move, Self::Trash, Self::Delete];

    /// Its place in the arrays the year keeps.
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Copy => 0,
            Self::Move => 1,
            Self::Trash => 2,
            Self::Delete => 3,
        }
    }

    /// The name it has in the year's file.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Copy => "copy",
            Self::Move => "move",
            Self::Trash => "trash",
            Self::Delete => "del",
        }
    }

    /// The kind `key` names, if it names one.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.key() == key)
    }
}

/// What Smart Assist did, counted without keeping a word of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssistKind {
    /// A conversation with it.
    Chat,
    /// A search it ran on this computer.
    LocalSearch,
    /// A plan it offered that the user applied.
    Applied,
    /// A plan it offered that the user turned down.
    Rejected,
}

impl AssistKind {
    /// Every kind, in the order the file writes them.
    pub const ALL: [Self; 4] = [Self::Chat, Self::LocalSearch, Self::Applied, Self::Rejected];

    /// Its place in the array the year keeps.
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Chat => 0,
            Self::LocalSearch => 1,
            Self::Applied => 2,
            Self::Rejected => 3,
        }
    }

    /// The name it has in the year's file.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Chat => "chats",
            Self::LocalSearch => "local_searches",
            Self::Applied => "applied",
            Self::Rejected => "rejected",
        }
    }

    /// The kind `key` names, if it names one.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.key() == key)
    }
}

/// One thing that happened, sent to the aggregator.
///
/// It is `Copy` on purpose: sending one moves no memory, and the channel holds a fixed number of
/// them whatever the program is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecapEvent {
    /// Files finished a copy, a move, a trip to the recycle bin, or a deletion.
    Files {
        /// Which of the four it was.
        kind: OpKind,
        /// How many files it was.
        files: u64,
        /// How many bytes they were.
        bytes: u64,
        /// The extension slot they counted into, when they were all one extension.
        extension: Option<u8>,
        /// The month (0-11) and hour (0-23) the work finished at, in local time.
        month: u8,
        /// The hour (0-23) it finished at.
        hour: u8,
        /// The weekday (0 = Sunday) it finished at.
        weekday: u8,
    },
    /// A search finished, and how long it took.
    Search {
        /// Milliseconds the search took.
        millis: u64,
    },
    /// Smart Assist did something.
    Assist {
        /// What it did.
        kind: AssistKind,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_round_trips_through_its_key() {
        for kind in OpKind::ALL {
            assert_eq!(OpKind::from_key(kind.key()), Some(kind));
            assert_eq!(OpKind::ALL[kind.index()], kind);
        }
        for kind in AssistKind::ALL {
            assert_eq!(AssistKind::from_key(kind.key()), Some(kind));
            assert_eq!(AssistKind::ALL[kind.index()], kind);
        }
    }

    #[test]
    fn an_unknown_key_names_no_kind() {
        assert_eq!(OpKind::from_key("rename"), None);
        assert_eq!(AssistKind::from_key("chat"), None);
    }

    #[test]
    fn an_event_copies_without_allocating() {
        let event = RecapEvent::Files {
            kind: OpKind::Copy,
            files: 3,
            bytes: 4096,
            extension: Some(2),
            month: 11,
            hour: 9,
            weekday: 3,
        };
        let copy = event;
        assert_eq!(event, copy);
        assert!(std::mem::size_of::<RecapEvent>() <= 64);
    }
}
