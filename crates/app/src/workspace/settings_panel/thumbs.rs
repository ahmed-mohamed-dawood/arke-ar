// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The little pictures the background libraries show beside their names: the photo itself, or a
//! video's first frame. Each is made once, on a background thread, and kept for the rest of the
//! run: opening the list again decodes nothing. A file that is gone or can't be read has none,
//! and the list draws a plain box in its place rather than an empty hole.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{Context, RenderImage};

use crate::workspace::settings_panel::SettingsPanel;

/// The longest side a library's picture is made at: twice the box it is drawn in, for the screens
/// that scale it up.
const PX: u32 = 96;

/// What is known of one file's picture.
pub(super) enum Picture {
    /// Made, and ready to draw.
    Ready(Arc<RenderImage>),
    /// Made, and the file has none: missing, unreadable, or a format nothing here decodes.
    None,
    /// Not made yet: [`want`] has a thread on it.
    Pending,
}

/// Every picture made this run, and the files that had none. A `Vec` of pairs, not a map: it
/// holds a handful of entries and is read on every draw of the list.
static MADE: parking_lot::Mutex<Vec<(PathBuf, Option<Arc<RenderImage>>)>> =
    parking_lot::Mutex::new(Vec::new());

/// The files a thread is already making one for, so a redraw doesn't ask twice.
static WANTED: parking_lot::Mutex<Vec<PathBuf>> = parking_lot::Mutex::new(Vec::new());

/// What is known of `path`'s picture, without making it.
pub(super) fn picture(path: &Path) -> Picture {
    let made = MADE.lock();
    match made.iter().find(|(kept, _)| kept == path) {
        Some((_, Some(image))) => Picture::Ready(image.clone()),
        Some((_, None)) => Picture::None,
        None => Picture::Pending,
    }
}

/// Has `path`'s picture made on a background thread, once, and redraws the list when it is in.
pub(super) fn want(path: &Path, cx: &mut Context<SettingsPanel>) {
    if !matches!(picture(path), Picture::Pending) {
        return;
    }
    {
        let mut wanted = WANTED.lock();
        if wanted.iter().any(|kept| kept == path) {
            return;
        }
        wanted.push(path.to_path_buf());
    }
    let file = path.to_path_buf();
    cx.spawn(async move |this, cx| {
        let made = cx
            .background_executor()
            .spawn({
                let file = file.clone();
                async move { make(&file) }
            })
            .await;
        MADE.lock().push((file, made));
        let _ = this.update(cx, |_, cx| cx.notify());
    })
    .detach();
}

/// The picture itself: a video's first frame, or a photo decoded to [`PX`]. Background thread.
fn make(path: &Path) -> Option<Arc<RenderImage>> {
    let thumb = if is_video(path) {
        crate::thumb_host::video_thumbnail(path, PX)
            .ok()
            .flatten()?
    } else {
        let bytes = std::fs::read(path).ok()?;
        atheer_core::thumbs::decode_thumbnail(&bytes, PX).ok()?
    };
    crate::media::to_render_image(thumb)
}

/// Whether `path` is a video, by its extension: what the background libraries hold is the file
/// the user picked, and the video decoder reads these.
fn is_video(path: &Path) -> bool {
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase);
    matches!(
        extension.as_deref(),
        Some("mp4" | "webm" | "mkv" | "mov" | "m4v" | "avi" | "wmv")
    )
}
