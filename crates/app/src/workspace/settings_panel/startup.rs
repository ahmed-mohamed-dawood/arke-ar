// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The rows about how Atheer starts and runs: starting with Windows, the tray and staying in the
//! background (General), where a new window opens, the single window, and the dock with the
//! taskbar it stands on (Tabs and windows), and opening folders in place of File Explorer, Win+E
//! and the Start menu (Integration). A portable copy writes nothing outside its folder, so what
//! would is dimmed there (#345).

use std::borrow::Cow;
use std::path::Path;

use gpui::{AnyElement, App, ClickEvent, Context, div, prelude::*, px};
use rust_i18n::t;

use super::rows::{
    Ui, card, choice_with, needs, set, sub_row, sub_row_with, switch, switch_disabled, text_button,
};
use super::{Browse, Page, SettingsEvent, SettingsPanel};
use crate::a11y::A11yExt as _;
use crate::assets::Icon;
use crate::keynav::KeyStop as _;
use crate::settings::{DockPlace, DockSlot, DockSplit, Settings, StartLocation, StartMenuShape};

/// The locale keys of the start at login row and the application menu row: each system's own
/// words ("Windows sign-in" and "Start menu" are not what Linux calls them).
pub(in crate::workspace) const AUTOSTART_TITLE: &str = if cfg!(windows) {
    "settings.autostart"
} else {
    "settings.autostart_linux"
};
pub(in crate::workspace) const START_MENU_TITLE: &str = if cfg!(windows) {
    "settings.start_menu"
} else {
    "settings.start_menu_linux"
};

/// `row`, dimmed in a portable copy.
fn unless_portable(row: AnyElement) -> AnyElement {
    needs(!crate::paths::is_portable(), row)
}

/// A number the dock draws by, as a slider with its value beside it (#dock-sliders). The dock
/// watches the settings store, so every move of the knob reaches it: the glass grows, the gap
/// widens or the glass turns more solid under the pointer, while it is still held.
fn dock_slider(
    id: &'static str,
    title: &'static str,
    (min, max, step): (u16, u16, u16),
    value: u16,
    label: String,
    dragging: std::rc::Rc<std::cell::Cell<bool>>,
    on_change: std::rc::Rc<dyn Fn(u16, &mut App)>,
) -> AnyElement {
    let value = value.clamp(min, max);
    let span = f32::from(max - min);
    let fraction = if span > 0.0 {
        f32::from(value - min) / span
    } else {
        0.0
    };
    let (lo, hi, by) = (f32::from(min), f32::from(max), f32::from(step.max(1)));
    let slide = std::rc::Rc::clone(&on_change);
    let track = crate::slider::slider(
        fraction,
        dragging,
        std::rc::Rc::new(move |fraction: f32, _: &mut gpui::Window, cx: &mut App| {
            let raw = lo + fraction * (hi - lo);
            let stepped = ((raw - lo) / by).round() * by + lo;
            let value = stepped.clamp(lo, hi) as u16;
            // The dock's own line (`dock: work …`) says whether the setting reached it; this one
            // says whether the move reached the setting.
            log::info!("settings: slider {id} -> {value}");
            slide(value, cx);
        }),
    )
    .w(crate::theme::scaled_px(240.))
    .max_w_full();
    // A tab stop of its own: Left and Right move it by `step`, Home and End to either end.
    let keys = std::rc::Rc::clone(&on_change);
    let step = step.max(1);
    let slider = div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .a11y(gpui::Role::Slider, t!(title).into_owned())
        .when(crate::a11y::active(), |d| d.aria_value(value.to_string()))
        .key_stop()
        .rounded(crate::theme::r_8())
        .on_key_down(move |event: &gpui::KeyDownEvent, _, cx| {
            if event.keystroke.modifiers.modified() {
                return;
            }
            let to = match event.keystroke.key.as_str() {
                "left" | "down" => value.saturating_sub(step).max(min),
                "right" | "up" => value.saturating_add(step).min(max),
                "home" => min,
                "end" => max,
                _ => return,
            };
            cx.stop_propagation();
            keys(to, cx);
        })
        .child(track);
    div()
        .flex()
        .items_center()
        .gap(crate::theme::s_12())
        .child(slider)
        .child(
            div()
                .w(crate::theme::width_for_text(56.))
                .text_size(crate::theme::fs_12())
                .text_color(crate::theme::text_muted())
                .child(label),
        )
        .into_any_element()
}

