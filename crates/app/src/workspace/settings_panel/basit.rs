// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Settings › بسيط: what the local reader may do, and how careful it has to be about it.
//!
//! The page is the whole of بسيط's face now: there is no assistant beside it, no key and no
//! network, so everything it can be told is here — the mode it works in, whether a change may run
//! without its card, whether the bin may be offered, and whether it may read a file's contents.

use std::sync::Arc;

use atheer_smart_assist::plan::{ActionKind, BigReason, Confirmation, Plan};
use atheer_smart_assist::settings::{PermissionMode, Settings};
use atheer_ui::a11y::A11yExt as _;
use atheer_ui::components::button::Button;
use atheer_ui::components::checkbox::Checkbox;
use atheer_ui::components::segmented::segment;
use atheer_ui::components::switch::Switch;
use gpui::{AnyElement, App, Context, IntoElement, SharedString, div, prelude::*};
use rust_i18n::t;

use super::rows::{self, command_field, readable};
use super::{Page, SettingsPanel};
use crate::assets::Icon;
use crate::basit::BasitStore;
use crate::theme;

/// What بسيط is now: the words on the page's first card.
pub(super) fn header(_p: &Page<'_>, _cx: &mut Context<SettingsPanel>) -> AnyElement {
    rows::row_with(
        Icon::Basit,
        SharedString::from(t!("basit.title").into_owned()),
        Some(readable(t!("basit.what").into_owned())),
        None,
        div().into_any_element(),
    )
}

