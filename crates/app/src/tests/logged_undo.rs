// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The operations log read back at start: what the run before this one did is in the undo
//! history, so Ctrl+Z and the Edit menu can take it back after Atheer was closed, newest last.

use super::*;
use crate::explorer::UndoHistory;
use crate::op_log::Record;
use crate::shell::{PutBack, Undo};

/// A move of `name` into `folder`, as the log holds it.
fn moved(folder: &str, name: &str) -> Record {
    Record {
        verb: "op.move",
        undo: Undo::PutBack(vec![PutBack {
            now: format!(r"{folder}\{name}"),
            parent: PathBuf::from(folder),
            name: name.to_owned(),
        }]),
    }
}

/// What Ctrl+Z would undo: its name, and the item it would put back.
fn would_undo(cx: &TestAppContext) -> Option<(&'static str, String)> {
    cx.update(|cx| {
        let entry = UndoHistory::last(cx)?;
        let item = match &entry.undo {
            Undo::PutBack(items) => items.first()?.name.clone(),
            Undo::Remove(paths) => paths.first()?.to_string_lossy().to_string(),
        };
        Some((entry.verb, item))
    })
}

/// The newest operation in the log is the one Ctrl+Z takes first, and the older one waits behind
/// it: the history keeps the log's order.
#[gpui::test]
fn the_last_run_s_operations_are_there_to_undo(cx: &mut TestAppContext) {
    cx.update(|cx| {
        UndoHistory::seed(
            cx,
            &[moved(r"C:\b", "newer.txt"), moved(r"C:\b", "older.txt")],
        );
    });
    assert_eq!(
        would_undo(cx),
        Some(("op.move", "newer.txt".to_owned())),
        "the newest operation in the log is what Ctrl+Z undoes first"
    );
}

/// Read once: a window opened later, or a second call, doesn't put the same operations in again.
#[gpui::test]
fn the_log_is_read_once(cx: &mut TestAppContext) {
    cx.update(|cx| UndoHistory::seed(cx, &[moved(r"C:\b", "first.txt")]));
    cx.update(|cx| UndoHistory::seed(cx, &[moved(r"C:\b", "second.txt")]));
    assert_eq!(
        would_undo(cx),
        Some(("op.move", "first.txt".to_owned())),
        "the second read added nothing"
    );
}