pub(super) fn autostart(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    unless_portable(card(
        Icon::Bolt,
        t!(AUTOSTART_TITLE),
        Some(t!("settings.autostart_desc")),
        switch("autostart", p.s.autostart, |st| {
            st.autostart = !st.autostart;
        }),
    ))
}

/// The dock: a floating bar of the taskbar's pins and the open windows, above the taskbar, which
/// it leaves exactly as it is (`dock.rs`). Shown or closed as soon as the switch is turned.
pub(super) fn dock(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::Window,
        t!("settings.dock"),
        Some(t!("settings.dock_desc")),
        switch("dock", p.s.dock_on, |st| {
            st.dock_on = !st.dock_on;
        }),
    )
}

/// Where the dock stands: the middle, as it always has, or against one of the edges.
pub(super) fn dock_place(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::WindowStart,
        t!("settings.dock_place"),
        Some(t!("settings.dock_place_desc")),
        choice_with(
            "dock-place",
            &[
                (DockPlace::Center, t!("settings.dock_place_center")),
                (DockPlace::Start, t!("settings.dock_place_start")),
                (DockPlace::End, t!("settings.dock_place_end")),
            ],
            p.s.dock_place,
            |place: DockPlace, cx: &mut App| {
                set(cx, &move |st: &mut Settings| st.dock_place = place)
            },
            None,
            p.ui,
        ),
    )
}

/// The glass's height, design pixels.
pub(super) fn dock_height(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::WindowStart,
        t!("settings.dock_height"),
        Some(t!("settings.dock_height_desc")),
        dock_slider(
            "dock-height",
            "settings.dock_height",
            (40, 96, 2),
            p.s.dock_height,
            format!("{}", p.s.dock_height),
            p.panel.slider_drag("dock-height"),
            std::rc::Rc::new(|height: u16, cx: &mut App| {
                set(cx, &move |st: &mut Settings| st.dock_height = height)
            }),
        ),
    )
}

/// How far above the work area's bottom edge the glass stands: the gap over the taskbar.
pub(super) fn dock_gap(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::WindowStart,
        t!("settings.dock_gap"),
        Some(t!("settings.dock_gap_desc")),
        dock_slider(
            "dock-gap",
            "settings.dock_gap",
            (0, 32, 1),
            p.s.dock_gap,
            format!("{}", p.s.dock_gap),
            p.panel.slider_drag("dock-gap"),
            std::rc::Rc::new(|gap: u16, cx: &mut App| {
                set(cx, &move |st: &mut Settings| st.dock_gap = gap)
            }),
        ),
    )
}

/// The glass's width, design pixels; the first choice is as wide as the row it holds.
pub(super) fn dock_width(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::WindowStart,
        t!("settings.dock_width"),
        Some(t!("settings.dock_width_desc")),
        dock_slider(
            "dock-width",
            "settings.dock_width",
            (0, 900, 10),
            p.s.dock_width,
            if p.s.dock_width == 0 {
                t!("settings.dock_width_auto").into_owned()
            } else {
                format!("{}", p.s.dock_width)
            },
            p.panel.slider_drag("dock-width"),
            std::rc::Rc::new(|width: u16, cx: &mut App| {
                set(cx, &move |st: &mut Settings| st.dock_width = width)
            }),
        ),
    )
}

/// The bar fills the screen: the apps in the middle, the clock at the right, the rest at the left.
pub(super) fn dock_full(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::WindowStart,
        t!("settings.dock_full"),
        Some(t!("settings.dock_full_desc")),
        switch("dock-full", p.s.dock_full_width, |st: &mut Settings| {
            st.dock_full_width = !st.dock_full_width;
        }),
    )
}

/// The clock beside the icons: on puts it at the end of the row, off takes it out.
pub(super) fn dock_clock(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::WindowStart,
        t!("settings.dock_clock"),
        Some(t!("settings.dock_clock_desc")),
        switch("dock-clock", p.s.dock_clock, |st: &mut Settings| {
            st.dock_clock = !st.dock_clock;
        }),
    )
}

