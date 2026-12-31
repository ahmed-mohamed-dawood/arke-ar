// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

// A measurement test prints its table where a person runs it, and the workspace denies that
// everywhere else: the numbers are the point of the run, not a side effect.
#![allow(clippy::print_stdout)]

//! The local layer, measured against a corpus of sentences as people type them.
//!
//! Every row is a sentence, what the local layer is expected to do with it, and whether a typo
//! was put in it. The rule the numbers are held to: an answer that is not the answer is worse
//! than no answer, so `wrong` must be zero. `missed` is the room to grow.

use atheer_smart_assist::host::Listed;
use atheer_smart_assist::local::{count_answer, is_question, list_answer, name_answer, where_answer};
use atheer_smart_assist::prompt::Tally;
use atheer_smart_assist::settings::Lang;

const CORPUS: &str = include_str!("atheer-corpus.tsv");

/// The folder the corpus is asked about: images of two sizes and dates, one video, one document,
/// one archive, and a folder.
fn folder() -> (Vec<Listed>, Tally) {
    let listed = |name: &str, ext: &str, size: u64, changed: &str| Listed {
        name: name.to_owned(),
        folder: false,
        size,
        changed: changed.to_owned(),
        ext: ext.to_owned(),
    };
    let today = "2026-12-27";
    let yesterday = "2026-12-26";
    let old = "2026-11-02";
    let entries = vec![
        listed("big1.jpg", "jpg", 4 * 1024 * 1024, today),
        listed("big2.jpg", "jpg", 3 * 1024 * 1024, yesterday),
        listed("small1.jpg", "jpg", 200 * 1024, old),
        listed("small2.jpg", "jpg", 300 * 1024, old),
        listed("mid.png", "png", 1024 * 1024, yesterday),
        listed("clip.mp4", "mp4", 12 * 1024 * 1024, today),
        listed("report.pdf", "pdf", 2 * 1024 * 1024, old),
        listed("backup.zip", "zip", 6 * 1024 * 1024, old),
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

/// Which part of the local layer answered a sentence.
#[derive(Debug, PartialEq, Eq)]
enum Did {
    /// The count layer.
    Count,
    /// The name layer.
    Name,
    /// The where layer.
    Where,
    /// The listing's own facts: biggest, oldest, what the folder holds.
    List,
    /// Nothing: the sentence goes to the model.
    Nothing,
}

fn run(sentence: &str) -> Did {
    let (entries, tally) = folder();
    if count_answer(sentence, &entries, &tally, Lang::Ar).is_some()
        || count_answer(sentence, &entries, &tally, Lang::En).is_some()
    {
        return Did::Count;
    }
    if name_answer(sentence, &entries, &tally, Lang::Ar).is_some()
        || name_answer(sentence, &entries, &tally, Lang::En).is_some()
    {
        return Did::Name;
    }
    if where_answer(sentence, &entries, &tally, Lang::Ar).is_some()
        || where_answer(sentence, &entries, &tally, Lang::En).is_some()
    {
        return Did::Where;
    }
    if list_answer(sentence, &entries, &tally, Lang::Ar).is_some()
        || list_answer(sentence, &entries, &tally, Lang::En).is_some()
    {
        return Did::List;
    }
    Did::Nothing
}

/// What the label says should have answered.
fn wanted(label: &str) -> Did {
    if label.starts_with("count:") {
        Did::Count
    } else if label.starts_with("name:") {
        Did::Name
    } else if label.starts_with("where:") {
        Did::Where
    } else if label.starts_with("list:") {
        Did::List
    } else {
        Did::Nothing
    }
}

#[test]
fn the_local_layer_answers_the_corpus_without_ever_answering_wrongly() {
    let (entries, tally) = folder();
    let mut answered = 0;
    let mut missed = 0;
    let mut wrong = Vec::new();
    let mut commands = 0;
    let mut command_problems = Vec::new();
    let mut total_questions = 0;
    let mut typos_answered = 0;
    let mut typos_total = 0;
    for line in CORPUS.lines().skip(1) {
        let mut parts = line.split('\t');
        let (Some(_section), Some(sentence), Some(label), Some(typo)) = (
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
        ) else {
            continue;
        };
        if label.starts_with("plan:") {
            // The adapter's path, not the count layer's: a command must reach it (not be read as
            // a question), and a shelf sentence must not become a plan.
            commands += 1;
            if is_question(sentence) {
                command_problems.push(format!("{sentence} (a command read as a question)"));
            }
            continue;
        }
        total_questions += 1;
        if typo == "typo" {
            typos_total += 1;
        }
        let did = run(sentence);
        let expected = wanted(label);
        if did == expected {
            if did != Did::Nothing {
                answered += 1;
                if typo == "typo" {
                    typos_answered += 1;
                }
            }
            continue;
        }
        match (&expected, &did) {
            (Did::Nothing, _) => {
                wrong.push(format!(
                    "{sentence} -> answered, but this one needs the model"
                ));
            }
            (_, Did::Nothing) => {
                missed += 1;
                println!("  MISSED: {sentence} ({label})");
            }
            _ => {
                // Answered, but by the wrong part: a name question counted, a count named.
                wrong.push(format!(
                    "{sentence} -> {did:?} answered, {expected:?} was the answer"
                ));
            }
        }
    }
    let _ = (entries, tally);
    println!(
        "corpus: {total_questions} questions, {answered} answered locally, {missed} missed, \
         {} wrong, {commands} commands ({typos_answered}/{typos_total} typos answered)",
        wrong.len()
    );
    for line in wrong.iter().take(20) {
        println!("  WRONG: {line}");
    }
    for line in command_problems.iter().take(10) {
        println!("  COMMAND: {line}");
    }
    assert!(
        wrong.is_empty(),
        "{} sentences were answered with something that is not the answer",
        wrong.len()
    );
}
