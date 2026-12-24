// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! What the Recap screen draws, worked out once and then only read.
//!
//! A [`RecapSnapshot`] is the whole of a screen: the year's numbers, the cards built from them, and
//! the day-one index counts if they have been taken. Drawing takes an `Arc<RecapSnapshot>` and never
//! reaches for the disk or a lock, so a frame cannot be slow because something else is busy.
//!
//! There are at most [`MAX_CARDS`] cards. The screen moves between them with an arrow key or a
//! button; nothing animates on its own, so the graphics card is idle while the screen is open.

use std::sync::Arc;

use crate::scan::Day1Snapshot;
use crate::stats::YearStats;

/// How many cards the screen may show.
pub const MAX_CARDS: usize = 6;

/// One card of the screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Card {
    /// The year in numbers: files handled, bytes moved, and how the four kinds divide.
    Totals {
        /// How many files were handled at all.
        files: u64,
        /// How many bytes were moved.
        bytes: u64,
        /// How many of each kind, by [`OpKind::index`].
        ops: [u64; 4],
    },
    /// The time saved against File Explorer. An estimate, and labelled as one on the screen.
    TimeSaved {
        /// Estimated milliseconds saved by searching.
        search_ms: u64,
        /// Estimated milliseconds saved by the file operations.
        ops_ms: u64,
        /// The two added together, so the screen does not have to.
        total_ms: u64,
    },
    /// The extensions the year handled most, largest first, at most five of them.
    TopExtensions {
        /// The extension name and how many files had it.
        rows: Vec<(String, u32)>,
    },
    /// When the work happened: the busiest month, weekday and hour.
    Activity {
        /// The busiest month (0-11) and how many files it had.
        busiest_month: Option<(u8, u32)>,
        /// The busiest weekday (0 = Sunday) and how many files it had.
        busiest_weekday: Option<(u8, u32)>,
        /// The busiest hour (0-23) and how many files it had.
        busiest_hour: Option<(u8, u32)>,
        /// The files handled in each hour, for the bar chart.
        by_hour: [u32; 24],
    },
    /// What Smart Assist did, as counts only.
    Assist {
        /// Conversations.
        chats: u32,
        /// Searches it ran on this computer.
        searches: u32,
        /// Plans the user applied.
        applied: u32,
        /// Plans the user turned down.
        rejected: u32,
    },
    /// What is on the disks now, from the day-one index snapshot.
    Index {
        /// How many files the index knows.
        files: u64,
        /// How many folders it knows.
        dirs: u64,
        /// The oldest modification year it saw, if it saw one.
        oldest_year: Option<i32>,
        /// Where the numbers came from, so the screen can say it.
        from_mft: bool,
    },
}

/// Everything one screen shows, ready to draw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecapSnapshot {
    /// The year it is about.
    pub year: i32,
    /// The numbers behind the cards, for the screen's own use.
    pub stats: YearStats,
    /// The cards, at most [`MAX_CARDS`].
    pub cards: Vec<Card>,
    /// Whether anything has been counted at all: a screen with nothing to show says so instead of
    /// drawing zeroes.
    pub empty: bool,
}

impl RecapSnapshot {
    /// Builds the screen from a year's numbers, and from the index snapshot when one has been
    /// taken. Cards with nothing in them are left out rather than shown as zeroes.
    #[must_use]
    pub fn build(stats: &YearStats, day1: Option<&Day1Snapshot>) -> Self {
        let mut cards = Vec::with_capacity(MAX_CARDS);

        let files: u64 = stats.ops.iter().sum();
        let bytes: u64 = stats.bytes.iter().sum();
        if files > 0 || bytes > 0 {
            cards.push(Card::Totals {
                files,
                bytes,
                ops: stats.ops,
            });
        }

        let search_ms = stats.saved_ms_est[0];
        let ops_ms = stats.saved_ms_est[1];
        if search_ms > 0 || ops_ms > 0 {
            cards.push(Card::TimeSaved {
                search_ms,
                ops_ms,
                total_ms: search_ms.saturating_add(ops_ms),
            });
        }

        let mut rows: Vec<(String, u32)> = stats
            .top_ext
            .iter()
            .filter(|(_, count)| *count > 0)
            .cloned()
            .collect();
        rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        rows.truncate(5);
        if !rows.is_empty() {
            cards.push(Card::TopExtensions { rows });
        }

        let busiest = |values: &[u32]| {
            values
                .iter()
                .enumerate()
                .max_by_key(|(_, count)| **count)
                .filter(|(_, count)| **count > 0)
                .map(|(ix, count)| (u8::try_from(ix).unwrap_or(0), *count))
        };
        if let Some(month) = busiest(&stats.by_month) {
            cards.push(Card::Activity {
                busiest_month: Some(month),
                busiest_weekday: busiest(&stats.by_weekday),
                busiest_hour: busiest(&stats.by_hour),
                by_hour: stats.by_hour,
            });
        }

        if stats.ai.iter().any(|count| *count > 0) {
            cards.push(Card::Assist {
                chats: stats.ai[0],
                searches: stats.ai[1],
                applied: stats.ai[2],
                rejected: stats.ai[3],
            });
        }

        if let Some(day1) = day1.filter(|day1| day1.files > 0) {
            cards.push(Card::Index {
                files: day1.files,
                dirs: day1.dirs,
                oldest_year: day1.oldest_year,
                from_mft: day1.from_mft,
            });
        }

        cards.truncate(MAX_CARDS);
        Self {
            year: stats.year,
            stats: stats.clone(),
            empty: cards.is_empty(),
            cards,
        }
    }

