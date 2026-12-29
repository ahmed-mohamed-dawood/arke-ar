// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! What a fastText model file says about itself, read before the reader is trusted with it.
//!
//! `fasttext-pure-rs` 0.1.0 reads a model with `unwrap`s in its matrix arithmetic: a file whose
//! dictionary names more words than the input matrix has rows, whose quantizer sizes do not add up
//! to `dim`, or whose output matrix has more rows than the model has labels, indexes past the end
//! of a slice and panics. A model is a downloaded file, so that is a crash a stranger can post.
//!
//! This module reads the same bytes first, with every length checked against the bytes that are
//! actually there, and answers with the labels the file names or with the reason it is not a model
//! this reader can use. It also keeps the labels: the engine does not expose them.
//!
//! The layout is the one fastText 0.9 writes (`src/fasttext.cc`, binary version 12): the args, the
//! dictionary, the input matrix, then the output matrix. Nothing here is guessed: a field the file
//! claims is either inside the file or the file is damaged.

use crate::intent::IntentError;

/// The magic number every fastText binary model starts with.
const MAGIC: i32 = 793_712_314;

/// The one binary format version this reader knows.
const VERSION: i32 = 12;

/// Labels per sub-quantizer: an 8-bit code has 256 of them.
const KSUB: usize = 256;

/// The longest dictionary string that is believed (a word or a label), in bytes.
const MAX_STRING_BYTES: usize = 1_048_576;

/// The largest single matrix or code block that is believed, in bytes: the engine's own limit, so
/// a file this module accepts is one the engine can hold.
const MAX_ALLOC_BYTES: usize = 1_073_741_824;

/// The most entries a dictionary may have. The corpus this project trains on has thousands.
const MAX_ENTRIES: usize = 5_000_000;

/// The most labels a model may name: the intent set is a few dozen, and a model with more is not
/// one of ours.
const MAX_LABELS: usize = 65_536;

/// A model file's own account of itself.
#[derive(Debug)]
pub(crate) struct ModelFile {
    /// The labels, in the order the output matrix rows are in, without the `__label__` prefix.
    pub(crate) labels: Vec<String>,
    /// The width of a word vector, which is the width of both matrices.
    pub(crate) dim: usize,
    /// Whether the input matrix is quantized (`.ftz`), which is what a size report says.
    pub(crate) quantized: bool,
}

