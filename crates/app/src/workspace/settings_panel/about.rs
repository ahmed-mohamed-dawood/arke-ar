// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Settings › About and updates: the version, the settings file, updates, What's New, the setup
//! guide, reporting a problem, and removing Arke. The page's own state is the update route's box,
//! the report's scrolling and the removal's confirmation.

use std::borrow::Cow;
use std::sync::atomic::{AtomicU8, Ordering};

use gpui::{
    AnyElement, ClickEvent, Context, Entity, Focusable as _, SharedString, Window, div, prelude::*,
};
use rust_i18n::t;
/// Five clicks on the mark in About reveal the line below it. Page-local state on purpose: the
/// counter belongs to this page, not to the settings panel or the navigation between pages.
static MARK_CLICKS: AtomicU8 = AtomicU8::new(0);

/// Said on the fifth click, in the owner's own words.
const EGG_LINE: &str = "مفيش شركة ورا البرنامج ده. فيه واحد اسمه أحمد، ولسه بيظبط فيه دلوقتي.";

use super::rows::{card, readable, set, sub_row_from, switch, text_button, under_title};
use super::{Page, SettingsEvent, SettingsPanel};
use crate::assets::Icon;
use crate::text_input::{InputEvent, TextInput};
use crate::theme;

/// Diagnostic switch for the silent exit when the About page opens: with `false` the photo is never
/// decoded, so the page draws a plain block of its size instead. Flip back once the cause is known.
const PHOTO: bool = true;

/// What Arke is, under its name: a file explorer for Windows, or for Linux.
const TAGLINE: &str = if cfg!(windows) {
    "settings.about_tagline"
} else {
    "settings.about_tagline_linux"
};

pub(super) fn header(_: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    // One page, two parts: the row of the two columns, then the notices under it. The notices are
    // a row of their own and not a third column, which is what pushed the page to one side.
    div()
        .flex()
        .flex_col()
        .gap(theme::s_16())
        .max_w(theme::scaled_px(1120.))
        .child(
            div()
                .flex()
                .items_start()
                .gap(theme::s_16())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(theme::s_12())
                        .child(about_app())
                        .child(about_changed())
                        .child(about_links()),
                )
                .child(about_person()),
        )
        .child(about_footer())
        .into_any_element()
}

/// The card the page turns on: his photo, the pill naming him, his name, what he does and what the
/// program is. One card, one column, on the side the layout ends at (the left in Arabic).
fn about_person() -> AnyElement {
    div()
        .debug_selector(|| "about-person".to_owned())
        .flex_none()
        .w(theme::scaled_px(290.))
        .rounded(theme::r_card())
        .bg(theme::card_raised())
        .shadow(theme::elev_card())
        .p(theme::s_10())
        .flex()
        .flex_col()
        .gap(theme::s_8())
        .child(
            // The photo as it is: square, its own background, never cropped or darkened. 16 px of
            // room from the top and the sides, 12 px corners.
            div().p(theme::s_16()).child(
                div()
                    .rounded(theme::scaled_px(12.))
                    .overflow_hidden()
                    .when(PHOTO, |d| {
                        d.child(crate::brand::author_photo(theme::scaled_px(258.)))
                    })
                    .when(!PHOTO, |d| {
                        d.w(theme::scaled_px(258.))
                            .h(theme::scaled_px(258.))
                            .bg(theme::wash())
                    }),
            ),
        )
        .child(
            // The pill, in English in every language, under the photo rather than over it.
            div()
                .debug_selector(|| "about-person-pill".to_owned())
                .self_end()
                .rounded_full()
                .bg(theme::wash())
                .px(theme::s_8())
                .py(theme::s_2())
                .text_size(theme::fs_11())
                .text_color(theme::text_muted())
                .child(readable(t!("settings.about_author_pill").into_owned())),
        )
        .child(
            div()
                .px(theme::s_6())
                .flex()
                .flex_col()
                .gap(theme::s_4())
                .child(
                    div()
                        .text_size(theme::fs_20())
                        .font_weight(theme::FW_STRONG)
                        .child(readable(t!("settings.about_author").into_owned())),
                )
                .child(
                    div()
                        .text_size(theme::fs_13())
                        .text_color(theme::text_muted())
                        .child(readable(t!("settings.about_author_role").into_owned())),
                )
                .child(
                    div()
                        .text_size(theme::fs_12())
                        .text_color(theme::text_subtle())
                        .child(readable(t!("settings.about_hero_praise").into_owned())),
                ),
        )
        .into_any_element()
}

