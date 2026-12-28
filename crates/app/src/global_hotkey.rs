// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The keys that work in every program (#293): Settings › Keyboard shortcuts › "Bring Atheer forward
//! and search this PC", and «فوق الكل». Each one is registered with the system once the user has a
//! key for it, and pressing it runs that command wherever the focus is.
//!
//! The keys are stored like every shortcut (`Settings::shortcuts`, by the command's id);
//! `commands.rs` doesn't bind them in the key map, since they aren't for Atheer's own windows. This
//! module keeps the registrations in step with the setting, and remembers why a key could not be
//! registered for the settings row to say so.
//!
//! The system part (`platform/hotkey.rs`) sleeps until the key is pressed, so an idle hotkey costs
//! nothing.

use std::any::Any;
use std::rc::Rc;

use gpui::{App, Entity};

use crate::platform::hotkey::{Chord, HotkeyError};
use crate::settings::SettingsStore;

/// The command that brings Atheer forward and searches (#293).
pub(crate) const COMMAND_ID: &str = "global_search";

/// The command that keeps the window in front above the others (`always_on_top.rs`).
pub(crate) const ALWAYS_ON_TOP_ID: &str = "always_on_top";

/// A command whose key works in every program, and the key it starts with.
struct Global {
    /// The command in `commands.rs`.
    id: &'static str,
    /// The key it is registered with until the user records one of their own.
    default: &'static str,
}

/// The commands that work in every program.
///
/// The search key is Ctrl+Shift+Space, the shape of the system's own search key (Win+S). Ctrl+Space
/// is left alone — it is the input method's in most setups — and the file list's Shift+Space
/// preview is a key of Atheer's windows, not a global one, so the two never meet. «فوق الكل» starts
/// on Ctrl+Win+T, the key it had while it was fixed. A key another program holds fails to
/// register, and the settings row says so instead of taking it.
const GLOBALS: &[Global] = &[
    Global {
        id: COMMAND_ID,
        default: "ctrl-shift-space",
    },
    Global {
        id: ALWAYS_ON_TOP_ID,
        default: "ctrl-win-t",
    },
];

/// What registers a key with the system: [`SystemBackend`], or a fake in tests. The value it
/// returns gives the key back when dropped.
pub(crate) trait Backend {
    fn register(
        &self,
        chord: &Chord,
        presses: flume::Sender<()>,
    ) -> Result<Box<dyn Any>, HotkeyError>;
}

/// The operating system's global keys.
pub(crate) struct SystemBackend;

impl Backend for SystemBackend {
    #[cfg(windows)]
    fn register(
        &self,
        chord: &Chord,
        presses: flume::Sender<()>,
    ) -> Result<Box<dyn Any>, HotkeyError> {
        crate::platform::hotkey::register(chord, presses).map(|r| Box::new(r) as Box<dyn Any>)
    }

    #[cfg(not(windows))]
    fn register(&self, _: &Chord, _: flume::Sender<()>) -> Result<Box<dyn Any>, HotkeyError> {
        Err(HotkeyError::Unsupported)
    }
}

/// One command's key: the spelling it was registered with, the registration that holds it, and why
/// the key that was asked for isn't the one registered.
#[derive(Default)]
struct Key {
    chord: Option<String>,
    registration: Option<Box<dyn Any>>,
    failed: Option<(String, HotkeyError)>,
}

/// The keys registered now, by command, and why a key that was asked for isn't. Changed through
/// `cx.global_mut`, which tells the settings page that draws them.
#[derive(Default)]
pub(crate) struct State {
    keys: Vec<(&'static str, Key)>,
}

impl State {
    /// `id`'s key, made empty the first time it is asked about.
    fn of(&mut self, id: &'static str) -> &mut Key {
        if let Some(at) = self.keys.iter().position(|(have, _)| *have == id) {
            return &mut self.keys[at].1;
        }
        self.keys.push((id, Key::default()));
        &mut self.keys.last_mut().expect("just pushed").1
    }

    fn get(&self, id: &str) -> Option<&Key> {
        self.keys
            .iter()
            .find(|(have, _)| *have == id)
            .map(|(_, key)| key)
    }
}

impl gpui::Global for State {}

/// The key `command` starts with, for the settings row to show and for `commands::keys_of`: a
/// global command keeps no key of its own, since the key map never binds it.
pub(crate) fn default_key(command: &str) -> Option<&'static str> {
    GLOBALS
        .iter()
        .find(|global| global.id == command)
        .map(|global| global.default)
}

/// Why `chord` (a stored spelling) is not registered for `command`, when it was asked for and
/// failed.
pub(crate) fn failure(command: &str, chord: &str, cx: &App) -> Option<HotkeyError> {
    let state = cx.try_global::<State>()?;
    state
        .get(command)?
        .failed
        .as_ref()
        .filter(|(failed, _)| failed == chord)
        .map(|(_, err)| err.clone())
}

