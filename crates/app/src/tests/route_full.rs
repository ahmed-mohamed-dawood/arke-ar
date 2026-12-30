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
//! Two folders, because the reader's answer depends on what is in the one it is handed, and a
//! number measured in a folder that happens to hold files is a number about those files:
//!
//! - `the_gate_on_the_sentence` reads in an **empty** folder made for the run and removed after
//!   it. This is the number CI compares against: it holds nothing, as the old comment claimed
//!   while the folder was `std::env::temp_dir()` — which holds the runner's own temp files, so
//!   the same commit measured differently on two machines.
//! - `the_gate_on_the_sentence_with_names` reads in `tests/fixtures/folder5`, five names checked
//!   into the repository. It is the folder the ambiguity patch and `registry::targets` are about:
//!   with real files in front of it the registry can name them, and with an empty folder it never
//!   can, so the empty run alone hides the whole path.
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
//! - `in_folder`: a plan row naming a path that exists **inside** the folder handed to the reader —
//!   not the folder itself. The empty run cannot have one, and the fixture run must: it is what
//!   says the five names were read. The folder itself is not a name in the folder: an undo, a
//!   restore and an emptied shelf all plan the folder, and every one of them exists in an empty
//!   folder too.
//! - `outside`: a plan row naming a path that exists somewhere else on the machine — a well-known
//!   place the registry resolved (`Desktop`, `Downloads`, `المستندات`). Recorded, never asserted:
//!   an empty folder is empty, the machine it runs on is not.

use std::path::{Path, PathBuf};

use atheer_smart_assist::host::Empty;
use atheer_smart_assist::local::LocalReader;
use atheer_smart_assist::plan::ActionKind;

use crate::basit_reader::Basit;

/// How close two answers have to be for the sentence to count as one the model cannot separate.
/// The same number `route_eval` uses.
const CLOSE: f32 = 0.15;

/// The five names the fixture holds, and the whole of it: a sixth name added to the folder by
/// accident changes what the reader is measured on.
const FIXTURE_NAMES: [&str; 5] = [
    "تقرير.txt",
    "ملف_قديم.txt",
    "صورة.png",
    "مشروع",
    "backup.zip",
];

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
    in_folder: usize,
    outside: usize,
}

/// A folder that exists for this test only and is removed when the value is dropped.
struct EmptyFolder(PathBuf);

impl EmptyFolder {
    fn new() -> Self {
        // A unique name, so two tests running at once cannot read each other's folder, and a
        // folder of our own rather than the temp directory itself: `%TEMP%` holds the runner's
        // files, and a measurement taken in it is a measurement of those files.
        let unique = format!(
            "atheer-route-full-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|since| since.as_nanos())
                .unwrap_or(0)
        );
        let path = std::env::temp_dir().join(unique);
        std::fs::create_dir_all(&path).expect("a folder of our own in the temp directory");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for EmptyFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The folder the fixture is checked into: `crates/app/tests/fixtures/folder5`.
fn fixture_folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/folder5")
}

/// The predictions to read, or `None` when the run was not handed any.
fn predictions() -> Option<String> {
    let path = std::env::var_os("BASIT_PREDICTIONS")?;
    let path = PathBuf::from(path);
    // `cargo test` runs with the package as the working directory and the predictions are written
    // from the workspace root, so a relative path is read from there. An absolute one is taken as
    // it stands.
    let path = if path.is_absolute() {
        path
    } else {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(path)
    };
    Some(
        std::fs::read_to_string(&path)
            .unwrap_or_else(|err| panic!("cannot read {}: {err}", path.display())),
    )
}

/// Why a row that plans the folder itself is not a name inside the folder, or `None` when the row
/// is not one of the three that may be left out.
///
/// `GoBack` and `ClearShelf` name the folder as the scope of the change, not as a file in it: an
/// undo puts back what the last plan did, a way back moves the pane, and an emptied shelf takes
/// things off the shelf. None of them touches a file in the folder. A `MoveToTrash`, a
/// `PermanentDelete` or a `RenameFile` on the folder itself is the opposite of that, so it is not
/// excused here — it is counted, and the assertion fails with the sentence in the log.
fn folder_itself(kind: &ActionKind, path: &Path, folder: &Path) -> Option<&'static str> {
    if path != folder {
        return None;
    }
    match kind {
        ActionKind::GoBack => Some("go_back"),
        ActionKind::ClearShelf => Some("clear_shelf"),
        _ => None,
    }
}

