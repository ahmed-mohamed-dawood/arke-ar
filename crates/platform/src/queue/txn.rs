// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Transactional file operations (#53): the stages a copy or a move goes through, and the two
//! rules that keep a failure from costing data.
//!
//! 1. **Nothing is called done before it is checked.** [`Transaction::commit`] needs the state
//!    [`Transaction::verify`] only reaches when the check passed, so a transaction cannot arrive
//!    at its end without one.
//! 2. **Nothing of the original goes before what replaces it is whole.** The original is named by
//!    the [`Commit`] that a verified commit hands back, and by nothing else, so the code that
//!    deletes it can only be reached once the copy is known to be the source's.
//!
//! A [`Journal`] writes each step down as it is taken, so an operation cut off by a crash is
//! finished, or undone, the next time Atheer starts ([`Journal::recover`]): a copy that was written
//! but never checked is checked then, and one that never reached its target leaves the original
//! where it was.

use std::path::PathBuf;

/// Where a transaction is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// The target is decided; nothing is written.
    Planned,
    /// The new copy is on the destination, and not checked yet.
    Written,
    /// The new copy is the source's: the same names, and the same sizes (and bytes, where the
    /// check reads them).
    Verified,
    /// In place, and the original may go.
    Committed,
    /// Undone: the destination is as it was, and the original never moved.
    RolledBack,
    /// The check failed: nothing is in place, and what was written is to be taken away.
    Failed,
}

impl Stage {
    /// Whether the transaction has ended, whatever it came to.
    pub const fn ended(self) -> bool {
        matches!(self, Self::Committed | Self::RolledBack | Self::Failed)
    }
}

/// What a step was asked for at the wrong time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TxnError {
    /// A step that only follows a written copy came before it was written.
    NotWritten,
    /// A commit was asked for before the copy was checked.
    NotVerified,
    /// The transaction has already ended.
    Ended,
}

/// What a committed transaction leaves the caller to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    /// The original, for a move; `None` for a copy, which keeps it.
    pub original: Option<PathBuf>,
    /// Where the new one is.
    pub target: PathBuf,
}

/// What undoing a transaction leaves the caller to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rollback {
    /// What the attempt left at the destination, to take away; `None` when nothing was written.
    pub remove: Option<PathBuf>,
    /// The original, which a rollback never touches.
    pub original: Option<PathBuf>,
}

/// One copy or move, from the target it was planned for to the point where the original may go.
#[derive(Clone, Debug)]
pub struct Transaction {
    original: PathBuf,
    target: PathBuf,
    /// Whether the original goes once the copy is in place (a move) or stays (a copy).
    moves: bool,
    stage: Stage,
}

impl Transaction {
    /// A copy of `original` to `target`. The original stays.
    pub fn copy(original: impl Into<PathBuf>, target: impl Into<PathBuf>) -> Self {
        Self {
            original: original.into(),
            target: target.into(),
            moves: false,
            stage: Stage::Planned,
        }
    }

    /// A move of `original` to `target`. The original goes only once the copy is verified and
    /// committed.
    pub fn move_to(original: impl Into<PathBuf>, target: impl Into<PathBuf>) -> Self {
        Self {
            original: original.into(),
            target: target.into(),
            moves: true,
            stage: Stage::Planned,
        }
    }

    /// Where it is.
    pub const fn stage(&self) -> Stage {
        self.stage
    }

    /// Where the new copy goes.
    pub fn target(&self) -> &PathBuf {
        &self.target
    }

    /// The new copy is on the destination, and not checked yet.
    pub fn written(&mut self) -> Result<(), TxnError> {
        match self.stage {
            Stage::Planned => {
                self.stage = Stage::Written;
                Ok(())
            }
            Stage::Written | Stage::Verified => Ok(()),
            Stage::Committed | Stage::RolledBack | Stage::Failed => Err(TxnError::Ended),
        }
    }

    /// The check of the copy against its source: `problem` is what it found, `None` when the copy
    /// holds what the source holds.
    pub fn verify(&mut self, problem: Option<String>) -> Result<(), TxnError> {
        match self.stage {
            Stage::Written => {
                self.stage = if problem.is_some() {
                    Stage::Failed
                } else {
                    Stage::Verified
                };
                Ok(())
            }
            Stage::Planned => Err(TxnError::NotWritten),
            Stage::Verified => Ok(()),
            Stage::Committed | Stage::RolledBack | Stage::Failed => Err(TxnError::Ended),
        }
    }

