// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Settings › About and updates, drawn as Atheer's own page: a hero card with the author's
//! portrait, three cards under it, and the credit line at the bottom. One screen, no scrolling.
//!
//! The page is Arabic and right to left: the portrait sits on the left edge and the text on the
//! right, so the portrait is mirrored (the files in `assets/brand` are flipped) to look towards
//! the mark. The version, the channel and the commit come from `build_info`, never from a
//! constant, so a built copy always shows what it is.

use std::sync::{Arc, LazyLock};

use gpui::{
    AnyElement, ClickEvent, Context, Entity, Image, ImageFormat, IntoElement, ParentElement,
    SharedString, Styled, Window, div, img, prelude::*,
};

use rust_i18n::t;

use crate::text_input::{InputEvent, TextInput};

use super::rows::{readable, set, switch, text_button};
use super::{Page, SettingsPanel};
use crate::build_info::{self, Channel};
use crate::theme;

/// The author's portrait: one photograph, cut out, in four variants. He faces the middle of the card,
/// so the Arabic page (photo on the left) uses the original and the English page (photo on the right)
/// uses the mirror. Dark takes the grayscale of the same frame; the grey is baked into the file, not
/// filtered at draw time.
static AUTHOR_AR: LazyLock<Arc<Image>> =
    LazyLock::new(|| png(include_bytes!("../../../assets/brand/atheer-author-ar.png")));
static AUTHOR_AR_BW: LazyLock<Arc<Image>> = LazyLock::new(|| {
    png(include_bytes!(
        "../../../assets/brand/atheer-author-ar-bw.png"
    ))
});
static AUTHOR_EN: LazyLock<Arc<Image>> =
    LazyLock::new(|| png(include_bytes!("../../../assets/brand/atheer-author-en.png")));
static AUTHOR_EN_BW: LazyLock<Arc<Image>> = LazyLock::new(|| {
    png(include_bytes!(
        "../../../assets/brand/atheer-author-en-bw.png"
    ))
});
/// Atheer's mark, rendered from its own SVG (the one in the design) at 2x.
static GLOW: LazyLock<Arc<Image>> =
    LazyLock::new(|| png(include_bytes!("../../../assets/brand/atheer-glow.png")));
static MARK: LazyLock<Arc<Image>> =
    LazyLock::new(|| png(include_bytes!("../../../assets/brand/atheer-96.png")));

fn png(bytes: &'static [u8]) -> Arc<Image> {
    Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec()))
}

// Hero card: 241 px tall at 100%, as the design measured it.
fn hero_h() -> gpui::Pixels {
    theme::scaled_px(241.)
}

/// How far the author's picture runs past the card's foot, design px. The file is cut at its own
/// bottom edge (the body has no transparent margin under it), so the picture is drawn taller than
/// the card and that cut falls outside the card, where the card's edge hides it. The head stays
/// inside: the picture starts at the card's top edge, never above it.
fn portrait_bleed() -> gpui::Pixels {
    theme::scaled_px(40.)
}
fn card_h() -> gpui::Pixels {
    theme::scaled_px(311.)
}
fn card_r() -> gpui::Pixels {
    theme::scaled_px(16.)
}

/// The hero: the mark, the name, the tagline, the three pills, the two buttons, the author's own
/// lines under them, and the portrait beside it.
/// Whether the page is too narrow for the two halves to stand side by side. The settings page is
/// the window minus its sidebar and its own margins, and at 1024 the halves have about 780 px
/// between them: the portrait's half alone is 430, so the text beside it is clipped mid-sentence.
/// Below this the hero stacks, the cards stack, and nothing is cut.
fn narrow(window: &gpui::Window) -> bool {
    f32::from(window.bounds().size.width) < 1100.0
}

