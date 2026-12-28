// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! What's new: which release notes to show, and when.
//!
//! The notes come from the changelogs built into the exe (`CHANGELOG.md`, `.zh-TW.md`,
//! `.zh-CN.md`), in the UI language, so the page works offline and matches this build exactly. An
//! RC or nightly build also carries its pending changesets (`build.rs`), since its changes aren't in
//! the changelogs yet.
//!
//! The first time a stable or RC build runs after an update, Atheer says so once
//! (`Settings::whats_new_seen` remembers the version): an update that brings highlights (the new
//! version's, or those of a feature release it went past) opens the page, one without (a fix
//! release) only shows a notice that opens it, and so does a version whose
//! page was already read before restarting into it (`Settings::whats_new_previewed`). Not on a
//! first install, not for nightly builds (they come daily) or dev builds, and not when Settings ›
//! About turns it off. The page is in `workspace/whats_new_page.rs`.
//!
//! A version's highlights are cards at the top of the page, each with a picture: a WebP for
//! the light theme and one for the dark, built into the exe for the last version that has
//! highlights (`build.rs`, [`media`]).

use std::borrow::Cow;
use std::collections::BTreeMap;

use atheer_notes as notes;

pub(crate) use notes::{Block, ByArea, Group, Highlight, Kind, Release};

use crate::build_info::{self, Channel};

/// Atheer's own release notes by language, in the changelog form the notes crate reads
/// (`## version (date)`, `### heading`, `- item`). They are written in Arabic first, and the
/// English ones say the same thing.
const CHANGELOGS: [(&str, &str); 2] = [
    ("en", include_str!("../assets/notes/atheer.md")),
    ("ar", include_str!("../assets/notes/atheer.ar.md")),
];

/// Basit's own notes by language: the command engine that is still being built on the side, and
/// isn't in this build. Written in Arabic first, like the changelogs, and the English says the
/// same.
const BASIT: [(&str, &str); 2] = [
    ("en", include_str!("../assets/notes/basit.md")),
    ("ar", include_str!("../assets/notes/basit.ar.md")),
];

/// Changesets of an RC or nightly build, separated by U+001E lines; empty otherwise.
const PENDING: &str = include_str!(concat!(env!("OUT_DIR"), "/pending_changesets.txt"));

/// A highlight's picture built into the exe: `(name, light WebP, dark WebP)`.
type BuiltMedia = (&'static str, Option<&'static [u8]>, Option<&'static [u8]>);

// `MEDIA`, the highlights' pictures built into the exe, and `TOUR`, the welcome page's.
include!(concat!(env!("OUT_DIR"), "/pictures.rs"));

/// A highlight's picture, a WebP for each theme.
#[derive(Clone)]
pub(crate) struct Media {
    light: Cow<'static, [u8]>,
    dark: Cow<'static, [u8]>,
}

impl Media {
    /// The dark theme's picture, or the light theme's.
    pub(crate) fn of(&self, dark: bool) -> Cow<'static, [u8]> {
        if dark {
            self.dark.clone()
        } else {
            self.light.clone()
        }
    }
}

/// The picture named `name`, if this build has it.
pub(crate) fn media(name: &str) -> Option<Media> {
    #[cfg(test)]
    {
        let set = TEST_MEDIA
            .lock()
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, m)| m.clone());
        if set.is_some() {
            return set;
        }
    }
    built_in(MEDIA, name)
}

/// The welcome page's clip named `name`, one of those in `assets/tour`.
pub(crate) fn tour_clip(name: &str) -> Option<Media> {
    built_in(TOUR, name)
}

fn built_in(table: &[BuiltMedia], name: &str) -> Option<Media> {
    let (_, light, dark) = table.iter().find(|(n, ..)| *n == name)?;
    // `cargo xtask version` refuses a highlight's picture without both.
    Some(Media {
        light: Cow::Borrowed((*light)?),
        dark: Cow::Borrowed((*dark)?),
    })
}

