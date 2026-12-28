// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The dock's widget catalogue, kept as data: `assets/dock/widgets.json`.
//!
//! A widget is a row in that file, not a file of its own. The row says what it is drawn as
//! ([`Style`]), where it belongs in the picker ([`Group`]), and what it shows when the user has
//! never touched it ([`WidgetDef::default_visible`]). The drawing and the values come later, from
//! `dock.rs` and the providers; adding a widget means adding a row here and a provider for its
//! value, never a new screen.
//!
//! The user's own choice is [`crate::settings::Settings::dock_widgets`]: an id and a yes or no.
//! An id it does not name takes the catalogue's default, so a widget added in a later version
//! arrives with the default its row asks for, and a user's file from before it still loads.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde::Deserialize;

/// Where a widget sits in the picker. The order here is the order the page shows.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Group {
    Time,
    Weather,
    System,
    Media,
    Apps,
    Tools,
}

impl Group {
    /// The heading over the group in the picker.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Group::Time => "الوقت والتاريخ",
            Group::Weather => "الطقس",
            Group::System => "النظام",
            Group::Media => "الوسائط",
            Group::Apps => "التطبيقات",
            Group::Tools => "أدوات",
        }
    }

    /// Every group, in the order the picker lists them.
    pub(crate) fn all() -> [Group; 6] {
        [
            Group::Time,
            Group::Weather,
            Group::System,
            Group::Media,
            Group::Apps,
            Group::Tools,
        ]
    }
}

/// How a widget is drawn. The set is small on purpose: one style draws many widgets, so a new
/// widget is a row and a value, and only a genuinely new shape costs a new style.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Style {
    /// A square: a glyph, a value, and a line under it.
    Tile,
    /// A progress ring with the value in the middle.
    Ring,
    /// A horizontal bar with the value beside it.
    Bar,
    /// A sparkline of the last minute or so.
    Graph,
    /// The time, large, with the date under it.
    Clock,
    /// A date, with the weekday over it.
    Date,
    /// A temperature and a condition.
    Weather,
    /// The track that is playing.
    Media,
    /// The transport buttons.
    Controls,
    /// The open windows.
    Apps,
    /// The tray icons.
    Tray,
    /// A button that does one thing.
    Button,
    /// A short list of lines.
    List,
    /// The search box.
    Search,
    /// The quick settings button.
    Quick,
}

/// One widget, as the catalogue file states it.
#[derive(Deserialize, Clone, Debug)]
pub(crate) struct WidgetDef {
    /// The id the settings file names. Snake case, and it never changes: a rename loses the
    /// user's choice.
    pub(crate) id: String,
    pub(crate) style: Style,
    pub(crate) group: Group,
    /// The default colour as a hue in degrees, or a negative number for the theme's own colour.
    pub(crate) hue: f32,
    /// A Segoe Fluent Icons codepoint, as the string it is written as in the file.
    pub(crate) glyph: String,
    pub(crate) title: String,
    pub(crate) hint: String,
    /// Shown on a copy that has never been touched.
    pub(crate) default_visible: bool,
    /// What the widget needs to work at all, when it needs anything: `http` for a network read.
    /// A widget whose need is missing is left out of the picker rather than shown broken.
    #[serde(default)]
    pub(crate) needs: Option<String>,
}

/// The catalogue, read once from the file that ships in the binary.
static CATALOG: LazyLock<Vec<WidgetDef>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../assets/dock/widgets.json")).unwrap_or_else(|err| {
        log::error!("dock catalogue: {err}");
        Vec::new()
    })
});

/// Every widget, in the file's order.
pub(crate) fn all() -> &'static [WidgetDef] {
    &CATALOG
}

/// The widget with this id, if the catalogue has one.
pub(crate) fn by_id(id: &str) -> Option<&'static WidgetDef> {
    CATALOG.iter().find(|def| def.id == id)
}

/// The widgets of one group, in the file's order.
pub(crate) fn group(group: Group) -> impl Iterator<Item = &'static WidgetDef> {
    CATALOG.iter().filter(move |def| def.group == group)
}

/// Whether a widget is shown: the user's choice if they made one, the catalogue's default if not.
pub(crate) fn is_visible(chosen: &BTreeMap<String, bool>, id: &str) -> bool {
    match chosen.get(id) {
        Some(on) => *on,
        None => by_id(id).map(|def| def.default_visible).unwrap_or(false),
    }
}

/// The widgets that are shown, in the order the catalogue lists them.
pub(crate) fn visible(chosen: &BTreeMap<String, bool>) -> Vec<&'static WidgetDef> {
    CATALOG
        .iter()
        .filter(|def| is_visible(chosen, &def.id))
        .collect()
}

/// How many widgets the user has turned off.
pub(crate) fn off_count(chosen: &BTreeMap<String, bool>) -> usize {
    CATALOG
        .iter()
        .filter(|def| !is_visible(chosen, &def.id))
        .count()
}

/// Back to the catalogue's defaults: the map is emptied, so every row's own default applies.
pub(crate) fn reset(chosen: &mut BTreeMap<String, bool>) {
    chosen.clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalogue_is_there_and_whole() {
        let all = all();
        assert!(
            all.len() >= 30,
            "the catalogue ships at least thirty widgets, found {}",
            all.len()
        );
        for def in all {
            assert!(!def.id.is_empty(), "a widget with no id");
            assert!(
                def.id
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'),
                "{}: an id is snake case, so it survives being written in a settings file",
                def.id
            );
            assert!(!def.title.is_empty(), "{}: no title", def.id);
            assert!(!def.hint.is_empty(), "{}: no hint", def.id);
        }
    }

    #[test]
    fn ids_are_unique() {
        let mut seen = std::collections::BTreeSet::new();
        for def in all() {
            assert!(seen.insert(def.id.as_str()), "{} is listed twice", def.id);
        }
    }

    #[test]
    fn every_group_has_something_in_it() {
        for group in Group::all() {
            assert!(
                group(group).next().is_some(),
                "{:?} is empty in the catalogue",
                group
            );
        }
    }

    #[test]
    fn an_untouched_widget_takes_the_catalogues_default() {
        let chosen = BTreeMap::new();
        for def in all() {
            assert_eq!(is_visible(&chosen, &def.id), def.default_visible, "{}", def.id);
        }
        assert_eq!(visible(&chosen).len(), all().iter().filter(|d| d.default_visible).count());
    }

    #[test]
    fn a_choice_overrides_the_default_and_reset_gives_it_back() {
        let mut chosen = BTreeMap::new();
        let def = all().first().expect("a catalogue");
        chosen.insert(def.id.clone(), !def.default_visible);
        assert_eq!(is_visible(&chosen, &def.id), !def.default_visible);
        reset(&mut chosen);
        assert!(chosen.is_empty());
        assert_eq!(is_visible(&chosen, &def.id), def.default_visible);
    }

    #[test]
    fn an_id_the_catalogue_does_not_know_is_not_shown() {
        let chosen = BTreeMap::new();
        assert!(!is_visible(&chosen, "no-such-widget"));
        assert!(!is_visible(&chosen, ""));
    }
}
