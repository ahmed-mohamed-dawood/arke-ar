// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! A scan of a real folder: three files, two of them the same, one that differs.
//!
//! The unit tests in `duplicates` run on a fake file system, which says the logic is right but not
//! that a scan of a folder finds anything. This one writes real files to a folder of its own and
//! asks the finder about them, so a run says what a person would see.

use std::sync::atomic::AtomicBool;

use atheer_core::duplicates::{Progress, scan};
use atheer_core::fs::RealFs;

#[test]
fn two_of_three_files_are_the_same() {
    let root = std::env::temp_dir().join(format!("atheer-duplicates-real-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("the test folder is made");

    let same: &[u8] = b"the same words, in both of them\n";
    std::fs::write(root.join("one.txt"), same).expect("one.txt is written");
    std::fs::write(root.join("two.txt"), same).expect("two.txt is written");
    std::fs::write(
        root.join("other.txt"),
        b"a different file, and a longer one\n",
    )
    .expect("other.txt is written");

    let found = scan(
        &RealFs,
        &[root.clone()],
        &AtomicBool::new(false),
        &Progress::default(),
    );

    // Said out loud so a run shows it: the workflow turns these lines into notices, which come back
    // without the job log.
    println!(
        "duplicates: {} group(s), {} file(s) in them, {} byte(s) wasted, {} file(s) walked",
        found.len(),
        found.files_in_groups(),
        found.wasted(),
        found.files
    );
    for group in &found.groups {
        let mut names: Vec<String> = group
            .files
            .iter()
            .map(|file| {
                file.path
                    .file_name()
                    .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
            })
            .collect();
        names.sort();
        println!(
            "duplicates: {} byte(s) each, same content: {}",
            group.size,
            names.join(", ")
        );
    }

    assert_eq!(found.len(), 1, "one group of copies");
    assert_eq!(found.files_in_groups(), 2, "two files in that group");
    assert_eq!(
        found.wasted(),
        same.len() as u64,
        "one copy's bytes are what keeping one file gets back"
    );
    let mut names: Vec<String> = found.groups[0]
        .files
        .iter()
        .map(|file| {
            file.path
                .file_name()
                .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
        })
        .collect();
    names.sort();
    assert_eq!(names, vec!["one.txt".to_owned(), "two.txt".to_owned()]);
    assert!(!found.partial, "nothing was unreadable");
    assert!(!found.stopped, "the scan ran to the end");

    let _ = std::fs::remove_dir_all(&root);
}
