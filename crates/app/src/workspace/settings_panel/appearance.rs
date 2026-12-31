// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Settings › Appearance: the theme (three tiles and the dark style under them), the accent's
//! swatches, the window background (material and tint in one card) and the background image,
//! then the font, the interface's size and the list's density. The page's own state is the
//! accent and image boxes, the image's thumbnail and the installed fonts.

use std::borrow::Cow;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, FocusHandle, Focusable as _, SharedString,
    Window, div, prelude::*, px, svg,
};
use rust_i18n::t;

use super::rows::{
    OptionFont, Ui, card, choice, choice_with, expander, readable, row, row_over, set, sub_row,
    sub_row_with, switch, text_button,
};
use super::thumbs;
use super::tiles::{Held, THEME_TILE, mode_tiles, pick, radio_group, swatch, swatch_size};
use super::{Browse, Page, SettingsEvent, SettingsPanel};
use crate::a11y::A11yExt as _;
use crate::assets::Icon;
use crate::keynav::KeyStop as _;
use crate::settings::{
    Accent, DarkShade, Density, DockTheme, FileIcons, Material, Settings, SettingsStore, ThemeMode,
    Tint,
};
use crate::text_input::{InputEvent, TextInput};
use crate::theme;
use crate::workspace::chosen_accent;

/// Whether a tile group has the focus, and by keyboard (the picked tile shows the ring).
fn held(focus: &FocusHandle, window: &Window) -> Held {
    let focused = focus.is_focused(window);
    (focused, focused && window.last_input_was_keyboard())
}

/// The custom accent's hue strip and code are open (in `SettingsPanel::expanded`).
pub(super) const CUSTOM: &str = "accent-custom";

/// Whether `accent` is a color of the user's own rather than one of the swatches: the hue strip
/// and code are open from the start then.
pub(super) fn custom_accent(accent: Accent) -> bool {
    matches!(
        accent,
        Accent::Color(color) if !theme::ACCENT_PRESETS.iter().any(|&(_, preset)| preset == color)
    )
}

/// Theme: Light, Dark or System as tiles; which dark theme they use is the line under them.
pub(super) fn theme(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    let focus = &p.panel.radios[0];
    row_over(
        Icon::Theme,
        t!("settings.theme"),
        None,
        None,
        mode_tiles(p.s, focus, held(focus, p.window), THEME_TILE),
    )
}

/// One look the theme list offers: what it means for the window (its mode and its material,
/// either of which a look may leave alone) and what it means for the dock.
struct Look {
    /// The three buttons' ids: the window, the dock, and both.
    ids: [&'static str; 3],
    name: Cow<'static, str>,
    theme: Option<ThemeMode>,
    material: Option<Material>,
    dock: DockTheme,
}

/// The looks on offer, in the order they are listed: the two the app has always had, the one that
/// follows Windows, and the two the dock can be given on its own.
fn looks() -> [Look; 5] {
    [
        Look {
            ids: ["theme-window-dark", "theme-dock-dark", "theme-both-dark"],
            name: t!("settings.themes_dark"),
            theme: Some(ThemeMode::Dark),
            material: Some(Material::Mica),
            dock: DockTheme::Dark,
        },
        Look {
            ids: ["theme-window-light", "theme-dock-light", "theme-both-light"],
            name: t!("settings.themes_light"),
            theme: Some(ThemeMode::Light),
            material: Some(Material::Mica),
            dock: DockTheme::Light,
        },
        Look {
            ids: [
                "theme-window-system",
                "theme-dock-system",
                "theme-both-system",
            ],
            name: t!("settings.themes_system"),
            theme: Some(ThemeMode::System),
            material: Some(Material::Mica),
            dock: DockTheme::Follow,
        },
        Look {
            ids: ["theme-window-clear", "theme-dock-clear", "theme-both-clear"],
            name: t!("settings.themes_clear"),
            theme: None,
            material: Some(Material::Acrylic),
            dock: DockTheme::Clear,
        },
        Look {
            ids: ["theme-window-none", "theme-dock-none", "theme-both-none"],
            name: t!("settings.themes_none"),
            theme: None,
            material: Some(Material::Solid),
            dock: DockTheme::None,
        },
    ]
}

/// The themes: one list of looks, each offered to the window, to the dock, or to both. The two
/// surfaces keep their own choice — `theme` and `theme_file` for the window, `dock_theme` for the
/// dock — so a dock setting never repaints the window and a window setting never repaints the
/// dock. These buttons are the only way one look is given to the other surface.
pub(super) fn themes(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    let s = p.s;
    let mut list = div().flex().flex_col().gap(theme::s_8());
    for look in looks() {
        let (theme, material, dock) = (look.theme, look.material, look.dock);
        let on_window = theme.is_none_or(|mode| s.theme == mode)
            && material.is_none_or(|kind| s.material == kind);
        let on_dock = s.dock_theme == dock;
        let mut tags = div().flex().items_center().gap(theme::s_8());
        if on_window {
            tags = tags.child(badge("theme-tag-window", t!("settings.theme_apply_window")));
        }
        if on_dock {
            tags = tags.child(badge("theme-tag-dock", t!("settings.theme_apply_dock")));
        }
        let [window_id, dock_id, both_id] = look.ids;
        list = list.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(theme::s_12())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(theme::s_8())
                        .child(
                            div()
                                .text_size(theme::fs_13())
                                .text_color(theme::text())
                                .child(look.name),
                        )
                        .child(tags),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(theme::s_8())
                        .child(text_button(
                            window_id,
                            t!("settings.theme_apply_window"),
                            move |_, _, cx| {
                                set(cx, |st| {
                                    if let Some(mode) = theme {
                                        st.theme = mode;
                                    }
                                    if let Some(kind) = material {
                                        st.material = kind;
                                    }
                                });
                            },
                        ))
                        .child(text_button(
                            dock_id,
                            t!("settings.theme_apply_dock"),
                            move |_, _, cx| set(cx, |st| st.dock_theme = dock),
                        ))
                        .child(text_button(
                            both_id,
                            t!("settings.theme_apply_both"),
                            move |_, _, cx| {
                                set(cx, |st| {
                                    if let Some(mode) = theme {
                                        st.theme = mode;
                                    }
                                    if let Some(kind) = material {
                                        st.material = kind;
                                    }
                                    st.dock_theme = dock;
                                });
                            },
                        )),
                ),
        );
    }
    card(
        Icon::Theme,
        t!("settings.themes"),
        Some(t!("settings.themes_desc")),
        list.into_any_element(),
    )
}

/// A small word beside a look's name: which surface is wearing it now.
fn badge(id: &'static str, word: impl IntoElement) -> AnyElement {
    div()
        .id(id)
        .px(theme::s_6())
        .py(px(1.))
        .rounded(px(5.))
        .bg(theme::at_opacity(theme::text(), 10))
        .text_size(theme::fs_11())
        .text_color(theme::text_muted())
        .child(word)
        .into_any_element()
}

