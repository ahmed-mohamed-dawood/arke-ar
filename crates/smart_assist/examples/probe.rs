// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Ask the local layer the sentences Ahmed sent, against a two-image folder, and print what each
//! one does. A probe, not a test: it prints the exact answer the panel would show.

use arke_smart_assist::host::Listed;
use arke_smart_assist::local::{count_answer, is_question, name_answer, where_answer};
use arke_smart_assist::prompt::Tally;
use arke_smart_assist::settings::Lang;

fn main() {
    let listed = |name: &str, ext: &str, size: u64| Listed {
        name: name.to_owned(),
        folder: false,
        size,
        changed: "2026-12-20".to_owned(),
        ext: ext.to_owned(),
    };
    let entries = vec![
        listed("feem_235d724b66559_IMG20260308165235.jpg", "jpg", 2_400_000),
        listed("feem_235d724b66559_IMG20260308165226.jpg", "jpg", 2_300_000),
    ];
    let mut tally = Tally {
        seen: true,
        ..Tally::default()
    };
    for entry in &entries {
        tally.add(false, &entry.ext);
    }
    let said = [
        "خليك كام صوره هنا",
        "كام صوره هنا",
        "في كام ملف هنا",
        "عايزك تسمعهم",
        "حطهم في الشفايف",
        "اسحب الصور من من مجلد التنزيلات",
        "قم بتسمية كل الصور بشكل تسلسلي",
        "اسم الصورة ايه",
        "فين الصور",
    ];
    for text in said {
        let answer = count_answer(text, &entries, &tally, Lang::Ar)
            .or_else(|| name_answer(text, &entries, &tally, Lang::Ar))
            .or_else(|| where_answer(text, &entries, &tally, Lang::Ar));
        println!(
            "{:<40} question={:<5} -> {}",
            text,
            is_question(text),
            answer.unwrap_or_else(|| "(none: goes on)".to_owned())
        );
    }
}
