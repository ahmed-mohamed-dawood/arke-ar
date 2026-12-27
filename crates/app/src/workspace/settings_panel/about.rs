// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Settings › About and updates: the program's identity, the person behind it, what changed in
//! this version, the update's state and where the source and the licences are. The page is laid
//! out as the reference design: one card holding the mark, the name and the version beside the
//! developer's own picture, three cards under it, and the notices across the foot.
//!
//! The page's own state is the update route's box, the report's scrolling and the removal's
//! confirmation.

use std::borrow::Cow;
use std::sync::atomic::{AtomicU8, Ordering};

use gpui::{
    AnyElement, BoxShadow, ClickEvent, Context, Entity, Focusable as _, Rgba, SharedString, Window,
    div, point, prelude::*, px, svg,
};
use rust_i18n::t;

use super::rows::{card, readable, set, switch, text_button};
use super::{Page, SettingsEvent, SettingsPanel};
use crate::assets::Icon;
use crate::components::{Button, ButtonSize, ButtonVariant, Link};
use crate::text_input::{InputEvent, TextInput};
use crate::theme;

/// Five clicks on the mark in About reveal the line below it. Page-local state on purpose: the
/// counter belongs to this page, not to the settings panel or the navigation between pages.
static MARK_CLICKS: AtomicU8 = AtomicU8::new(0);

/// Said on the fifth click, in the owner's own words.
const EGG_LINE: &str = "مفيش شركة ورا البرنامج ده. فيه واحد اسمه أحمد، ولسه بيظبط فيه دلوقتي.";

/// What Arke is, under its name: a file explorer for Windows, or for Linux.
const TAGLINE: &str = if cfg!(windows) {
    "settings.about_tagline"
} else {
    "settings.about_tagline_linux"
};

/// The big card's height at 100%: the reference's 235 px.
const HERO_H: f32 = 236.;

/// One step up for the whole page: the reference's sizes are this much more than the settings
/// page's ordinary ones, so the page fills a window instead of leaving a band of empty paper
/// under it. Every length below goes through [`at`], and every text through the next size up, so
/// the proportions hold.
const PAGE: f32 = 1.15;

/// A length of the reference's page, at this window's scale and one step up.
fn at(base: f32) -> gpui::Pixels {
    theme::scaled_px(base * PAGE)
}

/// The share of the card the picture's part takes: Ahmed's reference, 38%.
const PHOTO_COL: f32 = 0.38;

/// The page: the card with the program and the person in it, the three cards under it, and the
/// notices across the foot. One column in a narrow window: the picture and the words under each
/// other, and the three cards stacked, so nothing is squeezed off the page's edge.
pub(super) fn header(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let narrow = p.window.viewport_size().width < one_column_below();
    div()
        .flex()
        .flex_col()
        .gap(at(16.))
        .max_w(theme::scaled_px(1120.))
        .font_family(crate::BUNDLED_UI_FONT)
        .child(hero(p, cx, narrow))
        .child(
            div()
                .flex()
                .gap(at(16.))
                .when(narrow, |d| d.flex_col())
                .when(!narrow, |d| d.items_stretch())
                .child(changed_card(cx))
                .child(updates_card(p, cx))
                .child(source_card(cx)),
        )
        .child(about_footer(cx))
        .into_any_element()
}

/// Below this the window is one column. Ahmed's reference is read at 1440×900 and 1280×720, both
/// above it; the narrower widths a settings window can be dragged to fall below it.
fn one_column_below() -> gpui::Pixels {
    theme::width_for_text(1100.)
}

/// The page's badge, beside its title: the version this copy is (`v0.17.11`). Drawn from the
/// build's own number, so it is never a number typed here.
pub(super) fn title_badge() -> AnyElement {
    div()
        .debug_selector(|| "about-title-badge".to_owned())
        .flex_none()
        .font_family(theme::mono_font())
        .rounded_full()
        .bg(theme::wash())
        .px(theme::s_8())
        .py(theme::s_2())
        .text_size(theme::fs_12())
        .text_color(theme::text_muted())
        .child(readable(
            t!(
                "settings.version_badge",
                version = crate::build_info::VERSION
            )
            .into_owned(),
        ))
        .into_any_element()
}