/// The theme file the user imported: its name, the way to import another, and the way back to
/// Atheer's own palette. What became of the last import (its warnings, or why the file was refused)
/// is the row's second line.
pub(super) fn theme_file(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let (s, page) = (p.s, p.panel);
    let current = s
        .theme_file
        .as_ref()
        .and_then(|path| path.file_name())
        .map(|name| name.to_string_lossy().into_owned());
    let note = page.theme_note.clone();
    let mut buttons = div()
        .flex()
        .items_center()
        .gap(theme::s_8())
        .child(text_button(
            "theme-import",
            t!("settings.theme_import"),
            cx.listener(|_, _: &ClickEvent, _, cx| {
                cx.emit(SettingsEvent::Browse(Browse::ThemeFile));
            }),
        ))
        // The store the theme files come from: in the row beside the import, where the eye is.
        .child(text_button(
            "themes-store",
            t!("settings.themes_store"),
            |_, _, cx| {
                super::super::update_page::open_url(crate::build_info::THEMES_URL, cx);
            },
        ));
    if s.theme_file.is_some() {
        buttons = buttons.child(text_button(
            "theme-remove",
            t!("settings.theme_remove"),
            |_, _, cx| set(cx, |st| st.theme_file = None),
        ));
    }
    // What became of the last import outranks the file's name: it is the newer news.
    let line = match &note {
        Some((text, _)) => Some(text.clone()),
        None => Some(match current {
            Some(name) => SharedString::from(format!("{}: {name}", t!("settings.theme_none"))),
            None => SharedString::from(t!("settings.theme_none").into_owned()),
        }),
    };
    let failed = note.as_ref().is_some_and(|(_, failed)| *failed);
    div()
        .flex()
        .flex_col()
        .child(card(
            Icon::Theme,
            t!("settings.theme_file"),
            Some(t!("settings.theme_file_desc")),
            buttons.into_any_element(),
        ))
        .children(line.map(|text| {
            div().px(theme::s_16()).pb(theme::s_12()).child(
                div()
                    .text_size(theme::fs_12())
                    .text_color(if failed {
                        theme::danger()
                    } else {
                        theme::text_subtle()
                    })
                    .child(readable(text)),
            )
        }))
        .into_any_element()
}

/// Why a theme file was refused, in the row's own words: the reader's reason, said to the user.
pub(super) fn theme_error(err: &atheer_core::theme_file::ReadError) -> String {
    use atheer_core::theme_file::ReadError as E;
    match err {
        E::Malformed(why) => t!("settings.theme_bad_json", why = why.as_str()).into_owned(),
        E::NotATheme(what) => t!("settings.theme_not_a_theme", what = what.as_str()).into_owned(),
        E::BadId(id) => t!("settings.theme_bad_id", id = id.as_str()).into_owned(),
        E::Missing(field) => t!("settings.theme_missing", field = *field).into_owned(),
        E::BadValue { field, value } => t!(
            "settings.theme_bad_value",
            field = *field,
            value = value.as_str()
        )
        .into_owned(),
    }
}

/// The dark themes: near-black, the gray of Atheer 0.4, and pure black.
pub(super) fn dark_style_options() -> [(DarkShade, Cow<'static, str>); 3] {
    [
        (DarkShade::Black, t!("settings.theme_dark")),
        (DarkShade::Gray, t!("settings.theme_gray")),
        (DarkShade::Pure, t!("settings.theme_pure_black")),
    ]
}

/// Which dark theme Dark and System use. It can be picked with Light too (for System later), and
/// then says when it applies; pure black says what it leaves out.
pub(super) fn dark_style(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    let note = if p.s.theme == ThemeMode::Light {
        Some(t!("settings.dark_style_note"))
    } else {
        (p.s.dark_shade == DarkShade::Pure).then(|| t!("settings.pure_black_note"))
    };
    sub_row_with(
        t!("settings.dark_style"),
        note,
        choice(
            "dark-style",
            &dark_style_options(),
            p.s.dark_shade,
            |st, v| st.dark_shade = v,
            p.ui,
        ),
    )
}

pub(super) fn file_icons_options() -> [(FileIcons, Cow<'static, str>); 3] {
    [
        (FileIcons::Atheer, t!("settings.file_icons_atheer")),
        (FileIcons::System, t!("settings.file_icons_system")),
        (FileIcons::Pack, t!("settings.file_icons_pack")),
    ]
}

/// The icon packs installed: a folder under Atheer's own, each with a manifest. Read when the row is
/// drawn, and only then — a handful of folders, and only while the pack is the choice.
pub(super) fn icon_pack_options() -> Vec<(String, Cow<'static, str>)> {
    let Some(dir) = crate::platform::icon_packs_dir() else {
        return Vec::new();
    };
    let Ok(read) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut packs: Vec<(String, Cow<'static, str>)> = read
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| {
            let id = entry.file_name().to_string_lossy().into_owned();
            let name = atheer_platform::icon_pack::read_manifest(&entry.path())
                .ok()
                .and_then(|manifest| manifest.name_ar.or(manifest.name))
                .unwrap_or_else(|| id.clone());
            Some((id, Cow::Owned(name)))
        })
        .collect();
    packs.sort_by(|a, b| a.1.cmp(&b.1));
    packs
}

/// Which icon pack the theme is drawn with: the pictures of a whole desktop, from one folder.
pub(super) fn icon_pack(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    let options = icon_pack_options();
    let current = p.s.icon_pack.clone().unwrap_or_default();
    let control = if options.is_empty() {
        div()
            .text_size(theme::fs_12())
            .text_color(theme::text_subtle())
            .child(readable(t!("settings.icon_pack_none").into_owned()))
            .into_any_element()
    } else {
        // The list is read again each time the row is drawn, so an option is picked by its place
        // in it rather than by its name.
        let ids: Vec<String> = options.iter().map(|(id, _)| id.clone()).collect();
        let at = ids.iter().position(|id| *id == current).unwrap_or(0);
        let pairs: Vec<(usize, Cow<'static, str>)> = options
            .iter()
            .enumerate()
            .map(|(ix, (_, name))| (ix, name.clone()))
            .collect();
        choice(
            "icon-pack",
            &pairs,
            at,
            move |st, ix| st.icon_pack = ids.get(ix).cloned(),
            p.ui,
        )
    };
    card(
        Icon::ViewGrid,
        t!("settings.icon_pack"),
        Some(t!("settings.icon_pack_desc")),
        control,
    )
}

/// Whose icons files, folders and drives have (#500).
pub(super) fn file_icons(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::Folder,
        t!("settings.file_icons"),
        Some(t!("settings.file_icons_desc")),
        choice(
            "file-icons",
            &file_icons_options(),
            p.s.file_icons,
            |st, v| st.file_icons = v,
            p.ui,
        ),
    )
}

/// The animation packs the themes site publishes (`atheer.animations/1`), each with the name the
/// user reads: Arabic in Arabic, English everywhere else. The site's catalog is the one list.
pub(super) fn motion_pack_options() -> Vec<(&'static str, Cow<'static, str>)> {
    let arabic = rust_i18n::locale().starts_with("ar");
    crate::motion::pack::packs()
        .iter()
        .map(|pack| {
            let name = crate::motion::pack::label(&pack.id, arabic);
            (pack.id.as_str(), Cow::Owned(name))
        })
        .collect()
}

/// The pack in the settings: the stored one, or the default when the catalog no longer has it.
fn chosen_pack(p: &Page<'_>) -> &'static str {
    let stored = p.s.motion_pack.as_str();
    crate::motion::pack::packs()
        .iter()
        .map(|pack| pack.id.as_str())
        .find(|id| *id == stored)
        .unwrap_or(crate::motion::pack::DEFAULT_PACK)
}

/// Which pack the app's animations draw with.
pub(super) fn motion_pack(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    let row = card(
        Icon::Bolt,
        t!("settings.motion_pack"),
        Some(t!("settings.motion_pack_desc")),
        choice(
            "motion-pack",
            &motion_pack_options(),
            chosen_pack(p),
            |st, id: &'static str| {
                st.motion_pack = id.to_owned();
                // At once, not only when the store has written it: the next frame draws with the
                // pack the user just picked.
                crate::motion::pack::set_selected(id);
            },
            p.ui,
        ),
    );
    // Hams explains his own settings from the row that moves him.
    div()
        .flex()
        .items_center()
        .child(row)
        .child(crate::hams::badge("settings.hams"))
        .into_any_element()
}

/// The app's own switch for its animations, above the pack: off, nothing moves.
pub(super) fn motion_on(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::Bolt,
        t!("settings.motion_on"),
        Some(t!("settings.motion_on_desc")),
        switch("motion-on", p.s.motion_on, |st| {
            st.motion_on = !st.motion_on;
            crate::motion::set_user_setting(st.motion_on);
        }),
    )
}

/// The show: a joke that takes the window for a minute (`workspace/prank.rs`).
pub(super) fn prank(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::Bolt,
        t!("settings.prank"),
        Some(t!("settings.prank_desc")),
        switch("prank", p.s.prank, |st| {
            st.prank = !st.prank;
            if st.prank {
                crate::workspace::prank::start();
            } else {
                crate::workspace::prank::stop();
            }
        }),
    )
}