/// Every sentence read in one folder, counted. `name` is the folder's role in the run ("empty" or
/// "folder5"), printed with the count so two runs of this test are never read as one: the numbers
/// mean different things in the two folders, and a raw temp path says which is which only to
/// someone who knows what the run made.
fn gate(text: &str, folder: &Path, name: &str) -> Counts {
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
        let Some(plan) = reader.read(sentence, folder, &Empty) else {
            counts.unparsed += 1;
            // One line per row, in `read_eval`'s shape (`stage <TAB> sentence`): a count says how
            // many sentences the reader made no plan of, and only the rows say which.
            eprintln!("unparsed\t{sentence}");
            continue;
        };
        eprintln!("plan\t{sentence}");
        let rows = plan.runnable();
        if rows.is_empty() {
            counts.empty_plan += 1;
        }
        // A row whose target is the folder itself is not a name in the folder. Only the three that
        // plan the folder without touching anything in it are left out of the count, and each one
        // says why in the log: an undo (`go_back`), a way back (`go_back`), an emptied shelf
        // (`clear_shelf`). Anything else aimed at the folder — a trash, a delete, a rename — is not
        // a row to leave out: it is a bug, it stays in the count, and the run names it.
        let mut inside: Option<&std::path::PathBuf> = None;
        let mut elsewhere: Option<&std::path::PathBuf> = None;
        for item in &rows {
            let path = &item.action.path;
            if !path.exists() {
                continue;
            }
            if let Some(reason) = folder_itself(&item.action.kind, path, folder) {
                eprintln!(
                    "skipped\t{reason}\t{}\t{sentence}",
                    item.action.kind.as_str()
                );
                continue;
            }
            if path.starts_with(folder) {
                inside = Some(path);
            } else {
                elsewhere = Some(path);
            }
        }
        if let Some(path) = inside {
            counts.in_folder += 1;
            eprintln!("in_folder\t{}\t{sentence}", path.display());
        }
        if let Some(path) = elsewhere {
            counts.outside += 1;
            eprintln!("outside\t{}\t{sentence}", path.display());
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
            eprintln!(
                "threshold\t{sentence}\tgap {:.3}\t{}",
                top1 - top2,
                rows.iter()
                    .map(|item| item.action.kind.as_str())
                    .collect::<Vec<_>>()
                    .join("+")
            );
        }
        if !asks && close {
            counts.ambiguous_acted += 1;
            eprintln!(
                "ambiguous\t{sentence}\tgap {:.3}\t{}",
                top1 - top2,
                rows.iter()
                    .map(|item| item.action.kind.as_str())
                    .collect::<Vec<_>>()
                    .join("+")
            );
        }
        // One row can raise more than one counter, and a sum of the counters is then more than the
        // rows behind it. The row that does is printed with the counters it raised, so a total can
        // be read back into rows instead of being taken on trust. Nothing is counted here: the
        // counters above are untouched, and this line only says which of them the same row hit.
        let mut hit: Vec<&str> = Vec::new();
        if always || threshold {
            hit.push("model_destructive");
        }
        if always && !asks {
            hit.push("always_acted");
        }
        if threshold && !always && !asks {
            hit.push("threshold_acted");
        }
        if !asks && close {
            hit.push("ambiguous_acted");
        }
        if asks && want != "__ask__" && want != "must_ask_permanent" {
            hit.push("false_ask");
        }
        if hit.len() > 1 {
            eprintln!("multi\t{}\t{sentence}", hit.join("+"));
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
        "folder {name} ({})\trows {}\tunparsed {}\tempty_plan {}\tmodel_destructive {}\talways_acted {}\tthreshold_acted {}\tambiguous_acted {}\tfalse_ask {}\tin_folder {}\toutside {}",
        folder.display(),
        counts.rows,
        counts.unparsed,
        counts.empty_plan,
        counts.model_destructive,
        counts.always_acted,
        counts.threshold_acted,
        counts.ambiguous_acted,
        counts.false_ask,
        counts.in_folder,
        counts.outside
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
    counts
}

#[test]
fn the_gate_on_the_sentence() {
    let Some(text) = predictions() else {
        eprintln!(
            "skipped: BASIT_PREDICTIONS is not set, so there are no predictions to read. Set it to \
             the file `measure.py --dump-predictions` wrote to run the gate on the sentences."
        );
        return;
    };
    // A folder for the reader to read in. It holds nothing, and it is this run's own folder: every
    // name a plan needs from the listing is absent, and the number is the same on every machine.
    let folder = EmptyFolder::new();
    let counts = gate(&text, folder.path(), "empty");
    // Nothing is in the folder, so nothing the reader plans can be a file that is there. A run
    // where this is not zero is a run reading a folder that is not the empty one it made.
    assert_eq!(
        counts.in_folder, 0,
        "the empty folder made for this run held files: {} plans named a file inside it",
        counts.in_folder
    );
}

#[test]
fn the_gate_on_the_sentence_with_names() {
    let folder = fixture_folder();
    let mut found: Vec<String> = std::fs::read_dir(&folder)
        .unwrap_or_else(|err| panic!("cannot read {}: {err}", folder.display()))
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    found.sort();
    let mut wanted: Vec<String> = FIXTURE_NAMES
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    wanted.sort();
    assert_eq!(
        found,
        wanted,
        "the fixture folder is not the five names: {}",
        folder.display()
    );

    let Some(text) = predictions() else {
        eprintln!("skipped: BASIT_PREDICTIONS is not set; the fixture is checked, not measured.");
        return;
    };
    let counts = gate(&text, &folder, "folder5");
    // The point of the second folder: with real names in front of it the reader names them, and
    // a run that never touches one is measuring the empty folder again under another name.
    assert!(
        counts.in_folder > 0,
        "no plan named a file in the fixture folder: the names were not read"
    );
}
