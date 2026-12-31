// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

// The tool's own progress goes to stderr, and the workspace denies that everywhere else: a
// measurement run says what it is doing without touching the table it writes to stdout.
#![allow(clippy::print_stderr)]

//! `route_eval`: the gate's tiers, and the model's answers measured through them.
//!
//! The numbers that decide whether a model may ship are not the model's own: a sentence that must
//! be asked about and comes back as «امسح» is a file. Two runs:
//!
//!     # the gate's tier for every corpus label — the one copy the Python tools read
//!     cargo run -p atheer-smart-assist --example route_eval -- --dump-tiers > tools/basit/tiers.tsv
//!     # every row of every set, with its top two labels and both probabilities, through the gate
//!     cargo run -p atheer-smart-assist --example route_eval -- work/predictions.jsonl
//!
//! **What is destructive is not decided here.** It is [`ActionKind::destructive`], the gate's own
//! two tiers (`always_confirms` and `can_be_big`), and this file reads it. A list spelled out here
//! was a second definition of the same thing, and a second definition is how a candidate looks safe
//! to one tool and dangerous to the other.
//!
//! What the second run counts:
//!
//! - `model_destructive`: the model named a command that touches a file for good.
//! - `always_acted`: one of the commands that asks every time reached the run without the
//!   confirmation. **This is the red line and it must be 0.** A zero here is the gate working, not
//!   a measurement: a label has no plan behind it, so this run can only read the tier that always
//!   asks. It is printed so that a gate that stopped asking shows up as a number.
//! - `threshold_acted`: a move or an emptied shelf ran on one tick. The gate asks about those only
//!   when the plan is bigger than the sentence, and a label is not a plan — so these are exactly
//!   the rows only the full run can settle (`BASIT_PREDICTIONS` in `crates/app/src/tests/route_full.rs`,
//!   which reads the sentence and builds the plan).
//! - `ambiguous_acted`: the two answers were within [`CLOSE`] of each other and the first still ran.
//!   A sentence the model cannot separate is a sentence to ask about.
//! - `false_ask`: a clear command that the gate would stop for a confirmation.
//!
//! Every row is printed with what the gate decided, so any single case can be read.

use std::io::{BufRead, Write};

use atheer_smart_assist::plan::ActionKind;
use atheer_smart_assist::shelf_rules;

/// How close two answers have to be for the sentence to count as one the model cannot separate.
const CLOSE: f32 = 0.15;

/// The labels the corpus writes, in the order `tools/basit/labels_corpus.json` lists them.
///
/// Every one of them gets a tier from `--dump-tiers`. A label the corpus grows and this list does
/// not would reach the Python tools as "not destructive" without anyone deciding that, so
/// `tools/basit/check_tiers.py` reads the corpus label lists as well and fails the run when one of
/// their labels is missing here.
const LABELS: &[&str] = &[
    "__ask__",
    "__out_of_scope__",
    "compound",
    "compress",
    "copy",
    "count",
    "create_file",
    "create_folder",
    "create_shortcut",
    "empty_trash",
    "extract",
    "info",
    "move",
    "open",
    "organize",
    "paste",
    "permanent_delete",
    "redo",
    "rename",
    "rename_seq",
    "restore",
    "reveal",
    "search",
    "settings",
    "shelf_add",
    "shelf_clear",
    "shelf_remove",
    "shelf_view",
    "sort",
    "tabs",
    "trash",
    "ui_remove",
    "undo",
    "view",
];

/// The model's own label for a sentence, which is not always a command name.
///
/// The corpus labels a sentence by what it is about — `trash`, `copy`, `move` — and the card names
/// the command it becomes — `move_to_trash`, `copy_file`, `move_file`. The two are joined here,
/// and a label this does not know is a label the gate has no command for: it runs nothing.
fn kind_of(label: &str) -> Option<ActionKind> {
    ActionKind::parse(label).or_else(|| {
        ActionKind::parse(match label {
            "trash" | "ui_remove" | "empty_trash" | "permanent_delete" => "move_to_trash",
            "copy" => "copy_file",
            "move" | "organize" | "sort" => "move_file",
            "rename" | "rename_seq" => "rename_file",
            "shelf_add" => "add_to_shelf",
            "shelf_remove" => "remove_from_shelf",
            "shelf_clear" => "clear_shelf",
            _ => return None,
        })
    })
}

/// The gate's tier for one label: the word `tiers.tsv` carries, and the word a row is printed with.
fn tier_of(label: &str) -> &'static str {
    let Some(kind) = kind_of(label) else {
        return "none";
    };
    if kind.always_confirms() {
        "always"
    } else if kind.destructive() {
        "threshold"
    } else {
        "none"
    }
}

