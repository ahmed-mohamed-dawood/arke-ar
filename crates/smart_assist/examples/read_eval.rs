// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

// The tool's own progress goes to stderr, and the workspace denies that everywhere else: a
// measurement run says what it is doing without touching the table it writes to stdout.
#![allow(clippy::print_stderr)]

//! `read_eval`: why the local reader made no plan of a sentence.
//!
//! `route_full` (in `atheer-app`, on Windows) counts how many sentences the reader turned into a
//! plan. It says how many and not why, and the number alone cannot say whether the reader has no
//! grammar for that label at all, whether the wording was a near miss, or whether the sentence was
//! one that must not be acted on in the first place. This reads the same `predictions.jsonl` and
//! prints one line per sentence with the stage that refused it.
//!
//!     cargo run -q -p atheer-smart-assist --example read_eval -- work/predictions.jsonl > work/read.tsv
//!
//! The stages are the app reader's own order (`atheer_smart_assist::reader`, which the app's
//! `crates/app/src/basit_reader.rs` binds), and the two the
//! app decides on the plan rather than on the text are marked:
//!
//! - `compound`   the sentence asked for several things and `compound::read` planned them.
//! - `question`   `local::is_question`: a question is answered, never turned into a row.
//! - `registry`   one of the commands the crate knows by rule.
//! - `shelf`      a sentence about the shelf that the rules above did not take.
//! - `parser`     the crate's own grammar read it: the exec it names is printed with the row.
//! - `parse_question` / `parse_out`  the grammar itself said this is a question, or outside the app.
//! - `no_grammar` the grammar has no reading of the sentence at all.
//!
//! The two gates the app applies to a plan are counted, not applied: `exec_not_plan` (the exec is a
//! command, a tool or a menu — the app's own path, not a change to files) and `plan_unbuilt` (a
//! plan exec the app has no arm for, such as `copy_file`). What is left is `readable`: the reader
//! would build a plan out of it, and whether the files are there to name is the folder's business,
//! not this run's.
//!
//! Nothing here decides what is destructive: that is `ActionKind::destructive` in `plan.rs`, and
//! this file does not name it.

use std::io::{BufRead, Write};
use std::path::Path;

use atheer_smart_assist::host::Empty;
use atheer_smart_assist::reader::Reading;

/// The exec ids the app's reader can turn into a plan (`items_for` in `basit_reader.rs`).
const BUILT: [&str; 4] = ["move_file", "move_to_trash", "rename_file", "create_folder"];

fn main() -> std::io::Result<()> {
    let path = std::env::args().nth(1).unwrap_or_else(|| {
        eprintln!("usage: read_eval <predictions.jsonl>");
        std::process::exit(2);
    });
    let file = std::fs::File::open(&path)?;
    let parser = basit::Parser::embedded().expect("the embedded basit tables are checked in");
    // The folder the sentences are read in. With no second argument it is empty: the app reads in
    // the folder the user has open, this run has no window, and every name a plan needs from the
    // listing is therefore absent — a fact about the run, counted as its own number. A second
    // argument names a folder that holds the names, so the same rows can be measured with them
    // present; the default stays empty so the numbers measured before this existed keep theirs.
    let folder_arg = std::env::args().nth(2);
    let folder = folder_arg.as_deref().map_or(Path::new(""), Path::new);

    let stdout = std::io::stdout();
    let mut out = std::io::BufWriter::new(stdout.lock());
    let mut counts = std::collections::BTreeMap::<&str, usize>::new();
    let mut rows = 0usize;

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
        let top1 = row["top1_label"].as_str().unwrap_or("");
        rows += 1;

        // The order is the app's own (`atheer_smart_assist::reader`), not a copy of it: a copy
        // measures the order it was written against, and the app moves on without it.
        let (stage, exec) =
            match atheer_smart_assist::reader::read_stage(&parser, text, folder, &Empty) {
                Reading::Compound(plan) => ("compound", planned(&plan)),
                Reading::Question => ("question", String::new()),
                Reading::Registry(plan) => ("registry", planned(&plan)),
                // A name the sentence gives, looked up on the machine: the measurement's host holds
                // nothing, so this stage never fires here and is counted if it ever does.
                Reading::Named(_) => ("named", String::new()),
                Reading::Shelf => ("shelf", String::new()),
                // The grammar's own reason, so a run can be read by why and not only by how many.
                Reading::Grammar(decision) => match decision {
                    basit::Decision::Full(ir) => plan_of(ir),
                    basit::Decision::Plan(steps) => steps
                        .iter()
                        .map(|ir| plan_of(ir.clone()).0)
                        .find(|stage| *stage != "readable")
                        .map_or(("readable", String::new()), |stage| (stage, String::new())),
                    decision @ (basit::Decision::Question(..) | basit::Decision::Out(..)) => {
                        let stage = if matches!(decision, basit::Decision::Question(..)) {
                            "parse_question"
                        } else {
                            "parse_out"
                        };
                        let verb = decision.ir().action.clone().unwrap_or_default();
                        (stage, format!("{verb}|{}", decision.reason()))
                    }
                },
            };
        *counts.entry(stage).or_default() += 1;
        writeln!(out, "{stage}\t{want}\t{top1}\t{exec}\t{text}")?;
    }

    writeln!(out)?;
    let total: usize = counts.values().sum();
    let summary = counts
        .iter()
        .map(|(stage, count)| format!("{stage} {count}"))
        .collect::<Vec<_>>()
        .join("\t");
    writeln!(out, "rows {rows}\t{summary}")?;
    eprintln!(
        "rows {rows} (counted {total})\tfolder {}\t{summary}",
        if folder.as_os_str().is_empty() {
            "(empty)".to_owned()
        } else {
            folder.display().to_string()
        }
    );
    Ok(())
}

/// The rows a plan was made of, and whether the gate stops for a confirmation: the two facts that
/// say whether a plan on a sentence that must be asked about can run on one tick.
fn planned(plan: &atheer_smart_assist::plan::Plan) -> String {
    let kinds = plan
        .items
        .iter()
        .map(|item| item.action.kind.as_str())
        .collect::<Vec<_>>()
        .join("+");
    let tier = plan
        .items
        .iter()
        .map(|item| {
            if item.action.kind.always_confirms() {
                "always"
            } else if item.action.kind.destructive() {
                "threshold"
            } else {
                "none"
            }
        })
        .collect::<Vec<_>>()
        .join("+");
    // The path each row would touch: what a plan made of a sentence that asked for nothing would
    // create, in the folder on screen.
    let paths = plan
        .items
        .iter()
        .map(|item| item.action.path.display().to_string())
        .collect::<Vec<_>>()
        .join("+");
    format!(
        "{kinds}|confirm={}|tier={tier}|{paths}",
        if plan.confirmation().is_some() {
            "yes"
        } else {
            "no"
        }
    )
}

/// Which gate the app's reader would stop at for one step the grammar read.
fn plan_of(ir: basit::Ir) -> (&'static str, String) {
    let exec = format!(
        "{}/{}",
        ir.exec_kind.as_deref().unwrap_or("-"),
        ir.exec_id.as_deref().unwrap_or("-")
    );
    if ir.exec_kind.as_deref() != Some("plan") {
        return ("exec_not_plan", exec);
    }
    match ir.exec_id.as_deref() {
        Some(id) if BUILT.contains(&id) => ("readable", exec),
        _ => ("plan_unbuilt", exec),
    }
}