#[cfg(test)]
static TEST_MEDIA: parking_lot::Mutex<Vec<(String, Media)>> = parking_lot::Mutex::new(Vec::new());

/// Tests: a picture named `name` (a build has only those of its own version).
#[cfg(test)]
pub(crate) fn set_media_for_test(name: &str, light: Vec<u8>, dark: Vec<u8>) {
    TEST_MEDIA.lock().push((
        name.to_owned(),
        Media {
            light: Cow::Owned(light),
            dark: Cow::Owned(dark),
        },
    ));
}

/// Tests: the changelog every language reads, in place of the ones built in.
#[cfg(test)]
static TEST_CHANGELOG_BUILT_IN: parking_lot::Mutex<Option<String>> = parking_lot::Mutex::new(None);

/// Tests: makes `md` the changelog in every language, as if built in (`None`: the real ones).
#[cfg(test)]
pub(crate) fn set_changelog_for_test(md: Option<&str>) {
    *TEST_CHANGELOG_BUILT_IN.lock() = md.map(str::to_owned);
}

/// Language of the notes for the current UI language: ours are written in Arabic and in English,
/// and every other language reads the English ones.
pub(crate) fn notes_lang() -> &'static str {
    match rust_i18n::locale().as_ref() {
        "ar" => "ar",
        _ => "en",
    }
}

/// Released versions in `lang`, newest first.
pub(crate) fn releases(lang: &str) -> Vec<Release> {
    #[cfg(test)]
    {
        let set = TEST_CHANGELOG_BUILT_IN.lock().clone();
        if let Some(md) = set {
            return notes::parse_changelog(&md);
        }
    }
    let md = CHANGELOGS
        .iter()
        .find(|(l, _)| *l == lang)
        .map_or(CHANGELOGS[0].1, |(_, md)| md);
    notes::parse_changelog(md)
}

/// Basit's notes in `lang`, read like a version's: the paragraph that says where it stands, then a
/// line per part.
pub(crate) fn basit(lang: &str) -> Vec<Block> {
    let md = BASIT
        .iter()
        .find(|(l, _)| *l == lang)
        .map_or(BASIT[0].1, |(_, md)| md);
    notes::parse_blocks(md)
}

/// This build's own changes when it is an RC or nightly (`None` for stable and dev builds).
pub(crate) fn this_build(lang: &str) -> Option<Release> {
    pending_release(PENDING, build_info::VERSION, lang)
}

fn pending_release(pending: &str, version: &str, lang: &str) -> Option<Release> {
    let changes: Vec<notes::ChangeText> = pending
        .split("\n\u{1e}\n")
        .filter_map(notes::ChangeText::parse)
        .collect();
    if changes.is_empty() {
        return None;
    }
    let refs: Vec<&notes::ChangeText> = changes.iter().collect();
    Some(Release {
        version: version.to_string(),
        date: None,
        blocks: notes::parse_blocks(&notes::section(&refs, lang)),
    })
}

/// The notes for an update that isn't installed yet: ours, for that version, in `lang` — or the
/// newest we have, when that version isn't written up yet.
///
/// Nothing is fetched: an update shows the notes built into this copy, in the reader's language,
/// exactly as What's new does once it is installed.
pub(crate) fn available(version: &str, lang: &str) -> Release {
    let mut all = releases(lang);
    if let Some(at) = all.iter().position(|r| r.version == version) {
        return all.remove(at);
    }
    all.into_iter().next().unwrap_or_else(|| Release {
        version: version.to_owned(),
        date: None,
        blocks: Vec::new(),
    })
}

/// Text of a block without Markdown markup.
pub(crate) fn plain(text: &str) -> String {
    notes::plain(text)
}

/// Orders versions: by number, and a prerelease before its stable release.
fn key(version: &str) -> Option<((u64, u64, u64), bool)> {
    notes::triple(version)
}

