// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! One year's numbers, and the JSON they are written as.
//!
//! The shape is fixed so the file cannot grow: four operation counters, three byte totals, two
//! estimated-time totals, a fixed array per month, weekday and hour, at most
//! [`crate::MAX_EXTENSIONS`] extension counters, and four Smart Assist counters. There is no list
//! anywhere that a busy year could make longer.
//!
//! The JSON is written and read here rather than through a serialisation crate: the shape is fixed,
//! the file is a few kilobytes, and a hand-written writer keeps the field order the same on every
//! run, which makes the files diffable and the tests exact.

use std::fmt::Write as _;

use crate::event::{AssistKind, OpKind};
use crate::{MAX_EXTENSIONS, OTHER_EXT};

/// What one year of use added up to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct YearStats {
    /// The year these numbers belong to.
    pub year: i32,
    /// How many operations of each kind finished, by [`OpKind::index`].
    pub ops: [u64; 4],
    /// How many bytes each kind moved, by [`OpKind::index`]. A deletion moves none.
    pub bytes: [u64; 3],
    /// Estimated milliseconds saved, `[search, operations]`. An estimate, never a measurement.
    pub saved_ms_est: [u64; 2],
    /// How many files were handled in each month.
    pub by_month: [u32; 12],
    /// How many files were handled on each weekday, Sunday first.
    pub by_weekday: [u32; 7],
    /// How many files were handled in each hour of the day.
    pub by_hour: [u32; 24],
    /// How many files per extension name, at most [`MAX_EXTENSIONS`] names.
    pub top_ext: Vec<(String, u32)>,
    /// Smart Assist's counters, by [`AssistKind::index`].
    pub ai: [u32; 4],
}

impl YearStats {
    /// A year with nothing in it yet.
    #[must_use]
    pub fn new(year: i32) -> Self {
        Self {
            year,
            ..Self::default()
        }
    }

    /// The slot an extension is counted into: its place in the list, or the last slot for anything
    /// past [`MAX_EXTENSIONS`].
    ///
    /// The caller works this out once for a batch of files, not once per file, so the hot path
    /// allocates nothing.
    pub fn extension_slot(&mut self, extension: &str) -> u8 {
        if let Some(ix) = self.top_ext.iter().position(|(name, _)| name == extension) {
            return u8::try_from(ix).unwrap_or(u8::MAX);
        }
        if self.top_ext.len() < MAX_EXTENSIONS {
            self.top_ext.push((extension.to_owned(), 0));
            return u8::try_from(self.top_ext.len() - 1).unwrap_or(u8::MAX);
        }
        self.other_slot()
    }

    /// The slot of [`OTHER_EXT`], made if it is not there yet.
    pub fn other_slot(&mut self) -> u8 {
        if let Some(ix) = self.top_ext.iter().position(|(name, _)| name == OTHER_EXT) {
            return u8::try_from(ix).unwrap_or(u8::MAX);
        }
        self.top_ext.push((OTHER_EXT.to_owned(), 0));
        u8::try_from(self.top_ext.len() - 1).unwrap_or(u8::MAX)
    }

    /// Adds one finished file operation.
    pub fn add_files(
        &mut self,
        kind: OpKind,
        files: u64,
        bytes: u64,
        extension: Option<u8>,
        month: u8,
        hour: u8,
        weekday: u8,
    ) {
        let ix = kind.index();
        self.ops[ix] = self.ops[ix].saturating_add(files);
        if ix < self.bytes.len() {
            self.bytes[ix] = self.bytes[ix].saturating_add(bytes);
        }
        let files = u32::try_from(files).unwrap_or(u32::MAX);
        if let Some(month) = self.by_month.get_mut(usize::from(month)) {
            *month = month.saturating_add(files);
        }
        if let Some(hour) = self.by_hour.get_mut(usize::from(hour)) {
            *hour = hour.saturating_add(files);
        }
        if let Some(day) = self.by_weekday.get_mut(usize::from(weekday)) {
            *day = day.saturating_add(files);
        }
        if let Some((_, count)) = extension
            .map(usize::from)
            .and_then(|ix| self.top_ext.get_mut(ix))
        {
            *count = count.saturating_add(files);
        }
    }

