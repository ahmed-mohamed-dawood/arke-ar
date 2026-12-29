// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! A plan card on screen at launch, for screenshots (builds with `demo-plan` only, never a
//! release): `ATHEER_DEMO_PLAN` names a state, the plan is put in بسيط's store and its page opened.
//!
//! The card draws through the same `plan_card` a sentence read by the reader goes through, so the
//! picture is the card as it draws — what is made up here is only the batch, not the drawing. The
//! states are the ones the card has to be seen in:
//!
//! - `normal`: a plan that runs on one tick, with nothing under the button.
//! - `trash`: a plan the card always asks about: the button is dead, the reason is above an empty
//!   box.
//! - `trash-confirmed`: the same plan with that box ticked, and the button live again.
//! - `move-many`: a move of more than one file, which asks for the other reason.
//! - `uncertain`: a plan whose two best readings are 0.60 and 0.50 apart — no model gives this yet
//!   (0.17.55 connects one), so the numbers are put here by hand.

use std::path::PathBuf;

use atheer_smart_assist::plan::{Action, ActionKind, Plan, PlanItem};

use crate::basit::BasitStore;

/// The state `ATHEER_DEMO_PLAN` asked for, on screen. Does nothing when it is not set.
pub(crate) fn open(cx: &mut gpui::App) {
    let Some(state) = std::env::var_os("ATHEER_DEMO_PLAN") else {
        return;
    };
    let state = state.to_string_lossy().into_owned();
    let Some((plan, said)) = plan_for(&state) else {
        log::warn!("demo plan: no state called {state}");
        return;
    };
    let tick_the_box = state == "trash-confirmed";
    log::info!(
        "demo plan: {state}, {} rows, confirmation {:?}",
        plan.items.len(),
        plan.confirmation()
    );
    BasitStore::global(cx).update(cx, |store, cx| {
        store.set_plan(Some(plan), said, cx);
        if tick_the_box {
            store.confirm(true, cx);
        }
    });
    crate::workspace::open_basit(cx);
}

/// The batch and the sentence that asked for it, for one state.
fn plan_for(state: &str) -> Option<(Plan, String)> {
    let folder = crate::app_windows::home_folder();
    let row = |kind: ActionKind, name: &str, to: Option<PathBuf>| PlanItem {
        action: Action {
            kind,
            path: folder.join(name),
            to,
            name: None,
        },
        selected: true,
        clash: None,
        refused: None,
    };
    let plan = |summary: &str, items: Vec<PlanItem>| Plan {
        summary: summary.to_owned(),
        items,
        folder: Some(folder.clone()),
        ..Plan::default()
    };
    Some(match state {
        "normal" => (
            plan("فولدر جديد", vec![row(ActionKind::CreateFolder, "فولدر جديد", None)]),
            "انشئ فولدر جديد".to_owned(),
        ),
        "trash" | "trash-confirmed" => (
            plan(
                "مسح الملفات",
                vec![
                    row(ActionKind::MoveToTrash, "تقرير.pdf", None),
                    row(ActionKind::MoveToTrash, "صورة.png", None),
                ],
            ),
            "امسح الملفات".to_owned(),
        ),
        "move-many" => (
            plan(
                "نقل الصور",
                vec![
                    row(ActionKind::MoveFile, "1.jpg", Some(folder.join("صور"))),
                    row(ActionKind::MoveFile, "2.jpg", Some(folder.join("صور"))),
                ],
            ),
            "انقل الصور".to_owned(),
        ),
        "uncertain" => {
            let mut plan = plan(
                "فولدر جديد",
                vec![row(ActionKind::CreateFolder, "فولدر جديد", None)],
            );
            plan.top1_prob = Some(0.60);
            plan.top2_prob = Some(0.50);
            (plan, "افتح فولدر المسلسل".to_owned())
        }
        _ => return None,
    })
}
