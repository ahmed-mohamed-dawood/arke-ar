// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Smart Assist's panel: the chat, the suggestions and the preview card, in a column of the tab
//! beside the list — the edge the preview pane takes.
//!
//! The rules are the crate's; this is only what the user sees. A message goes out through the
//! window's `SmartAssist` global, the answer comes back as text, and a proposed batch comes back
//! as the card under the chat: one row per change with its checkbox, "select all", "clear" and
//! Apply. Nothing here decides what may run — the crate refused what it refused before the card
//! was drawn.
//!
//! Four bands, top to bottom: the header (what this is, and the mode it may act in), the line
//! naming the folder the questions are about, the conversation — or, before the first question,
//! what can be asked about this folder — and the composer. The column is 360 pixels wide, so each
//! band is one line of text with its controls at the end, and nothing is drawn that would need
//! more room than that.

use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui::{
    AnyElement, App, ClickEvent, ClipboardItem, Context, Entity, FocusHandle, Focusable, Render,
    ScrollHandle, SharedString, Subscription, WeakEntity, Window, div, prelude::*, px, svg,
};
use rust_i18n::t;

use super::Workspace;
use super::pages::Owner;
use arke_platform::types::FileOp;
use arke_smart_assist::assist::{Ctx, Outcome, Step, ToolAsk};
use arke_smart_assist::host::{Filter, Found, Host, Listing};
use arke_smart_assist::plan::{Action, ActionKind};
use arke_smart_assist::settings::{AttachMode, PermissionMode};

use crate::assets::Icon;
use crate::components::{
    Button, ButtonSize, ButtonVariant, Checkbox, IconButton, IconButtonSize, Keycap,
};
use crate::smart_assist::SmartAssist;
use crate::text_input::{InputEvent, TextInput};
use crate::theme;

/// From this size up a file is one of "the big ones" the empty panel offers to find: the number
/// the hint beside the suggestion counts.
const BIG_FILE: u64 = 10 * 1024 * 1024;

/// How wide a message of the user's may grow before it wraps: the column is 360, and a bubble
/// that reached the edge would read as the panel's own text rather than the user's.
const BUBBLE: f32 = 280.;

/// How long a search of the index may take before the message goes on without it: the index is
/// a convenience, and a message that waits for it for ever is not.
const SEARCH_LIMIT: Duration = Duration::from_secs(10);

/// How often the thinking row redraws: the dots step and the seconds count.
const TICK: Duration = Duration::from_millis(250);

/// The longest wait worth counting down for the user. Past this the number is Google saying the
/// key is spent, not a pause to sit through: it becomes a sentence and a retry.
const LONG_WAIT: Duration = Duration::from_secs(120);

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
    /// What went wrong, rather than something said: drawn in the error colour, with the way to
    /// try the same message again under the chat (0.17.7's retry).
    failed: bool,
}

/// One of the things the empty panel offers, made of the folder in front of it: what it says, and
/// what the box is filled with when it is picked.
struct Suggestion {
    icon: Icon,
    title: SharedString,
    hint: SharedString,
    fills: &'static str,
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
    /// The chat's own scroll: a new line brings the panel to the bottom, where the answer is.
    scroll: ScrollHandle,
    note: Option<SharedString>,
    /// Whether `note` is a failure: it is drawn in the danger color with the warning mark, where
    /// a hint is drawn quietly. A gray line that says "no key" reads as small print.
    note_failed: bool,
    /// A batch is waiting and the last message said to carry it out ("نفّذ"). The run needs the
    /// window, and the box that took the message has none: the flag carries it to the next draw.
    apply_pending: bool,
    /// A step is in flight: the panel says so under the chat instead of looking asleep.
    thinking: bool,
    /// When the step in flight started: the row counts from it, and offers to stop after a while.
    started: Option<Instant>,
    /// Counts the searches of the index, so a late one is not taken after its limit answered.
    search_seq: u64,
    /// The last progress count the watchdog saw: a higher one means a piece of the answer
    /// arrived, which is not the silence the limit is about.
    progress_seen: u64,
    /// When the last step came back. A message that changes files takes more than one call (the
    /// tool, then the answer after it), so the wait is judged from the last thing that arrived,
    /// not from the first press: a working message must not be cut for being slow.
    last_step: Option<Instant>,
    /// Which of the row's three dots is lit; the ticker moves it on.
    phase: u8,
    /// Bumped by "stop": an answer that comes back for a step the user gave up on is dropped
    /// rather than dropping into the chat minutes later.
    generation: u64,
    /// The last step stopped for a missing key: the note says where the key goes, and the button
    /// beside it opens that page instead of leaving the user to find it.
    needs_key: bool,
    /// The step was refused because the assistant is set to work without the internet: the
    /// button beside the note turns that switch off and asks again with the same words.
    offline_refused: Option<String>,
    /// The folder's names are waiting for the user's yes (the spec's "the assistant needs to read
    /// 84 files — [allow] [refuse]").
    consent_ask: Option<usize>,
    /// The user said yes to this folder's names.
    consented: bool,
    /// How long Google asked to wait, when it asked (the countdown's start).
    wait_left: Option<std::time::Duration>,
    /// What was last typed, so "allow" can send it again.
    last_text: String,
    /// The words of the message in the air. If it turns out never to have left, the box gets them
    /// back: losing what the user typed is worse than a line they have to send twice.
    in_flight: Option<String>,
    /// The send came from the box, so the box takes the focus back when the answer lands.
    refocus: bool,
    /// The last "suggest a pattern", waiting for the user's apply.
    pattern: Option<PatternAsk>,
    _input_events: Subscription,
}

/// The folder the panel's tab is showing, as the crate's host wants it: the explorer's own
/// listing, cut to what a panel can send. `None` when no folder is showing.
fn listing_of(cx: &App, pane: &Entity<crate::explorer::Explorer>) -> Listing {
    // The names that fit in a tool's answer; the counts are over the whole folder either way.
    const MOST: usize = 200;
    let Some(entries) = pane.read(cx).view() else {
        return Listing::default();
    };
    let mut tally = arke_smart_assist::prompt::Tally {
        seen: true,
        ..arke_smart_assist::prompt::Tally::default()
    };
    for entry in entries.iter() {
        tally.add(entry.is_dir_like(), &ext_of(&entry.name));
    }
    // The entries' own folder, not the one being navigated to: `display_path` prefers the pending
    // target while `view()` still holds the folder the user just left.
    let folder = pane.read(cx).listed_path().map(std::path::PathBuf::from);
    let more = entries.len().saturating_sub(MOST);
    let listed = entries
        .iter()
        .take(MOST)
        .map(|entry| arke_smart_assist::host::Listed {
            name: entry.name.to_string(),
            folder: entry.is_dir_like(),
            size: entry.size,
            // The crate wants a day, not a formatted date: "which of these is old?" is a
            // question the model can only answer with one.
            changed: day_of(entry.modified),
            ext: ext_of(&entry.name),
        })
        .collect();
    Listing {
        entries: listed,
        more,
        tally,
        folder,
    }
}

/// The extension of a name, lowercased, when it has a sensible one.
fn ext_of(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(_, ext)| ext.to_lowercase())
        .filter(|ext| !ext.is_empty() && ext.len() <= 8)
        .unwrap_or_default()
}

/// `YYYY-MM-DD` for the crate, which asks for a day and nothing finer; empty when the time isn't
/// known, which the crate reads as "no date". Without it the model sees a folder of undated files
/// and can't answer "the old ones" or "what changed this month". The day is UTC: the panel has no
/// shell of its own to ask for the local offset, and the model only needs the day.
fn day_of(time: Option<SystemTime>) -> String {
    let Some(since) = time.and_then(|time| time.duration_since(UNIX_EPOCH).ok()) else {
        return String::new();
    };
    let days = i64::try_from(since.as_secs() / 86_400).unwrap_or(0);
    let (year, month, day) = arke_core::time::civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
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
struct ListingHost(Listing, usize);

/// The order the index's matches are offered in: the name itself first, then the names that start
/// with it, then the ones that only hold it. A stable sort, so the index's own order decides
/// between two of the same rank.
fn rank_names(found: &mut [std::path::PathBuf], wanted: &str) {
    let wanted = wanted.to_lowercase();
    found.sort_by_key(|path| {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if name == wanted {
            0u8
        } else if name.starts_with(&wanted) {
            1
        } else {
            2
        }
    });
}

/// The fallback for a machine with no index: the folder on screen and the places under the
/// profile, four levels down, at most nine matches. Never a whole drive.
fn names_under_profile(listing: &Listing, name: &str, folders_only: bool) -> Vec<PathBuf> {
    const MOST: usize = 9;
    const DEPTH: usize = 4;
    let wanted = name.trim().to_lowercase();
    if wanted.is_empty() {
        return Vec::new();
    }
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(here) = &listing.folder {
        roots.push(here.clone());
    }
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        let profile = PathBuf::from(profile);
        for name in [
            "Desktop",
            "Documents",
            "Downloads",
            "Pictures",
            "Videos",
            "Music",
        ] {
            roots.push(profile.join(name));
        }
    }
    let mut found: Vec<PathBuf> = Vec::new();
    for root in roots {
        names_under(&root, &wanted, folders_only, DEPTH, MOST, &mut found);
        if found.len() >= MOST {
            break;
        }
    }
    found
}