/// The big card: the program's identity and the two things one does from here on the side the
/// layout starts at, the developer's picture on the side it ends at. One column in a narrow
/// window: the words in their own card, the picture in a card under it.
fn hero(p: &Page<'_>, cx: &mut Context<SettingsPanel>, narrow: bool) -> AnyElement {
    if narrow {
        return div()
            .debug_selector(|| "about-hero".to_owned())
            .w_full()
            .flex()
            .flex_col()
            .gap(at(16.))
            .child(
                div()
                    .w_full()
                    .rounded(theme::r_card())
                    .bg(theme::card_raised())
                    .shadow(hero_shadow())
                    .p(at(20.))
                    .child(identity(p, cx, true)),
            )
            .child(developer(true))
            .into_any_element();
    }
    div()
        .debug_selector(|| "about-hero".to_owned())
        .w_full()
        .min_h(at(HERO_H))
        .child(hero_card())
        .child(developer(false))
        .child(identity(p, cx, false))
        .into_any_element()
}

/// The card itself: the paper the picture stands on and the glow around both. Its own shadow is
/// the theme's, plus a halo in the accent the person chose in Appearance, so the card follows the
/// accent rather than carrying a colour of its own.
fn hero_card() -> AnyElement {
    div()
        .absolute()
        .inset_0()
        .rounded(theme::r_card())
        .bg(theme::card_raised())
        .shadow(hero_shadow())
        .into_any_element()
}

/// The card's shadows: the raised paper's, then a wide, faint one in [`theme::signal`].
fn hero_shadow() -> Vec<BoxShadow> {
    let mut shadows = theme::elev_card();
    shadows.push(glow(
        if theme::is_dark() { 0.16 } else { 0.10 },
        theme::scaled_px(44.),
    ));
    shadows
}

/// A halo in the accent, as a shadow of the box it is put on: `alpha` of it, blurred by `blur`.
fn glow(alpha: f32, blur: gpui::Pixels) -> BoxShadow {
    BoxShadow {
        color: Rgba {
            a: alpha,
            ..theme::signal()
        }
        .into(),
        offset: point(px(0.), px(0.)),
        blur_radius: blur,
        spread_radius: px(0.),
        inset: false,
    }
}

