// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The in-app picker: Atheer's own "Open" over the window, instead of Windows' dialog.
//!
//! One picker is open per app, drawn over everything else (`Workspace::render` draws it last), so a
//! Browse button inside Settings, a network sign-in and the duplicates page all get the same one.
//! The caller hands a [`PickRequest`] and a callback; the callback runs on the UI thread with the
//! path the user chose, exactly as the native dialog's did — so no call site changes.
//!
//! The rules of the request and the keyboard are [`state::PickState`]; the window is `view.rs`.
//! Nothing here reads a folder: `DirService` lists it off the UI thread and hands the rows in, as
//! every other list in Atheer does.

// The call sites land in the next patch (Settings' Browse first, then the other four), so nothing
// calls into this module yet: the allowance goes with that patch.
#![allow(dead_code, unused_imports)]

use std::path::PathBuf;

use gpui::{AnyElement, App, Context, Entity, FocusHandle, Global};

use atheer_core::{Fs, Gen};
use std::sync::Arc;

use crate::shell::PickRequest;

mod service;
pub(crate) mod state;
mod view;

/// What the picker does with its answer, on the UI thread: the call site's own closure, wrapped so
/// it can be kept until the picker closes.
pub(crate) type Picked = Box<dyn FnOnce(&mut App, PathBuf)>;

/// The app's one picker: the open one, what to do with its answer, and an answer waiting to be
/// handed over (see [`PickHost::finish`]).
pub(crate) struct PickHost {
    open: Option<Open>,
    /// An answer the view produced: handed to its callback by the next frame, where a `&mut App`
    /// is in hand.
    pending: Option<(Picked, PathBuf)>,
    /// The dialog's keyboard, which the dialog's keys are scoped to.
    focus: FocusHandle,
    /// The listing, made the first time a picker opens.
    listing: Option<service::PickListing>,
    /// The file system the listing reads through, kept until the first picker opens.
    fs: Option<Arc<dyn Fs>>,
}

struct Open {
    state: state::PickState,
    /// Taken when the picker closes with an answer, and dropped when it is cancelled.
    done: Picked,
}

/// The picker's entity, made the first time one opens and kept for the app's life.
struct PickHostGlobal(Entity<PickHost>);

impl Global for PickHostGlobal {}

impl PickHost {
    fn new(cx: &mut Context<Self>) -> Self {
        Self {
            open: None,
            pending: None,
            focus: cx.focus_handle(),
            listing: None,
            fs: None,
        }
    }

    /// Whether a picker is open: the window's own keys stay out while one is.
    pub(crate) fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Opens a picker for `request`; `done` runs with the path it closes with. A picker already
    /// open is replaced, its answer dropped: Windows' dialog is one at a time too.
    fn open(&mut self, request: PickRequest, done: Picked, cx: &mut Context<Self>) {
        let start = request.folder.clone();
        self.open = Some(Open {
            state: state::PickState::new(request),
            done,
        });
        self.pending = None;
        if let Some(dir) = start {
            self.show(dir, cx);
        }
        cx.notify();
    }

    /// Lists `dir`: the rows arrive from the service, on this context.
    pub(crate) fn show(&mut self, dir: std::path::PathBuf, cx: &mut Context<Self>) {
        if self.listing.is_none() {
            let Some(fs) = self.fs.take() else {
                return;
            };
            self.listing = Some(service::PickListing::new(fs, cx));
        }
        if let Some(listing) = self.listing.as_mut() {
            listing.show(dir);
        }
        cx.notify();
    }

    /// Whether `generation` is the folder asked for last: an event from an older one is stale.
    pub(crate) fn listing_is(&self, generation: Gen) -> bool {
        self.listing
            .as_ref()
            .is_some_and(|listing| listing.generation() == generation)
    }

    /// Closes the picker with nothing chosen.
    pub(crate) fn cancel(&mut self, cx: &mut Context<Self>) {
        if self.open.take().is_some() {
            cx.notify();
        }
    }

    /// Closes the picker with `path` as the answer. The callback runs on the next frame, from
    /// [`PickHost::take_pending`], where a `&mut App` is in hand.
    pub(crate) fn finish(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let Some(open) = self.open.take() else {
            return;
        };
        self.pending = Some((open.done, path));
        cx.notify();
    }

    /// The picker's state while it is open.
    pub(crate) fn state(&self) -> Option<&state::PickState> {
        self.open.as_ref().map(|open| &open.state)
    }

    /// The picker's state, to change it: the listing, the keyboard, the name box.
    pub(crate) fn state_mut(&mut self) -> Option<&mut state::PickState> {
        self.open.as_mut().map(|open| &mut open.state)
    }

    /// The dialog's keyboard.
    pub(crate) fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    /// Takes the answer the last frame produced, with its callback, so the frame that has a
    /// `&mut App` can run it.
    fn take_pending(&mut self) -> Option<(Picked, PathBuf)> {
        self.pending.take()
    }
}

/// Opens the picker for `request`, with `done` for its answer. Makes the picker's entity the first
/// time, so no startup code has to know about it.
pub(crate) fn open(request: PickRequest, fs: Arc<dyn Fs>, done: Picked, cx: &mut App) {
    let host = host(cx);
    host.update(cx, |host, cx| {
        host.fs = Some(fs);
        host.open(request, done, cx);
    });
}

/// Whether a picker is open: the window's keys are its own while one is.
pub(crate) fn is_open(cx: &App) -> bool {
    cx.try_global::<PickHostGlobal>()
        .is_some_and(|global| global.0.read(cx).is_open())
}

/// The open picker, drawn over the window, or `None` when none is. An answer produced by the last
/// frame is handed to its callback here, where the frame holds a `&mut App`.
pub(crate) fn render(cx: &mut App) -> Option<AnyElement> {
    let host = cx.try_global::<PickHostGlobal>()?.0.clone();
    let drawn = host.update(cx, |host, cx| {
        if !host.is_open() {
            return None;
        }
        Some(view::render(host, cx))
    });
    if let Some((done, path)) = host.update(cx, PickHost::take_pending) {
        done(cx, path);
    }
    drawn
}

/// The picker's entity, made now if it isn't yet.
fn host(cx: &mut App) -> Entity<PickHost> {
    if let Some(global) = cx.try_global::<PickHostGlobal>() {
        return global.0.clone();
    }
    let host = cx.new(PickHost::new);
    cx.set_global(PickHostGlobal(host.clone()));
    host
}
