//! The editor's window: one per file, opened from the explorer and kept beside the one it came
//! from.
//!
//! The window is the editor's own, not a tab of the workspace: a document's tabs are folders'
//! (`crate::workspace::tabs`), and a document tab would reach into the slot and the saved session.
//! The file is read as the text preview reads it, decoded the same way, and handed to the editor as
//! the text it shows.

use std::path::{Path, PathBuf};

use gpui::{
    App, Bounds, TitlebarOptions, WindowBounds, WindowHandle, WindowOptions, point, prelude::*, px,
    size,
};

use super::{Editor, side};
use crate::explorer::Services;
use crate::theme;
use rust_i18n::t;

/// Most a file may be to be edited: a bigger one is shown by the preview only.
pub(crate) const EDIT_MAX: u64 = 8 << 20;

/// The size an editor window starts at, before it is moved or resized.
const START_WIDTH: f32 = 1100.;
const START_HEIGHT: f32 = 760.;
const MIN_WIDTH: f32 = 480.;
const MIN_HEIGHT: f32 = 320.;

/// Opens an editor on the file at `path`, in a window of its own.
///
/// A file already open comes to the front instead of opening a second window on it: two windows on
/// one file would each write the other's text away.
pub(crate) fn open(
    services: Services,
    path: PathBuf,
    cx: &mut App,
) -> Option<WindowHandle<Editor>> {
    if let Some(open) = window_of(&path, cx) {
        let _ = open.update(cx, |_, window, _| window.activate_window());
        return Some(open);
    }
    let text = read(&services, &path);
    let title: gpui::SharedString = t!("editor.window_title", name = file_name(&path))
        .to_string()
        .into();
    let opened = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(150.), px(110.)),
                size(px(START_WIDTH), px(START_HEIGHT)),
            ))),
            titlebar: Some(TitlebarOptions {
                title: Some(title),
                appears_transparent: true,
                ..Default::default()
            }),
            window_decorations: Some(crate::chrome::DECORATIONS),
            focus: true,
            app_id: crate::app_windows::window_app_id(),
            window_min_size: Some(size(px(MIN_WIDTH), px(MIN_HEIGHT))),
            window_background: if theme::mica() {
                gpui::WindowBackgroundAppearance::MicaBackdrop
            } else {
                gpui::WindowBackgroundAppearance::Opaque
            },
            ..Default::default()
        },
        move |window, cx| {
            // Pinned from its taskbar button, it starts Arke too (#589).
            if let Some(hwnd) = crate::shell::window_ref(window) {
                crate::platform::sys::label_app_window(hwnd);
            }
            let editor = cx.new(|cx| Editor::new(path.clone(), text, window, cx));
            // The list beside the text: the files of the folder the file is in. The editor keeps
            // the services, so opening another file from the list reads it the same way.
            let rows = list_of(&services, &path);
            editor.update(cx, |editor, cx| {
                editor.set_services(services);
                editor.set_list(rows, cx);
            });
            editor
        },
    );
    match opened {
        Ok(handle) => Some(handle),
        Err(err) => {
            log::error!("cannot open the editor window: {err:#}");
            None
        }
    }
}

/// The file's text, decoded as the shell decodes a text preview; empty when it cannot be read.
///
/// Read on the way in rather than in the background: a text file this side of the limit is a few
/// milliseconds, and the window shows what it has instead of drawing empty and filling later.
pub(crate) fn read(services: &Services, path: &Path) -> String {
    match services.fs.read(path, EDIT_MAX) {
        Ok(bytes) => services.shell.decode_ansi(&bytes),
        Err(err) => {
            log::warn!("cannot read {path:?} for the editor: {err:?}");
            String::new()
        }
    }
}

/// The window already open on `path`, if one is.
fn window_of(path: &Path, cx: &mut App) -> Option<WindowHandle<Editor>> {
    for handle in cx.windows() {
        let Some(editor) = handle.downcast::<Editor>() else {
            continue;
        };
        let same = editor
            .update(cx, |editor, _, _| editor.path() == path)
            .unwrap_or(false);
        if same {
            return Some(editor);
        }
    }
    None
}

/// The files of the folder `path` is in, for the list beside the text.
pub(crate) fn list_of(services: &Services, path: &Path) -> Vec<side::Row> {
    let Some(folder) = path.parent() else {
        return Vec::new();
    };
    let Ok(entries) = services.fs.read_dir(folder) else {
        return Vec::new();
    };
    let list: Vec<(String, bool)> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| {
            let dir = matches!(entry.kind, arke_core::EntryKind::Dir);
            (entry.name.to_string(), dir)
        })
        .collect();
    side::rows_of(folder, path, list.into_iter())
}

/// The file's name, as the window's title shows it.
pub(crate) fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}
