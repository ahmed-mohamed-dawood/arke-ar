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
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use gpui::{
    AnyElement, BoxShadow, ClickEvent, ClipboardItem, Context, Entity, Focusable as _, Rgba,
    SharedString, Window, div, point, prelude::*, px, svg,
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

/// Set for the two seconds after the licence page's button copies the download's link: the button
/// says what it did, then says what it does. Page-local, as the counter below is.
static COPIED: AtomicBool = AtomicBool::new(false);

/// Said on the fifth click, in the owner's own words.
const EGG_LINE: &str = "مفيش شركة ورا البرنامج ده. فيه واحد اسمه أحمد، ولسه بيظبط فيه دلوقتي.";

/// What Arke is, under its name: a file explorer for Windows, or for Linux.
const TAGLINE: &str = if cfg!(windows) {
    "settings.about_tagline"
} else {
    "settings.about_tagline_linux"
};

/// The page's own scale: a length here is the reference's own number, at the window's scale.
const PAGE: f32 = 1.;

/// A length of the reference's page, at this window's scale.
fn at(base: f32) -> gpui::Pixels {
    theme::scaled_px(base * PAGE)
}

/// How far his head stands out of the card's top edge, at 100%: the reference's own shape, the
/// crown of his head above the paper.
const BLEED: f32 = 40.;

/// His picture's shape, from the file the project carries (528x628): its width for its height, so
/// the picture is drawn at its own proportions whatever the card's height is and nothing in it is
/// squeezed.
const PORTRAIT_ASPECT: f32 = 528. / 628.;

/// The hero's share of the room between the title row and the foot: the reference gives it 243 of
/// 556, and half the room (held under [`HERO_MAX`]) keeps his picture the page's first thing on a
/// tall window instead of stretching the three cards over empty paper.
const HERO_SHARE: f32 = 0.5;

/// The least the hero is drawn at, at 100%: the card holds the mark, the name, the tagline, the
/// pills, the two buttons and his name and line under them.
const HERO_MIN: f32 = 246.;

/// The most the hero grows: past this his picture would take the card's whole width and the three
/// cards under it would lose the room they need.
const HERO_MAX: f32 = 330.;

/// What the settings panel draws above the page, at 100%: the window's bar, the search row, the
/// page's title and the panel's top padding. Measured on the page as it stands, so the page's own
/// block fills the window under it instead of ending two thirds down it.
const CHROME_TOP: f32 = 128.;

/// The foot's line, at 100%: one line of 11 px text and the room round it.
const FOOT_H: f32 = 24.;

/// The smallest block the page draws itself at, for a window too short to hold the design: the
/// page scrolls there rather than squeezing the cards into nothing.
const BLOCK_MIN: f32 = 470.;

/// The page, as Ahmed drew it: one wide card holding the program and the person in it, the three
/// cards under it, and the notices across the foot. One column in a narrow window: the words in a
/// card of their own with the picture in a card under them, and the three cards stacked.
pub(super) fn header(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    // Hams tells the story the first time this page is opened, and only once.
    crate::hams::open_story_once(cx);
    let narrow = p.window.viewport_size().width < one_column_below();
    if narrow {
        return div()
            .flex()
            .flex_col()
            .gap(at(14.))
            .max_w(theme::scaled_px(1120.))
            .font_family(crate::BUNDLED_UI_FONT)
            .child(hero(p, cx, true, at(HERO_MIN), at(210.)))
            .child(
                div()
                    .debug_selector(|| "about-cards".to_owned())
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(at(14.))
                    .child(changed_card(cx))
                    .child(updates_card(p, cx))
                    .child(source_card(cx)),
            )
            .into_any_element();
    }
    // The window is one screen with no scroll: the page's block is as tall as the window under the
    // panel's own rows, the hero takes the share the reference gives it, and the three cards take
    // the rest, so the page ends on its foot at the window's foot.
    let block = page_block_h(p);
    let inner = block - at(BLEED);
    let hero_h = px((f32::from(inner) * HERO_SHARE).clamp(HERO_MIN, HERO_MAX));
    let photo_w = px(f32::from(hero_h + at(BLEED)) * PORTRAIT_ASPECT);
    div()
        .flex()
        .flex_col()
        .gap(at(14.))
        .max_w(theme::scaled_px(1120.))
        .h(block)
        // Room over the card for his head: the picture stands out of the card's top edge, so the
        // page keeps that much empty paper above it and nothing is cut at the scroll's top.
        .pt(at(BLEED))
        .font_family(crate::BUNDLED_UI_FONT)
        .child(hero(p, cx, false, hero_h, photo_w))
        .child(
            div()
                .debug_selector(|| "about-cards".to_owned())
                .w_full()
                .flex_1()
                .min_h_0()
                .flex()
                .gap(at(14.))
                .items_stretch()
                .child(changed_card(cx))
                .child(updates_card(p, cx))
                .child(source_card(cx)),
        )
        .into_any_element()
}

/// The height of the page's own block: the window less what the settings panel draws above the
/// page, its padding under it, the gap before the foot's row and the foot itself. The reference is
/// one screen with no scroll, so the page is measured against the window rather than against its
/// content.
fn page_block_h(p: &Page<'_>) -> gpui::Pixels {
    let window = f32::from(p.window.viewport_size().height);
    let above = f32::from(theme::scaled_px(CHROME_TOP));
    let below =
        f32::from(theme::s_32()) + f32::from(theme::s_4()) + f32::from(theme::scaled_px(FOOT_H));
    px((window - above - below).max(BLOCK_MIN))
}

/// The hero: the program's identity and the two things one does from here on the side the layout
/// starts at, and his picture at the side it ends at - its edges dissolved into the card and its
/// foot on the card's foot - with his name and his line beside it. The layers are drawn in that
/// order: the card's paper, the accent's light, the words, then the picture on top.
fn hero(
    p: &Page<'_>,
    cx: &mut Context<SettingsPanel>,
    narrow: bool,
    hero_h: gpui::Pixels,
    photo_w: gpui::Pixels,
) -> AnyElement {
    if narrow {
        return div()
            .debug_selector(|| "about-hero".to_owned())
            .w_full()
            .flex()
            .flex_col()
            .gap(at(14.))
            .child(
                div()
                    .w_full()
                    .rounded(theme::r_card())
                    .bg(theme::card_raised())
                    .border_1()
                    .border_color(theme::line())
                    .shadow(hero_shadow())
                    .child(identity(p, true, photo_w)),
            )
            .child(
                div()
                    .debug_selector(|| "about-photo".to_owned())
                    .w_full()
                    .flex()
                    .justify_center()
                    .rounded(theme::r_card())
                    .bg(theme::card_raised())
                    .border_1()
                    .border_color(theme::line())
                    .shadow(hero_shadow())
                    .p(at(16.))
                    .child(crate::brand::author_portrait(
                        photo_w,
                        px(f32::from(photo_w) / PORTRAIT_ASPECT),
                    )),
            )
            .into_any_element();
    }
    div()
        .debug_selector(|| "about-hero".to_owned())
        .w_full()
        .flex_none()
        .h(hero_h)
        .child(hero_card())
        .child(hero_glow(photo_w))
        .child(identity(p, false, photo_w))
        .child(portrait(hero_h, photo_w))
        .into_any_element()
}

/// The card itself: the matte paper the picture stands on. Its own shadow is the theme's, plus the
/// accent's light thrown wide, so the card follows the colour the person chose.
fn hero_card() -> AnyElement {
    div()
        .absolute()
        .inset_0()
        .rounded(theme::r_card())
        .bg(theme::card_raised())
        .border_1()
        .border_color(theme::line())
        .shadow(hero_shadow())
        .into_any_element()
}

/// The light behind him: the accent, thrown wide and faint behind the head, so his hair reads
/// against the card. Drawn under the picture, over the card's paper, and kept inside the paper's
/// edge - the light is the card's, the picture is what stands out of it.
///
/// Its centre is the head, not the card: the glow is a shadow of a circle drawn round the head,
/// at the document's two strengths - the focused one, then the wide faint one around it.
fn hero_glow(photo_w: gpui::Pixels) -> AnyElement {
    div()
        .debug_selector(|| "about-glow".to_owned())
        .absolute()
        .inset_0()
        .rounded(theme::r_card())
        .overflow_hidden()
        .child(
            // The light's centre is his head, not the card: the box it is thrown from is as wide as
            // the picture and stands where the head is, so the card brightens round him and the
            // paper's edge never shows as a ring.
            div()
                .absolute()
                .left(at(24.))
                .top(at(-30.))
                .w(photo_w)
                .h(photo_w)
                .rounded_full()
                // One light in both themes: the dark reference's own quiet drawing, not a second,
                // louder one for the light theme - a wash across the card read as a stain.
                .shadow(vec![
                    glow_spread(0.34, at(180.), at(-60.)),
                    glow_spread(0.13, at(300.), at(-40.)),
                    glow_spread(0.07, at(440.), at(-8.)),
                ]),
        )
        .into_any_element()
}

/// His picture: the project's cut-out, its edges dissolved into the card, its foot on the card's
/// foot and the crown of his head out of the card's top edge by [`BLEED`] - no frame, no paper of
/// its own, nothing drawn over it.
fn portrait(hero_h: gpui::Pixels, photo_w: gpui::Pixels) -> AnyElement {
    let photo_h = hero_h + at(BLEED);
    div()
        .debug_selector(|| "about-photo".to_owned())
        .absolute()
        .bottom_0()
        .left_0()
        .w(photo_w)
        .h(photo_h)
        .child(crate::brand::author_portrait(photo_w, photo_h))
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
        .text_size(theme::fs_11())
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

/// The card's shadows: the raised paper's, then the accent's light thrown wide and quiet around the
/// card's edges - the ambient half of the page's glow.
fn hero_shadow() -> Vec<BoxShadow> {
    let mut shadows = theme::elev_card();
    shadows.push(glow(
        if theme::is_dark() { 0.14 } else { 0.12 },
        theme::scaled_px(120.),
    ));
    shadows.push(glow(
        if theme::is_dark() { 0.10 } else { 0.09 },
        theme::scaled_px(220.),
    ));
    shadows
}

/// A halo in the accent, as a shadow of the box it is put on: `alpha` of it, blurred by `blur`.
fn glow(alpha: f32, blur: gpui::Pixels) -> BoxShadow {
    glow_spread(alpha, blur, px(0.))
}

/// The same halo, from a box drawn smaller than the one it sits on: a negative `spread` pulls the
/// light in, so its brightest edge starts under the picture instead of showing as a ring.
fn glow_spread(alpha: f32, blur: gpui::Pixels, spread: gpui::Pixels) -> BoxShadow {
    BoxShadow {
        color: Rgba {
            a: alpha,
            ..theme::signal()
        }
        .into(),
        offset: point(px(0.), px(0.)),
        blur_radius: blur,
        spread_radius: spread,
        inset: false,
    }
}

/// The card's words, on the side the layout starts at: the mark, the name, what the program is,
/// the version's three pills and the two buttons at the top, and his name and his line at the foot,
/// beside the picture. The left padding is the picture's width, so no word runs under his shoulder.
fn identity(p: &Page<'_>, full: bool, photo_w: gpui::Pixels) -> AnyElement {
    div()
        .debug_selector(|| "about-identity".to_owned())
        .when(full, |d| d.w_full())
        .when(!full, |d| d.flex_1().min_w_0())
        .flex()
        .flex_col()
        .justify_between()
        .gap(at(12.))
        .p(at(18.))
        .when(!full, |d| d.pl(photo_w + at(16.)))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(at(12.))
                // Hams explains this page from the card's own corner, and tells his story again
                // when the button beside him asks. Drawn as the page's other controls are drawn
                // (a line and the paper), so it reads as something to press, not as a label.
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(at(8.))
                        .child(crate::hams::badge("about.page"))
                        .child(
                            div()
                                .id("hams-tell-again")
                                .px(at(10.))
                                .py(at(4.))
                                .rounded(theme::r_8())
                                .border_1()
                                .border_color(theme::line())
                                .bg(theme::paper())
                                .text_size(theme::fs_12())
                                .text_color(theme::text())
                                .cursor_pointer()
                                .child(t!("guide.story.again").into_owned())
                                // The same call the button beside the card made before it moved
                                // inside: `identity` draws no state of its own, so it hands the
                                // click straight to the window's `App`.
                                .on_click(|_, _, cx| crate::hams::tell(cx)),
                        ),
                )
                .child(identity_head(p))
                .child(identity_buttons()),
        )
        .child(author_block())
        .into_any_element()
}

