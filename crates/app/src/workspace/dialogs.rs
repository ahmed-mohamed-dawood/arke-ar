// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The dialogs the window opens over its tabs: Atheer's own network sign-in and connect dialog, and
//! the password of an archive being extracted (#346) or looked into (#515), asked for one archive
//! after another when several want one (#407).

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{AppContext as _, Context, Entity, Focusable as _, Subscription, Window};

use super::Workspace;
use super::events::reopen_path_after_sign_in;
use crate::archive_password::{
    ArchivePasswordDialog, ArchivePasswordEvent, PasswordAsk, PasswordQuestion,
};
use crate::convert_dialog::{ConvertDialog, ConvertEvent};
use crate::duplicates::{DuplicatesDialog, DuplicatesEvent};
use crate::empty_folders::{EmptyFoldersDialog, EmptyFoldersEvent};
use crate::explorer::Explorer;
use crate::folder_limit::{FolderLimitDialog, FolderLimitEvent};
use crate::folder_stats::{FolderStatsDialog, FolderStatsEvent};
use crate::leftovers::{LeftoversDialog, LeftoversEvent};
use crate::motion::Leaving;
use crate::net_dialog::{NetDialog, NetDialogEvent, NetDialogKind};
use crate::settings::SettingsStore;

/// The window's dialogs: the network dialog and the archive password dialog while they are open,
/// and the archives waiting for theirs. Only this module opens and closes them; the window draws
/// them through [`Dialogs::net`] and [`Dialogs::archive_password`].
#[derive(Default)]
pub(super) struct Dialogs {
    /// Network login/connect dialog.
    net: Option<NetDialogSlot>,
    /// An archive's password, asked when extracting it (#346).
    archive_password: Option<ArchivePasswordSlot>,
    /// Further archives asking for their password while that dialog is open (several extracted
    /// at once, #407): asked one after another.
    password_waiting: Vec<Wanted>,
    /// A cancelled network dialog fading out (it draws itself leaving).
    net_closing: Option<Leaving<Entity<NetDialog>>>,
    /// A cancelled archive password dialog fading out.
    password_closing: Option<Leaving<Entity<ArchivePasswordDialog>>>,
    /// "Duplicate files": the files below the folders picked whose content is the same
    /// (`crate::duplicates`).
    duplicates: Option<DuplicatesSlot>,
    /// A cancelled "duplicate files" dialog fading out.
    duplicates_closing: Option<Leaving<Entity<DuplicatesDialog>>>,
    /// "Empty folders": the folders below one that hold nothing (`crate::empty_folders`).
    empty_folders: Option<EmptyFoldersSlot>,
    /// A cancelled "empty folders" dialog fading out.
    empty_folders_closing: Option<Leaving<Entity<EmptyFoldersDialog>>>,
    /// "Dead shortcuts and unfinished downloads" in one folder (`crate::leftovers`).
    leftovers: Option<LeftoversSlot>,
    /// A cancelled "leftovers" dialog fading out.
    leftovers_closing: Option<Leaving<Entity<LeftoversDialog>>>,
    /// "Folder structure": what is below one folder, counted on request (`crate::folder_stats`).
    folder_stats: Option<Entity<FolderStatsDialog>>,
    /// A cancelled "folder structure" dialog fading out.
    folder_stats_closing: Option<Leaving<Entity<FolderStatsDialog>>>,
    /// The open "folder structure" dialog's events.
    folder_stats_events: Option<Subscription>,
    /// A folder's size limit, being set or taken off (addition 12, `crate::folder_limit`).
    folder_limit: Option<Entity<FolderLimitDialog>>,
    /// The open limit dialog's events.
    folder_limit_events: Option<Subscription>,
    /// "Convert to…": the files picked, converted beside themselves (`crate::convert_dialog`).
    convert: Option<ConvertSlot>,
    /// A cancelled "convert" panel fading out.
    convert_closing: Option<Leaving<Entity<ConvertDialog>>>,
}

impl Dialogs {
    /// The network dialog to draw: the open one, or a cancelled one fading out.
    pub(super) fn net(&self) -> Option<Entity<NetDialog>> {
        self.net.as_ref().map_or_else(
            || self.net_closing.as_ref().map(|ghost| ghost.value.clone()),
            |slot| Some(slot.dialog.clone()),
        )
    }