/// The ids of the two buttons that move a line of the row, by the line's place: the list is at
/// most as long as the slots the dock has, so a table of them is enough and every id is fixed.
const MOVE_IDS: [(&str, &str); 16] = [
    ("dock-up-0", "dock-down-0"),
    ("dock-up-1", "dock-down-1"),
    ("dock-up-2", "dock-down-2"),
    ("dock-up-3", "dock-down-3"),
    ("dock-up-4", "dock-down-4"),
    ("dock-up-5", "dock-down-5"),
    ("dock-up-6", "dock-down-6"),
    ("dock-up-7", "dock-down-7"),
    ("dock-up-8", "dock-down-8"),
    ("dock-up-9", "dock-down-9"),
    ("dock-up-10", "dock-down-10"),
    ("dock-up-11", "dock-down-11"),
    ("dock-up-12", "dock-down-12"),
    ("dock-up-13", "dock-down-13"),
    ("dock-up-14", "dock-down-14"),
    ("dock-up-15", "dock-down-15"),
];

/// The dock's row, line by line: every slot the row can hold, whether it is shown, and the two
/// buttons that move it. The row is a list of entries in the settings (`DockEntry`), so a slot
/// added to the dock is here at once — hidden or shown, moved up or down — with nothing of its own
/// to add.
pub(super) fn dock_row(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let row = p.s.dock_row();
    let mut lines: Vec<AnyElement> = Vec::with_capacity(row.len());
    for (ix, entry) in row.iter().enumerate() {
        let slot = entry.slot;
        let shown = entry.shown;
        let (up, down) = MOVE_IDS[ix.min(MOVE_IDS.len() - 1)];
        let name = t!(slot.label()).to_string();
        lines.push(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(div().flex_1().min_w_0().child(name))
                .child(switch(slot.theme_id(), shown, move |st: &mut Settings| {
                    let mut row = st.dock_row();
                    if let Some(entry) = row.iter_mut().find(|entry| entry.slot == slot) {
                        entry.shown = !entry.shown;
                    }
                    st.dock_entries = row;
                }))
                .child(text_button(
                    up,
                    "\u{2191}",
                    cx.listener(move |_: &mut SettingsPanel, _: &ClickEvent, _window, cx| {
                        move_dock_entry(cx, ix, -1);
                    }),
                ))
                .child(text_button(
                    down,
                    "\u{2193}",
                    cx.listener(move |_: &mut SettingsPanel, _: &ClickEvent, _window, cx| {
                        move_dock_entry(cx, ix, 1);
                    }),
                ))
                .into_any_element(),
        );
    }
    card(
        Icon::WindowStart,
        t!("settings.dock_row"),
        Some(t!("settings.dock_row_desc")),
        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .children(lines)
            .into_any_element(),
    )
}

/// Moves a line of the dock's row up (`delta` -1) or down (`+1`): the row is written back as a
/// list, so the order is the user's from then on.
fn move_dock_entry(cx: &mut Context<SettingsPanel>, ix: usize, delta: i32) {
    set(cx, &move |st: &mut Settings| {
        let mut row = st.dock_row();
        if row.is_empty() {
            return;
        }
        let to = (ix as i32 + delta).clamp(0, row.len() as i32 - 1) as usize;
        if to != ix {
            row.swap(ix, to);
        }
        st.dock_entries = row;
    });
}

/// The Start button at the start of the row and the power button at its end.
pub(super) fn dock_start(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::WindowStart,
        t!("settings.dock_start"),
        Some(t!("settings.dock_start_desc")),
        switch("dock-start", p.s.dock_start, |st: &mut Settings| {
            st.dock_start = !st.dock_start;
        }),
    )
}

/// What the Start button opens: Atheer's own menu, in one of the shapes it is drawn in. One
/// shape so far (the page); the others join this list as they are built.
pub(super) fn start_menu_shape(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::WindowStart,
        t!("settings.start_menu_shape"),
        Some(t!("settings.start_menu_shape_desc")),
        choice_with(
            "start-menu-shape",
            &[
                (StartMenuShape::Page, t!("settings.start_menu_shape_page")),
                (
                    StartMenuShape::Columns,
                    t!("settings.start_menu_shape_columns"),
                ),
                (StartMenuShape::Ring, t!("settings.start_menu_shape_ring")),
            ],
            p.s.start_menu_shape,
            |shape: StartMenuShape, cx: &mut App| {
                set(cx, &move |st: &mut Settings| st.start_menu_shape = shape)
            },
            None,
            p.ui,
        ),
    )
}

