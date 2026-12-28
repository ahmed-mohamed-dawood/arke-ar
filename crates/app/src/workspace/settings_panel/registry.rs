// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Every Settings row as data: the page and group it is on, where in the group, how its value is
//! compared with the default and put back, and extra words the search finds it by. The pages are
//! drawn from this table in its order (`draw_page`), the "modified" bar and the resets read and
//! copy the values through it (`reset.rs`), and it says which rows hold the user's own data
//! (favorites, the context menu, shortcuts, search exclusions), which "Reset all" leaves alone.
//!
//! The defaults are one `Settings::default()`, made once per thread ([`with_defaults`]); comparing
//! a row is one field compare, so drawing a page costs microseconds more than before.

use std::borrow::Cow;

use gpui::{AnyElement, Context, div, prelude::*};
use rust_i18n::t;

use super::rows::{self, group_with, needs};
use super::{
    Page, SettingsPanel, about, appearance, arrangement, context_menu, dock_slots, files, general,
    own_commands, reset, search, search_page, shortcuts, smart_assist, sorting, startup, sync_jobs,
    tabs_sidebar,
};
use crate::assets::Icon;
use crate::settings::{HomePart, NewTabAction, Settings, StartLocation};
use crate::theme;

use GroupId as G;
use PageId as P;

/// A page of Settings, in the order the category list shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PageId {
    General,
    Appearance,
    Browsing,
    TabsWindows,
    SidebarHome,
    FileOps,
    Search,
    ContextMenu,
    Shortcuts,
    Integration,
    SmartAssist,
    Dock,
    About,
    Licenses,
}

impl PageId {
    /// Its place in [`PAGES`].
    pub(super) fn ix(self) -> usize {
        PAGES.iter().position(|p| p.id == self).unwrap_or_default()
    }
}

/// A category: its name (a locale key) and icon.
pub(super) struct PageDef {
    pub(super) id: PageId,
    pub(super) title: &'static str,
    pub(super) icon: Icon,
}

/// The categories, in the order the list shows them; a line goes before the last one, which is
/// about Arke rather than a setting.
pub(super) const PAGES: [PageDef; 14] = [
    PageDef {
        id: PageId::General,
        title: "settings.page_general",
        icon: Icon::Settings,
    },
    PageDef {
        id: PageId::Appearance,
        title: "settings.appearance",
        icon: Icon::Theme,
    },
    PageDef {
        id: PageId::Browsing,
        title: "settings.page_browsing",
        icon: Icon::Folder,
    },
    PageDef {
        id: PageId::TabsWindows,
        title: "settings.page_tabs_windows",
        icon: Icon::TabsTop,
    },
    PageDef {
        id: PageId::SidebarHome,
        title: "settings.page_sidebar_home",
        icon: Icon::Sidebar,
    },
    PageDef {
        id: PageId::FileOps,
        title: "settings.page_file_ops",
        icon: Icon::Copy,
    },
    PageDef {
        id: PageId::Search,
        title: "settings.search",
        icon: Icon::Search,
    },
    PageDef {
        id: PageId::ContextMenu,
        title: "settings.context_menu",
        icon: Icon::Menu,
    },
    PageDef {
        id: PageId::Shortcuts,
        title: "settings.shortcuts",
        icon: Icon::Bolt,
    },
    PageDef {
        id: PageId::Integration,
        title: "settings.page_integration",
        icon: Icon::WindowStart,
    },
    PageDef {
        id: PageId::SmartAssist,
        title: "smart.title",
        // Basit's own drawing: the engine's name is on the row, its face beside it.
        icon: Icon::Basit,
    },
    PageDef {
        id: PageId::Dock,
        title: "settings.dock",
        icon: Icon::WindowStart,
    },
    PageDef {
        id: PageId::About,
        title: "settings.about",
        icon: Icon::Info,
    },
    PageDef {
        id: PageId::Licenses,
        title: "settings.page_licenses",
        icon: Icon::Terminal,
    },
];

/// A group of rows on a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GroupId {
    GeneralNote,
    GeneralTop,
    Startup,
    Data,
    Colors,
    Motion,
    Type,
    Shown,
    Clicking,
    ViewSort,
    Details,
    Tabs,
    Windows,
    Dock,
    DockSlots,
    Sidebar,
    Copy,
    Delete,
    Engines,
    Sync,
    SearchTop,
    Index,
    Scope,
    Network,
    Ranking,
    Menu,
    OwnCommands,
    OpenWith,
    Keys,
    IntegrationNote,
    WindowsShell,
    Programs,
    SmartTop,
    SmartMode,
    SmartPrivacy,
    SmartChat,
    SmartAdvanced,
    AboutRows,
    AboutAdvanced,
    AboutFoot,
    LicensesRows,
}

/// How a group is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Look {
    /// Its rows in one box with hairlines between them, under its heading.
    Boxed,
    /// Its rows as they are, one under the other: one that draws its own boxes (the "Open with"
    /// programs, the shortcuts), a header, a note.
    Bare,
    /// Its rows as cards of their own ([`rows::card_surface`]), a [`rows::card_gap`] apart under
    /// its heading: the About page's look, the cards being taken through the app one page at a
    /// time.
    Cards,
}

/// A group: its page, its heading and note (locale keys), and what it needs to be usable.
pub(super) struct GroupDef {
    pub(super) id: GroupId,
    pub(super) page: PageId,
    pub(super) title: Option<&'static str>,
    pub(super) note: Option<&'static str>,
    pub(super) look: Look,
    /// Dimmed, and clicks don't reach it, unless this says it matters (Search's groups need
    /// "Search this PC").
    pub(super) needs: Option<fn(&Settings) -> bool>,
}

impl GroupDef {
    const fn boxed(id: GroupId, page: PageId, title: Option<&'static str>) -> Self {
        Self {
            id,
            page,
            title,
            note: None,
            look: Look::Boxed,
            needs: None,
        }
    }

    const fn bare(id: GroupId, page: PageId) -> Self {
        Self {
            id,
            page,
            title: None,
            note: None,
            look: Look::Bare,
            needs: None,
        }
    }

    /// A group of cards of their own, under a heading when it has one.
    const fn cards(id: GroupId, page: PageId, title: Option<&'static str>) -> Self {
        Self {
            id,
            page,
            title,
            note: None,
            look: Look::Cards,
            needs: None,
        }
    }

    const fn note(mut self, note: &'static str) -> Self {
        self.note = Some(note);
        self
    }

    const fn needs(mut self, needs: fn(&Settings) -> bool) -> Self {
        self.needs = Some(needs);
        self
    }
}

/// Whether "Search this PC" is on: the rest of the Search page only matters then.
fn global_search_on(s: &Settings) -> bool {
    s.global_search
}