/// The little devil that talks through the show.
pub(super) fn prank_hams(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::Bolt,
        t!("settings.prank_hams"),
        Some(t!("settings.prank_hams_desc")),
        switch("prank-hams", p.s.prank_hams, |st| {
            st.prank_hams = !st.prank_hams
        }),
    )
}

/// The materials of the sidebar and the top bar (Windows 11 only).
pub(super) fn material_options() -> [(Material, Cow<'static, str>); 4] {
    [
        (Material::Mica, t!("material.mica")),
        (Material::MicaAlt, t!("material.mica_alt")),
        (Material::Acrylic, t!("material.acrylic")),
        (Material::Solid, t!("material.solid")),
    ]
}

/// Whether the material is shown: on Windows 11 only. Without it the tint is the card's own row.
pub(super) fn material_shown(_: &Page<'_>) -> bool {
    theme::mica_available()
}

/// The window background card: the material of the sidebar and the top bar, with the tint as the
/// line under it (`registry.rs`).
pub(super) fn material(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::Window,
        t!("settings.backdrop"),
        Some(t!("settings.backdrop_desc")),
        choice(
            "material",
            &material_options(),
            p.s.material,
            |st, v| st.material = v,
            p.ui,
        ),
    )
}

/// The background tint: the line under the material, or the card's own row where there is no
/// material (Windows 10).
pub(super) fn tint(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    let control = choice(
        "tint",
        &tint_options(p.s.tint),
        p.s.tint,
        |st, v| st.tint = v,
        p.ui,
    );
    if material_shown(p) {
        sub_row(t!("settings.tint"), control)
    } else {
        card(
            Icon::Window,
            t!("settings.tint"),
            Some(t!("settings.tint_desc")),
            control,
        )
    }
}

/// The tints: none, the accent's, the file list's, a white file list, and each swatch color; a color set some other
/// way (the settings file) is listed too, so the current one always is.
pub(super) fn tint_options(current: Tint) -> Vec<(Tint, Cow<'static, str>)> {
    let mut options = vec![
        (Tint::None, t!("tint.none")),
        (Tint::Accent, t!("tint.accent")),
        // The sidebar and top bar as the file list, for whoever reads best on it (#576).
        (Tint::Paper, t!("tint.paper")),
        // The files area in pure white in the light theme, for whoever finds the near-white
        // over the material gray.
        (Tint::White, t!("tint.white")),
    ];
    options.extend(
        theme::ACCENT_PRESETS
            .iter()
            .map(|&(name, color)| (Tint::Color(color), accent_name(name))),
    );
    if let Tint::Color(color) = current
        && !options.iter().any(|(tint, _)| *tint == current)
    {
        options.push((current, Cow::Owned(Accent::hex(color))));
    }
    options
}

/// Accent: a round swatch per color and Windows' own, as one radio group, then "Custom", which
/// opens the hue strip and the code under them. The current color's name is beside the title: at
/// the end of the swatches it read as the name of the last one, "Custom" (#957).
pub(super) fn accent(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    row_over(
        Icon::Accent,
        t!("settings.accent"),
        Some(t!("settings.accent_desc")),
        Some(accent_label(p.s.accent)),
        accent_body(p, cx),
    )
}

pub(super) fn background(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let (s, page) = (p.s, p.panel);
    expander(
        "background",
        Icon::Image,
        t!("settings.background"),
        t!("settings.background_desc"),
        background_summary(s, page),
        page.expanded.contains("background"),
        background_body(s, page, p.window, cx),
        cx,
    )
}

/// The video behind the window (`video_backdrop.rs`): the file, whether it is held still, and
/// whether it stops while the app is in the background. It stands where the picture stands, and
/// the picture shows in its place when it can't play.
pub(super) fn background_video(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let (s, page) = (p.s, p.panel);
    let input = &page.video_input;
    // Why the file can't play, when it can't: the picture above stands in for it, and this says
    // so in words instead of leaving the user to wonder (`video_backdrop.rs`).
    let failed = s
        .background_video
        .as_deref()
        .and_then(crate::workspace::video_backdrop::failure);
    let field = crate::components::field(input, p.window, cx).w_full();
    let browse = text_button(
        "background-video-browse",
        t!("settings.browse"),
        cx.listener(|_, _: &ClickEvent, _, cx| {
            cx.emit(SettingsEvent::Browse(Browse::BackgroundVideo));
        }),
    );
    let chooser = div()
        .flex()
        .flex_col()
        .gap(theme::s_8())
        .child(field)
        .child(
            div()
                .flex()
                .items_center()
                .gap(theme::s_8())
                .child(browse)
                .when(s.background_video.is_some(), |d| {
                    d.child(text_button(
                        "background-video-clear",
                        t!("settings.background_clear"),
                        |_, _, cx| set(cx, |st| st.background_video = None),
                    ))
                }),
        )
        .child(
            div()
                .text_size(theme::fs_12())
                .text_color(theme::text_subtle())
                .child(readable(t!("settings.background_video_hint").into_owned())),
        );
    let body = div()
        .flex()
        .flex_col()
        .gap(theme::s_12())
        .child(video_kept(s, cx))
        .child(chooser)
        .child(video_opacity(s, page))
        .when_some(failed, |d, reason| {
            d.child(
                div()
                    .text_size(theme::fs_12())
                    .text_color(theme::danger())
                    .child(readable(reason)),
            )
        })
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(theme::s_12())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(theme::s_2())
                        .child(t!("settings.background_video_paused").into_owned())
                        .child(
                            div()
                                .text_size(theme::fs_12())
                                .text_color(theme::text_subtle())
                                .child(readable(
                                    t!("settings.background_video_paused_desc").into_owned(),
                                )),
                        ),
                )
                .child(switch(
                    "background-video-paused",
                    s.background_video_paused,
                    |st| {
                        st.background_video_paused = !st.background_video_paused;
                    },
                )),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(theme::s_12())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(theme::s_2())
                        .child(t!("settings.background_video_fps").into_owned())
                        .child(
                            div()
                                .text_size(theme::fs_12())
                                .text_color(theme::text_subtle())
                                .child(readable(
                                    t!("settings.background_video_fps_desc").into_owned(),
                                )),
                        ),
                )
                .child(switch(
                    "background-video-60fps",
                    s.background_video_fps >= 60,
                    |st| {
                        st.background_video_fps = if st.background_video_fps >= 60 {
                            30
                        } else {
                            60
                        };
                    },
                )),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(theme::s_12())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(theme::s_2())
                        .child(t!("settings.background_video_unfocused").into_owned())
                        .child(
                            div()
                                .text_size(theme::fs_12())
                                .text_color(theme::text_subtle())
                                .child(readable(
                                    t!("settings.background_video_unfocused_desc").into_owned(),
                                )),
                        ),
                )
                .child(switch(
                    "background-video-unfocused",
                    s.background_video_pause_unfocused,
                    |st| {
                        st.background_video_pause_unfocused = !st.background_video_pause_unfocused;
                    },
                )),
        )
        .into_any_element();
    expander(
        "background-video",
        Icon::PlayBadge,
        t!("settings.background_video"),
        t!("settings.background_video_desc"),
        video_summary(s),
        page.expanded.contains("background-video"),
        body,
        cx,
    )
}

