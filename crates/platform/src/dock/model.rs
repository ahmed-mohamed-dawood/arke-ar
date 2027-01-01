// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.
// Taken from rustyfiles (MIT), crates/rf-win/src/dock/model.rs, commit 6598638280356b5477dfdb42015b336fca84b72e

//! The dock's row: the apps pinned to it and the windows that are open, merged into one item per
//! app, and what a click on an item does. All of it takes plain data and returns plain data, so
//! the decisions are tested without a window, a shell or a screen.
//!
//! rustyfiles' `model` does the same for a dock that also reads the taskbar's own pins, the tray
//! and the places; this is the part the first phase needs. A pinned app comes first, in the order
//! the pins have, and the windows of that app gather under it. An app with windows open but no pin
//! follows, so nothing that is running is missing from the dock.

use std::path::PathBuf;

/// An app pinned to the dock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pinned {
    /// What the item is called: the pin's name without its extension, unless the running
    /// window has a title of its own.
    pub name: String,
    /// The program the pin starts.
    pub target: PathBuf,
    /// The shortcut Windows keeps the pin as, when it is one: starting it goes through the
    /// shortcut, which is what carries the pin's arguments and its working folder.
    pub shortcut: Option<PathBuf>,
    /// The AppUserModelID the pin names: what Windows itself groups a taskbar button by, and the
    /// only thing that ties a Store app's shortcut to the window it opens.
    pub aumid: Option<String>,
    /// The picture the shortcut itself names (`IShellLinkW::GetIconLocation`), as the file and the
    /// index in it: what the taskbar draws, and often a file other than the program (a DLL's
    /// resource, the logo the app installed). `None` when the shortcut names none.
    pub icon: Option<(PathBuf, i32)>,
}

/// A window that is open now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Running {
    /// The window's handle.
    pub window: isize,
    /// Its title.
    pub title: String,
    /// The program it belongs to, `None` when it cannot be read.
    pub exe: Option<PathBuf>,
    /// The AppUserModelID the window carries, read only where a program's path left the question
    /// open: the window's store is COM, and the row is read every couple of seconds.
    pub aumid: Option<String>,
}

/// One icon of the dock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// What the icon is called.
    pub name: String,
    /// The program the icon starts.
    pub target: Option<PathBuf>,
    /// Its shortcut, when it was pinned from one.
    pub shortcut: Option<PathBuf>,
    /// The picture the pin's shortcut names, as the file and the index in it: the one the taskbar
    /// draws for the pin.
    pub icon: Option<(PathBuf, i32)>,
    /// The app's open windows, in the order they were found.
    pub windows: Vec<isize>,
    /// Whether the app is pinned (an app that is only running is not).
    pub pinned: bool,
}

impl Item {
    /// Whether the app has a window open.
    pub fn is_running(&self) -> bool {
        !self.windows.is_empty()
    }
}

/// What a click on an item asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Click {
    /// Bring this window forward.
    Activate(isize),
    /// The app is in front already: put it away, every window of it, as the taskbar does.
    Minimize,
    /// Start the app (a pin with nothing open).
    Launch {
        /// The program to start.
        target: PathBuf,
        /// The shortcut to start instead, when there is one.
        shortcut: Option<PathBuf>,
    },
    /// Nothing to do: an item with neither a window to raise nor a program to start.
    Nothing,
}

/// What tells one app from another: the AppUserModelID Windows groups by, and the program's path.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppKey {
    /// The AppUserModelID, of a pin's shortcut or of a window.
    pub aumid: Option<String>,
    /// The program's path.
    pub exe: Option<PathBuf>,
}

impl Pinned {
    /// The pin as an app to compare.
    pub fn key(&self) -> AppKey {
        AppKey {
            aumid: self.aumid.clone(),
            exe: Some(self.target.clone()),
        }
    }
}

impl Running {
    /// The window as an app to compare.
    pub fn key(&self) -> AppKey {
        AppKey {
            aumid: self.aumid.clone(),
            exe: self.exe.clone(),
        }
    }
}