/// The card's first line: the mark in the colour the interface is drawn with, then the name, what
/// the program is and the version's three pills.
fn identity_head(p: &Page<'_>) -> AnyElement {
    // The name in the interface's language, and the one it is written with in Latin letters
    // beside it unless they are the same word (English says "Atheer" once).
    let name = t!("app.name").into_owned();
    let latin = name != "Atheer";
    div()
        .flex()
        .items_center()
        .gap(at(16.))
        .child(
            // The mark in the colour the interface is drawn with (Appearance › icon colour), the
            // same picture the sidebar shows, not one file for this page.
            div()
                .id("about-mark")
                .flex_none()
                .cursor_pointer()
                .rounded(at(12.))
                .bg(theme::paper())
                .border_1()
                .border_color(theme::line())
                // The same light the picture has, behind the mark: the accent the person chose, so
                // the card's two pictures sit in one light.
                .shadow(vec![glow(if theme::is_dark() { 0.34 } else { 0.28 }, at(24.))])
                .p(at(8.))
                .on_click(|_, _, cx| {
                    if MARK_CLICKS.fetch_add(1, Ordering::Relaxed) >= 4 {
                        cx.refresh_windows();
                    }
                })
                .child(crate::brand::about_card_mark(at(42.))),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(at(8.))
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
                                .text_size(theme::fs_15())
                                .text_color(theme::text_subtle())
                                .child(readable("Atheer"))
                                .into_any_element()
                        })),
                )
                .child(
                    div()
                        .text_size(theme::fs_14())
                        .text_color(theme::text_muted())
                        .child(readable(t!(TAGLINE).into_owned())),
                )
                .child(version_pills(p.s.update_channel()))
                .when(MARK_CLICKS.load(Ordering::Relaxed) >= 5, |d| {
                    d.child(
                        div()
                            .pt(theme::s_4())
                            .text_size(theme::fs_12())
                            .text_color(theme::text_muted())
                            .child(readable(EGG_LINE)),
                    )
                }),
        )
        .into_any_element()
}