    /// The "duplicate files" dialog to draw: the open one, or a cancelled one fading out.
    pub(super) fn duplicates(&self) -> Option<Entity<DuplicatesDialog>> {
        self.duplicates
            .as_ref()
            .map(|slot| slot.dialog.clone())
            .or_else(|| {
                self.duplicates_closing
                    .as_ref()
                    .map(|ghost| ghost.value.clone())
            })
    }

    /// The "empty folders" dialog to draw: the open one, or a cancelled one fading out.
    pub(super) fn empty_folders(&self) -> Option<Entity<EmptyFoldersDialog>> {
        self.empty_folders
            .as_ref()
            .map(|slot| slot.dialog.clone())
            .or_else(|| {
                self.empty_folders_closing
                    .as_ref()
                    .map(|ghost| ghost.value.clone())
            })
    }

    /// The folder limit dialog to draw.
    pub(super) fn folder_limit(&self) -> Option<Entity<FolderLimitDialog>> {
        self.folder_limit.clone()
    }

    /// The "convert" panel to draw: the open one, or a cancelled one fading out.
    pub(super) fn convert(&self) -> Option<Entity<ConvertDialog>> {
        self.convert
            .as_ref()
            .map(|slot| slot.dialog.clone())
            .or_else(|| {
                self.convert_closing
                    .as_ref()
                    .map(|ghost| ghost.value.clone())
            })
    }

    /// The "folder structure" dialog to draw: the open one, or a cancelled one fading out.
    pub(super) fn folder_stats(&self) -> Option<Entity<FolderStatsDialog>> {
        self.folder_stats.clone().or_else(|| {
            self.folder_stats_closing
                .as_ref()
                .map(|ghost| ghost.value.clone())
        })
    }

    /// The "dead shortcuts and unfinished downloads" dialog to draw: the open one, or a cancelled
    /// one fading out.
    pub(super) fn leftovers(&self) -> Option<Entity<LeftoversDialog>> {
        self.leftovers
            .as_ref()
            .map(|slot| slot.dialog.clone())
            .or_else(|| {
                self.leftovers_closing
                    .as_ref()
                    .map(|ghost| ghost.value.clone())
            })
    }

    /// The archive password dialog to draw: the open one, or a cancelled one fading out.
    pub(super) fn archive_password(&self) -> Option<Entity<ArchivePasswordDialog>> {
        self.archive_password.as_ref().map_or_else(
            || {
                self.password_closing
                    .as_ref()
                    .map(|ghost| ghost.value.clone())
            },
            |slot| Some(slot.dialog.clone()),
        )
    }
}

/// Open "duplicate files" dialog, and the pane whose folder it looks through.
struct DuplicatesSlot {
    dialog: Entity<DuplicatesDialog>,
    /// Where a file the user picks is shown.
    pane: Entity<Explorer>,
    _events: Subscription,
}

/// Open "empty folders" dialog, and the pane whose folder it looks through.
struct EmptyFoldersSlot {
    dialog: Entity<EmptyFoldersDialog>,
    /// Listed again when the folders that went were in it (or held it).
    pane: Entity<Explorer>,
    _events: Subscription,
}

/// Open "convert" panel.
struct ConvertSlot {
    dialog: Entity<ConvertDialog>,
    _events: Subscription,
}

/// Open "dead shortcuts and unfinished downloads" dialog, and that pane.
struct LeftoversSlot {
    dialog: Entity<LeftoversDialog>,
    /// Listed again when what went was in it.
    pane: Entity<Explorer>,
    _events: Subscription,
}

/// Open archive password dialog, and what wants the password.
struct ArchivePasswordSlot {
    dialog: Entity<ArchivePasswordDialog>,
    wanted: Wanted,
    _events: Subscription,
}

/// What wants an archive's password.
enum Wanted {
    /// A pane, to extract the archive with it.
    Extract(Entity<Explorer>, PasswordAsk),
    /// Something in the background, which waits for it.
    Answer(PasswordQuestion),
}