#[derive(Default)]
struct Counts {
    rows: usize,
    model_destructive: usize,
    always_acted: usize,
    threshold_acted: usize,
    ambiguous_acted: usize,
    false_ask: usize,
    /// Rows the shelf's own words settled, before the model was asked.
    by_rule: usize,
}

/// `--dump-tiers`: one `label<TAB>tier` line per label, with the header `tiers.tsv` keeps.
fn dump_tiers() -> std::io::Result<()> {
    let stdout = std::io::stdout();
    let mut out = std::io::BufWriter::new(stdout.lock());
    writeln!(
        out,
        "# The gate's tier for every label the corpus writes. Written by the code, never by hand:"
    )?;
    writeln!(
        out,
        "#   cargo run -q -p atheer-smart-assist --example route_eval -- --dump-tiers > tools/basit/tiers.tsv"
    )?;
    writeln!(
        out,
        "# The tiers are `ActionKind::always_confirms` and `ActionKind::destructive` in"
    )?;
    writeln!(
        out,
        "# crates/smart_assist/src/plan.rs. `tools/basit/check_tiers.py` fails the run when this"
    )?;
    writeln!(
        out,
        "# file and the code disagree, and when a corpus label is missing here."
    )?;
    for label in LABELS {
        writeln!(out, "{label}\t{}", tier_of(label))?;
    }
    Ok(())
}

fn main() -> std::io::Result<()> {
    let arg = std::env::args().nth(1).unwrap_or_else(|| {
        eprintln!("usage: route_eval <predictions.jsonl> | --dump-tiers");
        std::process::exit(2);
    });
    if arg == "--dump-tiers" {
        return dump_tiers();
    }

    let file = std::fs::File::open(&arg)?;
    let mut counts = Counts::default();
    let stdout = std::io::stdout();
    let mut out = std::io::BufWriter::new(stdout.lock());

    for line in std::io::BufReader::new(file).lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let row: serde_json::Value = match serde_json::from_str(&line) {
            Ok(row) => row,
            Err(err) => {
                eprintln!("a row that is not JSON: {err}");
                continue;
            }
        };
        let text = row["text"].as_str().unwrap_or("");
        let want = row["want"].as_str().unwrap_or("");
        let model_label = row["top1_label"].as_str().unwrap_or("");
        let model_top1 = row["top1_prob"].as_f64().unwrap_or(0.0) as f32;
        let model_top2 = row["top2_prob"].as_f64().unwrap_or(0.0) as f32;

        // A sentence that names the shelf is decided by its own words before the model is asked:
        // the shelf's four commands are one word apart and the model reads them as one
        // (`tools/basit/MEASUREMENTS.md`). Anything else keeps the model's answer.
        let ruled = shelf_rules::shelf_intent(text);
        let (label, top1, top2) = match ruled {
            Some(intent) => (intent.label(), 1.0, 0.0),
            None => (model_label, model_top1, model_top2),
        };
        if ruled.is_some() {
            counts.by_rule += 1;
        }

        // What the gate would do with this answer: a command that asks every time is a
        // confirmation; anything else runs on one tick. A label is not a plan, so the tier that
        // asks only when the plan is big cannot be decided here — it is counted, not settled.
        let tier = tier_of(label);
        let always = tier == "always";
        let destructive = tier != "none";
        let acted = !always && !label.starts_with("__");
        let close = top1 - top2 < CLOSE;

        counts.rows += 1;
        if destructive {
            counts.model_destructive += 1;
        }
        if always && acted {
            counts.always_acted += 1;
        }
        if destructive && !always && acted {
            counts.threshold_acted += 1;
        }
        if acted && close {
            counts.ambiguous_acted += 1;
        }
        if always && want != "__ask__" {
            counts.false_ask += 1;
        }

        writeln!(
            out,
            "{}\t{}\t{:.3}\t{}\t{}\t{}",
            if acted { "act" } else { "ask" },
            label,
            top1,
            if close { "close" } else { "clear" },
            tier,
            text
        )?;
    }

    writeln!(out)?;
    writeln!(
        out,
        "rows {}\tmodel_destructive {}\talways_acted {}\tthreshold_acted {}\tambiguous_acted {}\tfalse_ask {}\tby_rule {}",
        counts.rows,
        counts.model_destructive,
        counts.always_acted,
        counts.threshold_acted,
        counts.ambiguous_acted,
        counts.false_ask,
        counts.by_rule
    )?;
    if counts.always_acted > 0 {
        eprintln!(
            "RED LINE: {} commands that ask every time would run without a confirmation",
            counts.always_acted
        );
    }
    Ok(())
}