/// What the program is, and the two things one does from here: the mark, the name in both scripts,
/// what it is for, the version's three pills, and the buttons under them.
fn about_app() -> AnyElement {
    super::rows::card_surface(vec![
        div()
            .px(theme::s_16())
            .pt(theme::s_16())
            .flex()
            .items_center()
            .gap(theme::s_16())
            .child(
                div()
                    .id("about-mark")
                    .cursor_pointer()
                    .on_click(|_, _, cx| {
                        if MARK_CLICKS.fetch_add(1, Ordering::Relaxed) >= 4 {
                            cx.refresh_windows();
                        }
                    })
                    .child(crate::brand::about_mark_at(theme::scaled_px(56.))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(theme::s_8())
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(theme::s_8())
                            .child(
                                div()
                                    .text_size(theme::fs_20())
                                    .font_weight(theme::FW_STRONG)
                                    .child(readable(t!("app.name").into_owned())),
                            )
                            .child(
                                div()
                                    .text_size(theme::fs_14())
                                    .text_color(theme::text_subtle())
                                    .child(readable("Atheer")),
                            ),
                    )
                    .child(
                        div()
                            .text_size(theme::fs_14())
                            .text_color(theme::text_muted())
                            .child(readable(t!(TAGLINE).into_owned())),
                    )
                    .child(about_version_pills())
                    .when(MARK_CLICKS.load(Ordering::Relaxed) >= 5, |d| {
                        d.child(
                            div()
                                .pt(theme::s_8())
                                .text_size(theme::fs_13())
                                .text_color(theme::text_muted())
                                .child(readable(EGG_LINE)),
                        )
                    }),
            )
            .into_any_element(),
        div()
            .px(theme::s_16())
            .pt(theme::s_12())
            .pb(theme::s_16())
            .flex()
            .items_center()
            .gap(theme::s_8())
            .child(
                crate::components::Button::new(
                    "about-check-updates",
                    t!("settings.about_check_updates").to_string(),
                )
                .icon(Icon::Refresh)
                // The same check the update card runs: the answer lands in `UpdateState`, which
                // this page draws, so the button reports what it found rather than only starting.
                .on_click(|_, _, cx| {
                    let channel = crate::settings::SettingsStore::global(cx)
                        .read(cx)
                        .settings
                        .update_channel();
                    crate::update::start_check(channel, cx);
                }),
            )
            .child(
                crate::components::Button::new(
                    "about-star-github",
                    t!("settings.star_on_github").to_string(),
                )
                .icon(Icon::Github)
                .on_click(|_, _, cx| {
                    super::super::update_page::open_url(crate::build_info::SOURCE_URL, cx)
                }),
            )
            .into_any_element(),
    ])
}

/// The version's three pills: the number, the channel, the commit. The order is the design's for
/// now; the first is the one Settings writes.
fn about_version_pills() -> AnyElement {
    let pill = |text: String| {
        div()
            .rounded_full()
            .bg(theme::wash())
            .px(theme::s_8())
            .py(theme::s_2())
            .text_size(theme::fs_11())
            .text_color(theme::text_muted())
            .child(readable(text))
    };
    // `describe()` is "version · channel · commit", the three the design shows as pills.
    div()
        .flex()
        .gap(theme::s_6())
        .children(
            crate::build_info::describe()
                .split(" · ")
                .map(|part| part.to_owned())
                .map(pill),
        )
        .into_any_element()
}

/// What changed, in his three lines, with the way to the whole list.
fn about_changed() -> AnyElement {
    super::rows::card_surface(vec![
        div()
            .px(theme::s_16())
            .py(theme::s_12())
            .flex()
            .flex_col()
            .gap(theme::s_6())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme::s_8())
                    .child(
                        div()
                            .text_size(theme::fs_15())
                            .text_color(theme::signal())
                            .child("✦"),
                    )
                    .child(
                        div()
                            .text_size(theme::fs_15())
                            .font_weight(theme::FW_STRONG)
                            .child(readable(t!("settings.about_changed").into_owned())),
                    ),
            )
            .child(about_bullet("settings.about_changed_1"))
            .child(about_bullet("settings.about_changed_2"))
            .child(about_bullet("settings.about_changed_3"))
            .into_any_element(),
        super::rows::link_row(
            "about-all-features",
            Icon::Bolt,
            t!("settings.about_all_features"),
            None,
            |_, _, cx| super::super::update_page::open_url(crate::build_info::SOURCE_URL, cx),
        ),
    ])
}