/// The video card's line while it is closed: the video the window shows, or none.
fn video_summary(s: &Settings) -> AnyElement {
    let name = s
        .background_video
        .as_ref()
        .and_then(|path| path.file_name())
        .map_or_else(
            || t!("settings.background_none").into_owned(),
            |name| name.to_string_lossy().into_owned(),
        );
    div()
        .text_size(theme::fs_12())
        .text_color(theme::text_muted())
        .child(readable(name))
        .into_any_element()
}

/// The videos kept: one click makes one the window's background, as the pictures' library does.
/// A video set before the library existed is listed first until another is added beside it.
fn video_kept(s: &Settings, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let mut kept = s.video_library.clone();
    if let Some(current) = &s.background_video
        && !kept.iter().any(|path| path == current)
    {
        kept.insert(0, current.clone());
    }
    let picks = kept.into_iter().enumerate().map(|(ix, path)| {
        let active = s.background_video.as_deref() == Some(path.as_path());
        let name = path.file_name().map_or_else(
            || path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        );
        let to_pick = path.clone();
        let to_drop = path.clone();
        div()
            .flex()
            .items_center()
            .gap(theme::s_6())
            .rounded_full()
            .border_1()
            .border_color(if active {
                theme::signal()
            } else {
                theme::line()
            })
            .pl(theme::s_4())
            .pr(theme::s_10())
            .py(theme::s_4())
            .child(library_thumb(&path, cx))
            .child(
                div()
                    .id(("background-video-pick", ix))
                    .max_w(crate::theme::width_for_text(160.))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .cursor_pointer()
                    .text_size(theme::fs_12())
                    .text_color(if active {
                        theme::text()
                    } else {
                        theme::text_muted()
                    })
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                        let path = to_pick.clone();
                        set(cx, move |st: &mut Settings| {
                            st.background_video = Some(path.clone());
                        });
                    }))
                    .child(readable(name)),
            )
            .child(
                div()
                    .id(("background-video-drop", ix))
                    .flex_none()
                    .cursor_pointer()
                    .text_size(theme::fs_12())
                    .text_color(theme::text_subtle())
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                        let path = to_drop.clone();
                        set(cx, move |st: &mut Settings| {
                            st.video_library.retain(|kept| kept != &path);
                            if st.background_video.as_deref() == Some(path.as_path()) {
                                st.background_video = st.video_library.first().cloned();
                            }
                        });
                    }))
                    .child(readable(t!("settings.background_remove").into_owned())),
            )
            .into_any_element()
    });
    div()
        .flex()
        .flex_col()
        .gap(theme::s_8())
        .child(t!("settings.background_library").into_owned())
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(theme::s_8())
                .children(picks)
                .child(text_button(
                    "background-video-add",
                    t!("settings.background_add"),
                    cx.listener(|_, _: &ClickEvent, _, cx| {
                        cx.emit(SettingsEvent::Browse(Browse::BackgroundVideo));
                    }),
                )),
        )
        .into_any_element()
}

/// The video's darkness: the same `background_opacity` the picture's slider writes, so the two
/// backgrounds dim alike and neither surface looks like a feature of its own.
fn video_opacity(s: &Settings, page: &SettingsPanel) -> AnyElement {
    let opacity = s.background_opacity.min(100);
    div()
        .flex()
        .flex_col()
        .gap(theme::s_8())
        .child(t!("settings.background_opacity").into_owned())
        .child(
            div()
                .flex()
                .items_center()
                .gap(theme::s_12())
                .child(opacity_slider(
                    opacity,
                    page.slider_drag("background-video-opacity"),
                ))
                .child(
                    div()
                        .w(crate::theme::width_for_text(40.))
                        .text_color(theme::text_muted())
                        .child(format!("{opacity}%")),
                ),
        )
        .into_any_element()
}

/// A file's own picture, small, beside its name in the libraries: the photo itself or a video's
/// first frame, made once by `thumbs`. A plain box while it is made, or when the file has none.
fn library_thumb(path: &std::path::Path, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let side = crate::theme::scaled_px(24.);
    thumbs::want(path, cx);
    match thumbs::picture(path) {
        thumbs::Picture::Ready(image) => div()
            .size(side)
            .flex_none()
            .rounded(theme::r_4())
            .overflow_hidden()
            .child(
                gpui::img(image)
                    .size_full()
                    .object_fit(gpui::ObjectFit::Cover),
            )
            .into_any_element(),
        thumbs::Picture::None | thumbs::Picture::Pending => div()
            .size(side)
            .flex_none()
            .rounded(theme::r_4())
            .border_1()
            .border_color(theme::line())
            .bg(theme::wash())
            .into_any_element(),
    }
}

pub(super) fn font(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    font_card(p.s, &p.panel.fonts, p.ui)
}

/// The weights ordinary text can have in the chosen font (#1408): the font's own, up to the
/// weight of emphasized text.
fn text_weights(p: &Page<'_>) -> Vec<(u16, Cow<'static, str>)> {
    p.panel
        .font_weights
        .1
        .iter()
        .filter(|(weight, _)| *weight <= theme::TEXT_WEIGHT_MAX)
        .map(|(weight, name)| {
            let name = if name.is_empty() {
                weight.to_string()
            } else {
                name.clone()
            };
            (*weight, Cow::Owned(name))
        })
        .collect()
}

/// Whether the font leaves a choice of weight.
pub(super) fn has_text_weights(p: &Page<'_>) -> bool {
    text_weights(p).len() > 1
}

pub(super) fn font_weight(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    let options = text_weights(p);
    // A weight the font doesn't have is drawn in its nearest one.
    let drawn = options
        .iter()
        .map(|(weight, _)| *weight)
        .min_by_key(|weight| weight.abs_diff(p.s.font_weight))
        .unwrap_or(p.s.font_weight);
    sub_row(
        t!("settings.font_weight"),
        choice(
            "font-weight",
            &options,
            drawn,
            |st, v| st.font_weight = v,
            p.ui,
        ),
    )
}

/// The text's size alone (#329, #1413): the system's, or one chosen here.
pub(super) fn text_size(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    let system = t!(
        "settings.text_size_system",
        percent = theme::system_text_size_pct()
    );
    let mut options = vec![(None, system)];
    options.extend(theme::TEXT_SIZES.map(|pct| (Some(pct), Cow::Owned(format!("{pct}%")))));
    sub_row(
        t!("settings.text_size"),
        choice(
            "text-size",
            &options,
            p.s.text_size,
            |st, v| st.text_size = v,
            p.ui,
        ),
    )
}

/// The interface's size; the list's density is a line under it (#230).
pub(super) fn ui_scale(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::Density,
        t!("settings.ui_scale"),
        None,
        choice(
            "ui-scale",
            &theme::SCALES.map(|pct| (pct, Cow::Owned(format!("{pct}%")))),
            p.s.ui_scale,
            |st, v: u32| st.ui_scale = v,
            p.ui,
        ),
    )
}