/// Released versions after `seen` up to `current`, newest first. Without `seen` (the version
/// before this one didn't record it), only `current` itself.
pub(crate) fn since(all: &[Release], seen: Option<&str>, current: &str) -> Vec<Release> {
    let Some((now, _)) = key(current) else {
        return Vec::new();
    };
    let after = seen.and_then(key);
    all.iter()
        .filter(|r| {
            let Some((v, _)) = key(&r.version) else {
                return false;
            };
            let newer = match after {
                // A prerelease of a version comes before that version's release.
                Some((seen, seen_stable)) => v > seen || (v == seen && !seen_stable),
                None => v == now,
            };
            newer && v <= now
        })
        .cloned()
        .collect()
}

/// What to do about What's new when Atheer starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Startup {
    /// Nothing changed (or a dev build): leave the setting alone.
    Nothing,
    /// Remember this version without showing anything.
    Record,
    /// Show what changed since the version Atheer remembers (if any), then remember this one.
    Show,
    /// As [`Self::Show`], but only a notice that opens the page: see [`show_as`].
    Notice,
}

/// How to show an update [`on_startup`] says to show: the page itself when it brings
/// highlights ([`highlights_since`]), unless its page was `previewed` (read from the update's
/// notice before restarting into it); otherwise a notice that opens it.
pub(crate) const fn show_as(highlights: bool, previewed: bool) -> Startup {
    if highlights && !previewed {
        Startup::Show
    } else {
        Startup::Notice
    }
}

/// Whether a version since `seen` up to `current` (this build's own changes included) has
/// highlights: the page that update opens shows them, even when the newest version, a fix
/// release, has none (0.11 to 0.12.1, past 0.12.0). Reads the changelog: only after an update.
pub(crate) fn highlights_since(seen: Option<&str>, current: &str) -> bool {
    featured_since(seen, current, "en").is_some()
}

/// The newest version since `seen` up to `current` that has highlights, its notes in `lang`.
pub(crate) fn featured_since(seen: Option<&str>, current: &str, lang: &str) -> Option<Release> {
    this_build(lang)
        .into_iter()
        .chain(since(&releases(lang), seen, current))
        .find(highlighted)
}

/// "0.15" for any version of it: a feature release's name.
pub(crate) fn short_version(version: &str) -> String {
    key(version).map_or_else(
        || version.to_owned(),
        |((major, minor, _), _)| format!("{major}.{minor}"),
    )
}

/// Where in `releases` (newest first) the newest one with highlights is.
pub(crate) fn first_highlighted<'a>(
    releases: impl IntoIterator<Item = &'a Release>,
) -> Option<usize> {
    releases.into_iter().position(highlighted)
}

/// Whether `release`'s notes have a highlights' section.
pub(crate) fn highlighted(release: &Release) -> bool {
    release
        .blocks
        .iter()
        .any(|b| matches!(b, Block::Heading(h) if notes::is_highlights_heading(h)))
}

/// A version's notes for the page: its highlights and the blocks the list shows (without the
/// highlights' section; under the cards, without what they already say either).
pub(crate) fn split(blocks: &[Block]) -> (Vec<Highlight>, Vec<Block>) {
    notes::split_highlights(blocks)
}

/// `rest` without what `highlights` already say (see [`split`]).
pub(crate) fn others(rest: &[Block], highlights: &[Highlight]) -> Vec<Block> {
    notes::without_highlighted(rest, highlights)
}

/// `blocks` by area; `None` for a version up to 0.14 (see [`notes::by_area`]).
pub(crate) fn by_area(blocks: &[Block]) -> Option<ByArea> {
    notes::by_area(blocks)
}

