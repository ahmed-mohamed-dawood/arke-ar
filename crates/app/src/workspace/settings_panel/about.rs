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

// Hero card: 388 px tall at 100%: the design's 241 left the portrait small and a band of the card
// empty under the text, so the room the three cards below did not need went to the hero. The number
// is the tallest the card's text needs (1200 px wide, where the identity column wraps most), and it
// is a floor rather than the text's own height: the picture is a fixed size and its foot is tied to
// the card's foot, so a card that shrank with its text on a wider window would pull the picture down
// and its head would stop standing over the top edge. One height at every width keeps the picture's
// 52 px over the top and 10 px under the bottom the same everywhere.
fn hero_h() -> gpui::Pixels {
    theme::scaled_px(388.)
}
// The picture: the card's 388 px, plus the 52 its head stands over the top edge and the 10 its chest
// leaves under the bottom one. One number rather than the card's height plus a slack, because the
// picture's foot is tied to the card's foot and the two ends that leave the card must not change with
// the window.
fn photo_h() -> gpui::Pixels {
    theme::scaled_px(450.)
}
fn card_h() -> gpui::Pixels {
    theme::scaled_px(285.)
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
                        // The light is placed by its own corner, half its size each way, so the
                        // point it is drawn around has to be the mark's middle: half the mark
                        // along, not its corner, where the light hung off the icon's top left.
                        .child(
                            div()
                                .absolute()
                                .left(theme::scaled_px(31.))
                                .top(theme::scaled_px(31.))
                                .child(glow(theme::scaled_px(150.), 0.55)),
                        )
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
    let mut text = div()
        .min_w_0()
        .flex()
        .flex_col()
        .justify_center()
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
            .h(theme::scaled_px(200.))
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
                .left(theme::scaled_px(215.))
                .bottom(theme::scaled_px(205.))
                .child(glow(theme::scaled_px(430.), 0.75)),
        )
        .child(
            // The picture sits on the card's own edge and on its foot: anchored here rather than
            // centred, so its hair is the thing that leaves the card (up) and nothing leaves it
            // sideways.
            div()
                .absolute()
                // Ten pixels below the card's foot: the picture leaves the card at both ends, which
                // is what "standing out of the card" means — the head over the top edge and the
                // chest past the bottom one, not a picture that stops on the border.
                .bottom(gpui::px(-10.))
                .when(rtl, |d| d.left(gpui::px(0.)))
                .when(!rtl, |d| d.right(gpui::px(0.)))
                .child(
                    img(match (rtl, theme::is_dark()) {
                        (true, true) => AUTHOR_AR_BW.clone(),
                        (true, false) => AUTHOR_AR.clone(),
                        (false, true) => AUTHOR_EN_BW.clone(),
                        (false, false) => AUTHOR_EN.clone(),
                    })
                    .h(photo_h())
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
        // The text is written first and the portrait second: the layout puts them right to left
        // when the interface is Arabic, so the text is on the right and the portrait on the left
        // there, and the other way round in English. Swapping them here as well mirrored the
        // Arabic page twice, which put the portrait back on the right.
        // A minimum, not a height: at 1200 the identity column wraps to more lines than 241 px hold,
        // and a fixed height let the tagline write over the page's own title above the card.
        card.min_h(hero_h())
            .flex_row()
            .items_end()
            .child(text)
            .child(photo)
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
        // A minimum, not a height: the three cards stretch to the tallest one, and a card whose
        // text runs long makes the row taller instead of writing past its own border.
        cards.min_h(card_h())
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
        // Not `h_full`: inside a row whose height comes from its tallest card, "full height" is the
        // row's height, and content longer than it went under the card instead of growing it.
        .min_h(card_h())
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

/// One line of this version's notes: a bullet in the glyph column, and the sentence beside it.
fn note_line(text: String) -> AnyElement {
    div()
        .flex()
        .gap(theme::s_8())
        .child(
            div()
                .flex_none()
                .w(theme::scaled_px(22.))
                .text_size(theme::fs_12())
                .text_color(theme::text_subtle())
                .child(readable("•".to_owned())),
        )
        .child(
            div()
                .min_w_0()
                .text_size(theme::fs_12())
                .text_color(theme::text_muted())
                .child(readable(text)),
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
    // The three lines are this version's own, read from the notes built into the exe
    // (`crates/app/assets/notes/atheer.md` and `atheer.ar.md`, the same file What's new reads and
    // the update's notes come from). They used to be three fixed sentences in the locale, so the
    // card said what Atheer is for instead of what this build changed.
    let release = crate::whats_new::available(
        crate::build_info::VERSION,
        crate::whats_new::notes_lang(),
    );
    let mut lines: Vec<String> = release
        .blocks
        .iter()
        .filter_map(|block| match block {
            crate::whats_new::Block::Item(text) => Some(crate::whats_new::plain(text)),
            _ => None,
        })
        .take(3)
        .collect();
    if lines.is_empty() {
        // A version the notes have not been written up for yet: name it rather than say nothing.
        lines.push(format!("v{}", crate::build_info::VERSION));
    }
    frame("about-changes")
        .child(card_title("✦", t!("settings.about_changed").into_owned()))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(theme::s_12())
                .children(lines.into_iter().map(note_line)),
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