/// The box a sentence goes into, and the plan it came back with: the card the ticks are on.
pub(super) fn ask(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let store = BasitStore::global(cx);
    let (box_, plan, unknown, question, report, confirmed, no_folder, remembered, waiting) = {
        let read = store.read(cx);
        (
            read.ask.clone(),
            read.plan.clone(),
            read.unknown.clone(),
            read.question,
            read.report.clone(),
            read.confirmed,
            read.no_folder,
            read.last_folder.clone(),
            read.pending.clone(),
        )
    };
    // The settings are the open view, so they have no folder of their own: the last file tab's is
    // used instead, and with none anywhere the page says so.
    let open = p.open_folder(cx);
    let folder = crate::basit::folder_for(open, remembered.as_ref());
    let shelf =
        crate::shelf::ShelfStore::global_ref(cx).map_or(0, |shelf| shelf.shelf().items().len());
    // The entries the window is showing for that folder: the reader reads the sentence against
    // what the person sees, and nothing on this page reads the disk on the window's thread.
    // The tab on that folder, not the open view: while this page is drawn the settings are the
    // open view, and a view of its own has no listing.
    let (listed, chosen) = p.panel.workspace.upgrade().and_then(|workspace| {
        let workspace = workspace.read(cx);
        #[cfg(test)]
        {
            let seen: Vec<(Option<std::path::PathBuf>, usize)> = workspace
                .tab_views()
                .map(|view| {
                    let view = view.read(cx);
                    (
                        view.model.as_ref().map(|model| model.path.clone()),
                        view.model.as_ref().map_or(0, |model| model.entries.len()),
                    )
                })
                .collect();
            eprintln!("basit_page tabs: {seen:?} folder={folder:?}");
        }
        workspace.tab_views().find_map(|view| {
            let view = view.read(cx);
            let model = view.model.as_ref()?;
            if Some(model.path.as_path()) != folder.as_deref() {
                return None;
            }
            // What the person has picked in that folder, as the paths the page draws them at: a
            // sentence about «المحدد» is about these rows, and the reader is handed them with the
            // folder instead of having to guess which ones were meant.
            let picked: Vec<std::path::PathBuf> = view
                .selection
                .names()
                .filter_map(|name| {
                    model
                        .entries
                        .iter()
                        .find(|entry| entry.name.as_ref() == name.as_ref())
                        .map(|entry| model.path.join(entry.name.as_ref()))
                })
                .collect();
            Some((Arc::clone(&model.entries), picked))
        })
    });
    let understand = Button::new(
        SharedString::from("basit-understand"),
        t!("basit.understand").into_owned(),
    )
    .on_click({
        let box_ = box_.clone();
        let folder = folder.clone();
        let listed = listed.clone();
        let chosen = chosen.clone();
        move |_, _, cx| {
            let said = box_.read(cx).text().to_owned();
            let said = said.trim().to_owned();
            if said.is_empty() {
                return;
            }
            let Some(folder) = folder.as_deref() else {
                BasitStore::global(cx).update(cx, |store, cx| store.set_no_folder(cx));
                return;
            };
            BasitStore::global(cx)
                .update(cx, |store, _| store.remember_folder(folder.to_path_buf()));
            let entries = listed
                .as_deref()
                .map_or(&[][..], |entries| entries.as_slice());
            let chosen = chosen
                .as_deref()
                .map_or(&[][..], |chosen| chosen.as_slice());
            #[cfg(test)]
            eprintln!(
                "basit_page click: folder={folder:?} listed={} entries={:?}",
                listed.as_ref().map_or(usize::MAX, |entries| entries.len()),
                entries
                    .iter()
                    .map(|entry| (entry.name.to_string(), entry.is_dir_like()))
                    .collect::<Vec<_>>()
            );
            // A question that is waiting is answered first: the line typed is the answer to it
            // and not a new sentence. Cancelling drops it, and an order of its own («فضي الرف»)
            // replaces it; only an answer continues the sentence that asked.
            let waiting = BasitStore::global(cx).read(cx).pending.clone();
            if let Some(waiting) = waiting {
                match crate::basit_reader::reply(&said) {
                    crate::basit_reader::Reply::Cancel => {
                        BasitStore::global(cx).update(cx, |store, cx| store.cancel_pending(cx));
                        return;
                    }
                    crate::basit_reader::Reply::Answer => {
                        let answered = crate::basit::answer(&waiting, &said, shelf, entries);
                        BasitStore::global(cx).update(cx, |store, cx| match answered {
                            crate::basit_reader::Answered::Plan(plan) => {
                                store.pending = None;
                                store.set_plan(Some(plan), said.clone(), None, cx);
                            }
                            crate::basit_reader::Answered::Still(question) => {
                                store.pending = Some(crate::basit_reader::Pending {
                                    question,
                                    ..waiting.clone()
                                });
                                store.set_plan(None, said.clone(), Some(question), cx);
                            }
                        });
                        return;
                    }
                    crate::basit_reader::Reply::Order => {
                        BasitStore::global(cx).update(cx, |store, _| store.pending = None);
                    }
                }
            }
            let plan = crate::basit::read(&said, folder, shelf, entries, chosen);
            // A sentence that came back as no plan may still have been understood: the reader asks
            // which files, where to, or what name, and the page says that instead of «مش فاهم».
            let question = match plan {
                Some(_) => None,
                None => crate::basit::question(&said, folder, shelf, entries, chosen),
            };
            // The sentence is kept while the answer is on its way: the next line typed completes
            // it, so «انقل الصور» then «الصور» is one move and not two sentences.
            let pending = match plan {
                Some(_) => None,
                None => crate::basit::pending(&said, folder, shelf, entries, chosen),
            };
            BasitStore::global(cx).update(cx, |store, cx| {
                store.pending = pending;
                store.set_plan(plan, said, question, cx);
            });
        }
    });
    let mut body = div().flex().flex_col().gap(theme::s_8());
    // The folder the sentence will be read against, said before the box: a person should see what
    // بسيط is working on before typing, not after it answers.
    // A line is read out as well as drawn: a screen reader has no other way to hear what the page
    // says, and a page whose answers are only pixels answers nobody using one.
    let folder_line = match folder.as_ref() {
        Some(folder) => t!("basit.folder", folder = folder.display().to_string()).into_owned(),
        None => t!("basit.no_folder").into_owned(),
    };
    body = body.child(
        div()
            .id("basit-folder-line")
            .text_size(theme::fs_12())
            .text_color(theme::text_muted())
            .a11y_text_only({
                let line = folder_line.clone();
                move || line.clone()
            })
            .child(SharedString::from(folder_line)),
    );
    body = body.child(
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(theme::s_8())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(command_field((&box_, false))),
            )
            .child(understand),
    );
    if no_folder {
        // Not a sentence the reader did not understand: there was no folder to read it against.
        let line = t!("basit.no_folder").into_owned();
        body = body.child(
            div()
                .id("basit-no-folder")
                .text_size(theme::fs_12())
                .text_color(theme::text_muted())
                .a11y_text_only({
                    let line = line.clone();
                    move || line.clone()
                })
                .child(SharedString::from(line)),
        );
    } else if let Some(unknown) = unknown {
        // A sentence that asks for files and names none is one the reader understood and would not
        // pick a target for: the card asks the question the sentence left open ("which files?"),
        // and there is no plan under it to tick.
        // The question the sentence asked, in the page's own words: the reader understood it and
        // needs one answer (which files, where to, what name), so it is not «مش فاهم».
        let line = match question {
            Some(question) => question_line(question),
            None if atheer_smart_assist::registry::asks_which_files(&unknown) => {
                t!("basit.ask_which_files").into_owned()
            }
            None => t!("basit.not_understood", said = unknown).into_owned(),
        };
        body = body.child(
            div()
                .text_size(theme::fs_12())
                .text_color(theme::text_muted())
                .child(SharedString::from(line)),
        );
    }
    // A question that is waiting is said as its own line, with the way out beside it: a person
    // should see that بسيط is waiting for an answer, and be able to drop it, without typing
    // anything.
    if let Some(waiting) = waiting.clone() {
        let line = t!("basit.pending", what = question_line(waiting.question)).into_owned();
        body = body.child(
            div()
                .id("basit-pending")
                .text_size(theme::fs_12())
                .text_color(theme::text_muted())
                .a11y_text_only({
                    let line = line.clone();
                    move || line.clone()
                })
                .child(SharedString::from(line)),
        );
        let cancel = Button::new(
            SharedString::from("basit-pending-cancel"),
            t!("basit.pending_cancel").into_owned(),
        )
        .on_click(|_, _, cx| {
            BasitStore::global(cx).update(cx, |store, cx| store.cancel_pending(cx));
        });
        body = body.child(div().flex().justify_end().child(cancel));
    }
    // An empty shelf has nothing to empty: said in one line, with no card and no button. The
    // reader still reads the sentence, so this is the answer to «فضي الرف» and not a refusal.
    let empty_shelf = plan.as_ref().is_some_and(empties_an_empty_shelf);
    if empty_shelf {
        let line = t!("shelf.nothing_held").into_owned();
        body = body.child(
            div()
                .id("basit-empty-shelf")
                .text_size(theme::fs_12())
                .text_color(theme::text_muted())
                .a11y_text_only({
                    let line = line.clone();
                    move || line.clone()
                })
                .child(SharedString::from(line)),
        );
    }
    if let Some(plan) = plan.filter(|_| !empty_shelf) {
        let ticked = plan.items.iter().filter(|item| item.runnable()).count();
        body = body.child(plan_card(&plan, ticked, cx));
        // One button, and it runs what is ticked and nothing else: there is no "run all" here.
        if ticked > 0 {
            // Nothing runs from a plan that needs a confirmation until that confirmation is given:
            // the tick on a row says what to do, and this says the person knows what it does.
            let run = Button::new(
                SharedString::from("basit-run"),
                t!("basit.run").into_owned(),
            )
            .disabled(plan.needs_confirmation() && !confirmed)
            .on_click({
                let plan = plan.clone();
                let folder = folder.clone();
                move |_, window, cx| {
                    let Some(workspace) = workspace_of(window) else {
                        return;
                    };
                    // The page's own tab is a fresh pane: a row that navigates belongs to the
                    // tab the page was opened from.
                    let view = workspace.read(cx).page_pane();
                    // The rows that are the window's own work first: a paste goes through the
                    // explorer's own paste, and a redo through its undo history, so both land
                    // in the same places Ctrl+V and Ctrl+Y do.
                    for item in plan.runnable() {
                        if item.action.kind != ActionKind::RunCommand {
                            continue;
                        }
                        match item.action.name.as_deref() {
                            Some("paste") => {
                                if let Some(dest) = folder.clone() {
                                    view.update(cx, |explorer, cx| {
                                        explorer.paste_into(dest.clone(), cx)
                                    });
                                }
                            }
                            Some("redo") => view.update(cx, |explorer, cx| {
                                explorer.redo_file_op(&crate::explorer::RedoFileOp, window, cx)
                            }),
                            _ => {}
                        }
                    }
                    // The shelf is the window's own store, not a file operation: emptying it
                    // runs the sidebar's own command, so it lands exactly as its button does.
                    let mut shelf_rows = 0usize;
                    let mut handled = 0usize;
                    for item in plan.runnable() {
                        match item.action.kind {
                            ActionKind::ClearShelf => {
                                // The store's own clear, like the two rows under it: the page is
                                // drawn inside the workspace, so updating the workspace from here
                                // reads a window that is already on the stack.
                                let shelf = crate::shelf::ShelfStore::global(cx);
                                shelf.update(cx, |shelf, cx| shelf.clear(cx));
                                shelf_rows += 1;
                            }
                            ActionKind::AddToShelf => {
                                let path = item.action.path.clone();
                                let folder = path.is_dir();
                                let shelf = crate::shelf::ShelfStore::global(cx);
                                shelf.update(cx, |shelf, cx| {
                                    shelf.add([(path, folder)], cx);
                                });
                                shelf_rows += 1;
                            }
                            ActionKind::RemoveFromShelf => {
                                let path = item.action.path.clone();
                                let shelf = crate::shelf::ShelfStore::global(cx);
                                shelf.update(cx, |shelf, cx| shelf.remove(&path, cx));
                                shelf_rows += 1;
                            }
                            // A folder that opens is navigation, not a change to a file: it
                            // goes through the same navigate a double-click does.
                            ActionKind::OpenFolder => {
                                let path = item.action.path.clone();
                                view.update(cx, |explorer, cx| {
                                    explorer.navigate(path, atheer_core::history::NavKind::New, cx)
                                });
                                handled += 1;
                            }
                            // Back is history's, not the disk's: the same go-back Alt+Left is.
                            ActionKind::GoBack => {
                                view.update(cx, |explorer, cx| {
                                    explorer.go_back(&crate::explorer::GoBack, window, cx)
                                });
                                handled += 1;
                            }
                            // The system runs the verb, exactly as the context menu's own item
                            // would: the plan's `name` is the verb.
                            ActionKind::ShellVerb => {
                                let verb = item.action.name.clone().unwrap_or_default();
                                let path = item.action.path.clone();
                                let shell = view.read(cx).services.shell.clone();
                                let _ = crate::shell::run_menu_verb(
                                    shell.as_ref(),
                                    &[path],
                                    &verb,
                                    None,
                                );
                                handled += 1;
                            }
                            // The app's own command, by the id the card names: the same
                            // dispatch the command palette uses.
                            ActionKind::RunCommand => {
                                let name = item.action.name.clone().unwrap_or_default();
                                if let Some(command) = crate::commands::find(&name) {
                                    workspace.update(cx, |workspace, cx| {
                                        workspace.api_run(command, window, cx);
                                    });
                                    handled += 1;
                                }
                            }
                            _ => {}
                        }
                    }
                    let env = view.update(cx, |explorer, cx| explorer.job_env(true, cx));
                    let batch = crate::basit::batch_of(&plan);
                    let store = BasitStore::global(cx);
                    if shelf_rows > 0 || handled > 0 {
                        // The list it emptied is the whole plan: there is nothing left to tick.
                        store.update(cx, |store, cx| {
                            store.plan = None;
                            store.confirmed = false;
                            cx.notify();
                        });
                    }
                    if batch.ops.is_empty() {
                        // Said here and not from inside `run`: the store is being updated right
                        // now, and updating it again from there is the double borrow that hung
                        // the page.
                        if shelf_rows == 0 && handled == 0 {
                            store.update(cx, |store, cx| {
                                store.report = Some(t!("basit.nothing_ticked").into_owned());
                                cx.notify();
                            });
                        }
                        return;
                    }
                    store.update(cx, |_, cx| crate::basit::run(batch, env, cx));
                }
            });
            body = body.child(div().flex().justify_end().child(run));
            // The step of its own. It sits under the button in the tab order, so tabbing down to
            // the button never lands on it; it starts unticked, and every change to the batch or a
            // run puts it back to unticked. The button above is dead until it is ticked, so Enter
            // on it does nothing.
            if plan.needs_confirmation() {
                body = body.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(theme::s_4())
                        .child({
                            let reason = confirm_reason(&plan, ticked);
                            div()
                                .id("basit-confirm-line")
                                .text_size(theme::fs_12())
                                .text_color(theme::text_muted())
                                .a11y_text_only({
                                    let reason = reason.clone();
                                    move || reason.clone()
                                })
                                .child(SharedString::from(reason))
                        })
                        .child(
                            Checkbox::new(
                                SharedString::from("basit-confirm"),
                                t!("basit.confirm_box").into_owned(),
                                confirmed,
                            )
                            .on_toggle(
                                move |value, _window, cx: &mut App| {
                                    BasitStore::global(cx)
                                        .update(cx, |store, cx| store.confirm(value, cx));
                                },
                            ),
                        ),
                );
            }
        }
    }
    if let Some(report) = report {
        body = body.child(
            div()
                .text_size(theme::fs_12())
                .text_color(theme::text_muted())
                .child(SharedString::from(report)),
        );
    }
    rows::row_over(
        Icon::Basit,
        t!("basit.ask").into_owned(),
        Some(t!("basit.ask_note")),
        None,
        body.into_any_element(),
    )
}