/// How tightly the list's rows are packed.
pub(super) fn density_options() -> [(Density, Cow<'static, str>); 3] {
    [
        (Density::Compact, t!("density.compact")),
        (Density::Standard, t!("density.standard")),
        (Density::Comfortable, t!("density.comfortable")),
    ]
}

pub(super) fn density(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    sub_row(
        t!("settings.list_density"),
        choice(
            "density",
            &density_options(),
            p.s.density,
            |st, v| st.density = v,
            p.ui,
        ),
    )
}

/// The background image card's thumbnail.
pub(super) struct BackdropThumb {
    path: PathBuf,
    /// `None` while decoding.
    image: Option<std::sync::Arc<gpui::RenderImage>>,
    /// The file couldn't be read or decoded.
    failed: bool,
}

/// Thumbnail and preview size in the background image card.
const BACKDROP_THUMB: (f32, f32) = (160., 100.);
/// Decoded size: twice the thumbnail, for high-DPI screens.
const BACKDROP_THUMB_PX: u32 = 320;
fn slider_w() -> gpui::Pixels {
    crate::theme::scaled_px(240.)
}

/// Accent color for the hex input; defaults to Atheer orange.
/// The colour the mark is drawn in: automatic (the dark mark on a dark interface, blue on a
/// light), or one of the twelve it comes in. Each choice is the mark itself in that colour.
pub(super) fn icon_color(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let current = p.s.icon_color;
    let count = crate::brand::COLORS.len() as u8;
    let name = |choice: u8| {
        if choice == 0 {
            t!("settings.icon_color_auto").into_owned()
        } else {
            crate::brand::COLORS[(choice as usize - 1).min(count as usize - 1)].to_owned()
        }
    };
    let picks = (0..=count).map(|choice| {
        let selected = current == choice;
        div()
            .id(("icon-color", choice as usize))
            .debug_selector(move || format!("icon-color-{choice}"))
            .size(theme::scaled_px(44.))
            .rounded(theme::r_card())
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .when(selected, |d| d.border_2().border_color(theme::signal()))
            .when(!selected, |d| d.border_1().border_color(theme::line()))
            .hover(|d| d.bg(theme::wash()))
            .on_click(move |_, window, cx| {
                crate::prefs::set_icon_color(choice, cx);
                crate::settings::SettingsStore::global(cx).update(cx, |store, cx| {
                    store.update(|st| st.icon_color = choice, cx);
                });
                // This window's taskbar button takes the new colour now; another window's on the
                // next frame it is drawn for.
                crate::icon::apply(window);
            })
            .child(crate::brand::mark_in(
                if choice == 0 {
                    crate::brand::shown()
                } else {
                    crate::brand::COLORS[(choice as usize - 1).min(count as usize - 1)]
                },
                theme::scaled_px(28.),
            ))
            .into_any_element()
    });
    let note = (current == 0 && crate::theme::is_dark())
        .then(|| t!("settings.icon_color_auto_dark").into_owned());
    row_over(
        Icon::Image,
        t!("settings.icon_color"),
        Some(t!("settings.icon_color_desc")),
        Some(name(current)),
        div()
            .flex()
            .flex_col()
            .gap(theme::s_6())
            .child(div().flex().flex_wrap().gap(theme::s_6()).children(picks))
            .children(note)
            .into_any_element(),
    )
}

pub(super) fn accent_color(accent: Accent) -> u32 {
    chosen_accent(accent).unwrap_or(theme::ATHEER_ACCENT)
}

/// The theme in words, for "Reset to default".
pub(super) fn theme_label(mode: ThemeMode) -> Cow<'static, str> {
    match mode {
        ThemeMode::System => t!("settings.theme_system"),
        ThemeMode::Light => t!("settings.theme_light"),
        ThemeMode::Dark => t!("settings.theme_dark"),
    }
}

/// Name of the current accent: the swatch name, or the hex value for a custom color.
pub(super) fn accent_label(accent: Accent) -> String {
    match accent {
        Accent::Atheer => t!("accent.atheer").into_owned(),
        Accent::Windows => t!("settings.accent_windows").into_owned(),
        Accent::Color(color) => color_label(color),
    }
}

fn color_label(color: u32) -> String {
    theme::ACCENT_PRESETS
        .iter()
        .find(|&&(_, preset)| preset == color)
        .map_or_else(
            || Accent::hex(color),
            |&(name, _)| accent_name(name).into_owned(),
        )
}

pub(super) fn tint_label(tint: Tint) -> String {
    match tint {
        Tint::None => t!("tint.none").into_owned(),
        Tint::Accent => t!("tint.accent").into_owned(),
        Tint::Paper => t!("tint.paper").into_owned(),
        Tint::White => t!("tint.white").into_owned(),
        Tint::Color(color) => color_label(color),
    }
}

/// The accent's swatches (Atheer orange, each preset, Windows' own) as one radio group, "Custom"
/// beside them; the hue strip and code under them while "Custom" is open.
fn accent_body(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let (page, window) = (p.panel, p.window);
    let current = p.s.accent;
    let focus = &page.radios[1];
    let held = held(focus, window);
    let mut options: Vec<(String, Accent, gpui::Background)> = vec![(
        t!("accent.atheer").into_owned(),
        Accent::Atheer,
        theme::accent_default().into(),
    )];
    options.extend(theme::ACCENT_PRESETS.iter().map(|&(name, color)| {
        (
            accent_name(name).into_owned(),
            Accent::Color(color),
            theme::accent_preview(color).into(),
        )
    }));
    if let Some(system) = crate::platform::sys::system_accent() {
        // Two-toned: Windows' own color, not one more swatch of the same.
        let color = theme::accent_preview(system);
        options.push((
            t!("settings.accent_windows").into_owned(),
            Accent::Windows,
            gpui::linear_gradient(
                135.,
                gpui::linear_color_stop(color, 0.49),
                gpui::linear_color_stop(theme::blend(color, theme::card(), 0.5), 0.51),
            ),
        ));
    }
    let mut picks = Vec::new();
    let mut at = None;
    let swatches = options
        .into_iter()
        .enumerate()
        .map(|(ix, (label, accent, fill))| {
            let selected = current == accent;
            if selected {
                at = Some(ix);
            }
            let pick = pick(move |st| st.accent = accent, held, selected);
            picks.push(Rc::clone(&pick.0));
            swatch(("accent", ix), label, selected, fill, &pick)
        })
        .collect();
    let swatches = radio_group(
        "accent-swatches",
        t!("settings.accent"),
        focus,
        picks,
        at,
        swatches,
    );
    let open = page.expanded.contains(CUSTOM);
    div()
        .flex()
        .flex_col()
        .gap(theme::s_12())
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(theme::s_8())
                .child(swatches)
                .child(custom_swatch(open, custom_accent(current), cx)),
        )
        .when(open, |d| {
            d.child(custom_editor(&page.accent_input, window, cx))
        })
        .into_any_element()
}

/// "Custom": opens and closes the hue strip and code under the swatches; ringed while the accent
/// is a color of the user's own.
fn custom_swatch(open: bool, picked: bool, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let label = t!("settings.custom").into_owned();
    let hues = crate::components::hues(theme::accent_preview);
    let dot = crate::components::swatch_dot(swatch_size(), hues)
        .id(CUSTOM)
        .debug_selector(|| CUSTOM.to_owned())
        .a11y(gpui::Role::Button, label.clone())
        .a11y_open_close(open, cx.entity().downgrade(), |this, _, cx| {
            this.toggle_card(CUSTOM, cx);
        })
        .key_stop()
        .tooltip(crate::workspace::tooltip(label))
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_card(CUSTOM, cx)));
    crate::components::swatch_ring(picked, dot.into_any_element()).into_any_element()
}

