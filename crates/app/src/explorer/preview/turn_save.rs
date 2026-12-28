// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Saving a turned picture (#22): a copy beside the file, the picture turned and written again in
//! the format its name says.
//!
//! The original is never written over. Turning a JPEG means encoding it again, and every encoding
//! of a JPEG loses a little; a copy keeps the file the person has, and the turned one is theirs to
//! keep or delete. The copy is written beside the original under a temporary name and renamed into
//! place, so a write that fails leaves no half a picture behind.

use std::path::{Path, PathBuf};

use atheer_core::picture_turn::{Turn, encode, turn, writable_format};
use rust_i18n::t;

/// Most of a picture this will read to turn it. Bigger ones are refused with the reason rather
/// than read into memory.
const MAX_SAVE: u64 = 512 << 20;

/// What a saved copy's name says after the original's: `trip (turned).jpg`.
const SUFFIX: &str = " (turned)";

/// `path` turned and written beside it: the file made, or why it wasn't made.
pub fn save(path: &Path, by: Turn) -> Result<PathBuf, String> {
    // A picture on a server or in the cloud isn't Atheer's to write beside, and turning it would
    // fetch all of it.
    if atheer_core::site::off_disk(path) || atheer_core::fs::is_network_path(path) {
        return Err(t!("error.turn_off_disk").into_owned());
    }
    let format = writable_format(path).ok_or_else(|| t!("error.turn_no_encoder").into_owned())?;
    let size = std::fs::metadata(path)
        .map_err(|e| t!("error.turn_read", error = e).into_owned())?
        .len();
    if size > MAX_SAVE {
        return Err(t!("error.turn_too_big").into_owned());
    }
    let bytes = std::fs::read(path).map_err(|e| t!("error.turn_read", error = e).into_owned())?;
    let picture = atheer_core::thumbs::load_any_image(&bytes)
        .map_err(|e| t!("error.turn_decode", error = e).into_owned())?;
    let written = encode(&turn(&picture, by), format)?;
    let folder = path.parent().unwrap_or_else(|| Path::new("."));
    let stem = path.file_stem().map_or_else(
        || "picture".to_owned(),
        |s| s.to_string_lossy().into_owned(),
    );
    let extension = path
        .extension()
        .map_or_else(|| "png".to_owned(), |e| e.to_string_lossy().into_owned());
    let name =
        atheer_core::path::unique_file_name(&format!("{stem}{SUFFIX}"), &extension, |taken| {
            folder.join(taken).exists()
        });
    let destination = folder.join(&name);
    // Beside it, then renamed: a failed write leaves nothing, and never half a picture.
    let temporary = folder.join(format!(".{name}.writing"));
    let failed = |e: std::io::Error| {
        let _ = std::fs::remove_file(&temporary);
        t!("error.turn_write", error = e).into_owned()
    };
    std::fs::write(&temporary, &written).map_err(failed)?;
    std::fs::rename(&temporary, &destination).map_err(failed)?;
    Ok(destination)
}
