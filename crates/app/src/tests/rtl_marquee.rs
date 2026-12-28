// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Right to left the icon grid starts at the right edge, so a marquee has to take the tiles drawn
//! under it there, not the mirror of them: a box over the right-hand tiles took the left-hand ones.
//! The List view's columns are a row too, and take the same care. The arrow keys follow the tiles
//! the same way: Left and Right, and Shift with them, take the side they point at.

use arke_ui::direction::{LayoutDirection, set_layout_direction};
use gpui::{Bounds, Modifiers, MouseButton, Pixels, Point, point, px};

use super::*;
use crate::explorer::ViewMode;
use crate::settings::SettingsStore;

const NAMES: [&str; 6] = ["a.txt", "b.txt", "c.txt", "d.txt", "e.txt", "f.txt"];

fn drawn(cx: &mut VisualTestContext, selector: &'static str) -> Bounds<Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} not drawn"))
}

fn change_settings(cx: &mut VisualTestContext, f: impl FnOnce(&mut crate::settings::Settings)) {
    cx.update(|_, cx| SettingsStore::global(cx).update(cx, |s, cx| s.update(f, cx)));
    cx.run_until_parked();
}

/// Lays the window out again, as the direction is read while a style is resolved.
fn refresh(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
}

fn set_direction(rtl: bool) {
    set_layout_direction(if rtl {
        LayoutDirection::Rtl
    } else {
        LayoutDirection::Ltr
    });
}

/// A wide window on a folder of six files in the icon grid, running the way `rtl` says.
fn open_grid(cx: &mut TestAppContext, rtl: bool) -> (Entity<Explorer>, &mut VisualTestContext) {
    let fs = FakeFs::new();
    let modified = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    fs.insert_dir(
        r"C:\r",
        NAMES
            .iter()
            .map(|n| Entry::new(*n, EntryKind::File, 1, Some(modified), 0))
            .collect(),
    );
    let (ws, cx) = setup_workspace_with(cx, fs, Arc::default(), r"C:\r");
    let view = ws.update(cx, |ws, _| ws.active_view().clone());
    wait_until(cx, &view, "load", loaded(r"C:\r"));
    cx.simulate_resize(gpui::size(px(1400.), px(800.)));
    change_settings(cx, |s| s.default_view = ViewMode::Icons);
    set_direction(rtl);
    refresh(cx);
    (view, cx)
}

/// A wide window on a folder of `count` files in the List view: its columns are a row, and it takes
/// more than one column to tell which way that row runs.
fn open_list(
    cx: &mut TestAppContext,
    rtl: bool,
    count: usize,
) -> (Entity<Explorer>, &mut VisualTestContext) {
    let fs = FakeFs::new();
    let modified = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let names: Vec<String> = (0..count).map(|i| format!("f{i:03}.txt")).collect();
    fs.insert_dir(
        r"C:\l",
        names
            .iter()
            .map(|n| Entry::new(n.as_str(), EntryKind::File, 1, Some(modified), 0))
            .collect(),
    );
    let (ws, cx) = setup_workspace_with(cx, fs, Arc::default(), r"C:\l");
    let view = ws.update(cx, |ws, _| ws.active_view().clone());
    wait_until(cx, &view, "load", loaded(r"C:\l"));
    cx.simulate_resize(gpui::size(px(1400.), px(800.)));
    change_settings(cx, |s| s.default_view = ViewMode::List);
    set_direction(rtl);
    refresh(cx);
    (view, cx)
}

/// The names of the tiles drawn inside `area` (window coordinates), in list order.
fn tiles_under(cx: &mut VisualTestContext, area: Bounds<Pixels>) -> Vec<String> {
    (0..NAMES.len())
        .filter(|ix| {
            let id: &'static str = Box::leak(format!("tile-{ix}").into_boxed_str());
            cx.debug_bounds(id).is_some_and(|tile| overlaps(tile, area))
        })
        .map(|ix| NAMES[ix].to_owned())
        .collect()
}

/// The names of the rows drawn inside `area`, in list order.
fn rows_under(cx: &mut VisualTestContext, area: Bounds<Pixels>, count: usize) -> Vec<String> {
    (0..count)
        .filter(|ix| {
            let id: &'static str = Box::leak(format!("row-{ix}").into_boxed_str());
            cx.debug_bounds(id).is_some_and(|row| overlaps(row, area))
        })
        .map(|ix| format!("f{ix:03}.txt"))
        .collect()
}

fn overlaps(drawn: Bounds<Pixels>, area: Bounds<Pixels>) -> bool {
    drawn.left() < area.right()
        && drawn.right() > area.left()
        && drawn.top() < area.bottom()
        && drawn.bottom() > area.top()
}

fn area_between(from: Point<Pixels>, to: Point<Pixels>) -> Bounds<Pixels> {
    Bounds::from_corners(
        point(from.x.min(to.x), from.y.min(to.y)),
        point(from.x.max(to.x), from.y.max(to.y)),
    )
}