/// Whether a window belongs to a pinned app. The AppUserModelID decides when both have one, as on
/// the taskbar: two windows with the same ID are one app however different their programs are (a
/// Store app's frame is `ApplicationFrameHost.exe`), and two with different IDs are two apps
/// however alike their paths are. With an ID on one side only there is nothing to compare, and the
/// program's path decides. Pure.
pub fn same_app(pin: &AppKey, window: &AppKey) -> bool {
    match (&pin.aumid, &window.aumid) {
        (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
        _ => match (&pin.exe, &window.exe) {
            (Some(a), Some(b)) => same_program(a, b),
            _ => false,
        },
    }
}

/// Whether two paths name the same program: the same text, ignoring case (`C:\a\B.exe` and
/// `c:\A\b.exe` are one program on Windows), or the same program once each is put in the one
/// shape the two sides can meet in ([`comparable`]).
pub fn same_program(a: &std::path::Path, b: &std::path::Path) -> bool {
    if a.as_os_str().eq_ignore_ascii_case(b.as_os_str()) {
        return true;
    }
    comparable(a)
        .as_os_str()
        .eq_ignore_ascii_case(comparable(b).as_os_str())
}

/// A path in the shape two sides of a comparison meet in: without the `\\?\` (or `\\?\UNC\`)
/// prefix the system's own long-path calls answer with, and with an 8.3 name (`PROGRA~1`) widened
/// to the long one.
///
/// The two sides come from different calls — a shortcut's `GetPath` and a window's own image name —
/// and each answers in its own shape, so a pinned app whose program is `C:\Program Files\…` and
/// whose window says `C:\PROGRA~1\…` were two apps and neither was ever marked as running. The
/// widening is asked of the system once per path and remembered: this runs on every refresh, and a
/// path is not worth a disk read sixty times a second.
fn comparable(path: &std::path::Path) -> std::borrow::Cow<'_, std::path::Path> {
    use std::borrow::Cow;
    let text = path.to_string_lossy();
    let plain = if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        // a share: the prefix comes off and the two leading slashes go back on
        Cow::Owned(std::path::PathBuf::from(format!(r"\\{rest}")))
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        Cow::Owned(std::path::PathBuf::from(rest))
    } else {
        Cow::Borrowed(path)
    };
    if !plain.to_string_lossy().contains('~') {
        return plain;
    }
    match long_path(&plain) {
        Some(long) => Cow::Owned(long),
        None => plain,
    }
}

/// The long form of a path with an 8.3 name in it, asked of the system once and kept. `None` when
/// the system cannot widen it (the path is not there any more), and on a system that has no 8.3
/// names to widen.
#[cfg(windows)]
fn long_path(path: &std::path::Path) -> Option<std::path::PathBuf> {
    use std::collections::HashMap;
    use std::sync::{LazyLock, Mutex};
    use windows::Win32::Storage::FileSystem::GetLongPathNameW;
    use windows::core::PCWSTR;

    static KNOWN: LazyLock<Mutex<HashMap<std::path::PathBuf, std::path::PathBuf>>> =
        LazyLock::new(Default::default);
    let key = path.to_path_buf();
    if let Some(long) = KNOWN.lock().ok().and_then(|known| known.get(&key).cloned()) {
        return Some(long);
    }
    let short = atheer_core::wide(key.as_os_str());
    let mut buf = vec![0u16; 32_768];
    // SAFETY: a system call on a NUL-terminated path, writing into a buffer that is writable for
    // its whole length. It answers the length it needs, or zero when it cannot widen the path.
    let len =
        unsafe { GetLongPathNameW(PCWSTR(short.as_ptr()), Some(buf.as_mut_slice())) } as usize;
    if len == 0 || len > buf.len() {
        return None;
    }
    let long = std::path::PathBuf::from(String::from_utf16_lossy(&buf[..len]));
    if let Ok(mut known) = KNOWN.lock() {
        known.insert(key, long.clone());
    }
    Some(long)
}

/// There are no 8.3 names to widen here: a path is what it says it is.
#[cfg(not(windows))]
fn long_path(_: &std::path::Path) -> Option<std::path::PathBuf> {
    None
}