/// The plan as the card shows it: one row each, a tick, and what it would do. Nothing runs from
/// here without a tick, and a refused row says why instead of offering one.
fn plan_card(plan: &Plan, ticked: usize, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let mut card = div()
        .id("basit-plan")
        .debug_selector(|| "basit-plan".to_owned())
        .flex()
        .flex_col()
        .gap(theme::s_4())
        .rounded(theme::r_8())
        .border_1()
        .border_color(theme::line())
        .p(theme::s_8())
        .child(
            div()
                .text_size(theme::fs_12())
                .text_color(theme::text_muted())
                .child(SharedString::from(plan.summary.clone())),
        );
    for (ix, item) in plan.items.iter().enumerate() {
        let on = item.selected;
        let line = SharedString::from(line_of(&item.action));
        if let Some(why) = &item.refused {
            // A row that cannot run says why, and offers no tick: a box that ticks and does
            // nothing is worse than a row that says no.
            card = card.child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme::s_8())
                    .child(
                        div()
                            .min_w_0()
                            .text_size(theme::fs_13())
                            .text_color(theme::text_muted())
                            .child(line),
                    )
                    .child(
                        div()
                            .text_size(theme::fs_12())
                            .text_color(theme::text_subtle())
                            .child(SharedString::from(why.clone())),
                    ),
            );
            continue;
        }
        card = card.child(
            Checkbox::new(SharedString::from(format!("basit-tick-{ix}")), line, on).on_toggle(
                move |value, _window, cx: &mut App| {
                    BasitStore::global(cx).update(cx, |store, cx| store.tick(ix, value, cx));
                },
            ),
        );
    }
    card.into_any_element()
}