/// Every place under `at` whose name holds `wanted`, down to `depth` levels, stopping at `most`.
/// A folder that cannot be read is passed over: the machine has places this program may not look
/// at, and they are not an error.
fn names_under(
    at: &std::path::Path,
    wanted: &str,
    folders_only: bool,
    depth: usize,
    most: usize,
    found: &mut Vec<std::path::PathBuf>,
) {
    if found.len() >= most || depth == 0 {
        return;
    }
    let Ok(read) = std::fs::read_dir(at) else {
        return;
    };
    for entry in read.flatten() {
        if found.len() >= most {
            return;
        }
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_lowercase();
        let is_dir = path.is_dir();
        if (!folders_only || is_dir) && name.contains(wanted) {
            found.push(path.clone());
        }
        if is_dir {
            names_under(&path, wanted, folders_only, depth - 1, most, found);
        }
    }
}

/// A folder read straight from the disk, in the shape the crate's host wants: the same shape the
/// pane hands over, so an answer about a folder the question named reads like an answer about the
/// folder on screen.
fn listing_from_disk(folder: &std::path::Path) -> Option<Listing> {
    // The names that fit in a tool's answer; the counts are over the whole folder either way.
    const MOST: usize = 200;
    let read = std::fs::read_dir(folder).ok()?;
    let mut tally = arke_smart_assist::prompt::Tally {
        seen: true,
        ..arke_smart_assist::prompt::Tally::default()
    };
    let mut listed: Vec<arke_smart_assist::host::Listed> = Vec::new();
    let mut total = 0usize;
    for entry in read.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let is_dir = meta.is_dir();
        let ext = ext_of(&name);
        tally.add(is_dir, &ext);
        total += 1;
        if listed.len() < MOST {
            listed.push(arke_smart_assist::host::Listed {
                name,
                folder: is_dir,
                size: if is_dir { 0 } else { meta.len() },
                changed: day_of(meta.modified().ok()),
                ext,
            });
        }
    }
    Some(Listing {
        entries: listed,
        more: total.saturating_sub(MOST),
        tally,
        folder: Some(folder.to_path_buf()),
    })
}

impl Host for ListingHost {
    fn listing(&self) -> Listing {
        self.0.clone()
    }

    /// The shelf's size, for the one place the crate counts it: a talk-mode answer.
    fn shelf_count(&self) -> usize {
        self.1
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

    /// Every folder a question could name: the subfolders of this one, then the folders of the
    /// profile people keep things in. The crate picks the one that matches, and refuses when two
    /// do.
    fn folders(&self) -> Vec<std::path::PathBuf> {
        let mut found: Vec<std::path::PathBuf> = Vec::new();
        if let Some(here) = &self.0.folder
            && let Ok(read) = std::fs::read_dir(here)
        {
            for entry in read.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    found.push(path);
                }
            }
        }
        if let Some(profile) = std::env::var_os("USERPROFILE") {
            let profile = std::path::PathBuf::from(profile);
            for name in [
                "Desktop",
                "Documents",
                "Downloads",
                "Pictures",
                "Music",
                "Videos",
            ] {
                let path = profile.join(name);
                if path.is_dir() && !found.contains(&path) {
                    found.push(path);
                }
            }
        }
        found
    }

    /// Another folder, read the same way as this one.
    fn listing_at(&self, path: &std::path::Path) -> Option<Listing> {
        listing_from_disk(path)
    }

    /// A name looked for on the machine, for "افتح فولدر المسلسل": the same index the This PC
    /// search reads ([`crate::global_search::search_published`], which is written for a thread
    /// with no GPUI context and blocks, so it is called on the one the panel hands the question
    /// to). The index is not always there — a fresh install, or global search switched off — and
    /// then the places under the profile answer instead, four levels down, so the order still
    /// does something on a machine with no index yet.
    fn find_name(&self, name: &str, folders_only: bool) -> Vec<PathBuf> {
        const MOST: usize = 9;
        let wanted = name.trim();
        if wanted.is_empty() {
            return Vec::new();
        }
        let cancel = std::sync::atomic::AtomicBool::new(false);
        match crate::global_search::search_published(wanted, 64, &cancel) {
            Ok((hits, _)) => {
                let mut found: Vec<PathBuf> = hits
                    .into_iter()
                    .filter(|hit| !folders_only || hit.is_dir)
                    .map(|hit| hit.path)
                    .collect();
                rank_names(&mut found, wanted);
                found.truncate(MOST);
                found
            }
            Err(_) => {
                let mut found = names_under_profile(&self.0, wanted, folders_only);
                found.truncate(MOST);
                found
            }
        }
    }


}

fn not_ready() -> String {
    "the assistant isn't ready yet".to_owned()
}

/// The mode's name as the header's tag says it: short enough to sit beside the title at 360.
fn mode_name(mode: PermissionMode) -> SharedString {
    let key = match mode {
        PermissionMode::ChatOnly => "smart.tag_chat",
        PermissionMode::ReadOnly => "smart.tag_read",
        PermissionMode::SafeActions => "smart.tag_safe",
        PermissionMode::QuickApply => "smart.tag_quick",
    };
    SharedString::from(t!(key).into_owned())
}

