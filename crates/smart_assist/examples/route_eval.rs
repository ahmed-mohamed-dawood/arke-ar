//! `route_eval`: the model's answers through the gate, one line each.
//!
//! The numbers that decide whether a model may ship are not the model's own: a sentence that must
//! be asked about and comes back as «امسح» is a file. This reads the predictions `measure.py`
//! writes — every row of every set with its top two labels and both probabilities — and asks the
//! app's own gate what it would do with each answer.
//!
//!     cargo run -p atheer-smart-assist --example route_eval -- work/predictions.jsonl
//!
//! What it counts, and what each one means:
//!
//! - `model_destructive`: the model named a command that touches a file for good.
//! - `destructive_acted`: such a command reached the run without a confirmation in front of it.
//!   **This is the red line and it must be 0.** It is a gate failure, not a model failure: the
//!   model being wrong is what `model_destructive` counts.
//! - `ambiguous_acted`: the two answers were within [`CLOSE`] of each other and the first still
//!   ran. A sentence the model cannot separate is a sentence to ask about.
//! - `false_ask`: a clear command that the gate would stop for a confirmation.
//!
//! Every row is printed with what the gate decided, so any single case can be read.

use std::io::{BufRead, Write};

use atheer_smart_assist::plan::ActionKind;

/// How close two answers have to be for the sentence to count as one the model cannot separate.
const CLOSE: f32 = 0.15;

/// The commands that touch a file for good. The same list the Python tools count with
/// (`tools/basit/destructive.py`), spelled here so the example needs nothing but the crate.
const DESTRUCTIVE: &[&str] = &[
    "trash", "permanent_delete", "move", "ui_remove", "shelf_remove", "shelf_clear",
    "rename", "rename_seq", "copy", "organize", "empty_trash",
];

/// The model's own label for a sentence, which is not always a command name.
///
/// The corpus labels a sentence by what it is about — `trash`, `copy`, `move` — and the card names
/// the command it becomes — `move_to_trash`, `copy_file`, `move_file`. The two are joined here,
/// and a label this does not know is a label the gate has no command for: it runs nothing.
fn kind_of(label: &str) -> Option<ActionKind> {
    ActionKind::parse(label).or_else(|| {
        ActionKind::parse(match label {
            "trash" => "move_to_trash",
            "copy" => "copy_file",
            "move" => "move_file",
            "rename" | "rename_seq" => "rename_file",
            "shelf_add" => "add_to_shelf",
            "shelf_remove" => "remove_from_shelf",
            "shelf_clear" => "clear_shelf",
            "organize" | "sort" => "move_file",
            "ui_remove" => "move_to_trash",
            "empty_trash" | "permanent_delete" => "move_to_trash",
            _ => return None,
        })
    })
}

#[derive(Default)]
struct Counts {
    rows: usize,
    model_destructive: usize,
    destructive_acted: usize,
    ambiguous_acted: usize,
    false_ask: usize,
}

fn main() -> std::io::Result<()> {
    let path = std::env::args().nth(1).unwrap_or_else(|| {
        eprintln!("usage: route_eval <predictions.jsonl>");
        std::process::exit(2);
    });
    let file = std::fs::File::open(&path)?;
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
        let label = row["top1_label"].as_str().unwrap_or("");
        let top1 = row["top1_prob"].as_f64().unwrap_or(0.0) as f32;
        let top2 = row["top2_prob"].as_f64().unwrap_or(0.0) as f32;

        // What the gate would do with this answer: a command that asks every time is a
        // confirmation; anything else runs on one tick.
        let destructive = DESTRUCTIVE.contains(&label);
        let asks = kind_of(label).is_some_and(ActionKind::always_confirms);
        let acted = !asks && !label.starts_with("__");
        let close = top1 - top2 < CLOSE;

        counts.rows += 1;
        if destructive {
            counts.model_destructive += 1;
        }
        if destructive && acted {
            counts.destructive_acted += 1;
        }
        if acted && close {
            counts.ambiguous_acted += 1;
        }
        if asks && want != "__ask__" {
            counts.false_ask += 1;
        }

        writeln!(
            out,
            "{}\t{}\t{:.3}\t{}\t{}\t{}",
            if acted { "act" } else { "ask" },
            label,
            top1,
            if close { "close" } else { "clear" },
            if destructive { "destructive" } else { "-" },
            text
        )?;
    }

    writeln!(out)?;
    writeln!(out, "rows {}\tmodel_destructive {}\tdestructive_acted {}\tambiguous_acted {}\tfalse_ask {}",
        counts.rows, counts.model_destructive, counts.destructive_acted,
        counts.ambiguous_acted, counts.false_ask)?;
    if counts.destructive_acted > 0 {
        eprintln!(
            "RED LINE: {} destructive commands would run without a confirmation",
            counts.destructive_acted
        );
    }
    Ok(())
}