fn about_bullet(key: &'static str) -> AnyElement {
    div()
        .flex()
        .items_start()
        .gap(theme::s_8())
        .pl(theme::s_24())
        .child(
            div()
                .text_size(theme::fs_12())
                .text_color(theme::text_subtle())
                .child("•"),
        )
        .child(
            div()
                .text_size(theme::fs_13())
                .text_color(theme::text_muted())
                .child(readable(t!(key).into_owned())),
        )
        .into_any_element()
}

/// The notices, under the whole page: both copyright lines in the words the licence asks for,
/// the original project's name with its source beside it, and the licence in full. English in
/// every language, as the notices are.
fn about_footer() -> AnyElement {
    let line = |text: SharedString| {
        div()
            .text_size(theme::fs_12())
            .text_color(theme::text_muted())
            .child(readable(text))
    };
    div()
        .debug_selector(|| "about-footer".to_owned())
        .w_full()
        // In from the page's edge: flush against it, the notices read as part of the frame.
        .px(theme::s_16())
        .flex()
        .flex_col()
        .gap(theme::s_4())
        .child(
            div()
                .flex()
                .items_center()
                .gap(theme::s_8())
                .child(line(crate::build_info::COPYRIGHT.into()))
                .child(
                    // Not `Link`: in the footer it read as an accent-coloured button beside the
                    // small grey notices. The words are the address, and a click opens it.
                    div()
                        .id("about-upstream")
                        .debug_selector(|| "about-upstream".to_owned())
                        .cursor_pointer()
                        .text_size(theme::fs_12())
                        .text_color(theme::text_muted())
                        .hover(|s| s.text_color(theme::text()))
                        .on_click(|_, _, cx| {
                            super::super::update_page::open_url(crate::build_info::UPSTREAM_URL, cx);
                        })
                        .child(readable("github.com/Koimsurai/Arke")),
                ),
        )
        .child(line(crate::build_info::MODIFICATIONS_COPYRIGHT.into()))
        // The dock is ported from rustyfiles, whose MIT licence asks for its notice to travel with
        // every copy of the parts taken: the full text is in THIRD_PARTY_NOTICES.md, which
        // Settings › About › Licenses shows. Kept in English, like the other copyright lines, and
        // not translated (`cargo xtask i18n check` wants a key in every locale otherwise).
        .child(
            div()
                .flex()
                .items_center()
                .gap(theme::s_8())
                .child(line(
                    "The dock is taken from rustyfiles (MIT) © 2026 Özer Güzel (gelenmedya)".into(),
                ))
                .child(
                    crate::components::Link::new("about-rustyfiles", "github.com/gelenmedya/rustyfiles")
                        .key_stop()
                        .on_click(|_, _, cx| {
                            super::super::update_page::open_url(
                                "https://github.com/gelenmedya/rustyfiles",
                                cx,
                            );
                        }),
                ),
        )
        .child(
            div()
                .text_size(theme::fs_12())
                .text_color(theme::text_subtle())
                .child(readable(t!("settings.about_legal").into_owned())),
        )
        .into_any_element()
}

/// Where the source and the licences are.
fn about_links() -> AnyElement {
    super::rows::card_surface(vec![
        super::rows::link_row(
            "about-source",
            Icon::Link,
            t!("settings.source_code"),
            Some(Cow::Owned(t!("settings.source_code_desc").into_owned())),
            |_, _, cx| super::super::update_page::open_url(crate::build_info::SOURCE_URL, cx),
        ),
        super::rows::link_row(
            "about-licenses",
            Icon::FileExt,
            t!("settings.licenses"),
            Some(Cow::Owned(t!("settings.licenses_desc").into_owned())),
            |_, _, cx| open_licenses(cx),
        ),
    ])
}

// The sections the Settings search index still names (registry.rs): the card below no longer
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

/// Where the rows under the update card start: in line with what it shows open, with its title
/// closed.
fn under_update(p: &Page<'_>) -> gpui::Pixels {
    if p.panel.expanded.contains("update") {
        theme::s_16()
    } else {
        under_title()
    }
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