    /// Adds a finished search, and what it is estimated to have saved.
    pub fn add_search(&mut self, millis: u64) {
        self.saved_ms_est[0] = self.saved_ms_est[0].saturating_add(estimated_search_saving(millis));
    }

    /// Adds what one operation of `kind` over `bytes` is estimated to have saved.
    pub fn add_operation_saving(&mut self, kind: OpKind, bytes: u64) {
        self.saved_ms_est[1] =
            self.saved_ms_est[1].saturating_add(estimated_operation_saving(kind, bytes));
    }

    /// Adds one Smart Assist event.
    pub fn add_assist(&mut self, kind: AssistKind) {
        let ix = kind.index();
        self.ai[ix] = self.ai[ix].saturating_add(1);
    }

    /// Whether nothing at all has been counted: a year that need not be written.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.ops.iter().all(|n| *n == 0)
            && self.saved_ms_est.iter().all(|n| *n == 0)
            && self.ai.iter().all(|n| *n == 0)
            && self.top_ext.iter().all(|(_, n)| *n == 0)
    }

    /// The JSON this year is written as, without a trailing newline.
    #[must_use]
    pub fn to_json(&self) -> String {
        let mut out = String::with_capacity(1024);
        out.push_str("{\n");
        out.push_str("  \"v\": 1,\n");
        let _ = writeln!(out, "  \"year\": {},", self.year);

        out.push_str("  \"ops\": {");
        for (ix, kind) in OpKind::ALL.into_iter().enumerate() {
            if ix > 0 {
                out.push_str(", ");
            }
            let _ = write!(out, "\"{}\": {}", kind.key(), self.ops[ix]);
        }
        out.push_str("},\n");

        out.push_str("  \"bytes\": {");
        for (ix, kind) in [OpKind::Copy, OpKind::Move, OpKind::Trash]
            .into_iter()
            .enumerate()
        {
            if ix > 0 {
                out.push_str(", ");
            }
            let _ = write!(out, "\"{}\": {}", kind.key(), self.bytes[ix]);
        }
        out.push_str("},\n");

        let _ = writeln!(
            out,
            "  \"saved_ms_est\": {{ \"search\": {}, \"ops\": {} }},",
            self.saved_ms_est[0], self.saved_ms_est[1]
        );
        push_array(&mut out, "by_month", &self.by_month);
        push_array(&mut out, "by_weekday", &self.by_weekday);
        push_array(&mut out, "by_hour", &self.by_hour);

        out.push_str("  \"top_ext\": {");
        for (ix, (name, count)) in self.top_ext.iter().enumerate() {
            if ix > 0 {
                out.push_str(", ");
            }
            let _ = write!(out, "\"{}\": {count}", escape(name));
        }
        out.push_str("},\n");

        out.push_str("  \"ai\": {");
        for (ix, kind) in AssistKind::ALL.into_iter().enumerate() {
            if ix > 0 {
                out.push_str(", ");
            }
            let _ = write!(out, "\"{}\": {}", kind.key(), self.ai[ix]);
        }
        out.push_str("}\n");
        out.push('}');
        out
    }

    /// Reads back what [`Self::to_json`] wrote.
    ///
    /// A file written by an older or a newer build is read for the fields it has and left at zero
    /// for the ones it doesn't: a year's numbers are worth keeping even if a field is missing.
    ///
    /// # Errors
    ///
    /// Fails when the text is not the object this crate writes: no `{`, or no `year`.
    pub fn from_json(text: &str) -> Result<Self, ParseError> {
        let text = text.trim();
        if !text.starts_with('{') || !text.ends_with('}') {
            return Err(ParseError::NotAnObject);
        }
        let year = read_number(text, "year").ok_or(ParseError::NoYear)?;
        let mut stats = Self::new(i32::try_from(year).unwrap_or(0));
        for (ix, kind) in OpKind::ALL.into_iter().enumerate() {
            stats.ops[ix] = read_object_number(text, "ops", kind.key()).unwrap_or(0);
        }
        for (ix, kind) in [OpKind::Copy, OpKind::Move, OpKind::Trash]
            .into_iter()
            .enumerate()
        {
            stats.bytes[ix] = read_object_number(text, "bytes", kind.key()).unwrap_or(0);
        }
        stats.saved_ms_est[0] = read_object_number(text, "saved_ms_est", "search").unwrap_or(0);
        stats.saved_ms_est[1] = read_object_number(text, "saved_ms_est", "ops").unwrap_or(0);
        stats.by_month = read_array(text, "by_month").unwrap_or([0; 12]);
        stats.by_weekday = read_array(text, "by_weekday").unwrap_or([0; 7]);
        stats.by_hour = read_array(text, "by_hour").unwrap_or([0; 24]);
        stats.top_ext = read_extensions(text);
        for (ix, kind) in AssistKind::ALL.into_iter().enumerate() {
            stats.ai[ix] = u32::try_from(read_object_number(text, "ai", kind.key()).unwrap_or(0))
                .unwrap_or(u32::MAX);
        }
        Ok(stats)
    }
}

