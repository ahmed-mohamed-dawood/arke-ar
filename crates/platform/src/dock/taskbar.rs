// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! **A stand-in for the type checker, not for the product.** See `system.rs`; this is the
//! taskbar half of the same idea.
#![allow(dead_code)]

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub autohide: bool,
    pub always_on_top: bool,
    pub hidden: bool,
}

pub fn state() -> Option<State> {
    None
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    pub took: bool,
    pub flags: isize,
    pub error: u32,
}

pub fn set_window(hwnd: isize) {
    let _ = hwnd;
}
pub fn set_autohide(autohide: bool, always_on_top: bool) -> Answer {
    let _ = (autohide, always_on_top);
    Answer::default()
}
pub fn set_hidden(hidden: bool) -> bool {
    false
}
pub fn restore(state: State) {}