/// What the dock's bar is made of.
pub(super) fn dock_split(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::WindowStart,
        t!("settings.dock_split"),
        Some(t!("settings.dock_split_desc")),
        choice_with(
            "dock-split",
            &[
                (DockSplit::One, t!("settings.dock_split_one")),
                (DockSplit::Three, t!("settings.dock_split_three")),
            ],
            p.s.dock_split,
            |split: DockSplit, cx: &mut App| {
                set(cx, &move |st: &mut Settings| st.dock_split = split)
            },
            None,
            p.ui,
        ),
    )
}

/// Which dock: Atheer's own bar, or the Windows taskbar on its own. It is the same switch as the
/// dock's own (`Settings::dock_on`) — picked here in the words of what the choice means, and the
/// dock opens or closes the moment it is picked (`follow_settings`), not on the next start.
pub(super) fn dock_kind(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::WindowStart,
        t!("settings.dock_kind"),
        Some(t!("settings.dock_kind_desc")),
        choice_with(
            "dock-kind",
            &[
                (true, t!("settings.dock_kind_atheer")),
                (false, t!("settings.dock_kind_taskbar")),
            ],
            p.s.dock_on,
            |on: bool, cx: &mut App| set(cx, &move |st: &mut Settings| st.dock_on = on),
            None,
            p.ui,
        ),
    )
}

/// How solid that glass is.
pub(super) fn dock_opacity(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::WindowStart,
        t!("settings.dock_opacity"),
        Some(t!("settings.dock_opacity_desc")),
        dock_slider(
            "dock-opacity",
            "settings.dock_opacity",
            (20, 100, 5),
            u16::from(p.s.dock_opacity),
            format!("{}%", p.s.dock_opacity),
            p.panel.slider_drag("dock-opacity"),
            std::rc::Rc::new(|opacity: u16, cx: &mut App| {
                set(cx, &move |st: &mut Settings| {
                    st.dock_opacity = opacity as u8
                })
            }),
        ),
    )
}

/// How round the glass's corners are.
pub(super) fn dock_radius(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::WindowStart,
        t!("settings.dock_radius"),
        Some(t!("settings.dock_radius_desc")),
        dock_slider(
            "dock-radius",
            "settings.dock_radius",
            (0, 40, 2),
            p.s.dock_radius,
            format!("{}", p.s.dock_radius),
            p.panel.slider_drag("dock-radius"),
            std::rc::Rc::new(|radius: u16, cx: &mut App| {
                set(cx, &move |st: &mut Settings| st.dock_radius = radius)
            }),
        ),
    )
}

/// How strongly an icon grows under the pointer: off, or one of three strengths.
pub(super) fn dock_magnify(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    // A file written while this was a slider can hold any number: the nearest strength is the one
    // the row shows, and picking one of the four writes it back.
    let current = match p.s.dock_magnify {
        0 => 0,
        1..=120 => 100,
        121..=175 => 150,
        _ => 200,
    };
    card(
        Icon::WindowStart,
        t!("settings.dock_magnify"),
        Some(t!("settings.dock_magnify_desc")),
        choice_with(
            "dock-magnify",
            &[
                (0u16, t!("settings.dock_magnify_off")),
                (100u16, t!("settings.dock_magnify_100")),
                (150u16, t!("settings.dock_magnify_150")),
                (200u16, t!("settings.dock_magnify_200")),
            ],
            current,
            |percent: u16, cx: &mut App| {
                set(cx, &move |st: &mut Settings| st.dock_magnify = percent)
            },
            None,
            p.ui,
        ),
    )
}

pub(super) fn tray_icon(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::Tray,
        t!("settings.tray"),
        // A desktop with no place for the icon says so, instead of a switch that shows nothing.
        (p.s.tray_icon && !crate::platform::tray::available()).then(|| t!("settings.tray_missing")),
        switch("tray-icon", p.s.tray_icon, |st| {
            st.tray_icon = !st.tray_icon;
        }),
    )
}