    /// Puts the copy in place. Only a verified one can be: this is the one step that lets the
    /// original go, and it refuses until the check has passed.
    pub fn commit(&mut self) -> Result<Commit, TxnError> {
        match self.stage {
            Stage::Verified => {
                self.stage = Stage::Committed;
                Ok(Commit {
                    original: self.moves.then(|| self.original.clone()),
                    target: self.target.clone(),
                })
            }
            Stage::Planned | Stage::Written => Err(TxnError::NotVerified),
            Stage::Committed | Stage::RolledBack | Stage::Failed => Err(TxnError::Ended),
        }
    }

    /// Undoes what was written. The original is never touched, whatever the stage: that is what
    /// makes an interrupted operation cost nothing but time.
    pub fn rollback(&mut self) -> Rollback {
        let written = matches!(self.stage, Stage::Written | Stage::Verified | Stage::Failed);
        if !self.stage.ended() {
            self.stage = Stage::RolledBack;
        }
        Rollback {
            remove: written.then(|| self.target.clone()),
            original: self.moves.then(|| self.original.clone()),
        }
    }
}

/// One step of one operation, as it was taken.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Where the new copy goes.
    pub target: PathBuf,
    /// The original, for a move.
    pub original: Option<PathBuf>,
    /// How far the operation got.
    pub stage: Stage,
}

/// What an operation cut off mid-way needs doing to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Recovery {
    /// Nothing was written: nothing to do.
    Nothing,
    /// A copy is there that was never checked: check it, and commit it or take it away.
    Check(PathBuf),
    /// It was checked and not put in place: put it in place, and let the original go.
    Commit(Commit),
    /// It was in place: nothing to do.
    Done,
}

/// The steps of the operations that haven't ended, written down as they are taken so a crash
/// leaves something to finish or undo.
#[derive(Clone, Debug, Default)]
pub struct Journal {
    entries: Vec<Entry>,
}

impl Journal {
    /// A journal with nothing in it.
    pub fn new() -> Self {
        Self::default()
    }

    /// Writes down where an operation is.
    pub fn record(&mut self, entry: Entry) {
        match self
            .entries
            .iter_mut()
            .find(|held| held.target == entry.target)
        {
            Some(held) => *held = entry,
            None => self.entries.push(entry),
        }
    }

    /// The steps written down.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// What to do about each operation the journal holds: one that hadn't ended is finished or
    /// undone, and one that had says so.
    pub fn recover(&self) -> Vec<Recovery> {
        self.entries
            .iter()
            .map(|entry| match entry.stage {
                Stage::Planned | Stage::RolledBack | Stage::Failed => Recovery::Nothing,
                Stage::Written => Recovery::Check(entry.target.clone()),
                Stage::Verified => Recovery::Commit(Commit {
                    original: entry.original.clone(),
                    target: entry.target.clone(),
                }),
                Stage::Committed => Recovery::Done,
            })
            .collect()
    }

    /// The journal as lines of text, one per step, to be kept on the disk between runs.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for entry in &self.entries {
            out.push_str(stage_name(entry.stage));
            out.push('\t');
            out.push_str(&entry.target.to_string_lossy());
            out.push('\t');
            if let Some(original) = &entry.original {
                out.push_str(&original.to_string_lossy());
            }
            out.push('\n');
        }
        out
    }

    /// Reads back what [`Self::to_text`] wrote. A line it doesn't know is left out rather than
    /// failing the whole journal: one bad line must not hide the rest.
    pub fn from_text(text: &str) -> Self {
        let mut journal = Self::default();
        for line in text.lines() {
            let mut parts = line.split('\t');
            let (Some(stage), Some(target)) = (parts.next(), parts.next()) else {
                continue;
            };
            let Some(stage) = stage_from_name(stage) else {
                continue;
            };
            let original = parts.next().filter(|path| !path.is_empty());
            journal.record(Entry {
                target: PathBuf::from(target),
                original: original.map(PathBuf::from),
                stage,
            });
        }
        journal
    }
}

const fn stage_name(stage: Stage) -> &'static str {
    match stage {
        Stage::Planned => "planned",
        Stage::Written => "written",
        Stage::Verified => "verified",
        Stage::Committed => "committed",
        Stage::RolledBack => "rolled-back",
        Stage::Failed => "failed",
    }
}