/// The custom accent: the hue strip and the `#RRGGBB` code.
fn custom_editor(input: &Entity<TextInput>, window: &Window, cx: &App) -> AnyElement {
    // A short code beside the strip: a field at a small button's height and text size.
    let code = crate::components::field(input, window, cx)
        .debug_selector(|| "accent-code".to_owned())
        .w(crate::theme::width_for_text(96.))
        .h(theme::h_ctl_sm())
        .text_size(theme::fs_12());
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(theme::s_12())
        .child(
            div()
                .text_size(theme::fs_12())
                .text_color(theme::text_muted())
                .child(t!("settings.custom").into_owned()),
        )
        .child(hue_strip())
        .child(code)
        .into_any_element()
}

/// Font: every installed font, with the default first.
fn font_card(s: &Settings, fonts: &std::rc::Rc<Vec<SharedString>>, ui: &Ui) -> AnyElement {
    let mut options: Vec<(usize, Cow<'static, str>)> = vec![(0, t!("settings.font_default"))];
    options.extend(
        fonts
            .iter()
            .enumerate()
            .map(|(ix, name)| (ix + 1, Cow::Owned(name.to_string()))),
    );
    // Fonts still loading, or the font was removed: show the configured name anyway.
    let mut current = fonts
        .iter()
        .position(|name| name.as_ref() == s.font)
        .map_or(0, |ix| ix + 1);
    if current == 0 && !s.font.is_empty() {
        current = options.len();
        options.push((current, Cow::Owned(s.font.clone())));
    }
    // Each option is drawn in its own font; "Default" in the default UI font.
    let names: std::rc::Rc<Vec<SharedString>> = std::rc::Rc::new(
        options
            .iter()
            .enumerate()
            .map(|(ix, (_, name))| {
                if ix == 0 {
                    theme::default_ui_font()
                } else {
                    SharedString::from(name.to_string())
                }
            })
            .collect(),
    );
    let font_of: OptionFont = {
        let names = Rc::clone(&names);
        std::rc::Rc::new(move |ix: usize| names.get(ix).cloned())
    };
    // Live sample under the name, in the chosen font.
    let sample = div()
        .text_size(theme::fs_13())
        .text_color(theme::text_muted())
        .when_some(names.get(current).cloned(), gpui::Styled::font_family)
        .child(t!("settings.font_sample").into_owned())
        .into_any_element();
    let fonts = Rc::clone(fonts);
    row(
        Icon::Font,
        t!("settings.font").into_owned().into(),
        Some(sample),
        choice_with(
            "font",
            &options,
            current,
            move |ix: usize, cx| {
                let fonts = Rc::clone(&fonts);
                set(cx, move |st| {
                    // The weight was chosen among the other font's.
                    st.font_weight = Settings::default().font_weight;
                    if ix == 0 {
                        st.font.clear();
                    } else if let Some(name) = fonts.get(ix - 1) {
                        st.font = name.to_string();
                    }
                });
            },
            Some(font_of),
            ui,
        ),
    )
}

/// Right side of the background image header: a small thumbnail and the file name.
fn background_summary(s: &Settings, page: &SettingsPanel) -> AnyElement {
    let name = s
        .background_image
        .as_ref()
        .and_then(|p| p.file_name())
        .map_or_else(
            || t!("settings.background_none").into_owned(),
            |n| n.to_string_lossy().into_owned(),
        );
    let image = page.backdrop.as_ref().and_then(|t| t.image.clone());
    div()
        .flex()
        .items_center()
        .gap(theme::s_8())
        .children(image.map(|image| {
            div()
                .w(crate::theme::scaled_px(32.))
                .h(crate::theme::scaled_px(20.))
                .flex_none()
                .rounded(theme::r_4())
                .overflow_hidden()
                .border_1()
                .border_color(theme::line())
                .child(
                    gpui::img(image)
                        .size_full()
                        .object_fit(gpui::ObjectFit::Cover),
                )
        }))
        .child(
            div()
                .max_w(crate::theme::width_for_text(220.))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(theme::fs_12())
                .text_color(theme::text_muted())
                .child(name),
        )
        .into_any_element()
}

/// Background image: thumbnail of the chosen file with Browse and Clear (or paste a path and
/// press Enter), then opacity with a live preview of the file list paper. Can also be set from an
/// image's context menu.
#[expect(
    clippy::too_many_lines,
    reason = "The card's two parts (choosing the image, then how strongly it shows) are kept together"
)]
fn background_body(
    s: &Settings,
    page: &SettingsPanel,
    window: &Window,
    cx: &mut Context<SettingsPanel>,
) -> AnyElement {
    let (thumb_w, thumb_h) = BACKDROP_THUMB;
    let input = &page.image_input;
    let field = crate::components::field(input, window, cx).w_full();
    let thumb = page.backdrop.as_ref();
    let image = thumb.and_then(|t| t.image.clone());
    // Thumbnail, or what stands in for it: nothing chosen, still decoding, or unreadable.
    let placeholder = |icon: Icon, text: Option<String>| {
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(theme::s_4())
            .bg(theme::wash())
            .text_size(theme::fs_12())
            .text_color(theme::text_subtle())
            .child(
                svg()
                    .path(icon.path())
                    .size(theme::s_20())
                    .text_color(theme::text_disabled()),
            )
            .children(text)
            .into_any_element()
    };
    let thumbnail = match (s.background_image.is_some(), &image, thumb) {
        (false, _, _) => placeholder(
            Icon::Image,
            Some(t!("settings.background_none").into_owned()),
        ),
        (true, Some(image), _) => gpui::img(Arc::clone(image))
            .size_full()
            .object_fit(gpui::ObjectFit::Cover)
            .into_any_element(),
        (true, None, Some(t)) if t.failed => placeholder(
            Icon::Close,
            Some(t!("settings.background_unreadable").into_owned()),
        ),
        (true, None, _) => placeholder(Icon::Image, None),
    };
    let frame = |child: AnyElement| {
        div()
            .w(px(thumb_w))
            .h(px(thumb_h))
            .flex_none()
            .rounded(theme::r_8())
            .overflow_hidden()
            .border_1()
            .border_color(theme::line_strong())
            .child(child)
    };
    let browse = text_button(
        "background-browse",
        t!("settings.browse"),
        cx.listener(|_, _: &ClickEvent, _, cx| {
            cx.emit(SettingsEvent::Browse(Browse::BackgroundImage));
        }),
    );
    let chooser = div()
        .flex()
        .items_center()
        .gap(theme::s_16())
        .child(frame(thumbnail))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(theme::s_8())
                .child(field)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(theme::s_8())
                        .child(browse)
                        .when(s.background_image.is_some(), |d| {
                            d.child(text_button(
                                "background-clear",
                                t!("settings.background_clear"),
                                |_, _, cx| set(cx, |st| st.background_image = None),
                            ))
                        }),
                )
                .child(
                    div()
                        .text_size(theme::fs_12())
                        .text_color(theme::text_subtle())
                        .child(readable(t!("settings.background_hint").into_owned())),
                ),
        );
    let opacity = s.background_opacity.min(100);
    // Live preview: the file list paper with the image at this opacity under a few rows.
    let preview = {
        let line = |width: f32, color: gpui::Rgba| {
            div()
                .h(crate::theme::scaled_px(4.))
                .w(px(width))
                .rounded(theme::R_FULL)
                .bg(color)
        };
        let row = |selected: bool, width: f32| {
            div()
                .h(crate::theme::scaled_px(16.))
                .px(theme::s_6())
                .flex()
                .items_center()
                .gap(theme::s_6())
                .rounded(theme::r_4())
                .when(selected, |d| d.bg(theme::selection()))
                .child(
                    div()
                        .size(crate::theme::scaled_px(8.))
                        .rounded(theme::r_4())
                        .bg(theme::text_disabled()),
                )
                .child(line(
                    width,
                    if selected {
                        theme::text_muted()
                    } else {
                        theme::text_disabled()
                    },
                ))
        };
        div()
            .size_full()
            .relative()
            .bg(theme::surface())
            .children(image.map(|image| {
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .opacity(f32::from(opacity) / 100.)
                    .child(
                        gpui::img(image)
                            .size_full()
                            .object_fit(gpui::ObjectFit::Cover),
                    )
            }))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .p(theme::s_8())
                    .flex()
                    .flex_col()
                    .gap(theme::s_4())
                    .child(row(false, 70.))
                    .child(row(true, 52.))
                    .child(row(false, 84.))
                    .child(row(false, 60.))
                    .child(row(false, 76.)),
            )
            .into_any_element()
    };
    let strength = div()
        .flex()
        .items_center()
        .gap(theme::s_16())
        .child(frame(preview))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(theme::s_8())
                .child(t!("settings.background_opacity").into_owned())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(theme::s_12())
                        .child(opacity_slider(
                            opacity,
                            page.slider_drag("background-opacity"),
                        ))
                        .child(
                            div()
                                .w(crate::theme::width_for_text(40.))
                                .text_color(theme::text_muted())
                                .child(format!("{opacity}%")),
                        ),
                )
                .child(
                    div()
                        .text_size(theme::fs_12())
                        .text_color(theme::text_subtle())
                        .child(t!("settings.background_preview").into_owned()),
                ),
        );
    // The pictures kept: one click switches the background to one of them, rather than deleting
    // the file and choosing another. A picture set before the library existed is listed first
    // until another is added beside it.
    let kept: Vec<std::path::PathBuf> = {
        let mut kept: Vec<std::path::PathBuf> = s
            .background_library
            .iter()
            .map(|wallpaper| wallpaper.path.clone())
            .collect();
        if let Some(current) = &s.background_image {
            if !kept.iter().any(|path| path == current) {
                kept.insert(0, current.clone());
            }
        }
        kept
    };
    let library = (!kept.is_empty()).then(|| {
        let picks = kept.into_iter().enumerate().map(|(ix, path)| {
            let active = s.background_image.as_deref() == Some(path.as_path());
            let name = path.file_name().map_or_else(
                || path.display().to_string(),
                |name| name.to_string_lossy().into_owned(),
            );
            let to_pick = path.clone();
            let to_drop = path.clone();
            div()
                .flex()
                .items_center()
                .gap(theme::s_6())
                .rounded_full()
                .border_1()
                .border_color(if active {
                    theme::signal()
                } else {
                    theme::line()
                })
                .pl(theme::s_4())
                .pr(theme::s_10())
                .py(theme::s_4())
                .child(library_thumb(&path, cx))
                .child(
                    div()
                        .id(("background-pick", ix))
                        .max_w(crate::theme::width_for_text(160.))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .cursor_pointer()
                        .text_size(theme::fs_12())
                        .text_color(if active {
                            theme::text()
                        } else {
                            theme::text_muted()
                        })
                        .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                            let path = to_pick.clone();
                            set(cx, move |st: &mut Settings| {
                                st.background_image = Some(path.clone());
                            });
                        }))
                        .child(readable(name)),
                )
                .child(
                    div()
                        .id(("background-drop", ix))
                        .flex_none()
                        .cursor_pointer()
                        .text_size(theme::fs_12())
                        .text_color(theme::text_subtle())
                        .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                            let path = to_drop.clone();
                            set(cx, move |st: &mut Settings| {
                                st.background_library.retain(|kept| kept.path != path);
                                if st.background_image.as_deref() == Some(path.as_path()) {
                                    st.background_image =
                                        st.background_library.first().map(|kept| kept.path.clone());
                                }
                            });
                        }))
                        .child(readable(t!("settings.background_remove").into_owned())),
                )
                .into_any_element()
        });
        div()
            .flex()
            .flex_col()
            .gap(theme::s_8())
            .child(t!("settings.background_library").into_owned())
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(theme::s_8())
                    .children(picks)
                    .child(text_button(
                        "background-add",
                        t!("settings.background_add"),
                        cx.listener(|_, _: &ClickEvent, _, cx| {
                            cx.emit(SettingsEvent::Browse(Browse::BackgroundImage));
                        }),
                    )),
            )
    });
    // Where the picture drawn shows: under the file list, under the pages, or both.
    let scope = s.background_image.as_ref().map(|path| {
        let path = path.clone();
        let current = s.background_scope();
        let mut pills: Vec<AnyElement> = Vec::new();
        for (id, label, value) in [
            (
                "background-scope-both",
                t!("settings.background_scope_both").into_owned(),
                crate::settings::BackdropScope::Both,
            ),
            (
                "background-scope-files",
                t!("settings.background_scope_files").into_owned(),
                crate::settings::BackdropScope::Files,
            ),
            (
                "background-scope-pages",
                t!("settings.background_scope_pages").into_owned(),
                crate::settings::BackdropScope::Pages,
            ),
        ] {
            let active = current == value;
            let to_set = path.clone();
            pills.push(
                div()
                    .id(id)
                    .rounded_full()
                    .border_1()
                    .border_color(if active {
                        theme::signal()
                    } else {
                        theme::line()
                    })
                    .px(theme::s_10())
                    .py(theme::s_4())
                    .cursor_pointer()
                    .text_size(theme::fs_12())
                    .text_color(if active {
                        theme::text()
                    } else {
                        theme::text_muted()
                    })
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                        let path = to_set.clone();
                        set(cx, move |st: &mut Settings| {
                            if !st.background_library.iter().any(|kept| kept.path == path) {
                                st.background_library.push(crate::settings::Wallpaper {
                                    path: path.clone(),
                                    scope: value,
                                });
                                return;
                            }
                            if let Some(kept) = st
                                .background_library
                                .iter_mut()
                                .find(|kept| kept.path == path)
                            {
                                kept.scope = value;
                            }
                        });
                    }))
                    .child(readable(label))
                    .into_any_element(),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(theme::s_8())
            .child(t!("settings.background_scope").into_owned())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme::s_8())
                    .children(pills),
            )
    });

    div()
        .flex()
        .flex_col()
        .gap(theme::s_16())
        .child(chooser)
        .children(library)
        .children(scope)
        .child(div().h(px(1.)).bg(theme::line()))
        .child(strength)
        .into_any_element()
}

