// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The intent classifier: one sentence in, the labels the reader would give it out.
//!
//! [`IntentClassifier`] is a seam and nothing more. The app asks for a sentence's labels and the
//! probabilities behind them and does not know what answered; today the answer comes from the
//! rules in [`crate::local`] and [`crate::compound`], which need no model at all.
//!
//! A fastText model is the second reader ([`FastTextClassifier`]), and it is **not** what the app
//! uses: nothing in this crate or in `atheer-app` builds one, asks one, or loads one. It is here
//! so a model can be measured against the rules, sentence by sentence, before anything switches
//! over — and so that switching over is a line in the app, not a rewrite of the reader.
//!
//! Nothing here ships a model. A model is a trained artefact and not source: it arrives as a path
//! the caller chose or as bytes the caller read, and the app decides which one, if any, to load.
//! There is no default path, no bundled file and no download.

use std::fmt;
use std::path::Path;

mod fasttext;
mod model_file;

pub use fasttext::FastTextClassifier;

/// One label and the probability the model gave it.
#[derive(Clone, Debug, PartialEq)]
pub struct Ranked {
    /// The label as the dictionary names it, without fastText's `__label__` prefix.
    pub label: String,
    /// The model's probability for it: every label's probabilities add up to one.
    pub probability: f32,
}

/// What a reader answered about one sentence.
#[derive(Clone, Debug, PartialEq)]
pub struct Classification {
    /// The labels, best first: at most the `k` that was asked for, and never more than the model
    /// has.
    pub ranked: Vec<Ranked>,
    /// The probability mass the ranked labels are out of: the sum over every label. For a softmax
    /// model this is one, and the top label's probability is a share of it.
    pub prob_sum: f32,
}

impl Classification {
    /// The best label, when the sentence had one the model could use.
    pub fn top(&self) -> Option<&Ranked> {
        self.ranked.first()
    }
}

/// A reader that turns a sentence into labels and probabilities.
///
/// Implementations are asked from the UI thread and from tests, and they are expected to be cheap
/// to hold and safe to share: [`FastTextClassifier`] loads its model once and answers from memory.
pub trait IntentClassifier {
    /// How many labels the reader can answer with.
    fn label_count(&self) -> usize;

    /// The labels for `sentence`, best first, at most `k` of them.
    ///
    /// A sentence the reader can make nothing of is an error ([`IntentError::EmptySentence`]),
    /// not an empty answer: an empty answer would read as "no label fits", which is a different
    /// thing from "there was nothing to read".
    fn classify(&self, sentence: &str, k: usize) -> Result<Classification, IntentError>;
}

/// Why a sentence has no labels, or why a model could not be read.
#[derive(Debug)]
pub enum IntentError {
    /// The model file could not be read.
    Io(std::io::Error),

    /// The file is larger than any model this reader will hold in memory.
    TooLarge {
        /// The file's size.
        bytes: u64,
        /// The most this reader loads.
        limit: u64,
    },

    /// The bytes are not a fastText model this reader knows.
    NotAModel {
        /// What was wrong with it.
        what: String,
    },

    /// The bytes claim to be a fastText model, and a length in them runs past the end of the file
    /// or past a size this reader will hold: reading it would index past the end of a slice.
    Damaged {
        /// What was wrong with it.
        what: String,
    },

    /// The model names no labels, so there is nothing for it to classify into.
    NoLabels,

    /// The reader panicked on the model instead of returning an error. The model is not usable;
    /// the process is.
    EnginePanic,

    /// The sentence had no word the model could use: punctuation, whitespace, or nothing at all.
    EmptySentence,
}

impl fmt::Display for IntentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "the model file could not be read: {error}"),
            Self::TooLarge { bytes, limit } => write!(
                f,
                "the model file is {bytes} bytes; this reader loads at most {limit}"
            ),
            Self::NotAModel { what } => {
                write!(f, "not a fastText model this reader knows: {what}")
            }
            Self::Damaged { what } => write!(f, "the model file is damaged: {what}"),
            Self::NoLabels => f.write_str("the model names no labels"),
            Self::EnginePanic => f.write_str("the model reader panicked on this file"),
            Self::EmptySentence => f.write_str("the sentence has no word the model can use"),
        }
    }
}

impl std::error::Error for IntentError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::TooLarge { .. }
            | Self::NotAModel { .. }
            | Self::Damaged { .. }
            | Self::NoLabels
            | Self::EnginePanic
            | Self::EmptySentence => None,
        }
    }
}

impl From<std::io::Error> for IntentError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl IntentError {
    /// A length in the file that does not fit the bytes that are there.
    pub(crate) fn damaged(what: impl Into<String>) -> Self {
        Self::Damaged { what: what.into() }
    }

    /// Bytes that are not a fastText model at all.
    pub(crate) fn not_a_model(what: impl Into<String>) -> Self {
        Self::NotAModel { what: what.into() }
    }
}

/// The most a model file may be, in bytes: the engine's own per-matrix limit, and more than any
/// intent model this project trains (3.5 MB quantized).
const MAX_MODEL_BYTES: u64 = 1_073_741_824;

/// Read a model file from `path`, refusing one that is larger than this reader holds.
pub(crate) fn read_model_file(path: &Path) -> Result<Vec<u8>, IntentError> {
    let metadata = std::fs::metadata(path)?;
    if metadata.len() > MAX_MODEL_BYTES {
        return Err(IntentError::TooLarge {
            bytes: metadata.len(),
            limit: MAX_MODEL_BYTES,
        });
    }
    Ok(std::fs::read(path)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_file_is_an_error_not_a_panic() {
        let error = FastTextClassifier::from_path(Path::new("/لا/يوجد/موديل.ftz"))
            .expect_err("no such file");
        assert!(matches!(error, IntentError::Io(_)), "{error:?}");
    }

    #[test]
    fn a_directory_is_an_error_not_a_panic() {
        let error = FastTextClassifier::from_path(Path::new("/tmp")).expect_err("a directory");
        assert!(matches!(error, IntentError::Io(_)), "{error:?}");
    }
}