/// The workspace this page is drawn in, taken from the window the handler already holds.
///
/// Asking the app for the last window and reading it back here panics: the page is drawn inside
/// that window, so reading it again puts it on the stack twice — `attempted to read a window that
/// is already on the stack`. The window the click arrives with is the one the person is looking at.
fn workspace_of(window: &gpui::Window) -> Option<gpui::Entity<crate::workspace::Workspace>> {
    window.root::<crate::workspace::Workspace>().flatten()
}

/// What the card says before it asks: why this batch is not one tick away from running.
/// What the card says before it asks: why this batch is not one tick away from running.
///
/// `ticked` is the same count the Run button is built from — one number, read once, so unticking a
/// row changes the sentence and the button together. A shelf sentence counts the shelf, not the
/// rows: the rows are what is ticked, and what is lost is what the shelf holds.
fn confirm_reason(plan: &Plan, ticked: usize) -> String {
    match plan.confirmation() {
        Some(Confirmation::Always) => t!("basit.confirm_trash", count = ticked).into_owned(),
        Some(Confirmation::Big(reason)) => match reason {
            BigReason::ManyFiles => t!("basit.confirm_many", count = ticked).into_owned(),
            BigReason::OutsideFolder => t!("basit.confirm_outside").into_owned(),
            BigReason::OtherDrive => t!("basit.confirm_drive").into_owned(),
            BigReason::SystemPlace => t!("basit.confirm_system").into_owned(),
            // A plan whose shelf count is unknown asks without a number: "0" would be a number
            // nobody counted, and the card would be saying the shelf is empty while asking about
            // emptying it.
            // Arabic counts in words for one and two and in the plural from three: «عنصر واحد»,
            // «عنصرين», «٣ عناصر».
            BigReason::ShelfCount => match plan.shelf_count {
                Some(1) => t!("basit.confirm_shelf_one").into_owned(),
                Some(2) => t!("basit.confirm_shelf_two").into_owned(),
                Some(count) => t!("basit.confirm_shelf", count = count).into_owned(),
                None => t!("basit.confirm_shelf_unknown").into_owned(),
            },
        },
        None => String::new(),
    }
}

