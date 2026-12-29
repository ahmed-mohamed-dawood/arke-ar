// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! **A stand-in for the type checker, not for the product.** The dock's real system layer is
//! `crate::windows::dock::system`, which only exists on Windows; this file has the same names and
//! the same signatures and answers with nothing.
//!
//! It exists so that the dock's `cfg(windows)` code in `atheer-app` — a window, a taskbar and a
//! strip of the screen — is type-checked on every system instead of only on Windows. Build with
//! the `dock-typecheck` feature to use it:
//!
//! ```text
//! cargo check -p atheer-app --features dock-typecheck
//! ```
//!
//! Nothing here runs in a real build: without the feature this module is not compiled at all, and
//! on Windows the real layer is used whatever the feature says.
#![allow(dead_code, unused_variables)]

use std::path::Path;

use atheer_core::thumbs::Thumbnail;

use super::hit::Part;
use super::layout::Rect;
use super::model::{Pinned, Running};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Note {
    PosChanged,
    StateChanged,
    Fullscreen,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub monitor: Rect,
    pub work: Rect,
    pub scale: f32,
}

pub fn appbar_events() -> flume::Receiver<Note> {
    flume::bounded(1).1
}
pub fn register(hwnd: isize) -> bool {
    false
}
pub fn release(hwnd: isize) -> bool {
    false
}
pub fn reserve(hwnd: isize, rect: Rect) -> Option<Rect> {
    None
}
pub fn activate(hwnd: isize) {}
pub fn aumid(window: isize) -> Option<String> {
    None
}

pub fn window_icon(window: isize, aumid: Option<&str>, px: u32) -> Option<Thumbnail> {
    None
}
pub fn covering(glass: Rect, own: isize) -> bool {
    false
}
pub fn launch(target: &Path, shortcut: Option<&Path>) -> bool {
    false
}
pub fn minimize(hwnd: isize) {}
pub fn close(hwnd: isize) {}
pub fn running() -> Vec<Running> {
    Vec::new()
}
pub fn set_region(hwnd: isize, parts: &[Part]) {}
pub fn adopt(hwnd: isize) -> bool {
    false
}
pub fn layout_events() -> flume::Receiver<()> {
    flume::bounded(1).1
}
pub fn place(hwnd: isize, client: Rect) -> bool {
    false
}
pub fn raise(hwnd: isize) {}
pub fn frameless(hwnd: isize) -> bool {
    false
}
pub fn run(program: &str, args: &str) -> bool {
    false
}
pub fn window_rect(hwnd: isize) -> Option<Rect> {
    None
}
pub fn set_visible(hwnd: isize, visible: bool) {}
pub fn pinned() -> Vec<Pinned> {
    Vec::new()
}
pub fn window_shot(hwnd: isize, max_w: u32, max_h: u32) -> Option<Thumbnail> {
    None
}
pub fn screen(hwnd: isize) -> Option<Screen> {
    None
}
pub fn screen_primary(hwnd: isize) -> Option<Screen> {
    screen(hwnd)
}
pub fn window_client(hwnd: isize) -> Option<Rect> {
    None
}
pub fn pointer() -> Option<(i32, i32)> {
    None
}
pub fn foreground() -> Option<isize> {
    None
}
pub fn icon(exe: &Path, icon: Option<&(std::path::PathBuf, i32)>, px: u32) -> Option<Thumbnail> {
    None
}
pub fn is_generic(picture: &Thumbnail, exe: &Path, px: u32) -> bool {
    false
}
