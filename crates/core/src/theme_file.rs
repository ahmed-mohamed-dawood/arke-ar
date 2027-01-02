// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! A theme file from the themes site (`.atheer`): what it says, read the way the site's own
//! checker reads it (`schema.json`, draft-07, `atheer.theme/1`).
//!
//! A file is a design, not a program. Reading one is tolerant where the site is tolerant and
//! strict where it is strict:
//!
//! - a field the file leaves out takes the site's documented default, which is Atheer's own look, so
//!   the themes written before the dock had settings still read exactly as they look;
//! - a field Atheer doesn't know is ignored rather than refused (a theme written for a newer Atheer
//!   still imports);
//! - a number outside its range is brought into it, as the site's checker does;
//! - a file that is not JSON, is not a theme, has no name, mode or colours, names an id the site's
//!   pattern refuses, or puts a word outside a list where a list is expected, is refused with the
//!   reason — the words the user sees are the app's (`settings.theme_*`).
//!
//! The site also warns without refusing: an unknown row id, `parts` without `split: "three"`, and
//! a `mode` that disagrees with the brightness of `colors.bg` (the site reads the brightness, not
//! the word, and 19 of its files say `dark` over a silver palette). [`Read::warnings`] carries
//! those, so the app can say them without turning the file away.

use serde::Deserialize;

/// What a theme file says it is, at the top: the site's own string for a theme.
pub const SCHEMA: &str = "atheer.theme/1";

/// The ids a dock row may be made of, in the site's spelling.
pub const SLOTS: [&str; 9] = [
    "apps", "search", "start", "clock", "network", "volume", "language", "battery", "cpu",
];

/// Why a file was refused. The words the user sees are the app's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadError {
    /// Not JSON, or a field of the wrong kind: serde's own reason, which names the field.
    Malformed(String),
    /// JSON, but not a theme: `schema` says something else.
    NotATheme(String),
    /// `id` is missing or does not match the site's pattern.
    BadId(String),
    /// A field the site requires is missing.
    Missing(&'static str),
    /// A word outside the list the field allows.
    BadValue {
        /// The field the word was in.
        field: &'static str,
        /// The word itself, as the site wrote it.
        value: String,
    },
}

/// Something the site warns about but still accepts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Warning {
    /// A row id Atheer doesn't know: dropped from the row.
    UnknownSlot(String),
    /// `parts` says where the three parts go, but the dock is one piece.
    PartsWithoutSplit,
    /// `mode` disagrees with how light `colors.bg` is; the colour is what the site reads.
    ModeMismatch {
        /// The mode the site declared.
        mode: String,
        /// Whether `colors.bg` reads as a light colour.
        light: bool,
    },
}

/// A theme file, read: its fields with the site's defaults, and what it warned about.
#[derive(Clone, Debug, PartialEq)]
pub struct Read {
    /// What the file says, defaults applied and numbers brought into range.
    pub theme: Theme,
    /// What the site would warn about, in the order they were found.
    pub warnings: Vec<Warning>,
}

/// A theme: the site's fields, with its defaults where the file says nothing.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Theme {
    /// `atheer.theme/1`.
    pub schema: Option<String>,
    /// The site's id: `^[a-z0-9][a-z0-9-]{2,63}$`.
    pub id: Option<String>,
    /// The name the user reads.
    pub name: Option<String>,
    /// The name in Arabic, when the site has one.
    pub name_ar: Option<String>,
    /// `x.y.z`.
    pub version: Option<String>,
    /// Who made it.
    pub author: Option<String>,
    /// Its licence.
    pub license: Option<String>,
    /// `dark` or `light` — a word the site checks against `colors.bg`, not the truth itself.
    pub mode: Option<String>,
    /// What it dresses: `explorer` and/or `dock`.
    pub targets: Vec<String>,
    /// Up to twelve words.
    pub tags: Vec<String>,
    /// The twelve colours; four of them are required.
    pub colors: Colors,
    /// What surfaces are made of.
    pub material: Material,
    /// The corners and the density.
    pub shape: Shape,
    /// The explorer's own numbers.
    pub explorer: Explorer,
    /// The dock's own numbers, and the row.
    pub dock: Dock,
    /// How fast things move.
    pub motion: Motion,
    /// `created_at`, kept as the site wrote it.
    pub created_at: Option<String>,
}

