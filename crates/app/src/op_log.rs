// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The operations log at `%LOCALAPPDATA%\Atheer\operations.log`: one line for each operation that
//! changed files, kept after Atheer closes, so what happened to a folder can be read back days
//! later and the way back is known.
//!
//! A line is JSON, one object per operation, holding the verb, the kind of way back and every item
//! with the paths the undo needs ([`Undo`]): the file's place now, the folder it goes back to and
//! the name it gets back, or the items the operation made. Nothing is written on the thread that
//! did the operation: the lines go to a writer thread, as the log file's do ([`crate::crashlog`]).
//!
//! The file is cut at [`MAX_LOG`] when Atheer starts: what is there becomes `operations.old.log`
//! (replacing the one before it) and a new file starts, so a report still has what came just
//! before and a folder used for years never grows a log of gigabytes.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::shell::{PutBack, Undo};

/// At most this much in the file before it is cut at the next start.
const MAX_LOG: u64 = 2 * 1024 * 1024;

/// How many of the operations in the log the undo history starts with: enough to take back the
/// last few things done before Atheer was closed, without turning Ctrl+Z into a walk through weeks.
pub(crate) const KEEP: usize = 10;

/// Where the log is, once the app has opened it.
static LOG_PATH: OnceLock<PathBuf> = OnceLock::new();

/// The writer thread's queue: each message is a line to append.
static QUEUE: OnceLock<flume::Sender<String>> = OnceLock::new();

/// The last operations in the log, newest first, read when it was opened ([`open`]).
static RECENT: OnceLock<Vec<Record>> = OnceLock::new();

/// One operation read back from the log: what it was, and the way back it left.
pub(crate) struct Record {
    /// The operation's name (locale key, `op.*`), as the log wrote it.
    pub(crate) verb: &'static str,
    /// How to undo it.
    pub(crate) undo: Undo,
}

/// Opens the operations log in the app's own folder: cut if it is over [`MAX_LOG`], and written
/// by a thread of its own from then on. Called once, at startup.
pub(crate) fn open() {
    let Some(path) = crate::paths::operations_log_file() else {
        return;
    };
    if let Err(why) = rotate_if_over(&path, MAX_LOG) {
        log::warn!("operations log: {why}");
    }
    // Read here, while the file is being opened anyway: the undo history starts with what the run
    // before this one did, and the UI thread never waits on the disk for it.
    let _ = RECENT.set(read_from(
        &[path.with_extension("old.log"), path.clone()],
        KEEP,
    ));
    let Ok(file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    else {
        log::warn!("operations log: {path:?} could not be opened");
        return;
    };
    let (tx, rx) = flume::unbounded::<String>();
    let started = std::thread::Builder::new()
        .name("operations".to_owned())
        .spawn(move || {
            let mut file = file;
            while let Ok(line) = rx.recv() {
                if let Err(why) = file.write_all(line.as_bytes()) {
                    log::warn!("operations log: {why}");
                    break;
                }
            }
            let _ = file.flush();
        });
    if started.is_err() {
        log::warn!("operations log: its writer thread could not start");
        return;
    }
    let _ = LOG_PATH.set(path);
    let _ = QUEUE.set(tx);
}

/// Where the log is, once it is open.
pub(crate) fn path() -> Option<&'static Path> {
    LOG_PATH.get().map(PathBuf::as_path)
}

/// The last operations the log holds, newest first: what the run before this one did, and the way
/// back for each. Empty until [`open`] has read them, and where there is no log folder.
pub(crate) fn recent() -> &'static [Record] {
    RECENT.get().map_or(&[], Vec::as_slice)
}

/// Records `verb` with the way back `undo` leaves, at `when`. The line is written by the log's own
/// thread; nothing waits for the disk here.
pub(crate) fn record_at(verb: &str, undo: &Undo, when: SystemTime) {
    let Some(queue) = QUEUE.get() else {
        return;
    };
    let _ = queue.send(line(verb, undo, when));
}

/// Records `verb` now.
pub(crate) fn record(verb: &str, undo: &Undo) {
    record_at(verb, undo, SystemTime::now());
}

/// One operation as a line: the verb, the way back and every item it touched.
fn line(verb: &str, undo: &Undo, when: SystemTime) -> String {
    let (kind, items) = match undo {
        Undo::PutBack(items) => (
            "put-back",
            items
                .iter()
                .map(|item| {
                    serde_json::json!({
                        "now": item.now,
                        "parent": item.parent.to_string_lossy().to_string(),
                        "name": item.name,
                    })
                })
                .collect::<Vec<_>>(),
        ),
        Undo::Remove(paths) => (
            "remove",
            paths
                .iter()
                .map(|path| {
                    serde_json::json!({
                        "made": path.to_string_lossy().to_string(),
                    })
                })
                .collect::<Vec<_>>(),
        ),
    };
    let when = when
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let mut line = serde_json::json!({
        "when": when,
        "verb": verb,
        "undo": kind,
        "items": items,
    })
    .to_string();
    line.push('\n');
    line
}