pub(super) fn hero(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let channel = build_info::built_channel().unwrap_or(Channel::Stable);
    let rtl = atheer_ui::direction::is_rtl();
    let narrow = narrow(p.window);

    // The Atheer half: the identity, what the program is, and the two things a reader does here.
    // It takes the free room beside the portrait only where there is a portrait beside it: in a
    // column, `flex_1` and `h_full` have nothing to divide, and they stretched the card into a box
    // with a void in the middle of it.
    let identity = div()
        .min_w_0()
        .flex()
        .flex_col()
        .justify_center()
        .items_start()
        .gap(theme::s_12())
        .px(theme::scaled_px(28.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(theme::s_16())
                .child(
                    div()
                        .relative()
                        .flex_none()
                        .child(glow(theme::scaled_px(150.), 0.55))
                        .child(img(MARK.clone()).size(theme::scaled_px(62.))),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(theme::s_4())
                        .child(
                            div()
                                .text_size(theme::scaled_px(34.))
                                .font_weight(theme::FW_STRONG)
                                .text_color(theme::text())
                                .child(readable(t!("settings.about_name").into_owned())),
                        )
                        .child(
                            div()
                                .text_size(theme::scaled_px(18.))
                                .text_color(theme::text_muted())
                                .child(readable(t!("settings.about_tagline").into_owned())),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(theme::s_8())
                .child(pill(
                    build_info::VERSION.to_owned(),
                    theme::text(),
                    theme::line(),
                ))
                .child(pill(
                    channel.label().into_owned(),
                    theme::text(),
                    theme::line(),
                ))
                .child(pill(
                    build_info::COMMIT.to_owned(),
                    theme::text(),
                    theme::line(),
                )),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(theme::s_12())
                .child(primary_button(
                    "about-check-updates",
                    t!("settings.about_check").into_owned(),
                    cx.listener(|_, _: &ClickEvent, _, cx| {
                        crate::update::start_check(
                            build_info::built_channel().unwrap_or(Channel::Stable),
                            cx,
                        );
                    }),
                ))
                .child(text_button(
                    "about-star",
                    t!("settings.about_star"),
                    |_, _, cx| {
                        super::super::update_page::open_url(build_info::SOURCE_URL, cx);
                    },
                )),
        )
        // What the check is doing, or what it found: the button looked dead because the answer
        // never came back to the page. The state was always there (`update::UpdateState`) and the
        // panel repaints when it changes (`SettingsPanel::new` watches the global).
        .child(update_line(cx));

    // The author's own lines, under the identity and in its gutter: written over the cut-out they
    // were unreadable, and as a fixed-width column beside it they took the room the identity
    // needed and pushed it out of the card. They are two short pairs that wrap onto a second line
    // when the card is narrow, so they are never wider than the column they sit in.
    let pair = |first: AnyElement, second: AnyElement| {
        div()
            .min_w_0()
            .flex()
            .flex_col()
            .items_start()
            .gap(theme::scaled_px(2.))
            .child(first)
            .child(second)
    };
    let first = pair(
        div()
            .text_size(theme::scaled_px(20.))
            .font_weight(theme::FW_STRONG)
            .text_color(theme::text())
            .child(readable(t!("settings.about_author").into_owned()))
            .into_any_element(),
        div()
            .text_size(theme::scaled_px(13.))
            .text_color(theme::text_muted())
            .child(readable(t!("settings.about_role").into_owned()))
            .into_any_element(),
    );
    let second = pair(
        div()
            .text_size(theme::scaled_px(12.))
            .text_color(theme::text_muted())
            .child(readable(t!("settings.about_author_line").into_owned()))
            .into_any_element(),
        div()
            .text_size(theme::scaled_px(12.))
            .text_color(theme::text_subtle())
            .child(readable(t!("settings.about_author_meta").into_owned()))
            .into_any_element(),
    );
    // The name and the role always; the experience and the handle where the card is wide enough to
    // hold them on the same line. In the narrow column they cost a whole row of the page for two
    // lines nobody has to scroll to find (the About foot names him again).
    let author = div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_wrap()
        .items_start()
        .gap(theme::s_24())
        .px(theme::scaled_px(28.))
        .child(first)
        .when(!narrow, |d| d.child(second));

    // The identity and the author's lines are one column, and it is the column that takes the free
    // room beside the portrait — never a fixed width, so nothing is squeezed out of the card.
    // The identity starts at the card's own top edge, level with the portrait beside it, and the
    // author's lines end at its foot: centred, the mark and the name hung under the card's top with
    // empty card above them and nothing tying them to the picture on their left.
    let mut text = div()
        .min_w_0()
        .flex()
        .flex_col()
        .justify_start()
        .pt(theme::scaled_px(24.))
        .gap(theme::s_12())
        .child(identity)
        .child(author);
    text = if narrow { text.w_full() } else { text.flex_1() };

    // In a column the portrait sits under the text at its own size: a wrapper told to fill a
    // column has no height to fill, and the picture stretched to it was a head cut off by the
    // card's edge. 200 px, whole.
    let portrait = div()
        .relative()
        .flex_none()
        .flex()
        .items_end()
        .justify_center()
        .w_full()
        .h(theme::scaled_px(200.))
        .overflow_hidden()
        .child(
            // Same rule as the wide card's: the light's edge lands on the card's foot.
            div()
                .absolute()
                .bottom(theme::scaled_px(160.))
                .child(glow(theme::scaled_px(320.), 0.6)),
        )
        .child(
            img(match (rtl, theme::is_dark()) {
                (true, true) => AUTHOR_AR_BW.clone(),
                (true, false) => AUTHOR_AR.clone(),
                (false, true) => AUTHOR_EN_BW.clone(),
                (false, false) => AUTHOR_EN.clone(),
            })
            .absolute()
            .top(gpui::px(0.))
            .h(theme::scaled_px(200.) + portrait_bleed())
            .flex_none()
            .debug_selector(|| "about-photo".to_owned()),
        );

    // The portrait's half is exactly the card's height, not "as tall as the row turns out": the
    // picture is taller than the card (its head is meant to stand over the card's top edge), and a
    // wrapper that grew to fit it put the rest of that height under the card — the photo showed
    // through the card beneath it. Anchored to the card's own height, the only way out is up.
    let photo = div()
        .relative()
        .flex_none()
        .w(theme::scaled_px(430.))
        .h(hero_h())
        .flex()
        .items_end()
        .justify_center()
        .child(
            // The light is drawn around this point, half its size each way, so standing the point
            // half the light's own height above the card's foot puts the light's edge exactly on
            // it: the glow covers the card and stops, instead of washing the cards below.
            div()
                .absolute()
                .bottom(theme::scaled_px(215.))
                .child(glow(theme::scaled_px(430.), 0.75)),
        )
        .child(
            // The picture starts on the card's own top edge — the head is whole inside the card,
            // not a line through the hair — and runs past the card's foot by `portrait_bleed`, so
            // the cut the file carries at its bottom edge falls outside the card and is hidden
            // instead of drawn inside it.
            div()
                .absolute()
                .top(gpui::px(0.))
                .when(rtl, |d| d.left(gpui::px(0.)))
                .when(!rtl, |d| d.right(gpui::px(0.)))
                .child(
                    img(match (rtl, theme::is_dark()) {
                        (true, true) => AUTHOR_AR_BW.clone(),
                        (true, false) => AUTHOR_AR.clone(),
                        (false, true) => AUTHOR_EN_BW.clone(),
                        (false, false) => AUTHOR_EN.clone(),
                    })
                    .h(hero_h() + portrait_bleed())
                    .flex_none()
                    .debug_selector(|| "about-photo".to_owned()),
                ),
        );

    // A narrow window gets one column: the name and the buttons first, then the portrait under
    // them at its own size, and the card is as tall as what it holds. The wide card keeps its two
    // halves.
    let card = div()
        .debug_selector(|| "about-hero".to_owned())
        .relative()
        .w_full()
        .rounded(card_r())
        // The picture is taller than the card on purpose (see `portrait_bleed`): its foot is cut
        // here, on the card's own edge, and never drawn over the cards below.
        .overflow_hidden()
        .bg(theme::card())
        .border_1()
        .border_color(theme::line())
        .flex();
    let card = if narrow {
        // No padding at the bottom: the portrait's foot is the card's foot here too, exactly as it
        // is in the wide row. The text keeps its own inset, and the gap above the picture does the
        // rest.
        card.flex_col()
            .items_start()
            .gap(theme::s_16())
            .px(theme::s_16())
            .pt(theme::s_16())
            .pb(gpui::px(0.))
            .child(text)
            .child(portrait)
    } else {
        // The text column comes first in the reading order and the photo second; a right-to-left
        // layout mirrors that, which is exactly the mirror the page is asked for. The card is as
        // tall as the text needs (never less than the drawn height), and the portrait sits on its
        // bottom edge: if the text ever takes one line more, the card grows under the photo
        // instead of the text spilling past its border.
        // The text column starts at the card's top edge (its own inset is the padding above),
        // level with the portrait, instead of hanging under a band of empty card.
        let row = card.h(hero_h()).flex_row().items_start();
        // The text comes first and the picture second, in both languages: the row follows the
        // page's own direction, so a right-to-left page puts the identity on the right and the
        // portrait on the left by itself, and the English page keeps the identity on the left.
        // Swapping the two for Arabic as well turned the row round twice and put the portrait
        // where the name belongs.
        row.child(text).child(photo)
    };
    card.into_any_element()
}

/// The soft light behind the photo and behind the mark: one warm radial image, drawn at whatever
/// size the caller asks for. `gpui-pre` has no radial gradient (`color.rs` has the linear one), so
/// the light is an asset, not a shader.
fn glow(size: gpui::Pixels, strength: f32) -> AnyElement {
    div()
        .absolute()
        .top(theme::scaled_px(-f32::from(size) / 2.0))
        .left(theme::scaled_px(-f32::from(size) / 2.0))
        .child(img(GLOW.clone()).size(size).opacity(strength))
        .into_any_element()
}

/// The three cards, side by side: what changed, the updates and diagnostics, the source and
/// credits. Each one keeps the card's height, so the row lines up whatever the content.
pub(super) fn cards(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let narrow = narrow(p.window);
    let mut cards = div()
        .debug_selector(|| "about-cards".to_owned())
        .w_full()
        .pt(theme::s_12())
        .flex()
        .gap(theme::scaled_px(20.));
    // One column under a narrow hero: three cards side by side in 780 px is three clipped cards.
    cards = if narrow {
        cards.flex_col()
    } else {
        cards.h(card_h())
    };
    cards
        .child(changes_card(cx))
        .child(updates_card(p, cx))
        .child(source_card())
        .into_any_element()
}

/// The credit line under the cards.
pub(super) fn footer(_: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    div()
        .debug_selector(|| "about-footer".to_owned())
        .w_full()
        .min_w_0()
        .pt(theme::s_12())
        .pb(theme::s_4())
        .flex()
        .flex_wrap()
        .items_center()
        .justify_center()
        .gap(theme::s_8())
        // His own hand beside the words, at the shape it was drawn in; a page whose picture has
        // not come yet keeps the words alone (`brand::supplied` says so with `None`).
        .when_some(
            crate::brand::supplied(
                crate::brand::SIGNATURE,
                crate::brand::SIGNATURE_ASPECT,
                theme::scaled_px(22.),
            ),
            |d, signature| {
                d.child(
                    div()
                        .debug_selector(|| "about-signature".to_owned())
                        .flex_none()
                        .child(signature),
                )
            },
        )
        .child(
            div()
                .min_w_0()
                .text_size(theme::fs_12())
                .text_color(theme::text_muted())
                .child(readable(t!("settings.about_credit").into_owned())),
        )
        .into_any_element()
}

fn frame(id: &'static str) -> gpui::Div {
    div()
        .debug_selector(move || id.to_owned())
        .flex_1()
        .min_w_0()
        .h_full()
        .rounded(card_r())
        .bg(theme::card())
        .border_1()
        .border_color(theme::line())
        .p(theme::s_16())
        .flex()
        .flex_col()
        .gap(theme::s_12())
}

fn card_title(icon: &'static str, title: impl Into<String>) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(theme::s_8())
        .child(
            div()
                .text_size(theme::fs_13())
                .font_weight(theme::FW_STRONG)
                .text_color(theme::text())
                .child(readable(title.into())),
        )
        .child(
            div()
                .flex_none()
                .text_size(theme::fs_12())
                .text_color(theme::text_subtle())
                .child(readable(icon.to_owned())),
        )
        .into_any_element()
}

fn item(glyph: &'static str, title: impl Into<String>, sub: impl Into<String>) -> AnyElement {
    div()
        .flex()
        .gap(theme::s_8())
        .child(
            div()
                .flex_none()
                .w(theme::scaled_px(22.))
                .text_size(theme::fs_12())
                .text_color(theme::text_subtle())
                .child(readable(glyph.to_owned())),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(theme::scaled_px(2.))
                .child(
                    div()
                        .text_size(theme::fs_13())
                        .font_weight(theme::FW_STRONG)
                        .text_color(theme::text())
                        .child(readable(title.into())),
                )
                .child(
                    div()
                        .text_size(theme::fs_12())
                        .text_color(theme::text_muted())
                        .child(readable(sub.into())),
                ),
        )
        .into_any_element()
}

fn pill(text: String, color: impl Into<gpui::Hsla>, border: impl Into<gpui::Hsla>) -> AnyElement {
    div()
        .flex_none()
        .rounded(theme::scaled_px(999.))
        .border_1()
        .border_color(border.into())
        .px(theme::s_8())
        .py(theme::scaled_px(2.))
        .text_size(theme::fs_12())
        .text_color(color.into())
        .child(readable(text))
        .into_any_element()
}

fn primary_button(
    id: &'static str,
    label: String,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    div()
        .flex_none()
        .rounded(theme::scaled_px(10.))
        .bg(theme::accent_default())
        .px(theme::s_16())
        .py(theme::s_8())
        .text_size(theme::fs_13())
        .font_weight(theme::FW_STRONG)
        .text_color(on_accent())
        .cursor_pointer()
        .hover(|s| s.bg(theme::accent_hover()))
        .id(id)
        .on_click(on_click)
        .child(readable(label))
        .into_any_element()
}

/// "What changed in Atheer": the three lines of this version's work, and the link to the whole
/// list (What's New).
fn changes_card(cx: &mut Context<SettingsPanel>) -> AnyElement {
    frame("about-changes")
        .child(card_title("✦", t!("settings.about_changed").into_owned()))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(theme::s_12())
                .child(item(
                    "Aa",
                    t!("settings.about_c1").into_owned(),
                    t!("settings.about_c1s").into_owned(),
                ))
                .child(item(
                    "▤",
                    t!("settings.about_c2").into_owned(),
                    t!("settings.about_c2s").into_owned(),
                ))
                .child(item(
                    "ϟ",
                    t!("settings.about_c3").into_owned(),
                    t!("settings.about_c3s").into_owned(),
                )),
        )
        .child(div().flex_1())
        // "See all" opens the page it promises: this version and the ones before, the same page
        // the update's notes open.
        .child(
            div()
                .id("whats-new-show")
                .debug_selector(|| "whats-new-show".to_owned())
                .flex()
                .items_center()
                .gap(theme::s_4())
                .text_size(theme::fs_12())
                .text_color(theme::text_muted())
                .cursor_pointer()
                .hover(|s| s.text_color(theme::text()))
                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                    cx.emit(super::SettingsEvent::WhatsNew(
                        crate::workspace::whats_new_page::Mode::Browse,
                    ));
                }))
                .child(readable(t!("settings.about_see_all").into_owned()))
                .child(readable("‹".to_owned())),
        )
        .into_any_element()
}