/// The groups, page by page, in the order they are drawn.
pub(super) static GROUPS: &[GroupDef] = &[
    GroupDef::bare(GroupId::GeneralNote, PageId::General),
    GroupDef::boxed(GroupId::GeneralTop, PageId::General, None),
    GroupDef::boxed(
        GroupId::Startup,
        PageId::General,
        Some("settings.group_startup"),
    ),
    GroupDef::boxed(GroupId::Data, PageId::General, Some("settings.group_data")),
    GroupDef::boxed(
        GroupId::Colors,
        PageId::Appearance,
        Some("settings.group_colors"),
    ),
    GroupDef::boxed(
        GroupId::Motion,
        PageId::Appearance,
        Some("settings.group_motion"),
    ),
    GroupDef::boxed(
        GroupId::Type,
        PageId::Appearance,
        Some("settings.group_type"),
    ),
    GroupDef::boxed(
        GroupId::Shown,
        PageId::Browsing,
        Some("settings.group_shown"),
    ),
    GroupDef::boxed(
        GroupId::Clicking,
        PageId::Browsing,
        Some("settings.group_clicking"),
    ),
    GroupDef::boxed(
        GroupId::ViewSort,
        PageId::Browsing,
        Some("settings.group_view_sort"),
    )
    .note("settings.group_view_sort_note"),
    GroupDef::boxed(
        GroupId::Details,
        PageId::Browsing,
        Some("settings.group_details"),
    ),
    GroupDef::boxed(
        GroupId::Tabs,
        PageId::TabsWindows,
        Some("settings.group_tabs"),
    ),
    GroupDef::boxed(
        GroupId::Windows,
        PageId::TabsWindows,
        Some("settings.group_windows"),
    ),
    // The taskbar the dock stands on. Its rows are Windows only, so on a Linux desktop the group
    // has nothing to draw and is left out.
    GroupDef::boxed(GroupId::Dock, PageId::Dock, Some("settings.group_dock")),
    // The slots the dock draws, each with its own switch. No heading: the dock's own card above
    // already says where the reader is.
    GroupDef::boxed(GroupId::DockSlots, PageId::Dock, None)
        .note("settings.group_dock_note"),
    GroupDef::boxed(
        GroupId::Sidebar,
        PageId::SidebarHome,
        Some("settings.group_sidebar"),
    ),
    GroupDef::boxed(
        GroupId::Copy,
        PageId::FileOps,
        Some("settings.group_file_ops"),
    ),
    GroupDef::boxed(
        GroupId::Delete,
        PageId::FileOps,
        Some("settings.group_delete"),
    ),
    GroupDef::boxed(
        GroupId::Engines,
        PageId::FileOps,
        Some("settings.group_libraries"),
    )
    .note("settings.group_libraries_note"),
    // The folder syncs that run themselves at a time the user set (`sync_jobs.rs`): the row
    // below draws every job with its last run, and the form that adds one.
    GroupDef::boxed(GroupId::Sync, PageId::FileOps, Some("settings.group_sync"))
        .note("settings.group_sync_note"),
    GroupDef::boxed(GroupId::SearchTop, PageId::Search, None),
    GroupDef::boxed(
        GroupId::Index,
        PageId::Search,
        Some("settings.search_index"),
    )
    .needs(global_search_on),
    GroupDef::boxed(
        GroupId::Scope,
        PageId::Search,
        Some("settings.search_scope"),
    )
    .needs(global_search_on),
    GroupDef::boxed(
        GroupId::Network,
        PageId::Search,
        Some("settings.search_network"),
    )
    .note("settings.search_network_desc")
    .needs(global_search_on),
    // Not behind "Search this PC": the history is kept, and can be turned off, whether or not
    // the whole-PC search is on (#977).
    GroupDef::boxed(
        GroupId::Ranking,
        PageId::Search,
        Some("settings.search_ranking"),
    ),
    GroupDef::boxed(GroupId::Menu, PageId::ContextMenu, None),
    GroupDef::bare(GroupId::OwnCommands, PageId::ContextMenu),
    GroupDef::bare(GroupId::OpenWith, PageId::ContextMenu),
    GroupDef::bare(GroupId::Keys, PageId::Shortcuts),
    GroupDef::bare(GroupId::IntegrationNote, PageId::Integration),
    GroupDef::boxed(
        GroupId::WindowsShell,
        PageId::Integration,
        // Opening folders and the application menu: Windows' there, the desktop's on Linux.
        Some(if cfg!(windows) {
            "settings.group_windows_shell"
        } else {
            "settings.group_desktop_linux"
        }),
    ),
    GroupDef::boxed(
        GroupId::Programs,
        PageId::Integration,
        Some("settings.group_programs"),
    ),
    GroupDef::cards(GroupId::SmartTop, PageId::SmartAssist, None),
    GroupDef::boxed(
        GroupId::SmartMode,
        PageId::SmartAssist,
        Some("smart.group_mode"),
    ),
    GroupDef::boxed(
        GroupId::SmartPrivacy,
        PageId::SmartAssist,
        Some("smart.group_privacy"),
    ),
    GroupDef::boxed(
        GroupId::SmartChat,
        PageId::SmartAssist,
        Some("smart.group_chat"),
    ),
    GroupDef::boxed(
        GroupId::SmartAdvanced,
        PageId::SmartAssist,
        Some("smart.group_advanced"),
    ),
    GroupDef::cards(GroupId::AboutRows, PageId::About, None),
    // The notices: the page's own foot, drawn under every card of the page and last, so the page
    // ends on one line and not on a strip of settings under it.
    GroupDef::bare(GroupId::AboutFoot, PageId::About),
    GroupDef::cards(
        GroupId::AboutAdvanced,
        PageId::About,
        Some("settings.group_advanced"),
    ),
    GroupDef::cards(GroupId::LicensesRows, PageId::Licenses, None),
];

/// What a row draws.
pub(super) type Draw = fn(&Page<'_>, &mut Context<SettingsPanel>) -> AnyElement;

/// Whether a row is shown here and now (Windows 11's material, the Start menu row of a copy that
/// wasn't installed, the portable copy's note).
pub(super) type Shown = fn(&Page<'_>) -> bool;

/// How a row's setting is compared with its default and put back.
#[derive(Clone, Copy)]
pub(super) struct Value {
    /// Whether the first settings' value differs from the second's (the defaults).
    pub(super) differs: fn(&Settings, &Settings) -> bool,
    /// Copies the value from the second settings into the first (a reset copies the defaults
    /// in; an undo, the settings from before).
    pub(super) copy: fn(&mut Settings, &Settings),
    /// The value in words, as the row shows it ("Off", "1024 bytes"), for "Reset to default".
    pub(super) words: fn(&Settings) -> Cow<'static, str>,
}

/// What a row holds.
#[derive(Clone, Copy)]
pub(super) enum Holds {
    /// Nothing stored: a button, a status, a link.
    Nothing,
    /// A setting: marked while it differs from the default, reset by its "↺", "Reset this page"
    /// and "Reset all".
    Value(Value),
    /// The user's own lists (favorites, the context menu, the shortcuts, search exclusions):
    /// "Reset all" keeps them.
    UserData,
}

/// A row of Settings (see the module docs).
pub(super) struct Row {
    /// Stable name, unique in the table (also its "↺"'s and bar's selectors).
    pub(super) key: &'static str,
    pub(super) page: PageId,
    pub(super) group: GroupId,
    /// Its place in the group; the table is kept in this order.
    pub(super) order: u16,
    /// Drawn under the row before it, in the same card, as one more of its choices.
    pub(super) sub: bool,
    /// Its name (a locale key), for the resets' words.
    pub(super) title: &'static str,
    /// More words the search finds it by, besides its name and second line; one that is a locale
    /// key (`settings.…`) stands for its words in the UI language.
    pub(super) keywords: &'static [&'static str],
    pub(super) holds: Holds,
    /// Changes Windows itself (registry, shortcuts, what runs at sign-in): "Reset all" leaves it
    /// alone, so resetting the look doesn't hand folders back to File Explorer.
    pub(super) windows: bool,
    /// Shown only while this says so; always without it.
    pub(super) shown: Option<Shown>,
    pub(super) draw: Draw,
}

impl Row {
    const fn new(
        (page, group, order): (PageId, GroupId, u16),
        key: &'static str,
        title: &'static str,
        draw: Draw,
    ) -> Self {
        Self {
            key,
            page,
            group,
            order,
            sub: false,
            title,
            keywords: &[],
            holds: Holds::Nothing,
            windows: false,
            shown: None,
            draw,
        }
    }

    const fn windows(mut self) -> Self {
        self.windows = true;
        self
    }

    const fn sub(mut self) -> Self {
        self.sub = true;
        self
    }

    const fn holds(mut self, holds: Holds) -> Self {
        self.holds = holds;
        self
    }

    const fn words(mut self, keywords: &'static [&'static str]) -> Self {
        self.keywords = keywords;
        self
    }

    const fn when(mut self, shown: Shown) -> Self {
        self.shown = Some(shown);
        self
    }

    /// The row's value, when it holds a setting.
    pub(super) const fn value(&self) -> Option<Value> {
        match self.holds {
            Holds::Value(value) => Some(value),
            Holds::Nothing | Holds::UserData => None,
        }
    }

    /// Whether its setting in `s` differs from the default.
    pub(super) fn modified(&self, s: &Settings) -> bool {
        self.value()
            .is_some_and(|v| with_defaults(|d| (v.differs)(s, d)))
    }
}

/// A setting compared and copied as it is, `$words` saying its value.
macro_rules! plain {
    ($field:ident, $words:expr) => {
        Holds::Value(Value {
            differs: |s, d| s.$field != d.$field,
            copy: |to, from| to.$field.clone_from(&from.$field),
            words: $words,
        })
    };
}

/// An on/off setting.
macro_rules! on_off {
    ($field:ident) => {
        plain!($field, |s| on_off(s.$field))
    };
}

/// A part of Home that can be taken off it (#1551): compared with the default and put back on its
/// own, by the user's own choice (`Settings::home_own_hidden`), whatever the sidebar hides.
macro_rules! home_part {
    ($part:expr) => {
        Holds::Value(Value {
            differs: |s, d| s.home_own_hidden($part) != d.home_own_hidden($part),
            copy: |to, from| to.set_home_own_hidden($part, from.home_own_hidden($part)),
            words: |s| on_off(!s.home_own_hidden($part)),
        })
    };
}

/// "On" or "Off".
pub(super) fn on_off(on: bool) -> Cow<'static, str> {
    if on {
        t!("onboarding.on")
    } else {
        t!("onboarding.off")
    }
}

/// The words of `value` among a dropdown's `options`.
pub(super) fn label_of<T: PartialEq>(
    options: &[(T, Cow<'static, str>)],
    value: &T,
) -> Cow<'static, str> {
    options
        .iter()
        .find(|(v, _)| v == value)
        .map_or(Cow::Borrowed(""), |(_, label)| label.clone())
}

/// A command line's words: the line, or "None" while empty.
fn command_words(line: &str) -> Cow<'static, str> {
    if line.is_empty() {
        t!("settings.value_none")
    } else {
        Cow::Owned(line.to_owned())
    }
}