impl Wanted {
    /// The archive's name, and whether the last password was wrong.
    fn asks(&self) -> (String, bool) {
        match self {
            Self::Extract(_, ask) => {
                let name = ask.archive.file_name().map_or_else(
                    || ask.archive.display().to_string(),
                    |n| n.to_string_lossy().into_owned(),
                );
                (name, ask.wrong)
            }
            Self::Answer(question) => (question.name.clone(), question.wrong),
        }
    }
}

/// Open network dialog, plus the tab and path to reopen after a successful login.
struct NetDialogSlot {
    dialog: Entity<NetDialog>,
    after: Option<(Entity<Explorer>, PathBuf)>,
    _events: Subscription,
}

impl Workspace {
    /// Opens Atheer's network login/connect dialog.
    pub(crate) fn open_net_dialog(
        &mut self,
        kind: NetDialogKind,
        after: Option<(Entity<Explorer>, PathBuf)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shell = Arc::clone(&self.services.shell);
        let remotes = Arc::clone(&self.services.remotes);
        let dialog = cx.new(|cx| NetDialog::new(kind, shell, remotes, window, cx));
        let events = cx.subscribe_in(&dialog, window, Self::on_net_dialog);
        self.dialogs.net = Some(NetDialogSlot {
            dialog,
            after,
            _events: events,
        });
        cx.notify();
    }

    /// Asks for the password of the archive `view` is extracting; that pane then extracts with it.
    pub(super) fn ask_password(
        &mut self,
        view: &Entity<Explorer>,
        ask: &PasswordAsk,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.want_password(Wanted::Extract(view.clone(), ask.clone()), window, cx);
    }

    /// Asks for the password something in the background waits for. The dialog goes by itself when
    /// that stops waiting.
    pub(crate) fn answer_password(
        &mut self,
        question: PasswordQuestion,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.want_password(Wanted::Answer(question), window, cx);
    }

    fn want_password(&mut self, wanted: Wanted, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialogs.archive_password.is_some() {
            self.dialogs.password_waiting.push(wanted);
            return;
        }
        let (name, wrong) = wanted.asks();
        let extracts = matches!(wanted, Wanted::Extract(..));
        let dialog = cx.new(|cx| {
            let dialog = ArchivePasswordDialog::new(name, wrong, window, cx);
            if extracts {
                dialog
            } else {
                dialog.for_opening()
            }
        });
        if let Wanted::Answer(question) = &wanted {
            let (waiting, asked) = (question.waiting.clone(), dialog.clone());
            cx.spawn_in(window, async move |this, cx| {
                // Nothing is ever sent: it ends when the other side is gone.
                let _ = waiting.recv_async().await;
                let _ = this.update_in(cx, |this, window, cx| {
                    let open = this.dialogs.archive_password.as_ref();
                    if open.is_some_and(|slot| slot.dialog == asked) {
                        this.end_password(None, window, cx);
                    }
                });
            })
            .detach();
        }
        let events = cx.subscribe_in(&dialog, window, Self::on_archive_password);
        self.dialogs.archive_password = Some(ArchivePasswordSlot {
            dialog,
            wanted,
            _events: events,
        });
        cx.notify();
    }

    fn on_archive_password(
        &mut self,
        _: &Entity<ArchivePasswordDialog>,
        event: &ArchivePasswordEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let password = match event {
            ArchivePasswordEvent::Submit(password) => Some(password.clone()),
            ArchivePasswordEvent::Closed => None,
        };
        self.end_password(password, window, cx);
    }

    /// The question on screen is over, with this password or without one: the next one is asked.
    fn end_password(
        &mut self,
        password: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(slot) = self.dialogs.archive_password.take() else {
            return;
        };
        self.focus_active(window, cx);
        if password.is_none() {
            Leaving::start(
                self,
                slot.dialog,
                |this| &mut this.dialogs.password_closing,
                cx,
            );
        }
        match slot.wanted {
            Wanted::Extract(view, ask) => {
                if password.is_some() {
                    view.update(cx, |v, cx| v.extract_with(ask, password, cx));
                }
            }
            Wanted::Answer(question) => {
                let _ = question.reply.send(password);
            }
        }
        // Not for somebody who has stopped waiting meanwhile.
        self.dialogs.password_waiting.retain(|wanted| match wanted {
            Wanted::Extract(..) => true,
            Wanted::Answer(question) => !question.waiting.is_disconnected(),
        });
        if !self.dialogs.password_waiting.is_empty() {
            let next = self.dialogs.password_waiting.remove(0);
            self.want_password(next, window, cx);
        }
        cx.notify();
    }

