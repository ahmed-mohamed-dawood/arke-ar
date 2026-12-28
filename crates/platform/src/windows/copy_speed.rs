// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! A copy of a real folder, timed, for measuring this engine on a real machine (#2750).
//!
//! Ignored by default: it needs a folder to copy, somewhere to copy it to, and it writes gigabytes.
//! On Windows, in a shell:
//!
//! ```text
//! set MOVA_BENCH_SRC=D:\bench\source
//! set MOVA_BENCH_DST=D:\bench\target
//! set MOVA_BENCH_OUT=D:\bench\copy-speed.txt
//! cargo test -p atheer-platform --release copy_speed -- --ignored --nocapture
//! ```
//!
//! It prints what it measured, and writes the same line to `MOVA_BENCH_OUT` when that is set.
//! `tools/bench/copy-speed.ps1` does this, and the same copy with `robocopy`, and the drive's own
//! speed, so the three numbers can be read side by side.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use crate::types::{FileOp, OpProgress, SettledOp};

/// The bytes and the number of files under `root`, read from the disk (no links followed).
fn measure(root: &Path) -> (u64, u64) {
    let mut bytes = 0;
    let mut files = 0;
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                folders.push(entry.path());
            } else if kind.is_file() {
                files += 1;
                bytes += entry.metadata().map_or(0, |meta| meta.len());
            }
        }
    }
    (bytes, files)
}

/// A line of the report: what was copied, how long it took, and the two rates.
fn line(what: &str, bytes: u64, files: u64, seconds: f64) -> String {
    let mb = bytes as f64 / 1_000_000.0;
    let rate = if seconds > 0.0 { mb / seconds } else { 0.0 };
    let each = if seconds > 0.0 {
        files as f64 / seconds
    } else {
        0.0
    };
    format!(
        "{what}: {mb:.1} MB, {files} files in {seconds:.2} s = {rate:.1} MB/s, {each:.0} files/s"
    )
}

#[test]
#[ignore = "needs MOVA_BENCH_SRC and MOVA_BENCH_DST: it copies gigabytes"]
#[expect(
    clippy::print_stdout,
    reason = "a manual benchmark reports its numbers on the terminal"
)]
fn copy_speed() {
    let (Ok(source), Ok(target)) = (
        std::env::var("MOVA_BENCH_SRC"),
        std::env::var("MOVA_BENCH_DST"),
    ) else {
        println!("set MOVA_BENCH_SRC and MOVA_BENCH_DST to two folders on the drive to measure");
        return;
    };
    let (source, target) = (PathBuf::from(source), PathBuf::from(target));
    if !source.is_dir() {
        println!("{} is not a folder", source.display());
        return;
    }
    if target.exists() {
        // Nothing is deleted here: an empty folder is made, or the run stops.
        if std::fs::read_dir(&target).is_ok_and(|mut inside| inside.next().is_none()) {
            println!("{} is there and empty: copying into it", target.display());
        } else {
            println!("{} must not exist, or be empty", target.display());
            return;
        }
    }
    let Ok(items) = std::fs::read_dir(&source) else {
        println!("{} can't be listed", source.display());
        return;
    };
    let sources: Vec<PathBuf> = items.flatten().map(|entry| entry.path()).collect();
    if sources.is_empty() {
        println!("{} is empty: nothing to copy", source.display());
        return;
    }
    let (bytes, files) = measure(&source);
    let progress = Arc::new(OpProgress::default());
    // The engine as a copy of the folder's items into the target, settled by nobody: every item
    // under its own name, which is the fast path (`perform_settled`).
    let op = SettledOp::unchecked(FileOp::Copy {
        sources,
        dest: target.clone(),
    });
    let started = Instant::now();
    let (result, _undo) = crate::windows::fileops::perform_settled(&op, None, &progress);
    let seconds = started.elapsed().as_secs_f64();
    let report = format!(
        "{}\n  source: {}\n  target: {}\n  result: {result:?}",
        line("mova copy", bytes, files, seconds),
        source.display(),
        target.display()
    );
    println!("{report}");
    if let Ok(out) = std::env::var("MOVA_BENCH_OUT") {
        let _ = std::fs::write(out, format!("{report}\n"));
    }
}