/// Every row, page by page and group by group, in the order drawn.
pub(super) static ROWS: &[Row] = &[
    // General.
    Row::new(
        (P::General, G::GeneralNote, 10),
        "portable-general",
        "settings.portable",
        general::portable_note,
    )
    .when(|_| crate::paths::is_portable()),
    Row::new(
        (P::General, G::GeneralTop, 10),
        "language",
        "settings.language",
        general::language,
    )
    .words(&["locale", "translation"])
    .holds(plain!(language, |s| label_of(
        &general::language_options(),
        &s.language
    ))),
    Row::new(
        (P::General, G::Startup, 10),
        "autostart",
        startup::AUTOSTART_TITLE,
        startup::autostart,
    )
    .windows()
    .holds(on_off!(autostart)),
    // The dock is Windows only (`dock.rs`): no row where there is none. It is the switch the two
    // rows under it hang on, so it is in the dock's own group, first.
    Row::new(
        (P::Dock, G::Dock, 5),
        "dock",
        "settings.dock",
        startup::dock,
    )
    .words(&["taskbar", "bar", "floating", "icons", "dock"])
    .when(|_| cfg!(windows))
    .holds(on_off!(dock_on)),
    Row::new(
        (P::Dock, G::DockSlots, 10),
        "dock-slot-apps",
        "dock.slot.apps",
        dock_slots::apps,
    )
    .when(|_| cfg!(windows)),
    Row::new(
        (P::Dock, G::DockSlots, 20),
        "dock-slot-search",
        "dock.slot.search",
        dock_slots::search,
    )
    .when(|_| cfg!(windows)),
    Row::new(
        (P::Dock, G::DockSlots, 30),
        "dock-slot-start",
        "dock.slot.start",
        dock_slots::start,
    )
    .when(|_| cfg!(windows)),
    Row::new(
        (P::Dock, G::DockSlots, 40),
        "dock-slot-clock",
        "dock.slot.clock",
        dock_slots::clock,
    )
    .when(|_| cfg!(windows)),
    Row::new(
        (P::Dock, G::DockSlots, 50),
        "dock-slot-network",
        "dock.slot.network",
        dock_slots::network,
    )
    .when(|_| cfg!(windows)),
    Row::new(
        (P::Dock, G::DockSlots, 60),
        "dock-slot-volume",
        "dock.slot.volume",
        dock_slots::volume,
    )
    .when(|_| cfg!(windows)),
    Row::new(
        (P::Dock, G::DockSlots, 70),
        "dock-slot-language",
        "dock.slot.language",
        dock_slots::language,
    )
    .when(|_| cfg!(windows)),
    Row::new(
        (P::Dock, G::DockSlots, 80),
        "dock-slot-battery",
        "dock.slot.battery",
        dock_slots::battery,
    )
    .when(|_| cfg!(windows)),
    Row::new(
        (P::Dock, G::DockSlots, 90),
        "dock-slot-cpu",
        "dock.slot.cpu",
        dock_slots::cpu,
    )
    .when(|_| cfg!(windows)),
    Row::new(
        (P::General, G::Startup, 20),
        "tray-icon",
        "settings.tray",
        startup::tray_icon,
    )
    .words(&["notification area", "system tray"])
    .holds(on_off!(tray_icon)),
    Row::new(
        (P::General, G::Startup, 30),
        "keep-running",
        "settings.keep_running",
        startup::keep_running,
    )
    .words(&["background"])
    .windows()
    .holds(on_off!(keep_running)),
    Row::new(
        (P::General, G::Data, 10),
        "backup",
        "backup.title",
        general::backup,
    )
    .words(&["export", "import"]),
    Row::new(
        (P::General, G::Data, 20),
        "reset-all",
        "settings.reset_all",
        reset::reset_all_row,
    )
    .words(&["defaults", "factory"]),
    // Appearance.
    Row::new(
        (P::Appearance, G::Colors, 10),
        "theme",
        "settings.theme",
        appearance::theme,
    )
    .words(&["dark mode", "light mode"])
    .holds(plain!(theme, |s| appearance::theme_label(s.theme))),
    // A theme file from the themes site: imported, applied, and removed from here.
    Row::new(
        (P::Appearance, G::Colors, 15),
        "theme-file",
        "settings.theme_file",
        appearance::theme_file,
    )
    .words(&["atheer theme", "import theme", "theme file", "atheer"])
    .holds(plain!(theme_file, |s| match s.theme_file.as_ref() {
        Some(path) => Cow::Owned(path.file_name().map_or_else(
            || path.display().to_string(),
            |n| n.to_string_lossy().into_owned()
        )),
        None => t!("settings.theme_none"),
    })),
    // Which dark theme Dark and System use; a setting of its own, reset on its own.
    Row::new(
        (P::Appearance, G::Colors, 20),
        "dark-style",
        "settings.dark_style",
        appearance::dark_style,
    )
    .sub()
    .words(&["dark gray", "pure black", "oled"])
    .holds(plain!(dark_shade, |s| label_of(
        &appearance::dark_style_options(),
        &s.dark_shade
    ))),
    Row::new(
        (P::Appearance, G::Colors, 30),
        "accent",
        "settings.accent",
        appearance::accent,
    )
    .words(&["color", "colour", "custom"])
    .holds(plain!(accent, |s| Cow::Owned(appearance::accent_label(
        s.accent
    )))),
    // The colour the mark is drawn in: automatic, or one of the twelve.
    Row::new(
        (P::Appearance, G::Colors, 65),
        "icon-color",
        "settings.icon_color",
        appearance::icon_color,
    )
    .words(&["logo", "mark", "icon colour", "icon color", "atheer icon"])
    .holds(plain!(icon_color, |s| Cow::Owned(if s.icon_color == 0 {
        t!("settings.icon_color_auto").into_owned()
    } else {
        crate::brand::COLORS[(s.icon_color as usize - 1).min(crate::brand::COLORS.len() - 1)]
            .to_owned()
    }))),
    // The window background: the material (Windows 11), and the tint as its line, or the card's
    // own row where there is no material.
    Row::new(
        (P::Appearance, G::Colors, 40),
        "material",
        "settings.material",
        appearance::material,
    )
    .when(appearance::material_shown)
    .words(&["mica", "acrylic", "material", "transparency"])
    .holds(plain!(material, |s| label_of(
        &appearance::material_options(),
        &s.material
    ))),
    Row::new(
        (P::Appearance, G::Colors, 50),
        "tint",
        "settings.tint",
        appearance::tint,
    )
    .sub()
    .words(&["sidebar color"])
    .holds(plain!(tint, |s| Cow::Owned(appearance::tint_label(s.tint)))),
    Row::new(
        (P::Appearance, G::Colors, 60),
        "background",
        "settings.background",
        appearance::background,
    )
    .words(&["wallpaper", "opacity"])
    .holds(Holds::Value(Value {
        differs: |s, d| {
            s.background_image != d.background_image || s.background_opacity != d.background_opacity
        },
        copy: |to, from| {
            to.background_image.clone_from(&from.background_image);
            to.background_opacity = from.background_opacity;
        },
        words: |s| {
            s.background_image
                .as_ref()
                .and_then(|p| p.file_name())
                .map_or_else(
                    || t!("settings.background_none"),
                    |name| Cow::Owned(name.to_string_lossy().into_owned()),
                )
        },
    })),
    Row::new(
        (P::Appearance, G::Colors, 65),
        "background-video",
        "settings.background_video",
        appearance::background_video,
    )
    .words(&["video", "wallpaper", "live", "background"]),
    Row::new(
        (P::Appearance, G::Colors, 70),
        "file-icons",
        "settings.file_icons",
        appearance::file_icons,
    )
    .words(&["icon theme", "folder icons", "explorer icons", "app icons"])
    .holds(plain!(file_icons, |s| label_of(
        &appearance::file_icons_options(),
        &s.file_icons
    ))),
    // Which pack, when a pack is the choice: the theme names it, and this is where it is picked.
    Row::new(
        (P::Appearance, G::Colors, 75),
        "icon-pack",
        "settings.icon_pack",
        appearance::icon_pack,
    )
    .sub()
    .when(|p| p.s.file_icons == crate::settings::FileIcons::Pack)
    .words(&["pack", "papirus", "white sur", "win11", "macos"])
    .holds(plain!(icon_pack, |s| s
        .icon_pack
        .clone()
        .map_or_else(|| t!("settings.icon_pack_none"), Cow::Owned))),
    // The app's own animations: the switch first, then the pack they draw with.
    Row::new(
        (P::Appearance, G::Motion, 10),
        "motion-on",
        "settings.motion_on",
        appearance::motion_on,
    )
    .words(&["animation", "motion", "effects", "reduce motion"])
    .holds(on_off!(motion_on)),
    Row::new((P::Appearance, G::Motion, 30), "prank", "settings.prank", appearance::prank)
        .words(&["prank", "show", "demo", "hacker", "fun"])
        .holds(on_off!(prank)),
    Row::new(
        (P::Appearance, G::Motion, 40),
        "prank-hams",
        "settings.prank_hams",
        appearance::prank_hams,
    )
    .words(&["prank", "hams", "devil", "fun"])
    .when(|p| p.s.prank)
    .holds(on_off!(prank_hams)),
    Row::new(
        (P::Appearance, G::Motion, 20),
        "motion-pack",
        "settings.motion_pack",
        appearance::motion_pack,
    )
    .words(&[
        "animation",
        "motion",
        "pack",
        "mac",
        "spring",
        "bounce",
        "fade",
        "speed",
    ])
    .holds(plain!(motion_pack, |s| Cow::Owned(
        crate::motion::pack::label(&s.motion_pack, rust_i18n::locale().starts_with("ar"))
    ))),
    Row::new(
        (P::Appearance, G::Type, 10),
        "font",
        "settings.font",
        appearance::font,
    )
    .holds(plain!(font, |s| if s.font.is_empty() {
        t!("settings.font_default")
    } else {
        Cow::Owned(s.font.clone())
    })),
    Row::new(
        (P::Appearance, G::Type, 11),
        "font-weight",
        "settings.font_weight",
        appearance::font_weight,
    )
    .sub()
    .when(appearance::has_text_weights)
    .words(&["bold", "semibold", "light", "thickness"])
    .holds(plain!(font_weight, |s| Cow::Owned(
        s.font_weight.to_string()
    ))),
    Row::new(
        (P::Appearance, G::Type, 12),
        "text-size",
        "settings.text_size",
        appearance::text_size,
    )
    .sub()
    .words(&["font size", "bigger text", "larger"])
    .holds(plain!(text_size, |s| s.text_size.map_or_else(
        || t!(
            "settings.text_size_system",
            percent = theme::system_text_size_pct()
        ),
        |pct| Cow::Owned(format!("{pct}%"))
    ))),
    Row::new(
        (P::Appearance, G::Type, 20),
        "ui-scale",
        "settings.ui_scale",
        appearance::ui_scale,
    )
    .words(&["zoom", "size"])
    .holds(plain!(ui_scale, |s| Cow::Owned(format!("{}%", s.ui_scale)))),
    Row::new(
        (P::Appearance, G::Type, 30),
        "density",
        "settings.list_density",
        appearance::density,
    )
    .sub()
    .holds(plain!(density, |s| label_of(
        &appearance::density_options(),
        &s.density
    ))),
    // Where the layout editor and the way back to the built-in arrangement can always be found,
    // whatever was hidden; the arrangement itself isn't a setting of any row (`layout.rs`).
    Row::new(
        (P::Appearance, G::Type, 40),
        "layout",
        "settings.layout",
        arrangement::layout_row,
    )
    .sub()
    .words(&[
        "edit layout",
        "reset layout",
        "hidden items",
        "arrange",
        "customize",
    ]),
    // Browsing.
    Row::new(
        (P::Browsing, G::Shown, 10),
        "show-hidden",
        "settings.show_hidden",
        files::show_hidden,
    )
    .holds(on_off!(show_hidden)),
    Row::new(
        (P::Browsing, G::Shown, 20),
        "hide-dotfiles",
        "settings.hide_dotfiles",
        files::hide_dotfiles,
    )
    .sub()
    .holds(on_off!(hide_dotfiles)),
    Row::new(
        (P::Browsing, G::Shown, 30),
        "show-protected",
        "settings.show_protected",
        files::show_protected,
    )
    .sub()
    .words(&["system files"])
    .holds(on_off!(show_protected)),
    Row::new(
        (P::Browsing, G::Shown, 40),
        "show-extensions",
        "settings.show_extensions",
        files::show_extensions,
    )
    .holds(on_off!(show_extensions)),
    Row::new(
        (P::Browsing, G::Shown, 50),
        "show-thumbnails",
        "settings.show_thumbnails",
        files::thumbnails,
    )
    .words(&["cache"])
    .holds(on_off!(show_thumbnails)),
    Row::new(
        (P::Browsing, G::Shown, 60),
        "network-thumbnails",
        "settings.network_thumbnails",
        files::network_thumbnails,
    )
    .sub()
    .words(&["settings.network_thumbnails_words"])
    .holds(on_off!(network_thumbnails)),
    Row::new(
        (P::Browsing, G::Shown, 65),
        "status-marks",
        "settings.status_marks",
        files::status_marks,
    )
    .words(&[
        "git",
        "svn",
        "tortoise",
        "version control",
        "overlay",
        "badge",
        "google drive",
    ])
    .holds(on_off!(status_marks)),
    Row::new((P::Browsing, G::Shown, 67), "tags", "tag.list", files::tags)
        .words(&["label", "bookmark", "color", "tag.turn_off"])
        .holds(on_off!(tags_on)),
    Row::new(
        (P::Browsing, G::Shown, 70),
        "folder-sizes",
        "settings.folder_sizes",
        files::folder_sizes,
    )
    .holds(on_off!(folder_sizes)),
    Row::new(
        (P::Browsing, G::Clicking, 10),
        "single-click",
        "settings.single_click",
        files::single_click,
    )
    .holds(on_off!(single_click)),
    Row::new(
        (P::Browsing, G::Clicking, 20),
        "point-to-select",
        "settings.point_to_select",
        files::point_to_select,
    )
    .when(|p| p.s.single_click)
    .sub()
    .holds(on_off!(point_to_select)),
    Row::new(
        (P::Browsing, G::Clicking, 25),
        "archives-as-folders",
        "settings.archives_as_folders",
        files::archives_as_folders,
    )
    .words(&[
        "zip",
        "rar",
        "7z",
        "winrar",
        "double click",
        "default program",
    ])
    .holds(on_off!(archives_as_folders)),
    Row::new(
        (P::Browsing, G::Clicking, 30),
        "show-checkboxes",
        "settings.checkboxes",
        files::selection_boxes,
    )
    .holds(on_off!(show_checkboxes)),
    Row::new(
        (P::Browsing, G::Clicking, 40),
        "status-chip",
        "settings.status_chip",
        files::status_chip,
    )
    .holds(on_off!(status_chip)),
    Row::new(
        (P::Browsing, G::Clicking, 50),
        "double-click-up",
        "settings.double_click_up",
        files::double_click_up,
    )
    .holds(on_off!(double_click_up)),
    Row::new(
        (P::Browsing, G::Clicking, 60),
        "nav-scope",
        "settings.nav_scope",
        files::nav_scope,
    )
    .words(&["back", "forward", "history"])
    .holds(plain!(nav_scope, |s| label_of(
        &files::nav_scope_options(),
        &s.nav_scope
    ))),
    Row::new(
        (P::Browsing, G::Clicking, 70),
        "swipe-nav",
        "settings.swipe_nav",
        files::swipe_nav,
    )
    .sub()
    .words(&["touchpad", "gesture"])
    .holds(on_off!(swipe_nav)),
    Row::new(
        (P::Browsing, G::Clicking, 80),
        "preview",
        "settings.preview",
        files::preview_pane,
    )
    .holds(on_off!(preview_pane)),
    Row::new(
        (P::Browsing, G::ViewSort, 10),
        "default-view",
        "settings.default_view",
        sorting::default_view,
    )
    .words(&["details", "list", "icons", "columns", "photos"])
    .holds(plain!(default_view, |s| label_of(
        &sorting::default_view_options(),
        &sorting::DefaultView::of(s)
    ))),
    // The size icons and pictures open at: the general setting Ctrl+wheel in one folder is an
    // exception to. Shown for the two views it counts in (Details leaves it where it was).
    Row::new(
        (P::Browsing, G::ViewSort, 15),
        "default-icon-size",
        "settings.default_icon_size",
        sorting::default_icon_size,
    )
    .when(|p| sorting::DefaultView::of(p.s).sized())
    .words(&["icon size", "picture size", "zoom", "ctrl wheel"])
    .holds(plain!(default_icon_size, |s| sorting::default_size_label(
        s
    ))),
    Row::new(
        (P::Browsing, G::ViewSort, 20),
        "sort-by",
        "settings.sort_by",
        sorting::sort_by,
    )
    .holds(plain!(sort_by, |s| label_of(
        &sorting::sort_by_options(),
        &s.sort_by
    ))),
    Row::new(
        (P::Browsing, G::ViewSort, 30),
        "sort-direction",
        "settings.sort_direction",
        sorting::sort_direction,
    )
    .sub()
    .holds(plain!(sort_descending, |s| label_of(
        &sorting::direction_options(),
        &s.sort_descending
    ))),
    Row::new(
        (P::Browsing, G::ViewSort, 40),
        "folders",
        "settings.folders",
        sorting::folder_order,
    )
    .sub()
    .holds(plain!(folders, |s| label_of(
        &sorting::folder_order_options(),
        &s.folders
    ))),
    Row::new(
        (P::Browsing, G::ViewSort, 50),
        "folder-views",
        "settings.folder_views",
        sorting::folder_views,
    )
    .holds(on_off!(remember_folder_views)),
    Row::new(
        (P::Browsing, G::Details, 10),
        "columns",
        "settings.columns",
        sorting::columns,
    )
    // The columns shown and their order, which the row's labels set too (#2229).
    .holds(Holds::Value(Value {
        differs: |s, d| {
            crate::prefs::Col::MOVABLE
                .iter()
                .any(|c| c.enabled_in(s) != c.enabled_in(d))
                || crate::prefs::parse_order(&s.column_order)
                    != crate::prefs::parse_order(&d.column_order)
        },
        copy: |to, from| {
            for col in crate::prefs::Col::MOVABLE {
                let on = col.enabled_in(from);
                if let Some(shown) = col.setting(to) {
                    *shown = on;
                }
            }
            to.column_order.clone_from(&from.column_order);
        },
        words: |s| {
            Cow::Owned(
                crate::prefs::parse_order(&s.column_order)
                    .iter()
                    .filter(|c| c.enabled_in(s))
                    .map(|c| c.label().into_owned())
                    .collect::<Vec<_>>()
                    .join(", "),
            )
        },
    })),
    Row::new(
        (P::Browsing, G::Details, 20),
        "dates",
        "settings.dates",
        sorting::dates,
    )
    .holds(plain!(full_dates, |s| label_of(
        &sorting::dates_options(),
        &s.full_dates
    ))),
    Row::new(
        (P::Browsing, G::Details, 30),
        "size-units",
        "settings.size_units",
        sorting::size_units,
    )
    .words(&["kb", "bytes"])
    .holds(plain!(decimal_sizes, |s| label_of(
        &sorting::size_units_options(),
        &s.decimal_sizes
    ))),
    Row::new(
        (P::Browsing, G::Details, 35),
        "kb-sizes",
        "settings.kb_sizes",
        sorting::kb_sizes,
    )
    .words(&["kb", "kilobytes", "explorer"])
    .holds(on_off!(kb_sizes)),
    Row::new(
        (P::Browsing, G::Details, 40),
        "group-rows",
        "settings.group_rows",
        sorting::group_rows,
    )
    .holds(Holds::Value(Value {
        // The column only counts while grouped; Off leaves it where it was.
        differs: |s, d| {
            sorting::group_pick_of(s) != sorting::group_pick_of(d)
                || s.group_folders_own != d.group_folders_own
        },
        copy: |to, from| {
            to.group_rows = from.group_rows;
            to.group_by = from.group_by;
            to.group_folders_own = from.group_folders_own;
        },
        words: |s| {
            let mut words = label_of(&sorting::group_options(), &sorting::group_pick_of(s));
            if s.group_folders_own {
                words = Cow::Owned(format!(
                    "{words}, {}",
                    crate::explorer::GroupPick::FoldersOwn.label()
                ));
            }
            words
        },
    })),
    Row::new(
        (P::Browsing, G::Details, 50),
        "details-tree",
        "settings.details_tree",
        sorting::details_tree,
    )
    .words(&["expand", "tree"])
    .holds(on_off!(details_tree)),
    // Tabs and windows.
    Row::new(
        (P::TabsWindows, G::Tabs, 10),
        "tabs",
        "settings.tabs",
        tabs_sidebar::tab_layout,
    )
    .words(&["vertical", "horizontal", "top", "side"])
    .holds(plain!(tab_layout, |s| label_of(
        &tabs_sidebar::tab_layout_options(),
        &s.tab_layout
    ))),
    // On the Tabs card (#471).
    Row::new(
        (P::TabsWindows, G::Tabs, 15),
        "double-click-closes-tab",
        "settings.double_click_closes_tab",
        tabs_sidebar::tab_double_click,
    )
    .sub()
    .words(&["close", "double click"])
    .holds(on_off!(double_click_closes_tab)),
    Row::new(
        (P::TabsWindows, G::Tabs, 20),
        "one-tab-per-folder",
        "settings.one_tab_per_folder",
        tabs_sidebar::one_tab_per_folder,
    )
    .holds(on_off!(one_tab_per_folder)),
    Row::new(
        (P::TabsWindows, G::Tabs, 30),
        "new-tab",
        "settings.new_tab",
        tabs_sidebar::new_tab,
    )
    .words(&["ctrl+t"])
    .holds(plain!(new_tab, |s| label_of(
        &tabs_sidebar::new_tab_options(s.home_on()),
        &s.new_tab
    ))),
    Row::new(
        (P::TabsWindows, G::Tabs, 31),
        "new-tab-folder",
        "settings.folder_to_open",
        tabs_sidebar::new_tab_folder,
    )
    .sub()
    // Belongs to the row above, which is what differs from the default and is put back.
    .when(|p| p.s.new_tab == NewTabAction::Folder),
    Row::new(
        (P::TabsWindows, G::Tabs, 40),
        "last-tab",
        "settings.last_tab",
        tabs_sidebar::last_tab,
    )
    .holds(plain!(last_tab, |s| label_of(
        &tabs_sidebar::last_tab_options(s.home_on()),
        &s.last_tab
    ))),
    Row::new(
        (P::TabsWindows, G::Windows, 10),
        "start",
        "settings.start",
        startup::start_location,
    )
    .words(&["startup", "session", "settings.start_words"])
    .holds(plain!(start_location, |s| label_of(
        &startup::start_options(s.home_on()),
        &startup::start_shown(s)
    ))),
    Row::new(
        (P::TabsWindows, G::Windows, 11),
        "start-folder",
        "settings.folder_to_open",
        startup::start_folder,
    )
    .sub()
    .when(|p| p.s.start_location == StartLocation::Folder),
    Row::new(
        (P::TabsWindows, G::Windows, 20),
        "single-window",
        "settings.single_window",
        startup::single_window,
    )
    .holds(on_off!(single_window)),
    // The dock: the taskbar it stands on top of.
    Row::new(
        (P::Dock, G::Dock, 3),
        "dock-kind",
        "settings.dock_kind",
        startup::dock_kind,
    )
    .words(&["dock", "opentaskbar", "which", "choice", "alternative"])
    .when(|p| cfg!(windows) && p.s.dock_on),
    Row::new(
        (P::Dock, G::Dock, 6),
        "dock-width",
        "settings.dock_width",
        startup::dock_width,
    )
    .words(&["dock", "width", "size"])
    .when(|p| cfg!(windows) && p.s.dock_on),
    Row::new(
        (P::Dock, G::Dock, 7),
        "dock-height",
        "settings.dock_height",
        startup::dock_height,
    )
    .words(&["dock", "height", "size"])
    .when(|p| cfg!(windows) && p.s.dock_on),
    Row::new(
        (P::Dock, G::Dock, 8),
        "dock-gap",
        "settings.dock_gap",
        startup::dock_gap,
    )
    .words(&["dock", "gap", "taskbar"])
    .when(|p| cfg!(windows) && p.s.dock_on),
    Row::new(
        (P::Dock, G::Dock, 9),
        "dock-place",
        "settings.dock_place",
        startup::dock_place,
    )
    .words(&["dock", "place", "centre", "left", "right"])
    .when(|p| cfg!(windows) && p.s.dock_on),
    Row::new(
        (P::Dock, G::Dock, 10),
        "dock-glass",
        "settings.dock_glass",
        startup::dock_glass,
    )
    .words(&["dock", "glass", "theme", "transparent"])
    // The glass is the window's too, so it is reachable with the dock off.
    .when(|_p| cfg!(windows)),
    Row::new(
        (P::Dock, G::Dock, 12),
        "dock-split",
        "settings.dock_split",
        startup::dock_split,
    )
    .words(&["dock", "split", "three", "islands"])
    .when(|p| cfg!(windows) && p.s.dock_on),
    Row::new(
        (P::Dock, G::Dock, 11),
        "dock-opacity",
        "settings.dock_opacity",
        startup::dock_opacity,
    )
    .words(&["dock", "opacity", "transparent"])
    .when(|p| cfg!(windows) && p.s.dock_on && p.s.dock_glass != crate::settings::DockGlass::None),
    Row::new(
        (P::Dock, G::Dock, 14),
        "dock-radius",
        "settings.dock_radius",
        startup::dock_radius,
    )
    .words(&["dock", "radius", "corner", "round"])
    .when(|p| cfg!(windows) && p.s.dock_on),
    Row::new(
        (P::Dock, G::Dock, 15),
        "dock-magnify",
        "settings.dock_magnify",
        startup::dock_magnify,
    )
    .words(&["dock", "magnify", "hover", "grow", "animation"])
    .when(|p| cfg!(windows) && p.s.dock_on),
    Row::new(
        (P::Dock, G::Dock, 13),
        "dock-full",
        "settings.dock_full",
        startup::dock_full,
    )
    .words(&["dock", "full", "width", "screen", "bar"])
    .when(|p| cfg!(windows) && p.s.dock_on),
    Row::new(
        (P::Dock, G::Dock, 20),
        "dock-clock",
        "settings.dock_clock",
        startup::dock_clock,
    )
    .words(&["dock", "clock", "time", "date"])
    .when(|p| cfg!(windows) && p.s.dock_on),
    Row::new(
        (P::Dock, G::Dock, 30),
        "dock-taskbar-custom",
        "settings.dock_taskbar_custom",
        startup::dock_taskbar_custom,
    )
    // The dock is Windows only, and so is the taskbar it moves.
    .when(|_| cfg!(windows))
    .words(&["taskbar", "dock", "auto hide"])
    .holds(on_off!(dock_taskbar_custom)),
    Row::new(
        (P::Dock, G::Dock, 40),
        "dock-hide-taskbar",
        "settings.dock_hide_taskbar",
        startup::dock_taskbar_hidden,
    )
    // Hiding it altogether is a choice inside "move it aside": with that off, this one means
    // nothing.
    .when(|p| cfg!(windows) && p.s.dock_taskbar_custom)
    .words(&["taskbar", "dock", "hide"])
    .holds(on_off!(dock_hide_taskbar)),
    // Sidebar and Home.
    Row::new(
        (P::SidebarHome, G::Sidebar, 10),
        "sidebar-peek",
        "settings.sidebar_peek",
        tabs_sidebar::sidebar_peek,
    )
    .holds(on_off!(sidebar_peek)),
    Row::new(
        (P::SidebarHome, G::Sidebar, 20),
        "sidebar-follow",
        "settings.sidebar_follow",
        tabs_sidebar::sidebar_follow,
    )
    .words(&["this pc", "tree"])
    .holds(on_off!(sidebar_follow)),
    // The sections shown and their order are arranged in the sidebar itself (`layout.rs`,
    // R-10): hidden ones come back from its menus, and "Reset all" keeps them as the user's own.
    Row::new(
        (P::SidebarHome, G::Sidebar, 40),
        "recycle-pinned",
        "settings.recycle_pinned",
        tabs_sidebar::recycle_pinned,
    )
    .words(&["recycle bin", "favorites"])
    .holds(on_off!(recycle_pinned)),
    // Home and what it shows (#1551): one card, the switch for all of it and one for each part. The
    // first is the sidebar's own hiding, so "Reset all" keeps it like the other sections'. The
    // recent files' is the switch it always had, with the same stored value.
    Row::new(
        (P::SidebarHome, G::Sidebar, 42),
        "home-shown",
        "home.title",
        tabs_sidebar::home_shown,
    )
    .words(&["home", "hide", "sections"]),
    Row::new(
        (P::SidebarHome, G::Sidebar, 44),
        "home-favorites",
        "sidebar.favorites",
        tabs_sidebar::home_favorites,
    )
    .sub()
    .words(&["home", "hide"])
    .holds(home_part!(HomePart::Favorites)),
    Row::new(
        (P::SidebarHome, G::Sidebar, 46),
        "home-drives",
        "home.drives",
        tabs_sidebar::home_drives,
    )
    .sub()
    .words(&["home", "hide", "disks"])
    .holds(home_part!(HomePart::Drives)),
    Row::new(
        (P::SidebarHome, G::Sidebar, 48),
        "home-network",
        "home.network",
        tabs_sidebar::home_network,
    )
    .sub()
    .words(&["home", "hide", "shares"])
    .holds(home_part!(HomePart::Network)),
    Row::new(
        (P::SidebarHome, G::Sidebar, 50),
        "home-recent-files",
        "home.recent",
        tabs_sidebar::home_recent_files,
    )
    .sub()
    .words(&["home", "hide", "history", "privacy"])
    .holds(on_off!(home_recent_files)),
    // File operations.
    Row::new(
        (P::FileOps, G::Copy, 10),
        "drag-default",
        "settings.drag_default",
        files::drag_default,
    )
    .words(&["drag", "drop", "move"])
    .holds(plain!(drag_default, |s| label_of(
        &files::drag_default_options(),
        &s.drag_default
    ))),
    Row::new(
        (P::FileOps, G::Copy, 20),
        "fast-copy",
        "settings.fast_copy",
        files::fast_copy,
    )
    // Windows' own copy engine is what it stands in for; elsewhere Arke always copies itself.
    .when(|_| cfg!(windows))
    .holds(on_off!(fast_copy)),
    Row::new(
        (P::FileOps, G::Copy, 30),
        "queue-same-drive",
        "settings.queue_same_drive",
        files::queue_same_drive,
    )
    .holds(on_off!(queue_same_drive)),
    Row::new(
        (P::FileOps, G::Copy, 40),
        "verify-copies",
        "settings.verify_copies",
        files::verify_copies,
    )
    .holds(on_off!(verify_copies)),
    Row::new(
        (P::FileOps, G::Delete, 10),
        "fast-recycle",
        "settings.fast_recycle",
        files::fast_recycle,
    )
    .words(&["recycle bin", "delete"])
    // Stands in for the Recycle Bin's slow shell path; the desktop trash has none to skip.
    .when(|_| cfg!(windows))
    .holds(on_off!(fast_recycle)),
    Row::new(
        (P::FileOps, G::Delete, 20),
        "confirm-recycle",
        "settings.confirm_recycle",
        files::confirm_recycle,
    )
    .words(&["delete"])
    .holds(on_off!(confirm_recycle)),
    Row::new(
        (P::FileOps, G::Delete, 30),
        "warn-extension",
        "settings.warn_extension",
        files::warn_extension,
    )
    .words(&["rename"])
    .holds(on_off!(warn_extension_change)),
    Row::new(
        (P::FileOps, G::Sync, 10),
        "scheduled-sync",
        "settings.sync_title",
        sync_jobs::draw,
    )
    .words(&["sync", "schedule", "mirror", "backup", "copy"])
    .holds(Holds::UserData),
    // Search.
    Row::new(
        (P::Search, G::SearchTop, 10),
        "global-search",
        "settings.global_search",
        search_page::global_search,
    )
    .words(&["index", "this pc"])
    .holds(on_off!(global_search)),
    Row::new(
        (P::Search, G::SearchTop, 20),
        "search-default",
        "settings.search_default",
        search_page::search_default,
    )
    .sub()
    .words(&["ctrl+f"])
    .holds(plain!(search_default, |s| s.search_default.label())),
    Row::new(
        (P::Search, G::Index, 5),
        "index-status",
        "settings.index_status",
        search_page::index_status,
    )
    .words(&["items", "busy", "changes", "folders", "exclude", "hot"]),
    Row::new(
        (P::Search, G::Index, 10),
        "search-skip-build",
        "settings.skip_build_dirs",
        search_page::skip_build,
    )
    .words(&["node_modules", "target"])
    .holds(on_off!(search_skip_build_dirs)),
    Row::new(
        (P::Search, G::Index, 20),
        "search-service",
        "settings.service",
        search_page::service,
    )
    // Windows: a service reading the NTFS journal; Linux: one following the disks with fanotify.
    .when(|_| cfg!(windows) || cfg!(target_os = "linux"))
    .words(&["live updates", "usn", "fanotify"]),
    Row::new(
        (P::Search, G::Scope, 10),
        "search-drives",
        "settings.search_scope",
        search_page::drives,
    )
    .words(&["exclude", "drives", "default", "temp", "cache", "winsxs"])
    .holds(Holds::UserData),
    Row::new(
        (P::Search, G::Network, 10),
        "search-net-auto",
        "settings.search_network_auto",
        search_page::network_auto,
    )
    .holds(on_off!(search_network_auto)),
    Row::new(
        (P::Search, G::Network, 20),
        "search-net-places",
        "settings.search_network",
        search_page::network_places,
    )
    .holds(Holds::UserData),
    Row::new(
        (P::Search, G::Ranking, 10),
        "search-history",
        "settings.search_history",
        search_page::history,
    )
    .holds(on_off!(search_history)),
    // The other kinds of history Arke keeps, each with a switch of its own (#977).
    Row::new(
        (P::Search, G::Ranking, 20),
        "remember-folders",
        "settings.remember_folders",
        search_page::remember_folders,
    )
    .sub()
    .words(&["history", "recent", "privacy"])
    .holds(on_off!(remember_folders)),
    Row::new(
        (P::Search, G::Ranking, 30),
        "remember-commands",
        "settings.remember_commands",
        search_page::remember_commands,
    )
    .sub()
    .words(&["history", "recent", "palette", "privacy"])
    .holds(on_off!(remember_commands)),
    // Context menu and keyboard shortcuts: the user's own lists.
    Row::new(
        (P::ContextMenu, G::Menu, 5),
        "expand-more-options",
        "settings.expand_more_options",
        context_menu::expand_more,
    )
    .words(&["more options", "show more options", "windows menu", "third party"])
    // Nothing to show in the menu while "More options" is hidden from it.
    .when(|p| !p.s.menu_hidden.iter().any(|k| k == "more_options"))
    .holds(on_off!(expand_more_options)),
    Row::new(
        (P::ContextMenu, G::Menu, 7),
        "copy-path-style",
        "settings.copy_path_style",
        context_menu::copy_path_style,
    )
    .words(&["copy as path", "quotes", "slash", "backslash"])
    .holds(plain!(copy_path_style, |s| label_of(
        &context_menu::copy_path_options(),
        &s.copy_path_style
    ))),
    // The order of the menus, their lines and what they leave out, arranged on a page of its own
    // (#1431, #823).
    Row::new(
        (P::ContextMenu, G::Menu, 8),
        "menu-order",
        "menuorder.title",
        context_menu::customize,
    )
    .words(&["order", "separator", "hide", "reorder", "icons"])
    .holds(Holds::UserData),
    Row::new(
        (P::ContextMenu, G::OwnCommands, 10),
        "own-commands",
        "owncmd.title",
        own_commands::draw,
    )
    .words(&["script", "program", "run", "arguments", "command line"])
    .holds(Holds::UserData),
    Row::new(
        (P::ContextMenu, G::OpenWith, 10),
        "context-menu",
        "settings.context_menu",
        context_menu::draw,
    )
    .holds(Holds::UserData),
    Row::new(
        (P::Shortcuts, G::Keys, 10),
        "shortcuts",
        "settings.shortcuts",
        shortcuts::draw,
    )
    .holds(Holds::UserData),
    // Integration.
    Row::new(
        (P::Integration, G::IntegrationNote, 10),
        "portable-integration",
        "settings.portable",
        general::portable_note,
    )
    .when(|_| crate::paths::is_portable()),
    Row::new(
        (P::Integration, G::WindowsShell, 10),
        "takeover",
        "settings.takeover",
        startup::takeover,
    )
    .words(&["file explorer", "default"])
    .windows()
    .holds(on_off!(open_folders_in_arke)),
    Row::new(
        (P::Integration, G::WindowsShell, 20),
        "win-e",
        "settings.win_e",
        startup::win_e,
    )
    .sub()
    .windows()
    // A key and an icon only Windows has.
    .when(|_| cfg!(windows))
    .holds(on_off!(win_e_opens_arke)),
    Row::new(
        (P::Integration, G::WindowsShell, 30),
        "start-menu",
        startup::START_MENU_TITLE,
        startup::start_menu,
    )
    // The installer made its own shortcut; Arke's would only duplicate it.
    .when(|_| !crate::update::installed_by_setup())
    .windows()
    .holds(on_off!(start_menu)),
    Row::new(
        (P::Integration, G::Programs, 10),
        "external-preview",
        "settings.external_preview",
        files::external_preview,
    )
    .words(&["space", "quick look", "quicklook", "peek"])
    .holds(plain!(external_preview, |s| command_words(
        &s.external_preview
    ))),
    Row::new(
        (P::Integration, G::Programs, 15),
        "external-preview-switch",
        "settings.external_preview_switch",
        files::external_preview_switch,
    )
    .sub()
    // Sent through a Windows named pipe (`external.rs`), which only Windows has.
    .when(|_| cfg!(windows))
    .holds(plain!(external_preview_switch, |s| command_words(
        &s.external_preview_switch
    ))),
    Row::new(
        (P::Integration, G::Programs, 20),
        "external-copy",
        "settings.external_copy",
        files::external_copy,
    )
    .holds(plain!(external_copy, |s| command_words(&s.external_copy))),
    // Smart Assist: the card that says whether there is a key, then the key itself, the mode and
    // what may leave the machine. Everything the rows change lives in `arke_smart_assist::Settings`.
    Row::new(
        (P::SmartAssist, G::SmartTop, 5),
        "smart-header",
        "smart.title",
        smart_assist::header,
    ),
    Row::new(
        (P::SmartAssist, G::SmartTop, 10),
        "smart-key",
        "smart.key",
        smart_assist::key_row,
    ),
    Row::new(
        (P::SmartAssist, G::SmartMode, 10),
        "smart-mode",
        "smart.mode",
        smart_assist::mode,
    ),
    Row::new(
        (P::SmartAssist, G::SmartMode, 20),
        "smart-quick-apply",
        "smart.quick_apply",
        smart_assist::quick_apply,
    )
    .sub(),
    Row::new(
        (P::SmartAssist, G::SmartMode, 30),
        "smart-no-trash",
        "smart.no_trash",
        smart_assist::trash_off,
    )
    .sub(),
    Row::new(
        (P::SmartAssist, G::SmartPrivacy, 10),
        "smart-attach",
        "smart.attach",
        smart_assist::privacy,
    ),
    Row::new(
        (P::SmartAssist, G::SmartPrivacy, 20),
        "smart-quick-look",
        "smart.quick_look",
        smart_assist::quick_look,
    )
    .sub(),
    Row::new(
        (P::SmartAssist, G::SmartChat, 10),
        "smart-history",
        "smart.history",
        smart_assist::history,
    ),
    Row::new(
        (P::SmartAssist, G::SmartAdvanced, 10),
        "smart-model",
        "smart.model",
        smart_assist::model,
    ),
    Row::new(
        (P::SmartAssist, G::SmartAdvanced, 20),
        "smart-rpm",
        "smart.rpm",
        smart_assist::rpm,
    )
    .sub(),
    Row::new(
        (P::SmartAssist, G::SmartAdvanced, 21),
        "smart-timeout",
        "smart.timeout",
        smart_assist::timeout,
    )
    .sub(),
    Row::new(
        (P::SmartAssist, G::SmartAdvanced, 22),
        "smart-offline",
        "smart.offline",
        smart_assist::offline,
    )
    .sub(),
    // About and updates. The header is the first of the page's cards, so it stands on the page
    // like the rest of them.
    Row::new(
        (P::About, G::AboutRows, 5),
        "about-header",
        "settings.about",
        about::header,
    ),
    Row::new(
        (P::About, G::AboutRows, 10),
        "update",
        "update.title",
        about::update,
    ),
    // What's new, the switch that opens it after an update, and the way back to the welcome
    // page are drawn in the page's own cards now (about::header): the three rows that had them
    // are gone with them, so nothing is said twice.
    Row::new(
        (P::About, G::AboutRows, 50),
        "report",
        "report.title",
        about::report,
    ),
    Row::new(
        (P::About, G::AboutAdvanced, 10),
        "update-route",
        "update.route",
        about::update_route,
    )
    // A package manager owns the update (and its route) when the exe lives in its folder.
    .when(|_| crate::update::package_manager().is_none()),
    Row::new(
        (P::About, G::AboutAdvanced, 20),
        "settings-file",
        "settings.settings_file",
        about::settings_file,
    ),
    Row::new(
        (P::About, G::AboutAdvanced, 30),
        "uninstall",
        "uninstall.title",
        about::uninstall,
    ),
    Row::new(
        (P::About, G::AboutFoot, 10),
        "about-foot",
        "settings.about_copyright",
        about::foot,
    )
    // A portable copy has nothing to uninstall: deleting its folder removes it (#345).
    .when(|_| cfg!(windows) && !crate::paths::is_portable()),
    // Sources and licenses: a page of its own, so the About page says what the program is and
    // this one says what it rests on, the licence one press from either.
    Row::new(
        (P::Licenses, G::LicensesRows, 5),
        "licenses-page",
        "settings.page_licenses",
        about::licenses_page,
    ),
];

