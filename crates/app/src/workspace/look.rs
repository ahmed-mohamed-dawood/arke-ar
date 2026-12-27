// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The window's look: light or dark, accent, tint, material and the other appearance settings,
//! applied from settings and the system.

use gpui::{App, Context, Window, WindowAppearance};

use super::Workspace;
use crate::explorer::Explorer;
use crate::settings::SettingsStore;
use crate::theme;

/// Actual accent color for the setting; `None` is the default Arke orange.
pub(crate) fn chosen_accent(accent: crate::settings::Accent) -> Option<u32> {
    match accent {
        crate::settings::Accent::Arke => None,
        // Fall back to the default if the system color cannot be read.
        crate::settings::Accent::Windows => crate::platform::sys::system_accent(),
        crate::settings::Accent::Color(color) => Some(color),
    }
}

/// The theme's dark style for the setting.
pub(super) const fn dark_style(shade: crate::settings::DarkShade) -> theme::DarkStyle {
    use crate::settings::DarkShade;
    match shade {
        DarkShade::Black => theme::DarkStyle::Black,
        DarkShade::Gray => theme::DarkStyle::Gray,
        DarkShade::Pure => theme::DarkStyle::Pure,
    }
}

/// Applies light/dark mode and accent. Mode priority: ARKE_THEME, then settings, then system.
/// With Mica the window frame follows too, so Mica picks up the same color.
pub(crate) fn apply_theme(window: &mut Window, cx: &mut App) {
    let forced = std::env::var("ARKE_THEME")
        .ok()
        .and_then(|v| match v.as_str() {
            "light" => Some(false),
            "dark" => Some(true),
            _ => None,
        });
    let look = SettingsStore::global(cx).read(cx).settings.clone();
    let accent = chosen_accent(look.accent);
    let chosen = match look.theme {
        crate::settings::ThemeMode::Light => Some(false),
        crate::settings::ThemeMode::Dark => Some(true),
        crate::settings::ThemeMode::System => None,
    };
    // Run as another account than the desktop's, "System" is the desktop's (#1118).
    let dark = forced
        .or(chosen)
        .or_else(|| crate::platform::sys::desktop_user_light_theme().map(|light| !light))
        .unwrap_or_else(|| is_dark(window.appearance()));
    // First: whether there is a material depends on both, and the accent and tint are worked out
    // against the dark palette.
    if dark != theme::is_dark() {
        theme::set_dark(dark);
        window.refresh();
    }
    theme::set_dark_style(dark_style(look.dark_shade));
    theme::set_sidebar_collapsed(look.sidebar_collapsed);
    theme::set_accent(accent);
    theme::set_tint(match look.tint {
        crate::settings::Tint::None
        | crate::settings::Tint::Paper
        | crate::settings::Tint::White => None,
        crate::settings::Tint::Accent => Some(accent.unwrap_or(theme::ARKE_ACCENT)),
        crate::settings::Tint::Color(color) => Some(color),
    });
    // The sidebar and top bar in the file list's color (#576).
    theme::set_frame_paper(look.tint == crate::settings::Tint::Paper);
    // The file list in pure white in the light theme.
    theme::set_white_paper(look.tint == crate::settings::Tint::White);
    crate::prefs::apply(&look, cx);
    // The system's icons, the theme's pack, or Arke's own: the pack is read on a thread of its
    // own and takes the place of the system's pictures, so both are on the same switch.
    crate::system_look::set(look.file_icons != crate::settings::FileIcons::Arke, cx);
    crate::icon_pack::set(
        match look.file_icons {
            crate::settings::FileIcons::Pack => look.icon_pack.clone(),
            _ => None,
        },
        cx,
    );
    theme::set_font(&look.font);
    theme::set_text_weight(look.font_weight);
    theme::set_text_size(look.text_size);
    theme::set_scale(look.ui_scale);
    theme::set_sidebar_base(look.sidebar_width);
    theme::set_density(look.density);
    // A video stands in for the picture, and the picture stays under it for the file that
    // can't play (`video_backdrop.rs`).
    theme::set_backdrop_video(look.background_video.is_some());
    theme::set_backdrop(look.background_image.clone().map(|path| {
        (
            path,
            f32::from(look.background_opacity.clamp(5, 100)) / 100.,
        )
    }));
    // Where the picture shows: the file list, the pages, or both. A picture the library does not
    // hold (one set before the library existed) shows under both.
    theme::set_backdrop_scope(match look.background_scope() {
        crate::settings::BackdropScope::Both => theme::BackdropScope::Both,
        crate::settings::BackdropScope::Files => theme::BackdropScope::Files,
        crate::settings::BackdropScope::Pages => theme::BackdropScope::Pages,
    });
    // The window's glass: one setting, the explorer's window and the dock's bar, so the two are
    // never two different materials. The app's own paper until one is chosen.
    theme::set_glass(match look.dock_glass {
        crate::settings::DockGlass::Clear => theme::Glass::Clear,
        crate::settings::DockGlass::Light => theme::Glass::White,
        crate::settings::DockGlass::Dark => theme::Glass::Dark,
        // The app's paper, and the dock's own bar made of it: no glass either way.
        crate::settings::DockGlass::Theme | crate::settings::DockGlass::None => theme::Glass::Paper,
    });
    // Material follows the setting; machines without Mica always get solid (Acrylic included).
    //
    // And only under a glass of the user's. Mica is not a colour of the app's: it is the desktop's
    // own wallpaper, drawn by Windows behind the window, and with it on the app was showing the
    // picture the user had on their desktop — the frame of every window had it, chosen or not
    // (`Material::Mica` is the default). The app's paper stands on itself until a glass is picked;
    // then the material is what the glass has to show, and the setting says which.
    theme::set_mica(look.material != crate::settings::Material::Solid && theme::glass_on());
    theme::set_acrylic(look.material == crate::settings::Material::Acrylic);
    window.set_background_appearance(if theme::mica() {
        match look.material {
            crate::settings::Material::MicaAlt => gpui::WindowBackgroundAppearance::MicaAltBackdrop,
            crate::settings::Material::Acrylic => gpui::WindowBackgroundAppearance::AcrylicBackdrop,
            crate::settings::Material::Mica | crate::settings::Material::Solid => {
                gpui::WindowBackgroundAppearance::MicaBackdrop
            }
        }
    } else {
        gpui::WindowBackgroundAppearance::Opaque
    });
    if theme::mica()
        && let Some(hwnd) = Explorer::owner_from(window)
    {
        crate::platform::sys::set_dark_frame(hwnd, dark);
    }
}

const fn is_dark(appearance: WindowAppearance) -> bool {
    matches!(
        appearance,
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}

impl Workspace {
    /// Applies the configured mode and accent, and repaints everything if it differs from what this
    /// window last drew. The look is app-wide, so another window may have applied it first.
    pub(super) fn sync_look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        apply_theme(window, cx);
        let look = theme::look();
        if look != self.look_seen {
            self.look_seen = look;
            crate::window_place::follow_scale(window, cx);
            window.refresh();
        }
    }
}