/// Whether the plan is nothing but emptying a shelf that holds nothing.
fn empties_an_empty_shelf(plan: &Plan) -> bool {
    plan.shelf_count == Some(0)
        && !plan.items.is_empty()
        && plan
            .items
            .iter()
            .all(|item| item.action.kind == ActionKind::ClearShelf)
}

/// One row of the plan, as the card reads it: what it acts on, and what it becomes.
fn line_of(action: &atheer_smart_assist::plan::Action) -> String {
    let name = action
        .path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| action.path.display().to_string());
    match (&action.to, &action.name) {
        (Some(to), _) => format!("{name} → {}", to.display()),
        (_, Some(new)) => format!("{name} → {new}"),
        _ => name,
    }
}

/// The modes, one segment each: the one it works in is raised.
pub(super) fn mode(_p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let settings = BasitStore::global(cx).read(cx).settings();
    let current = settings.effective_mode();
    // The local reader has no model to talk to, so the mode that means "no tools are sent" is not
    // one of its choices: what is left is how much it may do on its own.
    let mut options: Vec<(PermissionMode, String)> = vec![
        (
            PermissionMode::ReadOnly,
            t!("basit.mode_read_only").into_owned(),
        ),
        (
            PermissionMode::SafeActions,
            t!("basit.mode_safe").into_owned(),
        ),
    ];
    if settings.quick_apply_enabled {
        options.push((
            PermissionMode::QuickApply,
            t!("basit.mode_quick").into_owned(),
        ));
    }
    let mut track = div().flex().flex_wrap().items_center().gap(theme::s_2());
    for (ix, (value, label)) in options.into_iter().enumerate() {
        let on = value == current;
        // A segment of its own, not a `Button`: `segment` brings the wash and the hover, and a
        // button brings a hover of its own, which leaves the element with two (gpui's `hover`
        // takes one, and says so in a debug build).
        let choice = div()
            .id(("basit-mode", ix))
            .a11y(gpui::Role::RadioButton, label.clone())
            .aria_toggled(crate::a11y::toggled(on))
            .h(theme::h_row_side())
            .px(theme::s_12())
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .rounded(theme::r_8())
            .text_size(theme::fs_12())
            .map(|d| segment(d, on, theme::text_muted()))
            .child(SharedString::from(label))
            .on_click(move |_, _, cx| {
                BasitStore::global(cx).update(cx, |store, cx| {
                    store.change(|st| st.mode = value, cx);
                });
            });
        track = track.child(choice);
    }
    rows::row_with(
        Icon::Bolt,
        SharedString::from(t!("basit.mode").into_owned()),
        Some(readable(t!("basit.mode_note").into_owned())),
        None,
        track.into_any_element(),
    )
}