/// Drags a box from the empty space under the grid up over its first tile, and checks that what
/// the box covers is what it selects.
fn drag_over_the_first_tile(view: &Entity<Explorer>, cx: &mut VisualTestContext) {
    let list = view.update(cx, |v, _| v.list_bounds_for_test());
    let first = drawn(cx, "tile-0");
    let from = point(first.center().x - px(5.), list.bottom() - px(20.));
    let to = point(first.center().x + px(5.), first.center().y);
    let under = tiles_under(cx, area_between(from, to));
    assert!(!under.is_empty(), "the box covers at least one tile");
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        point(from.x, from.y - px(40.)),
        Some(MouseButton::Left),
        Modifiers::none(),
    );
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        view.update(cx, |v, _| selected_names(v)),
        under,
        "the box selects the tiles it covers"
    );
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
}

/// Presses in the blank beside the columns and drags over the first row: the box takes the rows of
/// the column it covers, whichever end of the row that column is drawn at.
fn drag_over_the_first_row_of_the_list(
    view: &Entity<Explorer>,
    cx: &mut VisualTestContext,
    count: usize,
) {
    let list = view.update(cx, |v, _| v.list_bounds_for_test());
    let row = drawn(cx, "row-0");
    // The blank after the last column: past it to the right, or to the left running from the right.
    let blank = if arke_ui::direction::is_rtl() {
        list.left() + px(20.)
    } else {
        list.right() - px(20.)
    };
    let from = point(blank, row.center().y - px(4.));
    let to = point(row.center().x, row.center().y + px(4.));
    let under = rows_under(cx, area_between(from, to), count);
    assert!(!under.is_empty(), "the box covers at least one row");
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        point(from.x + px(2.), from.y),
        Some(MouseButton::Left),
        Modifiers::none(),
    );
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        view.update(cx, |v, _| selected_names(v)),
        under,
        "the box selects the rows it covers"
    );
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
}

/// The grid runs from the left, and a box over the first tile takes it.
#[gpui::test]
fn a_marquee_takes_the_tiles_under_it_left_to_right(cx: &mut TestAppContext) {
    let (view, cx) = open_grid(cx, false);
    let first = drawn(cx, "tile-0");
    let second = drawn(cx, "tile-1");
    assert!(
        first.center().x < second.center().x,
        "the grid starts at the left: {first:?} is not left of {second:?}"
    );
    drag_over_the_first_tile(&view, cx);
    set_direction(false);
}

/// The grid runs from the right, and a box over the first tile takes it: the tile drawn under the
/// pointer, not the one at the other end of the row.
#[gpui::test]
fn a_marquee_takes_the_tiles_under_it_right_to_left(cx: &mut TestAppContext) {
    let (view, cx) = open_grid(cx, true);
    let first = drawn(cx, "tile-0");
    let second = drawn(cx, "tile-1");
    assert!(
        first.center().x > second.center().x,
        "the grid starts at the right: {first:?} is not right of {second:?}"
    );
    drag_over_the_first_tile(&view, cx);
    set_direction(false);
}

/// The List view runs from the left, and a box over the first column takes its first row.
#[gpui::test]
fn a_marquee_in_the_list_takes_the_rows_under_it_left_to_right(cx: &mut TestAppContext) {
    let (view, cx) = open_list(cx, false, 40);
    drag_over_the_first_row_of_the_list(&view, cx, 40);
    set_direction(false);
}

/// The List view runs from the right there, and a box over the right-hand column takes its rows,
/// not those of the column drawn at the other end.
#[gpui::test]
fn a_marquee_in_the_list_takes_the_rows_under_it_right_to_left(cx: &mut TestAppContext) {
    let (view, cx) = open_list(cx, true, 40);
    let first = drawn(cx, "row-0");
    let list = view.update(cx, |v, _| v.list_bounds_for_test());
    assert!(
        first.center().x > list.center().x,
        "the first column is drawn on the right: {first:?} in {list:?}"
    );
    drag_over_the_first_row_of_the_list(&view, cx, 40);
    set_direction(false);
}

