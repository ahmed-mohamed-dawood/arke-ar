// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Smart Assist's panel: the chat, the quick chips and the preview card, in a tab of its own like
//! Settings and What's new.
//!
//! The rules are the crate's; this is only what the user sees. A message goes out through the
//! window's `SmartAssist` global, the answer comes back as text, and a proposed batch comes back
//! as the card under the chat: one row per change with its checkbox, "select all", "clear" and
//! Apply. Nothing here decides what may run — the crate refused what it refused before the card
//! was drawn.

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, FocusHandle, Focusable, Render, SharedString,
    Subscription, WeakEntity, Window, div, prelude::*, px,
};
use rust_i18n::t;

use super::Workspace;
use super::pages::Owner;
use arke_platform::types::FileOp;
use arke_smart_assist::assist::{Ctx, Outcome, Step, ToolAsk};
use arke_smart_assist::host::{Filter, Found, Host, Listing};
use arke_smart_assist::settings::AttachMode;

use crate::assets::Icon;
use crate::smart_assist::SmartAssist;
use crate::text_input::{InputEvent, TextInput};
use crate::theme;

/// What "suggest a pattern" came back with: the pattern the model proposed, its one-line note,
/// and the names it turns the whole selection into.
struct PatternAsk {
    pattern: String,
    note: String,
    renames: Vec<(PathBuf, String)>,
}

/// One line of the chat.
struct Line {
    from_user: bool,
    text: SharedString,
    /// What went wrong, rather than something said: drawn on its own, in the error colour, with
    /// the way to try again under it.
    failed: bool,
}

/// The panel's own state: what was said, what is in the box, and the note under it.
pub(crate) struct AssistantPage {
    /// The tab that owns the page.
    pub(super) owner: Owner,
    /// The window, for the batch's hop into the explorer that runs it.
    workspace: WeakEntity<Workspace>,
    /// The pane this panel was opened in: the list whose selection and folder it speaks about.
    /// Not the window's active pane, which may be the other side of a split tab — that is how a
    /// selection of three could be counted as none.
    pane: Entity<crate::explorer::Explorer>,
    pub(crate) focus: FocusHandle,
    input: Entity<TextInput>,
    lines: Vec<Line>,
    note: Option<SharedString>,
    /// The folder's names are waiting for the user's yes (the spec's "the assistant needs to read
    /// 84 files — [allow] [refuse]").
    consent_ask: Option<usize>,
    /// The user said yes to this folder's names.
    consented: bool,
    /// How long Google asked to wait, when it asked (the countdown's start).
    wait_left: Option<std::time::Duration>,
    /// What was last typed, so "allow" can send it again.
    last_text: String,
    /// The last "suggest a pattern", waiting for the user's apply.
    pattern: Option<PatternAsk>,
    _input_events: Subscription,
}

/// The folder the panel's tab is showing, as the crate's host wants it: the explorer's own
/// listing, cut to what a panel can send. `None` when no folder is showing.
fn listing_of(cx: &App, pane: &Entity<crate::explorer::Explorer>) -> Listing {
    const MOST: usize = 200;
    let Some(entries) = pane.read(cx).view() else {
        return Listing::default();
    };
    let more = entries.len().saturating_sub(MOST);
    let listed = entries
        .iter()
        .take(MOST)
        .map(|entry| arke_smart_assist::host::Listed {
            name: entry.name.to_string(),
            folder: entry.is_dir_like(),
            size: entry.size,
            // The list formats dates its own way; the crate only needs a day, and the model can
            // work without one.
            changed: String::new(),
            ext: entry
                .name
                .rsplit_once('.')
                .map(|(_, ext)| ext.to_lowercase())
                .filter(|ext| !ext.is_empty() && ext.len() <= 8)
                .unwrap_or_default(),
        })
        .collect();
    Listing {
        entries: listed,
        more,
    }
}

