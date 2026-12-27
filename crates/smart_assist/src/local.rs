// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Where a sentence this PC can carry out on its own plugs in.
//!
//! The Arabic reader that turns "حط الصورة في الشيلف" into a plan is its own feature, and this
//! is the socket it goes into: one trait, one call, and the assistant's own path (local first,
//! then the model, then a plain answer) does not change when it lands. Nothing here calls a
//! model and nothing here reaches the network.

use std::path::Path;

use crate::plan::Plan;

// How `basit` plugs in (its interface is in `basit-interface-ar.md`, and its crate has no
// dependencies and no network):
//
//   * `Parser::load(tables, name_index)` once, at startup: the two JSON files travel inside the
//     exe (`include_str!`), so there is nothing to install next to it.
//   * `parse_with(raw, context_names, selected_names)`: `context_names` is the open folder's
//     listing (the app already builds one for every message) and `selected_names` is the
//     explorer's selection.
//   * `Decision::Full(ir)` / `Decision::Plan(steps)` with `exec_kind == "plan"` becomes the
//     [`Plan`] this trait returns: `exec_id` picks the [`crate::plan::ActionKind`], `scope` and
//     `name`/`selector` pick the files, `target` is the destination, and `guards` are carried
//     onto the card as they are.
//   * `exec_kind == "tool"` (`stage_to_shelf`, `search_files`) is the app's own work: it comes
//     back as an ask, not a plan.
//   * `exec_kind == "command"` / `"request"` / `"menu"` runs the app's command by `exec_id`; no
//     model is asked and no plan is built.
//   * `Question` and `Out` answer in words: what is missing, or that this is outside the app.
//
// The app owns execution and undo; `basit` owns the words. Nothing above is written yet: it waits
// for the crate.

/// Whether a local plan may run at all, judged by its own words.
///
/// The Arabic reader's tables tie "شيلف" to the Recycle Bin, and "حط الصورة في الشيلف" means the
/// shelf, not the bin. A sentence that talks about the shelf or the tray must never delete
/// anything, whatever the tables say: a deletion only runs when the sentence itself asks for one.
/// This is checked here, in the layer that runs the plan, so a wrong table can cost a refused
/// message and not a file.
#[must_use]
pub fn allowed(text: &str, plan: &Plan) -> bool {
    let deletes = plan
        .items
        .iter()
        .any(|item| item.action.kind == crate::plan::ActionKind::MoveToTrash);
    if !deletes {
        return true;
    }
    let lower = text.to_lowercase();
    let shelf = ["شيلف", "رف ", "الرف", "shelf", "tray"];
    if shelf.iter().any(|word| lower.contains(word)) {
        return false;
    }
    let delete_words = [
        "احذف",
        "امسح",
        "حذف",
        "مسح",
        "زبالة",
        "سلة",
        "delete",
        "trash",
        "remove",
    ];
    delete_words.iter().any(|word| lower.contains(word))
}

/// A reader of commands that needs no network.
pub trait LocalReader: Send + Sync {
    /// The plan `text` asks for, when this PC can work it out on its own: `folder` is the one the
    /// user is looking at, and `None` means this is not a command it knows.
    fn read(&self, text: &str, folder: &Path) -> Option<Plan>;
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    reason = "a test that cannot set up its own data should fail loudly, not return early"
)]
mod tests {
    use super::*;
    use crate::plan::{Action, ActionKind, PlanItem};

    fn plan(kind: ActionKind) -> Plan {
        Plan {
            summary: String::new(),
            items: vec![PlanItem {
                action: Action {
                    kind,
                    path: "C:/pictures/one.png".into(),
                    to: None,
                    name: None,
                },
                selected: true,
                clash: None,
                refused: None,
            }],
        }
    }

    /// The shelf is not the bin: a sentence about the shelf never deletes, even when the tables
    /// say `move_to_trash`, and a sentence that does ask to delete still may.
    #[test]
    fn the_shelf_never_deletes() {
        let trash = plan(ActionKind::MoveToTrash);
        assert!(!allowed("حط الصورة في الشيلف", &trash));
        assert!(!allowed("حطها في الرف", &trash));
        assert!(!allowed("put it on the shelf", &trash));
        assert!(allowed("امسح الصورة", &trash));
        assert!(allowed("حطها في السلة", &trash));
        // A move is not a deletion, and nothing about it is refused.
        assert!(allowed("حط الصورة في الشيلف", &plan(ActionKind::MoveFile)));
    }
}