/// The twelve colours of a theme; four are required (`bg`, `surface`, `text`, `accent`).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Colors {
    /// The stage and the surface behind the window.
    pub bg: Option<String>,
    /// The explorer's window, its path bar, and the floating dock.
    pub surface: Option<String>,
    /// The sidebar and the alternating rows.
    pub surface_alt: Option<String>,
    /// The title bar, the status bar, and the attached dock.
    pub chrome: Option<String>,
    /// The explorer's and the dock's text.
    pub text: Option<String>,
    /// Sizes, dates and hints.
    pub text_muted: Option<String>,
    /// The selected row and the first tile.
    pub accent: Option<String>,
    /// Text over `accent`.
    pub accent_text: Option<String>,
    /// Borders and dividers.
    pub border: Option<String>,
    /// Success.
    pub success: Option<String>,
    /// A warning.
    pub warning: Option<String>,
    /// Danger.
    pub danger: Option<String>,
}

/// What surfaces are made of.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default)]
pub struct Material {
    /// `none`, `solid`, `glass`, `acrylic`, `mica`, `luna`, `aero`, `metal`, `paper`, `wood`,
    /// `carbon`.
    pub r#type: String,
    /// 0 to 60.
    pub blur: f32,
    /// 0 to 1.
    pub opacity: f32,
    /// A texture the site names; Atheer may ignore it.
    pub texture: Option<String>,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            r#type: "solid".to_owned(),
            blur: 0.0,
            opacity: 1.0,
            texture: None,
        }
    }
}

/// The corners and the density.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default)]
pub struct Shape {
    /// 0 to 40, ten by default.
    pub window_radius: f32,
    /// 0 to 40, six by default.
    pub item_radius: f32,
    /// 0 to 6, when the theme says.
    pub border_width: Option<f32>,
    /// `compact`, `normal` or `roomy`.
    pub density: String,
}

impl Default for Shape {
    fn default() -> Self {
        Self {
            window_radius: 10.0,
            item_radius: 6.0,
            border_width: None,
            density: "normal".to_owned(),
        }
    }
}

/// The explorer's own numbers.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default)]
pub struct Explorer {
    /// `list`, `grid` or `columns`.
    pub layout: String,
    /// 120 to 360.
    pub sidebar_width: f32,
    /// 24 to 72.
    pub row_height: f32,
    /// Whether the status bar shows.
    pub show_statusbar: bool,
}

impl Default for Explorer {
    fn default() -> Self {
        Self {
            layout: "list".to_owned(),
            sidebar_width: 196.0,
            row_height: 34.0,
            show_statusbar: true,
        }
    }
}

/// The dock's own numbers, and the row it holds.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default)]
pub struct Dock {
    /// One of the site's nineteen shapes (`floating`, `attached`, `island`, …).
    pub shape: String,
    /// 20 to 96.
    pub icon_size: f32,
    /// 0 to 40.
    pub gap: f32,
    /// Whether the icons carry their names.
    pub labels: bool,
    /// `bottom`, `top`, `left` or `right`.
    pub position: String,
    /// `one` (a single bar, as Atheer draws it) or `three`.
    pub split: String,
    /// `center`, `start` or `end`.
    pub align: String,
    /// The row's ids, in order.
    pub order: Vec<String>,
    /// Where the three parts stand; read only with `split: "three"`.
    pub parts: Option<Parts>,
    /// `theme`, `clear`, `dark`, `light` or `none`.
    pub glass: String,
    /// 0 to 100, percent.
    pub opacity: f32,
}