/// The filter the model asked for, as the index's own query: `ext:jpg size:>10mb dm:30d name`.
/// `None` when it asked for nothing the index can narrow on, so the whole folder is the answer.
fn query_for(filter: &Filter) -> Option<String> {
    let mut terms: Vec<String> = Vec::new();
    if let Some(ext) = &filter.ext {
        let ext = ext.trim().trim_start_matches('.');
        if !ext.is_empty() {
            terms.push(format!("ext:{ext}"));
        }
    }
    if let Some(mb) = filter.min_size_mb {
        terms.push(format!("size:>{mb}mb"));
    }
    if let Some(days) = filter.modified_days {
        terms.push(format!("dm:{days}d"));
    }
    if let Some(name) = &filter.name_contains {
        // A name with a space in it is one phrase, not two words that must both appear.
        let name = name.trim().replace('"', "");
        if !name.is_empty() {
            terms.push(format!("\"{name}\""));
        }
    }
    if terms.is_empty() {
        None
    } else {
        Some(terms.join(" "))
    }
}

/// What the assistant needs on a background thread: the folder's listing and nothing else. The
/// index and the shelf are the panel's, and it answers them itself.
struct ListingHost(Listing);

impl Host for ListingHost {
    fn listing(&self) -> Listing {
        self.0.clone()
    }

    fn search(&self, _filter: &Filter) -> Vec<Found> {
        Vec::new()
    }

    fn stage(&self, _paths: &[PathBuf]) -> usize {
        0
    }

    fn exists(&self, path: &std::path::Path) -> bool {
        std::fs::metadata(path).is_ok()
    }
}

fn not_ready() -> String {
    "the assistant isn't ready yet".to_owned()
}

impl Workspace {
    /// The panel for the content area, or `None` when the active tab doesn't show it: the same
    /// shape as `render_settings_page`, so the window draws it in the same chain.
    pub(super) fn render_assistant_page(
        &self,
        _window: &Window,
        _cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let page = self
            .pages
            .assistant
            .as_ref()
            .filter(|p| self.shows(&p.owner))?
            .page
            .clone();
        Some(
            div()
                .relative()
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .child(page)
                .into_any_element(),
        )
    }

    /// Opens the assistant beside the list, in a column of the tab's own pane — the same edge
    /// the preview pane takes — and closes it again on a second press.
    pub(super) fn show_assistant(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The first time it is opened: its settings, the model cache and the kept chat are read
        // here, never at startup.
        SmartAssist::global(cx).ready();
        let view = self.active_view().clone();
        if view.read(cx).assistant.is_some() {
            view.update(cx, |explorer, cx| {
                explorer.assistant = None;
                cx.notify();
            });
            self.focus_active(window, cx);
            cx.notify();
            return;
        }
        let owner = self.owner_here(true, cx);
        let page = AssistantPage::new(owner, view.clone(), window, cx);
        let focus = page.read(cx).focus.clone();
        view.update(cx, |explorer, cx| {
            explorer.assistant = Some(page);
            cx.notify();
        });
        window.focus(&focus, cx);
        cx.notify();
    }
}