thread_local! {
    /// `Settings::default()`, made once: every row compares with it and resets to it.
    static DEFAULTS: Settings = Settings::default();
}

/// Runs `f` with the default settings.
pub(super) fn with_defaults<R>(f: impl FnOnce(&Settings) -> R) -> R {
    DEFAULTS.with(f)
}

/// The row named `key`.
pub(super) fn find(key: &str) -> Option<&'static Row> {
    ROWS.iter().find(|r| r.key == key)
}

/// The rows whose setting in `s` differs from the default: on `page`, or on every page but
/// those that change Windows itself ("Reset all" leaves them, [`Row::windows`]).
pub(super) fn changed(s: &Settings, page: Option<PageId>) -> Vec<&'static Row> {
    with_defaults(|d| {
        ROWS.iter()
            .filter(|r| page.map_or(!r.windows, |p| r.page == p))
            .filter(|r| r.value().is_some_and(|v| (v.differs)(s, d)))
            .collect()
    })
}

/// Copies the settings of `rows` from `from` into `to`.
pub(super) fn copy_rows(rows: &[&'static Row], to: &mut Settings, from: &Settings) {
    for row in rows {
        if let Some(value) = row.value() {
            (value.copy)(to, from);
        }
    }
}

/// A group's rows put in cards, from each row's sub-row mark and what it drew (`None`: not shown
/// here). A sub-row joins the card of the row before it, unless that row isn't shown: then it
/// starts a card of its own (the tint, on Windows 10 where there is no material), and the
/// sub-rows after it join that.
fn into_cards<T>(rows: impl IntoIterator<Item = (bool, Option<T>)>) -> Vec<Vec<T>> {
    let mut cards: Vec<Vec<T>> = Vec::new();
    // Whether the last card is the one a sub-row here belongs to.
    let mut joins = false;
    for (sub, drawn) in rows {
        let Some(drawn) = drawn else {
            if !sub {
                joins = false;
            }
            continue;
        };
        match cards.last_mut() {
            Some(card) if sub && joins => card.push(drawn),
            _ => cards.push(vec![drawn]),
        }
        joins = true;
    }
    cards
}

/// Draws page `page`: each of its groups with its rows, in their declared order. A row marked as
/// a sub-row joins the card of the row before it ([`into_cards`]).
pub(super) fn draw_page(
    page: PageId,
    p: &Page<'_>,
    cx: &mut Context<SettingsPanel>,
) -> Vec<AnyElement> {
    let mut out = Vec::new();
    for group in GROUPS.iter().filter(|g| g.page == page) {
        let mut members: Vec<&'static Row> = ROWS.iter().filter(|r| r.group == group.id).collect();
        members.sort_by_key(|r| r.order);
        let cards = into_cards(
            members
                .into_iter()
                .map(|row| (row.sub, draw_row(row, p, cx))),
        );
        if cards.is_empty() {
            continue;
        }
        let section = match group.look {
            // Each card stands on the page by itself, the rows of one card together.
            Look::Cards => {
                let cards: Vec<AnyElement> = cards.into_iter().map(rows::card_surface).collect();
                rows::group_cards(group.title.map(|k| t!(k)), group.note.map(|k| t!(k)), cards)
            }
            Look::Boxed | Look::Bare => {
                let rows: Vec<AnyElement> = cards
                    .into_iter()
                    .map(|parts| div().flex().flex_col().children(parts).into_any_element())
                    .collect();
                if group.look == Look::Boxed {
                    group_with(group.title.map(|k| t!(k)), group.note.map(|k| t!(k)), rows)
                } else {
                    div()
                        .flex()
                        .flex_col()
                        .gap(theme::s_8())
                        .children(rows)
                        .into_any_element()
                }
            }
        };
        out.push(match group.needs {
            Some(on) => needs(on(p.s), section),
            None => section,
        });
    }
    out
}

/// Draws one row, unless it isn't shown here: the search notes it with its words, and one holding
/// a setting gets its "modified" bar, its "↺" and its menu (`reset.rs`).
fn draw_row(
    row: &'static Row,
    p: &Page<'_>,
    cx: &mut Context<SettingsPanel>,
) -> Option<AnyElement> {
    if row.shown.is_some_and(|shown| !shown(p)) {
        return None;
    }
    let mark = row
        .value()
        .map(|_| reset::Mark::new(row, row.modified(p.s), p.panel, cx));
    search::keywords(row.keywords);
    reset::begin(mark.clone());
    rows::begin_texts(row.key);
    let drawn = (row.draw)(p, cx);
    rows::end_texts();
    reset::end();
    search::keywords(&[]);
    Some(match mark {
        Some(mark) => reset::wrap(drawn, &mark, p.panel, cx),
        None => drawn,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group_of(id: GroupId) -> &'static GroupDef {
        GROUPS
            .iter()
            .find(|g| g.id == id)
            .expect("every group is listed")
    }

    /// The pages are listed in the order of [`PageId`], so `ix` is the place in the list.
    #[test]
    fn pages_are_in_their_order() {
        for (ix, page) in PAGES.iter().enumerate() {
            assert_eq!(page.id.ix(), ix);
        }
        assert_eq!(PAGES[PAGES.len() - 1].id, PageId::About);
    }

    /// Each row is on the page of its group, the table runs page by page and group by group in
    /// the order the groups are listed, with the orders rising in a group, and no key is used
    /// twice.
    #[test]
    fn rows_are_declared_in_the_order_drawn() {
        let group_at = |id: GroupId| GROUPS.iter().position(|g| g.id == id).unwrap_or(usize::MAX);
        let mut keys = std::collections::HashSet::new();
        let mut last: Option<(usize, usize, u16)> = None;
        for row in ROWS {
            assert!(keys.insert(row.key), "{} is used twice", row.key);
            let group = group_of(row.group);
            assert_eq!(group.page, row.page, "{} is on its group's page", row.key);
            let at = (row.page.ix(), group_at(row.group), row.order);
            if let Some(before) = last {
                assert!(before < at, "{} comes after the row before it", row.key);
            }
            last = Some(at);
        }
        // Every group of a page comes before the next page's.
        let pages: Vec<usize> = GROUPS.iter().map(|g| g.page.ix()).collect();
        assert!(pages.is_sorted(), "{pages:?}");
    }

    /// The status bar is a row of its own, not a line under "Show check boxes"; the route, the
    /// settings file and removal are plain rows of their own group.
    #[test]
    fn rows_that_read_as_options_of_another_are_placed_on_purpose() {
        let by_key = |key: &str| find(key).expect("the row exists");
        assert!(!by_key("status-chip").sub);
        assert_eq!(by_key("status-chip").group, by_key("show-checkboxes").group);
        for key in ["update-route", "settings-file", "uninstall"] {
            assert_eq!(by_key(key).group, GroupId::AboutAdvanced, "{key}");
            assert!(!by_key(key).sub, "{key}");
        }
    }

    /// Nothing differs from the defaults in the defaults, and copying the defaults into changed
    /// settings makes each row equal again.
    #[test]
    fn a_reset_puts_every_value_back() {
        let defaults = Settings::default();
        assert!(changed(&defaults, None).is_empty());
        let mut s = Settings {
            show_hidden: true,
            sort_by: crate::settings::SortBy::Size,
            theme: crate::settings::ThemeMode::Dark,
            show_created: true,
            external_copy: "copy.exe".to_owned(),
            ..Settings::default()
        };
        let rows = changed(&s, None);
        let keys: Vec<&str> = rows.iter().map(|r| r.key).collect();
        assert_eq!(
            keys,
            [
                "theme",
                "show-hidden",
                "sort-by",
                "columns",
                "external-copy"
            ]
        );
        assert_eq!(
            changed(&s, Some(PageId::Browsing))
                .iter()
                .map(|r| r.key)
                .collect::<Vec<_>>(),
            ["show-hidden", "sort-by", "columns"]
        );
        copy_rows(&rows, &mut s, &defaults);
        assert!(changed(&s, None).is_empty());
    }

    /// The theme and the dark style are rows of their own: each is marked and reset on its own,
    /// and resetting one leaves the other.
    #[test]
    fn theme_and_dark_style_reset_apart() {
        use crate::settings::{DarkShade, ThemeMode};
        let defaults = Settings::default();
        let mut s = Settings {
            theme: ThemeMode::Dark,
            dark_shade: DarkShade::Gray,
            ..Settings::default()
        };
        let keys = |s: &Settings| {
            changed(s, Some(PageId::Appearance))
                .iter()
                .map(|r| r.key)
                .collect::<Vec<_>>()
        };
        assert_eq!(keys(&s), ["theme", "dark-style"]);
        let dark_style = find("dark-style").expect("the dark style is a row");
        copy_rows(&[dark_style], &mut s, &defaults);
        assert_eq!(s.theme, ThemeMode::Dark, "the theme stays");
        assert_eq!(s.dark_shade, DarkShade::Black);
        assert_eq!(keys(&s), ["theme"]);
    }

    /// The parts of Home are marked and reset one by one (#1551), by the user's own choice: what
    /// the sidebar hides isn't a change in Home's rows, and the recent files keep their switch.
    #[test]
    fn home_parts_reset_on_their_own() {
        let defaults = Settings::default();
        let mut s = Settings::default();
        s.set_home_shows(HomePart::Drives, false);
        s.set_home_shows(HomePart::Recent, false);
        s.set_hidden(crate::settings::SidebarSection::Favorites, true);
        let keys = |s: &Settings| {
            changed(s, Some(PageId::SidebarHome))
                .iter()
                .map(|r| r.key)
                .collect::<Vec<_>>()
        };
        assert_eq!(keys(&s), ["home-drives", "home-recent-files"]);
        let drives = find("home-drives").expect("a row");
        copy_rows(&[drives], &mut s, &defaults);
        assert!(s.home_shows(HomePart::Drives));
        assert!(!s.home_recent_files, "the recent files stay off");
        assert_eq!(keys(&s), ["home-recent-files"]);
        let heading = find("home-shown").expect("a row");
        assert!(!heading.sub && find("home-favorites").is_some_and(|r| r.sub));
    }

    /// A sub-row joins the card of the row before it; when that row isn't shown it starts a card
    /// of its own, which the sub-rows after it join (the tint on Windows 10, with no material).
    #[test]
    fn a_sub_row_of_a_hidden_row_starts_a_card() {
        assert_eq!(
            into_cards([(false, Some(1)), (true, Some(2)), (false, Some(3))]),
            [vec![1, 2], vec![3]]
        );
        assert_eq!(
            into_cards([
                (false, Some(1)),
                (false, None),
                (true, Some(2)),
                (true, Some(3))
            ]),
            [vec![1], vec![2, 3]]
        );
        // A sub-row not shown changes nothing for the next one.
        assert_eq!(
            into_cards([(false, Some(1)), (true, None), (true, Some(2))]),
            [vec![1, 2]]
        );
    }

    /// "Reset all" leaves what changes Windows (opening folders in Arke, Win+E, the Start menu,
    /// starting at sign-in, running in the background); "Reset this page" on their page doesn't.
    #[test]
    fn reset_all_leaves_windows_integration() {
        let defaults = Settings::default();
        let s = Settings {
            open_folders_in_arke: !defaults.open_folders_in_arke,
            win_e_opens_arke: !defaults.win_e_opens_arke,
            start_menu: !defaults.start_menu,
            autostart: !defaults.autostart,
            keep_running: !defaults.keep_running,
            show_hidden: !defaults.show_hidden,
            ..Settings::default()
        };
        let keys = |rows: Vec<&'static Row>| rows.iter().map(|r| r.key).collect::<Vec<_>>();
        assert_eq!(keys(changed(&s, None)), ["show-hidden"]);
        assert_eq!(
            keys(changed(&s, Some(PageId::Integration))),
            ["takeover", "win-e", "start-menu"]
        );
    }

    /// "Reset all" leaves the user's own data: the favorites, the context menu, the shortcuts,
    /// the search exclusions, the window's place and the regions as arranged (the sections, the
    /// pane bar's and the navigation group's buttons, `layout.rs`) aren't settings of any row.
    #[test]
    fn user_data_is_no_setting() {
        let defaults = Settings::default();
        let mut s = Settings {
            favorites: Some(vec![std::path::PathBuf::from(r"C:\w")]),
            menu_hidden: vec!["copy-path".to_owned()],
            search_excluded: vec![std::path::PathBuf::from(r"C:\big")],
            show_hidden: true,
            hidden_sections: vec![crate::settings::SidebarSection::Network],
            sidebar_order: vec!["tabs".to_owned()],
            pane_bar_order: vec!["delete".to_owned()],
            pane_bar_hidden: vec!["cut".to_owned()],
            nav_hidden: vec!["refresh".to_owned()],
            ..Settings::default()
        };
        s.shortcuts
            .insert("go_up".to_owned(), vec!["alt-u".to_owned()]);
        let before = s.clone();
        copy_rows(&changed(&s, None), &mut s, &defaults);
        assert!(!s.show_hidden);
        assert_eq!(s.favorites, before.favorites);
        assert_eq!(s.menu_hidden, before.menu_hidden);
        assert_eq!(s.shortcuts, before.shortcuts);
        assert_eq!(s.search_excluded, before.search_excluded);
        assert_eq!(s.hidden_sections, before.hidden_sections);
        assert_eq!(s.sidebar_order, before.sidebar_order);
        assert_eq!(s.pane_bar_order, before.pane_bar_order);
        assert_eq!(s.pane_bar_hidden, before.pane_bar_hidden);
        assert_eq!(s.nav_hidden, before.nav_hidden);
    }

    /// Every value says its words, so "Reset to default" names the default.
    #[test]
    fn every_default_has_words() {
        with_defaults(|d| {
            for row in ROWS {
                if let Some(value) = row.value() {
                    let words = (value.words)(d);
                    // The columns' and a background image's defaults are a list and "None".
                    assert!(
                        !words.is_empty(),
                        "{} has no words for its default",
                        row.key
                    );
                }
            }
        });
    }
}
