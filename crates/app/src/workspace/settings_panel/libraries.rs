// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Settings › Files › "Libraries": the switch that shows "Convert to" in a file's menu, and the two
//! programs the conversions Arke can't do itself need (`conversion.rs`).
//!
//! Each program is one row: what it is, what it weighs, and one button that downloads it or stops
//! it. The line under the name is the truth of the moment: not installed (with what it costs),
//! coming down (with the percentage), being checked, being unpacked, ready, or why it failed. The
//! sizes are said before the button is pressed, not after the download starts, and the room on the
//! disk is checked first: nothing starts a 350 MB download on a disk that can't hold it.
//!
//! While a download runs the page redraws itself four times a second, so the percentage moves
//! without anything else being clicked.

use std::time::Duration;

use gpui::{AnyElement, App, Context, SharedString, WeakEntity, div, prelude::*};
use rust_i18n::t;

use super::rows::{card, switch, text_button};
use super::{Page, SettingsPanel};
use crate::assets::Icon;
use crate::conversion::{self, State};
use arke_convert::Engine;

/// How often the page redraws itself while an engine is coming down.
const TICK: Duration = Duration::from_millis(250);

/// The switch: "Convert to" in the file menu, or not.
pub(super) fn convert_switch(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::Refresh,
        t!("settings.file_convert"),
        Some(t!("settings.file_convert_desc")),
        switch("file-convert", p.s.file_convert, |st| {
            st.file_convert = !st.file_convert;
        }),
    )
}

/// FFmpeg: video and audio.
pub(super) fn ffmpeg(_: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    engine_row(Engine::Ffmpeg, Icon::PlayBadge, cx)
}

/// LibreOffice: documents, spreadsheets, presentations, and anything to PDF.
pub(super) fn office(_: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    engine_row(Engine::LibreOffice, Icon::PageLine, cx)
}

/// One engine's row: its name, what it is doing, and the one button it has.
fn engine_row(engine: Engine, icon: Icon, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let state = conversion::state(engine);
    let view = cx.entity().downgrade();
    let control = match &state {
        // Here: nothing to press. The line under the name says so.
        State::Ready => div().into_any_element(),
        // On its way: the button stops it, and what came down stays for the next try.
        _ if state.working() => text_button(
            button_id(engine, "-cancel"),
            t!("settings.library_cancel"),
            move |_, _, cx| {
                conversion::stop(engine);
                keep_drawing(view.clone(), cx);
            },
        ),
        // Not here, or it didn't work: the button fetches it (or fetches the rest of it).
        _ => {
            let label = match state {
                State::Failed(_) => t!("settings.library_retry"),
                _ => t!("settings.library_download"),
            };
            text_button(button_id(engine, "-download"), label, move |_, _, cx| {
                conversion::download(engine);
                keep_drawing(view.clone(), cx);
            })
        }
    };
    card(
        icon,
        SharedString::from(engine.name()),
        Some(std::borrow::Cow::Owned(conversion::state_text(engine))),
        control,
    )
}

/// The row's button id: one per engine and action, so the keyboard and the tests find it.
fn button_id(engine: Engine, what: &'static str) -> &'static str {
    match (engine, what) {
        (Engine::Ffmpeg, "-cancel") => "engine-ffmpeg-cancel",
        (Engine::Ffmpeg, _) => "engine-ffmpeg-download",
        (Engine::LibreOffice, "-cancel") => "engine-libreoffice-cancel",
        (Engine::LibreOffice, _) => "engine-libreoffice-download",
    }
}

/// Redraws the page while something is coming down, so the percentage moves on its own.
fn keep_drawing(view: WeakEntity<SettingsPanel>, cx: &mut App) {
    cx.spawn(async move |cx| {
        while conversion::busy() {
            cx.background_executor().timer(TICK).await;
            let _ = view.update(cx, |_, cx| cx.notify());
        }
    })
    .detach();
}