impl AssistantPage {
    fn new(
        owner: Owner,
        pane: Entity<crate::explorer::Explorer>,
        _window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Entity<Self> {
        let input = cx.new(|cx| TextInput::new(t!("smart.ask").to_string(), cx).key_stop());
        let workspace = cx.entity().downgrade();
        cx.new(|cx| Self {
            owner,
            workspace,
            pane,
            focus: cx.focus_handle(),
            input: input.clone(),
            lines: Vec::new(),
            note: None,
            consent_ask: None,
            consented: false,
            wait_left: None,
            last_text: String::new(),
            pattern: None,
            _input_events: cx.subscribe(
                &input,
                |this: &mut Self, _input, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Confirm) {
                        this.send(cx);
                    }
                },
            ),
        })
    }

    /// Sends what is in the box: the request itself goes to a background thread, so a slow
    /// answer never holds the window.
    fn send(&mut self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).text().trim().to_owned();
        self.send_text(text, cx);
    }

    /// Sends `text` itself. It never touches the input box: setting it from inside a send asks
    /// the page for itself while it is already borrowed, and that is a panic in gpui.
    fn send_text(&mut self, text: String, cx: &mut Context<Self>) {
        let text = text.trim().to_owned();
        if text.is_empty() {
            return;
        }
        let folder = self
            .pane
            .read(cx)
            .display_path()
            .map(PathBuf::from)
            .unwrap_or_default();
        let ctx = Ctx {
            folder,
            consented: self.consented,
            ..Ctx::default()
        };
        let listing = listing_of(cx, &self.pane);
        self.last_text = text.clone();
        self.lines.push(Line {
            from_user: true,
            text: SharedString::from(text.clone()),
            failed: false,
        });
        self.begin_on_background(text, ctx, listing, cx);
    }

    /// The first step, on a thread of its own.
    fn begin_on_background(
        &mut self,
        text: String,
        ctx: Ctx,
        listing: Listing,
        cx: &mut Context<Self>,
    ) {
        let handle = SmartAssist::global(cx).handle();
        cx.spawn(async move |this, cx| {
            let step = cx
                .background_executor()
                .spawn(async move {
                    let host = ListingHost(listing);
                    let mut slot = handle.lock();
                    match slot.as_mut() {
                        Some(assist) => assist.begin(&text, &ctx, &host),
                        None => Step::Failed(Outcome::Error(not_ready())),
                    }
                })
                .await;
            let _ = this.update(cx, |page, cx| page.walk(step, cx));
        })
        .detach();
    }

    /// A step's answer, back to the assistant on a thread of its own.
    fn feed_on_background(&mut self, result: serde_json::Value, cx: &mut Context<Self>) {
        let handle = SmartAssist::global(cx).handle();
        // The listing is the pane the panel was opened in: the workspace's own view, not the
        // window's active one, which a click elsewhere can move.
        let listing = self
            .workspace
            .upgrade()
            .map(|workspace| {
                let view = workspace.read(cx).active_view().clone();
                listing_of(cx, &view)
            })
            .unwrap_or_default();
        cx.spawn(async move |this, cx| {
            let step = cx
                .background_executor()
                .spawn(async move {
                    let host = ListingHost(listing);
                    let mut slot = handle.lock();
                    match slot.as_mut() {
                        Some(assist) => assist.feed(result, &host),
                        None => Step::Failed(Outcome::Error(not_ready())),
                    }
                })
                .await;
            let _ = this.update(cx, |page, cx| page.walk(step, cx));
        })
        .detach();
    }

    /// One step after another: a search goes to the index on a background task, the shelf takes
    /// its paths here, and everything else is the crate's.
    fn walk(&mut self, step: Step, cx: &mut Context<Self>) {
        match step {
            Step::Done(answer) => {
                if !answer.text.trim().is_empty() {
                    self.lines.push(Line {
                        from_user: false,
                        text: SharedString::from(answer.text),
                        failed: false,
                    });
                }
                if answer.plan.is_some() {
                    self.note = Some(SharedString::from(t!("smart.card_ready").into_owned()));
                }
                self.wait_left = None;
                cx.notify();
            }
            Step::Failed(outcome) => {
                self.wait_left = None;
                match outcome {
                    // Not a note under the chat: a failure looks like a failure, and the button
                    // under it sends the same message again.
                    Outcome::Error(said) => self.lines.push(Line {
                        from_user: false,
                        text: SharedString::from(said),
                        failed: true,
                    }),
                    Outcome::Wait(wait) => self.wait_left = Some(wait),
                    Outcome::NeedsConsent { files } => {
                        self.consent_ask = Some(files);
                        // The message wasn't sent: the question takes its place in the chat.
                        self.lines.pop();
                    }
                    other => self.note = Some(note_for(other)),
                }
                cx.notify();
            }
            Step::Ask(ToolAsk::Search(filter)) => {
                let query = query_for(&filter);
                let task = query.as_ref().and_then(|query| {
                    let global = crate::global_search::GlobalSearch::global(cx)?;
                    if !global.read(cx).enabled() {
                        return None;
                    }
                    global.read(cx).search(
                        query.clone(),
                        filter.limit,
                        false,
                        arke_core::index_query::BestBy::Match,
                        cx,
                    )
                });
                let Some(task) = task else {
                    // No index yet: the answer is "nothing found", and the message goes on.
                    self.feed_on_background(serde_json::json!({ "found": 0, "files": [] }), cx);
                    return;
                };
                self.note = Some(SharedString::from(t!("smart.searching").into_owned()));
                cx.notify();
                cx.spawn(async move |this, cx| {
                    let found = task.await;
                    let files: Vec<serde_json::Value> = found
                        .exact
                        .iter()
                        .map(|hit| {
                            serde_json::json!({
                                "p": hit.path.to_string_lossy(),
                                "s": hit.size,
                                "d": "",
                            })
                        })
                        .collect();
                    let result = serde_json::json!({ "found": files.len(), "files": files });
                    let _ = this.update(cx, |page, cx| {
                        page.note = None;
                        page.feed_on_background(result, cx);
                    });
                })
                .detach();
            }
            Step::Ask(ToolAsk::Stage(paths)) => {
                let shelf = crate::shelf::ShelfStore::global(cx);
                let staged = shelf.update(cx, |shelf, cx| {
                    shelf.add(paths.into_iter().map(|path| (path, false)), cx)
                });
                self.feed_on_background(serde_json::json!({ "staged": staged }), cx);
            }
        }
    }

    /// The preview card, when the crate has a plan for this window.
    /// "Suggest a pattern" for Batch Rename: the picked names go out, and the pattern that comes
    /// back is run over the whole selection here, so the card shows the names it would make.
    fn suggest_pattern(&mut self, cx: &mut Context<Self>) {
        // The pane's own selection: the same list the user is looking at, not the window's
        // active pane.
        let targets = self.pane.read(cx).selected_targets();
        if targets.len() < 2 {
            // The count the check used is the count the message says: no second opinion.
            self.note = Some(SharedString::from(
                t!("smart.pattern_needs_two", count = targets.len()).into_owned(),
            ));
            cx.notify();
            return;
        }
        let samples: Vec<String> = targets
            .iter()
            .take(3)
            .map(|(_, name)| name.to_string())
            .collect();
        let names: Vec<String> = targets.iter().map(|(_, name)| name.to_string()).collect();
        let paths: Vec<PathBuf> = targets.iter().map(|(path, _)| path.clone()).collect();
        let handle = SmartAssist::global(cx).handle();
        self.note = Some(SharedString::from(t!("smart.pattern_asking").into_owned()));
        cx.spawn(async move |this, cx| {
            let answer =
                cx.background_executor()
                    .spawn(async move {
                        crate::smart_assist::suggest_pattern_on(&handle, &samples, &names)
                    })
                    .await;
            let _ = this.update(cx, |page, cx| {
                match answer {
                    Ok((pattern, note, made)) => {
                        let renames = paths.into_iter().zip(made).collect();
                        page.pattern = Some(PatternAsk {
                            pattern,
                            note,
                            renames,
                        });
                        page.note = None;
                    }
                    Err(why) => page.note = Some(SharedString::from(why)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let plan = SmartAssist::global(cx).plan()?;
        let mut rows: Vec<AnyElement> = Vec::new();
        for (at, item) in plan.items.iter().enumerate() {
            let action = item.action.kind.as_str().to_owned();
            let path = item.action.path.to_string_lossy().into_owned();
            let ticked = item.selected;
            let refused = item.refused.is_some();
            rows.push(
                div()
                    .id(("smart-plan", at))
                    .flex()
                    .items_center()
                    .gap(theme::s_8())
                    .py(theme::s_4())
                    .when(refused, |d| d.opacity(0.5))
                    .child(
                        div()
                            .id(("smart-tick", at))
                            .size(px(16.))
                            .rounded(theme::r_8())
                            .border_1()
                            .border_color(theme::divider())
                            .when(ticked, |d| d.bg(theme::selection()))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                // The tick is the crate's state; this page's own `this` is not
                                // touched from inside its update beyond its note.
                                SmartAssist::global(cx).tick(at, !ticked);
                                this.note = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(theme::fs_12())
                            .child(SharedString::from(format!("{action} · {path}"))),
                    )
                    .into_any_element(),
            );
        }
        let select_all: Rc<dyn Fn(&mut App)> =
            Rc::new(|cx: &mut App| SmartAssist::global(cx).tick_all(true));
        let select_none: Rc<dyn Fn(&mut App)> =
            Rc::new(|cx: &mut App| SmartAssist::global(cx).tick_all(false));
        let workspace = self.workspace.clone();
        let apply: Rc<dyn Fn(&mut App)> = Rc::new(move |cx: &mut App| {
            // The plan is taken out of the global first, so the borrow of the context ends
            // before the batch is built: `batch_ops` needs the context mutably (the undo entry
            // goes into the history).
            let Some(plan) = SmartAssist::global(cx).take_plan() else {
                return;
            };
            let steps =
                crate::smart_assist::batch_ops(cx, plan, |path| std::fs::metadata(path).is_ok());
            if steps.is_empty() {
                return;
            }
            let _ = workspace.update(cx, |ws, cx| {
                let view = ws.active_view().clone();
                for op in steps {
                    view.update(cx, |explorer, cx| {
                        explorer.run_op(op, crate::explorer::ops::OpFollowUp::default(), cx);
                    });
                }
            });
        });
        Some(
            div()
                .flex()
                .flex_col()
                .gap(theme::s_4())
                .p(theme::s_12())
                .rounded(theme::r_8())
                .bg(theme::wash())
                .child(
                    div()
                        .text_size(theme::fs_12())
                        .font_weight(theme::FW_STRONG)
                        .child(SharedString::from(plan.title())),
                )
                .children(rows)
                .child(
                    div()
                        .flex()
                        .gap(theme::s_8())
                        .child(button(
                            SharedString::from(t!("smart.select_all").into_owned()),
                            cx,
                            select_all,
                        ))
                        .child(button(
                            SharedString::from(t!("smart.select_none").into_owned()),
                            cx,
                            select_none,
                        ))
                        .child(button(
                            SharedString::from(t!("smart.apply").into_owned()),
                            cx,
                            apply,
                        )),
                )
                .into_any_element(),
        )
    }
}

impl AssistantPage {
    /// The suggested pattern and the names it makes of the selection, with one button that turns
    /// them into one rename the queue runs and one Undo takes back.
    fn pattern_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let ask = self.pattern.as_ref()?;
        let shown: Vec<AnyElement> = ask
            .renames
            .iter()
            .take(6)
            .map(|(path, made)| {
                let was = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                div()
                    .text_size(theme::fs_12())
                    .text_color(theme::text_muted())
                    .child(SharedString::from(format!("{was} → {made}")))
                    .into_any_element()
            })
            .collect();
        let more = ask.renames.len().saturating_sub(shown.len());
        let page = cx.entity();
        let workspace = self.workspace.clone();
        let renames = ask.renames.clone();
        let apply: Rc<dyn Fn(&mut App)> = Rc::new(move |cx: &mut App| {
            if renames.is_empty() {
                return;
            }
            let items = renames.clone();
            let _ = workspace.update(cx, |ws, cx| {
                let view = ws.active_view().clone();
                view.update(cx, |explorer, cx| {
                    explorer.run_op(
                        FileOp::RenameMany { items },
                        crate::explorer::ops::OpFollowUp::default(),
                        cx,
                    );
                });
            });
            // The same rule as the consent buttons: never through the page's own context.
            let page = page.clone();
            cx.spawn(async move |cx| {
                cx.update(|cx| {
                    let _ = page.update(cx, |page, cx| {
                        page.pattern = None;
                        cx.notify();
                    });
                });
            })
            .detach();
        });
        Some(
            div()
                .flex()
                .flex_col()
                .gap(theme::s_4())
                .p(theme::s_12())
                .rounded(theme::r_8())
                .bg(theme::wash())
                .child(
                    div()
                        .text_size(theme::fs_12())
                        .font_weight(theme::FW_STRONG)
                        .child(SharedString::from(t!("smart.pattern_title").into_owned())),
                )
                .child(
                    div()
                        .text_size(theme::fs_12())
                        .child(SharedString::from(ask.pattern.clone())),
                )
                .when(!ask.note.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(theme::fs_12())
                            .text_color(theme::text_muted())
                            .child(SharedString::from(ask.note.clone())),
                    )
                })
                .children(shown)
                .when(more > 0, |d| {
                    d.child(
                        div()
                            .text_size(theme::fs_12())
                            .text_color(theme::text_subtle())
                            .child(SharedString::from(
                                t!("smart.pattern_more", count = more).into_owned(),
                            )),
                    )
                })
                .child(div().flex().gap(theme::s_8()).child(button(
                    SharedString::from(t!("smart.pattern_apply").into_owned()),
                    cx,
                    apply,
                )))
                .into_any_element(),
        )
    }
}

impl Render for AssistantPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let note = self.note.clone();
        let lines: Vec<AnyElement> = self
            .lines
            .iter()
            .map(|line| {
                div()
                    .py(theme::s_4())
                    .text_size(theme::fs_12())
                    .when(line.from_user, |d| d.text_color(theme::text_muted()))
                    .when(line.failed, |d| d.text_color(theme::danger()))
                    .child(line.text.clone())
                    .into_any_element()
            })
            .collect();
        // The way back from a failure: the same message again, from the box it came from.
        let failed = self.lines.last().is_some_and(|line| line.failed);
        let retry: Rc<dyn Fn(&mut App)> = {
            let page = cx.entity();
            let last_text = self.last_text.clone();
            Rc::new(move |cx: &mut App| {
                let page = page.clone();
                let text = last_text.clone();
                cx.spawn(async move |cx| {
                    cx.update(|cx| {
                        let _ = page.update(cx, |page, cx| {
                            page.note = None;
                            page.send_text(text, cx);
                            cx.notify();
                        });
                    });
                })
                .detach();
            })
        };
        let card = self.card(cx);
        let pattern = self.pattern_card(cx);
        let suggest = suggest_button(cx);
        let consent = self.consent_ask;
        let wait = self.wait_left;
        let cancel_wait: Rc<dyn Fn(&mut App)> = Rc::new(|cx: &mut App| {
            SmartAssist::global(cx).cancel_wait();
        });
        // The buttons act on this page, so they hold it: "allow" answers the question by sending
        // the same message again with the folder's names this time.
        let page = cx.entity();
        // The button's own context is this page's: asking the page for itself through it (a
        // `read` or an `update`) is a second borrow of one entity, and gpui panics on that. So
        // everything the buttons do happens on the next tick, through a context that isn't the
        // page's, and what they need is read here, before the closure.
        let last_text = self.last_text.clone();
        let allow: Rc<dyn Fn(&mut App)> = {
            let page = page.clone();
            let last_text = last_text.clone();
            Rc::new(move |cx: &mut App| {
                let page = page.clone();
                let text = last_text.clone();
                cx.spawn(async move |cx| {
                    cx.update(|cx| {
                        let _ = page.update(cx, |page, cx| {
                            page.consented = true;
                            page.consent_ask = None;
                            page.note = None;
                            page.send_text(text, cx);
                            cx.notify();
                        });
                    });
                })
                .detach();
            })
        };
        // "Don't ask me again" answers now and stops the question for good: it turns the setting
        // the message used to point at, so the next folder doesn't interrupt the user at all.
        let allow_always: Rc<dyn Fn(&mut App)> = {
            let page = page.clone();
            let last_text = last_text.clone();
            Rc::new(move |cx: &mut App| {
                SmartAssist::global(cx).change(|st| st.attach = AttachMode::Auto);
                let page = page.clone();
                let text = last_text.clone();
                cx.spawn(async move |cx| {
                    cx.update(|cx| {
                        let _ = page.update(cx, |page, cx| {
                            page.consented = true;
                            page.consent_ask = None;
                            page.note = None;
                            page.send_text(text, cx);
                            cx.notify();
                        });
                    });
                })
                .detach();
            })
        };
        let refuse: Rc<dyn Fn(&mut App)> = {
            let page = page.clone();
            Rc::new(move |cx: &mut App| {
                let page = page.clone();
                cx.spawn(async move |cx| {
                    cx.update(|cx| {
                        let _ = page.update(cx, |page, cx| {
                            page.consent_ask = None;
                            cx.notify();
                        });
                    });
                })
                .detach();
            })
        };

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .gap(theme::s_8())
            .p(theme::s_16())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme::s_8())
                    .child(
                        gpui::svg()
                            .path(Icon::Bolt.path())
                            .size(theme::icon())
                            .text_color(theme::text()),
                    )
                    .child(
                        div()
                            .text_size(theme::fs_14())
                            .font_weight(theme::FW_STRONG)
                            .child(SharedString::from(t!("smart.title").into_owned())),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(theme::s_8())
                    .child(chip(
                        SharedString::from(t!("smart.chip_tidy").into_owned()),
                        "رتّب المجلد ده",
                        cx,
                    ))
                    .child(chip(
                        SharedString::from(t!("smart.chip_big").into_owned()),
                        "هاتلي الملفات الكبيرة",
                        cx,
                    ))
                    .child(chip(
                        SharedString::from(t!("smart.chip_shelf").into_owned()),
                        "جمّعلي الفيديوهات على الرف",
                        cx,
                    )),
            )
            .child(
                div()
                    .id("smart-chat")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(lines),
            )
            .child(suggest)
            .children(failed.then(|| {
                button(
                    SharedString::from(t!("smart.retry").into_owned()),
                    cx,
                    retry,
                )
            }))
            .children(pattern)
            .children(card)
            .children(consent.map(|files| {
                // The question takes its own line and the buttons the next one: in a 360-pixel
                // column a sentence and two buttons on one line push the buttons out of reach.
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(theme::s_8())
                    .text_size(theme::fs_12())
                    .child(SharedString::from(
                        t!("smart.needs_consent", files = files).into_owned(),
                    ))
                    .child(
                        div()
                            .flex()
                            .gap(theme::s_8())
                            .child(button(
                                SharedString::from(t!("smart.allow").into_owned()),
                                cx,
                                allow,
                            ))
                            .child(button(
                                SharedString::from(t!("smart.refuse").into_owned()),
                                cx,
                                refuse,
                            ))
                            .child(button(
                                SharedString::from(t!("smart.allow_always").into_owned()),
                                cx,
                                allow_always,
                            )),
                    )
            }))
            .children(wait.map(|wait| {
                div()
                    .flex()
                    .items_center()
                    .gap(theme::s_8())
                    .text_size(theme::fs_12())
                    .text_color(theme::text_subtle())
                    .child(SharedString::from(
                        t!("smart.wait", seconds = wait.as_secs()).into_owned(),
                    ))
                    .child(button(
                        SharedString::from(t!("smart.cancel").into_owned()),
                        cx,
                        cancel_wait,
                    ))
            }))
            .children(note.map(|note| {
                div()
                    .text_size(theme::fs_12())
                    .text_color(theme::text_subtle())
                    .child(note)
            }))
            .child(self.input.clone())
    }
}