impl Default for Dock {
    fn default() -> Self {
        Self {
            shape: "attached".to_owned(),
            icon_size: 46.0,
            gap: 11.0,
            labels: false,
            position: "bottom".to_owned(),
            split: "one".to_owned(),
            align: "center".to_owned(),
            order: vec!["apps".to_owned()],
            parts: None,
            glass: "theme".to_owned(),
            opacity: 100.0,
        }
    }
}

/// The three parts of a split dock: the ids in each, left to right.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Parts {
    /// The left part.
    pub start: Vec<String>,
    /// The middle part.
    pub center: Vec<String>,
    /// The right part.
    pub end: Vec<String>,
}

/// How fast things move.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default)]
pub struct Motion {
    /// `slow`, `normal` or `fast`.
    pub speed: String,
    /// Whether to move as little as the system asks.
    pub reduce: bool,
}

impl Default for Motion {
    fn default() -> Self {
        Self {
            speed: "normal".to_owned(),
            reduce: false,
        }
    }
}

/// Reads a theme file's text. Pure.
pub fn read(text: &str) -> Result<Read, ReadError> {
    let theme: Theme =
        serde_json::from_str(text).map_err(|err| ReadError::Malformed(err.to_string()))?;
    normalize(theme)
}

/// The catalogue the site publishes as one file (`themes/atheer-themes.json`): every theme in it,
/// read as a theme file is read, so the page shows what the site would have shown. A theme the
/// reader refuses is left out and the rest still load — one bad entry in a shipped file must not
/// empty the page. Pure.
pub fn read_catalog(text: &str) -> Result<Vec<Read>, ReadError> {
    #[derive(Deserialize)]
    struct Catalogue {
        #[serde(default)]
        themes: Vec<Theme>,
    }
    let catalogue: Catalogue =
        serde_json::from_str(text).map_err(|err| ReadError::Malformed(err.to_string()))?;
    Ok(catalogue
        .themes
        .into_iter()
        .filter_map(|theme| normalize(theme).ok())
        .collect())
}

/// A parsed theme with the site's defaults and limits applied. Pure.
fn normalize(theme: Theme) -> Result<Read, ReadError> {
    let mut warnings = Vec::new();
    let mut theme = theme;

    if let Some(schema) = &theme.schema
        && schema != SCHEMA
    {
        return Err(ReadError::NotATheme(schema.clone()));
    }
    // The site's own order: the schema it knows, an id it accepts, then what every theme needs.
    let id = theme.id.clone().unwrap_or_default();
    if !id_is_the_sites(&id) {
        return Err(ReadError::BadId(id));
    }
    for (missing, present) in [
        (
            "name",
            theme.name.as_deref().is_some_and(|n| !n.trim().is_empty()),
        ),
        ("mode", theme.mode.is_some()),
        (
            "colors",
            theme.colors.bg.is_some() || theme.colors.surface.is_some(),
        ),
    ] {
        if !present {
            return Err(ReadError::Missing(missing));
        }
    }
    for (field, colour) in [
        ("colors.bg", &theme.colors.bg),
        ("colors.surface", &theme.colors.surface),
        ("colors.text", &theme.colors.text),
        ("colors.accent", &theme.colors.accent),
    ] {
        if colour.as_deref().is_none_or(str::is_empty) {
            return Err(ReadError::Missing(field));
        }
    }
    for (field, word, allowed) in [
        ("dock.split", &theme.dock.split, &["one", "three"][..]),
        (
            "dock.align",
            &theme.dock.align,
            &["center", "start", "end"][..],
        ),
        (
            "dock.glass",
            &theme.dock.glass,
            &["theme", "clear", "dark", "light", "none"][..],
        ),
    ] {
        if !allowed.contains(&word.as_str()) {
            return Err(ReadError::BadValue {
                field,
                value: word.clone(),
            });
        }
    }

    // What the site warns about but still reads.
    let known = known_ids(&theme.dock.order);
    for id in &theme.dock.order {
        if !SLOTS.contains(&id.as_str()) {
            warnings.push(Warning::UnknownSlot(id.clone()));
        }
    }
    theme.dock.order = known;
    if theme.dock.parts.is_some() && theme.dock.split != "three" {
        warnings.push(Warning::PartsWithoutSplit);
    }
    if let (Some(mode), Some(light)) = (&theme.mode, light_from_bg(&theme.colors.bg)) {
        let says_light = mode.eq_ignore_ascii_case("light");
        if says_light != light {
            warnings.push(Warning::ModeMismatch {
                mode: mode.clone(),
                light,
            });
        }
    }

    clamp(&mut theme);
    Ok(Read { theme, warnings })
}

