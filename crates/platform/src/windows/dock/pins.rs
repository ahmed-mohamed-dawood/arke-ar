// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.
// Taken from rustyfiles (MIT), crates/rf-win/src/dock/pins.rs, commit 6598638280356b5477dfdb42015b336fca84b72e

//! The taskbar's pinned programs, READ ONLY: the shortcuts Windows keeps for them, and the
//! program each one starts.
//!
//! Nothing here writes to Windows' stores. rustyfiles keeps a pin list of its own for the dock
//! (`ownpins.rs`) and reads the taskbar's only to seed it; the first phase does neither, it shows
//! the taskbar's pins as they are. A pin the user adds to the taskbar appears in the dock the
//! next time the dock reads them, and a pin removed there goes away.
//!
//! The folder is `%APPDATA%\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar`, and
//! its `ImplicitAppShortcuts` subfolders (the shortcuts Windows makes for programs pinned
//! without one of their own, a Store app's among them). The order Windows shows them in is kept
//! in the registry (`Taskband\Favorites`), which this does not read: the pins come in the
//! folder's own order, which is the order they were pinned in.

use std::path::{Path, PathBuf};

use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, STGM_READ,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::{Interface as _, PCWSTR};

use crate::dock::model::Pinned;
use crate::windows::app_id::{pin_folders, shortcuts_in};
use crate::windows::fileops::Com;

/// The taskbar's pinned programs, in the order the pin folder keeps them. COM must be started on
/// this thread, which this does itself; a thread that already has it in another mode keeps it.
pub fn pinned() -> Vec<Pinned> {
    let Some(appdata) = crate::paths::roaming_root() else {
        return Vec::new();
    };
    let [taskbar, implicit] = pin_folders(&appdata);
    let Ok(_com) = Com::init() else {
        log::warn!("dock: COM could not start, the taskbar's pins are not read");
        return Vec::new();
    };
    let mut out: Vec<Pinned> = Vec::new();
    for (folder, deep) in [(taskbar, false), (implicit, true)] {
        for shortcut in shortcuts_in(&folder, deep) {
            let Some((target, aumid, icon)) = target_of(&shortcut) else {
                continue;
            };
            // two shortcuts of one program would be two icons of one app: the first keeps it
            if out
                .iter()
                .any(|p| crate::dock::model::same_program(&p.target, &target))
            {
                continue;
            }
            out.push(Pinned {
                name: name_of(&shortcut),
                target,
                shortcut: Some(shortcut),
                aumid,
                icon,
            });
        }
    }
    out
}

/// A shortcut's name: its file name without `.lnk`. Pure.
pub fn name_of(shortcut: &Path) -> String {
    let text = shortcut.to_string_lossy();
    let file = text.rsplit(['\\', '/']).next().unwrap_or(text.as_ref());
    match file.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem.to_owned(),
        _ => file.to_owned(),
    }
}

/// The program a shortcut starts, the AppUserModelID it names, and the picture it names, `None`
/// when it starts no file (a URL, a shell item) or cannot be read. The link is opened once for
/// all three: a launcher that draws the program's own picture wants the one the shortcut names,
/// which is often not the program's file (an installer's logo, a DLL's resource).
pub fn target_of(shortcut: &Path) -> Option<(PathBuf, Option<String>, Option<(PathBuf, i32)>)> {
    // SAFETY: COM is started on this thread by `pinned`, and ShellLink is a built-in Windows
    // component, not a third-party extension.
    let link: IShellLinkW =
        unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }.ok()?;
    let file: IPersistFile = link.cast().ok()?;
    let path_w = atheer_core::wide(shortcut.as_os_str());
    // SAFETY: a COM call on the link; path_w is NUL-terminated and outlives it.
    unsafe { file.Load(PCWSTR(path_w.as_ptr()), STGM_READ) }.ok()?;
    let mut buf = vec![0u16; 32_768];
    // SAFETY: a COM call on the link; the buffer is writable for its whole length, and no find
    // data is asked for (flags 0: the long path, environment variables expanded).
    unsafe { link.GetPath(&mut buf, std::ptr::null_mut(), 0) }.ok()?;
    let len = buf.iter().position(|&c| c == 0)?;
    if len == 0 {
        return None;
    }
    let target = PathBuf::from(String::from_utf16_lossy(&buf[..len]));
    let aumid = crate::windows::app_id::id_of_link(&link);
    Some((target, aumid, icon_of_link(&link)))
}

/// The picture a shortcut names (`IShellLinkW::GetIconLocation`): the file and the index in it.
/// It is what the taskbar draws for the pin, and it is often not the program itself — a DLL's
/// resource, or the logo an installer put next to the app — which is why a pin's icon read from
/// the program's own file came out as a blank page. `None` when the shortcut names none (the
/// program's own icon is used then).
fn icon_of_link(link: &IShellLinkW) -> Option<(PathBuf, i32)> {
    let mut buf = vec![0u16; 1024];
    let mut index = 0i32;
    // SAFETY: a COM call on the link; the buffer is writable for its whole length and `index` is
    // a valid out pointer.
    unsafe { link.GetIconLocation(&mut buf, &raw mut index) }.ok()?;
    let len = buf.iter().position(|&c| c == 0)?;
    if len == 0 {
        return None;
    }
    Some((PathBuf::from(String::from_utf16_lossy(&buf[..len])), index))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shortcut_is_named_without_its_extension() {
        assert_eq!(name_of(Path::new("C:\\Pins\\Files.lnk")), "Files");
        assert_eq!(name_of(Path::new("C:\\Pins\\A folder\\Notes.lnk")), "Notes");
        assert_eq!(name_of(Path::new("C:\\Pins\\NoExtension")), "NoExtension");
    }
}