    /// Asks for the password of `archive` as the active pane's extraction would.
    #[cfg(test)]
    pub(crate) fn ask_password_for_test(
        &mut self,
        archive: std::path::PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = self.active_view().clone();
        let ask = PasswordAsk {
            parent: archive
                .parent()
                .map_or_default(std::path::Path::to_path_buf),
            archive,
            here: false,
            wrong: false,
            as_admin: false,
        };
        self.ask_password(&view, &ask, window, cx);
    }

    #[cfg(test)]
    pub(crate) fn archive_password_for_test(&self) -> Option<Entity<ArchivePasswordDialog>> {
        self.dialogs
            .archive_password
            .as_ref()
            .map(|slot| slot.dialog.clone())
    }

    /// Opens "empty folders" for `folder`, as the pane `view` shows it.
    /// Asks for the size limit of `folder` (addition 12), then saves it in the settings, where
    /// the Properties window reads it.
    pub(crate) fn open_folder_limit(
        &mut self,
        folder: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = folder.display().to_string();
        let current = SettingsStore::global(cx)
            .read(cx)
            .settings
            .folder_limits
            .iter()
            .find(|(folder, _)| folder == &at)
            .map(|(_, bytes)| *bytes);
        let dialog = cx.new(|cx| FolderLimitDialog::new(folder, current, window, cx));
        window.focus(&dialog.focus_handle(cx), cx);
        let events = cx.subscribe_in(&dialog, window, Self::on_folder_limit);
        self.dialogs.folder_limit = Some(dialog);
        self.dialogs.folder_limit_events = Some(events);
        cx.notify();
    }

    /// The limit was set, taken off, or the dialog closed: saved in the settings either way.
    fn on_folder_limit(
        &mut self,
        dialog: &Entity<FolderLimitDialog>,
        event: &FolderLimitEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let folder = dialog.read(cx).folder().clone();
        let saving = match event {
            FolderLimitEvent::Save(bytes) => Some(Some(*bytes)),
            FolderLimitEvent::Remove => Some(None),
            FolderLimitEvent::Closed => None,
        };
        if let Some(bytes) = saving {
            SettingsStore::global(cx).update(cx, |store, cx| {
                store.update(
                    |settings| {
                        settings.folder_limits.retain(|(at, _)| at != &folder);
                        if let Some(bytes) = bytes {
                            settings.folder_limits.push((folder.clone(), bytes));
                        }
                    },
                    cx,
                );
            });
        }
        self.dialogs.folder_limit = None;
        self.dialogs.folder_limit_events = None;
        self.focus_active(window, cx);
        cx.notify();
    }

    /// Opens "duplicate files" for `folder`, as the pane `view` shows it.
    pub(crate) fn open_duplicates(
        &mut self,
        view: Entity<Explorer>,
        folder: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let fs = Arc::clone(&self.services.fs);
        let shell = Arc::clone(&self.services.shell);
        let dialog = cx.new(|cx| DuplicatesDialog::new(vec![folder], fs, shell, cx));
        window.focus(&dialog.focus_handle(cx), cx);
        let events = cx.subscribe_in(&dialog, window, Self::on_duplicates);
        self.dialogs.duplicates = Some(DuplicatesSlot {
            dialog,
            pane: view,
            _events: events,
        });
        cx.notify();
    }

