// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! A fastText intent model, read by `fasttext-pure-rs` and checked before it is trusted.
//!
//! The engine is a pure-Rust reader of Facebook's format, so the app does not carry a C++ library
//! to answer a sentence. It is also young, and it indexes its own matrices without asking the file
//! whether the index is inside them: [`ModelFile`] reads the file first and refuses one whose
//! lengths do not add up, and a panic that gets past that check is caught and reported as an
//! error rather than taking the process down with it.
//!
//! The probabilities are the model's own: fastText's softmax over every label, so the top label's
//! probability is a share of one, not a score out of the number of labels. `tools/basit/parity.py`
//! compares them with the C++ library's, label by label, and the test beside this module
//! (`tests/intent_parity.rs`) fails when they drift apart.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use fasttext_pure_rs::FastText;

use crate::intent::model_file::ModelFile;
use crate::intent::{Classification, IntentClassifier, IntentError, Ranked, read_model_file};

/// fastText's label prefix, which is part of the file and not part of the label.
const LABEL_PREFIX: &str = "__label__";

/// A fastText model loaded into memory, answering with its own labels and probabilities.
#[derive(Debug)]
pub struct FastTextClassifier {
    /// The engine, holding the matrices and the dictionary.
    engine: FastText,
    /// The labels, in the order the output matrix rows are in.
    labels: Vec<String>,
    /// The width of the model's word vectors.
    dim: usize,
    /// Whether the input matrix is quantized, which is what a `.ftz` is.
    quantized: bool,
}

impl FastTextClassifier {
    /// Read the model at `path`.
    ///
    /// The file is read whole and checked before the engine sees it: a model is a downloaded file,
    /// and a download that arrived in pieces is a sentence the app still has to survive.
    pub fn from_path(path: &Path) -> Result<Self, IntentError> {
        Self::from_bytes(read_model_file(path)?)
    }

    /// Read a model from bytes the caller already has, as a model carried inside a test would be.
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, IntentError> {
        let facts = ModelFile::read(&bytes)?;

        let loaded = caught(catch_unwind(AssertUnwindSafe(|| {
            FastText::load_from_reader(std::io::Cursor::new(bytes))
        })))?;

        Ok(Self {
            engine: loaded.map_err(engine_error)?,
            labels: facts.labels,
            dim: facts.dim,
            quantized: facts.quantized,
        })
    }

    /// The width of the model's word vectors.
    pub fn dim(&self) -> usize {
        self.dim
    }

    /// Whether the model's input matrix is quantized: a `.ftz`, rather than a `.bin`.
    pub fn is_quantized(&self) -> bool {
        self.quantized
    }

    /// The labels the model can answer with, in the order the output matrix rows are in.
    pub fn labels(&self) -> &[String] {
        &self.labels
    }
}

impl IntentClassifier for FastTextClassifier {
    fn label_count(&self) -> usize {
        self.labels.len()
    }

    /// The labels for `sentence`, best first, at most `k` of them.
    ///
    /// Every label is scored (the engine's softmax covers the whole output matrix anyway), so the
    /// `k` that come back are the top of a distribution that adds up to one, and [`Classification::prob_sum`]
    /// is that one: what the `k` probabilities are a share of.
    fn classify(&self, sentence: &str, k: usize) -> Result<Classification, IntentError> {
        let wanted = k.min(self.labels.len());
        if wanted == 0 {
            return Ok(Classification {
                ranked: Vec::new(),
                prob_sum: 0.0,
            });
        }

        let predicted = caught(catch_unwind(AssertUnwindSafe(|| {
            self.engine.predict(sentence, self.labels.len(), 0.0)
        })))?;

        let predictions = match predicted {
            Ok(predictions) => predictions,
            Err(fasttext_pure_rs::Error::EmptyInput) => return Err(IntentError::EmptySentence),
            Err(error) => return Err(engine_error(error)),
        };

        let mut ranked = Vec::with_capacity(wanted);
        let mut prob_sum = 0.0_f32;
        for prediction in predictions {
            prob_sum += prediction.probability;
            if ranked.len() < wanted {
                ranked.push(Ranked {
                    label: prediction
                        .label
                        .strip_prefix(LABEL_PREFIX)
                        .unwrap_or(&prediction.label)
                        .to_string(),
                    probability: prediction.probability,
                });
            }
        }

        Ok(Classification { ranked, prob_sum })
    }
}