/// The row: the pins in their order, each with the windows of its app, then the apps with windows
/// that no pin claims, in the order they were found. Pure.
pub fn merge(pins: &[Pinned], running: &[Running]) -> Vec<Item> {
    let mut items: Vec<Item> = Vec::with_capacity(pins.len() + running.len());
    // What each item is, for the next window to be compared with: a pin's key, or the key of the
    // first window of an app that has no pin.
    let mut keys: Vec<AppKey> = Vec::with_capacity(pins.len() + running.len());
    for pin in pins {
        let key = pin.key();
        // two pins of one app would be two icons of it: the first keeps it
        if keys.iter().any(|have| same_app(have, &key)) {
            continue;
        }
        items.push(Item {
            name: pin.name.clone(),
            target: Some(pin.target.clone()),
            shortcut: pin.shortcut.clone(),
            icon: pin.icon.clone(),
            windows: Vec::new(),
            pinned: true,
        });
        keys.push(key);
    }
    for window in running {
        let key = window.key();
        match keys.iter().position(|have| same_app(have, &key)) {
            Some(ix) => items[ix].windows.push(window.window),
            None => {
                // a window whose program cannot be read is still something the user can go back
                // to: it gets an item of its own rather than being dropped
                let name = match &window.exe {
                    Some(exe) => name_of(exe),
                    None => window.title.clone(),
                };
                items.push(Item {
                    name,
                    target: window.exe.clone(),
                    shortcut: None,
                    icon: None,
                    windows: vec![window.window],
                    pinned: false,
                });
                keys.push(key);
            }
        }
    }
    // Windows were read and not one of them met a pin: the row is built and the apps are on the
    // screen, so what did not meet is written down — the pins' AppUserModelIDs and programs beside
    // the windows' — and a report from a machine this cannot be run on says which side of the
    // comparison is the one that differs. Quiet when there is nothing to say, which is most runs.
    let claimed = items
        .iter()
        .filter(|item| item.pinned && !item.windows.is_empty())
        .count();
    if !running.is_empty() && !pins.is_empty() && claimed == 0 {
        for pin in pins {
            log::warn!(
                "dock: pin {:?} aumid {:?} path {:?}",
                pin.name,
                pin.aumid,
                pin.target
            );
        }
        for window in running {
            log::warn!(
                "dock: win {:?} aumid {:?} path {:?}",
                window.title,
                window.aumid,
                window.exe
            );
        }
    }
    items
}

/// The row in the order the user dragged it into: the apps `saved` names come first, in that
/// order, and the ones it does not name follow in the order they came in — a program opened since
/// the order was written is not dropped from the row, and an app that is gone does not leave a
/// hole. A name is the program's path, which is what the dock already keeps an icon under. Pure.
pub fn ordered(items: Vec<Item>, saved: &[String]) -> Vec<Item> {
    if saved.is_empty() {
        return items;
    }
    let rank = |item: &Item| -> Option<usize> {
        let path = item.target.as_ref()?.display().to_string();
        saved.iter().position(|key| key.eq_ignore_ascii_case(&path))
    };
    let (mut known, rest): (Vec<Item>, Vec<Item>) =
        items.into_iter().partition(|item| rank(item).is_some());
    known.sort_by_key(|item| rank(item));
    known.extend(rest);
    known
}

/// What an item with no pin of its own is called: its program's name without the extension.
///
/// Both separators are split on, so a Windows path is read the same on every system the tests run
/// on (the dock itself is Windows-only, but this is pure and tested everywhere).
fn name_of(exe: &std::path::Path) -> String {
    let text = exe.to_string_lossy();
    let file = text.rsplit(['\\', '/']).next().unwrap_or(text.as_ref());
    match file.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem.to_owned(),
        _ => file.to_owned(),
    }
}