/// Why a year's file could not be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParseError {
    /// The text is not a JSON object.
    NotAnObject,
    /// It has no `year`.
    NoYear,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAnObject => f.write_str("not a recap file"),
            Self::NoYear => f.write_str("a recap file without a year"),
        }
    }
}

impl std::error::Error for ParseError {}

/// The milliseconds a search of `millis` in Atheer is estimated to have saved against File
/// Explorer: Explorer's global search is taken as four times slower, from a fixed baseline.
#[must_use]
pub const fn estimated_search_saving(millis: u64) -> u64 {
    millis.saturating_mul(3)
}

/// The milliseconds an operation is estimated to have saved: a second for every 64 MiB moved, from
/// the same fixed baseline. A deletion saves nothing.
#[must_use]
pub const fn estimated_operation_saving(kind: OpKind, bytes: u64) -> u64 {
    match kind {
        OpKind::Delete => 0,
        OpKind::Copy | OpKind::Move | OpKind::Trash => {
            (bytes / (64 * 1024 * 1024)).saturating_mul(1000)
        }
    }
}

fn push_array<const N: usize>(out: &mut String, name: &str, values: &[u32; N]) {
    let _ = write!(out, "  \"{name}\": [");
    for (ix, value) in values.iter().enumerate() {
        if ix > 0 {
            out.push_str(", ");
        }
        out.push_str(&value.to_string());
    }
    out.push_str("],\n");
}

