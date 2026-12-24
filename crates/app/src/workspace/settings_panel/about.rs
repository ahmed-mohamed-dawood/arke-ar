//! Settings › About and updates: the version, the settings file, updates, What's New, the setup
//! guide, reporting a problem, and removing Mova. The page's own state is the update route's box,
//! the report's scrolling and the removal's confirmation.

use std::borrow::Cow;

use gpui::{AnyElement, ClickEvent, Context, Entity, Focusable as _, Window, div, prelude::*};
use rust_i18n::t;

use super::rows::{card, icon_col, readable, set, sub_row_with, switch, text_button};
use super::{Page, SettingsEvent, SettingsPanel};
use crate::assets::Icon;
use crate::text_input::{InputEvent, TextInput};
use crate::theme;

/// What Mova is, under its name: a file explorer for Windows, or for Linux.
const TAGLINE: &str = if cfg!(windows) {
    "settings.about_tagline"
} else {
    "settings.about_tagline_linux"
};

pub(super) fn header(_: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    about_header()
}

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
pub(super) fn whats_new(_: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let title = t!("whats_new.link");
    let lit = super::search::note(&title, None);
    let line = div()
        .pl(theme::s_16() + icon_col() + theme::s_16())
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
    sub_row_with(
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

/// "Remove Mova from this PC", only drawn on Windows and in a copy that isn't portable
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

/// About header: the app mark, the name and the version. The only place the version is shown.
fn about_header() -> AnyElement {
    div()
        .pt(theme::s_8())
        .pb(theme::s_16())
        .px(theme::s_4())
        .flex()
        .items_center()
        .gap(theme::s_16())
        .child(crate::brand::about_mark())
        .child(
            // As wide as the window leaves: the license line goes onto more lines past that.
            div()
                .debug_selector(|| "about-text".to_owned())
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(theme::s_2())
                .child(
                    div()
                        .text_size(theme::fs_20())
                        .font_weight(theme::FW_STRONG)
                        .child(readable("Mova")),
                )
                .child(
                    div()
                        .text_size(theme::fs_13())
                        .child(readable(t!(TAGLINE).into_owned())),
                )
                .child(
                    div()
                        .text_size(theme::fs_13())
                        .text_color(theme::text_muted())
                        .child(readable(
                            t!(
                                "settings.version_line",
                                version = crate::build_info::describe()
                            )
                            .into_owned(),
                        )),
                )
                .child(about_legal())
                .child(about_credits())
                .child(about_star()),
        )
        .into_any_element()
}

/// Credits: who makes Mova, and where to find them. Each link opens in the browser.
fn about_credits() -> AnyElement {
    let link = |id: &'static str, label: String, url: &'static str| {
        crate::components::Link::new(id, label)
            .key_stop()
            .on_click(move |_, _, cx| super::super::update_page::open_url(url, cx))
    };
    div()
        .pt(theme::s_8())
        .flex()
        .flex_col()
        .gap(theme::s_4())
        .child(
            div()
                .debug_selector(|| "about-credits".to_owned())
                .text_size(theme::fs_12())
                .text_color(theme::text_muted())
                .child(readable(t!("settings.credits_made_by").into_owned())),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_x(theme::s_12())
                .gap_y(theme::s_4())
                .text_size(theme::fs_12())
                .child(link(
                    "credits-facebook",
                    t!("settings.credits_facebook").into_owned(),
                    "https://facebook.com/ahmed.mohamed.396070",
                ))
                .child(link(
                    "credits-instagram",
                    t!("settings.credits_instagram").into_owned(),
                    "https://instagram.com/rzzx08",
                ))
                .child(link(
                    "credits-linkedin",
                    t!("settings.credits_linkedin").into_owned(),
                    "https://linkedin.com/in/ahmedmohameddawood",
                ))
                .child(link(
                    "credits-tiktok",
                    t!("settings.credits_tiktok").into_owned(),
                    "https://tiktok.com/@rzzx008",
                ))
                .child(link(
                    "credits-whatsapp",
                    t!("settings.credits_whatsapp").into_owned(),
                    "https://wa.me/201556144593",
                )),
        )
        .into_any_element()
}

/// "Star Mova on GitHub": only opens the repository in the browser. Nothing is recorded and
/// nothing depends on it.
fn about_star() -> AnyElement {
    // A row of its own so the button keeps its width instead of filling the column.
    div()
        .pt(theme::s_8())
        .flex()
        .child(text_button(
            "about-star",
            t!("settings.star_on_github"),
            |_, _, cx| super::super::update_page::open_url(crate::build_info::SOURCE_URL, cx),
        ))
        .into_any_element()
}

/// The license line under the version, with links to the source code and the license texts.
fn about_legal() -> AnyElement {
    div()
        .pt(theme::s_4())
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(theme::s_12())
        .text_size(theme::fs_12())
        .text_color(theme::text_muted())
        .child(
            div()
                .debug_selector(|| "about-legal".to_owned())
                .max_w_full()
                .child(readable(t!("settings.about_legal").into_owned())),
        )
        .child(
            crate::components::Link::new("about-source", t!("settings.source_code").into_owned())
                .key_stop()
                .on_click(|_, _, cx| {
                    super::super::update_page::open_url(crate::build_info::SOURCE_URL, cx);
                }),
        )
        .child(
            crate::components::Link::new("about-licenses", t!("settings.licenses").into_owned())
                .key_stop()
                .on_click(|_, _, _| open_licenses()),
        )
        .into_any_element()
}

/// "Licenses": writes the embedded third-party notices and license texts to `%LOCALAPPDATA%\Mova`
/// as a `.txt`, which every PC can open (Notepad by default), and opens it. On a background thread.
fn open_licenses() {
    crate::explorer::spawn_thread("open-licenses", || {
        let Some(dir) = crate::paths::local_dir() else {
            return;
        };
        let path = dir.join("THIRD_PARTY_LICENSES.txt");
        let written = std::fs::create_dir_all(&dir)
            .and_then(|()| std::fs::write(&path, crate::build_info::licenses_text()));
        match written {
            Ok(()) => {
                let _ = std::process::Command::new("rundll32.exe")
                    .arg("url.dll,FileProtocolHandler")
                    .arg(&path)
                    .spawn();
            }
            Err(err) => log::warn!("writing {}: {err}", path.display()),
        }
    });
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