/// The name, what the program is, the version's three pills and the two buttons, in the column
/// beside the picture.
fn identity(p: &Page<'_>, cx: &mut Context<SettingsPanel>, full: bool) -> AnyElement {
    // The name in the interface's language, and the one it is written with in Latin letters
    // beside it unless they are the same word (English says "Atheer" once).
    let name = t!("app.name").into_owned();
    let latin = name != "Atheer";
    div()
        .when(full, |d| d.w_full())
        .when(!full, |d| d.w(gpui::relative(1. - PHOTO_COL)))
        .flex()
        .flex_col()
        .gap(at(16.))
        .px(at(24.))
        .py(at(20.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(at(16.))
                .child(
                    // The mark in the colour the interface is drawn with (Appearance › icon
                    // colour), the same picture the sidebar shows, not one file for this page.
                    div()
                        .id("about-mark")
                        .flex_none()
                        .cursor_pointer()
                        .rounded(at(16.))
                        .bg(theme::paper())
                        .border_1()
                        .border_color(theme::line())
                        // The same light the picture has, behind the mark: the accent the person
                        // chose, so the card's two pictures sit in one light.
                        .shadow(vec![glow(
                            if theme::is_dark() { 0.34 } else { 0.20 },
                            at(34.),
                        )])
                        .p(at(10.))
                        .on_click(|_, _, cx| {
                            if MARK_CLICKS.fetch_add(1, Ordering::Relaxed) >= 4 {
                                cx.refresh_windows();
                            }
                        })
                        .child(crate::brand::about_card_mark(at(56.))),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(theme::s_6())
                        .child(
                            div()
                                .flex()
                                .items_baseline()
                                .gap(theme::s_8())
                                .child(
                                    div()
                                        .text_size(theme::fs_30())
                                        .font_weight(theme::FW_STRONG)
                                        .child(readable(name)),
                                )
                                .children(latin.then(|| {
                                    div()
                                        .text_size(theme::fs_20())
                                        .text_color(theme::text_subtle())
                                        .child(readable("Atheer"))
                                        .into_any_element()
                                })),
                        )
                        .child(
                            div()
                                .text_size(theme::fs_20())
                                .text_color(theme::text_muted())
                                .child(readable(t!(TAGLINE).into_owned())),
                        )
                        .child(version_pills(p.s.update_channel()))
                        .when(MARK_CLICKS.load(Ordering::Relaxed) >= 5, |d| {
                            d.child(
                                div()
                                    .pt(theme::s_4())
                                    .text_size(theme::fs_13())
                                    .text_color(theme::text_muted())
                                    .child(readable(EGG_LINE)),
                            )
                        }),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(at(8.))
                .child(
                    Button::new(
                        "about-check-updates",
                        t!("settings.about_check_updates").to_string(),
                    )
                    .variant(ButtonVariant::Primary)
                    .size(ButtonSize::Regular)
                    .h(at(46.))
                    .px(at(20.))
                    .text_size(theme::fs_20())
                    .icon(Icon::Refresh)
                    // The same check the update card runs: the answer lands in `UpdateState`,
                    // which this page draws, so the button reports what it found.
                    .on_click(|_, _, cx| {
                        let channel = crate::settings::SettingsStore::global(cx)
                            .read(cx)
                            .settings
                            .update_channel();
                        crate::update::start_check(channel, cx);
                    }),
                )
                .child(
                    Button::new("about-star", t!("settings.about_star_github").to_string())
                        .size(ButtonSize::Regular)
                        .h(at(46.))
                        .px(at(20.))
                        .text_size(theme::fs_20())
                        .icon(Icon::Github)
                        .on_click(|_, _, cx| {
                            super::super::update_page::open_url(crate::build_info::SOURCE_URL, cx);
                        }),
                ),
        )
        .child(author_line())
        .into_any_element()
}

/// Who wrote it, beside the program's own name: his name, what he does, what the program is for
/// and the handle he is known by. Written beside the picture rather than over it, so the picture
/// stays the file he sent.
fn author_line() -> AnyElement {
    div()
        .flex()
        .flex_wrap()
        .items_baseline()
        .gap_x(at(10.))
        .gap_y(at(2.))
        .child(
            div()
                .flex_none()
                .text_size(theme::fs_20())
                .font_weight(theme::FW_STRONG)
                .child(readable(t!("settings.about_author").into_owned())),
        )
        .child(
            div()
                .flex_none()
                .text_size(theme::fs_13())
                .text_color(theme::text_subtle())
                .child(readable(t!("settings.about_author_role_short").into_owned())),
        )
        .child(
            div()
                .flex_none()
                .text_size(theme::fs_13())
                .text_color(theme::text_subtle())
                .child(readable(t!("settings.about_author_line").into_owned())),
        )
        .child(pill(t!("settings.about_author_pill").into_owned()))
        .into_any_element()
}

/// The version's three pills: the number, the channel, the commit. Built from the build's own
/// facts, so a development copy says so and an empty commit is left out.
fn version_pills(channel: crate::build_info::Channel) -> AnyElement {
    let mut parts = vec![
        crate::build_info::VERSION.to_owned(),
        channel.label().into_owned(),
    ];
    if !crate::build_info::COMMIT.is_empty() {
        parts.push(crate::build_info::COMMIT.to_owned());
    }
    div()
        .font_family(theme::mono_font())
        .flex()
        .gap(at(6.))
        .children(parts.into_iter().map(pill))
        .into_any_element()
}

/// A small word in a rounded plate: a version, a channel, a licence.
fn pill(text: impl Into<SharedString>) -> AnyElement {
    div()
        .rounded_full()
        .bg(theme::wash())
        .px(at(9.))
        .py(at(3.))
        .text_size(theme::fs_14())
        .text_color(theme::text_muted())
        .child(readable(text))
        .into_any_element()
}

/// One icon of the interface's own set, drawn in `color`: the marks of the three cards and of
/// what changed, at the size the cards have room for.
fn mark(icon: Icon, color: Rgba) -> AnyElement {
    svg()
        .path(icon.path())
        .flex_none()
        .size(theme::icon())
        .text_color(color)
        .into_any_element()
}

/// The developer's picture: the file he sent, square, with its own background. It is drawn at its
/// own shape inside the card, standing on the card's foot, and nothing is drawn over it or behind
/// it: no cut-out, no halo, no gradient. His name and his line are written beside the program's
/// name in the other column rather than over the picture.
fn developer(narrow: bool) -> AnyElement {
    let photo = if narrow {
        at(HERO_H * 0.72)
    } else {
        at(HERO_H - 16.)
    };
    let picture = div()
        .flex_none()
        .rounded(at(14.))
        .child(crate::brand::author_photo(photo));
    if narrow {
        return div()
            .debug_selector(|| "about-developer".to_owned())
            .w_full()
            .rounded(theme::r_card())
            .bg(theme::card_raised())
            .shadow(hero_shadow())
            .p(at(20.))
            .flex()
            .justify_center()
            .child(picture)
            .into_any_element();
    }
    div()
        .debug_selector(|| "about-developer".to_owned())
        .absolute()
        .bottom_0()
        .w(gpui::relative(PHOTO_COL))
        .h(at(HERO_H))
        .flex()
        .items_end()
        .justify_center()
        .child(picture)
        .into_any_element()
}

/// One of the three cards under the big one: its own paper, rounded and raised.
fn panel(children: Vec<AnyElement>) -> AnyElement {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(at(12.))
        .p(at(16.))
        .rounded(theme::r_card())
        .bg(theme::card_raised())
        .shadow(panel_shadow())
        .children(children)
        .into_any_element()
}

/// A card's shadows: the raised paper's, then the accent's faint light around it, as the big card
/// has. Small enough not to read as a second border.
fn panel_shadow() -> Vec<BoxShadow> {
    let mut shadows = theme::elev_card();
    shadows.push(glow(
        if theme::is_dark() { 0.10 } else { 0.07 },
        theme::scaled_px(28.),
    ));
    shadows
}

/// A card's first line: its mark and its name.
fn card_head(icon: Icon, title: impl Into<SharedString>) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(at(8.))
        .child(
            div()
                .flex_none()
                .text_color(theme::signal())
                .child(mark(icon, theme::signal())),
        )
        .child(
            div()
                .text_size(theme::fs_15())
                .font_weight(theme::FW_STRONG)
                .child(readable(title)),
        )
        .into_any_element()
}

/// What changed in this version: three lines, each with the mark of what it is about, and the
/// way to the whole list at the card's foot.
fn changed_card(cx: &mut Context<SettingsPanel>) -> AnyElement {
    let link = Link::new(
        "whats-new-show",
        t!("settings.about_all_features").into_owned(),
    )
    .key_stop()
    .text_size(theme::fs_13())
    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
        cx.emit(SettingsEvent::WhatsNew(
            super::super::whats_new_page::Mode::Browse,
        ));
    }));
    panel(vec![
        card_head(Icon::Sparkle, t!("settings.about_changed").into_owned()),
        div()
            .flex()
            .flex_col()
            .gap(at(12.))
            .child(bullet(
                Icon::Font,
                t!("settings.about_changed_1").into_owned(),
                t!("settings.about_changed_1_desc").into_owned(),
            ))
            .child(bullet(
                Icon::TabsTop,
                t!("settings.about_changed_2").into_owned(),
                t!("settings.about_changed_2_desc").into_owned(),
            ))
            .child(bullet(
                Icon::Bolt,
                t!("settings.about_changed_3").into_owned(),
                t!("settings.about_changed_3_desc").into_owned(),
            ))
            .into_any_element(),
        div().flex_1().into_any_element(),
        div()
            .pt(theme::s_4())
            .flex()
            .items_center()
            .gap(theme::s_6())
            .child(link)
            .child(mark(Icon::ArrowRight, theme::signal()))
            .into_any_element(),
    ])
}

