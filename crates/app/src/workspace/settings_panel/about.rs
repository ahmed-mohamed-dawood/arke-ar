// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Settings › About and updates: the version, the settings file, updates, What's New, the setup
//! guide, reporting a problem, and removing Arke. The page's own state is the update route's box,
//! the report's scrolling and the removal's confirmation.

use std::borrow::Cow;

use gpui::{AnyElement, ClickEvent, Context, Entity, Focusable as _, Window, div, prelude::*};
use rust_i18n::t;

use super::rows::{card, readable, set, sub_row_from, switch, text_button, under_title};
use super::{Page, SettingsEvent, SettingsPanel};
use crate::assets::Icon;
use crate::text_input::{InputEvent, TextInput};
use crate::theme;

/// What Arke is, under its name: a file explorer for Windows, or for Linux.
const TAGLINE: &str = if cfg!(windows) {
    "settings.about_tagline"
} else {
    "settings.about_tagline_linux"
};

pub(super) fn header(_: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    about_card()
}

/// What the program is, in one card: who it is (mark, name, what it is for, version), who made it,
/// the places to go for its source and its licenses, and the notices it has to show.
///
/// The card stands on the page by itself, its rows held apart by a hairline rather than by space
/// (`rows::card_surface`), and every row's icon and trailing mark sit in columns of their own.
fn about_card() -> AnyElement {
    super::rows::card_surface(vec![
        about_identity(),
        super::rows::link_row(
            "about-source",
            Icon::Link,
            t!("settings.source_code"),
            Some(Cow::Borrowed(crate::build_info::SOURCE_URL)),
            |_, _, cx| super::super::update_page::open_url(crate::build_info::SOURCE_URL, cx),
        ),
        super::rows::link_row(
            "about-licenses",
            Icon::FileExt,
            t!("settings.licenses"),
            None,
            |_, _, cx| open_licenses(cx),
        ),
        super::rows::link_row(
            "about-star",
            Icon::Globe,
            t!("settings.star_on_github"),
            None,
            |_, _, cx| super::super::update_page::open_url(crate::build_info::SOURCE_URL, cx),
        ),
        about_notices(),
    ])
}

/// Who the app is: the mark, the name, what it is for and the version, with who made it at the
/// other end of the row, where a wide window has the room for both.
fn about_identity() -> AnyElement {
    div()
        .debug_selector(|| "about-text".to_owned())
        .px(theme::s_16())
        .py(theme::s_16())
        .flex()
        .items_center()
        .gap(theme::s_16())
        .child(crate::brand::about_mark_at(theme::scaled_px(72.)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(theme::s_4())
                .child(
                    div()
                        .text_size(theme::fs_24())
                        .font_weight(theme::FW_STRONG)
                        .child(readable(t!("app.name").into_owned())),
                )
                .child(
                    div()
                        .text_size(theme::fs_14())
                        .text_color(theme::text_muted())
                        .child(readable(t!(TAGLINE).into_owned())),
                )
                .child(
                    div()
                        .text_size(theme::fs_12())
                        .text_color(theme::text_subtle())
                        .child(readable(
                            t!(
                                "settings.version_line",
                                version = crate::build_info::describe()
                            )
                            .into_owned(),
                        )),
                ),
        )
        .child(about_author())
        .into_any_element()
}

/// Who made it: the picture, the name in the reader's language, and his signature under it, so the
/// card says whose program this is without a row of its own.
fn about_author() -> AnyElement {
    div()
        .debug_selector(|| "about-author".to_owned())
        .flex_none()
        .flex()
        .items_center()
        .gap(theme::s_12())
        .child(
            div()
                .flex_none()
                .rounded_full()
                .overflow_hidden()
                .child(crate::brand::author_photo(crate::theme::scaled_px(40.))),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(theme::s_2())
                .child(
                    div()
                        .text_size(theme::fs_14())
                        .font_weight(theme::FW_STRONG)
                        .child(readable(t!("settings.about_author").into_owned())),
                )
                .child(
                    // His signature, in his own words and in English in every language: a hairline
                    // with room above it sets it off from the name, so it reads as a signature
                    // rather than as a footnote under one.
                    div()
                        .debug_selector(|| "about-author-signature".to_owned())
                        .mt(theme::s_12())
                        .pt(theme::s_8())
                        .border_t_1()
                        .border_color(theme::divider())
                        .text_size(theme::fs_13())
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(theme::text())
                        .child(readable(
                            t!("settings.about_author_signature").into_owned(),
                        )),
                ),
        )
        .into_any_element()
}

/// The notices the AGPL asks for, as the card's footer: the copyright lines on the start side and
/// the license line on the end side, so a wide window gets two columns of small print rather than
/// one line running its whole width.
fn about_notices() -> AnyElement {
    div()
        .px(theme::s_16())
        .py(theme::s_12())
        .flex()
        .gap(theme::s_32())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(theme::s_4())
                .child(
                    div()
                        .text_size(theme::fs_12())
                        .font_weight(theme::FW_STRONG)
                        .text_color(theme::text_muted())
                        .child(readable(t!("settings.about_copyright").into_owned())),
                )
                .child(
                    // Who holds the copyright of the original, then of the changes made to it:
                    // both lines, in the same words in every language (NOTICE, section 7(b)).
                    div()
                        .debug_selector(|| "about-copyright".to_owned())
                        .flex()
                        .flex_col()
                        .gap(theme::s_2())
                        .text_size(theme::fs_12())
                        .text_color(theme::text_muted())
                        .child(readable(crate::build_info::COPYRIGHT))
                        .child(readable(crate::build_info::MODIFICATIONS_COPYRIGHT)),
                ),
        )
        .child(
            div()
                .debug_selector(|| "about-legal".to_owned())
                .flex_1()
                .min_w_0()
                .max_w_full()
                .text_size(theme::fs_12())
                .text_color(theme::text_subtle())
                .child(readable(t!("settings.about_legal").into_owned())),
        )
        .into_any_element()
}

