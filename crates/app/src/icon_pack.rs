// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The icon pack in use: a folder of SVGs (`atheer_platform::icon_pack`) that draws the folders, the
//! file types, the known folders and the drives in place of the system's own. A theme names the
//! pack it is drawn with (`icon_pack`), so a theme is one thing to pick: its colours, its dock and
//! the icons in it.
//!
//! Nothing is read on the UI thread: the manifest is read once, on a thread of its own, and the
//! pictures are drawn where the system's own icons are drawn (`system_look`), also off the UI
//! thread. A pack that has gone or no longer reads leaves the system's own icons in place.

use std::path::PathBuf;
use std::sync::Arc;

use atheer_core::thumbs::Thumbnail;
use atheer_platform::icon_pack::{self as engine, Want};
use parking_lot::Mutex;

use crate::shell::{KnownFolder, SystemIcon};

/// A pack that was read: where it is, the sizes it has, and what it says it is.
#[derive(Clone, Debug)]
struct Loaded {
    /// The pack's folder.
    dir: PathBuf,
    /// The sizes it has files for, smallest first (empty: the engine's own list).
    sizes: Vec<u32>,
}

/// The pack in use, if one is.
static PACK: Mutex<Option<Arc<Loaded>>> = Mutex::new(None);

/// Whether an icon pack is drawn from now on. Cheap: for drawing.
pub(crate) fn is_on() -> bool {
    PACK.lock().is_some()
}

/// The pack in use, for the threads that draw icons.
fn loaded() -> Option<Arc<Loaded>> {
    PACK.lock().clone()
}

/// Where a pack of `id` lives: a folder of its own under Atheer's icon packs folder.
pub(crate) fn dir_of(id: &str) -> Option<PathBuf> {
    crate::platform::icon_packs_dir().map(|dir| dir.join(id))
}

/// Draws with the pack `id` from now on, or with the system's own icons when it is `None`. The
/// manifest is read on a thread of its own; `None` takes effect at once.
pub(crate) fn set(id: Option<String>, cx: &mut gpui::App) {
    let Some(id) = id else {
        PACK.lock().take();
        forget(cx);
        return;
    };
    let Some(dir) = dir_of(&id) else {
        PACK.lock().take();
        forget(cx);
        return;
    };
    let (tx, rx) = flume::bounded(1);
    crate::explorer::spawn_thread("icon-pack", move || {
        let read = engine::read_manifest(&dir).map(|manifest| Loaded {
            dir: dir.clone(),
            sizes: manifest.sizes,
        });
        let _ = tx.send(read);
    });
    cx.spawn(async move |cx| {
        let Ok(read) = rx.recv_async().await else {
            return;
        };
        match read {
            Ok(pack) => {
                *PACK.lock() = Some(Arc::new(pack));
                cx.update(forget);
            }
            Err(err) => {
                log::warn!("icon pack {id}: {err}");
                PACK.lock().take();
                cx.update(forget);
            }
        }
    })
    .detach();
}

/// The pictures read so far are Atheer's to forget: every one is drawn again from what is in use.
fn forget(cx: &mut gpui::App) {
    crate::media::MediaStore::reread_icons(cx);
    cx.refresh_windows();
}

/// The pack's icon for `of`, `px` wide, or `None` when no pack is on or it has none for it.
/// Background thread: it reads one file and draws it.
pub(crate) fn icon(of: &SystemIcon, px: u32) -> Option<Thumbnail> {
    let pack = loaded()?;
    engine::lookup(&pack.dir, &pack.sizes, &want(of), px)
}

/// What `of` is, in the terms a pack answers: its own ids for the known folders, so that a pack
/// written for another desktop still says the same thing.
pub(crate) fn want(of: &SystemIcon) -> Want {
    match of {
        SystemIcon::Folder => Want::Folder,
        SystemIcon::Known(folder) => Want::Known(known_key(*folder).to_owned()),
        SystemIcon::Type(ext) => Want::of_extension(ext),
        SystemIcon::Drive(_) => Want::Drive,
    }
}

/// A known folder's id in a pack.
fn known_key(folder: KnownFolder) -> &'static str {
    match folder {
        KnownFolder::Profile => "profile",
        KnownFolder::Desktop => "desktop",
        KnownFolder::Downloads => "downloads",
        KnownFolder::Documents => "documents",
        KnownFolder::Pictures => "pictures",
        KnownFolder::Music => "music",
        KnownFolder::Videos => "videos",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_wanted_is_said_in_the_packs_own_words() {
        assert_eq!(want(&SystemIcon::Folder), Want::Folder);
        assert_eq!(want(&SystemIcon::Drive(PathBuf::from("C:\\"))), Want::Drive);
        assert_eq!(
            want(&SystemIcon::Known(KnownFolder::Downloads)),
            Want::Known("downloads".to_owned())
        );
        assert_eq!(
            want(&SystemIcon::Type("pdf".to_owned())),
            Want::of_extension("pdf")
        );
    }

    #[test]
    fn no_pack_means_the_systems_own_icons() {
        PACK.lock().take();
        assert!(!is_on());
        assert!(icon(&SystemIcon::Folder, 32).is_none());
    }
}