/// One line of what changed: its mark, then what it says over how it shows.
fn bullet(icon: Icon, title: String, desc: String) -> AnyElement {
    div()
        .flex()
        .items_start()
        .gap(theme::s_8())
        .child(
            div()
                .flex_none()
                .pt(theme::s_2())
                .text_color(theme::text_subtle())
                .child(mark(icon, theme::text_subtle())),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(theme::s_2())
                .child(
                    div()
                        .text_size(theme::fs_14())
                        .font_weight(theme::FW_STRONG)
                        .child(readable(title)),
                )
                .child(
                    div()
                        .text_size(theme::fs_13())
                        .text_color(theme::text_muted())
                        .child(readable(desc)),
                ),
        )
        .into_any_element()
}

/// The update's state, what the channel is, whether the highlights open by themselves after an
/// update, the way back to the welcome page, and which way the update was fetched.
fn updates_card(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let state = crate::update::UpdateState::get(cx);
    let channel = p.s.update_channel();
    let checked = p.s.update_checked.map(|checked| {
        super::super::update_page::last_checked_line(checked, p.panel.shell.as_ref())
    });
    let route = if p.s.update_route.trim().is_empty() {
        t!("settings.about_route_default").into_owned()
    } else {
        p.s.update_route.trim().to_owned()
    };
    panel(vec![
        card_head(
            Icon::Refresh,
            t!("settings.about_updates_diag").into_owned(),
        ),
        div()
            .flex()
            .flex_col()
            .gap(theme::s_4())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(theme::s_8())
                    .child(
                        div()
                            .text_size(theme::fs_13())
                            .font_weight(theme::FW_STRONG)
                            .child(readable(t!("settings.about_release_channel").into_owned())),
                    )
                    .child(pill(channel.label().into_owned())),
            )
            .child(
                div()
                    .text_size(theme::fs_12())
                    .text_color(state_color(&state))
                    .child(readable(super::super::update_page::summary(&state, false))),
            )
            .children(checked.map(|checked| {
                div()
                    .text_size(theme::fs_12())
                    .text_color(theme::text_subtle())
                    .child(readable(checked))
                    .into_any_element()
            }))
            .into_any_element(),
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(theme::s_12())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(theme::s_2())
                    .child(
                        div()
                            .text_size(theme::fs_13())
                            .font_weight(theme::FW_STRONG)
                            .child(readable(t!("settings.about_show_whats_new").into_owned())),
                    )
                    .child(
                        div()
                            .text_size(theme::fs_12())
                            .text_color(theme::text_muted())
                            .child(readable(
                                t!("settings.about_show_whats_new_desc").into_owned(),
                            )),
                    ),
            )
            .child(switch("whats-new-auto", p.s.whats_new_auto, |st| {
                st.whats_new_auto = !st.whats_new_auto;
            }))
            .into_any_element(),
        div()
            .flex()
            .child(
                Button::new(
                    "about-reopen-welcome",
                    t!("settings.about_reopen_welcome").to_string(),
                )
                .on_click(|_, window, cx| {
                    // Closing it puts the focus back on this button.
                    super::super::welcome::open_guide(window.focused(cx), window, cx);
                }),
            )
            .into_any_element(),
        div().flex_1().into_any_element(),
        div()
            .text_size(theme::fs_12())
            .text_color(theme::text_subtle())
            .child(readable(
                t!("settings.about_download_route", route = route).into_owned(),
            ))
            .into_any_element(),
    ])
}