/// The site's id pattern: `^[a-z0-9][a-z0-9-]{2,63}$`. Pure.
pub fn id_is_the_sites(id: &str) -> bool {
    let mut chars = id.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_lowercase() || first.is_ascii_digit()) {
        return false;
    }
    let rest: Vec<char> = chars.collect();
    (2..=63).contains(&rest.len())
        && rest
            .iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '-')
}

/// Whether `#rrggbb` (or `#rgb`) says a light colour: the site reads the brightness of `bg`, not
/// the `mode` word, because files disagree with their own palette. `None` when the colour is not
/// one it can read. Pure.
pub fn light_from_bg(bg: &Option<String>) -> Option<bool> {
    let hex = bg.as_deref()?.trim().trim_start_matches('#');
    let (r, g, b) = match hex.len() {
        3 => (
            u8::from_str_radix(&hex[0..1].repeat(2), 16).ok()?,
            u8::from_str_radix(&hex[1..2].repeat(2), 16).ok()?,
            u8::from_str_radix(&hex[2..3].repeat(2), 16).ok()?,
        ),
        6 => (
            u8::from_str_radix(&hex[0..2], 16).ok()?,
            u8::from_str_radix(&hex[2..4], 16).ok()?,
            u8::from_str_radix(&hex[4..6], 16).ok()?,
        ),
        _ => return None,
    };
    // The site's own luminance: above 0.55 is a light theme.
    let luma = (0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b)) / 255.0;
    Some(luma > 0.55)
}

/// The ids of `row` that Atheer knows, in the order given: one it doesn't know is dropped rather
/// than the whole file refused. Pure.
pub fn known_ids(row: &[String]) -> Vec<String> {
    row.iter()
        .filter(|id| SLOTS.contains(&id.as_str()))
        .cloned()
        .collect()
}