/// The line under "check for updates": what the check is doing now, or what it found — the same
/// words the Update page uses, because it is the same answer (`update::UpdateState`). A failure is
/// shown in its own words rather than as "failed", and a version that is found is named.
fn update_line(cx: &mut Context<SettingsPanel>) -> AnyElement {
    use crate::update::UpdateState;
    let state = UpdateState::get(cx);
    let text = match &state {
        // Nothing has been asked yet: the card below says when the last check was.
        UpdateState::Idle => return div().into_any_element(),
        UpdateState::Failed(why) => why.clone(),
        UpdateState::Available(release) => {
            t!("update.available", version = release.version).to_string()
        }
        UpdateState::Downloading(release, got, total) => {
            super::super::update_page::downloading_text(&release.version, *got, *total)
        }
        other => {
            let admin = super::super::update_page::needs_admin(other, cx);
            super::super::update_page::summary(other, admin)
        }
    };
    div()
        .mt(theme::s_8())
        .text_size(theme::fs_11())
        .text_color(theme::text_muted())
        .child(text)
        .into_any_element()
}

/// "Updates and diagnostics": the channel, the last check, the What's New switch, the setup
/// guide's button, and where the update comes from.
/// What the card says while an update is on its way: the percentage while it downloads, and the
/// button that puts it in once it is here. Other states say nothing here — the line under the check
/// button already says "up to date" or names the version that is available.
fn update_progress(cx: &mut Context<SettingsPanel>) -> AnyElement {
    use crate::update::{self, UpdateState};
    let state = UpdateState::get(cx);
    let admin = super::super::update_page::needs_admin(&state, cx);
    match &state {
        UpdateState::Downloading(release, got, total) => div()
            .text_size(theme::fs_12())
            .text_color(theme::text_muted())
            .child(readable(super::super::update_page::found_downloading_text(
                &release.version,
                *got,
                *total,
            )))
            .into_any_element(),
        UpdateState::Ready(_, exe) => {
            let exe = exe.clone();
            let label = super::super::update_page::restart_label(admin).into_owned();
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(theme::fs_12())
                        .text_color(theme::text_muted())
                        .child(readable(super::super::update_page::summary(&state, admin))),
                )
                .child(primary_button(
                    "about-restart",
                    label,
                    cx.listener(move |_, _: &ClickEvent, _, cx| {
                        let _ = update::restart(&exe, cx);
                    }),
                ))
                .into_any_element()
        }
        _ => div().into_any_element(),
    }
}