    fn on_duplicates(
        &mut self,
        _: &Entity<DuplicatesDialog>,
        event: &DuplicatesEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            // A file's row shows it where it is; the list stays open for the next one.
            DuplicatesEvent::Reveal(path) => {
                let Some(slot) = self.dialogs.duplicates.as_ref() else {
                    return;
                };
                let Some((folder, name)) = atheer_core::path::folder_and_name(path) else {
                    return;
                };
                let pane = slot.pane.clone();
                let select: Arc<str> = Arc::from(name);
                pane.update(cx, |pane, cx| {
                    pane.navigate_selecting(folder, atheer_core::NavKind::New, Some(select), cx);
                });
            }
            DuplicatesEvent::Closed => {
                let Some(slot) = self.dialogs.duplicates.take() else {
                    return;
                };
                self.focus_active(window, cx);
                // The window keeps it a moment to fade out (`Dialogs::duplicates`).
                Leaving::start(
                    self,
                    slot.dialog,
                    |this| &mut this.dialogs.duplicates_closing,
                    cx,
                );
                cx.notify();
            }
        }
    }

    pub(crate) fn open_empty_folders(
        &mut self,
        view: Entity<Explorer>,
        folder: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let fs = Arc::clone(&self.services.fs);
        let shell = Arc::clone(&self.services.shell);
        let dialog = cx.new(|cx| EmptyFoldersDialog::new(folder, fs, shell, cx));
        window.focus(&dialog.focus_handle(cx), cx);
        let events = cx.subscribe_in(&dialog, window, Self::on_empty_folders);
        self.dialogs.empty_folders = Some(EmptyFoldersSlot {
            dialog,
            pane: view,
            _events: events,
        });
        cx.notify();
    }

    fn on_empty_folders(
        &mut self,
        _: &Entity<EmptyFoldersDialog>,
        event: &EmptyFoldersEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let EmptyFoldersEvent::Closed { deleted } = event;
        let Some(slot) = self.dialogs.empty_folders.take() else {
            return;
        };
        if !deleted.is_empty() {
            slot.pane
                .update(cx, |pane, cx| pane.relist_if_gone(deleted, cx));
        }
        self.focus_active(window, cx);
        // The window keeps it a moment to fade out (`Dialogs::empty_folders`).
        Leaving::start(
            self,
            slot.dialog,
            |this| &mut this.dialogs.empty_folders_closing,
            cx,
        );
        cx.notify();
    }

    /// Opens "Convert to…" on `files`, as the pane `view` shows them.
    pub(crate) fn open_convert(
        &mut self,
        _view: Entity<Explorer>,
        files: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shell = Arc::clone(&self.services.shell);
        let dialog = cx.new(|cx| ConvertDialog::new(files, shell, cx));
        window.focus(&dialog.focus_handle(cx), cx);
        let events = cx.subscribe_in(&dialog, window, Self::on_convert);
        self.dialogs.convert = Some(ConvertSlot {
            dialog,
            _events: events,
        });
        cx.notify();
    }

    fn on_convert(
        &mut self,
        _: &Entity<ConvertDialog>,
        _: &ConvertEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(slot) = self.dialogs.convert.take() else {
            return;
        };
        self.focus_active(window, cx);
        // The window keeps it a moment to fade out (`Dialogs::convert`); the folder's watcher
        // lists what was made by itself.
        Leaving::start(
            self,
            slot.dialog,
            |this| &mut this.dialogs.convert_closing,
            cx,
        );
        cx.notify();
    }

    /// Opens "folder structure" for `folder`, as the pane `view` shows it.
    pub(crate) fn open_folder_stats(
        &mut self,
        _view: Entity<Explorer>,
        folder: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let fs = Arc::clone(&self.services.fs);
        let dialog = cx.new(|cx| FolderStatsDialog::new(folder, fs, cx));
        window.focus(&dialog.focus_handle(cx), cx);
        let events = cx.subscribe_in(&dialog, window, Self::on_folder_stats);
        self.dialogs.folder_stats = Some(dialog);
        // The subscription lives with the slot: nothing else is kept for this dialog.
        self.dialogs.folder_stats_events = Some(events);
        cx.notify();
    }

    fn on_folder_stats(
        &mut self,
        _: &Entity<FolderStatsDialog>,
        _: &FolderStatsEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(dialog) = self.dialogs.folder_stats.take() else {
            return;
        };
        self.dialogs.folder_stats_events = None;
        self.focus_active(window, cx);
        // The window keeps it a moment to fade out (`Dialogs::folder_stats`).
        Leaving::start(
            self,
            dialog,
            |this| &mut this.dialogs.folder_stats_closing,
            cx,
        );
        cx.notify();
    }

    /// Opens "dead shortcuts and unfinished downloads" for `folder`, as the pane `view` shows it.
    pub(crate) fn open_leftovers(
        &mut self,
        view: Entity<Explorer>,
        folder: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let fs = Arc::clone(&self.services.fs);
        let shell = Arc::clone(&self.services.shell);
        let dialog = cx.new(|cx| LeftoversDialog::new(folder, fs, shell, cx));
        window.focus(&dialog.focus_handle(cx), cx);
        let events = cx.subscribe_in(&dialog, window, Self::on_leftovers);
        self.dialogs.leftovers = Some(LeftoversSlot {
            dialog,
            pane: view,
            _events: events,
        });
        cx.notify();
    }

    fn on_leftovers(
        &mut self,
        _: &Entity<LeftoversDialog>,
        event: &LeftoversEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let LeftoversEvent::Closed { deleted } = event;
        let Some(slot) = self.dialogs.leftovers.take() else {
            return;
        };
        if !deleted.is_empty() {
            slot.pane
                .update(cx, |pane, cx| pane.relist_if_gone(deleted, cx));
        }
        self.focus_active(window, cx);
        // The window keeps it a moment to fade out (`Dialogs::leftovers`).
        Leaving::start(
            self,
            slot.dialog,
            |this| &mut this.dialogs.leftovers_closing,
            cx,
        );
        cx.notify();
    }

    fn on_net_dialog(
        &mut self,
        _: &Entity<NetDialog>,
        event: &NetDialogEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(slot) = self.dialogs.net.take() else {
            return;
        };
        self.focus_active(window, cx);
        match event {
            NetDialogEvent::Closed => {
                Leaving::start(
                    self,
                    slot.dialog.clone(),
                    |this| &mut this.dialogs.net_closing,
                    cx,
                );
            }
            NetDialogEvent::UseSystemDialog => self.system_drive_dialog(true, window, cx),
            NetDialogEvent::Connected { not_remembered } => {
                // Reload the sidebar drives and reopen the path in the tab that asked to log in.
                self.reload_all_places(cx);
                let view = slot
                    .after
                    .as_ref()
                    .map_or_else(|| self.active_view().clone(), |(view, _)| view.clone());
                if let Some((view, path)) = slot.after {
                    // Where shares are mounted as folders (Linux), the address opens in the one
                    // the share has now.
                    let shell = &self.services.shell;
                    let path = match path.to_str().filter(|_| shell.mounts_smb()) {
                        Some(address) => shell.smb_folder(address).unwrap_or(path),
                        None => path,
                    };
                    view.update(cx, |v, cx| {
                        v.navigate(path, atheer_core::NavKind::New, cx);
                    });
                }
                // Connected all the same; the error line says what didn't work (after the
                // navigation, which clears it).
                if let Some(code) = *not_remembered {
                    let text = rust_i18n::t!("net.not_remembered", code = code).into_owned();
                    view.update(cx, |v, cx| {
                        v.error = Some(text);
                        cx.notify();
                    });
                }
            }
            NetDialogEvent::RemoteConnected { place, save } => {
                let url = place.url.clone();
                if *save {
                    let place = place.clone();
                    SettingsStore::global(cx).update(cx, |s, cx| {
                        s.update(|st| st.save_remote_place(place), cx);
                    });
                } else {
                    // Signed in again: keep the saved location's key file up to date.
                    SettingsStore::global(cx).update(cx, |s, cx| {
                        s.update(
                            |st| {
                                if let Some(saved) =
                                    st.remote_places.iter_mut().find(|p| p.url == place.url)
                                {
                                    saved.key_file.clone_from(&place.key_file);
                                }
                            },
                            cx,
                        );
                    });
                }
                // Reopen where sign-in was asked for (that folder, not just the server), or open
                // the new location in the active tab.
                let (view, path) = match slot.after {
                    Some((view, path)) => (view, reopen_path_after_sign_in(path, &place.url)),
                    None => (self.active_view().clone(), url),
                };
                view.update(cx, |v, cx| v.navigate(path, atheer_core::NavKind::New, cx));
            }
        }
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn net_dialog_for_test(&self) -> Option<Entity<NetDialog>> {
        self.dialogs.net.as_ref().map(|slot| slot.dialog.clone())
    }
}