/// What a click on `item` does, given the window in front (`None`: no window of Atheer's is in
/// front, or nothing is). An app in front is put away; an app behind comes forward; a pin with
/// nothing open starts. Pure.
pub fn click(item: &Item, foreground: Option<isize>) -> Click {
    if let Some(&window) = item.windows.first() {
        let in_front = foreground.is_some_and(|front| item.windows.contains(&front));
        return if in_front {
            Click::Minimize
        } else {
            Click::Activate(window)
        };
    }
    match &item.target {
        Some(target) => Click::Launch {
            target: target.clone(),
            shortcut: item.shortcut.clone(),
        },
        None => Click::Nothing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pin(name: &str, exe: &str) -> Pinned {
        Pinned {
            name: name.to_owned(),
            target: PathBuf::from(exe),
            shortcut: Some(PathBuf::from(format!("{name}.lnk"))),
            aumid: None,
            icon: None,
        }
    }

    fn running(window: isize, exe: &str) -> Running {
        Running {
            window,
            title: format!("{exe} - a window"),
            exe: Some(PathBuf::from(exe)),
            aumid: None,
        }
    }

    #[test]
    fn an_empty_row_has_no_icons() {
        assert!(
            merge(&[], &[]).is_empty(),
            "nothing pinned and nothing open: no icons at all"
        );
    }

    #[test]
    fn two_windows_of_one_app_are_one_icon_holding_both() {
        let windows = [
            running(21, "C:\\Apps\\Files.exe"),
            running(22, "c:\\apps\\files.exe"),
        ];
        let items = merge(&[], &windows);
        assert_eq!(items.len(), 1, "one program, one icon");
        assert_eq!(items[0].windows, vec![21, 22]);
        // a click raises the first window, and with either of them in front it puts the app away
        assert_eq!(click(&items[0], None), Click::Activate(21));
        assert_eq!(
            click(&items[0], Some(22)),
            Click::Minimize,
            "the second window in front is still the app in front"
        );
        assert_eq!(
            click(&items[0], Some(99)),
            Click::Activate(21),
            "another app in front"
        );
    }

    #[test]
    fn a_pin_and_a_window_of_another_program_keep_their_own_icons() {
        let pins = [pin("Files", "C:\\Apps\\Files.exe")];
        let items = merge(&pins, &[running(31, "C:\\Apps\\Notes.exe")]);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].name, "Files");
        assert_eq!(items[1].name, "Notes");
        assert!(items[0].windows.is_empty() && items[1].windows == vec![31]);
    }

    #[test]
    fn the_pins_come_first_in_their_order_and_their_windows_gather_under_them() {
        let pins = [
            pin("Files", "C:\\Apps\\Files.exe"),
            pin("Notes", "C:\\Apps\\Notes.exe"),
        ];
        let windows = [
            running(10, "c:\\apps\\NOTES.exe"),
            running(11, "C:\\Other\\Paint.exe"),
        ];
        let items = merge(&pins, &windows);
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].name, "Files");
        assert!(items[0].pinned && !items[0].is_running());
        assert_eq!(items[1].name, "Notes");
        assert_eq!(
            items[1].windows,
            vec![10],
            "a window joins its pin whatever the case of its path"
        );
        assert_eq!(
            items[2].name, "Paint",
            "an app with no pin follows, named by its program"
        );
        assert!(!items[2].pinned);
    }

    #[test]
    fn two_pins_of_one_program_are_one_icon() {
        let pins = [
            pin("Files", "C:\\Apps\\Files.exe"),
            pin("Files again", "c:\\apps\\files.exe"),
        ];
        let items = merge(&pins, &[]);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, "Files");
    }

    #[test]
    fn a_window_whose_program_cannot_be_read_is_still_an_icon() {
        let windows = [Running {
            window: 7,
            title: "A window".to_owned(),
            exe: None,
            aumid: None,
        }];
        let items = merge(&[], &windows);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, "A window");
        assert_eq!(items[0].windows, vec![7]);
    }

    #[test]
    fn a_click_raises_the_app_behind_and_puts_away_the_one_in_front() {
        let pins = [pin("Files", "C:\\Apps\\Files.exe")];
        let items = merge(&pins, &[running(10, "C:\\Apps\\Files.exe")]);
        let files = &items[0];
        assert_eq!(click(files, None), Click::Activate(10));
        assert_eq!(
            click(files, Some(99)),
            Click::Activate(10),
            "another app is in front"
        );
        assert_eq!(
            click(files, Some(10)),
            Click::Minimize,
            "the app in front goes away"
        );
    }

    #[test]
    fn a_pin_with_nothing_open_starts_through_its_shortcut() {
        let pins = [pin("Files", "C:\\Apps\\Files.exe")];
        let items = merge(&pins, &[]);
        assert_eq!(
            click(&items[0], None),
            Click::Launch {
                target: PathBuf::from("C:\\Apps\\Files.exe"),
                shortcut: Some(PathBuf::from("Files.lnk"))
            }
        );
        // a running app with no program to start does nothing
        let orphans = merge(
            &[],
            &[Running {
                window: 7,
                title: "A window".to_owned(),
                exe: None,
                aumid: None,
            }],
        );
        assert_eq!(
            click(&orphans[0], None),
            Click::Activate(7),
            "its window can still be raised"
        );
        assert_eq!(click(&orphans[0], Some(7)), Click::Minimize);
    }

    /// The two shapes the system answers a program's path in are one program.
    #[test]
    fn a_long_path_prefix_is_not_another_program() {
        assert!(same_program(
            std::path::Path::new(r"\\?\C:\Program Files\App\app.exe"),
            std::path::Path::new(r"C:\Program Files\App\app.exe"),
        ));
        assert!(same_program(
            std::path::Path::new(r"\\?\UNC\server\share\app.exe"),
            std::path::Path::new(r"\\server\share\app.exe"),
        ));
    }

    /// An 8.3 name is the program it stands for, as the system widens it.
    #[cfg(windows)]
    #[test]
    fn a_short_name_is_the_program_it_stands_for() {
        assert!(same_program(
            std::path::Path::new(r"C:\PROGRA~1"),
            std::path::Path::new(r"C:\Program Files"),
        ));
    }

    /// Two programs that are not one stay two, however the comparison is made.
    #[test]
    fn two_programs_are_still_two() {
        assert!(!same_program(
            std::path::Path::new(r"C:\Program Files\App\app.exe"),
            std::path::Path::new(r"C:\Program Files\Other\app.exe"),
        ));
        assert!(!same_program(
            std::path::Path::new(r"\\?\C:\Program Files\App\app.exe"),
            std::path::Path::new(r"C:\Program Files\Other\app.exe"),
        ));
    }

    fn key(aumid: Option<&str>, exe: Option<&str>) -> AppKey {
        AppKey {
            aumid: aumid.map(str::to_owned),
            exe: exe.map(PathBuf::from),
        }
    }

    #[test]
    fn one_id_on_both_sides_is_one_app_whatever_the_programs() {
        // a Store app: the pin starts one stub, the window is another program with the same ID
        let pin = key(
            Some("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"),
            Some("C:\\Apps\\Spotify.exe"),
        );
        let window = key(
            Some("spotifyab.spotifymusic_zpdnekdrzrea0!spotify"),
            Some("C:\\Program Files\\WindowsApps\\Spotify\\Spotify.exe"),
        );
        assert!(
            same_app(&pin, &window),
            "the ID is the app, whatever the program"
        );
    }

    #[test]
    fn two_different_ids_are_two_apps_whatever_the_programs() {
        let pin = key(Some("App.One"), Some("C:\\Apps\\Same.exe"));
        let window = key(Some("App.Two"), Some("C:\\Apps\\Same.exe"));
        assert!(
            !same_app(&pin, &window),
            "two IDs, two apps, even from one program"
        );
    }

    #[test]
    fn the_same_program_is_one_app_when_only_one_side_has_an_id() {
        let pin = key(Some("App.One"), Some("C:\\Apps\\Files.exe"));
        let window = key(None, Some("c:\\apps\\files.exe"));
        assert!(
            same_app(&pin, &window),
            "nothing to compare but the program, which is the same"
        );
    }

    #[test]
    fn two_different_programs_stay_apart_when_only_one_side_has_an_id() {
        let pin = key(Some("App.One"), Some("C:\\Apps\\Files.exe"));
        let window = key(None, Some("C:\\Apps\\Notes.exe"));
        assert!(!same_app(&pin, &window));
    }

    #[test]
    fn two_empty_keys_are_not_one_app() {
        assert!(!same_app(&key(None, None), &key(None, None)));
        assert!(!same_app(&key(Some("App.One"), None), &key(None, None)));
    }

    #[test]
    fn the_row_keeps_the_order_it_was_dragged_into() {
        let pins = [
            Pinned {
                name: "One".to_owned(),
                target: PathBuf::from("C:\\Apps\\one.exe"),
                shortcut: None,
                aumid: None,
                icon: None,
            },
            Pinned {
                name: "Two".to_owned(),
                target: PathBuf::from("C:\\Apps\\two.exe"),
                shortcut: None,
                aumid: None,
                icon: None,
            },
            Pinned {
                name: "Three".to_owned(),
                target: PathBuf::from("C:\\Apps\\three.exe"),
                shortcut: None,
                aumid: None,
                icon: None,
            },
        ];
        let row = merge(&pins, &[]);
        // Two dragged in front of One, and a program that is not in the order at all.
        let saved = vec![
            "c:\\apps\\two.exe".to_owned(),
            "C:\\Apps\\one.exe".to_owned(),
        ];
        let mut row = ordered(row, &saved);
        assert_eq!(
            row.iter()
                .map(|item| item.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Two", "One", "Three"],
            "the saved order first, the rest after it"
        );
        // A name that is no longer open leaves no hole.
        row = ordered(row, &["C:\\Apps\\gone.exe".to_owned()]);
        assert_eq!(row.len(), 3);
        assert_eq!(row[0].name, "Two", "nothing to rank: the order as it came");
    }

    #[test]
    fn a_window_with_an_id_of_its_own_joins_the_pin_with_the_same_one() {
        // the frame host: the window's program matches no pin, but its ID does
        let pins = [Pinned {
            name: "Calculator".to_owned(),
            target: PathBuf::from("C:\\Windows\\SystemApps\\Calculator.exe"),
            shortcut: None,
            aumid: Some("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App".to_owned()),
            icon: None,
        }];
        let windows = [Running {
            window: 41,
            title: "Calculator".to_owned(),
            exe: Some(PathBuf::from(
                "C:\\Windows\\System32\\ApplicationFrameHost.exe",
            )),
            aumid: Some("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App".to_owned()),
        }];
        let items = merge(&pins, &windows);
        assert_eq!(items.len(), 1, "one app, one icon: {items:?}");
        assert!(items[0].pinned);
        assert_eq!(items[0].windows, vec![41]);
    }
}