/// The colour the update's state is written in: the accent when there is something to install,
/// the danger colour when the check or the download failed, the quiet grey otherwise.
fn state_color(state: &crate::update::UpdateState) -> Rgba {
    match state {
        crate::update::UpdateState::UpToDate => theme::synced(),
        crate::update::UpdateState::Available(_)
        | crate::update::UpdateState::Downloading(..)
        | crate::update::UpdateState::Ready(..) => theme::signal(),
        crate::update::UpdateState::Canceled(..) | crate::update::UpdateState::Failed(_) => {
            theme::danger()
        }
        crate::update::UpdateState::Idle | crate::update::UpdateState::Checking => {
            theme::text_muted()
        }
    }
}

/// Where the sources and the licences are: the card says what the program is under and whose
/// work it stands on, and opens the page that carries the notice, the texts and every credit.
fn source_card(cx: &mut Context<SettingsPanel>) -> AnyElement {
    let upstream = crate::build_info::UPSTREAM;
    panel(vec![
        card_head(
            Icon::Terminal,
            t!("settings.about_source_attribution").into_owned(),
        ),
        div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap(theme::s_8())
            .child(pill(upstream.license))
            .child(credit_line(
                t!(
                    "settings.about_built_on",
                    project = upstream.what,
                    holder = upstream.holder
                )
                .into_owned(),
            ))
            .into_any_element(),
        div().flex_1().into_any_element(),
        div()
            .debug_selector(|| "about-licenses-card".to_owned())
            .flex()
            .items_center()
            .gap(theme::s_6())
            .child(
                Link::new(
                    "about-licenses-page",
                    t!("settings.about_open_licenses").into_owned(),
                )
                .key_stop()
                .text_size(theme::fs_13())
                .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                    panel.show_category(super::registry::PageId::Licenses.ix(), cx);
                })),
            )
            .child(mark(Icon::ArrowRight, theme::signal()))
            .into_any_element(),
    ])
}

