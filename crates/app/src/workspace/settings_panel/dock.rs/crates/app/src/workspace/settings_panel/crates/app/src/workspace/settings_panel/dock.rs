// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The rows about the dock and the taskbar it stands on (`crate::dock_taskbar`): whether the dock
//! may move the Windows taskbar out of its way while it runs, and whether it takes it off the
//! screen altogether. Both are Windows only, so the rows are shown there and nowhere else.

use gpui::{AnyElement, Context};
use rust_i18n::t;

use super::rows::{card, switch};
use super::{Page, SettingsPanel};
use crate::assets::Icon;

/// The dock may put the taskbar aside while it runs, and put it back after.
pub(super) fn taskbar_custom(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::WindowStart,
        t!("settings.dock_taskbar_custom"),
        Some(t!("settings.dock_taskbar_custom_desc")),
        switch("dock-taskbar-custom", p.s.dock_taskbar_custom, |st| {
            st.dock_taskbar_custom = !st.dock_taskbar_custom
        }),
    )
}

/// While the dock runs, the taskbar is taken off the screen, not only told to hide itself.
pub(super) fn taskbar_hidden(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::EyeOff,
        t!("settings.dock_hide_taskbar"),
        Some(t!("settings.dock_hide_taskbar_desc")),
        switch("dock-hide-taskbar", p.s.dock_hide_taskbar, |st| {
            st.dock_hide_taskbar = !st.dock_hide_taskbar
        }),
    )
}
