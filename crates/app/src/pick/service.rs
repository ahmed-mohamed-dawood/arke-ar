// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Listing the folder the picker shows: one `DirService`, off the UI thread, its events into the
//! picker's state. The same pattern as the details tree (`explorer/tree.rs`): a generation per
//! folder asked for, and an event from an older one is a folder the picker has already left.

use std::path::PathBuf;
use std::sync::Arc;

use atheer_core::{DirService, Fs, Gen, IoEvent, ListOptions, SortSpec};
use gpui::Context;

use super::PickHost;

/// The picker's listing: the folder it shows now, and the service reading it.
pub(crate) struct PickListing {
    service: DirService,
    /// The folder asked for last: an event from any other generation is stale.
    generation: Gen,
}

impl PickListing {
    /// A listing whose events land in `host`'s state. Made once, the first time a picker opens.
    pub(crate) fn new(fs: Arc<dyn Fs>, cx: &mut Context<PickHost>) -> Self {
        let (tx, rx) = flume::unbounded::<IoEvent>();
        let service = DirService::new(
            fs,
            Arc::new(move |event: IoEvent| {
                let _ = tx.send(event);
            }),
        );
        cx.spawn(async move |host, cx| {
            while let Ok(event) = rx.recv_async().await {
                let IoEvent::Listing {
                    generation,
                    path,
                    entries,
                    ..
                } = event
                else {
                    continue;
                };
                let _ = host.update(cx, |host, cx| {
                    if !host.listing_is(generation) {
                        return;
                    }
                    if let Some(state) = host.state_mut() {
                        state.set_listing(path, &entries);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
        Self {
            service,
            generation: 0,
        }
    }

    /// Shows `dir`: its rows arrive through the service, on the host's context.
    pub(crate) fn show(&mut self, dir: PathBuf) {
        self.generation = self.service.navigate(dir, options());
    }

    /// The generation of the folder asked for last.
    pub(crate) fn generation(&self) -> Gen {
        self.generation
    }
}

/// What the picker lists with: the app's usual order, no hidden items, no watching (a picker is
/// open for a moment), and a folder shortcut answered with its target's contents.
fn options() -> ListOptions {
    ListOptions {
        sort: SortSpec::default(),
        show_hidden: false,
        watch: false,
        follow_shortcut: true,
    }
}