/// Brings every number into the range the site gives it, rather than refusing the file. Pure.
fn clamp(theme: &mut Theme) {
    fn between(value: f32, low: f32, high: f32) -> f32 {
        if value.is_finite() {
            value.clamp(low, high)
        } else {
            low
        }
    }
    theme.material.blur = between(theme.material.blur, 0.0, 60.0);
    theme.material.opacity = between(theme.material.opacity, 0.0, 1.0);
    theme.shape.window_radius = between(theme.shape.window_radius, 0.0, 40.0);
    theme.shape.item_radius = between(theme.shape.item_radius, 0.0, 40.0);
    theme.shape.border_width = theme.shape.border_width.map(|w| between(w, 0.0, 6.0));
    theme.explorer.sidebar_width = between(theme.explorer.sidebar_width, 120.0, 360.0);
    theme.explorer.row_height = between(theme.explorer.row_height, 24.0, 72.0);
    theme.dock.icon_size = between(theme.dock.icon_size, 20.0, 96.0);
    theme.dock.gap = between(theme.dock.gap, 0.0, 40.0);
    theme.dock.opacity = between(theme.dock.opacity, 0.0, 100.0);
    if theme.tags.len() > 12 {
        theme.tags.truncate(12);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A_THEME: &str = r##"{
        "schema": "atheer.theme/1",
        "id": "glass-blue",
        "name": "Glass Blue",
        "mode": "dark",
        "colors": {"bg": "#101418", "surface": "#161c22", "text": "#e8eef4",
                   "accent": "#3b82f6", "border": "#26303a"},
        "material": {"type": "glass", "blur": 24, "opacity": 0.9},
        "shape": {"window_radius": 12},
        "dock": {"split": "three", "align": "start", "order": ["start", "apps", "clock"],
                 "parts": {"start": ["start"], "center": ["apps"], "end": ["clock"]},
                 "glass": "dark", "opacity": 80, "icon_size": 52},
        "motion": {"speed": "fast"}
    }"##;

    #[test]
    fn a_full_file_is_read_field_by_field() {
        let read = read(A_THEME).expect("a theme");
        let theme = read.theme;
        assert_eq!(theme.id.as_deref(), Some("glass-blue"));
        assert_eq!(theme.colors.accent.as_deref(), Some("#3b82f6"));
        assert_eq!(theme.material.r#type, "glass");
        assert_eq!(theme.material.blur, 24.0);
        assert_eq!(theme.shape.window_radius, 12.0);
        assert_eq!(theme.dock.split, "three");
        assert_eq!(theme.dock.order, ["start", "apps", "clock"]);
        assert_eq!(theme.dock.opacity, 80.0);
        assert_eq!(theme.motion.speed, "fast");
        assert!(read.warnings.is_empty(), "{:?}", read.warnings);
    }

    #[test]
    fn a_file_that_says_little_takes_the_sites_defaults() {
        // The 1371 themes written before the dock had settings: basics only.
        let text = r##"{"schema": "atheer.theme/1", "id": "old-one", "name": "Old",
                        "mode": "light",
                        "colors": {"bg": "#f4f4f6", "surface": "#ffffff",
                                   "text": "#111111", "accent": "#0066cc"}}"##;
        let read = read(text).expect("a theme");
        let dock = read.theme.dock;
        assert_eq!(dock.split, "one");
        assert_eq!(dock.align, "center");
        assert_eq!(dock.order, ["apps"]);
        assert_eq!(dock.glass, "theme");
        assert_eq!(dock.opacity, 100.0);
        assert_eq!(dock.icon_size, 46.0);
        assert_eq!(dock.position, "bottom");
        assert!(read.warnings.is_empty(), "{:?}", read.warnings);
    }

    #[test]
    fn what_a_newer_atheer_writes_is_ignored_not_refused() {
        let text = r##"{"schema": "atheer.theme/1", "id": "new-one", "name": "New",
                        "mode": "dark", "hologram": {"depth": 3},
                        "colors": {"bg": "#000", "surface": "#111", "text": "#fff",
                                   "accent": "#08f", "future_colour": "#123456"}}"##;
        let read = read(text).expect("a theme");
        assert_eq!(read.theme.colors.bg.as_deref(), Some("#000"));
    }

    #[test]
    fn a_file_that_is_not_a_theme_is_refused_with_its_reason() {
        assert!(matches!(read("not json"), Err(ReadError::Malformed(_))));
        assert_eq!(
            read(r#"{"schema": "atheer.animations/1"}"#),
            Err(ReadError::NotATheme("atheer.animations/1".to_owned()))
        );
        // No name, no mode, no colours: the site refuses it, and so does this.
        let bare = r#"{"schema": "atheer.theme/1", "id": "no-colours", "name": "X"}"#;
        assert_eq!(read(bare), Err(ReadError::Missing("mode")));
        let no_bg = r##"{"schema": "atheer.theme/1", "id": "no-bg", "name": "X",
                        "mode": "dark", "colors": {"surface": "#111", "text": "#fff",
                                                   "accent": "#08f"}}"##;
        assert_eq!(read(no_bg), Err(ReadError::Missing("colors.bg")));
    }

    #[test]
    fn an_id_the_site_would_refuse_is_refused() {
        assert!(id_is_the_sites("glass-blue"));
        assert!(id_is_the_sites("a12"));
        assert!(!id_is_the_sites("Glass"));
        assert!(!id_is_the_sites("-lead"));
        assert!(!id_is_the_sites("ab"));
        assert!(!id_is_the_sites("has space"));
        let text = r##"{"schema": "atheer.theme/1", "id": "BAD", "name": "X", "mode": "dark",
                        "colors": {"bg": "#000", "surface": "#111", "text": "#fff",
                                   "accent": "#08f"}}"##;
        assert_eq!(read(text), Err(ReadError::BadId("BAD".to_owned())));
    }

    #[test]
    fn a_word_outside_its_list_is_refused() {
        let text = r##"{"schema": "atheer.theme/1", "id": "ok-one", "name": "X", "mode": "dark",
                        "colors": {"bg": "#000", "surface": "#111", "text": "#fff",
                                   "accent": "#08f"},
                        "dock": {"split": "four"}}"##;
        assert_eq!(
            read(text),
            Err(ReadError::BadValue {
                field: "dock.split",
                value: "four".to_owned()
            })
        );
    }

    #[test]
    fn a_clear_glass_is_one_the_dock_draws() {
        let text = r##"{"schema": "atheer.theme/1", "id": "clear-one", "name": "X", "mode": "dark",
                        "colors": {"bg": "#000", "surface": "#111", "text": "#fff",
                                   "accent": "#08f"},
                        "dock": {"glass": "clear"}}"##;
        let read = read(text).expect("a clear glass is a word the dock knows");
        assert_eq!(read.theme.dock.glass, "clear");
    }

    #[test]
    fn a_number_outside_its_range_is_brought_into_it() {
        let text = r##"{"schema": "atheer.theme/1", "id": "big-one", "name": "X", "mode": "dark",
                        "colors": {"bg": "#000", "surface": "#111", "text": "#fff",
                                   "accent": "#08f"},
                        "dock": {"icon_size": 400, "gap": -5, "opacity": 250},
                        "explorer": {"sidebar_width": 1000}}"##;
        let theme = read(text).expect("a theme").theme;
        assert_eq!(theme.dock.icon_size, 96.0);
        assert_eq!(theme.dock.gap, 0.0);
        assert_eq!(theme.dock.opacity, 100.0);
        assert_eq!(theme.explorer.sidebar_width, 360.0);
    }

    #[test]
    fn the_site_warns_about_what_it_still_reads() {
        let text = r##"{"schema": "atheer.theme/1", "id": "warn-one", "name": "X",
                        "mode": "dark",
                        "colors": {"bg": "#f8f8f8", "surface": "#fff", "text": "#111",
                                   "accent": "#06c"},
                        "dock": {"order": ["clock", "hologram"], "parts": {"center": ["apps"]}}}"##;
        let read = read(text).expect("a theme");
        assert_eq!(
            read.theme.dock.order,
            ["clock"],
            "the unknown id is dropped"
        );
        assert!(
            read.warnings
                .contains(&Warning::UnknownSlot("hologram".to_owned()))
        );
        assert!(read.warnings.contains(&Warning::PartsWithoutSplit));
        assert!(
            read.warnings.contains(&Warning::ModeMismatch {
                mode: "dark".to_owned(),
                light: true
            }),
            "a dark word over a light palette"
        );
    }

    #[test]
    fn the_brightness_of_the_background_is_what_a_mode_is_checked_against() {
        assert_eq!(light_from_bg(&Some("#f4f4f6".to_owned())), Some(true));
        assert_eq!(light_from_bg(&Some("#101418".to_owned())), Some(false));
        assert_eq!(light_from_bg(&Some("#fff".to_owned())), Some(true));
        assert_eq!(light_from_bg(&Some("nonsense".to_owned())), None);
        assert_eq!(light_from_bg(&None), None);
    }
}