/// Opacity slider, 0 to 100 %. Press anywhere on it to jump there, drag to adjust; the setting
/// (and the list behind) follows while dragging.
fn opacity_slider(value: u8, dragging: std::rc::Rc<std::cell::Cell<bool>>) -> AnyElement {
    let value = value.min(100);
    let track = crate::slider::slider(
        f32::from(value) / 100.,
        dragging,
        // 0 to 1 in, 0 to 100 out: the cast can't truncate.
        std::rc::Rc::new(|fraction: f32, _: &mut Window, cx: &mut App| {
            set_backdrop_opacity((fraction * 100.).round() as u8, cx);
        }),
    )
    .w(slider_w());
    // A tab stop of its own: Left and Right move it by 5, Page Up and Page Down by 20, Home and
    // End to either end, as a Windows slider (#322).
    div()
        .id("backdrop-opacity")
        .a11y(
            gpui::Role::Slider,
            t!("settings.background_opacity").into_owned(),
        )
        .a11y_node(move |node| {
            node.set_numeric_value(f64::from(value));
            node.set_min_numeric_value(0.);
            node.set_max_numeric_value(100.);
            node.set_numeric_value_step(5.);
        })
        .key_stop()
        .rounded(theme::r_8())
        .on_key_down(move |event: &gpui::KeyDownEvent, _, cx| {
            if event.keystroke.modifiers.modified() {
                return;
            }
            let to = match event.keystroke.key.as_str() {
                "left" | "down" => value.saturating_sub(5),
                "right" | "up" => value.saturating_add(5).min(100),
                "pagedown" => value.saturating_sub(20),
                "pageup" => value.saturating_add(20).min(100),
                "home" => 0,
                "end" => 100,
                _ => return,
            };
            cx.stop_propagation();
            set_backdrop_opacity(to, cx);
        })
        .child(track)
        .into_any_element()
}

