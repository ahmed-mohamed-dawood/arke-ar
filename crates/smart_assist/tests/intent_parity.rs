// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The probability, not the label: one model read by two implementations.
//!
//! `tools/basit/parity.py` reads a model with the C++ library and with `target/debug/predict`,
//! and can write the C++ answers out (`--dump`). This test reads that dump and the same model,
//! and compares what the two readers say about every sentence: the top label, and the probability
//! behind it — the number that decides whether the Rust reader may stand in for Facebook's.
//!
//! It runs only when it is told where the model and the dump are, because a model is a trained
//! artefact and not source: there is none in the tree, on purpose.
//!
//! ```text
//! python3 tools/basit/parity.py --model work/models/intents_ar_en.ftz \
//!     --sentences work/held_out.txt --dump work/reference.json
//! BASIT_PARITY_MODEL=work/models/intents_ar_en.ftz \
//! BASIT_PARITY_REFERENCE=work/reference.json \
//!     cargo test -p atheer-smart-assist --test intent_parity
//! ```
//!
//! `BASIT_PARITY_TOLERANCE` sets how far a probability may be: the default is 1e-3, which is
//! what two float32 readers of the same weights should differ by. A reader that only agrees with
//! the reference to a hundredth is not a stand-in, whatever its top labels say, and this test is
//! where that shows up as red.
//!
//! Measured on 2026-12-29, a 34-label model trained from `tools/basit/corpus` (1168 sentences) on
//! the 80 held-out ones: labels 80/80, worst probability difference **5.3e-7** on the `.ftz` and
//! 6e-8 on the `.bin`. What is left at that size is the order a dot product adds its floats in
//! (Facebook's is vectorised, this one is not), not a different reading of the file.

use std::path::Path;

use atheer_smart_assist::intent::{FastTextClassifier, IntentClassifier};

/// One sentence's reference answer, as `parity.py --dump` writes it.
#[derive(serde::Deserialize)]
struct Reference {
    text: String,
    labels: Vec<String>,
    probs: Vec<f32>,
}

/// How far a probability may be from the reference's, unless the caller says otherwise.
const DEFAULT_TOLERANCE: f32 = 1e-3;

/// `cargo test` runs a test with the package's directory as the working directory, so a relative
/// path the caller typed at the workspace root has to be resolved there and not in
/// `crates/smart_assist`.
fn from_the_workspace_root(path: &str) -> std::path::PathBuf {
    let path = Path::new(path);
    if path.is_absolute() {
        return path.to_path_buf();
    }
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path)
}

#[test]
#[expect(
    clippy::print_stdout,
    reason = "the measured margin is the result of the test, and a pass has to report it"
)]
fn the_probability_matches_the_cpp_reader() {
    let (Ok(model), Ok(reference)) = (
        std::env::var("BASIT_PARITY_MODEL"),
        std::env::var("BASIT_PARITY_REFERENCE"),
    ) else {
        println!(
            "skipped: BASIT_PARITY_MODEL and BASIT_PARITY_REFERENCE name the model and the \
             reference answers; there is no model in the tree to compare"
        );
        return;
    };

    let tolerance = std::env::var("BASIT_PARITY_TOLERANCE")
        .ok()
        .and_then(|value| value.parse::<f32>().ok())
        .unwrap_or(DEFAULT_TOLERANCE);

    let classifier =
        FastTextClassifier::from_path(&from_the_workspace_root(&model)).expect("the model loads");
    let references: Vec<Reference> = serde_json::from_str(
        &std::fs::read_to_string(from_the_workspace_root(&reference)).expect("the dump reads"),
    )
            .expect("the dump is the JSON parity.py writes");
    assert!(!references.is_empty(), "the dump holds no sentences");

    let mut worst = 0.0_f32;
    let mut worst_text = String::new();
    let mut label_differences = Vec::new();

    for reference in &references {
        let answer = classifier
            .classify(&reference.text, reference.labels.len().max(1))
            .expect("a sentence the reference could read");

        let mine = answer.top().map(|top| top.label.as_str());
        let theirs = reference.labels.first().map(String::as_str);
        if mine != theirs {
            label_differences.push(format!(
                "{:?}: the reference says {theirs:?}, this reader says {mine:?}",
                reference.text
            ));
            continue;
        }

        for (position, (expected, got)) in reference.probs.iter().zip(&answer.ranked).enumerate() {
            let delta = (expected - got.probability).abs();
            if delta > worst {
                worst = delta;
                worst_text = format!(
                    "{:?} (label {position}: reference {expected}, this reader {})",
                    reference.text, got.probability
                );
            }
        }
    }

    println!(
        "{} sentences, worst probability difference {worst} (tolerance {tolerance}), \
         {label_differences:?}",
        references.len()
    );

    assert!(
        label_differences.is_empty(),
        "the readers name different labels: {label_differences:#?}"
    );
    assert!(
        worst <= tolerance,
        "the probabilities differ by {worst} at {worst_text}, more than the {tolerance} this \
         test allows: the reader is not standing in for the C++ one"
    );
}