/// The two things one does from here, side by side and of one width: the update check, filled in the
/// accent, and the star, outlined.
fn identity_buttons() -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(at(10.))
        .child(
            Button::new(
                "about-check-updates",
                t!("settings.about_check_updates").to_string(),
            )
            .variant(ButtonVariant::Primary)
            .size(ButtonSize::Regular)
            .h(at(40.))
            .px(at(18.))
            .text_size(theme::fs_14())
            .icon(Icon::Refresh)
            // The same check the update card runs: the answer lands in `UpdateState`, which
            // this page draws, so the button reports what it found.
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
                .h(at(40.))
                .px(at(18.))
                .text_size(theme::fs_14())
                .icon(Icon::Github)
                .on_click(|_, _, cx| {
                    super::super::update_page::open_url(crate::build_info::SOURCE_URL, cx);
                }),
        )
        .into_any_element()
}

/// Who wrote it, at the foot of the card beside the picture, in the reference's two lines: his
/// name with what he does on its own baseline beside it, then what the program is for and the
/// handle he is known by under it. Written here only, so the page says his name once.
fn author_block() -> AnyElement {
    div()
        .debug_selector(|| "about-author".to_owned())
        .flex()
        .flex_col()
        .gap(at(6.))
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(at(10.))
                .child(
                    div()
                        .flex_none()
                        .text_size(theme::fs_24())
                        .font_weight(theme::FW_STRONG)
                        .child(readable(t!("settings.about_author").into_owned())),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(theme::fs_13())
                        .text_color(theme::text_muted())
                        .child(readable(
                            t!("settings.about_author_role_short").into_owned(),
                        )),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(at(10.))
                .child(
                    div()
                        .flex_none()
                        .text_size(theme::fs_13())
                        .text_color(theme::text_subtle())
                        .child(readable(t!("settings.about_author_line").into_owned())),
                )
                .child(pill(t!("settings.about_author_pill").into_owned())),
        )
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
        .px(at(8.))
        .py(at(3.))
        .text_size(theme::fs_11())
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

/// One of the cards of the licences page: a share of the page, so the three line up.
fn panel(children: Vec<AnyElement>) -> AnyElement {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        // The three cards are drawn one height; the room a taller window gives them is spread
        // between their lines, as the reference spreads it, rather than left in one block.
        .justify_between()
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
        if theme::is_dark() { 0.12 } else { 0.10 },
        theme::scaled_px(110.),
    ));
    shadows.push(glow(
        if theme::is_dark() { 0.09 } else { 0.08 },
        theme::scaled_px(200.),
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
                .text_size(theme::fs_13())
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
    .text_size(theme::fs_12())
    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
        cx.emit(SettingsEvent::WhatsNew(
            super::super::whats_new_page::Mode::Browse,
        ));
    }));
    panel(vec![
        div()
            .flex()
            .flex_col()
            .gap(at(12.))
            .child(card_head(
                Icon::Sparkle,
                t!("settings.about_changed").into_owned(),
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(at(8.))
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
            )
            .into_any_element(),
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
                        .text_size(theme::fs_12())
                        .font_weight(theme::FW_STRONG)
                        .child(readable(title)),
                )
                .child(
                    div()
                        .text_size(theme::fs_11())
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
        div()
            .flex()
            .flex_col()
            .gap(at(12.))
            .child(card_head(
                Icon::Refresh,
                t!("settings.about_updates_diag").into_owned(),
            ))
            .child(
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
                                    .text_size(theme::fs_12())
                                    .font_weight(theme::FW_STRONG)
                                    .child(readable(
                                        t!("settings.about_release_channel").into_owned(),
                                    )),
                            )
                            .child(pill(channel.label().into_owned())),
                    )
                    .child(
                        div()
                            .text_size(theme::fs_11())
                            .text_color(state_color(&state))
                            .child(readable(super::super::update_page::summary(&state, false))),
                    )
                    .children(checked.map(|checked| {
                        div()
                            .text_size(theme::fs_11())
                            .text_color(theme::text_subtle())
                            .child(readable(checked))
                            .into_any_element()
                    }))
                    .into_any_element(),
            )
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
                            .text_size(theme::fs_12())
                            .font_weight(theme::FW_STRONG)
                            .child(readable(t!("settings.about_show_whats_new").into_owned())),
                    )
                    .child(
                        div()
                            .text_size(theme::fs_11())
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
                .h(at(28.))
                .text_size(theme::fs_12())
                .on_click(|_, window, cx| {
                    // Closing it puts the focus back on this button.
                    super::super::welcome::open_guide(window.focused(cx), window, cx);
                }),
            )
            .into_any_element(),
        div()
            .text_size(theme::fs_11())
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
                .text_size(theme::fs_12())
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
                .text_size(theme::fs_11())
                .text_color(theme::text_subtle())
                .child("•"),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(theme::fs_11())
                .text_color(theme::text_muted())
                .child(readable(text)),
        )
        .into_any_element()
}

