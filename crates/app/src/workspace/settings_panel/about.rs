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
static AUTHOR_AR: LazyLock<Arc<Image>> = LazyLock::new(|| {
    png(include_bytes!("../../../assets/brand/atheer-author-ar.png"))
});
static AUTHOR_AR_BW: LazyLock<Arc<Image>> = LazyLock::new(|| {
    png(include_bytes!("../../../assets/brand/atheer-author-ar-bw.png"))
});
static AUTHOR_EN: LazyLock<Arc<Image>> = LazyLock::new(|| {
    png(include_bytes!("../../../assets/brand/atheer-author-en.png"))
});
static AUTHOR_EN_BW: LazyLock<Arc<Image>> = LazyLock::new(|| {
    png(include_bytes!("../../../assets/brand/atheer-author-en-bw.png"))
});
/// Atheer's mark, rendered from its own SVG (the one in the design) at 2x.
static GLOW: LazyLock<Arc<Image>> = LazyLock::new(|| png(include_bytes!(
    "../../../assets/brand/atheer-glow.png"
)));
static MARK: LazyLock<Arc<Image>> = LazyLock::new(|| png(include_bytes!(
    "../../../assets/brand/atheer-96.png"
)));

fn png(bytes: &'static [u8]) -> Arc<Image> {
    Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec()))
}

// Hero card: 241 px tall at 100%, as the design measured it.
fn hero_h() -> gpui::Pixels {
    theme::scaled_px(241.)
}
fn card_h() -> gpui::Pixels {
    theme::scaled_px(311.)
}
fn card_r() -> gpui::Pixels {
    theme::scaled_px(16.)
}

/// The hero: the mark, the name, the tagline, the three pills, the two buttons, and the author's
/// portrait on the card's left edge with the name written over its lower half.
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

    // The photo half: the cut-out, its glow, and the name written over it in four layers. The head
    // stands above the card's top edge — the card does not clip, so nothing has to be cut for it.
    let author = div()
        .absolute()
        .left(theme::scaled_px(18.))
        .right(theme::scaled_px(18.))
        .bottom(theme::scaled_px(14.))
        .min_w_0()
        .flex()
        .flex_col()
        .items_end()
        .gap(theme::scaled_px(2.))
        .child(
            div()
                .text_size(theme::scaled_px(22.))
                .font_weight(theme::FW_STRONG)
                .text_color(theme::text())
                .child(readable(t!("settings.about_author").into_owned())),
        )
        .child(
            div()
                .text_size(theme::scaled_px(14.))
                .text_color(theme::text_muted())
                .child(readable(t!("settings.about_role").into_owned())),
        )
        .child(
            div()
                .text_size(theme::scaled_px(12.))
                .text_color(theme::text_muted())
                .child(readable(t!("settings.about_author_line").into_owned())),
        )
        .child(
            div()
                .text_size(theme::scaled_px(12.))
                .text_color(theme::text_subtle())
                .child(readable(t!("settings.about_author_meta").into_owned())),
        );

    // In a column the identity is the whole card and the portrait sits under it at its own size:
    // a wrapper told to fill a column has no height to fill, and the picture stretched to it was a
    // head cut off by the card's edge. 200 px, whole, with no name written over it — the name is
    // already above it in the identity block.
    let identity = if narrow {
        identity
    } else {
        identity.flex_1().h_full()
    };
    let portrait = div()
        .relative()
        .flex_none()
        .flex()
        .items_end()
        .justify_center()
        .w_full()
        .h(theme::scaled_px(200.))
        .child(
            div()
                .absolute()
                .bottom(theme::scaled_px(-24.))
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
            .flex_none(),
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
            div()
                .absolute()
                .bottom(theme::scaled_px(-40.))
                .child(glow(theme::scaled_px(430.), 0.75)),
        )
        .child(
            img(match (rtl, theme::is_dark()) {
                (true, true) => AUTHOR_AR_BW.clone(),
                (true, false) => AUTHOR_AR.clone(),
                (false, true) => AUTHOR_EN_BW.clone(),
                (false, false) => AUTHOR_EN.clone(),
            })
            .h(theme::scaled_px(262.))
            .flex_none(),
        )
        .child(author);

    // A narrow window gets one column: the name and the buttons first, then the portrait under
    // them at its own size, and the card is as tall as what it holds. The wide card keeps its two
    // halves.
    let mut card = div()
        .debug_selector(|| "about-hero".to_owned())
        .relative()
        .w_full()
        .rounded(card_r())
        .bg(theme::card())
        .border_1()
        .border_color(theme::line())
        .flex();
    card = if narrow {
        card.flex_col()
            .items_start()
            .gap(theme::s_16())
            .p(theme::s_16())
            .child(identity)
            .child(portrait)
    } else {
        card = card.h(hero_h()).flex_row().items_center();
        // The Atheer half comes first in the reading order and the photo second; a right-to-left
        // layout mirrors that, which is exactly the mirror the page is asked for.
        if rtl {
            card.child(photo).child(identity)
        } else {
            card.child(identity).child(photo)
        }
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
        .child(
            img(GLOW.clone())
                .size(size)
                .opacity(strength),
        )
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
        .pt(theme::s_12())
        .pb(theme::s_4())
        .flex()
        .justify_center()
        .text_size(theme::fs_12())
        .text_color(theme::text_muted())
        .child(readable(t!("settings.about_credit").into_owned()))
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
        .child(
            div()
                .flex()
                .child(text_button(
                    "about-reopen-welcome",
                    t!("settings.about_reopen").into_owned(),
                    cx.listener(|_, _: &ClickEvent, window, cx| {
                        super::super::welcome::open_guide(window.focused(cx), window, cx);
                    }),
                )),
        )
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
            div()
                .flex()
                .items_center()
                .gap(theme::s_8())
                .child(pill(
                    "AGPL-3.0".to_owned(),
                    theme::text(),
                    theme::line(),
                ))
                .child(
                    div()
                        .text_size(theme::fs_12())
                        .text_color(theme::text_muted())
                        .child(readable(t!("settings.about_built_on").into_owned())),
                ),
        )
        .child(preview())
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

