// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Settings › Dock › the slots: one switch for every place the dock can draw.
//!
//! Turning a slot off leaves it in the order, with its own settings, and stops drawing it; turning
//! it back on returns it to the place the order already gives it. That is why the switch writes
//! [`Settings::dock_hidden`](crate::settings::Settings::dock_hidden) and never touches
//! `dock_order`: the order belongs to the theme and to the arrangement, the switch belongs to the
//! user.
//!
//! The words come from the widget catalogue (`assets/dock/widgets.json`), not from this file, so a
//! slot's name and description are written once.

use std::borrow::Cow;

use gpui::{AnyElement, Context};

use super::rows::{sub_row_with, switch};
use super::{Page, SettingsPanel};
use crate::settings::DockSlot;

/// One slot's row: its name and description from the catalogue, and the switch.
fn slot_row(p: &Page<'_>, _: &mut Context<SettingsPanel>, slot: DockSlot) -> AnyElement {
    let def = crate::dock_catalog::by_id(slot.id());
    let title = def
        .map(|def| def.title.clone())
        .unwrap_or_else(|| slot.id().to_owned());
    let hint = def.map(|def| def.hint.clone()).unwrap_or_default();
    let on = p.s.slot_shown(slot);
    sub_row_with(
        Cow::Owned(title),
        Some(Cow::Owned(hint)),
        switch(slot.id(), on, move |settings| {
            let now = settings.slot_shown(slot);
            settings.set_slot_shown(slot, !now);
        }),
    )
}

/// A row per slot, named after the slot, so the registry can list them one by one.
macro_rules! slot_rows {
    ($($name:ident => $slot:ident),* $(,)?) => {
        $(
            pub(super) fn $name(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
                slot_row(p, cx, DockSlot::$slot)
            }
        )*
    };
}

slot_rows! {
    apps => Apps,
    search => Search,
    start => Start,
    clock => Clock,
    network => Network,
    volume => Volume,
    language => Language,
    battery => Battery,
    cpu => Cpu,
}