/// The page's foot, drawn last (the registry's own row): the copyright line and the way to the
/// licences, so the page ends on one line rather than on a strip of settings under it.
pub(super) fn foot(_: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    about_footer(cx)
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
        .child(foot_dot())
        .child(
            div()
                .text_size(theme::fs_11())
                .text_color(theme::text_subtle())
                .child(readable(format!("{line} \u{b7} {license}"))),
        )
        .child(
            Link::new(
                "about-licenses",
                t!("settings.about_open_licenses").into_owned(),
            )
            .key_stop()
            .text_size(theme::fs_11())
            .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                panel.show_category(super::registry::PageId::Licenses.ix(), cx);
            })),
        )
        .into_any_element()
}

/// The dot the foot puts between its parts: the reference's `·`, in the quiet grey.
fn foot_dot() -> AnyElement {
    div()
        .flex_none()
        .text_size(theme::fs_11())
        .text_color(theme::text_subtle())
        .child("\u{00B7}")
        .into_any_element()
}

/// Settings \u203a Sources and licenses: what this program is under and where its source is, whose
/// work it stands on, and the texts themselves. It is a page of its own: the About page says what
/// the program is, this one says what it rests on, and the licence is one press from either.
pub(super) fn licenses_page(_: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(at(16.))
        .max_w(theme::scaled_px(1120.))
        .child(program_card(cx))
        .child(built_on_card())
        .child(texts_card())
        .into_any_element()
}