/// Where the rows under the update card start: in line with what it shows open, with its title
/// closed.
fn under_update(p: &Page<'_>) -> gpui::Pixels {
    if p.panel.expanded.contains("update") {
        theme::s_16()
    } else {
        under_title()
    }
}

// The sections the Settings search index still names (registry.rs): the About card no longer
// shows them as rows, but the registry needs them to exist and to be findable by search.

pub(super) fn settings_file(_: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::FileExt,
        t!("settings.settings_file"),
        crate::settings::default_path().map(|p| Cow::Owned(p.display().to_string())),
        text_button(
            "reveal-settings",
            t!("settings.open_folder"),
            cx.listener(|_, _: &ClickEvent, _, cx| {
                if let Some(path) = crate::settings::default_path() {
                    cx.emit(SettingsEvent::Reveal(path));
                }
            }),
        ),
    )
}

pub(super) fn update(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    super::super::update_page::update_card(
        p.s,
        p.panel.expanded.contains("update"),
        p.panel
            .expanded
            .contains(super::super::update_page::HOW_AUTOMATIC),
        p.panel.shell.as_ref(),
        p.ui,
        cx,
    )
}

/// The download route, a row of the "Network and file locations" group (it was inside the update
/// card). Hidden while a package manager owns the exe, as the rest of the update card is.
pub(super) fn update_route(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let page = p.panel;
    let focused = page.route_input.focus_handle(cx).is_focused(p.window);
    // With an icon like the other rows of the group (the update card's own copy has none).
    div()
        .min_h(super::rows::card_min_h())
        .px(theme::s_16())
        .py(theme::s_12())
        .flex()
        .items_center()
        .gap(theme::s_16())
        .child(super::rows::row_icon(Icon::Globe, theme::text_muted()))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(super::super::update_page::route_row(
                    &p.s.update_route,
                    (&page.route_input, focused),
                )),
        )
        .into_any_element()
}

/// "What's new in this version": a link under the update card, in its box.
pub(super) fn whats_new(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let title = t!("whats_new.link");
    let lit = super::search::note(&title, None);
    let line = div()
        .pl(under_update(p))
        .pr(theme::s_16())
        .pb(theme::s_12())
        .flex()
        .child(
            crate::components::Link::new("whats-new-show", title.into_owned())
                .key_stop()
                .text_size(theme::fs_13())
                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                    cx.emit(SettingsEvent::WhatsNew(
                        super::super::whats_new_page::Mode::Browse,
                    ));
                })),
        );
    super::search::light(line, lit)
}

pub(super) fn setup_guide(_: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::Explorer,
        t!("onboarding.settings_title"),
        Some(t!("onboarding.settings_desc")),
        text_button(
            "setup-guide-open",
            t!("onboarding.settings_open"),
            cx.listener(|_, _: &ClickEvent, window, cx| {
                // Closing it puts the focus back on this button (#322).
                super::super::welcome::open_guide(window.focused(cx), window, cx);
            }),
        ),
    )
}

pub(super) fn whats_new_auto(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    sub_row_from(
        under_update(p),
        t!("whats_new.auto"),
        Some(t!("whats_new.auto_desc")),
        switch("whats-new-auto", p.s.whats_new_auto, |st| {
            st.whats_new_auto = !st.whats_new_auto;
        }),
    )
}

pub(super) fn report(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let page = p.panel;
    super::super::report_page::report_card(
        page.expanded.contains("report"),
        &page.report_scroll,
        &page.report_scrollbar,
        cx,
    )
}

/// "Remove Arke from this PC", only drawn on Windows and in a copy that isn't portable
/// (`registry.rs`).
pub(super) fn uninstall(_: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    #[cfg(windows)]
    {
        super::super::uninstall_page::uninstall_card(cx)
    }
    #[cfg(not(windows))]
    {
        let _ = cx;
        div().into_any_element()
    }
}

/// "Licenses": writes the embedded license texts and notices to `%LOCALAPPDATA%\Arke` as a `.txt`,
/// which every PC can open (Notepad by default), and opens it. Written on a background thread.
fn open_licenses(cx: &mut gpui::App) {
    let written = cx.background_spawn(async {
        let dir = crate::paths::local_dir()?;
        let path = dir.join("LICENSES.txt");
        let written = std::fs::create_dir_all(&dir)
            .and_then(|()| std::fs::write(&path, crate::build_info::licenses_text()));
        if let Err(err) = written {
            log::warn!("writing {}: {err}", path.display());
            return None;
        }
        // Windows' own way needs no window's thread.
        #[cfg(windows)]
        let _ = std::process::Command::new("rundll32.exe")
            .arg("url.dll,FileProtocolHandler")
            .arg(&path)
            .spawn();
        Some(path)
    });
    #[cfg(windows)]
    written.detach();
    #[cfg(not(windows))]
    cx.spawn(async move |cx| {
        if let Some(path) = written.await {
            cx.update(|cx| cx.open_with_system(&path));
        }
    })
    .detach();
}

impl SettingsPanel {
    /// Background image path input: Enter applies (empty means no image), Esc cancels.
    /// The download route is saved as typed; Settings says under it when it can't be used.
    pub(super) fn on_route_input(
        &mut self,
        input: &Entity<TextInput>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = input.read(cx).committed_text().trim().to_owned();
        set(cx, |s| {
            if s.update_route != text {
                s.update_route = text;
            }
        });
        if matches!(event, InputEvent::Confirm | InputEvent::Cancel) {
            window.focus(&self.focus, cx);
        }
    }
}
