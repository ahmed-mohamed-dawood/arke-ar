// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The themes Atheer ships: the site's own catalogue (`themes/atheer-themes.json`), built into the
//! binary, so the thirty are on the Themes page with no network, nothing to download and nothing
//! that can go missing. Each is read as a theme file is read (`atheer_core::theme_file`), so what
//! the page shows is what the site would have shown.
//!
//! The page and the setting both name a theme by its id: [`all`] is the list, [`find`] is the one
//! the settings keep.

use std::sync::LazyLock;

use atheer_core::theme_file::{self, Theme};

/// The catalogue, read once.
static CATALOGUE: LazyLock<Vec<Theme>> = LazyLock::new(|| {
    match theme_file::read_catalog(include_str!("../../../themes/atheer-themes.json")) {
        Ok(read) => read.into_iter().map(|read| read.theme).collect(),
        Err(err) => {
            log::error!("themes: the shipped catalogue could not be read: {err:?}");
            Vec::new()
        }
    }
});

/// Every theme Atheer ships, in the catalogue's own order.
pub(crate) fn all() -> &'static [Theme] {
    &CATALOGUE
}

/// The theme with this id, when the catalogue holds it.
pub(crate) fn find(id: &str) -> Option<&'static Theme> {
    CATALOGUE
        .iter()
        .find(|theme| theme.id.as_deref() == Some(id))
}

/// The theme's name in the language the window is drawn in: the Arabic one where the page is
/// Arabic and the theme has it, and the site's own name otherwise.
pub(crate) fn name_of(theme: &Theme) -> String {
    let arabic = atheer_ui::direction::is_rtl();
    match (arabic, theme.name_ar.as_deref()) {
        (true, Some(arabic_name)) if !arabic_name.trim().is_empty() => arabic_name.to_owned(),
        _ => theme.name.clone().unwrap_or_default(),
    }
}