/// The last `limit` operations in `paths` (the log it replaced first), newest first. A file that
/// isn't there holds none, and a line cut short by a crash is left out: one bad line never costs
/// the rest of the log.
fn read_from(paths: &[PathBuf], limit: usize) -> Vec<Record> {
    let mut dated: Vec<(u64, String, Undo)> = Vec::new();
    for path in paths {
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };
        for line in text.lines() {
            if line.trim().is_empty() {
                continue;
            }
            match record_of(line) {
                Some(record) => dated.push(record),
                None => log::info!("operations log: a line in {path:?} is not read back"),
            }
        }
    }
    // Written in order, but two files and a clock that can be put back are not: the time says.
    dated.sort_by_key(|(when, ..)| *when);
    let keep = dated.len().saturating_sub(limit);
    dated
        .split_off(keep)
        .into_iter()
        .rev()
        .map(|(_, verb, undo)| Record {
            // Kept for the life of the process: a handful of short strings, once, at start.
            verb: &*Box::leak(verb.into_boxed_str()),
            undo,
        })
        .collect()
}

/// One line as the operation it recorded: when it happened, its name and the way back. `None` for
/// a line this version can't undo: one cut short, or one naming an operation it doesn't know.
fn record_of(line: &str) -> Option<(u64, String, Undo)> {
    let parsed: serde_json::Value = serde_json::from_str(line).ok()?;
    let when = parsed.get("when")?.as_u64().unwrap_or(0);
    let verb = parsed.get("verb")?.as_str()?.to_owned();
    let items = parsed.get("items")?.as_array()?;
    // Every item or none: an operation half read back would undo half of what it did.
    let undo = match parsed.get("undo")?.as_str()? {
        "put-back" => Undo::PutBack(items.iter().map(put_back_of).collect::<Option<Vec<_>>>()?),
        "remove" => Undo::Remove(
            items
                .iter()
                .map(|item| Some(PathBuf::from(item.get("made")?.as_str()?)))
                .collect::<Option<Vec<_>>>()?,
        ),
        _ => return None,
    };
    // Nothing to undo: a line of no use to the history.
    if undo.is_empty() {
        return None;
    }
    Some((when, verb, undo))
}

/// One item of a put back, as the line holds it.
fn put_back_of(item: &serde_json::Value) -> Option<PutBack> {
    Some(PutBack {
        now: item.get("now")?.as_str()?.to_owned(),
        parent: PathBuf::from(item.get("parent")?.as_str()?),
        name: item.get("name")?.as_str()?.to_owned(),
    })
}

