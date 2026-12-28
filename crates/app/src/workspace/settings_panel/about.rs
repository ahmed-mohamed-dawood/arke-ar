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

/// The author's portrait, dark and light: the same photograph, both mirrored, one grayscale for
/// the dark theme and one in colour for the light theme.
static AUTHOR_DARK: LazyLock<Arc<Image>> = LazyLock::new(|| {
    png(include_bytes!("../../../assets/brand/atheer-author-dark.png"))
});
static AUTHOR_LIGHT: LazyLock<Arc<Image>> = LazyLock::new(|| {
    png(include_bytes!("../../../assets/brand/atheer-author-light.png"))
});
/// Atheer's mark, rendered from its own SVG (the one in the design) at 2x.
static MARK: LazyLock<Arc<Image>> = LazyLock::new(|| png(include_bytes!(
    "../../../assets/brand/atheer-mark-96.png"
)));

fn png(bytes: &'static [u8]) -> Arc<Image> {
    Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec()))
}

/// The app's name, on this page only.
const APP_NAME: &str = "أثير";
const TAGLINE: &str = "مستكشف ملفات سريع لويندوز";
const AUTHOR: &str = "أحمد داود";
const AUTHOR_ROLE: &str = "مطوّر ومشرف مشروع أثير";
const AUTHOR_LINE: &str = "تجربة عربية RTL لويندوز · rzzx08 · Lead Developer";

// The page's own words: Arabic in every build, whatever the UI language is, because this page is
// Atheer's own.
const CHECK_UPDATES: &str = "تحقق من التحديثات";
const STAR_GITHUB: &str = "ضع نجمة لـ أثير على GitHub";
const CREDIT_LINE: &str = "أحمد داود · © 2026 أحمد داود (التطويرات والتعديلات في أثير) · حقوق النسخة الأصلية © Koimsurai · تراخيص AGPL-3.0 دون أي ضمان";
const CHANGED_TITLE: &str = "ما الجديد في أثير";
const CHANGED_1: &str = "واجهة عربية RTL كاملة";
const CHANGED_1_SUB: &str = "تجربة من اليمين للشمال متطابقة";
const CHANGED_2: &str = "تبويبات سريعة وبحث عربي ذكي";
const CHANGED_2_SUB: &str = "نظام تابات وبحث سريع الاستجابة";
const CHANGED_3: &str = "أداء وإصلاحات الاختصارات";
const CHANGED_3_SUB: &str = "إصلاحات جوهرية وتحسين";
const SEE_ALL: &str = "عرض جميع مميزات أثير";
const UPDATES_TITLE: &str = "التحديثات والتشخيص";
const CHANNEL_LABEL: &str = "فئة الإصدار";
const LAST_CHECK: &str = "محدّث · فحصنا النهاردة";
const AUTO_LABEL: &str = "أظهر الجديد بعد التحديث";
const AUTO_DESC: &str = "يفتح ملخص المميزات مرة واحدة بعد التحديث";
const REOPEN_WELCOME: &str = "إعادة فتح صفحة الترحيب";
const ROUTE_LABEL: &str = "مسار التنزيل: الافتراضي (GitHub مباشرة)";
const SOURCE_TITLE: &str = "المصدر والحقوق";
const BUILT_ON: &str = "مبني على مشروع Koimsurai";
const SOURCE_CODE: &str = "الشيفرة المصدرية";
const LICENSES: &str = "التراخيص";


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
pub(super) fn hero(_: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let channel = build_info::built_channel().unwrap_or(Channel::Stable);

    let card = div()
        .debug_selector(|| "about-hero".to_owned())
        .relative()
        .w_full()
        .h(hero_h())
        .rounded(card_r())
        .bg(theme::card())
        .border_1()
        .border_color(theme::line())
        .overflow_hidden();

    let side = div()
        .absolute()
        .top_0()
        .bottom_0()
        .right_0()
        .flex()
        .flex_col()
        .justify_center()
        .items_start()
        .gap(theme::s_12())
        .pr(theme::scaled_px(28.))
        .pl(theme::scaled_px(24.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(theme::s_16())
                .child(img(MARK.clone()).size(theme::scaled_px(62.)).flex_none())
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
                                .child(readable(APP_NAME)),
                        )
                        .child(
                            div()
                                .text_size(theme::scaled_px(18.))
                                .text_color(theme::text_muted())
                                .child(readable(TAGLINE)),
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
                    CHECK_UPDATES.to_owned(),
                    cx.listener(|_, _: &ClickEvent, _, cx| {
                        crate::update::start_check(
                            build_info::built_channel().unwrap_or(Channel::Stable),
                            cx,
                        );
                    }),
                ))
                .child(text_button(
                    "about-star",
                    STAR_GITHUB,
                    |_, _, cx| {
                        super::super::update_page::open_url(build_info::SOURCE_URL, cx);
                    },
                )),
        );

    // The portrait: the card's left edge, taller than the card so the head is cut by the top and
    // the shoulders by the bottom, exactly as the design crops it.
    let portrait = div()
        .absolute()
        .top_0()
        .bottom_0()
        .left(theme::scaled_px(-45.))
        .w(theme::scaled_px(430.))
        .child(
            img(if theme::is_dark() {
                AUTHOR_DARK.clone()
            } else {
                AUTHOR_LIGHT.clone()
            })
            .size_full()
            .object_fit(gpui::ObjectFit::Cover),
        )
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .flex()
                .flex_col()
                .gap(theme::s_4())
                .p(theme::s_16())
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(theme::s_8())
                        .child(
                            div()
                                .text_size(theme::scaled_px(22.))
                                .font_weight(theme::FW_STRONG)
                                .text_color(theme::text())
                                .child(readable(AUTHOR)),
                        )
                        .child(
                            div()
                                .text_size(theme::scaled_px(14.))
                                .text_color(theme::text_muted())
                                .child(readable(AUTHOR_ROLE)),
                        ),
                )
                .child(
                    div()
                        .text_size(theme::scaled_px(12.5))
                        .text_color(theme::text_muted())
                        .child(readable(AUTHOR_LINE)),
                ),
        );

    card.child(side).child(portrait).into_any_element()
}