/// The advanced switch that lets the last mode be chosen at all.
pub(super) fn quick_apply(_p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let on = BasitStore::global(cx)
        .read(cx)
        .settings()
        .quick_apply_enabled;
    rows::row_with(
        Icon::Bolt,
        SharedString::from(t!("basit.quick_apply").into_owned()),
        Some(readable(t!("basit.quick_apply_note").into_owned())),
        None,
        switch("basit-quick-apply", on, |value, st| {
            st.quick_apply_enabled = value;
            // A mode that stays on after its switch went off would keep applying without the
            // card the person thinks they turned off.
            if !value && st.mode == PermissionMode::QuickApply {
                st.mode = PermissionMode::SafeActions;
            }
        })
        .into_any_element(),
    )
}

/// Whether the bin may be offered at all: one command switched off, the one people ask for.
pub(super) fn no_trash(_p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let blocked = BasitStore::global(cx)
        .read(cx)
        .settings()
        .disabled_actions
        .contains(&ActionKind::MoveToTrash);
    rows::row_with(
        Icon::Trash,
        SharedString::from(t!("basit.no_trash").into_owned()),
        Some(readable(t!("basit.no_trash_note").into_owned())),
        None,
        switch("basit-no-trash", blocked, |value, st| {
            if value {
                if !st.disabled_actions.contains(&ActionKind::MoveToTrash) {
                    st.disabled_actions.push(ActionKind::MoveToTrash);
                }
            } else {
                st.disabled_actions
                    .retain(|kind| *kind != ActionKind::MoveToTrash);
            }
        })
        .into_any_element(),
    )
}