/// A small drawing of the app: a window with a sidebar and four tiles, one of them lit. It is
/// drawn, not a screenshot, so it follows the theme and stays sharp at any scale.
fn preview() -> AnyElement {
    let tile = |lit: bool| {
        div()
            .flex_1()
            .h(theme::scaled_px(26.))
            .rounded(theme::scaled_px(5.))
            .border_1()
            .border_color(if lit { theme::accent_default() } else { theme::line() })
            .bg(theme::surface())
    };
    div()
        .w_full()
        .h(theme::scaled_px(118.))
        .rounded(theme::scaled_px(9.))
        .border_1()
        .border_color(theme::line())
        .bg(theme::surface())
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(
            div()
                .h(theme::scaled_px(18.))
                .flex_none()
                .border_b_1()
                .border_color(theme::line())
                .flex()
                .items_center()
                .gap(theme::scaled_px(3.))
                .px(theme::s_8())
                .child(dot())
                .child(dot())
                .child(dot()),
        )
        .child(
            div()
                .flex_1()
                .flex()
                .gap(theme::s_8())
                .p(theme::s_8())
                .child(
                    div()
                        .w(theme::scaled_px(44.))
                        .flex_none()
                        .flex()
                        .flex_col()
                        .gap(theme::scaled_px(5.))
                        .child(bar(70.))
                        .child(bar(100.))
                        .child(bar(85.)),
                )
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_wrap()
                        .gap(theme::scaled_px(6.))
                        .child(div().w(theme::scaled_px(96.)).child(tile(true)))
                        .child(div().w(theme::scaled_px(96.)).child(tile(false)))
                        .child(div().w(theme::scaled_px(96.)).child(tile(false)))
                        .child(div().w(theme::scaled_px(96.)).child(tile(false))),
                ),
        )
        .into_any_element()
}

fn dot() -> AnyElement {
    div()
        .size(theme::scaled_px(4.))
        .rounded(theme::scaled_px(2.))
        .bg(theme::text_subtle())
        .into_any_element()
}

fn bar(_pct: f32) -> AnyElement {
    div()
        .h(theme::scaled_px(4.))
        .w_full()
        .rounded(theme::scaled_px(2.))
        .bg(theme::line_strong())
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
