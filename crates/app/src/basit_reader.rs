// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! "بسيط" (basit) as the assistant's local reader: a sentence this PC can carry out on its own,
//! read without a model and without the network.
//!
//! The crate owns the words; this owns the files. A sentence becomes a [`Plan`] here: the open
//! folder and the folder's own names turn `scope` and `selector` into real paths, and everything
//! that is not a change to files (a command, a question, a request for something outside the
//! app) is left to the assistant's own path.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use arke_smart_assist::local::LocalReader;
use arke_smart_assist::plan::{Action, ActionKind, Plan, PlanItem};
use basit::tables::Slot;
use basit::{Decision, Ir, Parser};

/// The reader the assistant asks first.
pub(crate) struct Basit {
    parser: Parser,
}

impl Basit {
    /// The tables travel inside the exe: there is nothing to install beside it.
    pub(crate) fn embedded() -> Arc<Self> {
        Arc::new(Self {
            parser: Parser::embedded().expect("the embedded basit tables are checked in"),
        })
    }
}

impl LocalReader for Basit {
    fn read(&self, text: &str, folder: &Path) -> Option<Plan> {
        let names = context_names(folder);
        let decision = self.parser.parse_with(text, &names, &[]);
        let steps: Vec<&Ir> = match &decision {
            Decision::Full(ir) => vec![ir],
            Decision::Plan(steps) => steps.iter().collect(),
            // A question is the assistant's to answer in words, and a request for something
            // outside the app is not a change to files.
            Decision::Question(..) | Decision::Out(..) => return None,
        };
        let mut items = Vec::new();
        for ir in steps {
            // Only a change to files is this reader's work: a command, a tool and a menu are the
            // app's own, and they stay on the assistant's path.
            if ir.exec_kind.as_deref() != Some("plan") {
                return None;
            }
            items.extend(items_for(ir, folder)?);
        }
        if items.is_empty() {
            return None;
        }
        Some(Plan {
            summary: String::new(),
            items,
        })
    }
}

/// The folder's own names, which the reader treats as things rather than as verbs: a folder
/// called "مسح" in "افتح مسح" is the folder.
fn context_names(folder: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .take(500)
        .collect()
}

/// One step as the card's rows, or `None` when the step cannot be made into files this PC can
/// name exactly: a plan that guesses is worse than a question.
fn items_for(ir: &Ir, folder: &Path) -> Option<Vec<PlanItem>> {
    let kind = match ir.exec_id.as_deref() {
        Some("move_file") => ActionKind::MoveFile,
        Some("move_to_trash") => ActionKind::MoveToTrash,
        Some("rename_file") => ActionKind::RenameFile,
        Some("create_folder") => ActionKind::CreateFolder,
        // Copy is not a kind the assistant's plan has yet, and a name it does not know is not a
        // plan it can build.
        _ => return None,
    };
    if kind == ActionKind::CreateFolder {
        let name = named(ir)?;
        let parent = scope_path(ir, folder)?;
        return Some(vec![item(Action {
            kind,
            path: parent.join(name),
            to: None,
            name: None,
        })]);
    }
    let targets = files_for(ir, folder)?;
    let to = destination(ir, folder);
    let mut items = Vec::new();
    for path in targets {
        let action = match kind {
            ActionKind::RenameFile => Action {
                kind,
                path,
                to: None,
                name: Some(named(ir)?.to_owned()),
            },
            ActionKind::MoveFile => Action {
                kind,
                path,
                to: to.clone(),
                name: None,
            },
            _ => Action {
                kind,
                path,
                to: None,
                name: None,
            },
        };
        items.push(item(action));
    }
    Some(items)
}

fn item(action: Action) -> PlanItem {
    PlanItem {
        action,
        selected: true,
        clash: None,
        refused: None,
    }
}

/// The name the sentence gave, when it gave one.
fn named(ir: &Ir) -> Option<&str> {
    match &ir.name {
        Some((how, name)) if how == "named" || how == "free" => Some(name),
        _ => None,
    }
}

/// Where a step starts: the open folder, or a folder named in the sentence.
fn scope_path(ir: &Ir, folder: &Path) -> Option<PathBuf> {
    match ir.scope.as_deref() {
        None | Some("here") => Some(folder.to_path_buf()),
        Some(scope) => Some(folder.join(scope.strip_prefix("folder.")?)),
    }
}

/// Where a move goes: a folder named in the sentence, or the Recycle Bin.
fn destination(ir: &Ir, folder: &Path) -> Option<PathBuf> {
    let target = ir.target.first()?;
    match target.as_str() {
        "recycle" => None,
        other => Some(folder.join(other.strip_prefix("folder.").unwrap_or(other))),
    }
}

/// The files the sentence names, exactly: one name, one extension, or one type. A sentence that
/// could mean several files is not read here: the model (or a question) does that better than a
/// guess that touches the wrong file.
fn files_for(ir: &Ir, folder: &Path) -> Option<Vec<PathBuf>> {
    let entries = std::fs::read_dir(folder).ok()?;
    let names: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .collect();
    if let Some((how, name)) = &ir.name {
        match how.as_str() {
            "free" | "named" => {
                let found: Vec<PathBuf> = names
                    .into_iter()
                    .filter(|path| {
                        path.file_name()
                            .is_some_and(|own| own.to_string_lossy() == name.as_str())
                    })
                    .collect();
                return (found.len() == 1).then_some(found);
            }
            "contains" => {
                let found: Vec<PathBuf> = names
                    .into_iter()
                    .filter(|path| {
                        path.file_name()
                            .is_some_and(|own| own.to_string_lossy().contains(name.as_str()))
                    })
                    .collect();
                return (found.len() == 1).then_some(found);
            }
            _ => return None,
        }
    }
    let extensions = extensions_for(ir)?;
    let found: Vec<PathBuf> = names
        .into_iter()
        .filter(|path| {
            path.extension()
                .map(|ext| ext.to_string_lossy().to_lowercase())
                .is_some_and(|ext| extensions.iter().any(|wanted| *wanted == ext))
        })
        .collect();
    (found.len() == 1).then_some(found)
}

/// The extensions a selector stands for. A type the app has no list for is not a filter this
/// reader will guess at.
fn extensions_for(ir: &Ir) -> Option<Vec<String>> {
    let mut out = Vec::new();
    for slot in &ir.selector {
        match slot {
            Slot::Ext(list) => out.extend(list.iter().map(|ext| ext.to_lowercase())),
            Slot::Type(kind) => {
                let list: &[&str] = match kind.as_str() {
                    "image" => &[
                        "png", "jpg", "jpeg", "gif", "webp", "bmp", "heic", "tif", "tiff",
                    ],
                    "video" => &["mp4", "mkv", "mov", "avi", "webm"],
                    "audio" => &["mp3", "wav", "flac", "m4a", "ogg"],
                    "document" => &["pdf", "doc", "docx", "txt", "md", "rtf", "xls", "xlsx"],
                    "archive" => &["zip", "rar", "7z", "tar", "gz"],
                    _ => return None,
                };
                out.extend(list.iter().map(|ext| (*ext).to_owned()));
            }
            Slot::None => {}
        }
    }
    (!out.is_empty()).then_some(out)
}