/// A line of the attribution card: a small dot and what it says.
fn credit_line(text: impl Into<SharedString>) -> AnyElement {
    div()
        .flex()
        .items_start()
        .gap(theme::s_8())
        .child(
            div()
                .text_size(theme::fs_12())
                .text_color(theme::text_subtle())
                .child("•"),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(theme::fs_12())
                .text_color(theme::text_muted())
                .child(readable(text)),
        )
        .into_any_element()
}

/// The notices, across the page's foot: both copyright holders and the licence in one line, and
/// the way to the page that carries the whole notice, the texts and whose work this stands on.
fn about_footer(cx: &mut Context<SettingsPanel>) -> AnyElement {
    let line = t!(
        "settings.about_copyright_line",
        year = crate::build_info::COPYRIGHT_YEAR,
        holders = format!(
            "{} & {}",
            crate::build_info::UPSTREAM_HOLDER,
            crate::build_info::MODIFICATIONS_HOLDER
        )
    )
    .into_owned();
    let license = crate::build_info::UPSTREAM.license;
    div()
        .debug_selector(|| "about-footer".to_owned())
        .w_full()
        .px(theme::s_16())
        .flex()
        .items_center()
        .justify_center()
        .flex_wrap()
        .gap_x(theme::s_8())
        .gap_y(theme::s_2())
        // Ahmed's signature beside the copyright: the words are the whole of the line without it.
        .children(
            crate::brand::supplied(
                crate::brand::SIGNATURE,
                crate::brand::SIGNATURE_ASPECT,
                theme::scaled_px(20.),
            )
            .map(|signature| {
                div()
                    .debug_selector(|| "about-signature".to_owned())
                    .flex_none()
                    .child(signature)
                    .into_any_element()
            }),
        )
        .child(
            div()
                .text_size(theme::fs_12())
                .text_color(theme::text_subtle())
                .child(readable(format!("{line} \u{b7} {license}"))),
        )
        .child(
            Link::new(
                "about-licenses",
                t!("settings.about_open_licenses").into_owned(),
            )
            .key_stop()
            .text_size(theme::fs_12())
            .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                panel.show_category(super::registry::PageId::Licenses.ix(), cx);
            })),
        )
        .into_any_element()
}

/// Settings \u203a Sources and licenses: what this program is under and where its source is, whose
/// work it stands on, and the texts themselves. It is a page of its own: the About page says what
/// the program is, this one says what it rests on, and the licence is one press from either.
pub(super) fn licenses_page(_: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(at(16.))
        .max_w(theme::scaled_px(1120.))
        .child(program_card())
        .child(built_on_card())
        .child(texts_card())
        .into_any_element()
}

