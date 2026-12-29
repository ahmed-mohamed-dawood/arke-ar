// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! `predict`: the app's own fastText reader, one sentence to a line.
//!
//! The other side of `tools/basit/parity.py`. That script reads a model with the C++ library and
//! with this binary, sentence by sentence, and compares the probabilities; a reader that agrees
//! with Facebook's implementation may stand in for it, and one that does not is a model whose
//! answers the app would be making up.
//!
//! ```text
//! printf 'امسح التقرير\n' | target/debug/predict work/models/intents_ar_en.ftz
//! [{"label":"trash","prob":0.9123,"prob_sum":1.0}]
//! ```
//!
//! Each line of standard input is one sentence; each line of standard output is that sentence's
//! top labels, best first, as a JSON array. A line with no word the model can use is `[]` — the
//! script reads that as "no answer", which is what it is. A model that cannot be read, or a
//! sentence the reader fails on, ends the run with a non-zero status and the reason on standard
//! error, so a comparison over a broken model is red instead of quietly empty.

use std::io::{BufRead, Write};
use std::path::Path;
use std::process::ExitCode;

use atheer_smart_assist::intent::{FastTextClassifier, IntentClassifier, IntentError};

/// How many labels a line answers with when the caller does not say.
const DEFAULT_K: usize = 3;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(reason) => {
            let mut stderr = std::io::stderr().lock();
            let _ = writeln!(stderr, "predict: {reason}");
            ExitCode::FAILURE
        }
    }
}

/// Read the model, then answer every sentence on standard input.
fn run() -> Result<(), String> {
    let mut arguments = std::env::args().skip(1);
    let path = arguments
        .next()
        .ok_or_else(|| "usage: predict <model.ftz|model.bin> [k]".to_string())?;
    let k = match arguments.next() {
        Some(value) => value
            .parse::<usize>()
            .map_err(|error| format!("k: {value} is not a count ({error})"))?,
        None => DEFAULT_K,
    };

    let classifier =
        FastTextClassifier::from_path(Path::new(&path)).map_err(|error| error.to_string())?;

    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let sentence = line.map_err(|error| error.to_string())?;
        let row = match classifier.classify(&sentence, k) {
            Ok(classification) => classification
                .ranked
                .iter()
                .map(|ranked| {
                    serde_json::json!({
                        "label": ranked.label,
                        "prob": ranked.probability,
                        "prob_sum": classification.prob_sum,
                    })
                })
                .collect::<Vec<_>>(),
            // Nothing to read is an answer: the script counts it as one the reader had no say in.
            Err(IntentError::EmptySentence) => Vec::new(),
            Err(error) => return Err(error.to_string()),
        };
        writeln!(stdout, "{}", serde_json::Value::Array(row))
            .map_err(|error| format!("writing an answer: {error}"))?;
    }
    Ok(())
}