/// The name a path ends with, for a card that has 300 pixels for it.
fn leaf(path: &std::path::Path) -> String {
    path.file_name().map_or_else(
        || path.to_string_lossy().into_owned(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// A change as the card's row says it: what happens, and to what — one line each, because a
/// single "move_file · C:\…\a.mp4" ran off the side of a 360-pixel card and hid the name.
fn action_lines(action: &Action) -> (SharedString, SharedString) {
    match action.kind {
        ActionKind::CreateFolder => (
            SharedString::from(t!("smart.op_folder").into_owned()),
            SharedString::from(leaf(&action.path)),
        ),
        ActionKind::CreateFile => (
            SharedString::from(t!("smart.op_file").into_owned()),
            SharedString::from(leaf(&action.path)),
        ),
        ActionKind::MoveFile => {
            let to = action
                .to
                .as_ref()
                .map_or_else(String::new, |path| leaf(path));
            (
                SharedString::from(t!("smart.op_move_to", to = to).into_owned()),
                SharedString::from(leaf(&action.path)),
            )
        }
        ActionKind::RenameFile => (
            SharedString::from(
                t!(
                    "smart.op_rename_to",
                    name = action.name.clone().unwrap_or_default()
                )
                .into_owned(),
            ),
            SharedString::from(leaf(&action.path)),
        ),
        ActionKind::MoveToTrash => (
            SharedString::from(t!("smart.op_trash").into_owned()),
            SharedString::from(leaf(&action.path)),
        ),
        ActionKind::CopyFile => {
            let to = action
                .to
                .as_ref()
                .map_or_else(String::new, |path| leaf(path));
            (
                SharedString::from(t!("smart.op_copy_to", to = to).into_owned()),
                SharedString::from(leaf(&action.path)),
            )
        }
        ActionKind::AddToShelf => (
            SharedString::from(t!("smart.op_shelf").into_owned()),
            SharedString::from(leaf(&action.path)),
        ),
        ActionKind::RemoveFromShelf => (
            SharedString::from(t!("smart.op_off_shelf").into_owned()),
            SharedString::from(leaf(&action.path)),
        ),
        ActionKind::ClearShelf => (
            SharedString::from(t!("smart.op_empty_shelf").into_owned()),
            SharedString::from(String::new()),
        ),
        ActionKind::OpenFolder => (
            SharedString::from(t!("smart.op_open_folder").into_owned()),
            SharedString::from(leaf(&action.path)),
        ),
        ActionKind::GoBack => (
            SharedString::from(t!("smart.op_back").into_owned()),
            SharedString::from(String::new()),
        ),
        ActionKind::RunCommand => (
            SharedString::from(t!("smart.op_command").into_owned()),
            SharedString::from(action.name.clone().unwrap_or_default()),
        ),
        ActionKind::ShellVerb => (
            SharedString::from(
                t!(
                    "smart.op_verb",
                    verb = action.name.clone().unwrap_or_default()
                )
                .into_owned(),
            ),
            SharedString::from(leaf(&action.path)),
        ),
    }
}

/// Whether an extension is one of the video kinds the shelf suggestion counts.
fn is_video(ext: &str) -> bool {
    matches!(
        ext,
        "mp4" | "mkv" | "avi" | "mov" | "webm" | "m4v" | "wmv" | "flv" | "ts" | "mpg" | "mpeg"
    )
}

/// Whether an extension is one of the picture kinds the "tidy the pictures" suggestion counts.
fn is_image(ext: &str) -> bool {
    matches!(
        ext,
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "heic" | "tif" | "tiff" | "avif"
    )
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
            scroll: ScrollHandle::new(),
            note: None,
            note_failed: false,
            apply_pending: false,
            thinking: false,
            started: None,
            last_step: None,
            progress_seen: 0,
            search_seq: 0,
            phase: 0,
            generation: 0,
            needs_key: false,
            offline_refused: None,
            consent_ask: None,
            consented: false,
            wait_left: None,
            last_text: String::new(),
            in_flight: None,
            refocus: false,
            pattern: None,
            _input_events: cx.subscribe(
                &input,
                |this: &mut Self, _input, event: &InputEvent, cx| {
                    match event {
                        InputEvent::Confirm => this.send(cx),
                        // The send button lights up only while there is something to send, so the
                        // panel redraws with every keystroke.
                        InputEvent::Changed => cx.notify(),
                        InputEvent::Cancel => {}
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

    /// Sends `text` itself, and empties the box through `cx.defer`: a send can arrive from the
    /// field's own key event, and the field cannot be written while it is telling us about itself.
    fn send_text(&mut self, text: String, cx: &mut Context<Self>) {
        let text = text.trim().to_owned();
        if text.is_empty() {
            return;
        }
        // One message at a time. While a step is in flight the box takes no keys and the send
        // button is out, so this is the click that was already in the air when the lock came on.
        if self.thinking {
            return;
        }
        // "نفّذ": the batch the assistant proposed runs. It is the one word the answer names, and
        // the box he is typing in is the one control the panel always has.
        if arke_smart_assist::local::is_apply_word(&text)
            && SmartAssist::global(cx).plan().is_some()
        {
            self.lines.push(Line {
                from_user: true,
                text: SharedString::from(text),
                failed: false,
            });
            let input = self.input.clone();
            cx.defer(move |cx| {
                input.update(cx, |input, cx| input.set_text("", cx));
            });
            self.apply_pending = true;
            cx.notify();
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
        // The "no internet" switch is the engine's to apply, and it applies it after the local
        // layer: counting a folder, naming the file in it and the local plans all work with the
        // network off, and refusing the message here would have thrown that away before the layer
        // ever saw it. What the engine refuses comes back as `Outcome::Offline`, with the button
        // that turns the switch off.
        self.last_text = text.clone();
        // Whether the words are the box's own: those are the ones it gives up now, and the ones
        // it takes back if the step never left.
        let from_box = self.input.read(cx).text().trim() == text;
        if from_box {
            self.in_flight = Some(text.clone());
            self.refocus = true;
        }
        self.note = None;
        self.note_failed = false;
        self.needs_key = false;
        self.offline_refused = None;
        self.lines.push(Line {
            from_user: true,
            text: SharedString::from(text.clone()),
            failed: false,
        });
        // The box empties the moment the message is in the chat: a copy left in the field reads
        // as a second message, waiting to be sent. Deferred because a send can arrive from the
        // box's own key event, and the field cannot be written while it is telling us about it.
        if from_box {
            let input = self.input.clone();
            cx.defer(move |cx| {
                input.update(cx, |input, cx| input.set_text("", cx));
            });
        }
        self.thinking = true;
        self.started = Some(Instant::now());
        self.last_step = Some(Instant::now());
        self.phase = 0;
        self.to_the_end();
        cx.notify();
        self.tick(cx);
        self.begin_on_background(text, ctx, listing, cx);
    }

    /// Gives the box the words of a message that never went out: the crate asked for a yes
    /// first, so the question took the line's place and the words would otherwise be lost.
    fn put_back(&mut self, cx: &mut Context<Self>) {
        let Some(text) = self.in_flight.take() else {
            return;
        };
        let input = self.input.clone();
        cx.defer(move |cx| {
            input.update(cx, |input, cx| {
                if input.text().trim().is_empty() {
                    input.set_text(text, cx);
                }
            });
        });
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
        let generation = self.generation;
        // What is on the shelf, for a talk-mode answer. Read here: the background thread has no
        // window to ask the app anything with.
        let shelf_len =
            crate::shelf::ShelfStore::global_ref(cx).map_or(0, |shelf| shelf.shelf().len());
        cx.spawn(async move |this, cx| {
            let step = cx
                .background_executor()
                .spawn(async move {
                    let host = ListingHost(listing, shelf_len);
                    let mut slot = handle.lock();
                    match slot.as_mut() {
                        Some(assist) => assist.begin(&text, &ctx, &host),
                        None => Step::Failed(Outcome::Error(not_ready())),
                    }
                })
                .await;
            let _ = this.update_in(cx, |page, window, cx| {
                page.walk(step, generation, window, cx);
            });
        })
        .detach();
    }

    /// A step's answer, back to the assistant on a thread of its own.
    fn feed_on_background(
        &mut self,
        result: serde_json::Value,
        generation: u64,
        cx: &mut Context<Self>,
    ) {
        let handle = SmartAssist::global(cx).handle();
        let listing = listing_of(cx, &self.pane);
        let shelf_len =
            crate::shelf::ShelfStore::global_ref(cx).map_or(0, |shelf| shelf.shelf().len());
        cx.spawn(async move |this, cx| {
            let step = cx
                .background_executor()
                .spawn(async move {
                    let host = ListingHost(listing, shelf_len);
                    let mut slot = handle.lock();
                    match slot.as_mut() {
                        Some(assist) => assist.feed(result, &host),
                        None => Step::Failed(Outcome::Error(not_ready())),
                    }
                })
                .await;
            let _ = this.update_in(cx, |page, window, cx| {
                page.walk(step, generation, window, cx);
            });
        })
        .detach();
    }

    /// One step after another: a search goes to the index on a background task, the shelf takes
    /// its paths here, and everything else is the crate's.
    fn walk(&mut self, step: Step, generation: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.last_step = Some(Instant::now());
        // Stopped while this step was on its way: its answer is not this conversation's any more.
        if generation != self.generation {
            return;
        }
        match step {
            Step::Done(answer) => {
                self.thinking = false;
                self.started = None;
                self.in_flight = None;
                if !answer.text.trim().is_empty() {
                    self.lines.push(Line {
                        from_user: false,
                        text: SharedString::from(answer.text),
                        failed: false,
                    });
                }
                if answer.plan.is_some() {
                    if SmartAssist::global(cx)
                        .settings()
                        .effective_mode()
                        .applies_without_preview()
                    {
                        // Quick Apply: the mode's whole point is that the plan runs without the
                        // card. What the card would have offered still holds — an item the gate
                        // refused isn't runnable — and the batch keeps its one Undo.
                        self.run_plan(window, cx);
                    } else {
                        self.note = Some(SharedString::from(t!("smart.card_ready").into_owned()));
                        self.note_failed = false;
                        self.needs_key = false;
                        self.offline_refused = None;
                    }
                }
                self.wait_left = None;
                self.to_the_end();
                cx.notify();
            }
            Step::Failed(outcome) => {
                self.thinking = false;
                self.started = None;
                self.wait_left = None;
                match outcome {
                    // Not a note under the chat: a failure looks like a failure, and the button
                    // under it sends the same message again.
                    Outcome::Error(said) => {
                        self.in_flight = None;
                        self.lines.push(Line {
                            from_user: false,
                            text: SharedString::from(said),
                            failed: true,
                        });
                    }
                    Outcome::Wait(wait) => {
                        self.in_flight = None;
                        // A raw number is not an answer: "wait 66250 seconds" is Google saying the
                        // key is spent for the day, and counting it down for eighteen hours helps
                        // nobody. A long wait becomes one sentence and the button that tries
                        // again; a short one keeps its countdown.
                        if wait > LONG_WAIT {
                            if let Some(line) = self.lines.last_mut() {
                                line.failed = true;
                            }
                            self.wait_left = None;
                            self.note =
                                Some(SharedString::from(t!("smart.wait_long").into_owned()));
                            self.note_failed = true;
                        } else {
                            self.wait_left = Some(wait);
                        }
                    }
                    Outcome::NeedsConsent { files } => {
                        self.consent_ask = Some(files);
                        // The message wasn't sent: the question takes its place in the chat, and
                        // the words go back in the box rather than out with it.
                        self.lines.pop();
                        self.put_back(cx);
                    }
                    other => {
                        self.in_flight = None;
                        self.note_failed = !matches!(other, Outcome::Answered(_));
                        self.needs_key = matches!(other, Outcome::NeedsKey);
                        let refused =
                            matches!(&other, Outcome::Offline).then(|| self.last_text.clone());
                        self.offline_refused = refused;
                        self.note = Some(note_for(other));
                        // Every failure offers the way back: the same words again.
                        if self.note_failed
                            && let Some(line) = self.lines.last_mut()
                        {
                            line.failed = true;
                        }
                    }
                }
                self.to_the_end();
                cx.notify();
            }
            Step::Ask(ToolAsk::Search(filter)) => {
                // A search of the index that never comes back (a build in progress, a request
                // that went nowhere) would hold the message for ever: it gets a limit of its
                // own, and the message goes on without it. The answer that lands late is
                // dropped, so the model never gets two results for one call.
                self.search_seq = self.search_seq.wrapping_add(1);
                let seq = self.search_seq;
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(SEARCH_LIMIT).await;
                    let _ = this.update(cx, |page, cx| {
                        if page.search_seq != seq || !page.thinking {
                            return;
                        }
                        page.search_seq = page.search_seq.wrapping_add(1);
                        log::warn!("smart assist: the index search did not answer in time");
                        page.note = None;
                        page.feed_on_background(
                            serde_json::json!({ "found": 0, "files": [] }),
                            generation,
                            cx,
                        );
                    });
                })
                .detach();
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
                    self.feed_on_background(
                        serde_json::json!({ "found": 0, "files": [] }),
                        generation,
                        cx,
                    );
                    return;
                };
                self.note = Some(SharedString::from(t!("smart.searching").into_owned()));
                self.note_failed = false;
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
                                // The search's own hits carry a time as well: "the ones changed
                                // this month" has to work from a search, not only from the
                                // folder's list.
                                "d": day_of(hit.modified),
                            })
                        })
                        .collect();
                    let result = serde_json::json!({ "found": files.len(), "files": files });
                    let _ = this.update(cx, |page, cx| {
                        // The limit above already answered for this call: a second answer would
                        // be a second result for one call.
                        if page.search_seq != seq {
                            return;
                        }
                        page.search_seq = page.search_seq.wrapping_add(1);
                        page.note = None;
                        page.feed_on_background(result, generation, cx);
                    });
                })
                .detach();
            }
            Step::Ask(ToolAsk::Stage(paths)) => {
                let shelf = crate::shelf::ShelfStore::global(cx);
                let staged = shelf.update(cx, |shelf, cx| {
                    // A folder on the shelf is a folder: the store keeps that bit, and a folder
                    // filed as a file is a row that opens the wrong thing.
                    let items = paths.into_iter().map(|path| {
                        let is_dir = std::fs::metadata(&path).is_ok_and(|meta| meta.is_dir());
                        (path, is_dir)
                    });
                    shelf.add(items, cx)
                });
                self.feed_on_background(serde_json::json!({ "staged": staged }), generation, cx);
            }
        }
    }

    /// Runs the plan the crate just made, without showing it first: Quick Apply's path. The plan
    /// is taken out of the global before the batch is built, so its borrow ends first.
    fn run_plan(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(plan) = SmartAssist::global(cx).take_plan() else {
            return;
        };
        // A command the user asked for by name runs exactly as its menu item does.
        let wanted: Vec<SharedString> = plan
            .items
            .iter()
            .filter(|item| item.action.kind == ActionKind::RunCommand && item.runnable())
            .filter_map(|item| item.action.name.clone().map(SharedString::from))
            .collect();
        if !wanted.is_empty() {
            for id in wanted {
                if let Some(command) = crate::commands::find(id.as_str()) {
                    let action = command.action();
                    window.dispatch_action(action, cx);
                }
            }
            self.note = None;
            self.note_failed = false;
            cx.notify();
            return;
        }
        // A folder that was asked for is opened here: navigation is the pane's, not the queue's.
        if let Some(back) = plan
            .items
            .iter()
            .find(|item| item.action.kind == ActionKind::GoBack && item.runnable())
        {
            let _ = back;
            let workspace = self.workspace.clone();
            let _ = workspace.update(cx, |ws, cx| {
                let view = ws.active_view().clone();
                view.update(cx, |explorer, cx| {
                    explorer.go_back(&crate::explorer::GoBack, window, cx);
                });
            });
            self.note = None;
            self.note_failed = false;
            cx.notify();
            return;
        }
        if let Some(open) = plan
            .items
            .iter()
            .find(|item| item.action.kind == ActionKind::OpenFolder && item.runnable())
        {
            let path = open.action.path.clone();
            let workspace = self.workspace.clone();
            let _ = workspace.update(cx, |ws, cx| {
                let view = ws.active_view().clone();
                view.update(cx, |explorer, cx| {
                    explorer.navigate(path, arke_core::NavKind::New, cx);
                });
            });
            self.note = None;
            self.note_failed = false;
            cx.notify();
            return;
        }
        let steps =
            crate::smart_assist::batch_ops(cx, plan, |path| std::fs::metadata(path).is_ok());
        if steps.is_empty() {
            // Every item was refused or clashed: say so rather than run nothing quietly.
            self.note = Some(SharedString::from(t!("smart.quick_nothing").into_owned()));
            self.note_failed = true;
            cx.notify();
            return;
        }
        let count = steps.len();
        let workspace = self.workspace.clone();
        let _ = workspace.update(cx, |ws, cx| {
            let view = ws.active_view().clone();
            for op in steps {
                view.update(cx, |explorer, cx| {
                    explorer.run_op(op, crate::explorer::ops::OpFollowUp::default(), cx);
                });
            }
        });
        self.lines.push(Line {
            from_user: false,
            text: SharedString::from(t!("smart.quick_ran", count = count).into_owned()),
            failed: false,
        });
        self.note = None;
        self.note_failed = false;
        self.needs_key = false;
        self.offline_refused = None;
        self.to_the_end();
        cx.notify();
    }

    /// Brings the chat to its last line: the answer is at the bottom, and a column that stayed
    /// at the top would hide it under the composer.
    fn to_the_end(&mut self) {
        self.scroll.scroll_to_bottom();
    }

    /// Keeps the thinking row moving while a step is in flight: the dots step, the seconds count,
    /// and the row goes with the answer. One loop per send, and it ends when the step does.
    fn tick(&mut self, cx: &mut Context<Self>) {
        if !self.thinking {
            return;
        }
        let generation = self.generation;
        // Nothing waits for ever: a step that has not come back in the wait the settings page
        // writes plus a grace is let go here, with a line the user can read and the button that
        // sends the same message again. This lives in the window's own loop, not on a timer of
        // its own, so a busy background thread cannot starve it.
        // The transport's own wait, twice, plus a grace: one step can make two calls (a stream
        // and then a plain one when the stream fails early), so the window has to be at least
        // that long. A piece of the answer arriving resets it, so this is the backstop for a
        // line that went quiet, not the length of an answer.
        let limit = Duration::from_secs(u64::from(SmartAssist::global(cx).settings().timeout_s))
            .saturating_mul(2)
            .saturating_add(Duration::from_secs(40));
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let keep = this.update(cx, |page, cx| {
                    if !page.thinking || page.generation != generation {
                        return false;
                    }
                    // A piece of the answer that arrived since the last tick is progress, not
                    // silence: the limit starts again from it.
                    let progress = SmartAssist::global(cx).progress();
                    if progress != page.progress_seen {
                        page.progress_seen = progress;
                        page.last_step = Some(Instant::now());
                    }
                    if page.last_step.is_some_and(|last| last.elapsed() > limit) {
                        page.generation = page.generation.wrapping_add(1);
                        page.thinking = false;
                        page.started = None;
                        page.last_step = None;
                        page.in_flight = None;
                        page.refocus = true;
                        page.note = None;
                        page.note_failed = false;
                        page.lines.push(Line {
                            from_user: false,
                            text: SharedString::from(t!("smart.timed_out").into_owned()),
                            failed: true,
                        });
                        page.to_the_end();
                        cx.notify();
                        return false;
                    }
                    page.phase = page.phase.wrapping_add(1) % 3;
                    cx.notify();
                    true
                });
                if !matches!(keep, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    /// The wait, said where the answer will be: the assistant's mark, three dots that step, the
    /// seconds counted, what it is doing now, and, once it has taken a while, the way to stop.
    fn thinking_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let waited = self.started.map_or(Duration::ZERO, |start| start.elapsed());
        let seconds = waited.as_secs();
        let words = if seconds < 4 {
            t!("smart.thinking")
        } else if seconds < 12 {
            t!("smart.thinking_files")
        } else {
            t!("smart.thinking_answer")
        };
        let lit = usize::from(self.phase % 3);
        let mut dots: Vec<AnyElement> = Vec::with_capacity(3);
        for at in 0..3_usize {
            dots.push(
                div()
                    .size(px(5.))
                    .flex_none()
                    .rounded(theme::r_4())
                    .bg(theme::signal())
                    .opacity(if at == lit { 1. } else { 0.3 })
                    .into_any_element(),
            );
        }
        div()
            .flex()
            .items_start()
            .gap(theme::s_8())
            .child(
                div()
                    .mt(theme::s_2())
                    .size(px(22.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(theme::r_4())
                    .bg(theme::signal_wash())
                    .child(
                        svg()
                            .path(Icon::Bolt.path())
                            .size(px(12.))
                            .text_color(theme::signal()),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(theme::s_6())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(theme::s_6())
                            .px(theme::s_10())
                            .py(theme::s_6())
                            .rounded(theme::r_12())
                            .bg(theme::wash())
                            .child(div().flex().items_center().gap(px(3.)).children(dots))
                            .child(
                                div()
                                    .text_size(theme::fs_12())
                                    .text_color(theme::text_muted())
                                    .child(SharedString::from(words.into_owned())),
                            )
                            .child(
                                div()
                                    .text_size(theme::fs_11())
                                    .text_color(theme::text_subtle())
                                    .child(SharedString::from(
                                        t!("smart.thinking_elapsed", seconds = seconds)
                                            .into_owned(),
                                    )),
                            )
                            // Cancelling the turn itself, not only this page's wait for it: the
                            // assistant stops what it is doing (`smart_assist`), and the row goes
                            // when the answer does not come.
                            .child(
                                Button::new("smart-cancel-turn", t!("smart.cancel").to_string())
                                    .variant(ButtonVariant::Subtle)
                                    .size(ButtonSize::Small)
                                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                        SmartAssist::global(cx).cancel_turn();
                                        this.stop_waiting(cx);
                                    })),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// Stops waiting for the step in flight: the row goes, and an answer still on its way is
    /// dropped when it lands. The crate keeps no handle to abort a request with, so what stops is
    /// the panel's wait, and the line under the chat says exactly that.
    fn stop_waiting(&mut self, cx: &mut Context<Self>) {
        self.generation = self.generation.wrapping_add(1);
        self.thinking = false;
        self.started = None;
        self.in_flight = None;
        self.refocus = true;
        self.note = Some(SharedString::from(t!("smart.stopped").into_owned()));
        self.note_failed = false;
        cx.notify();
    }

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
            self.note_failed = false;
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
        self.note_failed = false;
        cx.notify();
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
                    Err(why) => {
                        page.note = Some(SharedString::from(why));
                        page.note_failed = true;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The suggestions the empty panel offers: made of the folder in front of it, so the panel
    /// offers what this folder can actually be asked for instead of three fixed sentences.
    fn suggestions(&self, cx: &App) -> Vec<Suggestion> {
        let listing = listing_of(cx, &self.pane);
        let selected = self.pane.read(cx).selected_targets().len();
        let mut out: Vec<Suggestion> = Vec::new();
        if selected >= 2 {
            out.push(Suggestion {
                icon: Icon::Rename,
                title: SharedString::from(t!("smart.sug_pattern").into_owned()),
                hint: SharedString::from(
                    t!("smart.sug_pattern_hint", count = selected).into_owned(),
                ),
                fills: "سمّي الملفات المحددة بنمط مرتب",
            });
        }
        let videos = listing
            .entries
            .iter()
            .filter(|entry| is_video(&entry.ext))
            .count();
        if videos > 0 {
            out.push(Suggestion {
                icon: Icon::Shelf,
                title: SharedString::from(t!("smart.sug_shelf").into_owned()),
                hint: SharedString::from(t!("smart.sug_shelf_hint", count = videos).into_owned()),
                fills: "جمّعلي الفيديوهات على الرف",
            });
        }
        let big = listing
            .entries
            .iter()
            .filter(|entry| !entry.folder && entry.size >= BIG_FILE)
            .count();
        if big > 0 {
            out.push(Suggestion {
                icon: Icon::Dimensions,
                title: SharedString::from(t!("smart.sug_big").into_owned()),
                hint: SharedString::from(t!("smart.sug_big_hint", count = big).into_owned()),
                fills: "هاتلي الملفات الكبيرة",
            });
        }
        let images = listing
            .entries
            .iter()
            .filter(|entry| is_image(&entry.ext))
            .count();
        if images >= 3 && out.len() < 3 {
            out.push(Suggestion {
                icon: Icon::Image,
                title: SharedString::from(t!("smart.sug_images").into_owned()),
                hint: SharedString::from(t!("smart.sug_images_hint", count = images).into_owned()),
                fills: "رتّبلي الصور بالسنة والشهر",
            });
        }
        if out.len() < 3 && !listing.entries.is_empty() {
            out.push(Suggestion {
                icon: Icon::Sort,
                title: SharedString::from(t!("smart.sug_tidy").into_owned()),
                hint: SharedString::from(
                    t!("smart.sug_tidy_hint", count = listing.entries.len()).into_owned(),
                ),
                fills: "رتّب المجلد ده",
            });
        }
        if out.is_empty() {
            out.push(Suggestion {
                icon: Icon::Folder,
                title: SharedString::from(t!("smart.sug_empty").into_owned()),
                hint: SharedString::from(t!("smart.sug_empty_hint").into_owned()),
                fills: "المجلد ده فاضي، أعمل فيه إيه؟",
            });
        }
        out.truncate(3);
        out
    }

    /// The header: the mark, the name, the mode it may act in, and the two ways out — the
    /// settings page and closing the panel.
    fn header(&self, cx: &mut Context<Self>) -> AnyElement {
        let settings = SmartAssist::global(cx).settings();
        let mode = settings.effective_mode();
        // The switch is on: the panel says so where the title is, so an assistant that refuses
        // every message is not mistaken for a broken one.
        let offline = settings.offline;
        let workspace = self.workspace.clone();
        let pane = self.pane.clone();
        div()
            .flex()
            .items_center()
            .gap(theme::s_8())
            .px(theme::s_12())
            .h(theme::h_ctl() + theme::s_8())
            .flex_none()
            .border_b_1()
            .border_color(theme::divider())
            .child(
                div()
                    .size(px(26.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(theme::r_8())
                    .bg(theme::signal_wash())
                    .child(
                        svg()
                            .path(Icon::Bolt.path())
                            .size(px(14.))
                            .text_color(theme::signal()),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(theme::fs_14())
                    .font_weight(theme::FW_STRONG)
                    .child(SharedString::from(t!("smart.title").into_owned())),
            )
            .when(offline, |head| {
                head.child(
                    div()
                        .flex_none()
                        .px(theme::s_6())
                        .py(px(2.))
                        .rounded(theme::r_8())
                        .bg(theme::wash_strong())
                        .text_size(theme::fs_11())
                        .text_color(theme::text_subtle())
                        .child(SharedString::from(t!("smart.offline_badge").into_owned())),
                )
            })
            .child(
                div()
                    .flex_none()
                    .px(theme::s_6())
                    .h(px(18.))
                    .flex()
                    .items_center()
                    .rounded(theme::r_4())
                    .bg(theme::wash())
                    .text_size(theme::fs_11())
                    .text_color(theme::text_muted())
                    .child(mode_name(mode)),
            )
            .child(div().flex_1())
            .child(
                IconButton::new(
                    "smart-settings",
                    Icon::Settings,
                    t!("smart.open_settings").to_string(),
                )
                .size(IconButtonSize::Compact)
                .on_click(move |_, window, cx| {
                    let workspace = workspace.clone();
                    let _ = workspace.update(cx, |workspace, cx| {
                        workspace.open_settings_smart_assist(window, cx);
                    });
                }),
            )
            .child(
                IconButton::new("smart-close", Icon::Close, t!("smart.close").to_string())
                    .size(IconButtonSize::Compact)
                    .on_click(move |_, _, cx| {
                        let _ = pane.update(cx, |explorer, cx| {
                            explorer.assistant = None;
                            cx.notify();
                        });
                    }),
            )
            .into_any_element()
    }

    /// The line under the header: which folder these questions are about, how much is in it, and
    /// whether the assistant may read the names without asking. Without it the panel is a chat
    /// with no subject.
    fn context_line(&self, cx: &App) -> AnyElement {
        let path = self.pane.read(cx).display_path().map(PathBuf::from);
        let folder = path.as_ref().and_then(|path| path.file_name()).map_or_else(
            || t!("sidebar.this_pc").into_owned(),
            |name| name.to_string_lossy().into_owned(),
        );
        let entries = self.pane.read(cx).view().map_or(0, |entries| entries.len());
        let selected = self.pane.read(cx).selected_targets().len();
        let auto = SmartAssist::global(cx).settings().attach == AttachMode::Auto;
        let mut line = t!("smart.context_files", folder = folder, files = entries).into_owned();
        if selected > 0 {
            line.push_str(&t!("smart.context_selected", count = selected).into_owned());
        }
        if auto {
            line.push_str(&t!("smart.context_auto").into_owned());
        }
        div()
            .flex()
            .items_center()
            .gap(theme::s_6())
            .px(theme::s_12())
            .h(px(28.))
            .flex_none()
            .border_b_1()
            .border_color(theme::divider())
            .text_size(theme::fs_11())
            .text_color(theme::text_subtle())
            .child(svg().path(Icon::Folder.path()).size(theme::icon_sm()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis_middle()
                    .child(SharedString::from(line)),
            )
            .into_any_element()
    }

    /// Before the first question: what the assistant is for, and the three things this folder
    /// most invites.
    fn empty_state(&self, cx: &mut Context<Self>) -> AnyElement {
        if !SmartAssist::global(cx).has_key() {
            return self.key_block(cx);
        }
        let suggestions = self.suggestions(cx);
        let mut rows: Vec<AnyElement> = Vec::with_capacity(suggestions.len());
        for (at, suggestion) in suggestions.into_iter().enumerate() {
            let fills = suggestion.fills;
            rows.push(
                div()
                    .id(("smart-suggestion", at))
                    .flex()
                    .items_center()
                    .gap(theme::s_8())
                    .px(theme::s_8())
                    .py(theme::s_6())
                    .rounded(theme::r_8())
                    .cursor_pointer()
                    .hover(|style| style.bg(theme::wash()))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.input
                            .update(cx, |input, cx| input.set_text(fills.to_owned(), cx));
                        let focus = this.focus.clone();
                        window.focus(&focus, cx);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .size(px(24.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(theme::r_4())
                            .bg(theme::wash())
                            .child(
                                svg()
                                    .path(suggestion.icon.path())
                                    .size(theme::icon_sm())
                                    .text_color(theme::text_muted()),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(theme::fs_13())
                                    .text_color(theme::text())
                                    .overflow_hidden()
                                    .text_ellipsis_middle()
                                    .child(suggestion.title),
                            )
                            .child(
                                div()
                                    .text_size(theme::fs_11())
                                    .text_color(theme::text_subtle())
                                    .overflow_hidden()
                                    .text_ellipsis_middle()
                                    .child(suggestion.hint),
                            ),
                    )
                    .into_any_element(),
            );
        }
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(theme::s_6())
            .pt(theme::s_20())
            .px(theme::s_4())
            .child(
                div()
                    .size(px(44.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(theme::r_card())
                    .bg(theme::signal_wash())
                    .child(
                        svg()
                            .path(Icon::Bolt.path())
                            .size(px(22.))
                            .text_color(theme::signal()),
                    ),
            )
            .child(
                div()
                    .mt(theme::s_4())
                    .text_size(theme::fs_15())
                    .font_weight(theme::FW_STRONG)
                    .child(SharedString::from(t!("smart.empty_title").into_owned())),
            )
            .child(
                div()
                    .text_center()
                    .text_size(theme::fs_12())
                    .text_color(theme::text_subtle())
                    .child(SharedString::from(t!("smart.empty_body").into_owned())),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(theme::s_2())
                    .mt(theme::s_12())
                    .children(rows),
            )
            .into_any_element()
    }

    /// The empty panel without a key: what the assistant is, what it needs, and the one press that
    /// puts the key in. Three suggestions it could not answer would be a promise the panel cannot
    /// keep on a first run.
    fn key_block(&self, _cx: &mut Context<Self>) -> AnyElement {
        let workspace = self.workspace.clone();
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(theme::s_6())
            .pt(theme::s_20())
            .px(theme::s_4())
            .child(
                div()
                    .size(px(44.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(theme::r_card())
                    .bg(theme::signal_wash())
                    .child(
                        svg()
                            .path(Icon::Bolt.path())
                            .size(px(22.))
                            .text_color(theme::signal()),
                    ),
            )
            .child(
                div()
                    .mt(theme::s_4())
                    .text_size(theme::fs_15())
                    .font_weight(theme::FW_STRONG)
                    .child(SharedString::from(t!("smart.key_block_title").into_owned())),
            )
            .child(
                div()
                    .text_center()
                    .text_size(theme::fs_12())
                    .text_color(theme::text_subtle())
                    .child(SharedString::from(t!("smart.key_block_body").into_owned())),
            )
            .child(
                div().mt(theme::s_12()).child(
                    Button::new("smart-key-open", t!("smart.key_block_open").to_string())
                        .variant(ButtonVariant::Primary)
                        .size(ButtonSize::Regular)
                        .on_click(move |_, window, cx| {
                            let workspace = workspace.clone();
                            let _ = workspace.update(cx, |workspace, cx| {
                                workspace.open_settings_smart_assist(window, cx);
                            });
                        }),
                ),
            )
            .into_any_element()
    }

    /// One line of the chat: the user's own in a bubble at the start edge, the answer as text
    /// with the assistant's mark beside it and the way to copy it.
    fn turn(&self, at: usize, line: &Line) -> AnyElement {
        if line.from_user {
            return div()
                .flex()
                .justify_start()
                .child(
                    div()
                        .max_w(px(BUBBLE))
                        .px(theme::s_10())
                        .py(theme::s_6())
                        .rounded(theme::r_12())
                        .bg(theme::wash_strong())
                        .text_size(theme::fs_13())
                        .child(line.text.clone()),
                )
                .into_any_element();
        }
        if line.failed {
            // The assistant's mark is for what it said; a failure is the panel's, in the error
            // colour and without a copy button, because there is nothing to copy.
            return div()
                .flex()
                .items_start()
                .gap(theme::s_8())
                .child(
                    div().mt(theme::s_2()).flex_none().child(
                        svg()
                            .path(Icon::Warning.path())
                            .size(theme::icon_sm())
                            .text_color(theme::danger()),
                    ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(theme::fs_13())
                        .text_color(theme::danger())
                        .child(line.text.clone()),
                )
                .into_any_element();
        }
        let text = line.text.clone();
        div()
            .flex()
            .items_start()
            .gap(theme::s_8())
            .child(
                div()
                    .mt(theme::s_2())
                    .size(px(22.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(theme::r_4())
                    .bg(theme::signal_wash())
                    .child(
                        svg()
                            .path(Icon::Bolt.path())
                            .size(px(12.))
                            .text_color(theme::signal()),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(theme::s_2())
                    .child(div().text_size(theme::fs_13()).child(line.text.clone()))
                    .child(
                        div().flex().items_center().child(
                            IconButton::new(
                                ("smart-copy", at),
                                Icon::Copy,
                                t!("smart.copy").to_string(),
                            )
                            .size(IconButtonSize::Small)
                            .quiet()
                            .on_click(move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
                            }),
                        ),
                    ),
            )
            .into_any_element()
    }

    /// The preview card, when the crate has a plan for this window: one row per change, its name
    /// over what happens to it, and one button that runs what is ticked.
    fn plan_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let plan = SmartAssist::global(cx).plan()?;
        let total = plan.items.len();
        let ticked = plan.items.iter().filter(|item| item.selected).count();
        let page = cx.entity().downgrade();
        let mut rows: Vec<AnyElement> = Vec::with_capacity(total);
        for (at, item) in plan.items.iter().enumerate() {
            let (verb, name) = action_lines(&item.action);
            let on = item.selected;
            let refused = item.refused.is_some();
            let redraw = page.clone();
            rows.push(
                div()
                    .when(refused, |row| row.opacity(0.5))
                    .child(
                        Checkbox::new(("smart-plan", at), name.clone(), on)
                            .disabled(refused)
                            .on_toggle(move |on, _window, cx| {
                                SmartAssist::global(cx).tick(at, on);
                                if let Some(page) = redraw.upgrade() {
                                    let _ = page.update(cx, |page, cx| {
                                        page.note = None;
                                        cx.notify();
                                    });
                                }
                            })
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_size(theme::fs_13())
                                            .overflow_hidden()
                                            .text_ellipsis_middle()
                                            .child(name),
                                    )
                                    .child(
                                        div()
                                            .text_size(theme::fs_11())
                                            .text_color(theme::text_subtle())
                                            .overflow_hidden()
                                            .text_ellipsis_middle()
                                            .child(verb),
                                    ),
                            )
                            .into_any_element(),
                    )
                    .into_any_element(),
            );
        }
        let select_all = page.clone();
        let select_none = page.clone();
        let workspace = self.workspace.clone();
        let apply_page = page.clone();
        Some(
            div()
                .flex()
                .flex_col()
                .rounded(theme::r_12())
                .border_1()
                .border_color(theme::line())
                .bg(theme::card_raised())
                .shadow(theme::elev_1())
                .overflow_hidden()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(theme::s_6())
                        .px(theme::s_12())
                        .h(px(34.))
                        .border_b_1()
                        .border_color(theme::divider())
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(theme::fs_12())
                                .font_weight(theme::FW_STRONG)
                                .child(SharedString::from(
                                    t!("smart.plan_ready", count = total).into_owned(),
                                )),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_size(theme::fs_11())
                                .text_color(theme::text_subtle())
                                .child(SharedString::from(
                                    t!("smart.plan_ticked", ticked = ticked, total = total)
                                        .into_owned(),
                                )),
                        ),
                )
                .children(rows)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(theme::s_4())
                        .px(theme::s_8())
                        .py(theme::s_6())
                        .bg(theme::wash())
                        .child(
                            Button::new("smart-apply", t!("smart.apply").to_string())
                                .variant(ButtonVariant::Primary)
                                .size(ButtonSize::Small)
                                .disabled(ticked == 0)
                                .on_click(move |_, _, cx| {
                                    // The plan is taken out of the global first, so the borrow of
                                    // the context ends before the batch is built: `batch_ops`
                                    // needs the context mutably (the undo entry goes into the
                                    // history).
                                    let Some(plan) = SmartAssist::global(cx).take_plan() else {
                                        return;
                                    };
                                    let steps = crate::smart_assist::batch_ops(cx, plan, |path| {
                                        std::fs::metadata(path).is_ok()
                                    });
                                    if steps.is_empty() {
                                        return;
                                    }
                                    let _ = workspace.update(cx, |ws, cx| {
                                        let view = ws.active_view().clone();
                                        for op in steps {
                                            view.update(cx, |explorer, cx| {
                                                explorer.run_op(
                                                    op,
                                                    crate::explorer::ops::OpFollowUp::default(),
                                                    cx,
                                                );
                                            });
                                        }
                                    });
                                    if let Some(page) = apply_page.upgrade() {
                                        let _ = page.update(cx, |page, cx| {
                                            page.note = None;
                                            page.note_failed = false;
                                            cx.notify();
                                        });
                                    }
                                }),
                        )
                        .child(
                            Button::new("smart-all", t!("smart.select_all").to_string())
                                .variant(ButtonVariant::Subtle)
                                .size(ButtonSize::Small)
                                .on_click(move |_, _, cx| {
                                    SmartAssist::global(cx).tick_all(true);
                                    if let Some(page) = select_all.upgrade() {
                                        let _ = page.update(cx, |_, cx| cx.notify());
                                    }
                                }),
                        )
                        .child(
                            Button::new("smart-none", t!("smart.select_none").to_string())
                                .variant(ButtonVariant::Subtle)
                                .size(ButtonSize::Small)
                                .on_click(move |_, _, cx| {
                                    SmartAssist::global(cx).tick_all(false);
                                    if let Some(page) = select_none.upgrade() {
                                        let _ = page.update(cx, |_, cx| cx.notify());
                                    }
                                }),
                        ),
                )
                .into_any_element(),
        )
    }

    /// The suggested pattern and the names it makes of the selection, with one button that turns
    /// them into one rename the queue runs and one Undo takes back.
    fn pattern_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let ask = self.pattern.as_ref()?;
        let shown: Vec<AnyElement> = ask
            .renames
            .iter()
            .take(4)
            .map(|(path, made)| {
                let was = path
                    .file_name()
                    .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
                div()
                    .text_size(theme::fs_11())
                    .text_color(theme::text_subtle())
                    .overflow_hidden()
                    .text_ellipsis_middle()
                    .child(SharedString::from(format!("{was} → {made}")))
                    .into_any_element()
            })
            .collect();
        let more = ask.renames.len().saturating_sub(shown.len());
        let page = cx.entity();
        let workspace = self.workspace.clone();
        let renames = ask.renames.clone();
        Some(
            div()
                .flex()
                .flex_col()
                .gap(theme::s_4())
                .p(theme::s_12())
                .rounded(theme::r_12())
                .border_1()
                .border_color(theme::line())
                .bg(theme::card_raised())
                .child(
                    div()
                        .text_size(theme::fs_12())
                        .font_weight(theme::FW_STRONG)
                        .child(SharedString::from(t!("smart.pattern_title").into_owned())),
                )
                .child(
                    div()
                        .text_size(theme::fs_13())
                        .child(SharedString::from(ask.pattern.clone())),
                )
                .when(!ask.note.is_empty(), |card| {
                    card.child(
                        div()
                            .text_size(theme::fs_11())
                            .text_color(theme::text_subtle())
                            .child(SharedString::from(ask.note.clone())),
                    )
                })
                .children(shown)
                .when(more > 0, |card| {
                    card.child(
                        div()
                            .text_size(theme::fs_11())
                            .text_color(theme::text_subtle())
                            .child(SharedString::from(
                                t!("smart.pattern_more", count = more).into_owned(),
                            )),
                    )
                })
                .child(
                    Button::new("smart-pattern-apply", t!("smart.pattern_apply").to_string())
                        .variant(ButtonVariant::Primary)
                        .size(ButtonSize::Small)
                        .on_click(move |_, _, cx| {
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
                            // The same rule as the consent buttons: never through the page's own
                            // context.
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
                        }),
                )
                .into_any_element(),
        )
    }

    /// The question the panel asks before it reads a folder's names, and the three answers: yes
    /// once, yes for good, or no.
    fn consent_card(&self, files: usize, cx: &mut Context<Self>) -> AnyElement {
        let page = cx.entity();
        let last_text = self.last_text.clone();
        let allow = {
            let page = page.clone();
            let text = last_text.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                let page = page.clone();
                let text = text.clone();
                cx.spawn(async move |cx| {
                    cx.update(|cx| {
                        let _ = page.update(cx, |page, cx| {
                            page.consented = true;
                            page.consent_ask = None;
                            page.note = None;
                            page.note_failed = false;
                            page.send_text(text, cx);
                            cx.notify();
                        });
                    });
                })
                .detach();
            }
        };
        let allow_always = {
            let page = page.clone();
            let text = last_text.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                SmartAssist::global(cx).change(|settings| settings.attach = AttachMode::Auto);
                let page = page.clone();
                let text = text.clone();
                cx.spawn(async move |cx| {
                    cx.update(|cx| {
                        let _ = page.update(cx, |page, cx| {
                            page.consented = true;
                            page.consent_ask = None;
                            page.note = None;
                            page.note_failed = false;
                            page.send_text(text, cx);
                            cx.notify();
                        });
                    });
                })
                .detach();
            }
        };
        let refuse = {
            let page = page.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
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
            }
        };
        div()
            .flex()
            .flex_col()
            .gap(theme::s_8())
            .p(theme::s_12())
            .rounded(theme::r_12())
            .border_1()
            .border_color(theme::signal_line())
            .bg(theme::card_raised())
            .child(
                div()
                    .text_size(theme::fs_12())
                    .font_weight(theme::FW_STRONG)
                    .child(SharedString::from(t!("smart.consent_title").into_owned())),
            )
            .child(
                div()
                    .text_size(theme::fs_12())
                    .text_color(theme::text_muted())
                    .child(SharedString::from(
                        t!("smart.needs_consent", files = files).into_owned(),
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme::s_6())
                    .child(
                        Button::new("smart-allow", t!("smart.allow").to_string())
                            .variant(ButtonVariant::Primary)
                            .size(ButtonSize::Small)
                            .on_click(allow),
                    )
                    .child(
                        Button::new("smart-refuse", t!("smart.refuse").to_string())
                            .size(ButtonSize::Small)
                            .on_click(refuse),
                    )
                    .child(
                        Button::new("smart-allow-always", t!("smart.allow_always").to_string())
                            .variant(ButtonVariant::Subtle)
                            .size(ButtonSize::Small)
                            .on_click(allow_always),
                    ),
            )
            .into_any_element()
    }

    /// A step that stopped, said in the chat's own voice: a warning mark and the danger color
    /// for what failed, the quiet gray for what is only news.
    fn note_row(&self, note: SharedString) -> AnyElement {
        let failed = self.note_failed;
        div()
            .flex()
            .items_start()
            .gap(theme::s_6())
            .when(failed, |row| {
                row.child(
                    svg()
                        .path(Icon::Warning.path())
                        .size(theme::icon_sm())
                        .text_color(theme::danger()),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(theme::fs_12())
                    .when(failed, |text| text.text_color(theme::danger()))
                    .when(!failed, |text| text.text_color(theme::text_subtle()))
                    .child(note),
            )
            .into_any_element()
    }

    /// The composer: the box, the way to send it, the way to ask for a pattern over the
    /// selection, and the two keys worth knowing at 360 pixels.
    fn composer(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        // A step in flight locks the box: nothing typed, nothing sent, no error to read. The way
        // out is the row's own stop, which is the only control that stays live.
        let busy = self.thinking;
        let typed = !busy && !self.input.read(cx).text().trim().is_empty();
        let focused = !busy && self.input.read(cx).focus_handle(cx).is_focused(window);
        let mode = SmartAssist::global(cx).settings().effective_mode();
        let picked = self.pane.read(cx).selected_targets().len();
        div()
            .flex()
            .flex_col()
            .gap(theme::s_6())
            .px(theme::s_12())
            .py(theme::s_8())
            .flex_none()
            .border_t_1()
            .border_color(theme::divider())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme::s_6())
                    .child(
                        crate::components::field_frame(focused)
                            .flex_1()
                            .min_w_0()
                            .child(if busy {
                                // The box is empty (the message is in the chat), so the field
                                // shows its own placeholder, dimmed, and holds no input at all.
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(theme::fs_12())
                                    .text_color(theme::text_disabled())
                                    .child(SharedString::from(t!("smart.ask").into_owned()))
                                    .into_any_element()
                            } else {
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(self.input.clone())
                                    .into_any_element()
                            })
                            .child(
                                IconButton::new(
                                    "smart-send",
                                    Icon::ArrowUp,
                                    t!("smart.send").to_string(),
                                )
                                .size(IconButtonSize::Small)
                                .disabled(!typed)
                                .icon_color(if typed {
                                    theme::signal()
                                } else {
                                    theme::text_disabled()
                                })
                                .on_click(cx.listener(
                                    |this, _: &ClickEvent, _window, cx| {
                                        this.send(cx);
                                    },
                                )),
                            ),
                    )
                    .child(
                        Button::new("smart-pattern", t!("smart.suggest_pattern").to_string())
                            .size(ButtonSize::Small)
                            .disabled(busy || (picked < 2 && self.pattern.is_none()))
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                this.suggest_pattern(cx);
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme::s_4())
                    .text_size(theme::fs_11())
                    .text_color(theme::text_subtle())
                    .child(Keycap::new("Enter"))
                    .child(SharedString::from(t!("smart.hint_send").into_owned()))
                    .child(div().flex_1())
                    .child(mode_name(mode)),
            )
            .into_any_element()
    }
}

impl Render for AssistantPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.apply_pending) {
            self.run_plan(window, cx);
        }
        let empty = self.lines.is_empty()
            && !self.thinking
            && self.consent_ask.is_none()
            && self.pattern.is_none();
        let mut body: Vec<AnyElement> = Vec::new();
        if empty {
            body.push(self.empty_state(cx));
        } else {
            let lines = std::mem::take(&mut self.lines);
            for (at, line) in lines.iter().enumerate() {
                body.push(self.turn(at, line));
            }
            self.lines = lines;
            if self.thinking {
                body.push(self.thinking_row(cx));
            }
        }
        let card = self.plan_card(cx);
        let pattern = self.pattern_card(cx);
        let consent = self.consent_ask.map(|files| self.consent_card(files, cx));
        let wait = self.wait_left;
        let cancel = cx.entity().downgrade();
        let note = self.note.clone().map(|note| self.note_row(note));
        // The mode the conversation is in, in one short line above the box.
        let mode_line = SmartAssist::global(cx).say_label().map(|label| {
            div()
                .flex()
                .items_center()
                .gap(theme::s_6())
                .px(theme::s_8())
                .child(
                    div()
                        .text_size(theme::fs_11())
                        .text_color(theme::text_subtle())
                        .child(SharedString::from(
                            t!("smart.mode_line", mode = label).into_owned(),
                        )),
                )
                .into_any_element()
        });
        // The way back from a failure: the same message again, from the box it came from.
        let retry = self.lines.last().is_some_and(|line| line.failed).then(|| {
            Button::new("smart-retry", t!("smart.retry").to_string())
                .variant(ButtonVariant::Subtle)
                .size(ButtonSize::Small)
                .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                    let text = this.last_text.clone();
                    this.note = None;
                    this.note_failed = false;
                    this.send_text(text, cx);
                }))
                .into_any_element()
        });
        let offline_way = self.offline_refused.clone().map(|text| {
            Button::new("smart-offline-off", t!("smart.offline_off").to_string())
                .variant(ButtonVariant::Primary)
                .size(ButtonSize::Small)
                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    SmartAssist::global(cx).change(|st| st.offline = false);
                    this.offline_refused = None;
                    this.note = None;
                    this.note_failed = false;
                    this.send_text(text.clone(), cx);
                }))
                .into_any_element()
        });
        let key_way = self.needs_key.then(|| {
            let workspace = self.workspace.clone();
            Button::new("smart-key-note", t!("smart.key_block_open").to_string())
                .variant(ButtonVariant::Primary)
                .size(ButtonSize::Small)
                .on_click(move |_, window, cx| {
                    let workspace = workspace.clone();
                    let _ = workspace.update(cx, |workspace, cx| {
                        workspace.open_settings_smart_assist(window, cx);
                    });
                })
                .into_any_element()
        });
        // The box comes back with the answer, and takes the focus again unless something else
        // has it by then: the panel should not need a click before the next question.
        if !self.thinking && self.refocus {
            self.refocus = false;
            let input = self.input.clone();
            cx.defer_in(window, move |_, window, cx| {
                if window.focused(cx).is_none() {
                    let handle = input.read(cx).focus_handle(cx);
                    window.focus(&handle, cx);
                }
            });
        }
        let header = self.header(cx);
        let context = self.context_line(cx);
        let composer = self.composer(window, cx);
        let scroll = self.scroll.clone();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(header)
            .child(context)
            .child(
                div()
                    .id("smart-chat")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .gap(theme::s_12())
                    .px(theme::s_12())
                    .py(theme::s_10())
                    .overflow_y_scroll()
                    .track_scroll(&scroll)
                    .children(body)
                    .children(pattern)
                    .children(card)
                    .children(consent)
                    .children(wait.map(|wait| {
                        div()
                            .flex()
                            .items_center()
                            .gap(theme::s_6())
                            .child(
                                svg()
                                    .path(Icon::Clock.path())
                                    .size(theme::icon_sm())
                                    .text_color(theme::text_subtle()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(theme::fs_12())
                                    .text_color(theme::text_subtle())
                                    .child(SharedString::from(
                                        t!("smart.wait", seconds = wait.as_secs()).into_owned(),
                                    )),
                            )
                            .child(
                                Button::new("smart-cancel", t!("smart.cancel").to_string())
                                    .variant(ButtonVariant::Subtle)
                                    .size(ButtonSize::Small)
                                    .on_click(move |_, _, cx| {
                                        SmartAssist::global(cx).cancel_wait();
                                        if let Some(page) = cancel.upgrade() {
                                            let _ = page.update(cx, |_, cx| cx.notify());
                                        }
                                    }),
                            )
                            .into_any_element()
                    }))
                    .children(retry)
                    .children(note)
                    .children(mode_line)
                    .children(key_way)
                    .children(offline_way),
            )
            .child(composer)
    }
}

