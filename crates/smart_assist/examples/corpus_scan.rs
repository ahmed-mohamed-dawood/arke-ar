// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Scan a TSV corpus through the local layer and print one verdict per line.
//!
//! Usage: cargo run -p arke-smart-assist --example corpus_scan -- <corpus.tsv>
//! Prints `verdict<TAB>sentence` where verdict is count, size, name, where or none.

use arke_smart_assist::host::Listed;
use arke_smart_assist::local::{
    count_answer, count_answer_in, folder_named, name_answer, name_answer_in, where_answer,
    where_answer_in,
};
use arke_smart_assist::prompt::Tally;
use arke_smart_assist::settings::Lang;

fn folder() -> (Vec<Listed>, Tally) {
    let listed = |name: &str, ext: &str, size: u64, changed: &str| Listed {
        name: name.to_owned(),
        folder: false,
        size,
        changed: changed.to_owned(),
        ext: ext.to_owned(),
    };
    let entries = vec![
        listed("big1.jpg", "jpg", 4 * 1024 * 1024, "2026-12-27"),
        listed("big2.jpg", "jpg", 3 * 1024 * 1024, "2026-12-26"),
        listed("small1.jpg", "jpg", 200 * 1024, "2026-11-02"),
        listed("small2.jpg", "jpg", 300 * 1024, "2026-11-02"),
        listed("mid.png", "png", 1024 * 1024, "2026-12-26"),
        listed("clip.mp4", "mp4", 12 * 1024 * 1024, "2026-12-27"),
        listed("report.pdf", "pdf", 2 * 1024 * 1024, "2026-11-02"),
        listed("backup.zip", "zip", 6 * 1024 * 1024, "2026-11-02"),
    ];
    let mut tally = Tally {
        seen: true,
        ..Tally::default()
    };
    for entry in &entries {
        tally.add(false, &entry.ext);
    }
    tally.add(true, "");
    (entries, tally)
}

/// A size answer says megabytes; a count answer says how many.
fn is_size(answer: &str) -> bool {
    ["ميجا", "كيلو", "جيجا", "بايت", "mb", "kb", "gb"]
        .iter()
        .any(|unit| answer.to_lowercase().contains(unit))
}

fn main() {
    let path = std::env::args().nth(1).expect("corpus path");
    let text = std::fs::read_to_string(&path).expect("read corpus");
    let (entries, tally) = folder();
    let mut out = String::new();
    for line in text.lines().skip(1) {
        let sentence = line.split('\t').next().unwrap_or("").trim();
        if sentence.is_empty() {
            continue;
        }
        let mut verdict = "none";
        // A folder the sentence names, when the host has exactly one with that name: the same
        // fixture stands in for it here, which is what the app would read off the disk.
        if folder_named(sentence).is_some() {
            for lang in [Lang::Ar, Lang::En] {
                if let Some(answer) = count_answer_in(sentence, &entries, &tally, lang, false) {
                    verdict = if is_size(&answer) { "size" } else { "count" };
                    break;
                }
                if name_answer_in(sentence, &entries, &tally, lang, false).is_some() {
                    verdict = "name";
                    break;
                }
                if where_answer_in(sentence, &entries, &tally, lang, false).is_some() {
                    verdict = "where";
                    break;
                }
            }
        }
        for lang in [Lang::Ar, Lang::En] {
            if let Some(answer) = count_answer(sentence, &entries, &tally, lang) {
                verdict = if is_size(&answer) { "size" } else { "count" };
                break;
            }
            if name_answer(sentence, &entries, &tally, lang).is_some() {
                verdict = "name";
                break;
            }
            if where_answer(sentence, &entries, &tally, lang).is_some() {
                verdict = "where";
                break;
            }
        }
        out.push_str(verdict);
        out.push('\t');
        out.push('\t');
        out.push_str(sentence);
        out.push('\n');
    }
    print!("{out}");
}