/// The three cards, side by side: what changed, the updates and diagnostics, the source and
/// credits. Each one keeps the card's height, so the row lines up whatever the content.
pub(super) fn cards(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    div()
        .debug_selector(|| "about-cards".to_owned())
        .w_full()
        .pt(theme::s_12())
        .h(card_h())
        .flex()
        .gap(theme::scaled_px(20.))
        .child(changes_card())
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
        .child(readable(CREDIT_LINE.to_owned()))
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

fn card_title(icon: &'static str, title: &str) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(theme::s_8())
        .child(
            div()
                .text_size(theme::fs_13())
                .font_weight(theme::FW_STRONG)
                .text_color(theme::text())
                .child(readable(title.to_owned())),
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

fn item(glyph: &'static str, title: &str, sub: &str) -> AnyElement {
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
                        .child(readable(title.to_owned())),
                )
                .child(
                    div()
                        .text_size(theme::fs_12())
                        .text_color(theme::text_muted())
                        .child(readable(sub.to_owned())),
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
fn changes_card() -> AnyElement {
    frame("about-changes")
        .child(card_title("✦", CHANGED_TITLE))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(theme::s_12())
                .child(item(
                    "Aa",
                    CHANGED_1,
                    CHANGED_1_SUB,
                ))
                .child(item(
                    "▤",
                    CHANGED_2,
                    CHANGED_2_SUB,
                ))
                .child(item(
                    "ϟ",
                    CHANGED_3,
                    CHANGED_3_SUB,
                )),
        )
        .child(div().flex_1())
        .child(
            div()
                .flex()
                .items_center()
                .gap(theme::s_4())
                .text_size(theme::fs_12())
                .text_color(theme::text_muted())
                .child(readable(SEE_ALL.to_owned()))
                .child(readable("‹".to_owned())),
        )
        .into_any_element()
}

/// "Updates and diagnostics": the channel, the last check, the What's New switch, the setup
/// guide's button, and where the update comes from.
fn updates_card(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let channel = build_info::built_channel().unwrap_or(Channel::Stable);
    frame("about-updates")
        .child(card_title("⟳", UPDATES_TITLE))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(theme::fs_13())
                        .text_color(theme::text())
                        .child(readable(CHANNEL_LABEL.to_owned())),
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
                .child(readable(LAST_CHECK.to_owned())),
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
                        .child(readable(AUTO_LABEL.to_owned())),
                )
                .child(switch("whats-new-auto", p.s.whats_new_auto, |st| {
                    st.whats_new_auto = !st.whats_new_auto;
                })),
        )
        .child(
            div()
                .text_size(theme::fs_12())
                .text_color(theme::text_muted())
                .child(readable(AUTO_DESC.to_owned())),
        )
        .child(div().flex_1())
        .child(
            div()
                .flex()
                .child(text_button(
                    "about-reopen-welcome",
                    REOPEN_WELCOME,
                    cx.listener(|_, _: &ClickEvent, window, cx| {
                        super::super::welcome::open_guide(window.focused(cx), window, cx);
                    }),
                )),
        )
        .child(
            div()
                .text_size(theme::fs_12())
                .text_color(theme::text_muted())
                .child(readable(ROUTE_LABEL.to_owned())),
        )
        .into_any_element()
}

/// "Source and credits": the license, what the fork is built on, a small drawing of the app, and
/// the two links.
fn source_card() -> AnyElement {
    frame("about-source")
        .child(card_title("▣", SOURCE_TITLE))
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
                        .child(readable(BUILT_ON.to_owned())),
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
                    SOURCE_CODE.to_owned(),
                    |_, _, cx| {
                        super::super::update_page::open_url(build_info::SOURCE_URL, cx);
                    },
                ))
                .child(link_row(
                    "about-licenses",
                    LICENSES.to_owned(),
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