/// A wide window on `C:\c`, whose `sub` folder holds `count` files, in the column view: entering
/// `sub` leaves the level it came from beside the current column, and a folder opened without
/// entering one has none.
fn open_columns(
    cx: &mut TestAppContext,
    rtl: bool,
    count: usize,
    enter: bool,
) -> (Entity<Explorer>, &mut VisualTestContext) {
    let fs = FakeFs::new();
    let modified = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let names: Vec<String> = (0..count).map(|i| format!("f{i:03}.txt")).collect();
    fs.insert_dir(
        r"C:\c\sub",
        names
            .iter()
            .map(|n| Entry::new(n.as_str(), EntryKind::File, 1, Some(modified), 0))
            .collect(),
    );
    fs.insert_dir(
        r"C:\c",
        vec![Entry::new("sub", EntryKind::Dir, 0, Some(modified), 0)],
    );
    let (ws, cx) = setup_workspace_with(cx, fs, Arc::default(), r"C:\c");
    let view = ws.update(cx, |ws, _| ws.active_view().clone());
    wait_until(cx, &view, "load", loaded(r"C:\c"));
    cx.simulate_resize(gpui::size(px(1400.), px(800.)));
    change_settings(cx, |s| s.default_view = ViewMode::Columns);
    set_direction(rtl);
    refresh(cx);
    if enter {
        view.update(cx, |v, cx| {
            v.navigate(PathBuf::from(r"C:\c\sub"), NavKind::New, cx);
        });
        wait_until(cx, &view, "sub", loaded(r"C:\c\sub"));
        refresh(cx);
    }
    assert!(
        view.update(cx, |v, _| v.columns_active()),
        "the column view is on"
    );
    (view, cx)
}

/// The column view runs from the left, and a box in the current column takes its first row.
#[gpui::test]
fn a_marquee_in_the_column_view_takes_the_rows_under_it_left_to_right(cx: &mut TestAppContext) {
    let (view, cx) = open_columns(cx, false, 40, true);
    drag_over_the_first_row_of_the_list(&view, cx, 40);
    set_direction(false);
}

/// The column view runs from the right there: the level it came from is drawn to the right of the
/// current column, and the box takes the rows of the column under it.
#[gpui::test]
fn a_marquee_in_the_column_view_takes_the_rows_under_it_right_to_left(cx: &mut TestAppContext) {
    let (view, cx) = open_columns(cx, true, 40, true);
    let first = drawn(cx, "row-0");
    let list = view.update(cx, |v, _| v.list_bounds_for_test());
    assert!(
        first.center().x < list.center().x,
        "the current column is drawn on the left: {first:?} in {list:?}"
    );
    drag_over_the_first_row_of_the_list(&view, cx, 40);
    set_direction(false);
}

/// A folder opened without entering one has no levels beside it: the current column fills the list,
/// and the box over its first row still takes that row.
#[gpui::test]
fn a_marquee_in_the_column_view_takes_a_row_with_no_levels_right_to_left(cx: &mut TestAppContext) {
    let (view, cx) = open_columns(cx, true, 40, false);
    drag_over_the_first_row_of_the_list(&view, cx, 40);
    set_direction(false);
}

/// Left to right the row runs from the left, so Right takes the tile drawn to its right and
/// Shift+Right extends on into the row.
#[gpui::test]
fn the_arrows_take_the_tile_on_the_side_they_point_at_left_to_right(cx: &mut TestAppContext) {
    let (view, cx) = open_grid(cx, false);
    let first = drawn(cx, "tile-0");
    let second = drawn(cx, "tile-1");
    assert!(
        first.center().x < second.center().x,
        "the grid starts at the left: {first:?} is not left of {second:?}"
    );
    cx.simulate_click(first.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        view.update(cx, |v, _| selected_names(v)),
        ["a.txt"],
        "the click takes the first tile"
    );
    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    assert_eq!(
        view.update(cx, |v, _| selected_names(v)),
        ["b.txt"],
        "Right takes the tile drawn to its right"
    );
    cx.simulate_keystrokes("shift-right");
    cx.run_until_parked();
    assert_eq!(
        view.update(cx, |v, _| selected_names(v)),
        ["b.txt", "c.txt"],
        "Shift+Right extends on into the row"
    );
    set_direction(false);
}

/// Right to left the row runs from the right, so Right has nowhere to go from the first tile, Left
/// goes on into the row, and Shift+Left extends that way: it takes the tile drawn to the left, not
/// the one the key points away from.
#[gpui::test]
fn the_arrows_take_the_tile_on_the_side_they_point_at_right_to_left(cx: &mut TestAppContext) {
    let (view, cx) = open_grid(cx, true);
    let first = drawn(cx, "tile-0");
    let second = drawn(cx, "tile-1");
    assert!(
        first.center().x > second.center().x,
        "the grid starts at the right: {first:?} is not right of {second:?}"
    );
    cx.simulate_click(first.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        view.update(cx, |v, _| selected_names(v)),
        ["a.txt"],
        "the click takes the first tile"
    );
    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    assert_eq!(
        view.update(cx, |v, _| selected_names(v)),
        ["a.txt"],
        "Right stays at the first tile, drawn at the right edge"
    );
    cx.simulate_keystrokes("left");
    cx.run_until_parked();
    assert_eq!(
        view.update(cx, |v, _| selected_names(v)),
        ["b.txt"],
        "Left goes on into the row"
    );
    cx.simulate_keystrokes("shift-left");
    cx.run_until_parked();
    assert_eq!(
        view.update(cx, |v, _| selected_names(v)),
        ["b.txt", "c.txt"],
        "Shift+Left extends to the tile drawn left of it"
    );
    set_direction(false);
}