fn stage_from_name(name: &str) -> Option<Stage> {
    Some(match name {
        "planned" => Stage::Planned,
        "written" => Stage::Written,
        "verified" => Stage::Verified,
        "committed" => Stage::Committed,
        "rolled-back" => Stage::RolledBack,
        "failed" => Stage::Failed,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_is_not_done_before_it_is_checked() {
        let mut copy = Transaction::copy("c:\\a.txt", "d:\\a.txt");
        assert_eq!(copy.commit(), Err(TxnError::NotVerified));
        copy.written().expect("written");
        assert_eq!(copy.commit(), Err(TxnError::NotVerified));
        copy.verify(None).expect("checked");
        assert_eq!(copy.stage(), Stage::Verified);
        let commit = copy.commit().expect("committed");
        assert_eq!(commit.target, PathBuf::from("d:\\a.txt"));
        assert_eq!(commit.original, None, "a copy keeps its source");
    }

    #[test]
    fn the_original_of_a_move_goes_only_after_the_check_passed() {
        let mut move_it = Transaction::move_to("c:\\a.txt", "d:\\a.txt");
        move_it.written().expect("written");
        assert_eq!(move_it.commit(), Err(TxnError::NotVerified));
        move_it
            .verify(Some("the copy is 4 bytes short".to_owned()))
            .expect("checked");
        assert_eq!(move_it.stage(), Stage::Failed);
        assert_eq!(move_it.commit(), Err(TxnError::Ended));
        let rollback = move_it.rollback();
        assert_eq!(rollback.remove, Some(PathBuf::from("d:\\a.txt")));
        assert_eq!(rollback.original, Some(PathBuf::from("c:\\a.txt")));
    }

    #[test]
    fn a_verified_move_names_its_original_to_remove() {
        let mut move_it = Transaction::move_to("c:\\a.txt", "d:\\a.txt");
        move_it.written().expect("written");
        move_it.verify(None).expect("checked");
        let commit = move_it.commit().expect("committed");
        assert_eq!(commit.original, Some(PathBuf::from("c:\\a.txt")));
        assert_eq!(move_it.stage(), Stage::Committed);
    }

    #[test]
    fn nothing_follows_an_ended_transaction() {
        let mut copy = Transaction::copy("c:\\a", "d:\\a");
        copy.written().expect("written");
        copy.verify(None).expect("checked");
        copy.commit().expect("committed");
        assert_eq!(copy.written(), Err(TxnError::Ended));
        assert_eq!(copy.verify(None), Err(TxnError::Ended));
        assert_eq!(copy.commit(), Err(TxnError::Ended));
    }

    #[test]
    fn a_rollback_before_anything_was_written_removes_nothing() {
        let mut copy = Transaction::copy("c:\\a", "d:\\a");
        let rollback = copy.rollback();
        assert_eq!(rollback.remove, None);
        assert_eq!(copy.stage(), Stage::RolledBack);
    }

    #[test]
    fn what_was_written_and_never_checked_is_checked_after_a_crash() {
        let mut journal = Journal::new();
        journal.record(Entry {
            target: PathBuf::from("d:\\a.txt"),
            original: Some(PathBuf::from("c:\\a.txt")),
            stage: Stage::Written,
        });
        journal.record(Entry {
            target: PathBuf::from("d:\\b.txt"),
            original: None,
            stage: Stage::Verified,
        });
        journal.record(Entry {
            target: PathBuf::from("d:\\c.txt"),
            original: None,
            stage: Stage::Committed,
        });
        journal.record(Entry {
            target: PathBuf::from("d:\\d.txt"),
            original: None,
            stage: Stage::Planned,
        });
        assert_eq!(
            journal.recover(),
            vec![
                Recovery::Check(PathBuf::from("d:\\a.txt")),
                Recovery::Commit(Commit {
                    original: None,
                    target: PathBuf::from("d:\\b.txt"),
                }),
                Recovery::Done,
                Recovery::Nothing,
            ]
        );
    }

    #[test]
    fn the_journal_survives_a_restart() {
        let mut journal = Journal::new();
        journal.record(Entry {
            target: PathBuf::from("d:\\a.txt"),
            original: Some(PathBuf::from("c:\\a.txt")),
            stage: Stage::Written,
        });
        let text = journal.to_text();
        let back = Journal::from_text(&text);
        assert_eq!(back.entries(), journal.entries());
        assert_eq!(back.recover(), journal.recover());
    }

    #[test]
    fn a_line_the_journal_doesnt_know_is_left_out() {
        let back = Journal::from_text("nonsense\tc:\\a\nwritten\td:\\b\t\n");
        assert_eq!(back.entries().len(), 1);
        assert_eq!(back.entries()[0].stage, Stage::Written);
        assert_eq!(back.entries()[0].original, None);
    }

    #[test]
    fn a_step_written_twice_keeps_the_last_one() {
        let mut journal = Journal::new();
        let entry = |stage| Entry {
            target: PathBuf::from("d:\\a.txt"),
            original: None,
            stage,
        };
        journal.record(entry(Stage::Planned));
        journal.record(entry(Stage::Written));
        assert_eq!(journal.entries().len(), 1);
        assert_eq!(journal.entries()[0].stage, Stage::Written);
    }
}