fn updates_card(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let channel = build_info::built_channel().unwrap_or(Channel::Stable);
    frame("about-updates")
        .child(card_title("⟳", t!("settings.about_updates").into_owned()))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(theme::fs_13())
                        .text_color(theme::text())
                        .child(readable(t!("settings.about_channel").into_owned())),
                )
                .child(pill(
                    channel.label().into_owned(),
                    theme::text(),
                    theme::line(),
                )),
        )
        .child(
            div()
                .text_size(theme::fs_12())
                .text_color(theme::text_muted())
                .child(readable(t!("settings.about_last_check").into_owned())),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(theme::fs_13())
                        .text_color(theme::text())
                        .child(readable(t!("settings.about_auto").into_owned())),
                )
                .child(switch("whats-new-auto", p.s.whats_new_auto, |st| {
                    st.whats_new_auto = !st.whats_new_auto;
                })),
        )
        .child(
            div()
                .text_size(theme::fs_12())
                .text_color(theme::text_muted())
                .child(readable(t!("settings.about_auto_desc").into_owned())),
        )
        .child(update_progress(cx))
        .child(div().flex_1())
        .child(div().flex().child(text_button(
            "about-reopen-welcome",
            t!("settings.about_reopen").into_owned(),
            cx.listener(|_, _: &ClickEvent, window, cx| {
                super::super::welcome::open_guide(window.focused(cx), window, cx);
            }),
        )))
        .child(
            div()
                .text_size(theme::fs_12())
                .text_color(theme::text_muted())
                .child(readable(t!("settings.about_route").into_owned())),
        )
        .into_any_element()
}

