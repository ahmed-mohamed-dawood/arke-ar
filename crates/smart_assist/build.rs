// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Packs the knowledge base (`kb/**/*.tsv`) into one file the executable carries, the way the
//! parser's tables are packed: a new topic is a new file, and nothing in the code has to know its
//! name. A file added, removed or edited is a reason to build again.

use std::path::{Path, PathBuf};

fn main() {
    let root = PathBuf::from("kb");
    let mut files: Vec<PathBuf> = Vec::new();
    collect(&root, &mut files);
    files.sort();
    let mut packed = String::new();
    for file in &files {
        println!("cargo:rerun-if-changed={}", file.display());
        if let Ok(text) = std::fs::read_to_string(file) {
            for line in text.lines() {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                packed.push_str(line);
                packed.push('\n');
            }
        }
    }
    println!("cargo:rerun-if-changed=kb");
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR")).join("kb.tsv");
    std::fs::write(out, packed).expect("the packed knowledge base");

    // The reading tables travel the same way, one file each, because the reader asks for them by
    // name: a new table is a new file under `plan/`, and nothing in the code lists them.
    let tables = PathBuf::from("plan");
    let into = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR")).join("plan");
    std::fs::create_dir_all(&into).expect("the plan tables' folder");
    println!("cargo:rerun-if-changed=plan");
    if let Ok(read) = std::fs::read_dir(&tables) {
        for entry in read.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "tsv") {
                println!("cargo:rerun-if-changed={}", path.display());
                let name = path.file_name().unwrap_or_default().to_owned();
                std::fs::copy(&path, into.join(name)).expect("a plan table");
            }
        }
    }
}

/// Every `.tsv` under `at`, folders and all: a topic may be a folder of its own.
fn collect(at: &Path, out: &mut Vec<PathBuf>) {
    let Ok(read) = std::fs::read_dir(at) else {
        return;
    };
    for entry in read.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "tsv") {
            out.push(path);
        }
    }
}