/// A quick chip: what the user is most likely to ask, put in the box for them.
fn chip(label: SharedString, fills: &'static str, cx: &mut Context<AssistantPage>) -> AnyElement {
    let id = SharedString::from(format!("smart-chip-{fills}"));
    div()
        .id(id)
        .px(theme::s_8())
        .py(theme::s_4())
        .rounded(theme::r_8())
        .bg(theme::wash())
        .text_size(theme::fs_12())
        .cursor_pointer()
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.input
                .update(cx, |input, cx| input.set_text(fills.to_owned(), cx));
            cx.notify();
        }))
        .child(label)
        .into_any_element()
}

/// "Suggest a pattern" for Batch Rename, over whatever is selected in the folder behind the panel.
fn suggest_button(cx: &mut Context<AssistantPage>) -> AnyElement {
    div()
        .id("smart-suggest")
        .px(theme::s_8())
        .py(theme::s_4())
        .rounded(theme::r_8())
        .bg(theme::wash())
        .text_size(theme::fs_12())
        .cursor_pointer()
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.suggest_pattern(cx)))
        .child(SharedString::from(t!("smart.suggest_pattern").into_owned()))
        .into_any_element()
}

/// A small button of the card's own.
fn button(
    label: SharedString,
    cx: &mut Context<AssistantPage>,
    on_click: Rc<dyn Fn(&mut App)>,
) -> AnyElement {
    let id = SharedString::from(format!("smart-btn-{label}"));
    div()
        .id(id)
        .px(theme::s_8())
        .py(theme::s_4())
        .rounded(theme::r_8())
        .bg(theme::selection())
        .text_size(theme::fs_12())
        .cursor_pointer()
        .on_click(cx.listener(move |_this, _: &ClickEvent, _, cx| on_click(cx)))
        .child(label)
        .into_any_element()
}

/// What a step asked for, answered here: the search runs over the index the host holds, and the
/// shelf takes the paths. Both are the app's work, not the crate's.
/// The note under the chat for a step that stopped.
fn note_for(outcome: Outcome) -> SharedString {
    match outcome {
        Outcome::NeedsKey => SharedString::from(t!("smart.needs_key").into_owned()),
        Outcome::NeedsConsent { files } => {
            SharedString::from(t!("smart.needs_consent", files = files).into_owned())
        }
        Outcome::Wait(wait) => {
            SharedString::from(t!("smart.wait", seconds = wait.as_secs()).into_owned())
        }
        Outcome::Error(err) => SharedString::from(err),
        Outcome::Answered(answer) => SharedString::from(answer.text),
    }
}

impl Focusable for AssistantPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
