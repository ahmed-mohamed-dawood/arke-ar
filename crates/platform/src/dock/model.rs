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
    /// The app is in front already: put its window away.
    Minimize(isize),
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

/// Whether two paths name the same program: the same text, ignoring case (`C:\a\B.exe` and
/// `c:\A\b.exe` are one program on Windows). Pure.
pub fn same_program(a: &std::path::Path, b: &std::path::Path) -> bool {
    a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
}

/// The row: the pins in their order, each with the windows of its program, then the programs with
/// windows that no pin claims, in the order they were found. Pure.
pub fn merge(pins: &[Pinned], running: &[Running]) -> Vec<Item> {
    let mut items: Vec<Item> = Vec::with_capacity(pins.len() + running.len());
    for pin in pins {
        // two pins of one program would be two icons of one app: the first keeps it
        if items.iter().any(|i| {
            i.target
                .as_deref()
                .is_some_and(|t| same_program(t, &pin.target))
        }) {
            continue;
        }
        items.push(Item {
            name: pin.name.clone(),
            target: Some(pin.target.clone()),
            shortcut: pin.shortcut.clone(),
            windows: Vec::new(),
            pinned: true,
        });
    }
    for window in running {
        let Some(exe) = window.exe.as_deref() else {
            // a window whose program cannot be read is still something the user can go back to:
            // it gets an item of its own rather than being dropped
            items.push(Item {
                name: window.title.clone(),
                target: None,
                shortcut: None,
                windows: vec![window.window],
                pinned: false,
            });
            continue;
        };
        match items
            .iter_mut()
            .find(|i| i.target.as_deref().is_some_and(|t| same_program(t, exe)))
        {
            Some(item) => item.windows.push(window.window),
            None => items.push(Item {
                name: name_of(exe),
                target: Some(exe.to_path_buf()),
                shortcut: None,
                windows: vec![window.window],
                pinned: false,
            }),
        }
    }
    items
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

/// What a click on `item` does, given the window in front (`None`: no window of Arke's is in
/// front, or nothing is). An app in front is put away; an app behind comes forward; a pin with
/// nothing open starts. Pure.
pub fn click(item: &Item, foreground: Option<isize>) -> Click {
    if let Some(&window) = item.windows.first() {
        let in_front = foreground.is_some_and(|front| item.windows.contains(&front));
        return if in_front {
            Click::Minimize(window)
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
        }
    }

    fn running(window: isize, exe: &str) -> Running {
        Running {
            window,
            title: format!("{exe} - a window"),
            exe: Some(PathBuf::from(exe)),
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
            Click::Minimize(21),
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
            Click::Minimize(10),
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
            }],
        );
        assert_eq!(
            click(&orphans[0], None),
            Click::Activate(7),
            "its window can still be raised"
        );
        assert_eq!(click(&orphans[0], Some(7)), Click::Minimize(7));
    }
}