/// Keeps the registrations in step with the shortcut setting. Each press runs `on_press` with the
/// command whose key it was. Once per process, UI thread.
pub(crate) fn follow(
    store: &Entity<SettingsStore>,
    backend: Rc<dyn Backend>,
    on_press: impl Fn(&'static str, &mut App) + 'static,
    cx: &mut App,
) {
    let on_press = Rc::new(on_press);
    let mut presses = Vec::with_capacity(GLOBALS.len());
    for command in GLOBALS {
        let (tx, rx) = flume::bounded::<()>(4);
        presses.push((command.id, tx));
        let on_press = Rc::clone(&on_press);
        let id = command.id;
        cx.spawn(async move |cx| {
            while rx.recv_async().await.is_ok() {
                cx.update(|cx| on_press(id, cx));
            }
        })
        .detach();
    }
    cx.set_global(State::default());
    // Gives the keys back before Atheer quits, rather than leaving them to the process's end.
    cx.on_app_quit(|cx| {
        if cx.has_global::<State>() {
            for (_, key) in &mut cx.global_mut::<State>().keys {
                key.registration = None;
            }
        }
        async {}
    })
    .detach();
    let follow_setting = move |store: &Entity<SettingsStore>, cx: &mut App| {
        sync(store, &*backend, &presses, cx);
    };
    follow_setting(store, cx);
    cx.observe(store, move |store, cx| follow_setting(&store, cx))
        .detach();
}

/// Registers, replaces or gives back each command's key to match the setting.
fn sync(
    store: &Entity<SettingsStore>,
    backend: &dyn Backend,
    presses: &[(&'static str, flume::Sender<()>)],
    cx: &mut App,
) {
    // The key each command should have now: the user's, or the default; none when the user took
    // every key away, which is what the "×" of the last one means.
    let wanted: Vec<Option<String>> = {
        let settings = &store.read(cx).settings;
        GLOBALS
            .iter()
            .map(|command| {
                let keys = crate::commands::find(command.id)
                    .map(|found| crate::commands::keys_of(found, &settings.shortcuts))
                    .unwrap_or_default();
                keys.first().and_then(|key| crate::commands::canonical(key))
            })
            .collect()
    };
    for (command, wanted) in GLOBALS.iter().zip(wanted) {
        if cx.global_mut::<State>().of(command.id).chord == wanted {
            continue;
        }
        // The old key goes first: the new one may be a change of its modifiers only.
        {
            let key = cx.global_mut::<State>().of(command.id);
            key.registration = None;
            key.failed = None;
            key.chord.clone_from(&wanted);
        }
        let Some(wanted) = wanted else {
            continue;
        };
        let Some((_, presses)) = presses.iter().find(|(id, _)| *id == command.id) else {
            continue;
        };
        let result = Chord::parse(&wanted)
            .filter(Chord::has_command_modifier)
            .ok_or(HotkeyError::Unsupported)
            .and_then(|chord| backend.register(&chord, presses.clone()));
        let key = cx.global_mut::<State>().of(command.id);
        match result {
            Ok(registration) => {
                log::info!("global hotkey: {wanted} registered for {}", command.id);
                key.registration = Some(registration);
            }
            Err(err) => {
                log::warn!(
                    "global hotkey: {wanted} for {} not registered: {err}",
                    command.id
                );
                key.failed = Some((wanted, err));
            }
        }
    }
    // `global_mut` tells the settings page, which says why when a key isn't registered
    // (`redraw::Stores::HOTKEY`).
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use gpui::TestAppContext;

    use super::*;

    /// What the fake system was asked for, and the channel to send a press on for each key.
    #[derive(Default)]
    struct Fake {
        taken: RefCell<Vec<String>>,
        live: Rc<RefCell<Vec<String>>>,
        presses: RefCell<HashMap<String, flume::Sender<()>>>,
    }

    /// Dropping it gives the fake key back.
    struct Held {
        live: Rc<RefCell<Vec<String>>>,
        key: String,
    }

    impl Drop for Held {
        fn drop(&mut self) {
            self.live.borrow_mut().retain(|k| *k != self.key);
        }
    }

    impl Backend for Rc<Fake> {
        fn register(
            &self,
            chord: &Chord,
            presses: flume::Sender<()>,
        ) -> Result<Box<dyn Any>, HotkeyError> {
            let key = format!("{}{}", u8::from(chord.ctrl), chord.key);
            if self.taken.borrow().contains(&key) {
                return Err(HotkeyError::Taken);
            }
            self.live.borrow_mut().push(key.clone());
            self.presses.borrow_mut().insert(key.clone(), presses);
            Ok(Box::new(Held {
                live: Rc::clone(&self.live),
                key,
            }))
        }
    }

    fn set_key(command: &str, key: Option<&str>, cx: &mut TestAppContext) {
        let command = command.to_owned();
        cx.update(|cx| {
            SettingsStore::global(cx).update(cx, |store, cx| {
                store.update(
                    |s| match key {
                        Some(key) => {
                            s.shortcuts.insert(command, vec![key.to_owned()]);
                        }
                        None => {
                            s.shortcuts.remove(&command);
                        }
                    },
                    cx,
                );
            });
        });
        cx.run_until_parked();
    }

    /// Every key of `command` taken away, the way the settings page's "×" does it.
    fn clear_key(command: &str, cx: &mut TestAppContext) {
        let command = command.to_owned();
        cx.update(|cx| {
            SettingsStore::global(cx).update(cx, |store, cx| {
                store.update(
                    |s| {
                        s.shortcuts.insert(command, Vec::new());
                    },
                    cx,
                );
            });
        });
        cx.run_until_parked();
    }

    /// The fake system, and the commands whose keys were pressed.
    fn start(cx: &mut TestAppContext) -> (Rc<Fake>, Rc<RefCell<Vec<&'static str>>>) {
        let fake = Rc::new(Fake::default());
        let pressed = Rc::new(RefCell::new(Vec::new()));
        cx.update(|cx| {
            let store = SettingsStore::init(None, cx);
            let counted = Rc::clone(&pressed);
            follow(
                &store,
                Rc::new(Rc::clone(&fake)),
                move |command, _| counted.borrow_mut().push(command),
                cx,
            );
        });
        (fake, pressed)
    }

    #[gpui::test]
    fn each_command_is_registered_with_its_default(cx: &mut TestAppContext) {
        let (fake, _) = start(cx);
        assert_eq!(
            *fake.live.borrow(),
            ["1space", "1t"],
            "the search key, then «فوق الكل»"
        );
    }

    #[gpui::test]
    fn another_key_replaces_one_command_s_default(cx: &mut TestAppContext) {
        let (fake, _) = start(cx);
        set_key(ALWAYS_ON_TOP_ID, Some("ctrl-alt-f"), cx);
        assert_eq!(*fake.live.borrow(), ["1space", "1f"]);
        // Another key replaces it, and clearing gives the default back, as the search key does.
        set_key(ALWAYS_ON_TOP_ID, Some("ctrl-alt-g"), cx);
        assert_eq!(*fake.live.borrow(), ["1space", "1g"]);
        // Clearing takes the key away rather than putting the default back.
        clear_key(ALWAYS_ON_TOP_ID, cx);
        assert_eq!(*fake.live.borrow(), ["1space"]);
    }

    #[gpui::test]
    fn a_press_runs_the_command_whose_key_it_was(cx: &mut TestAppContext) {
        let (fake, pressed) = start(cx);
        set_key(ALWAYS_ON_TOP_ID, Some("ctrl-alt-f"), cx);
        let sender = fake
            .presses
            .borrow()
            .get("1f")
            .cloned()
            .expect("the key is registered");
        sender.send(()).unwrap();
        cx.run_until_parked();
        assert_eq!(*pressed.borrow(), [ALWAYS_ON_TOP_ID]);
    }

    #[gpui::test]
    fn a_key_another_program_has_is_reported_and_not_kept(cx: &mut TestAppContext) {
        let (fake, _) = start(cx);
        fake.taken.borrow_mut().push("1f".to_owned());
        set_key(ALWAYS_ON_TOP_ID, Some("ctrl-alt-f"), cx);
        assert!(!fake.live.borrow().contains(&"1f".to_owned()));
        cx.update(|cx| {
            assert_eq!(
                failure(ALWAYS_ON_TOP_ID, "ctrl-alt-f", cx),
                Some(HotkeyError::Taken)
            );
            assert_eq!(
                failure(ALWAYS_ON_TOP_ID, "ctrl-alt-g", cx),
                None,
                "only the key that failed"
            );
            assert_eq!(
                failure(COMMAND_ID, "ctrl-alt-f", cx),
                None,
                "another command's key is not this one's failure"
            );
        });
        // A key that works clears the message.
        set_key(ALWAYS_ON_TOP_ID, Some("ctrl-alt-g"), cx);
        cx.update(|cx| assert_eq!(failure(ALWAYS_ON_TOP_ID, "ctrl-alt-f", cx), None));
        assert!(fake.live.borrow().contains(&"1g".to_owned()));
    }

    #[gpui::test]
    fn a_key_without_control_alt_or_win_is_refused(cx: &mut TestAppContext) {
        let (fake, _) = start(cx);
        set_key(ALWAYS_ON_TOP_ID, Some("shift-f"), cx);
        assert!(!fake.live.borrow().contains(&"1f".to_owned()));
        cx.update(|cx| {
            assert_eq!(
                failure(ALWAYS_ON_TOP_ID, "shift-f", cx),
                Some(HotkeyError::Unsupported)
            );
        });
    }
}