fn escape(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        match c {
            '"' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// The number after `"name":` anywhere in the text.
fn read_number(text: &str, name: &str) -> Option<u64> {
    let at = text.find(&format!("\"{name}\""))?;
    number_after(&text[at + name.len() + 2..])
}

/// The number after `"name":` inside the object `outer`.
fn read_object_number(text: &str, outer: &str, name: &str) -> Option<u64> {
    let start = text.find(&format!("\"{outer}\""))?;
    let rest = &text[start..];
    let end = rest.find('}')?;
    read_number(&rest[..end], name)
}

fn number_after(text: &str) -> Option<u64> {
    let start = text.find(':')? + 1;
    let digits: String = text[start..]
        .trim_start()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

fn read_array<const N: usize>(text: &str, name: &str) -> Option<[u32; N]> {
    let at = text.find(&format!("\"{name}\""))?;
    let rest = &text[at..];
    let open = rest.find('[')?;
    let close = rest.find(']')?;
    let mut out = [0; N];
    for (ix, part) in rest[open + 1..close].split(',').enumerate() {
        if ix >= N {
            break;
        }
        out[ix] = part.trim().parse().unwrap_or(0);
    }
    Some(out)
}

fn read_extensions(text: &str) -> Vec<(String, u32)> {
    let Some(at) = text.find("\"top_ext\"") else {
        return Vec::new();
    };
    let rest = &text[at..];
    let (Some(open), Some(close)) = (rest.find('{'), rest.find('}')) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for pair in rest[open + 1..close].split(',') {
        let Some((name, count)) = pair.split_once(':') else {
            continue;
        };
        let name = name.trim().trim_matches('"');
        if name.is_empty() {
            continue;
        }
        let count: u32 = count.trim().parse().unwrap_or(0);
        out.push((name.to_owned(), count));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn busy_year() -> YearStats {
        let mut stats = YearStats::new(2026);
        stats.add_files(OpKind::Copy, 1842, 48_318_382_080, Some(0), 2, 9, 3);
        stats.add_files(OpKind::Move, 612, 9_663_676_416, None, 5, 14, 1);
        stats.add_files(OpKind::Trash, 95, 524_288_000, None, 11, 22, 6);
        stats.add_files(OpKind::Delete, 14, 0, None, 0, 8, 4);
        stats.add_search(420_000);
        stats.add_operation_saving(OpKind::Copy, 48_318_382_080);
        for kind in AssistKind::ALL {
            stats.add_assist(kind);
        }
        stats.extension_slot("mp4");
        stats.extension_slot("pdf");
        stats
    }

    #[test]
    fn a_year_survives_the_file() {
        let stats = busy_year();
        let back = YearStats::from_json(&stats.to_json()).unwrap();
        assert_eq!(back, stats);
    }

    #[test]
    fn the_numbers_are_the_ones_that_went_in() {
        let stats = busy_year();
        assert_eq!(stats.ops[OpKind::Copy.index()], 1842);
        assert_eq!(stats.bytes[OpKind::Move.index()], 9_663_676_416);
        assert_eq!(stats.by_month[2], 1842);
        assert_eq!(stats.by_weekday[3], 1842);
        assert_eq!(stats.by_hour[9], 1842);
        assert_eq!(stats.saved_ms_est[0], 1_260_000);
        assert_eq!(stats.ai[AssistKind::Chat.index()], 1);
    }

    #[test]
    fn an_extension_past_the_limit_is_counted_as_other() {
        let mut stats = YearStats::new(2026);
        for ix in 0..MAX_EXTENSIONS {
            stats.extension_slot(&format!("e{ix}"));
        }
        assert_eq!(stats.top_ext.len(), MAX_EXTENSIONS);
        let slot = stats.extension_slot("brand-new");
        assert_eq!(stats.top_ext[usize::from(slot)].0, OTHER_EXT);
        assert_eq!(stats.top_ext.len(), MAX_EXTENSIONS + 1);
    }

    #[test]
    fn a_year_stays_well_under_its_ceiling() {
        let mut stats = YearStats::new(2026);
        for ix in 0..MAX_EXTENSIONS {
            let slot = stats.extension_slot(&format!("extension{ix}"));
            stats.add_files(OpKind::Copy, u64::from(u32::MAX), 0, Some(slot), 11, 23, 6);
        }
        stats.add_files(OpKind::Delete, u64::MAX, 0, None, 11, 23, 6);
        let json = stats.to_json();
        assert!(
            json.len() < crate::MAX_YEAR_FILE_BYTES,
            "a full year is {} bytes",
            json.len()
        );
    }

    #[test]
    fn a_year_nothing_happened_in_is_empty() {
        assert!(YearStats::new(2026).is_empty());
        assert!(!busy_year().is_empty());
    }

    #[test]
    fn a_damaged_file_is_refused_rather_than_read_wrong() {
        assert_eq!(
            YearStats::from_json("not json"),
            Err(ParseError::NotAnObject)
        );
        assert_eq!(YearStats::from_json("{}"), Err(ParseError::NoYear));
    }

    #[test]
    fn a_file_missing_a_field_keeps_the_rest() {
        let text = "{\n  \"v\": 1,\n  \"year\": 2026,\n  \"ops\": {\"copy\": 7}\n}";
        let stats = YearStats::from_json(text).unwrap();
        assert_eq!(stats.ops[OpKind::Copy.index()], 7);
        assert_eq!(stats.ops[OpKind::Move.index()], 0);
        assert_eq!(stats.by_month, [0; 12]);
    }

    #[test]
    fn a_quoted_extension_name_cannot_break_the_file() {
        let mut stats = YearStats::new(2026);
        let slot = stats.extension_slot("we\"ird\\");
        stats.add_files(OpKind::Copy, 1, 0, Some(slot), 0, 0, 0);
        let back = YearStats::from_json(&stats.to_json()).unwrap();
        assert_eq!(back.top_ext[0].1, 1);
    }
}