    /// The snapshot as the screen holds it: one allocation, shared, never changed.
    #[must_use]
    pub fn shared(self) -> Arc<Self> {
        Arc::new(self)
    }
}

/// Estimated milliseconds as the screen shows them: hours and minutes, rounded down.
#[must_use]
pub const fn as_hours_and_minutes(millis: u64) -> (u64, u64) {
    let minutes = millis / 60_000;
    (minutes / 60, minutes % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{AssistKind, OpKind};
    use crate::scan::Day1Snapshot;

    fn full_year() -> YearStats {
        let mut stats = YearStats::new(2026);
        stats.add_files(OpKind::Copy, 10, 2_048, None, 4, 11, 1);
        stats.add_files(OpKind::Move, 5, 1_024, None, 6, 12, 2);
        stats.add_search(600_000);
        stats.add_assist(AssistKind::Chat);
        stats.add_assist(AssistKind::LocalSearch);
        let slot = stats.extension_slot("mp4");
        stats.add_files(OpKind::Copy, 7, 0, Some(slot), 4, 11, 1);
        stats
    }

    #[test]
    fn a_quiet_year_has_no_cards() {
        let snapshot = RecapSnapshot::build(&YearStats::new(2026), None);
        assert!(snapshot.empty);
        assert!(snapshot.cards.is_empty());
    }

    #[test]
    fn a_busy_year_has_the_cards_its_numbers_earn() {
        let snapshot = RecapSnapshot::build(&full_year(), None);
        assert!(!snapshot.empty);
        assert!(snapshot.cards.len() <= MAX_CARDS);
        assert!(matches!(snapshot.cards[0], Card::Totals { files: 22, .. }));
        assert!(matches!(snapshot.cards[1], Card::TimeSaved { .. }));
        assert!(matches!(snapshot.cards[2], Card::TopExtensions { .. }));
        assert!(matches!(snapshot.cards[3], Card::Activity { .. }));
        assert!(matches!(snapshot.cards[4], Card::Assist { .. }));
    }

    #[test]
    fn the_index_snapshot_is_a_card_of_its_own_and_the_last_one() {
        let day1 = Day1Snapshot {
            files: 1_000,
            dirs: 200,
            oldest_year: Some(1998),
            top_ext: Vec::new(),
            from_mft: false,
        };
        let snapshot = RecapSnapshot::build(&full_year(), Some(&day1));
        assert_eq!(snapshot.cards.len(), MAX_CARDS);
        assert!(matches!(
            snapshot.cards[MAX_CARDS - 1],
            Card::Index {
                files: 1_000,
                oldest_year: Some(1998),
                from_mft: false,
                ..
            }
        ));
    }

    #[test]
    fn an_index_snapshot_with_nothing_in_it_is_not_a_card() {
        let day1 = Day1Snapshot::default();
        let snapshot = RecapSnapshot::build(&full_year(), Some(&day1));
        assert!(
            snapshot
                .cards
                .iter()
                .all(|card| !matches!(card, Card::Index { .. }))
        );
    }

    #[test]
    fn the_busiest_month_is_the_one_with_the_most_files() {
        let snapshot = RecapSnapshot::build(&full_year(), None);
        let Some(Card::Activity { busiest_month, .. }) = snapshot
            .cards
            .iter()
            .find(|card| matches!(card, Card::Activity { .. }))
        else {
            panic!("no activity card");
        };
        assert_eq!(*busiest_month, Some((4, 17)));
    }

    #[test]
    fn time_is_shown_in_hours_and_minutes() {
        assert_eq!(as_hours_and_minutes(0), (0, 0));
        assert_eq!(as_hours_and_minutes(3_600_000), (1, 0));
        assert_eq!(as_hours_and_minutes(5_400_000), (1, 30));
        assert_eq!(as_hours_and_minutes(59_999), (0, 0));
    }
}