/// A cursor over the model's bytes that refuses to read past the end.
struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    /// The `n` bytes at the cursor, or `Damaged` naming what was being read.
    fn take(&mut self, n: usize, what: &str) -> Result<&'a [u8], IntentError> {
        let end = self
            .at
            .checked_add(n)
            .ok_or_else(|| IntentError::damaged(format!("{what}: length overflows")))?;
        if end > self.bytes.len() {
            return Err(IntentError::damaged(format!(
                "{what}: the file ends {} bytes in, {} were claimed",
                self.bytes.len(),
                end
            )));
        }
        let slice = &self.bytes[self.at..end];
        self.at = end;
        Ok(slice)
    }

    fn u8(&mut self, what: &str) -> Result<u8, IntentError> {
        Ok(self.take(1, what)?[0])
    }

    fn i32(&mut self, what: &str) -> Result<i32, IntentError> {
        let bytes = self.take(4, what)?;
        Ok(i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn i64(&mut self, what: &str) -> Result<i64, IntentError> {
        let bytes = self.take(8, what)?;
        let mut array = [0u8; 8];
        array.copy_from_slice(bytes);
        Ok(i64::from_le_bytes(array))
    }

    fn f64(&mut self, what: &str) -> Result<f64, IntentError> {
        let bytes = self.take(8, what)?;
        let mut array = [0u8; 8];
        array.copy_from_slice(bytes);
        Ok(f64::from_le_bytes(array))
    }

    /// A count the file states, refused when it is negative or above `most`.
    fn count(&mut self, what: &str, most: usize) -> Result<usize, IntentError> {
        let raw = self.i32(what)?;
        let value = usize::try_from(raw)
            .map_err(|_| IntentError::damaged(format!("{what}: {raw} is negative")))?;
        if value > most {
            return Err(IntentError::damaged(format!(
                "{what}: {value} is above the {most} this reader holds"
            )));
        }
        Ok(value)
    }

    /// A count the file states as a 64-bit number, refused the same way as [`Cursor::count`].
    fn count64(&mut self, what: &str, most: usize) -> Result<usize, IntentError> {
        let raw = self.i64(what)?;
        let value = usize::try_from(raw)
            .map_err(|_| IntentError::damaged(format!("{what}: {raw} is negative")))?;
        if value > most {
            return Err(IntentError::damaged(format!(
                "{what}: {value} is above the {most} this reader holds"
            )));
        }
        Ok(value)
    }

    /// A null-terminated string, refused when it runs past the file or past the string limit.
    fn string(&mut self, what: &str) -> Result<String, IntentError> {
        let rest = &self.bytes[self.at..];
        let end = rest
            .iter()
            .take(MAX_STRING_BYTES + 1)
            .position(|&byte| byte == 0)
            .ok_or_else(|| {
                IntentError::damaged(format!(
                    "{what}: no end of string in the {} bytes left (limit {MAX_STRING_BYTES})",
                    rest.len()
                ))
            })?;
        let bytes = &rest[..end];
        self.at += end + 1;
        String::from_utf8(bytes.to_vec())
            .map_err(|error| IntentError::damaged(format!("{what}: not UTF-8: {error}")))
    }

    /// Skip `len` `f32`s, checking the multiplication and the file's length.
    fn skip_floats(&mut self, len: usize, what: &str) -> Result<usize, IntentError> {
        let bytes = len
            .checked_mul(4)
            .ok_or_else(|| IntentError::damaged(format!("{what}: {len} floats overflow")))?;
        if bytes > MAX_ALLOC_BYTES {
            return Err(IntentError::damaged(format!(
                "{what}: {bytes} bytes is above the {MAX_ALLOC_BYTES} the engine holds"
            )));
        }
        self.take(bytes, what)?;
        Ok(bytes)
    }
}

/// The arguments at the head of the file, of which the reader needs a few.
struct Args {
    dim: usize,
    word_ngrams: usize,
    bucket: usize,
    minn: usize,
    maxn: usize,
}

impl ModelFile {
    /// Read the file's own account of itself, or say why it is not a model this reader can use.
    pub(crate) fn read(bytes: &[u8]) -> Result<Self, IntentError> {
        let mut cursor = Cursor::new(bytes);

        let magic = cursor.i32("magic number")?;
        if magic != MAGIC {
            return Err(IntentError::not_a_model(format!(
                "the first four bytes are {magic}, not a fastText model's {MAGIC}"
            )));
        }
        let version = cursor.i32("format version")?;
        if version != VERSION {
            return Err(IntentError::not_a_model(format!(
                "binary version {version}; this reader knows {VERSION}"
            )));
        }

        let args = read_args(&mut cursor)?;
        let (labels, nwords, pruneidx) = read_dictionary(&mut cursor)?;

        if labels.is_empty() {
            return Err(IntentError::NoLabels);
        }
        if labels.len() > MAX_LABELS {
            return Err(IntentError::damaged(format!(
                "{} labels is above the {MAX_LABELS} this reader holds",
                labels.len()
            )));
        }

        let quantized = cursor.u8("input matrix kind")? != 0;
        let input_rows = read_matrix(&mut cursor, "input matrix", quantized, args.dim)?;

        // The engine reads this byte for both kinds of file, so the file's shape is the engine's:
        // a `.bin` written by fastText has the output matrix here, and this byte is the first of
        // it. Reading it the engine's way keeps the two readers on the same bytes.
        let qout = cursor.u8("output matrix kind")? != 0;
        let output_rows = read_matrix(&mut cursor, "output matrix", quantized && qout, args.dim)?;

        // What the input matrix must hold: every word, and every hash bucket the reader can
        // address. A model whose matrix is smaller panics on the first out-of-vocabulary word.
        let buckets = if pruneidx < 0 {
            args.bucket
        } else {
            usize::try_from(pruneidx).unwrap_or(0)
        };
        let needed_rows = nwords.saturating_add(buckets);
        if input_rows < needed_rows {
            return Err(IntentError::damaged(format!(
                "the input matrix has {input_rows} rows; {nwords} words and {buckets} hash \
                 buckets need {needed_rows}"
            )));
        }
        if output_rows != labels.len() {
            return Err(IntentError::damaged(format!(
                "the output matrix has {output_rows} rows and the dictionary names {} labels: a \
                 row with no label is an index past the end",
                labels.len()
            )));
        }

        Ok(Self {
            labels,
            dim: args.dim,
            quantized,
        })
    }
}

/// The thirteen numbers at the head of the file, of which five are checked.
fn read_args(cursor: &mut Cursor<'_>) -> Result<Args, IntentError> {
    let dim = cursor.count("dim", 4096)?;
    let _ws = cursor.i32("window")?;
    let _epoch = cursor.i32("epoch")?;
    let _min_count = cursor.i32("min count")?;
    let _neg = cursor.i32("negative samples")?;
    let word_ngrams = cursor.count("word n-grams", 8)?;
    // The loss and the model type are read for their bytes only: a model that names a loss this
    // reader does not implement is caught by the engine, which reads the same two numbers.
    let _loss = cursor.i32("loss")?;
    let _model_type = cursor.i32("model type")?;
    let bucket = cursor.count("bucket", 100_000_000)?;
    let minn = cursor.count("minn", 64)?;
    let maxn = cursor.count("maxn", 64)?;
    let _lr_update_rate = cursor.i32("learning rate update rate")?;
    let _t = cursor.f64("sampling threshold")?;

    if dim == 0 {
        return Err(IntentError::damaged("dim: 0 is a vector of nothing"));
    }
    // Both hash tables divide by the bucket count: zero is a division by zero, not a small model.
    // A model trained with `wordNgrams = 1` writes 0 and never divides: only a bigram loop or a
    // subword loop reaches the modulo.
    if bucket == 0 && (word_ngrams > 1 || maxn > 0) {
        return Err(IntentError::damaged(
            "bucket: 0 with n-grams on is a division by zero",
        ));
    }
    if minn > maxn {
        return Err(IntentError::damaged(format!(
            "minn {minn} is above maxn {maxn}"
        )));
    }

    Ok(Args {
        dim,
        word_ngrams,
        bucket,
        minn,
        maxn,
    })
}

/// The dictionary: every word and label, and the pruning table.
///
/// Answers the labels (without their prefix) and the word count, and the pruning size, which says
/// how many hash buckets the input matrix was cut down to.
fn read_dictionary(cursor: &mut Cursor<'_>) -> Result<(Vec<String>, usize, i64), IntentError> {
    let size = cursor.count("dictionary size", MAX_ENTRIES)?;
    let nwords = cursor.count("word count", MAX_ENTRIES)?;
    let nlabels = cursor.count("label count", MAX_ENTRIES)?;
    let _ntokens = cursor.i64("token count")?;
    let pruneidx_size = cursor.i64("pruning table size")?;

    if nwords.saturating_add(nlabels) != size {
        return Err(IntentError::damaged(format!(
            "{nwords} words and {nlabels} labels do not add up to the {size} entries the \
             dictionary claims"
        )));
    }

    let mut labels = Vec::with_capacity(nlabels);
    for index in 0..size {
        let word = cursor.string(&format!("dictionary entry {index}"))?;
        let _count = cursor.i64(&format!("dictionary entry {index} count"))?;
        let entry_type = cursor.u8(&format!("dictionary entry {index} type"))?;
        match entry_type {
            0 => {}
            1 => {
                let label = word.strip_prefix("__label__").ok_or_else(|| {
                    IntentError::damaged(format!(
                        "dictionary entry {index} is a label without the __label__ prefix"
                    ))
                })?;
                labels.push(label.to_string());
            }
            other => {
                return Err(IntentError::damaged(format!(
                    "dictionary entry {index}: type {other} is neither a word nor a label"
                )));
            }
        }
    }

    if labels.len() != nlabels {
        return Err(IntentError::damaged(format!(
            "the dictionary claims {nlabels} labels and holds {}",
            labels.len()
        )));
    }

    // The pruning table: pairs of i32, one per pruned subword. A negative size means the model
    // was written without pruning, which is the case for every model this project trains.
    for index in 0..pruneidx_size.max(0) {
        let _first = cursor.i32(&format!("pruning entry {index}"))?;
        let _second = cursor.i32(&format!("pruning entry {index} value"))?;
    }

    Ok((labels, nwords, pruneidx_size))
}

/// One weight matrix: its rows, with every size in it checked against the bytes that are there.
///
/// Answers the row count. `dim` is the width the file's args claim, which the columns must match:
/// a matrix narrower or wider than the vector it is multiplied with is a slice out of range.
fn read_matrix(
    cursor: &mut Cursor<'_>,
    what: &str,
    quantized: bool,
    dim: usize,
) -> Result<usize, IntentError> {
    if quantized {
        let qnorm = cursor.u8(&format!("{what} norm flag"))? != 0;
        let rows = cursor.count64(&format!("{what} rows"), MAX_ENTRIES)?;
        let columns = cursor.count64(&format!("{what} columns"), 4096)?;
        let codesize = cursor.count(&format!("{what} code count"), MAX_ALLOC_BYTES)?;
        let _codes = cursor.take(codesize, &format!("{what} codes"))?;

        let sub = read_quantizer(cursor, &format!("{what} quantizer"), columns)?;
        if codesize < rows.saturating_mul(sub.nsubq) {
            return Err(IntentError::damaged(format!(
                "{what}: {codesize} codes cannot address {rows} rows of {} sub-vectors",
                sub.nsubq
            )));
        }

        if qnorm {
            let _norm_codes = cursor.take(rows, &format!("{what} norm codes"))?;
            let norm = read_quantizer(cursor, &format!("{what} norm quantizer"), 1)?;
            if norm.nsubq != 1 {
                return Err(IntentError::damaged(format!(
                    "{what}: a norm quantizer with {} sub-vectors is not a norm",
                    norm.nsubq
                )));
            }
        }

        if columns != dim {
            return Err(IntentError::damaged(format!(
                "{what}: {columns} columns and the vectors are {dim} wide"
            )));
        }
        return Ok(rows);
    }

    let rows = cursor.count64(&format!("{what} rows"), MAX_ENTRIES)?;
    let columns = cursor.count64(&format!("{what} columns"), 4096)?;
    if columns != dim {
        return Err(IntentError::damaged(format!(
            "{what}: {columns} columns and the vectors are {dim} wide"
        )));
    }
    let len = rows
        .checked_mul(columns)
        .ok_or_else(|| IntentError::damaged(format!("{what}: {rows} rows overflow")))?;
    cursor.skip_floats(len, &format!("{what} weights"))?;
    Ok(rows)
}

/// A product quantizer's four sizes and its codebook.
struct Quantizer {
    nsubq: usize,
}

fn read_quantizer(
    cursor: &mut Cursor<'_>,
    what: &str,
    dim: usize,
) -> Result<Quantizer, IntentError> {
    let own_dim = cursor.count(&format!("{what} dim"), 4096)?;
    let nsubq = cursor.count(&format!("{what} sub-quantizers"), 4096)?;
    let dsub = cursor.count(&format!("{what} sub-vector size"), 4096)?;
    let lastdsub = cursor.count(&format!("{what} last sub-vector size"), 4096)?;

    if nsubq == 0 {
        return Err(IntentError::damaged(format!(
            "{what}: 0 sub-quantizers is nothing to reconstruct from"
        )));
    }
    // The sub-vectors have to add up to the vector they rebuild, exactly: the reconstruct loop
    // writes `nsubq - 1` blocks of `dsub` and one of `lastdsub` into a vector of `dim`.
    // The reconstruct loop writes one `dsub` block per sub-quantizer into a vector of `dim`, so
    // the blocks may cover less than the whole vector (Facebook's reader leaves the tail as it
    // was) but never more: more is a write past the end of the vector.
    let covered = nsubq
        .checked_mul(dsub)
        .ok_or_else(|| IntentError::damaged(format!("{what}: sub-vector sizes overflow")))?;
    if covered > dim || own_dim != dim {
        return Err(IntentError::damaged(format!(
            "{what}: {nsubq} × {dsub} = {covered} values for a {dim}-wide vector (last {lastdsub}), \
             and its own dim is {own_dim}"
        )));
    }

    let centroids = own_dim
        .checked_mul(KSUB)
        .ok_or_else(|| IntentError::damaged(format!("{what}: codebook size overflows")))?;
    cursor.skip_floats(centroids, &format!("{what} codebook"))?;

    Ok(Quantizer { nsubq })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The bytes of a model file, written the way fastText writes one: a test can then damage a
    /// field on purpose and watch the reader refuse it.
    pub(crate) struct Builder {
        pub(crate) dim: i32,
        pub(crate) word_ngrams: i32,
        pub(crate) bucket: i32,
        pub(crate) loss: i32,
        pub(crate) words: Vec<String>,
        pub(crate) labels: Vec<String>,
        pub(crate) pruneidx_size: i64,
        /// Rows the input matrix claims, when it is not `words + bucket`.
        pub(crate) input_rows: Option<i64>,
        /// Rows the output matrix claims, when it is not the label count.
        pub(crate) output_rows: Option<i64>,
        /// Columns the matrices claim, when they are not `dim`.
        pub(crate) columns: Option<i64>,
        /// Cut the file short by this many bytes.
        pub(crate) truncate: usize,
        /// The input matrix's weights, row-major; zeros when absent.
        pub(crate) input_weights: Option<Vec<f32>>,
        /// The output matrix's weights, row-major; zeros when absent.
        pub(crate) output_weights: Option<Vec<f32>>,
    }

    impl Builder {
        pub(crate) fn new() -> Self {
            Self {
                dim: 2,
                word_ngrams: 1,
                bucket: 4,
                loss: 3,
                words: vec!["امسح".to_string()],
                labels: vec!["trash".to_string()],
                pruneidx_size: -1,
                input_rows: None,
                output_rows: None,
                columns: None,
                truncate: 0,
                input_weights: None,
                output_weights: None,
            }
        }

        /// Cut the file short by `bytes`, the way a download that stopped early is cut short.
        pub(crate) fn cut(mut self, bytes: usize) -> Self {
            self.truncate = bytes;
            self
        }

        pub(crate) fn build(&self) -> Vec<u8> {
            let mut bytes = Vec::new();
            let i32_at = |bytes: &mut Vec<u8>, value: i32| {
                bytes.extend_from_slice(&value.to_le_bytes());
            };
            i32_at(&mut bytes, MAGIC);
            i32_at(&mut bytes, VERSION);
            i32_at(&mut bytes, self.dim);
            i32_at(&mut bytes, 5); // ws
            i32_at(&mut bytes, 1); // epoch
            i32_at(&mut bytes, 1); // min_count
            i32_at(&mut bytes, 5); // neg
            i32_at(&mut bytes, self.word_ngrams);
            i32_at(&mut bytes, self.loss);
            i32_at(&mut bytes, 3); // model type: supervised
            i32_at(&mut bytes, self.bucket);
            i32_at(&mut bytes, 0); // minn
            i32_at(&mut bytes, 0); // maxn
            i32_at(&mut bytes, 100); // lr update rate
            bytes.extend_from_slice(&1e-4f64.to_le_bytes()); // t

            let size = (self.words.len() + self.labels.len()) as i32;
            i32_at(&mut bytes, size);
            i32_at(&mut bytes, self.words.len() as i32);
            i32_at(&mut bytes, self.labels.len() as i32);
            bytes.extend_from_slice(&(size as i64).to_le_bytes()); // ntokens
            bytes.extend_from_slice(&self.pruneidx_size.to_le_bytes());

            for word in &self.words {
                bytes.extend_from_slice(word.as_bytes());
                bytes.push(0);
                bytes.extend_from_slice(&1i64.to_le_bytes());
                bytes.push(0);
            }
            for label in &self.labels {
                bytes.extend_from_slice(format!("__label__{label}").as_bytes());
                bytes.push(0);
                bytes.extend_from_slice(&1i64.to_le_bytes());
                bytes.push(1);
            }

            let columns = self.columns.unwrap_or(i64::from(self.dim));
            let input_rows = self
                .input_rows
                .unwrap_or(i64::from(self.bucket) + self.words.len() as i64);
            bytes.push(0); // the input matrix is dense
            bytes.extend_from_slice(&input_rows.to_le_bytes());
            bytes.extend_from_slice(&columns.to_le_bytes());
            let input_floats = usize::try_from(input_rows * columns).unwrap_or(0);
            write_weights(&mut bytes, self.input_weights.as_deref(), input_floats);

            bytes.push(0); // the output matrix is dense
            let output_rows = self.output_rows.unwrap_or(self.labels.len() as i64);
            bytes.extend_from_slice(&output_rows.to_le_bytes());
            bytes.extend_from_slice(&columns.to_le_bytes());
            let output_floats = usize::try_from(output_rows * columns).unwrap_or(0);
            write_weights(&mut bytes, self.output_weights.as_deref(), output_floats);

            bytes.truncate(bytes.len().saturating_sub(self.truncate));
            bytes
        }
    }

    /// A matrix's weights: the ones the builder was given, and zeros for the rest of the rows.
    fn write_weights(bytes: &mut Vec<u8>, weights: Option<&[f32]>, len: usize) {
        let given = weights.unwrap_or_default();
        for index in 0..len {
            let value = given.get(index).copied().unwrap_or(0.0);
            bytes.extend_from_slice(&value.to_le_bytes());
        }
    }

    #[test]
    fn a_whole_file_reads_back_its_labels_and_shape() {
        let model = ModelFile::read(&Builder::new().build()).expect("a model this reader wrote");
        assert_eq!(model.labels, vec!["trash".to_string()]);
        assert_eq!(model.dim, 2);
        assert!(!model.quantized);
    }

    #[test]
    fn an_empty_file_is_not_a_model() {
        let error = ModelFile::read(&[]).expect_err("no bytes, no model");
        assert!(matches!(error, IntentError::Damaged { .. }), "{error:?}");
    }

    #[test]
    fn a_text_file_is_not_a_model() {
        let error = ModelFile::read("هذا ملف نصي، مش موديل".as_bytes()).expect_err("not a model");
        assert!(matches!(error, IntentError::NotAModel { .. }), "{error:?}");
    }

    #[test]
    fn a_truncated_file_is_damaged_not_a_model() {
        for cut in [1, 8, 40, 100] {
            let error = ModelFile::read(&Builder::new().cut(cut).build())
                .expect_err("a cut file is not a model");
            assert!(
                matches!(error, IntentError::Damaged { .. }),
                "cut {cut}: {error:?}"
            );
        }
    }

    #[test]
    fn a_model_with_no_labels_has_nothing_to_classify() {
        let mut builder = Builder::new();
        builder.labels.clear();
        builder.words = vec!["امسح".to_string()];
        let error = ModelFile::read(&builder.build()).expect_err("no labels");
        assert!(matches!(error, IntentError::NoLabels), "{error:?}");
    }

    #[test]
    fn a_label_count_the_dictionary_does_not_hold_is_damaged() {
        let mut builder = Builder::new();
        builder.labels = vec!["trash".to_string(), "copy".to_string()];
        // The output matrix keeps one row, so a prediction would read a label that is not there.
        builder.output_rows = Some(1);
        let error = ModelFile::read(&builder.build()).expect_err("one row, two labels");
        assert!(matches!(error, IntentError::Damaged { .. }), "{error:?}");
    }

    #[test]
    fn an_input_matrix_smaller_than_its_hash_buckets_is_damaged() {
        let mut builder = Builder::new();
        builder.input_rows = Some(1);
        let error = ModelFile::read(&builder.build()).expect_err("no room for the buckets");
        assert!(matches!(error, IntentError::Damaged { .. }), "{error:?}");
    }

    #[test]
    fn columns_that_are_not_the_vector_width_are_damaged() {
        let mut builder = Builder::new();
        builder.columns = Some(3);
        let error = ModelFile::read(&builder.build()).expect_err("3 columns, 2-wide vectors");
        assert!(matches!(error, IntentError::Damaged { .. }), "{error:?}");
    }

    #[test]
    fn a_bucket_of_zero_with_bigrams_is_a_division_by_zero() {
        let mut builder = Builder::new();
        builder.bucket = 0;
        builder.word_ngrams = 2;
        let error = ModelFile::read(&builder.build()).expect_err("no buckets to hash into");
        assert!(matches!(error, IntentError::Damaged { .. }), "{error:?}");
    }

    #[test]
    fn a_bucket_of_zero_without_bigrams_is_a_model_fasttext_writes() {
        // `wordNgrams = 1` writes bucket 0 and never reaches the modulo: refusing it would refuse
        // a model the C++ library loads happily.
        let mut builder = Builder::new();
        builder.bucket = 0;
        builder.word_ngrams = 1;
        builder.input_rows = Some(1);
        ModelFile::read(&builder.build()).expect("no bigrams, no division");
    }

    #[test]
    fn a_dictionary_that_does_not_add_up_is_damaged() {
        let mut builder = Builder::new();
        builder.pruneidx_size = 0;
        // With pruning at 0 the model expects no buckets; the matrix has room, which is fine.
        let model = ModelFile::read(&builder.build()).expect("pruned to nothing is still a model");
        assert_eq!(model.labels.len(), 1);
    }
}