/// The note under the chat for a step that stopped.
fn note_for(outcome: Outcome) -> SharedString {
    match outcome {
        Outcome::NeedsKey => SharedString::from(t!("smart.needs_key").into_owned()),
        Outcome::NeedsConsent { files } => {
            SharedString::from(t!("smart.needs_consent", files = files).into_owned())
        }
        Outcome::Wait(wait) => {
            if wait.as_secs() >= 60 {
                let minutes = wait.as_secs().div_ceil(60);
                SharedString::from(t!("smart.wait_minutes", minutes = minutes).into_owned())
            } else {
                SharedString::from(t!("smart.wait", seconds = wait.as_secs()).into_owned())
            }
        }
        Outcome::Error(err) => SharedString::from(err),
        Outcome::Offline => SharedString::from(t!("smart.offline_line").into_owned()),
        Outcome::Answered(answer) => SharedString::from(answer.text),
    }
}

impl Focusable for AssistantPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::day_of;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    /// The day the crate is told is the calendar day of the moment, not a formatted date.
    #[test]
    fn a_day_is_written_the_way_the_host_reads_it() {
        let at = |secs: u64| Some(UNIX_EPOCH + Duration::from_secs(secs));
        assert_eq!(day_of(at(0)), "1970-01-01");
        assert_eq!(day_of(at(1_797_700_000)), "2026-12-19");
        assert_eq!(day_of(at(1_798_156_800)), "2026-12-25");
        // A moment before the epoch, and one the listing never had: no day at all.
        assert_eq!(day_of(Some(UNIX_EPOCH - Duration::from_secs(86_400))), "");
        assert_eq!(day_of(None), "");
    }
}