/// Cuts `path` at `cap`: what is there becomes `.old.log`, replacing the one before it. A file
/// that is there and not over the cap is left as it is; one that is not there at all is nothing
/// to cut.
fn rotate_if_over(path: &Path, cap: u64) -> std::io::Result<()> {
    let Ok(over) = std::fs::metadata(path) else {
        return Ok(());
    };
    if over.len() <= cap {
        return Ok(());
    }
    let old = path.with_extension("old.log");
    std::fs::rename(path, old)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::PutBack;

    /// A line says what the operation did, and where each item goes back to.
    #[test]
    fn a_line_names_the_operation_and_where_each_item_goes_back() {
        let undo = Undo::PutBack(vec![PutBack {
            now: r"C:\b\a.txt".to_owned(),
            parent: PathBuf::from(r"C:\a"),
            name: "a.txt".to_owned(),
        }]);
        let line = line(
            "op.move",
            &undo,
            UNIX_EPOCH + std::time::Duration::from_secs(7),
        );
        let parsed: serde_json::Value = serde_json::from_str(&line).expect("a line is JSON");
        assert_eq!(parsed["when"], 7);
        assert_eq!(parsed["verb"], "op.move");
        assert_eq!(parsed["undo"], "put-back");
        assert_eq!(parsed["items"][0]["now"], r"C:\b\a.txt");
        assert_eq!(parsed["items"][0]["parent"], r"C:\a");
        assert_eq!(parsed["items"][0]["name"], "a.txt");
        assert!(line.ends_with('\n'), "one line, ready to append");
    }

    /// What an operation made is named as made: undoing it recycles those.
    #[test]
    fn a_line_names_what_the_operation_made() {
        let undo = Undo::Remove(vec![PathBuf::from(r"C:\a\copy.txt")]);
        let line = line("op.copy", &undo, UNIX_EPOCH);
        let parsed: serde_json::Value = serde_json::from_str(&line).expect("a line is JSON");
        assert_eq!(parsed["undo"], "remove");
        assert_eq!(parsed["items"][0]["made"], r"C:\a\copy.txt");
        assert_eq!(parsed["when"], 0);
    }

    /// A file over its size is cut at the next start, the one before kept beside it; a small one
    /// is left alone, and so is one that isn't there.
    #[test]
    fn the_log_is_cut_when_it_is_over_its_size() {
        let folder = std::env::temp_dir().join(format!("atheer-op-log-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder of its own");
        let path = folder.join("operations.log");
        let old = path.with_extension("old.log");
        // Nothing there: nothing to cut.
        rotate_if_over(&path, 8).expect("nothing to cut");
        assert!(!old.exists());
        // Over the size: it becomes the old log.
        std::fs::write(&path, b"0123456789").expect("a log to cut");
        std::fs::write(&old, b"older").expect("an older log to replace");
        rotate_if_over(&path, 8).expect("a log cut");
        assert!(!path.exists(), "the file was moved aside");
        assert_eq!(std::fs::read(&old).expect("the old log"), b"0123456789");
        // Under the size: left where it is.
        std::fs::write(&path, b"short").expect("a short log");
        rotate_if_over(&path, 8).expect("nothing to cut");
        assert_eq!(std::fs::read(&path).expect("the log"), b"short");
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// A folder of this test's own, so the log's tests never write to each other's files.
    fn temp_dir(name: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("atheer-op-read-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder of its own");
        folder
    }

    /// A move of `name` into `folder`, as an operation's way back.
    fn moved(folder: &str, name: &str) -> Undo {
        Undo::PutBack(vec![PutBack {
            now: format!(r"{folder}\{name}"),
            parent: PathBuf::from(folder),
            name: name.to_owned(),
        }])
    }

    /// What the log holds is read back as the way to undo it, newest first.
    #[test]
    fn the_log_reads_back_as_the_way_to_undo_it() {
        let folder = temp_dir("reads");
        let path = folder.join("operations.log");
        let mut text = line(
            "op.move",
            &moved(r"C:\a", "a.txt"),
            UNIX_EPOCH + std::time::Duration::from_secs(20),
        );
        text.push_str(&line(
            "op.copy",
            &Undo::Remove(vec![PathBuf::from(r"C:\a\b.txt")]),
            UNIX_EPOCH + std::time::Duration::from_secs(30),
        ));
        std::fs::write(&path, text).expect("a log");
        let read = read_from(&[path], 10);
        assert_eq!(read.len(), 2, "both operations came back");
        assert_eq!(read[0].verb, "op.copy", "the newest is first");
        assert_eq!(
            read[0].undo,
            Undo::Remove(vec![PathBuf::from(r"C:\a\b.txt")])
        );
        assert_eq!(read[1].verb, "op.move");
        assert_eq!(read[1].undo, moved(r"C:\a", "a.txt"));
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// A line cut short by a crash costs that line only, and one with nothing to undo is no
    /// operation to read back.
    #[test]
    fn a_line_that_cannot_be_undone_is_left_out() {
        let folder = temp_dir("broken");
        let path = folder.join("operations.log");
        let mut text = line(
            "op.move",
            &moved(r"C:\a", "a.txt"),
            UNIX_EPOCH + std::time::Duration::from_secs(1),
        );
        text.push_str("{\"when\":2,\"verb\":\"op.mo");
        text.push('\n');
        text.push_str("{\"when\":3,\"verb\":\"op.copy\",\"undo\":\"remove\",\"items\":[]}\n");
        text.push_str(
            "{\"when\":4,\"verb\":\"op.copy\",\"undo\":\"elsewhere\",\"items\":[{\"made\":\"x\"}]}\n",
        );
        std::fs::write(&path, text).expect("a log");
        let read = read_from(&[path], 10);
        assert_eq!(read.len(), 1, "the one line that can be undone");
        assert_eq!(read[0].verb, "op.move");
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// The log the file replaced is read too, and the time says which operation is the newer: a
    /// clock put back between the two files must not put an old operation last.
    #[test]
    fn the_log_it_replaced_is_read_too_and_the_time_orders_them() {
        let folder = temp_dir("old");
        let path = folder.join("operations.log");
        let old = path.with_extension("old.log");
        let late = line(
            "op.recycle",
            &moved(r"C:\a", "late.txt"),
            UNIX_EPOCH + std::time::Duration::from_secs(50),
        );
        std::fs::write(&old, late).expect("the old log");
        let early = line(
            "op.move",
            &moved(r"C:\a", "early.txt"),
            UNIX_EPOCH + std::time::Duration::from_secs(10),
        );
        std::fs::write(&path, early).expect("the log");
        let read = read_from(&[old.clone(), path.clone()], 10);
        assert_eq!(read.len(), 2, "both files are read");
        assert_eq!(
            read[0].verb, "op.recycle",
            "the later time is the newer one"
        );
        assert_eq!(read[1].verb, "op.move");
        // Only the last few are kept: what the undo history starts with.
        let kept = read_from(&[old, path], 1);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].verb, "op.recycle");
        let _ = std::fs::remove_dir_all(&folder);
    }
}