pub(super) fn keep_running(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    // Run as administrator or another account alone, this copy never stays in the background
    // (#1118): said, so the switch doesn't seem to do nothing.
    let alone = cx.has_global::<crate::explorer::AdminAlone>();
    card(
        Icon::Power,
        t!("settings.keep_running"),
        // Said before it happens, while it would (#34).
        Some(if alone {
            t!("settings.keep_running_alone")
        } else if p.s.folders_open_in_atheer() {
            t!("settings.keep_running_takeover")
        } else {
            t!("settings.keep_running_desc")
        }),
        // The integration switches show off while this is off, and keep what they were: they are
        // on again, as chosen, when it is back on (#2233).
        switch("keep-running", p.s.keep_running, |st| {
            st.keep_running = !st.keep_running;
        }),
    )
}

/// Where a new window opens. Home is left out while it is off (`home`): the user folder opens
/// instead ([`start_shown`]).
pub(super) fn start_options(home: bool) -> Vec<(StartLocation, Cow<'static, str>)> {
    let mut options = vec![
        (StartLocation::Home, t!("settings.start_home")),
        (StartLocation::LastFolder, t!("settings.start_last")),
        (StartLocation::LastSession, t!("settings.start_session")),
        (StartLocation::Folder, t!("settings.chosen_folder")),
    ];
    if home {
        // The drives list This PC shows: named as File Explorer names it, since that is what the
        // option opens (#878).
        options.insert(0, (StartLocation::HomePage, t!("settings.start_this_pc")));
    }
    options
}

/// The one of [`start_options`] in use. What was chosen stays stored, for when Home is back on.
pub(super) fn start_shown(s: &Settings) -> StartLocation {
    match s.start_location {
        StartLocation::HomePage if !s.home_on() => StartLocation::Home,
        start => start,
    }
}

pub(super) fn start_location(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::WindowStart,
        t!("settings.start"),
        None,
        choice_with(
            "start",
            &start_options(p.s.home_on()),
            start_shown(p.s),
            unless_folder(
                (StartLocation::Folder, p.s.start_folder.is_some()),
                Browse::StartFolder,
                |st, v| st.start_location = v,
                p.ui,
            ),
            None,
            p.ui,
        ),
    )
}

/// Picking an option of a dropdown whose `folder` is "a folder of your choice": it applies like
/// any other once a folder was chosen before (`known`), else it asks for one first, and changes
/// nothing when none is chosen ([`Browse`] sets both).
pub(super) fn unless_folder<T: Copy + PartialEq + 'static>(
    (folder, known): (T, bool),
    ask: Browse,
    apply: impl Fn(&mut Settings, T) + Clone + 'static,
    ui: &Ui,
) -> impl Fn(T, &mut App) + Clone + 'static {
    let view = ui.view.clone();
    move |value, cx| {
        if value == folder && !known {
            // Picked with the keyboard, the page is being updated right now.
            let view = view.clone();
            cx.defer(move |cx| {
                let _ = view.update(cx, |_, cx| cx.emit(SettingsEvent::Browse(ask)));
            });
            return;
        }
        let apply = apply.clone();
        set(cx, move |st| apply(st, value));
    }
}

/// The line under such a dropdown: the folder, and Browse to choose another.
pub(super) fn folder_row(
    id: &'static str,
    folder: Option<&Path>,
    ask: Browse,
    cx: &Context<SettingsPanel>,
) -> AnyElement {
    sub_row_with(
        t!("settings.folder_to_open"),
        folder.map(|f| Cow::Owned(atheer_core::path::shown_text(f))),
        text_button(
            id,
            t!("settings.browse"),
            cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(SettingsEvent::Browse(ask))),
        ),
    )
}

pub(super) fn start_folder(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    folder_row(
        "start-folder",
        p.s.start_folder.as_deref(),
        Browse::StartFolder,
        cx,
    )
}

pub(super) fn single_window(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::Window,
        t!("settings.single_window"),
        Some(t!("settings.single_window_desc")),
        switch("single-window", p.s.single_window, |st| {
            st.single_window = !st.single_window;
        }),
    )
}

/// The dock may put the taskbar aside while it runs, and put it back after (`crate::dock_taskbar`).
/// Windows only, like the taskbar itself.
pub(super) fn dock_taskbar_custom(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::WindowStart,
        t!("settings.dock_taskbar_custom"),
        Some(t!("settings.dock_taskbar_custom_desc")),
        switch_disabled(
            "dock-taskbar-custom",
            p.s.dock_taskbar_custom,
            |st| st.dock_taskbar_custom = !st.dock_taskbar_custom,
            // Nothing for the taskbar to get out of the way of while the dock is off.
            !p.s.dock_on,
        ),
    )
}