/// Whether it may read a file's own words, or a picture of it, on this PC.
pub(super) fn quick_look(_p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let on = BasitStore::global(cx).read(cx).settings().quick_look_read;
    rows::row_with(
        Icon::Search,
        SharedString::from(t!("basit.quick_look").into_owned()),
        Some(readable(t!("basit.quick_look_note").into_owned())),
        None,
        switch("basit-quick-look", on, |value, st| {
            st.quick_look_read = value
        })
        .into_any_element(),
    )
}

/// A switch on a row, wired to بسيط's own settings instead of the page's.
fn switch(
    id: &'static str,
    on: bool,
    set: impl Fn(bool, &mut Settings) + 'static,
) -> impl IntoElement {
    Switch::new(id, on).on_toggle(move |value, _window, cx: &mut App| {
        let store = BasitStore::global(cx);
        store.update(cx, |store, cx| store.change(|st| set(value, st), cx));
    })
}

/// The page's line for a question: the one thing the person has to answer.
fn question_line(question: crate::basit_reader::Question) -> String {
    match question {
        crate::basit_reader::Question::Which => t!("basit.q_which").into_owned(),
        crate::basit_reader::Question::Where => t!("basit.q_where").into_owned(),
        crate::basit_reader::Question::NewName => t!("basit.q_new_name").into_owned(),
        crate::basit_reader::Question::Shelf => t!("basit.q_shelf").into_owned(),
        crate::basit_reader::Question::NotMine => t!("basit.q_not_mine").into_owned(),
        crate::basit_reader::Question::More => t!("basit.q_more").into_owned(),
        crate::basit_reader::Question::NoFiles => t!("basit.q_no_files").into_owned(),
        crate::basit_reader::Question::NoWhere => t!("basit.q_no_where").into_owned(),
    }
}