/// An item as the page says it: its mark ("New", none in versions up to 0.14) and its text,
/// without the issue numbers, which the changelog keeps for the release's comments on them.
pub(crate) fn line(item: &str) -> (Option<(Kind, &'static str)>, String) {
    let line = notes::parse_line(item);
    (line.mark, notes::plain(&line.text))
}

/// A highlight's text as its card says it: without the issue numbers at its end.
pub(crate) fn card_text(text: &str) -> String {
    line(text).1
}

/// An area's lines under what they are, "New" then "Fixed", each a heading; lines without a mark
/// follow without one.
pub(crate) fn by_kind(blocks: &[Block]) -> Vec<Block> {
    let mut kinds: BTreeMap<Kind, Vec<Block>> = BTreeMap::new();
    let mut plain = Vec::new();
    for block in blocks {
        let mark = match block {
            Block::Item(item) => notes::parse_line(item).mark,
            Block::Heading(_) | Block::Text(_) => None,
        };
        match mark {
            Some((kind, label)) => kinds
                .entry(kind)
                .or_insert_with(|| vec![Block::Heading(label.to_owned())])
                .push(block.clone()),
            None => plain.push(block.clone()),
        }
    }
    kinds.into_values().flatten().chain(plain).collect()
}

/// How many items of each kind `blocks` have, for the header of their fold: by their marks ("New
/// 6 · Fixed 24"), and those without one by the heading they are under ("Features 6 · Fixes 24").
/// An item with neither isn't counted.
pub(crate) fn counts<'a>(blocks: impl IntoIterator<Item = &'a Block>) -> Vec<(String, usize)> {
    let mut marked: BTreeMap<Kind, (&'static str, usize)> = BTreeMap::new();
    let mut out: Vec<(String, usize)> = Vec::new();
    for block in blocks {
        match block {
            Block::Heading(h) => out.push((notes::plain(h), 0)),
            Block::Item(item) => {
                if let Some((kind, label)) = notes::parse_line(item).mark {
                    marked.entry(kind).or_insert((label, 0)).1 += 1;
                } else if let Some((_, n)) = out.last_mut() {
                    *n += 1;
                }
            }
            Block::Text(_) => {}
        }
    }
    out.retain(|(_, n)| *n > 0);
    marked
        .into_values()
        .map(|(label, n)| (label.to_owned(), n))
        .chain(out)
        .collect()
}

/// Decides [`Startup`] for this run.
pub(crate) fn on_startup(
    seen: Option<&str>,
    first_run: bool,
    current: &str,
    channel: Option<Channel>,
    auto: bool,
) -> Startup {
    let Some(channel) = channel else {
        return Startup::Nothing;
    };
    if seen == Some(current) {
        return Startup::Nothing;
    }
    let downgrade = seen
        .and_then(key)
        .zip(key(current))
        .is_some_and(|(seen, now)| now < seen);
    if first_run || downgrade || channel == Channel::Nightly || !auto {
        Startup::Record
    } else {
        Startup::Show
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A version bumped without an entry in the notes shipped once: the page read "Atheer is now
    /// 0.16.7" over the 0.16.2 notes. The build fails now instead, in both languages.
    #[test]
    fn the_notes_are_written_for_this_version() {
        for (language, text) in CHANGELOGS {
            let releases = notes::parse_changelog(text);
            assert_eq!(
                releases.first().map(|r| r.version.as_str()),
                Some(env!("CARGO_PKG_VERSION")),
                "the {language} notes stop before this version: add its entry at the top"
            );
        }
    }

    fn rel(version: &str) -> Release {
        Release {
            version: version.into(),
            date: None,
            blocks: Vec::new(),
        }
    }

    fn versions(r: &[Release]) -> Vec<&str> {
        r.iter().map(|r| r.version.as_str()).collect()
    }

    #[test]
    fn shows_the_versions_since_the_one_last_run() {
        let all = [
            rel("0.4.0"),
            rel("0.3.0"),
            rel("0.2.0"),
            rel("0.1.1"),
            rel("0.1.0"),
        ];
        assert_eq!(
            versions(&since(&all, Some("0.1.1"), "0.3.0")),
            ["0.3.0", "0.2.0"]
        );
        assert_eq!(
            versions(&since(&all, Some("0.3.0"), "0.3.0")),
            Vec::<&str>::new()
        );
        // Unknown last version (it was before this was recorded): only this one.
        assert_eq!(versions(&since(&all, None, "0.3.0")), ["0.3.0"]);
        // From an RC to its release: the release is new.
        assert_eq!(
            versions(&since(&all, Some("0.4.0-rc.2"), "0.4.0")),
            ["0.4.0"]
        );
        // An RC of the next version: nothing released yet (its own notes come from the build).
        assert_eq!(
            versions(&since(&all, Some("0.3.0"), "0.5.0-rc.1")),
            ["0.4.0"]
        );
    }

    #[test]
    fn opens_once_after_an_update_and_never_for_nightly_dev_or_a_new_install() {
        use Startup::{Nothing, Record, Show};
        let stable = Some(Channel::Stable);
        assert_eq!(
            on_startup(Some("0.2.0"), false, "0.3.0", stable, true),
            Show
        );
        assert_eq!(
            on_startup(None, false, "0.3.0", stable, true),
            Show,
            "updated from 0.3.0 or older"
        );
        assert_eq!(
            on_startup(Some("0.3.0"), false, "0.3.0", stable, true),
            Nothing
        );
        assert_eq!(
            on_startup(None, true, "0.3.0", stable, true),
            Record,
            "first install"
        );
        assert_eq!(
            on_startup(Some("0.4.0"), false, "0.3.0", stable, true),
            Record,
            "downgrade"
        );
        assert_eq!(
            on_startup(Some("0.2.0"), false, "0.3.0", stable, false),
            Record,
            "turned off"
        );
        assert_eq!(
            on_startup(Some("0.3.0"), false, "0.4.0-rc.1", Some(Channel::Rc), true),
            Show
        );
        assert_eq!(
            on_startup(
                Some("0.3.0"),
                false,
                "0.4.0-nightly.20261120",
                Some(Channel::Nightly),
                true
            ),
            Record
        );
        assert_eq!(
            on_startup(Some("0.2.0"), false, "0.3.0", None, true),
            Nothing,
            "dev build"
        );
    }

    #[test]
    fn an_rc_carries_its_pending_changesets_in_the_ui_language() {
        let pending = "---\ndefault: minor\narea: menu\nissues: [12]\n---\n\nA feature\n\n<!-- zh-TW -->\n新功能一\n\n<!-- zh-CN -->\n新功能一\n\u{0a}\u{1e}\n---\ndefault: patch\narea: menu\n---\n\nA fix\n";
        let r = pending_release(pending, "0.4.0-rc.1", "zh-TW").unwrap();
        assert_eq!(r.version, "0.4.0-rc.1");
        assert_eq!(
            r.blocks,
            [
                Block::Heading("右鍵選單".into()),
                Block::Item("`新增` 新功能一 <!-- issues: 12 -->".into()),
                // Not translated: English rather than nothing.
                Block::Item("`修正` A fix".into()),
            ]
        );
        let areas = by_area(&r.blocks).unwrap().areas;
        assert_eq!(areas[0].heading, "右鍵選單");
        assert_eq!(
            counts(&areas[0].blocks),
            [("新增".to_owned(), 1), ("修正".to_owned(), 1)]
        );
        assert_eq!(pending_release("", "0.4.0", "en"), None);
    }

    #[test]
    fn only_a_version_with_highlights_opens_the_page() {
        assert_eq!(show_as(true, false), Startup::Show);
        assert_eq!(show_as(false, false), Startup::Notice, "a fix release");
        assert_eq!(
            show_as(true, true),
            Startup::Notice,
            "already read before restarting"
        );
        assert_eq!(show_as(false, true), Startup::Notice);
    }

    #[test]
    fn a_versions_highlights_come_apart_from_its_list() {
        let md = "# Changelog\n\n## 0.12.0 (2026-12-10)\n\n### Highlights\n\n- **Cards**: Cards on the page <!-- media: cards -->\n\n### Features\n\n- Cards on the page\n- Another\n\n### Fixes\n\n- A\n- B\n\n## 0.11.2 (2026-12-04)\n\n### Fixes\n\n- C\n";
        let all = notes::parse_changelog(md);
        assert!(highlighted(&all[0]) && !highlighted(&all[1]));
        assert_eq!(first_highlighted(&all), Some(0));
        assert_eq!(first_highlighted(&all[1..]), None);
        // A fix release after the feature release it was updated past: that one's cards.
        assert_eq!(first_highlighted([&all[1], &all[0]]), Some(1));
        let (highlights, rest) = split(&all[0].blocks);
        assert_eq!(
            highlights,
            [Highlight {
                title: "Cards".into(),
                text: "Cards on the page".into(),
                media: Some("cards".into()),
                steps: vec![],
            }]
        );
        let pair = |h: &str, n: usize| (h.to_owned(), n);
        assert_eq!(counts(&rest), [pair("Features", 2), pair("Fixes", 2)]);
        assert_eq!(
            counts(&others(&rest, &highlights)),
            [pair("Features", 1), pair("Fixes", 2)],
            "the other features and fixes"
        );
        // An older version: its list as before.
        let (none, list) = split(&all[1].blocks);
        assert!(none.is_empty());
        assert_eq!(list, all[1].blocks);
    }

    #[test]
    fn an_rc_carries_its_highlights() {
        let pending = "---\ndefault: minor\nhighlight: 1\nmedia: cards\n---\n\n# Cards\nCards on the page\n\u{0a}\u{1e}\n---\ndefault: patch\n---\n\nA fix\n";
        let r = pending_release(pending, "0.12.0-rc.1", "en").unwrap();
        assert!(highlighted(&r));
        let (highlights, _) = split(&r.blocks);
        assert_eq!(highlights[0].title, "Cards");
        assert_eq!(highlights[0].media.as_deref(), Some("cards"));
    }

    #[test]
    fn pictures_are_found_by_name() {
        assert!(media("no-such-picture").is_none());
        set_media_for_test("cards", vec![1], vec![2, 3]);
        let found = media("cards").unwrap();
        assert_eq!(*found.of(false), [1]);
        assert_eq!(*found.of(true), [2, 3]);
    }

    #[test]
    fn a_card_leaves_out_the_issue_numbers() {
        assert_eq!(card_text("Pick one (#388)"), "Pick one");
        assert_eq!(card_text("Pick one. (#1, #2) (#3)"), "Pick one.");
        assert_eq!(card_text("As in #5 (or so)"), "As in #5 (or so)");
        assert_eq!(card_text("(#1)"), "");
    }

    #[test]
    fn a_line_is_its_mark_and_its_text() {
        assert_eq!(
            line("`Fixed` Sort by `size` works <!-- issues: 1, 2 -->"),
            (
                Some((Kind::Fixed, "Fixed")),
                "Sort by size works".to_owned()
            )
        );
        assert_eq!(line("A fix (#1)"), (None, "A fix".to_owned()));
    }

    #[test]
    fn an_available_update_shows_our_notes_for_that_version() {
        // Our newest notes, for the version the update installs; a version we haven't written up
        // yet falls back to the newest we have rather than to anything from GitHub.
        let newest = releases("en").first().expect("our notes").version.clone();
        let r = available(&newest, "en");
        assert_eq!(r.version, newest);
        assert!(!r.blocks.is_empty(), "with its lines");
        let ahead = available("99.0.0", "en");
        assert_eq!(ahead.version, newest, "the newest we have");
        let ar = available(&newest, "ar");
        assert_eq!(ar.version, newest);
        assert_ne!(ar.blocks, r.blocks, "in Arabic, not in English");
    }

    #[test]
    fn our_notes_are_written_in_both_languages() {
        let en = releases("en");
        let ar = releases("ar");
        assert!(!en.is_empty(), "there are notes");
        assert_eq!(
            en.iter().map(|r| &r.version).collect::<Vec<_>>(),
            ar.iter().map(|r| &r.version).collect::<Vec<_>>(),
            "the same versions in both languages"
        );
        assert_eq!(
            en[0].blocks.len(),
            ar[0].blocks.len(),
            "and the same lines in each"
        );
    }
}
