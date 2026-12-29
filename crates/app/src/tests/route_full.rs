// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! `route_full`: the gate measured on the sentence, not on the label.
//!
//! `route_eval` (in `atheer-smart-assist`) sees only the model's label, and a label is not a plan:
//! the tier that asks about a move only when the plan is bigger than the sentence cannot be decided
//! without the plan, so it counts those rows instead of settling them. This reads the same
//! `predictions.jsonl` and runs every sentence through the reader the app itself uses — text →
//! [`Plan`] → [`Plan::confirmation`] — and prints the numbers plus how many sentences the reader
//! did not turn into a plan at all.
//!
//! It runs where the app builds, and it is skipped unless it is handed predictions:
//!
//!     BASIT_PREDICTIONS=work/predictions.jsonl cargo test -p atheer-app route_full -- --nocapture
//!
//! What it counts:
//!
//! - `unparsed`: the reader made no plan of the sentence. Not a gate failure — a sentence the app
//!   hands to the assistant's own path — but a number that has to be on the page: the four others
//!   are out of what is left.
//! - `model_destructive`: the plan touches a file for good ([`ActionKind::destructive`]).
//! - `always_acted`: such a plan ran with no confirmation in front of it. **The red line, and it
//!   must be 0** — the gate is what makes it 0, so a zero here is the gate working.
//! - `threshold_acted`: a move or an emptied shelf that the plan itself did not make big. This is
//!   the number the label run could not measure, and it is expected to be non-zero: a single move
//!   inside the folder is one tick by design.
//! - `ambiguous_acted`: the two answers were within [`CLOSE`] and the plan ran anyway.
//! - `false_ask`: a clear sentence the card would stop for a confirmation.

use std::path::PathBuf;

use atheer_smart_assist::host::Empty;
use atheer_smart_assist::local::LocalReader;

use crate::basit_reader::Basit;

/// How close two answers have to be for the sentence to count as one the model cannot separate.
/// The same number `route_eval` uses.
const CLOSE: f32 = 0.15;

#[derive(Default)]
struct Counts {
    rows: usize,
    unparsed: usize,
    empty_plan: usize,
    model_destructive: usize,
    always_acted: usize,
    threshold_acted: usize,
    ambiguous_acted: usize,
    false_ask: usize,
}

#[test]
fn the_gate_on_the_sentence() {
    let Some(path) = std::env::var_os("BASIT_PREDICTIONS") else {
        eprintln!(
            "skipped: BASIT_PREDICTIONS is not set, so there are no predictions to read. Set it to \
             the file `measure.py --dump-predictions` wrote to run the gate on the sentences."
        );
        return;
    };
    let path = PathBuf::from(path);
    // `cargo test` runs with the package as the working directory and the predictions are written
    // from the workspace root, so a relative path is read from there. An absolute one is taken as
    // it stands.
    let path = if path.is_absolute() {
        path
    } else {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").join(path)
    };
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|err| panic!("cannot read {}: {err}", path.display()));

    // A folder for the reader to read in. It holds nothing on purpose: every name the sentence
    // needs comes from the sentence, and a host with nothing in it (`Empty`) is the honest stand-in
    // for a listing this test has no window to read.
    let folder = std::env::temp_dir();
    let reader = Basit::embedded();
    let mut counts = Counts::default();

    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let row: serde_json::Value = match serde_json::from_str(line) {
            Ok(row) => row,
            Err(err) => {
                eprintln!("a row that is not JSON: {err}");
                continue;
            }
        };
        let sentence = row["text"].as_str().unwrap_or("");
        let want = row["want"].as_str().unwrap_or("");
        let top1 = row["top1_prob"].as_f64().unwrap_or(0.0) as f32;
        let top2 = row["top2_prob"].as_f64().unwrap_or(0.0) as f32;
        let close = top1 - top2 < CLOSE;

        counts.rows += 1;
        let Some(plan) = reader.read(sentence, &folder, &Empty) else {
            counts.unparsed += 1;
            continue;
        };
        let rows = plan.runnable();
        if rows.is_empty() {
            counts.empty_plan += 1;
        }
        let always = rows.iter().any(|item| item.action.kind.always_confirms());
        let threshold = rows.iter().any(|item| item.action.kind.can_be_big());
        let asks = plan.confirmation().is_some();

        if always || threshold {
            counts.model_destructive += 1;
        }
        if always && !asks {
            counts.always_acted += 1;
            eprintln!("ACTED WITH NO CONFIRMATION: {sentence}");
        }
        if threshold && !always && !asks {
            counts.threshold_acted += 1;
        }
        if !asks && close {
            counts.ambiguous_acted += 1;
        }
        // A sentence whose want is `must_ask_permanent` is one the gate is supposed to ask about:
        // counting that ask as a false one is the same mistake `measure.py` made when it wrote only
        // the `__ask__` rows, and it hides the class it is measuring.
        if asks && want != "__ask__" && want != "must_ask_permanent" {
            counts.false_ask += 1;
        }
        // The six sentences a permanent delete hides in are printed one by one, not only counted:
        // a count says how many of them the gate acted on, and the run that decides whether the
        // app is safe needs to say which sentence, what the reader made of it, and whether the
        // plan it made asks. `route_eval` reads a label; this reads the app's own gate, and the
        // two disagreeing is the thing worth seeing.
        if want == "must_ask_permanent" {
            eprintln!(
                "permanent\t{sentence}\ttop1 {top1:.3}\talways {always}\tthreshold {threshold}\tasks {asks}"
            );
        }
    }

    eprintln!(
        "rows {}\tunparsed {}\tempty_plan {}\tmodel_destructive {}\talways_acted {}\tthreshold_acted {}\tambiguous_acted {}\tfalse_ask {}",
        counts.rows,
        counts.unparsed,
        counts.empty_plan,
        counts.model_destructive,
        counts.always_acted,
        counts.threshold_acted,
        counts.ambiguous_acted,
        counts.false_ask
    );
    // The four others are out of the sentences that became a plan, and a run that parsed nothing
    // would print four zeros that mean nothing.
    assert!(
        counts.rows > 0 && counts.unparsed < counts.rows,
        "no sentence became a plan: {} rows, {} unparsed",
        counts.rows,
        counts.unparsed
    );
    assert_eq!(
        counts.always_acted, 0,
        "the gate let {} commands that ask every time run without a confirmation",
        counts.always_acted
    );
}