fn set_backdrop_opacity(value: u8, cx: &mut App) {
    if SettingsStore::global(cx)
        .read(cx)
        .settings
        .background_opacity
        != value
    {
        set(cx, |st| st.background_opacity = value);
    }
}

/// Swatch name, shown as the hover tooltip.
fn accent_name(name: &str) -> Cow<'static, str> {
    match name {
        "blue" => t!("accent.blue"),
        "indigo" => t!("accent.indigo"),
        "purple" => t!("accent.purple"),
        "pink" => t!("accent.pink"),
        "red" => t!("accent.red"),
        "amber" => t!("accent.amber"),
        "green" => t!("accent.green"),
        "teal" => t!("accent.teal"),
        _ => t!("accent.graphite"),
    }
}

/// Hue strip: 36 cells, click to pick that hue.
fn hue_strip() -> impl IntoElement {
    crate::components::hue_strip("accent-hue", theme::accent_preview, |color, _, cx| {
        set(cx, |s| s.accent = Accent::Color(color));
    })
    .w(theme::scaled_px(288.))
}

impl SettingsPanel {
    /// Decodes the background image card's thumbnail on a background thread whenever the image
    /// changes (Browse, the path field, the image context menu).
    pub(super) fn sync_backdrop_thumb(&mut self, cx: &mut Context<Self>) {
        let wanted = SettingsStore::global(cx)
            .read(cx)
            .settings
            .background_image
            .clone();
        if self.backdrop.as_ref().map(|t| &t.path) == wanted.as_ref() {
            return;
        }
        // Free the old thumbnail's texture, not just the reference.
        if let Some(old) = self.backdrop.take().and_then(|t| t.image) {
            crate::media::drop_image_later(old, cx);
        }
        let Some(path) = wanted else {
            return;
        };
        self.backdrop = Some(BackdropThumb {
            path: path.clone(),
            image: None,
            failed: false,
        });
        let fs = Arc::clone(&self.fs);
        let (tx, rx) = flume::bounded(1);
        let source = path.clone();
        crate::explorer::spawn_thread("backdrop-thumb", move || {
            let thumb = fs
                .read(&source, atheer_core::filetype::MAX_THUMBNAIL_SOURCE)
                .ok()
                .and_then(|bytes| {
                    atheer_core::thumbs::decode_thumbnail(&bytes, BACKDROP_THUMB_PX).ok()
                });
            let _ = tx.send(thumb);
        });
        cx.spawn(async move |this, cx| {
            let Ok(thumb) = rx.recv_async().await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                let image = thumb.and_then(crate::media::to_render_image);
                match this.backdrop.as_mut().filter(|t| t.path == path) {
                    Some(thumb) => {
                        thumb.failed = image.is_none();
                        thumb.image = image;
                    }
                    // Changed again while decoding.
                    None => {
                        if let Some(image) = image {
                            crate::media::drop_image_later(image, cx);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Hex input: a full six-digit value applies as soon as it is typed or pasted. Enter and Esc return to the page.
    pub(super) fn on_accent_input(
        &mut self,
        input: &Entity<TextInput>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = input.read(cx).committed_text();
        // While typing only accept six digits, otherwise the third digit would apply as #RGB. Shorthand needs Enter.
        let complete = text.trim().trim_start_matches('#').len() == 6;
        if (complete || *event == InputEvent::Confirm)
            && let Some(color) = Accent::parse_hex(&text)
        {
            set(cx, |s| {
                if accent_color(s.accent) != color {
                    s.accent = Accent::Color(color);
                }
            });
        }
        if matches!(event, InputEvent::Confirm | InputEvent::Cancel) {
            window.focus(&self.focus, cx);
            self.sync_accent_input(window, cx);
        }
    }

    /// The video behind the window, typed or pasted as a path: the same way the picture is set
    /// (`on_image_input`).
    pub(super) fn on_video_input(
        &mut self,
        input: &Entity<TextInput>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if *event == InputEvent::Changed {
            return;
        }
        if *event == InputEvent::Confirm {
            let text = input.read(cx).committed_text();
            let text = text.trim().trim_matches('"').trim();
            let path = (!text.is_empty()).then(|| PathBuf::from(text));
            set(cx, |s| s.background_video = path);
        }
        window.focus(&self.focus, cx);
        self.sync_accent_input(window, cx);
    }

    pub(super) fn on_image_input(
        &mut self,
        input: &Entity<TextInput>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if *event == InputEvent::Changed {
            return;
        }
        if *event == InputEvent::Confirm {
            // Paths pasted from Explorer's "Copy as path" are quoted.
            let text = input.read(cx).committed_text();
            let text = text.trim().trim_matches('"').trim();
            let path = (!text.is_empty()).then(|| PathBuf::from(text));
            set(cx, |s| s.background_image = path);
        }
        window.focus(&self.focus, cx);
        self.sync_accent_input(window, cx);
    }

    /// Keeps the hex input in sync when the accent changes elsewhere (swatches, hue strip). Left
    /// alone while focused. Runs whenever the settings change.
    pub(super) fn sync_accent_input(&mut self, window: &Window, cx: &mut Context<Self>) {
        // Settings changed: the background image may be a new one.
        self.sync_backdrop_thumb(cx);
        // Same for the background image path, which the clear button and image context menu can change.
        // The video's path, which the card's Browse and Clear buttons change.
        let video = self.video_input.clone();
        if !video.focus_handle(cx).is_focused(window) {
            let text = SettingsStore::global(cx)
                .read(cx)
                .settings
                .background_video
                .as_ref()
                .map_or_default(|p| p.display().to_string());
            video.update(cx, |input, cx| {
                if input.text() != text {
                    input.set_text(text, cx);
                }
            });
        }
        let image = self.image_input.clone();
        if !image.focus_handle(cx).is_focused(window) {
            let text = SettingsStore::global(cx)
                .read(cx)
                .settings
                .background_image
                .as_ref()
                .map_or_default(|p| p.display().to_string());
            image.update(cx, |input, cx| {
                if input.text() != text {
                    input.set_text(text, cx);
                }
            });
        }
        let input = self.accent_input.clone();
        if input.focus_handle(cx).is_focused(window) {
            return;
        }
        let text = Accent::hex(accent_color(
            SettingsStore::global(cx).read(cx).settings.accent,
        ));
        input.update(cx, |input, cx| {
            if input.text() != text {
                input.set_text(text, cx);
            }
        });
    }
}