/// While the dock runs, the taskbar is taken off the screen altogether, not only told to hide.
pub(super) fn dock_taskbar_hidden(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::EyeOff,
        t!("settings.dock_hide_taskbar"),
        Some(t!("settings.dock_hide_taskbar_desc")),
        switch_disabled(
            "dock-hide-taskbar",
            p.s.dock_hide_taskbar,
            |st| st.dock_hide_taskbar = !st.dock_hide_taskbar,
            !p.s.dock_on,
        ),
    )
}

/// "Open folders in Atheer". While it is on but programs running as administrator still open File
/// Explorer (the approval to register Atheer for them was declined, or the setting was on before
/// Atheer asked), a line under it says so, with "Fix" to ask again (#451, #629).
pub(super) fn takeover(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    // Off, with its choice kept, while Atheer doesn't stay in the background (#2233): it can't
    // answer then, so nothing is registered, and the lines below have nothing to say. Turned on
    // there it keeps Atheer running too, and says so first (#2542).
    // A portable copy never opens folders in Atheer, whatever its settings file says (one copied
    // from a copy that wasn't portable may say on): shown off, so the dimmed switch never looks
    // on with no way to turn it off.
    let portable = crate::paths::is_portable();
    let active = p.s.folders_open_in_atheer() && !portable;
    let row = card(
        Icon::Folder,
        t!("settings.takeover"),
        Some(if p.s.keep_running {
            t!("settings.takeover_desc")
        } else {
            t!("settings.also_keeps_running")
        }),
        switch("takeover", active, |st| {
            st.open_folders(!st.folders_open_in_atheer());
        }),
    );
    unless_portable(icon_line(
        admin_line(row, active, cx),
        active && p.panel.direct_launch,
    ))
}

/// `row` with the line about the taskbar's File Explorer icon under it, where Windows sends that
/// icon straight to File Explorer so the setting can't take it over (#1281). Text only: Windows
/// lets a program pin itself to the taskbar only by the user's own hand.
fn icon_line(row: AnyElement, shown: bool) -> AnyElement {
    if !shown {
        return row;
    }
    div()
        .flex()
        .flex_col()
        .child(row)
        .child(
            div()
                .debug_selector(|| "takeover-icon-note".to_owned())
                .child(sub_row(
                    t!("settings.takeover_icon"),
                    div().into_any_element(),
                )),
        )
        .into_any_element()
}

/// `row` with the line about programs running as administrator under it, while it applies.
fn admin_line(row: AnyElement, on: bool, cx: &App) -> AnyElement {
    let status = crate::platform::takeover::admin_programs_status(cx);
    if !status.shows_line(on) {
        return row;
    }
    let fix = crate::components::Button::new(
        "takeover-admin-fix",
        t!("settings.takeover_admin_fix").to_string(),
    )
    .uac_shield()
    .in_row()
    .key_stop()
    .disabled(status.busy)
    .on_click(|_, _, cx| crate::platform::takeover::fix_admin_programs(cx))
    .into_any_element();
    div()
        .flex()
        .flex_col()
        .child(row)
        .child(sub_row(t!("settings.takeover_admin"), fix))
        .into_any_element()
}

/// Win+E too: a line of "Open folders in Atheer", which it turns on.
pub(super) fn win_e(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    unless_portable(sub_row_with(
        t!("settings.win_e"),
        Some(if p.s.keep_running {
            t!("settings.win_e_desc")
        } else {
            t!("settings.also_keeps_running")
        }),
        // Off while Atheer doesn't open folders, whatever was chosen before: it does nothing then
        // (#34). The choice is kept for when folders open in Atheer again.
        switch(
            "win-e",
            p.s.win_e_opens_atheer_now() && !crate::paths::is_portable(),
            |st| {
                let on = !st.win_e_opens_atheer_now();
                st.win_e_opens_atheer = on;
                // Only means something while Atheer opens folders.
                if on {
                    st.open_folders(true);
                }
            },
        ),
    ))
}

/// The Start menu shortcut; not shown for an installed copy, whose installer made one.
pub(super) fn start_menu(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    unless_portable(card(
        Icon::WindowStart,
        t!(START_MENU_TITLE),
        None,
        switch("start-menu", p.s.start_menu, |st| {
            st.start_menu = !st.start_menu;
            st.start_menu_offered = true;
        }),
    ))
}