/// "Source and credits": the license, what the fork is built on, a small drawing of the app, and
/// the two links.
fn source_card() -> AnyElement {
    frame("about-source")
        .child(card_title("▣", t!("settings.about_source").into_owned()))
        .child(
            // The pill and the line beside it: the line takes what is left and wraps onto its own
            // row when the card is too narrow for both. In English the sentence is longer than the
            // room the pill leaves, and without this it ran past the card's padding to the edge.
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(theme::s_8())
                .child(pill("AGPL-3.0".to_owned(), theme::text(), theme::line()))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .text_size(theme::fs_12())
                        .text_color(theme::text_muted())
                        .child(readable(t!("settings.about_built_on").into_owned())),
                ),
        )
        .child(div().flex_1())
        .child(
            div()
                .flex()
                .flex_col()
                .gap(theme::s_8())
                .child(link_row(
                    "about-source-code",
                    t!("settings.about_source_code").into_owned(),
                    |_, _, cx| {
                        super::super::update_page::open_url(build_info::SOURCE_URL, cx);
                    },
                ))
                .child(link_row(
                    "about-licenses",
                    t!("settings.about_licenses").into_owned(),
                    |_, _, _| open_licenses(),
                )),
        )
        .into_any_element()
}

fn link_row(
    id: &'static str,
    label: String,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_between()
        .text_size(theme::fs_12())
        .text_color(theme::text_muted())
        .hover(|s| s.text_color(theme::text()))
        .on_click(on_click)
        .child(readable(label))
        .child(readable("‹".to_owned()))
        .into_any_element()
}

/// The version line: the version, the channel and the commit, from the build.
#[expect(dead_code, reason = "kept for the search index's row text")]
fn version_line() -> SharedString {
    SharedString::from(build_info::describe())
}

/// "Licenses": writes the embedded third-party notices and license texts to the app's local
/// folder as a `.txt` every PC can open, and opens it. On a background thread.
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

/// The words on the accent button: the theme has no token for it, so the light theme takes white
/// and the dark theme takes the text colour over the accent.
fn on_accent() -> gpui::Rgba {
    if theme::is_dark() {
        theme::text()
    } else {
        gpui::white().into()
    }
}

/// The version beside the page's title, in the settings panel's own header.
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

impl SettingsPanel {
    /// Background image path input: Enter applies (empty means no image), Esc cancels. The
    /// download route is saved as typed; Settings says under it when it can't be used.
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