/// This program: its licence, where its source is, whose copyright it carries and the terms its
/// changes come under.
fn program_card() -> AnyElement {
    let upstream = crate::build_info::UPSTREAM;
    let source = crate::build_info::SOURCE_URL;
    panel(vec![
        card_head(Icon::Terminal, t!("settings.licenses_program").into_owned()),
        div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap(theme::s_8())
            .child(pill(upstream.license))
            .child(
                Link::new("licenses-source", source)
                    .key_stop()
                    .text_size(theme::fs_12())
                    .on_click(move |_, _, cx| {
                        super::super::update_page::open_url(source, cx);
                    }),
            )
            .into_any_element(),
        div()
            .flex()
            .flex_col()
            .gap(theme::s_6())
            .child(credit_line(
                t!(
                    "settings.about_copyright_line",
                    year = crate::build_info::COPYRIGHT_YEAR,
                    holders = format!(
                        "{} & {}",
                        crate::build_info::UPSTREAM_HOLDER,
                        crate::build_info::MODIFICATIONS_HOLDER
                    )
                )
                .into_owned(),
            ))
            .child(credit_line(
                t!(
                    "settings.licenses_modifications",
                    year = crate::build_info::COPYRIGHT_YEAR,
                    holder = crate::build_info::MODIFICATIONS_HOLDER
                )
                .into_owned(),
            ))
            .into_any_element(),
        div()
            .debug_selector(|| "licenses-legal".to_owned())
            .text_size(theme::fs_12())
            .text_color(theme::text_subtle())
            .child(readable(t!("settings.about_legal").into_owned()))
            .into_any_element(),
    ])
}

/// Whose work this program rests on, each with the address of its source: the project it was
/// built on, then the parts taken from elsewhere, each as `build_info` records it.
fn built_on_card() -> AnyElement {
    let upstream = crate::build_info::UPSTREAM;
    panel(vec![
        card_head(Icon::Folder, t!("settings.licenses_built_on").into_owned()),
        credit_link_line(
            "licenses-upstream".into(),
            t!(
                "settings.about_built_on",
                project = upstream.what,
                holder = upstream.holder
            )
            .into_owned(),
            upstream.url,
        ),
        div()
            .flex()
            .flex_col()
            .gap(theme::s_6())
            .children(crate::build_info::DOCK.iter().map(|dock| {
                credit_link_line(
                    format!("licenses-dock-{}", dock.what).into(),
                    t!(
                        "settings.about_dock_by",
                        project = dock.what,
                        license = dock.license
                    )
                    .into_owned(),
                    dock.url,
                )
            }))
            .into_any_element(),
    ])
}

/// The texts themselves: the notice the licence asks to travel with every copy, and the way to
/// the whole of them, written out where any PC opens them.
fn texts_card() -> AnyElement {
    panel(vec![
        card_head(Icon::FileExt, t!("settings.licenses_texts").into_owned()),
        div()
            .text_size(theme::fs_12())
            .text_color(theme::text_muted())
            .child(readable(t!("settings.licenses_texts_note").into_owned()))
            .into_any_element(),
        div()
            .id("licenses-notice")
            .debug_selector(|| "licenses-notice".to_owned())
            .max_h(at(190.))
            .overflow_y_scroll()
            .rounded(theme::r_card())
            .bg(theme::wash())
            .p(theme::s_12())
            .text_size(theme::fs_12())
            .text_color(theme::text_muted())
            .child(crate::build_info::notice_text().to_owned())
            .into_any_element(),
        div()
            .flex()
            .items_center()
            .gap(theme::s_6())
            .child(
                Link::new(
                    "licenses-open-full",
                    t!("settings.licenses_open_full").into_owned(),
                )
                .key_stop()
                .text_size(theme::fs_13())
                .on_click(|_, _, cx| open_licenses(cx)),
            )
            .child(mark(Icon::ArrowRight, theme::signal()))
            .into_any_element(),
    ])
}

/// A credit line with the address of the work it names at its end.
fn credit_link_line(id: SharedString, text: String, url: &'static str) -> AnyElement {
    div()
        .flex()
        .items_start()
        .gap(theme::s_8())
        .child(
            div()
                .text_size(theme::fs_12())
                .text_color(theme::text_subtle())
                .child("\u{2022}"),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(theme::fs_12())
                .text_color(theme::text_muted())
                .child(readable(text)),
        )
        .child(
            Link::new(id, url)
                .key_stop()
                .text_size(theme::fs_12())
                .on_click(move |_, _, cx| {
                    super::super::update_page::open_url(url, cx);
                }),
        )
        .into_any_element()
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