/// This program: its licence, where its source is, whose copyright it carries and the terms its
/// changes come under.
fn program_card(cx: &mut Context<SettingsPanel>) -> AnyElement {
    let upstream = crate::build_info::UPSTREAM;
    let source = crate::build_info::SOURCE_URL;
    // The page that redraws when the button has said it copied, and again when it says what it
    // does: the button's handler holds an `App`, which knows the page by its id.
    let page = cx.entity().entity_id();
    // The newest release's page, from the same repository the update check reads
    // (`build_info::RELEASES_REPO`): empty when the build has no releases to point at, and then
    // the button that copies the link is not drawn at all.
    let releases = crate::build_info::RELEASES_REPO;
    let download = format!("https://github.com/{releases}/releases/latest");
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
        // The two things one does with the program itself, kept here rather than on the About
        // page: hand its link on, or open where it lives.
        div()
            .flex()
            .gap(theme::s_8())
            .when(!releases.is_empty(), |d| {
                d.child(
                    div().flex_1().min_w_0().child(
                        Button::new(
                            "licenses-copy-download",
                            if COPIED.load(Ordering::Relaxed) {
                                t!("settings.about_copied").to_string()
                            } else {
                                t!("settings.about_copy_download").to_string()
                            },
                        )
                        .variant(ButtonVariant::Primary)
                        .size(ButtonSize::Regular)
                        .w_full()
                        .h(at(30.))
                        .px(at(10.))
                        .text_size(theme::fs_12())
                        .icon(Icon::Copy)
                        .on_click({
                            let link = download.clone();
                            move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(link.clone()));
                                // The button says it copied, and says so on itself: no toast, no
                                // sound.
                                COPIED.store(true, Ordering::Relaxed);
                                cx.notify(page);
                                let (tx, rx) = flume::bounded::<()>(1);
                                // Two seconds on a thread of its own, so the page keeps drawing.
                                std::thread::spawn(move || {
                                    std::thread::sleep(std::time::Duration::from_secs(2));
                                    let _ = tx.send(());
                                });
                                cx.spawn(async move |cx| {
                                    if rx.recv_async().await.is_err() {
                                        return;
                                    }
                                    COPIED.store(false, Ordering::Relaxed);
                                    cx.update(|cx| cx.notify(page));
                                })
                                .detach();
                            }
                        }),
                    ),
                )
            })
            .child(
                div().flex_1().min_w_0().child(
                    Button::new(
                        "licenses-open-github",
                        t!("settings.about_github").to_string(),
                    )
                    .variant(ButtonVariant::Standard)
                    .size(ButtonSize::Regular)
                    .w_full()
                    .h(at(30.))
                    .px(at(10.))
                    .text_size(theme::fs_12())
                    .icon(Icon::Github)
                    .on_click(|_, _, cx| {
                        super::super::update_page::open_url(crate::build_info::SOURCE_URL, cx);
                    }),
                ),
            )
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