/// What a caught panic is: the engine stopped instead of answering, and the file is not usable.
/// The payload is a panic message and not an error, which is why it is dropped.
#[expect(
    clippy::map_err_ignore,
    reason = "a panic payload is a message, not the error being reported"
)]
fn caught<T>(result: std::thread::Result<T>) -> Result<T, IntentError> {
    result.map_err(|_| IntentError::EnginePanic)
}

/// The engine's failure, said in this crate's terms.
fn engine_error(error: fasttext_pure_rs::Error) -> IntentError {
    match error {
        fasttext_pure_rs::Error::Io(error) => IntentError::Io(error),
        fasttext_pure_rs::Error::EmptyInput => IntentError::EmptySentence,
        fasttext_pure_rs::Error::UnsupportedVersion { actual, .. } => {
            IntentError::not_a_model(format!("binary version {actual}"))
        }
        fasttext_pure_rs::Error::InvalidModel(what) => {
            IntentError::damaged(format!("the reader refused it: {what}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::intent::model_file::tests::Builder;

    /// A model with two labels, whose weights make the answer arithmetic rather than a guess:
    /// the sentence's one word has the vector `[1, 0]`, and the output rows are `[2, 0]` and
    /// `[0, 1]`, so the logits are 2 and 0 and the softmax is `e²/(e²+1)` and `1/(e²+1)`.
    fn two_labels() -> Vec<u8> {
        let mut builder = Builder::new();
        builder.labels = vec!["trash".to_string(), "copy".to_string()];
        builder.words = vec!["امسح".to_string()];
        builder.dim = 2;
        builder.input_weights = Some(vec![1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        builder.output_weights = Some(vec![2.0, 0.0, 0.0, 1.0]);
        builder.build()
    }

    #[test]
    fn the_probability_is_the_models_own_softmax() {
        let classifier = FastTextClassifier::from_bytes(two_labels()).expect("a model");
        let answer = classifier.classify("امسح", 2).expect("an answer");

        assert_eq!(classifier.label_count(), 2);
        assert_eq!(
            classifier.labels(),
            ["trash".to_string(), "copy".to_string()]
        );
        assert_eq!(answer.top().map(|top| top.label.as_str()), Some("trash"));

        // fastText answers with `exp(log(p + 1e-5))`, not `p`: its `std_log` adds the 1e-5 so a
        // zero probability still has a logarithm. The C++ library does the same, which is why a
        // parity comparison can be tight; a test that expected `p` would be measuring the wrong
        // arithmetic and would be 1e-5 out on every sentence.
        let expected = 2.0_f32.exp() / (2.0_f32.exp() + 1.0) + 1e-5;
        let top = answer.top().expect("a top label");
        assert!(
            (top.probability - expected).abs() < 1e-6,
            "{} is not {expected}",
            top.probability
        );
        assert_eq!(answer.ranked.len(), 2);
    }

    #[test]
    fn k_cuts_the_list_and_not_the_distribution() {
        let classifier = FastTextClassifier::from_bytes(two_labels()).expect("a model");
        let answer = classifier.classify("امسح", 1).expect("an answer");

        assert_eq!(answer.ranked.len(), 1);
        // Two labels, each answered as `p + 1e-5`: the mass the top label is a share of is
        // 1 + 2e-5, and the `k` that came back did not change it.
        assert!(
            (answer.prob_sum - (1.0 + 2e-5)).abs() < 1e-6,
            "the probabilities add up to {}",
            answer.prob_sum
        );
    }

    #[test]
    fn a_sentence_with_no_word_is_an_error_not_an_empty_answer() {
        let classifier = FastTextClassifier::from_bytes(two_labels()).expect("a model");
        let error = classifier.classify("   ", 2).expect_err("no word in it");
        assert!(matches!(error, IntentError::EmptySentence), "{error:?}");
    }

    #[test]
    fn a_label_keeps_its_name_and_loses_the_prefix() {
        let classifier = FastTextClassifier::from_bytes(two_labels()).expect("a model");
        let answer = classifier.classify("امسح", 2).expect("an answer");
        assert!(
            answer
                .ranked
                .iter()
                .all(|ranked| !ranked.label.starts_with("__label__")),
            "{:?}",
            answer.ranked
        );
    }

    /// Facebook's `Dictionary::hash`: FNV-1a over the bytes, each sign-extended before the xor.
    fn hash(word: &str) -> u32 {
        let mut h: u32 = 2_166_136_261;
        for byte in word.as_bytes() {
            h ^= *byte as i8 as u32;
            h = h.wrapping_mul(16_777_619);
        }
        h
    }

    /// The two ids a bigram can land on, as `nwords + hash % bucket`: what Facebook's reader
    /// computes (the hashes kept in an `int32_t` and widened to `u64`, which sign-extends them)
    /// and what a reader that widened the `u32` directly computes.
    fn bigram_ids(first: &str, second: &str, nwords: i32, bucket: u32) -> (i32, i32) {
        // `as` from `i32` to `u64` is the sign extension Facebook's `uint64_t h = hashes[i]` does.
        let signed = (hash(first) as i32 as u64)
            .wrapping_mul(116_049_371)
            .wrapping_add(hash(second) as i32 as u64)
            % u64::from(bucket);
        let zeroed = u64::from(hash(first))
            .wrapping_mul(116_049_371)
            .wrapping_add(u64::from(hash(second)))
            % u64::from(bucket);
        (nwords + signed as i32, nwords + zeroed as i32)
    }

    /// A regression test for the reason this crate is vendored at all: a bigram whose first hash
    /// has its top bit set has to land on the id Facebook's reader gives it. If the widening in
    /// `add_word_ngrams` goes back to `u32 as u64`, the bigram lands on the other id, the word's
    /// weight is not added, and this answer becomes the flat one.
    #[test]
    fn a_bigram_with_a_negative_hash_lands_where_the_cpp_reader_puts_it() {
        // Not a power of two: the difference between the two widenings is a multiple of 2^32, so a
        // bucket that divides 2^32 would land both ids on the same row and prove nothing. Every
        // model this project trains uses 200000, which does not.
        const BUCKET: u32 = 1000;
        const NWORDS: i32 = 2;
        let candidates = [
            "امسح",
            "الملف",
            "انسخ",
            "الفولدر",
            "التقرير",
            "الصور",
            "ده",
            "شيل",
        ];
        let pair = candidates
            .iter()
            .flat_map(|first| candidates.iter().map(move |second| (*first, *second)))
            .find(|(first, second)| {
                let (signed, zeroed) = bigram_ids(first, second, NWORDS, BUCKET);
                first != second && signed != zeroed
            })
            .expect("some pair of these words hashes differently widened");

        let (signed, zeroed) = bigram_ids(pair.0, pair.1, NWORDS, BUCKET);
        assert_ne!(signed, zeroed);

        let mut builder = Builder::new();
        builder.labels = vec!["act".to_string(), "ask".to_string()];
        builder.words = vec![pair.0.to_string(), pair.1.to_string()];
        builder.dim = 2;
        builder.bucket = BUCKET as i32;
        builder.word_ngrams = 2;
        let rows = (NWORDS as usize) + BUCKET as usize;
        let mut input = vec![0.0_f32; rows * 2];
        // Only the row the C++ reader's id names carries a weight; the row the zero-extended id
        // names stays zero, so a reader that widens the wrong way answers flat.
        input[signed as usize * 2] = 4.0;
        builder.input_weights = Some(input);
        builder.output_weights = Some(vec![3.0, 0.0, 0.0, 3.0]);

        let classifier = FastTextClassifier::from_bytes(builder.build()).expect("a model");
        let sentence = format!("{} {}", pair.0, pair.1);
        let answer = classifier.classify(&sentence, 1).expect("an answer");

        // Two words and two bigrams (the pair, and the pair's second word with the end of the
        // sentence), so the row that carries 4 is averaged over four: the hidden value is 1, the
        // logit 3, and the answer `e^3/(e^3+1)` — plus fastText's 1e-5, as the reader answers it.
        let expected = 3.0_f32.exp() / (3.0_f32.exp() + 1.0) + 1e-5;
        let top = answer.top().expect("a top label");
        assert_eq!(top.label, "act");
        assert!(
            (top.probability - expected).abs() < 1e-5,
            "{} is not {expected}: the bigram should land on {signed}, and a reader that widens \
             the hash the other way would use {zeroed}",
            top.probability
        );
    }
}
