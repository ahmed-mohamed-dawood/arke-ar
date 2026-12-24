// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Which program opens each file type (#11): the pane's side. The types are the ones in the folder
//! shown, read from the listing; what opens each is read from the system on a thread, and changing
//! one opens the system's own "Open with" dialog (Windows keeps the choice hashed, so no program
//! can set it behind the user's back).

use std::collections::BTreeSet;
use std::sync::Arc;

use gpui::{Context, Subscription, Window};
use rust_i18n::t;

use super::{AppEvent, Explorer, spawn_thread};
use crate::file_assoc_dialog::{FileAssocDialog, FileAssocEvent};
use crate::shell::Association;

/// How many types the box lists: a folder with hundreds of them keeps a box that fits the window.
const TYPES_SHOWN: usize = 40;

impl Explorer {
    /// "File types": which program opens each type in the folder shown (#11).
    pub(super) fn file_associations(
        &mut self,
        _: &super::FileAssociations,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(model) = self.model.as_ref() else {
            return;
        };
        let folder = model.path.clone();
        let mut types: BTreeSet<String> = BTreeSet::new();
        for entry in &model.entries {
            if entry.kind == arke_core::EntryKind::File {
                let extension = arke_core::folder_stats::extension_of(&entry.name);
                if !extension.is_empty() {
                    types.insert(extension);
                }
            }
        }
        let types: Vec<String> = types.into_iter().take(TYPES_SHOWN).collect();
        let name = folder.file_name().map_or_else(
            || folder.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        let dialog = cx.new(|cx| FileAssocDialog::new(name, window, cx));
        let events = cx.subscribe_in(
            &dialog,
            window,
            |this, _, event: &FileAssocEvent, window, cx| match event {
                FileAssocEvent::Change(extension) => {
                    let extension = extension.clone();
                    this.change_association(&extension, window, cx);
                }
                FileAssocEvent::Closed => {
                    this.assoc_dialog = None;
                    cx.notify();
                }
            },
        );
        self.assoc_dialog = Some((dialog, events));
        let shell = Arc::clone(&self.services.shell);
        let tx = self.events_tx.clone();
        let asked = types.clone();
        spawn_thread("file-types", move || {
            let rows = shell.associations(&asked);
            let _ = tx.send(AppEvent::Associations(rows));
        });
        cx.notify();
    }

    /// The types were read: the box lists them.
    pub(super) fn handle_associations(&mut self, rows: Vec<Association>, cx: &mut Context<Self>) {
        if let Some((dialog, _)) = &self.assoc_dialog {
            let dialog = dialog.clone();
            dialog.update(cx, |dialog, cx| dialog.set_rows(rows, cx));
        }
        cx.notify();
    }

    /// "Change…" for a type: the system's "Open with" dialog, for a file of that type in the
    /// folder shown (there has to be one to hand it).
    fn change_association(&mut self, extension: &str, window: &Window, cx: &mut Context<Self>) {
        let Some(model) = self.model.as_ref() else {
            return;
        };
        let sample = model
            .entries
            .iter()
            .find(|entry| {
                entry.kind == arke_core::EntryKind::File
                    && arke_core::folder_stats::extension_of(&entry.name) == extension
            })
            .map(|entry| model.path.join(&*entry.name));
        let Some(sample) = sample else {
            self.notice.text = Some(t!("assoc.no_sample", ext = extension).into_owned());
            cx.notify();
            return;
        };
        // The system's dialog, its error going to the pane's notice as for "Open with".
        self.choose_app(sample, window, cx);
    }
}

/// The box drawn over the pane, if one is open.
pub(super) fn render_assoc_dialog(
    dialog: Option<&(gpui::Entity<FileAssocDialog>, Subscription)>,
) -> Option<gpui::AnyElement> {
    let (dialog, _) = dialog?;
    Some(
        gpui::deferred(
            gpui::anchored()
                .position(gpui::point(gpui::px(0.), gpui::px(0.)))
                .child(dialog.clone()),
        )
        .into_any_element(),
    )
}
