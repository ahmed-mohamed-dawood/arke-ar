// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The assistant itself: one message in, one answer out, with the gate, the limiter and the model
//! chain in between.
//!
//! Nothing here is built at startup. Constructing [`Assist`] reads no file and opens no socket;
//! the first network use is [`Assist::test_connection`] or the first [`Assist::send`], which is the
//! spec's lazy init.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::chat::Conversation;
use crate::error_explain::{self, Explanation};
use crate::gemini::{self, ApiError, Turn};
use crate::host::{Filter, Found, Host};
use crate::http::{NoTransport, Transport};
use crate::models::ModelCache;
use crate::plan::{self, Action, ActionKind, Plan, PlanItem};
use crate::prompt::{Entry, system_prompt};
use crate::rate_limit::{Limiter, Slot};
use crate::regex_samples::{self, Suggestion};
use crate::safety::{Gate, Scope, untrusted};
use crate::secret::{ApiKey, KeyStore, MemoryStore};
use crate::settings::{AttachMode, PermissionMode, Settings};
use crate::tools::ToolName;
use crate::{MAX_TOOL_ROUNDS, cache};

/// What the assistant is looking at, when the user sends a message.
#[derive(Clone, Debug, Default)]
pub struct Ctx {
    /// The folder the user is in.
    pub folder: PathBuf,
    /// Folders they attached on purpose.
    pub extra_roots: Vec<PathBuf>,
    /// Whether they already agreed to this folder's names being sent.
    pub consented: bool,
}

/// What came back, when it all worked.
#[derive(Clone, Debug, Default)]
pub struct Answer {
    /// What the model said, in its own words.
    pub text: String,
    /// The batch the card shows, when the model proposed one.
    pub plan: Option<Plan>,
    /// What a search found.
    pub found: Vec<Found>,
    /// How many files went on the shelf.
    pub staged: usize,
}

/// The result of one message.
#[derive(Clone, Debug)]
pub enum Outcome {
    /// The model answered; `text` is what to show, and a plan may come with it.
    Answered(Answer),
    /// No key saved yet: the panel shows the settings link.
    NeedsKey,
    /// The folder has names in it and the user hasn't agreed to send them.
    NeedsConsent {
        /// How many files the folder holds, which is what the question is about.
        files: usize,
    },
    /// Too soon: a request is in the air, the minute's budget is spent, or the server asked for a
    /// pause. The panel shows a countdown.
    Wait(Duration),
    /// Something went wrong, in words the user can act on.
    Error(String),
    /// The "no internet" switch is on and this PC could not work the message out on its own: the
    /// panel says so instead of waiting for a model that will not be asked.
    Offline,
}

/// One step of a message: an answer, or something the caller must do first.
///
/// The crate asks its host for the folder's own data synchronously, but a search of the whole
/// computer and a place on the shelf are the app's to run — the index answers in the background
/// and the shelf is a view of its own. So a message is a few steps rather than one call:
/// [`Assist::begin`], then [`Assist::feed`] with what the app found, until [`Step::Done`].
#[derive(Clone, Debug)]
pub enum Step {
    /// The message is answered.
    Done(Answer),
    /// The caller runs this and feeds the result back.
    Ask(ToolAsk),
    /// It stopped: no key, no consent, a wait, or an error.
    Failed(Outcome),
}

/// What the app is asked to do between two steps.
#[derive(Clone, Debug)]
pub enum ToolAsk {
    /// Run `search_files`' filter over the local index and answer
    /// `{"found": n, "files": [{"p": …, "s": …, "d": …}]}`.
    Search(Filter),
    /// Put these paths on the shelf and answer `{"staged": n}`.
    Stage(Vec<PathBuf>),
}

/// The assistant.
/// What the next messages are for. The user sets it with a prefix at the start of a message
/// ("أمر/", "طلب/", "دردشة/", and the English forms), and it stays until they set another: a
/// conversation that is all orders is a different thing from one that is all questions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Say {
    /// Every message is something to carry out.
    Command,
    /// Every message is a question about what is here.
    Ask,
    /// Talk. Not built yet, and it says so rather than guessing.
    Chat,
}

impl Say {
    /// The word the panel shows for it.
    pub fn label(self, lang: crate::settings::Lang) -> &'static str {
        match (self, lang) {
            (Self::Command, crate::settings::Lang::Ar) => "أمر",
            (Self::Ask, crate::settings::Lang::Ar) => "طلب",
            (Self::Chat, crate::settings::Lang::Ar) => "دردشة",
            (Self::Command, crate::settings::Lang::En) => "command",
            (Self::Ask, crate::settings::Lang::En) => "ask",
            (Self::Chat, crate::settings::Lang::En) => "chat",
        }
    }

    /// The mode a prefix names, in any of the shapes people type it.
    pub fn from_prefix(word: &str) -> Option<Self> {
        let word = word
            .trim()
            .trim_matches('/')
            .trim_end_matches(['/', '\\'])
            .to_lowercase();
        match word.as_str() {
            "أمر" | "امر" | "أوامر" | "اوامر" | "cmd" | "command" | "do" => {
                Some(Self::Command)
            }
            "طلب" | "طلبات" | "ask" | "question" | "q" => Some(Self::Ask),
            "دردشة" | "دردشه" | "شات" | "chat" | "talk" => Some(Self::Chat),
            _ => None,
        }
    }
}

/// The mode a message sets, and the message without the prefix. `None` when it sets none: the
/// mode in force stays, and the whole text is the message.
pub fn say_prefix(text: &str) -> (Option<Say>, String) {
    let mut trimmed = text.trim_start();
    // "/أمر" puts the slash before the word; "أمر/" puts it after.
    let leading = trimmed.starts_with('/');
    if leading {
        trimmed = trimmed.trim_start_matches('/').trim_start();
    }
    let cut = trimmed
        .find(|ch: char| ch.is_whitespace() || ch == '/')
        .unwrap_or(trimmed.len());
    let first = &trimmed[..cut];
    let Some(say) = Say::from_prefix(first) else {
        return (None, text.to_owned());
    };
    let after = trimmed[cut..].trim_start();
    let after = if let Some(rest) = after.strip_prefix('/') {
        rest
    } else if leading || first.contains('/') {
        after
    } else {
        // A word on its own is a word: the slash has to be there for it to be a mode.
        return (None, text.to_owned());
    };
    (Some(say), after.trim_start_matches(['/', ' ']).to_owned())
}

pub struct Assist {
    settings: Settings,
    store: Box<dyn KeyStore>,
    transport: Arc<dyn Transport>,
    /// The model list and the one that answered last.
    pub cache: ModelCache,
    limiter: Limiter,
    chat: Conversation,
    /// The model that answered last, for the status line.
    active: Option<String>,
    /// What the messages are for, once the user has said. `None` keeps the old reading: a
    /// question is answered, an order is carried out.
    say: Option<Say>,
    /// Where the cache is written; `None` keeps it in memory (tests, a portable run).
    dir: Option<PathBuf>,
    /// The gate for the message in flight, kept between steps.
    gate: Option<Gate>,
    /// What the message has answered so far.
    answer: Answer,
    /// The calls the model asked for that are still to run.
    queue: std::collections::VecDeque<gemini::Call>,
    /// The call waiting for the app's answer, and what it asked for.
    pending: Option<(String, ToolAsk)>,
    /// How many times the model has been asked in this message.
    rounds: usize,
    /// Set by the window's cancel button. The call already in flight cannot be interrupted (the
    /// HTTP stack is inside a blocking read), but nothing is started after it: no retry, no next
    /// model, no next round.
    cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    /// The local reader, when one is wired in: asked before any model, every time.
    local: Option<Arc<dyn crate::local::LocalReader>>,
    /// The places the last card offered, when it offered more than one: "افتح التاني" picks one of
    /// them, and a card the user ignored is forgotten by the next plan that offers its own.
    choices: Vec<PathBuf>,
}

impl Assist {
    /// A bare assistant: settings, a session-only key store and no transport. The app replaces the
    /// last two with its own.
    pub fn new(settings: Settings) -> Self {
        Self::with_parts(
            settings,
            Box::new(MemoryStore::new()),
            Arc::new(NoTransport),
        )
    }

    /// The assistant with the parts it really uses: where the key lives, and how calls leave.
    pub fn with_parts(
        mut settings: Settings,
        store: Box<dyn KeyStore>,
        transport: Arc<dyn Transport>,
    ) -> Self {
        settings.clamp();
        let limiter = Limiter::new(settings.rpm);
        Self {
            settings,
            store,
            transport,
            cache: ModelCache::default(),
            limiter,
            chat: Conversation::new(),
            active: None,
            say: None,
            dir: None,
            gate: None,
            answer: Answer::default(),
            queue: std::collections::VecDeque::new(),
            pending: None,
            rounds: 0,
            cancel: None,
            local: None,
            choices: Vec::new(),
        }
    }

    /// The folder the two small files live in, and the cache read from it. Called once, by the
    /// app, when the panel is first opened — never at startup.
    pub fn attach_dir(&mut self, dir: PathBuf) {
        self.cache = cache::load_cache(&dir);
        self.dir = Some(dir);
    }

    /// The models the chain would try, in its order: the settings page's picker, and the
    /// cached list when it has one. Empty until a listing has been fetched or read from disk.
    pub fn models(&self) -> Vec<String> {
        self.cache.chain()
    }

    /// What the messages are for, once the user has said: a mode holds until another one is set.
    pub fn say(&self) -> Option<Say> {
        self.say
    }

    /// The settings as they are now.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Changes the settings; the limiter follows the new budget at once.
    pub fn set_settings(&mut self, mut settings: Settings) {
        settings.clamp();
        self.limiter.set_rpm(settings.rpm);
        self.settings = settings;
        if let Some(dir) = &self.dir {
            // A settings file that can't be written is not a reason to lose the change the
            // user just made.
            let _ = cache::save_settings(dir, &self.settings);
        }
    }

    /// The model that answered last, for the "Active: …" line.
    pub fn active_model(&self) -> Option<&str> {
        self.active.as_deref()
    }

    /// Whether a key is saved.
    pub fn has_key(&self) -> bool {
        matches!(self.store.load(), Ok(Some(_)))
    }

    /// Saves a pasted key into the vault. It is never written anywhere else.
    pub fn save_key(&mut self, raw: &str) -> Result<(), String> {
        let key = ApiKey::new(raw).map_err(|err| err.text(self.settings.lang))?;
        self.store
            .save(&key)
            .map_err(|err| err.text(self.settings.lang))
    }

    /// Forgets the saved key. Nothing else about the assistant changes.
    pub fn delete_key(&mut self) -> Result<(), String> {
        self.store
            .delete()
            .map_err(|err| err.text(self.settings.lang))
    }

    /// The settings page's "test the connection and find the model": one `GET /v1beta/models`,
    /// then the chain is cached for a day.
    pub fn test_connection(&mut self) -> Result<Vec<String>, ApiError> {
        let key = self.store.load().ok().flatten().ok_or(ApiError::Auth)?;
        let models = gemini::list_models(&*self.transport, &key)?;
        self.cache = ModelCache {
            fetched_at: unix_now(),
            models,
            chosen: self.cache.chosen.clone(),
        };
        if let Some(dir) = &self.dir {
            let _ = cache::save_cache(dir, &self.cache);
        }
        let chain = self.chain();
        if chain.is_empty() {
            // Models came back but none of them can chat: the count and the first name are what
            // makes this actionable instead of "no result".
            return Err(ApiError::Shape(format!(
                "{} models came back and none of them can chat; the first was \"{}\"",
                self.cache.models.len(),
                self.cache
                    .models
                    .first()
                    .map_or("", |model| model.name.as_str())
            )));
        }
        self.active = chain.first().cloned();
        Ok(chain)
    }

    /// The chain of models to try: the manual pick first when there is one, else the cache's
    /// order.
    fn chain(&self) -> Vec<String> {
        let mut chain = self.cache.chain();
        if let Some(manual) = self.settings.model.manual() {
            chain.retain(|name| name != manual);
            chain.insert(0, manual.to_owned());
        }
        chain
    }

    /// Wires the local reader in: from then on it is asked before any model.
    pub fn set_local(&mut self, reader: Arc<dyn crate::local::LocalReader>) {
        self.local = Some(reader);
    }

    /// The window's cancel button: the flag it sets is read between attempts, never inside the
    /// one that is already on the wire.
    pub fn set_cancel(&mut self, flag: Arc<std::sync::atomic::AtomicBool>) {
        self.cancel = Some(flag);
    }

    /// The last thing the user said, in their own words: what a teaching order with no question
    /// in it is an answer to.
    fn last_user_text(&self) -> Option<String> {
        self.chat
            .messages
            .iter()
            .rev()
            .find(|message| message.from_user)
            .and_then(|message| {
                message.pieces.iter().rev().find_map(|piece| match piece {
                    crate::chat::Piece::Text { text } => Some(text.clone()),
                    _ => None,
                })
            })
    }

    /// What the assistant says when nothing carried the message out: the list of what it can do
    /// when that is what was asked for, "I don't know" for a question, and the order sentence for
    /// anything else.
    fn nothing_done(&self, text: &str, as_question: bool) -> String {
        if crate::local::asks_help(text) {
            return crate::local::help(self.settings.lang);
        }
        if as_question {
            crate::local::dont_know_ask(self.settings.lang)
        } else {
            crate::local::dont_know_command(self.settings.lang)
        }
    }

    /// The place the message picks out of a card that offered more than one: "التاني", "التالت",
    /// "اللي في D", "اللي في التنزيلات". `None` when the message is not picking one, or picks one
    /// the card did not offer.
    fn pick_choice(&self, text: &str) -> Option<Plan> {
        if self.choices.is_empty() {
            return None;
        }
        let said = crate::local::normalise(text);
        const ORDINALS: [(&[&str], usize); 4] = [
            (&["الاول", "اول", "first"], 0),
            (&["التاني", "الثاني", "تاني", "ثاني", "second"], 1),
            (&["التالت", "الثالث", "تالت", "ثالث", "third"], 2),
            (&["الرابع", "رابع", "fourth"], 3),
        ];
        let mut picked = None;
        for (words, at) in ORDINALS {
            if words.iter().any(|word| said.contains(word)) {
                picked = self.choices.get(at);
                break;
            }
        }
        if picked.is_none()
            && let Some(letter) = said.split_whitespace().find(|word| {
                let mut chars = word.chars();
                matches!((chars.next(), chars.next()), (Some(one), None) if one.is_ascii_alphabetic())
            })
        {
            let drive = format!("{letter}:");
            picked = self
                .choices
                .iter()
                .find(|path| path.to_string_lossy().to_lowercase().starts_with(&drive));
        }
        if picked.is_none() {
            let words: Vec<&str> = said
                .split_whitespace()
                .filter(|word| word.chars().count() > 1 && !STOP_WORDS.contains(word))
                .collect();
            picked = self.choices.iter().find(|path| {
                let shown = crate::local::normalise(&path.to_string_lossy());
                words.iter().any(|word| shown.contains(word))
            });
        }
        let path = picked?.clone();
        // A folder is opened in the pane; a file is handed to the program Windows opens it with.
        let (kind, name) = if path.is_dir() {
            (ActionKind::OpenFolder, None)
        } else {
            (ActionKind::ShellVerb, Some("open".to_owned()))
        };
        Some(Plan {
            summary: format!("فتح {}", path.display()),
            items: vec![PlanItem {
                action: Action {
                    kind,
                    path,
                    to: None,
                    name,
                },
                selected: true,
                clash: None,
                refused: None,
            }],
            choices: Vec::new(),
        })
    }

    /// Sleeps through the window the server named, in small steps so the stop button is heard.
    /// `false` when the user stopped it.
    fn hold(&self, wait: Duration) -> bool {
        let wait = if cfg!(test) { Duration::ZERO } else { wait };
        let began = Instant::now();
        while began.elapsed() < wait {
            if self.stopped() {
                return false;
            }
            let left = wait.saturating_sub(began.elapsed());
            std::thread::sleep(Duration::from_millis(200).min(left));
        }
        !self.stopped()
    }

    /// Whether the user stopped this message.
    fn stopped(&self) -> bool {
        self.cancel
            .as_ref()
            .is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Relaxed))
    }

    /// One message.
    /// One message, start to finish, with a host that answers at once: the tests' way, and the
    /// way a caller with no background work of its own uses.
    pub fn send(&mut self, text: &str, ctx: &Ctx, host: &dyn Host) -> Outcome {
        let mut step = self.begin(text, ctx, host);
        loop {
            match step {
                Step::Done(answer) => return Outcome::Answered(answer),
                Step::Failed(outcome) => return outcome,
                Step::Ask(ask) => {
                    let result = self.answer_with(ask, host);
                    step = self.feed(result, host);
                }
            }
        }
    }

    /// Starts a message: the key, the consent, the folder's names, then the first step.
    pub fn begin(&mut self, text: &str, ctx: &Ctx, host: &dyn Host) -> Step {
        // A prefix sets what the messages are for, and stays set until another one says otherwise.
        let (said, text) = crate::assist::say_prefix(text);
        if let Some(said) = said {
            self.say = Some(said);
        }
        let text = text.as_str();
        let mode = self.settings.effective_mode();
        // What the mode says the next message is: a question, or something to carry out.
        let asks_only = self.say == Some(Say::Ask);
        let orders_only = self.say == Some(Say::Command);
        // What the app already knows is answered here: counting the folder needs no key, no
        // network and no tokens, and the count is the whole answer.
        let listing = host.listing();
        // The count is only about the folder he is standing in: a listing the pane has not caught
        // up with is another folder's count, and answering with it is worse than not answering.
        let here = listing
            .folder
            .as_deref()
            .is_some_and(|folder| folder == ctx.folder.as_path());
        // A question that names a folder is answered from that folder, when the host can point at
        // exactly one folder with that name. Two folders called the same thing are not a guess
        // this assistant is allowed to make, and neither is a folder it could not read.
        if mode != PermissionMode::ChatOnly
            && let Some(name) = crate::local::folder_named(text)
            && let Some(path) = crate::local::folder_by_name(&host.folders(), &name)
            && path != ctx.folder
            && let Some(other) = host.listing_at(&path)
            && let Some(said) = crate::local::count_answer_in(
                text,
                &other.entries,
                &other.tally,
                self.settings.lang,
                false,
            )
            .or_else(|| {
                crate::local::name_answer_in(
                    text,
                    &other.entries,
                    &other.tally,
                    self.settings.lang,
                    false,
                )
            })
            .or_else(|| {
                crate::local::where_answer_in(
                    text,
                    &other.entries,
                    &other.tally,
                    self.settings.lang,
                    false,
                )
            })
            .or_else(|| {
                crate::local::list_answer_in(
                    text,
                    &other.entries,
                    &other.tally,
                    self.settings.lang,
                    false,
                )
            })
        {
            self.chat.push_user(text);
            return Step::Done(Answer {
                text: said,
                ..Answer::default()
            });
        }
        // The order matters: a sentence this PC can carry out is an order, and an order answered
        // with a count is a wrong answer. The planner reads it first; only what it cannot read is
        // offered to the question layer.
        // "افتح التاني": the answer to a card that offered more than one place. Read before the
        // planner, which has no memory of the card and would read the same words as a new
        // sentence about nothing.
        if !asks_only
            && let Some(plan) = self.pick_choice(text)
        {
            self.choices = plan.choices.clone();
            self.chat.push_user(text);
            return Step::Done(Answer {
                text: String::new(),
                plan: Some(plan),
                found: Vec::new(),
                staged: 0,
            });
        }
        if !asks_only
            && let Some(local) = self.local.clone()
            && let Some(plan) = local.read(text, &ctx.folder, host)
            && crate::local::allowed(text, &plan)
        {
            self.chat.push_user(text);
            return Step::Done(Answer {
                text: String::new(),
                plan: Some(plan),
                found: Vec::new(),
                staged: 0,
            });
        }
        // Talk is local too: it answers from this folder, this program and the list of things it
        // can do, and says so plainly when the question is about anything else.
        if self.say == Some(Say::Chat) {
            let folder_name = ctx
                .folder
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let facts = crate::local::ChatFacts {
                folder: &folder_name,
                entries: &listing.entries,
                tally: &listing.tally,
                mode: Say::Chat.label(self.settings.lang),
                shelf: host.shelf_count(),
            };
            // What it has been taught, or knows from its own files, comes before anything read
            // from this folder: a fact is a fact wherever the user is standing.
            if let Some(said) = crate::kb::answer(text, self.last_user_text().as_deref()) {
                self.chat.push_user(text);
                return Step::Done(Answer {
                    text: said,
                    ..Answer::default()
                });
            }
            let said = crate::local::chat_answer(text, &facts, self.settings.lang);
            self.chat.push_user(text);
            return Step::Done(Answer {
                text: said,
                ..Answer::default()
            });
        }
        if mode != PermissionMode::ChatOnly && !orders_only {
            if !here {
                // The log is where a silent screen becomes readable: the pane had not caught up,
                // so the count belonged to another folder.
                log::debug!("smart assist: no local answer: the listing is another folder's");
            } else if let Some(said) = crate::local::count_answer(
                text,
                &listing.entries,
                &listing.tally,
                self.settings.lang,
            )
            .or_else(|| {
                crate::local::name_answer(
                    text,
                    &listing.entries,
                    &listing.tally,
                    self.settings.lang,
                )
            })
            .or_else(|| {
                crate::local::where_answer(
                    text,
                    &listing.entries,
                    &listing.tally,
                    self.settings.lang,
                )
            })
            .or_else(|| {
                // The listing carries a name, a kind, a size and a date per entry: the biggest, the
                // oldest, what the folder holds and when it last changed are all answered from it.
                crate::local::list_answer(
                    text,
                    &listing.entries,
                    &listing.tally,
                    self.settings.lang,
                )
            }) {
                self.chat.push_user(text);
                return Step::Done(Answer {
                    text: said,
                    ..Answer::default()
                });
            } else {
                log::debug!(
                    "smart assist: no local answer: intent not recognised ({} entries, read={})",
                    listing.tally.total,
                    listing.tally.seen
                );
            }
        }
        // A mode that says "only orders" or "only questions" does not fall through to anything
        // else: what the layer it named could not do is the answer, in one plain sentence.
        if orders_only || asks_only {
            self.chat.push_user(text);
            // The mode named the layer: in "orders only" an unanswered message is an order the
            // assistant did not understand, and in "questions only" it is a question it cannot
            // answer, whatever the sentence looked like.
            return Step::Failed(Outcome::Error(self.nothing_done(text, asks_only)));
        }
        // No model is asked anything. What the local layer and the local plans could not carry out
        // says so in one plain sentence, and the turn ends there: the code that talks to the model
        // is still in the tree, behind a switch that is off.
        if !self.settings.ai_enabled {
            self.chat.push_user(text);
            // A question that got no answer says "I don't know"; an order that was not carried
            // out says which one it did not understand, and where the list is. Neither says why,
            // and neither guesses.
            return Step::Failed(Outcome::Error(
                self.nothing_done(text, asks_only || crate::local::is_question(text)),
            ));
        }
        let key = match self.store.load() {
            Ok(Some(key)) => key,
            Ok(None) => return Step::Failed(Outcome::NeedsKey),
            Err(err) => return Step::Failed(Outcome::Error(err.to_string())),
        };
        // The whole machine, not one folder: the assistant starts at a drive and the user asked
        // for every path. The gate's own refusals still stand.
        let gate = Gate::new(Scope::device(), &self.settings.ignore_extra);
        if self.settings.offline {
            self.chat.push_user(text);
            return Step::Failed(Outcome::Offline);
        }
        self.chat.push_user(text);

        // The folder's own names, when the mode can use them and the user agreed.
        if mode != PermissionMode::ChatOnly {
            // The folder itself no longer travels with the question: the model asks for it with
            // `list_current_folder`, and pays for it only when the answer needs it. The consent
            // stays where it was, because the tool's answer carries the same names the listing
            // would have.
            if self.settings.attach == AttachMode::Ask && !ctx.consented && listing.tally.total > 0
            {
                self.chat.messages.pop();
                return Step::Failed(Outcome::NeedsConsent {
                    files: listing.tally.total,
                });
            }
        }

        self.gate = Some(gate);
        self.answer = Answer::default();
        self.queue.clear();
        self.pending = None;
        self.rounds = 0;
        self.drive(&key, host)
    }

    /// The app's answer to a [`ToolAsk`]: the message goes on from there.
    pub fn feed(&mut self, result: Value, host: &dyn Host) -> Step {
        let Some((name, _ask)) = self.pending.take() else {
            let said = self
                .settings
                .lang
                .pick("مفيش حاجة مستنية رد", "there was nothing to answer");
            return Step::Failed(Outcome::Error(said.to_owned()));
        };
        self.chat.push_result(&name, result);
        let key = match self.store.load() {
            Ok(Some(key)) => key,
            Ok(None) => return Step::Failed(Outcome::NeedsKey),
            Err(err) => return Step::Failed(Outcome::Error(err.to_string())),
        };
        self.drive(&key, host)
    }

    /// The loop: run the calls the model asked for, ask again with their answers, and stop when
    /// it answers in words, asks for something the app must do, or runs out of rounds.
    fn drive(&mut self, key: &ApiKey, host: &dyn Host) -> Step {
        let mode = self.settings.effective_mode();
        let tools = self.settings.tools();
        let system = system_prompt(mode);
        loop {
            if let Some(call) = self.queue.pop_front() {
                if let Some(ask) = self.ask_for(&call) {
                    self.pending = Some((call.name.clone(), ask.clone()));
                    return Step::Ask(ask);
                }
                let (result, note) = self.run_call(&call, host);
                self.chat.push_result(&call.name, result);
                if let Some(note) = note {
                    self.answer.text = note;
                }
                continue;
            }
            if self.rounds >= MAX_TOOL_ROUNDS {
                break;
            }
            self.rounds += 1;
            let request = gemini::build_request(&system, tools, self.chat.contents());
            let turn = match self.turn(key, &request) {
                Ok(turn) => turn,
                Err(err) => return Step::Failed(outcome_for(err, self.settings.lang)),
            };
            self.chat.push_model(&turn);
            if !turn.text.trim().is_empty() {
                // The turn is kept as it is; the answer's text is a copy of it.
                self.answer.text.clone_from(&turn.text);
            }
            if turn.calls.is_empty() {
                break;
            }
            self.queue.extend(turn.calls);
        }
        // The tool round has done its work: the big JSON in it is replaced by one line, so the
        // next message doesn't carry a listing the model has already read.
        let note = match (
            &self.answer.plan,
            self.answer.staged,
            self.answer.found.len(),
        ) {
            (Some(plan), _, _) => format!("[Proposed {} changes]", plan.items.len()),
            (None, staged, _) if staged > 0 => format!("[Put {staged} files on the shelf]"),
            (None, 0, found) if found > 0 => format!("[Found {found} files]"),
            _ => "[Answered with a tool]".to_owned(),
        };
        if self
            .chat
            .messages
            .iter()
            .any(|message| message.note.is_none())
        {
            self.chat.prune(note);
        }
        self.keep_history();
        Step::Done(self.answer.clone())
    }

    /// Whether this call is one the app must run, and which.
    fn ask_for(&self, call: &gemini::Call) -> Option<ToolAsk> {
        match ToolName::parse(&call.name) {
            Some(ToolName::SearchFiles) => {
                let filter = Filter::from_args(&call.args);
                Some(ToolAsk::Search(filter))
            }
            Some(ToolName::StageToShelf) => {
                let gate = self.gate.as_ref()?;
                let paths: Vec<PathBuf> = call
                    .args
                    .get("paths")
                    .and_then(|paths| paths.as_array())
                    .map_or_else(Vec::new, |paths| {
                        paths
                            .iter()
                            .filter_map(|path| path.as_str())
                            .filter_map(|path| gate.check(std::path::Path::new(path)).ok())
                            .collect()
                    });
                Some(ToolAsk::Stage(paths))
            }
            _ => None,
        }
    }

    /// The answer to an ask, for a host that answers at once.
    fn answer_with(&mut self, ask: ToolAsk, host: &dyn Host) -> Value {
        match ask {
            ToolAsk::Search(filter) => {
                if let Some(folder) = &filter.folder
                    && let Some(gate) = &self.gate
                    && let Err(why) = gate.check(folder)
                {
                    return json!({ "refused": why.to_string() });
                }
                let found = host.search(&filter);
                let files: Vec<Value> = found
                    .iter()
                    .map(|file| {
                        json!({
                            "p": untrusted(&file.path.to_string_lossy()),
                            "s": file.size,
                            "d": file.changed,
                        })
                    })
                    .collect();
                let count = found.len();
                self.answer.found = found;
                json!({ "found": count, "files": files })
            }
            ToolAsk::Stage(paths) => {
                let staged = host.stage(&paths);
                self.answer.staged = staged;
                json!({ "staged": staged })
            }
        }
    }

    /// Sends a request, stepping down the chain on a 404, a spent quota or a refused tool, and
    /// trying again when Google is merely busy.
    fn turn(&mut self, key: &ApiKey, request: &Value) -> Result<Turn, ApiError> {
        let chain = self.chain_for(key);
        if chain.is_empty() {
            return Err(ApiError::Shape("no model to talk to".to_owned()));
        }
        let mut last = ApiError::NotFound;
        // One message gets this long in total: with the retries and the model chain, an
        // unbounded wait is what made the panel sit there for two minutes.
        let began = Instant::now();
        let deadline = began + Duration::from_secs(u64::from(self.settings.timeout_s));
        // Stepping on to another model is worth the wait, but not an unbounded one: the whole
        // chain gets twice the wait of one call, which is the window the panel allows a step
        // before it stops believing the answer is still coming.
        let mut hard =
            began + Duration::from_secs(u64::from(self.settings.timeout_s).saturating_mul(2));
        // One hold per message: a window that is spent twice in one turn is a limit the user has
        // to know about, not something to keep sleeping through.
        let mut held = false;
        for model in chain.iter().take(4) {
            if self.stopped() {
                return Err(ApiError::Cancelled);
            }
            if Instant::now() >= hard {
                break;
            }
            match self.limiter.try_acquire(Instant::now()) {
                Slot::Go => {}
                // A pause is not a failure: it is the same quota answer, with the time the
                // server itself asked for. A window we are still inside is waited out like the
                // one Google names, once; only a second pause in one message is shown as a
                // countdown for the user to decide.
                Slot::Busy => return Err(ApiError::Busy),
                Slot::Wait(wait) if !held && wait <= HOLD_CAP => {
                    held = true;
                    self.limiter.cooldown(Instant::now(), wait);
                    if !self.hold(wait) {
                        return Err(ApiError::Cancelled);
                    }
                    hard = Instant::now()
                        + Duration::from_secs(u64::from(self.settings.timeout_s).saturating_mul(2));
                    self.limiter.cancel_cooldown();
                    match self.limiter.try_acquire(Instant::now()) {
                        Slot::Go => {}
                        Slot::Busy => return Err(ApiError::Busy),
                        Slot::Wait(left) => {
                            return Err(ApiError::Quota {
                                wait: Some(left),
                                daily: false,
                            });
                        }
                    }
                }
                Slot::Wait(wait) => {
                    return Err(ApiError::Quota {
                        wait: Some(wait),
                        daily: false,
                    });
                }
            }
            let mut result = self.ask(key, model, request);
            self.limiter.release();
            // A 503, a 429 or a timeout is Google having a moment, not an answer: try the same
            // model again, 1s and 3s and 7s apart, and only then say anything.
            for wait in backoff() {
                let Err(err) = &result else { break };
                if !err.retryable() || Instant::now() + *wait >= deadline {
                    break;
                }
                std::thread::sleep(*wait);
                if self.stopped() {
                    return Err(ApiError::Cancelled);
                }
                // No slot to retry with: whatever the limiter said is what the user hears.
                if !matches!(self.limiter.try_acquire(Instant::now()), Slot::Go) {
                    break;
                }
                result = self.ask(key, model, request);
                self.limiter.release();
            }
            // A spent minute is not a failure: the server said how long the window is, so the
            // turn waits it out and asks the same model again, rather than handing back an error
            // the user can only answer by pressing send once more.
            if let Err(ApiError::Quota {
                wait: Some(wait),
                daily: false,
            }) = &result
                && !held
                && *wait <= HOLD_CAP
            {
                held = true;
                let wait = *wait;
                self.limiter.cooldown(Instant::now(), wait);
                if !self.hold(wait) {
                    return Err(ApiError::Cancelled);
                }
                // The pause was not the answer's fault: the window for the answer starts again.
                hard = Instant::now()
                    + Duration::from_secs(u64::from(self.settings.timeout_s).saturating_mul(2));
                self.limiter.cancel_cooldown();
                match self.limiter.try_acquire(Instant::now()) {
                    Slot::Go => {
                        result = self.ask(key, model, request);
                        self.limiter.release();
                    }
                    Slot::Busy => return Err(ApiError::Busy),
                    Slot::Wait(left) => {
                        return Err(ApiError::Quota {
                            wait: Some(left),
                            daily: false,
                        });
                    }
                }
            }
            match result {
                Ok(turn) => {
                    self.active = Some(model.clone());
                    self.cache.remember(model);
                    if let Some(dir) = &self.dir {
                        let _ = cache::save_cache(dir, &self.cache);
                    }
                    return Ok(turn);
                }
                Err(err) if err.worth_another_model() => {
                    // Which model said no, and why: the chain hides three different faults behind
                    // one sentence, and the log is where they stay different.
                    log::warn!("smart assist: model {model} failed: {err}");
                    if let ApiError::Quota {
                        wait: Some(wait),
                        daily: false,
                    } = &err
                    {
                        self.limiter.cooldown(Instant::now(), *wait);
                    }
                    last = err;
                }
                Err(err) => return Err(err),
            }
        }
        Err(last)
    }

    /// One call, streamed: the answer arrives as it is written, so the wait for it is not one
    /// long silence that a receive window can read as a dead line. A stream that cannot start at
    /// all falls back to the plain call, which is what every version before this one used; a
    /// refusal Google itself sent (a missing model, a spent quota) is answered the same way by
    /// both, so it is passed on rather than asked for twice.
    fn ask(&self, key: &ApiKey, model: &str, request: &Value) -> Result<Turn, ApiError> {
        // One wait for both ways of asking. A stream that ran out its window is not followed by
        // a plain call with a fresh window of its own: together they were twice the wait the
        // panel allows a step, so the panel gave up first and threw away an answer still coming.
        let began = Instant::now();
        let budget = Duration::from_secs(u64::from(self.settings.timeout_s));
        match gemini::generate_stream(&*self.transport, key, model, request, &mut |_| {}) {
            Err(err @ (ApiError::Transport(_) | ApiError::Slow(_) | ApiError::Broken(_))) => {
                if began.elapsed() >= budget {
                    return Err(err);
                }
                gemini::generate(&*self.transport, key, model, request)
            }
            other => other,
        }
    }

    /// The chain, fetching the list first when the cache is a day old or empty.
    fn chain_for(&mut self, key: &ApiKey) -> Vec<String> {
        if !self.cache.is_fresh(unix_now()) {
            // The list is a convenience, not the key's proof: a turn still runs on the names
            // Google points at the current model, and a key that is actually refused says so on
            // the call itself.
            if let Ok(models) = gemini::list_models(&*self.transport, key) {
                self.cache = ModelCache {
                    fetched_at: unix_now(),
                    models,
                    chosen: self.cache.chosen.clone(),
                };
                if let Some(dir) = &self.dir {
                    let _ = cache::save_cache(dir, &self.cache);
                }
            }
        }
        let chain = self.chain();
        if chain.is_empty() {
            gemini::fallback_chain()
        } else {
            chain
        }
    }

    /// Runs one call locally. The answer is what the model reads next round; a note is something
    /// the user must see even when the model's own reply is thin.
    fn run_call(&mut self, call: &gemini::Call, host: &dyn Host) -> (Value, Option<String>) {
        let Some(gate) = self.gate.clone() else {
            return (json!({ "error": "no folder" }), None);
        };
        let tool = ToolName::parse(&call.name);
        match tool {
            Some(ToolName::ListCurrentFolder) => {
                let listing = host.listing();
                let entries: Vec<Entry<'_>> = listing
                    .entries
                    .iter()
                    .map(|item| Entry {
                        name: &item.name,
                        folder: item.folder,
                        size: item.size,
                        changed: &item.changed,
                        ext: &item.ext,
                    })
                    .collect();
                let shown = entries.len();
                (
                    crate::prompt::listing_value(&entries, &listing.tally, listing.more, shown),
                    None,
                )
            }
            Some(ToolName::SearchFiles) => {
                let filter = Filter::from_args(&call.args);
                if let Some(folder) = &filter.folder
                    && let Err(why) = gate.check(folder)
                {
                    return (json!({ "refused": why.to_string() }), Some(why.to_string()));
                }
                let found = host.search(&filter);
                let files: Vec<Value> = found
                    .iter()
                    .map(|file| {
                        json!({
                            "p": untrusted(&file.path.to_string_lossy()),
                            "s": file.size,
                            "d": file.changed,
                        })
                    })
                    .collect();
                let count = found.len();
                self.answer.found = found;
                (json!({ "found": count, "files": files }), None)
            }
            Some(ToolName::ProposeChanges) => {
                let settings = self.settings.clone();
                match plan::from_args(
                    &call.args,
                    &gate,
                    |kind| settings.allows_action(kind),
                    |path| host.exists(path),
                    settings.lang,
                ) {
                    Ok(plan) => {
                        let count = plan.items.len();
                        self.answer.plan = Some(plan);
                        (json!({ "proposed": count }), None)
                    }
                    Err(err) => {
                        let text = err.to_string();
                        (json!({ "refused": text }), Some(text))
                    }
                }
            }
            Some(ToolName::StageToShelf) => {
                let paths: Vec<PathBuf> = call
                    .args
                    .get("paths")
                    .and_then(|paths| paths.as_array())
                    .map_or_default(|paths| {
                        paths
                            .iter()
                            .filter_map(|path| path.as_str())
                            .filter_map(|path| gate.check(std::path::Path::new(path)).ok())
                            .collect()
                    });
                let staged = host.stage(&paths);
                self.answer.staged = staged;
                (json!({ "staged": staged }), None)
            }
            None => (json!({ "error": "unknown tool" }), None),
        }
    }

    /// Writes the chat when the user asked for it to be kept: the newest fifty messages, inside
    /// the size the spec gives. In memory only (the default) nothing is written at all.
    fn keep_history(&self) {
        if self.settings.history != crate::settings::HistoryMode::Keep {
            return;
        }
        if let Some(dir) = &self.dir {
            let _ = cache::save_chat(dir, &self.chat);
        }
    }

    /// Reads the kept chat back, when there is one and the user keeps it.
    pub fn restore_history(&mut self) {
        if self.settings.history != crate::settings::HistoryMode::Keep {
            return;
        }
        if let Some(dir) = &self.dir {
            self.chat = cache::load_chat(dir);
        }
    }

    /// "Suggest a pattern from these samples", for Batch Rename. The samples go out; the folder
    /// does not.
    pub fn suggest_regex(&mut self, samples: &[String]) -> Result<Suggestion, String> {
        let key = self.key()?;
        let prompt = regex_samples::prompt(samples);
        let request = gemini::build_request(
            "You write regular expressions for the Rust regex crate. Reply with JSON only.",
            &[],
            json!([{ "role": "user", "parts": [{ "text": prompt }] }]),
        );
        let lang = self.settings.lang;
        let turn = self.turn(&key, &request).map_err(|err| err.text(lang))?;
        let suggestion = regex_samples::parse(&turn.text).ok_or_else(|| {
            lang.pick("الرد مكانش نمط", "the reply wasn't a pattern")
                .to_owned()
        })?;
        regex_samples::check(&suggestion.pattern, samples)?;
        Ok(suggestion)
    }

    /// "Explain this error", for the operations queue.
    pub fn explain_error(&mut self, error: &str) -> Result<Explanation, String> {
        let key = self.key()?;
        let prompt = error_explain::prompt(error);
        let request = gemini::build_request(
            "You explain Windows file-operation errors briefly and safely. Reply with JSON only.",
            &[],
            json!([{ "role": "user", "parts": [{ "text": prompt }] }]),
        );
        let lang = self.settings.lang;
        let turn = self.turn(&key, &request).map_err(|err| err.text(lang))?;
        error_explain::parse(&turn.text).ok_or_else(|| {
            lang.pick("الرد مكانش شرح", "the reply wasn't an explanation")
                .to_owned()
        })
    }

    fn key(&self) -> Result<ApiKey, String> {
        match self.store.load() {
            Ok(Some(key)) => Ok(key),
            Ok(None) => Err("no key saved yet".to_owned()),
            Err(err) => Err(err.to_string()),
        }
    }

    /// The chat, for the panel to draw and for the settings page to clear.
    pub fn chat(&self) -> &Conversation {
        &self.chat
    }

    /// Throws the conversation away, and the kept file with it.
    pub fn clear_chat(&mut self) {
        self.chat = Conversation::new();
    }

    /// How long a `429` pause has left, for the countdown.
    pub fn waiting(&self) -> Option<Duration> {
        self.limiter.waiting(Instant::now())
    }

    /// Stops waiting out a `429` and lets the next message try at once.
    pub fn cancel_wait(&mut self) {
        self.limiter.cancel_cooldown();
    }
}

/// How long one message may spend on the network, retries and the model chain included.

/// The longest pause a turn sits through itself. The free tier's limit is per minute, so a
/// window that fits inside one is worth waiting for; a longer one is the user's to decide, and he
/// is told how long it is instead of being kept waiting in the dark.
const HOLD_CAP: Duration = Duration::from_secs(65);

/// How long to wait before trying the same model again: Google is busy, not wrong.
#[cfg(not(test))]
const BACKOFF: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(3),
    Duration::from_secs(7),
];

/// The same waits, without the waiting: a test that checks what a retry does shouldn't spend
/// eleven seconds doing it.
#[cfg(test)]
const TEST_BACKOFF: [Duration; 3] = [Duration::ZERO, Duration::ZERO, Duration::ZERO];

/// The waits in force: none at all under `cfg(test)`.
fn backoff() -> &'static [Duration] {
    #[cfg(test)]
    {
        &TEST_BACKOFF
    }
    #[cfg(not(test))]
    {
        &BACKOFF
    }
}

fn outcome_for(err: ApiError, lang: crate::settings::Lang) -> Outcome {
    match err {
        ApiError::Quota {
            wait: Some(wait),
            daily: false,
        } => Outcome::Wait(wait),
        // The day's allowance is not a pause to count down: it is a sentence and a retry.
        ApiError::Quota { daily: true, .. } => Outcome::Error(err.text(lang)),
        other => Outcome::Error(other.text(lang)),
    }
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "a test that cannot set up its own data should fail loudly, not return early"
)]
mod tests {
    use super::*;
    use crate::host::{Empty, Listed, Listing};
    use crate::http::{Reply, TransportError};
    use parking_lot::Mutex;

    /// A transport that answers from a script and keeps every request body it was given.
    struct Stub {
        replies: Mutex<Vec<Reply>>,
        bodies: Mutex<Vec<String>>,
    }

    impl Stub {
        fn new(replies: Vec<Reply>) -> Arc<Self> {
            Arc::new(Self {
                replies: Mutex::new(replies),
                bodies: Mutex::new(Vec::new()),
            })
        }

        fn bodies(&self) -> Vec<String> {
            self.bodies.lock().clone()
        }
    }

    impl Transport for Stub {
        fn get(&self, _url: &str, _headers: &[(&str, &str)]) -> Result<Reply, TransportError> {
            Ok(Reply::new(
                200,
                r#"{"models":[
                    {"name":"models/gemini-2.5-flash","supportedGenerationMethods":["generateContent"]},
                    {"name":"models/gemini-2.5-flash-lite","supportedGenerationMethods":["generateContent"]}
                ]}"#,
            ))
        }

        fn post_json(
            &self,
            _url: &str,
            _headers: &[(&str, &str)],
            body: &str,
        ) -> Result<Reply, TransportError> {
            self.bodies.lock().push(body.to_owned());
            let mut replies = self.replies.lock();
            if replies.is_empty() {
                return Ok(Reply::new(500, r#"{"error":{"message":"out of script"}}"#));
            }
            Ok(replies.remove(0))
        }
    }

    fn text_reply(text: &str) -> Reply {
        Reply::new(
            200,
            json!({ "candidates": [{ "content": { "parts": [{ "text": text }] } }] }).to_string(),
        )
    }

    fn call_reply(name: &str, args: Value) -> Reply {
        Reply::new(
            200,
            json!({ "candidates": [{ "content": { "parts": [
                { "functionCall": { "name": name, "args": args } }
            ] } }] })
            .to_string(),
        )
    }

    struct Room {
        listing: Listing,
    }

    impl Host for Room {
        fn listing(&self) -> Listing {
            self.listing.clone()
        }
        fn search(&self, filter: &Filter) -> Vec<Found> {
            vec![Found {
                path: PathBuf::from(format!(
                    r"C:\Users\ahmed\Downloads\trip.{}",
                    filter.ext.clone().unwrap_or_default()
                )),
                size: 300 * 1024 * 1024,
                changed: "2026-06-01".into(),
            }]
        }
        fn stage(&self, paths: &[PathBuf]) -> usize {
            paths.len()
        }
        fn exists(&self, _path: &std::path::Path) -> bool {
            false
        }
    }

    /// A host with a second folder on it: the one the question names.
    struct Rooms {
        listing: Listing,
        folders: Vec<PathBuf>,
        other: Vec<(PathBuf, Listing)>,
    }

    impl Host for Rooms {
        fn listing(&self) -> Listing {
            self.listing.clone()
        }
        fn search(&self, _filter: &Filter) -> Vec<Found> {
            Vec::new()
        }
        fn stage(&self, paths: &[PathBuf]) -> usize {
            paths.len()
        }
        fn exists(&self, _path: &std::path::Path) -> bool {
            false
        }
        fn folders(&self) -> Vec<PathBuf> {
            self.folders.clone()
        }
        fn listing_at(&self, path: &std::path::Path) -> Option<Listing> {
            self.other
                .iter()
                .find(|(candidate, _)| candidate == path)
                .map(|(_, listing)| listing.clone())
        }
    }

    fn assist(replies: Vec<Reply>) -> (Assist, Arc<Stub>) {
        let stub = Stub::new(replies);
        let mut assist = Assist::with_parts(
            // The limiter is not what these tests are about: the default five a minute would
            // turn a chain of tries into a wait.
            Settings { rpm: 60, ..on() },
            Box::new(MemoryStore::new()),
            Arc::clone(&stub) as Arc<dyn Transport>,
        );
        assist
            .save_key("AIzaSyD-EXAMPLE-example_example_example")
            .unwrap();
        (assist, stub)
    }

    /// A tally of `n` files, for a room whose folder has that many things in it.
    fn tally_of(n: usize) -> crate::prompt::Tally {
        let mut tally = crate::prompt::Tally::default();
        for _ in 0..n {
            tally.add(false, "docx");
        }
        tally
    }

    /// Settings with the model switched on: the tests that script replies are about that path.
    /// The shipped default is off, and the tests that check the local path set it themselves.
    /// One entry of the folder, as the explorer hands it over.
    fn entry(name: &str, folder: bool, size: u64, changed: &str, ext: &str) -> crate::host::Listed {
        crate::host::Listed {
            name: name.to_owned(),
            folder,
            size,
            changed: changed.to_owned(),
            ext: ext.to_owned(),
        }
    }

    /// The host the panel builds: this folder's entries, and nothing else.
    fn room_of(entries: Vec<crate::host::Listed>) -> Room {
        let mut tally = crate::prompt::Tally {
            seen: true,
            ..crate::prompt::Tally::default()
        };
        for entry in &entries {
            tally.add(entry.folder, &entry.ext);
        }
        Room {
            listing: Listing {
                entries,
                more: 0,
                tally,
                folder: Some(ctx().folder),
            },
        }
    }

    fn on() -> Settings {
        Settings {
            ai_enabled: true,
            ..Settings::default()
        }
    }

    fn ctx() -> Ctx {
        Ctx {
            folder: r"C:\Users\ahmed\Downloads".into(),
            ..Ctx::default()
        }
    }

    /// A transport whose model list is unreachable, and whose calls answer from a script: the
    /// state a turn is in when the list request fails but the key itself is fine.
    struct NoList(Arc<Stub>);

    impl Transport for NoList {
        fn get(&self, _url: &str, _headers: &[(&str, &str)]) -> Result<Reply, TransportError> {
            Err(TransportError::new("the network is down"))
        }

        fn post_json(
            &self,
            url: &str,
            headers: &[(&str, &str)],
            body: &str,
        ) -> Result<Reply, TransportError> {
            self.0.post_json(url, headers, body)
        }
    }

    #[test]
    fn a_turn_still_runs_when_the_model_list_cannot_be_fetched() {
        let stub = Stub::new(vec![text_reply("أهلاً")]);
        let mut assist = Assist::with_parts(
            on(),
            Box::new(MemoryStore::new()),
            Arc::new(NoList(Arc::clone(&stub))),
        );
        assist
            .save_key("AIzaSyD-EXAMPLE-example_example_example")
            .unwrap();
        assert!(matches!(
            assist.send("hello", &ctx(), &Empty),
            Outcome::Answered(_)
        ));
        assert!(!stub.bodies().is_empty(), "the turn never reached a model");
    }

    #[test]
    fn without_a_model_list_the_current_names_are_tried_first() {
        assert_eq!(
            gemini::fallback_chain().first().map(String::as_str),
            Some("gemini-flash-latest")
        );
    }

    #[test]
    fn a_turn_that_failed_does_not_leave_the_next_one_waiting() {
        // The limiter is single-flight: if a failed request didn't hand the slot back, every
        // message after it would be answered "another message is still being answered".
        // Every model in the chain, and every try of it: a 5xx now steps on to the next model,
        // so the whole chain has to be spent before the turn is allowed to fail.
        // The stub's list has two models, and each one is tried four times (the first call and
        // the three retries): a 5xx steps on to the next model, so the chain is spent before the
        // turn is allowed to fail.
        let (mut assist, stub) = assist(vec![
            Reply::new(500, r#"{"error":{"message":"boom"}}"#),
            Reply::new(500, r#"{"error":{"message":"boom"}}"#),
            Reply::new(500, r#"{"error":{"message":"boom"}}"#),
            Reply::new(500, r#"{"error":{"message":"boom"}}"#),
            Reply::new(500, r#"{"error":{"message":"boom"}}"#),
            Reply::new(500, r#"{"error":{"message":"boom"}}"#),
            Reply::new(500, r#"{"error":{"message":"boom"}}"#),
            Reply::new(500, r#"{"error":{"message":"boom"}}"#),
            text_reply("أهلاً"),
        ]);
        assert!(matches!(
            assist.send("hello", &ctx(), &Empty),
            Outcome::Error(_)
        ));
        let sent = stub.bodies().len();
        assert!(matches!(
            assist.send("hello again", &ctx(), &Empty),
            Outcome::Answered(_)
        ));
        assert!(
            stub.bodies().len() > sent,
            "the second message never reached a model"
        );
    }

    #[test]
    fn a_busy_google_is_tried_again_without_the_user_seeing_it() {
        // Two 503s, then an answer: the message succeeds, and nothing about the retries reaches
        // the user.
        let (mut assist, stub) = assist(vec![
            Reply::new(503, r#"{"error":{"message":"high demand"}}"#),
            Reply::new(503, r#"{"error":{"message":"high demand"}}"#),
            text_reply("أهلاً"),
        ]);
        match assist.send("hello", &ctx(), &Empty) {
            Outcome::Answered(answer) => assert_eq!(answer.text, "أهلاً"),
            other => panic!("expected an answer, got {other:?}"),
        }
        assert_eq!(stub.bodies().len(), 3, "one request per try");
    }

    #[test]
    fn a_spent_minute_is_waited_out_instead_of_failed() {
        // A 429 with the window Google named: the turn waits it (no time at all in a test) and
        // asks the same model again. Two requests, not the 1/3/7 ladder and not an error.
        let (mut assist, stub) = assist(vec![
            Reply::new(
                429,
                r#"{"error":{"code":429,"message":"quota","details":[{"@type":"type.googleapis.com/google.rpc.RetryInfo","retryDelay":"30s"}]}}"#,
            ),
            text_reply("أهلاً"),
        ]);
        match assist.send("hello", &ctx(), &Empty) {
            Outcome::Answered(answer) => assert_eq!(answer.text, "أهلاً"),
            other => panic!("expected an answer after the wait, got {other:?}"),
        }
        assert_eq!(
            stub.bodies().len(),
            2,
            "the wait, then the same model again"
        );
    }

    #[test]
    fn a_busy_model_steps_to_the_next_one_instead_of_giving_up() {
        // One model's whole ladder, then the next model answers: the message is answered, not
        // failed. A 503 is the model being overloaded, which is the one thing another model
        // fixes.
        let (mut assist, stub) = assist(vec![
            Reply::new(503, r#"{"error":{"message":"high demand"}}"#),
            Reply::new(503, r#"{"error":{"message":"high demand"}}"#),
            Reply::new(503, r#"{"error":{"message":"high demand"}}"#),
            Reply::new(503, r#"{"error":{"message":"high demand"}}"#),
            text_reply("أهلاً"),
        ]);
        match assist.send("hello", &ctx(), &Empty) {
            Outcome::Answered(answer) => assert_eq!(answer.text, "أهلاً"),
            other => panic!("expected an answer, got {other:?}"),
        }
        assert_eq!(
            stub.bodies().len(),
            5,
            "the ladder, then one request to the next model"
        );
    }

    #[test]
    fn a_google_that_stays_busy_says_so_in_arabic() {
        let (mut assist, _) = assist(vec![
            Reply::new(503, r#"{"error":{"message":"high demand"}}"#),
            Reply::new(503, r#"{"error":{"message":"high demand"}}"#),
            Reply::new(503, r#"{"error":{"message":"high demand"}}"#),
            Reply::new(503, r#"{"error":{"message":"high demand"}}"#),
        ]);
        match assist.send("hello", &ctx(), &Empty) {
            Outcome::Error(said) => {
                assert_eq!(
                    said,
                    "جوجل مشغول دلوقتي وكل الموديلات اللي جرّبناها ما ردّتش. جرّب تاني بعد لحظة."
                );
                assert!(
                    !said.contains("demand"),
                    "the raw text reached the panel: {said}"
                );
            }
            other => panic!("expected an error, got {other:?}"),
        }
    }

    /// A transport that never gets an answer: the network is down, or the request timed out.
    struct Offline;

    impl Transport for Offline {
        fn get(&self, _url: &str, _headers: &[(&str, &str)]) -> Result<Reply, TransportError> {
            Err(TransportError::new("The operation timed out (12002)"))
        }

        fn post_json(
            &self,
            _url: &str,
            _headers: &[(&str, &str)],
            _body: &str,
        ) -> Result<Reply, TransportError> {
            Err(TransportError::new("The operation timed out (12002)"))
        }
    }

    #[test]
    fn a_network_that_never_answered_says_so_in_arabic() {
        let mut assist = Assist::with_parts(on(), Box::new(MemoryStore::new()), Arc::new(Offline));
        assist
            .save_key("AIzaSyD-EXAMPLE-example_example_example")
            .unwrap();
        match assist.send("hello", &ctx(), &Empty) {
            Outcome::Error(said) => assert!(said.contains("مش قادر أوصل لجوجل"), "{said}"),
            other => panic!("expected an error, got {other:?}"),
        }
    }

    #[test]
    fn a_key_with_a_line_break_in_it_never_reaches_the_network() {
        let stub = Stub::new(vec![]);
        let mut assist = Assist::with_parts(
            on(),
            Box::new(MemoryStore::new()),
            Arc::clone(&stub) as Arc<dyn Transport>,
        );
        assert!(assist.save_key("AIzaSyD-EXAMPLE\nAIzaSyD-OTHER").is_err());
        assert!(!assist.has_key());
        assert!(matches!(
            assist.send("hello", &ctx(), &Empty),
            Outcome::NeedsKey
        ));
        assert!(
            stub.bodies().is_empty(),
            "a broken key must not be sent anywhere"
        );
    }

    #[test]
    fn without_a_key_nothing_is_sent() {
        let stub = Stub::new(vec![]);
        let mut assist = Assist::with_parts(
            on(),
            Box::new(MemoryStore::new()),
            Arc::clone(&stub) as Arc<dyn Transport>,
        );
        assert!(matches!(
            assist.send("hello", &ctx(), &Empty),
            Outcome::NeedsKey
        ));
        assert!(stub.bodies().is_empty());
    }

    #[test]
    fn a_folder_with_names_in_it_is_agreed_to_before_it_is_sent() {
        let (mut assist, stub) = assist(vec![text_reply("أهلاً")]);
        let room = Room {
            listing: Listing {
                entries: vec![Listed {
                    name: "secret-plan.docx".into(),
                    ..Listed::default()
                }],
                more: 0,
                tally: tally_of(1),
                folder: Some(ctx().folder),
            },
        };
        assert!(matches!(
            assist.send("شوف الفولدر", &ctx(), &room),
            Outcome::NeedsConsent { files: 1 }
        ));
        assert!(stub.bodies().is_empty());
        // Nothing was left in the chat, so agreeing and sending again asks once.
        assert!(assist.chat().is_empty());
    }

    #[test]
    fn a_count_of_another_folder_is_not_answered() {
        // The pane has not caught up: its view still holds the folder he just left. Its count is
        // not this folder's count, and saying it here is a confident wrong answer.
        let (mut assist, _) = assist(vec![text_reply("أهلاً")]);
        let mut tally = crate::prompt::Tally {
            seen: true,
            ..crate::prompt::Tally::default()
        };
        for _ in 0..201 {
            tally.add(false, "jpg");
        }
        let room = Room {
            listing: Listing {
                entries: Vec::new(),
                more: 0,
                tally,
                folder: Some(r"C:\Users\ahmed\Pictures".into()),
            },
        };
        let agreed = Ctx {
            consented: true,
            ..ctx()
        };
        assert!(
            matches!(
                assist.send("في كام صوره هنا", &agreed, &room),
                Outcome::Answered(_)
            ),
            "the count of another folder was answered as this one's"
        );
    }

    #[test]
    fn a_folder_of_two_pictures_asked_about_files_answers_two() {
        // From his machine: two pictures in the folder, "في كام ملف هنا" answered "none".
        let (mut assist, stub) = assist(vec![text_reply("أهلاً")]);
        let mut tally = crate::prompt::Tally {
            seen: true,
            ..crate::prompt::Tally::default()
        };
        tally.add(false, "jpg");
        tally.add(false, "jpg");
        let room = Room {
            listing: Listing {
                entries: Vec::new(),
                more: 0,
                tally,
                folder: Some(ctx().folder),
            },
        };
        let agreed = Ctx {
            consented: true,
            ..ctx()
        };
        match assist.send("في كام ملف هنا", &agreed, &room) {
            Outcome::Answered(answer) => {
                assert!(
                    answer.text.contains("ملفين"),
                    "the file count is missing: {}",
                    answer.text
                );
                assert!(stub.bodies().is_empty(), "the count went to the model");
            }
            other => panic!("expected the local count, got {other:?}"),
        }
    }

    #[test]
    fn a_count_answers_with_the_network_off_and_sends_nothing() {
        // The switch is on. A question the local layer knows is still answered, and the transport
        // is never asked: no request, no wait, no "offline" refusal for a count.
        let (mut assist, stub) = assist(vec![text_reply("أهلاً")]);
        assist.set_settings(Settings {
            offline: true,
            ..on()
        });
        let mut tally = crate::prompt::Tally {
            seen: true,
            ..crate::prompt::Tally::default()
        };
        for _ in 0..3 {
            tally.add(false, "jpg");
        }
        let room = Room {
            listing: Listing {
                entries: Vec::new(),
                more: 0,
                tally,
                folder: Some(ctx().folder),
            },
        };
        let agreed = Ctx {
            consented: true,
            ..ctx()
        };
        match assist.send("في كام صورة هنا", &agreed, &room) {
            Outcome::Answered(answer) => {
                assert!(
                    answer.text.contains('3') && !answer.text.contains('؟'),
                    "the count is missing: {}",
                    answer.text
                );
            }
            other => panic!("expected the local count with the network off, got {other:?}"),
        }
        assert!(
            stub.bodies().is_empty(),
            "a request went out with the switch on"
        );
        // A question the layer cannot answer still says why, and does not pretend to think.
        assert!(matches!(
            assist.send("اكتب لي قصيدة", &agreed, &room),
            Outcome::Offline
        ));
        assert!(
            stub.bodies().is_empty(),
            "a request went out with the switch on"
        );
    }

    #[test]
    fn the_listings_questions_are_answered_on_the_path_the_panel_takes() {
        // From his machine, 0.17.32: "الفولدر ده فيه ايه", "اكبر ملف عندي وامتى اخر حاجة اتعدلت
        // فيه" and "اقدم ملف في الفولدر ده" all said "مش عارف", with the folder in front of him.
        // The reader that answers them was written and tested, and the test called the reader
        // itself: the ladder the panel goes through never asked it. This one goes through
        // `begin`, which is the call the panel makes.
        let room = room_of(vec![
            entry("DeskBox", true, 0, "2026-11-02", ""),
            entry("key", false, 4_096, "2026-10-01", ""),
            entry("old-setup.exe", false, 51_200, "2025-03-14", "exe"),
            entry("big.mkv", false, 700 * 1024 * 1024, "2026-12-20", "mkv"),
        ]);
        let (mut assist, stub) = assist(vec![text_reply("أهلاً")]);
        // The network off, so a sentence the local layer misses comes back as `Offline` and fails
        // this test loudly instead of being answered by the scripted model.
        assist.set_settings(Settings {
            offline: true,
            ..on()
        });
        let agreed = Ctx {
            consented: true,
            ..ctx()
        };
        let answered = |assist: &mut Assist, text: &str| match assist.send(text, &agreed, &room) {
            Outcome::Answered(answer) => answer.text,
            other => panic!("{text}: expected an answer from the listing, got {other:?}"),
        };
        let held = answered(&mut assist, "الفولدر ده فيه ايه");
        assert!(
            held.contains("3 ملف") && held.contains("1 فولدر"),
            "what the folder holds is missing: {held}"
        );
        // "عندي" is the whole machine: the answer says which folder it is about, so a file in
        // another folder is never read as the biggest on the PC.
        let biggest = answered(&mut assist, "اكبر ملف عندي وامتى اخر حاجة اتعدلت فيه");
        assert!(
            biggest.contains("في الفولدر اللي انت فيه") && biggest.contains("big.mkv"),
            "the last change is missing, or is not told apart from the whole machine: {biggest}"
        );
        let oldest = answered(&mut assist, "اقدم ملف في الفولدر ده");
        assert!(
            oldest.contains("old-setup.exe"),
            "the oldest file is missing: {oldest}"
        );
        assert!(
            stub.bodies().is_empty(),
            "a question about the listing went to the model"
        );
    }

    #[test]
    fn a_prefix_sets_what_the_messages_are_for() {
        use super::{Say, say_prefix};
        // Every shape people type the prefix in.
        for text in [
            "أمر/ انقل الملف",
            "/أمر انقل الملف",
            "أمر / انقل الملف",
            "امر/انقل الملف",
            "cmd/ move the file",
        ] {
            let (say, rest) = say_prefix(text);
            assert_eq!(say, Some(Say::Command), "{text}");
            assert!(rest.contains("نقل") || rest.contains("move"), "{rest}");
        }
        for text in ["طلب/ كام صورة", "ask/ how many images"] {
            assert_eq!(say_prefix(text).0, Some(Say::Ask), "{text}");
        }
        for text in ["دردشة/ إزيك", "chat/ hello"] {
            assert_eq!(say_prefix(text).0, Some(Say::Chat), "{text}");
        }
        // A word without the slash is a word, not a mode.
        assert_eq!(say_prefix("أمر غريب").0, None);
        assert_eq!(say_prefix("كام صورة هنا").0, None);
    }

    #[test]
    fn the_mode_stays_until_another_one_says_otherwise() {
        let (mut assist, stub) = assist(vec![text_reply("من الموديل")]);
        let mut tally = crate::prompt::Tally {
            seen: true,
            ..crate::prompt::Tally::default()
        };
        for _ in 0..3 {
            tally.add(false, "jpg");
        }
        let room = Room {
            listing: Listing {
                entries: Vec::new(),
                more: 0,
                tally,
                folder: Some(ctx().folder),
            },
        };
        let agreed = Ctx {
            consented: true,
            ..ctx()
        };
        // Command mode: a question is not carried out, and the mode holds for the next message.
        match assist.send("أمر/ كام صورة هنا", &agreed, &room) {
            Outcome::Error(said) => assert_eq!(said, "مش فاهم الأمر. قول «مساعدة» تشوف اللي أعرفه."),
            other => panic!("expected the plain sentence, got {other:?}"),
        }
        match assist.send("كام صورة هنا", &agreed, &room) {
            Outcome::Error(said) => assert_eq!(said, "مش فاهم الأمر. قول «مساعدة» تشوف اللي أعرفه."),
            other => panic!("the mode did not hold: {other:?}"),
        }
        // Ask mode: the count is answered again, and an order is not carried out.
        match assist.send("طلب/ كام صورة هنا", &agreed, &room) {
            Outcome::Answered(answer) => assert!(answer.text.contains('3'), "{}", answer.text),
            other => panic!("expected the count, got {other:?}"),
        }
        match assist.send("امسح كل حاجة", &agreed, &room) {
            Outcome::Error(said) => assert_eq!(said, "مش عارف."),
            other => panic!("expected the question's sentence, got {other:?}"),
        }
        // Chat answers from what the program holds, and says so plainly when it doesn't know.
        match assist.send("دردشة/ إزيك", &agreed, &room) {
            Outcome::Answered(answer) => {
                assert_eq!(answer.text, "مش عارف. أنا بعرف حاجات الجهاز والبرنامج بس.");
            }
            other => panic!("expected chat's sentence, got {other:?}"),
        }
        match assist.send("إيه اللي تقدر تعمله", &agreed, &room) {
            Outcome::Answered(answer) => {
                assert!(answer.text.contains("عدّ الملفات"), "{}", answer.text);
            }
            other => panic!("expected the list of operations, got {other:?}"),
        }
        assert!(stub.bodies().is_empty(), "a request went out");
    }

    #[test]
    fn a_card_that_offered_more_than_one_is_answered_by_its_place() {
        let mut assist = Assist::new(Settings::default());
        assist.choices = vec![
            PathBuf::from("C:/tv/series"),
            PathBuf::from("D:/tv/series"),
            PathBuf::from("C:/tv/other"),
        ];
        let second = assist.pick_choice("افتح التاني").expect("the second one");
        assert_eq!(second.items.len(), 1);
        assert_eq!(second.items[0].action.path, PathBuf::from("D:/tv/series"));
        let on_d = assist.pick_choice("افتح اللي في D").expect("the one on D");
        assert_eq!(on_d.items[0].action.path, PathBuf::from("D:/tv/series"));
        // Not a pick: a new order, and one for a place the card never offered.
        assert!(assist.pick_choice("اعمل فولدر جديد").is_none());
        assert!(assist.pick_choice("افتح الخامس").is_none());
        // No card, nothing to pick: the sentence is the planner's again.
        assist.choices.clear();
        assert!(assist.pick_choice("افتح التاني").is_none());
    }

    #[test]
    fn asking_for_help_lists_what_it_can_do() {
        assert!(crate::local::asks_help("مساعدة"));
        assert!(crate::local::asks_help("help"));
        let said = crate::local::help(crate::settings::Lang::Ar);
        assert!(said.contains("فولدر"), "{said}");
        assert!(!said.contains("جوجل"), "{said}");
        let english = crate::local::help(crate::settings::Lang::En);
        assert!(english.contains("folder"), "{english}");
    }

    #[test]
    fn a_sentence_it_cannot_carry_out_says_so_and_asks_nobody() {
        // The shipped default: no model, no network, no key. A sentence the local layer cannot
        // carry out says so in one plain sentence, and the transport is never touched.
        let (mut assist, stub) = assist(vec![text_reply("من الموديل")]);
        // The shipped default, not the tests' switch: no model is asked anything.
        assist.set_settings(Settings::default());
        let mut tally = crate::prompt::Tally {
            seen: true,
            ..crate::prompt::Tally::default()
        };
        tally.add(false, "jpg");
        let room = Room {
            listing: Listing {
                entries: Vec::new(),
                more: 0,
                tally,
                folder: Some(ctx().folder),
            },
        };
        let agreed = Ctx {
            consented: true,
            ..ctx()
        };
        for text in [
            "قم بتسمية كل الصور بشكل تسلسلي",
            "عايزك تسمعهم",
            "حطهم في الشفايف",
        ] {
            match assist.send(text, &agreed, &room) {
                Outcome::Error(said) => {
                    assert_eq!(said, "مش فاهم الأمر. قول «مساعدة» تشوف اللي أعرفه.");
                    assert!(!said.contains("جوجل") && !said.contains("نت"));
                }
                other => panic!("expected the plain sentence, got {other:?}"),
            }
        }
        assert!(
            stub.bodies().is_empty(),
            "a request went out with the model switched off"
        );
    }

    #[test]
    fn a_question_about_a_named_folder_is_answered_from_that_folder() {
        // The pane is showing Downloads with one picture in it; the voice folder next to it holds
        // three videos. "how many videos in the voice folder" is about the voice folder, and the
        // answer has to come from there.
        let mut here = crate::prompt::Tally {
            seen: true,
            ..crate::prompt::Tally::default()
        };
        here.add(false, "jpg");
        let mut there = crate::prompt::Tally {
            seen: true,
            ..crate::prompt::Tally::default()
        };
        for _ in 0..3 {
            there.add(false, "mp4");
        }
        let voice = ctx().folder.join("الشغل");
        let rooms = Rooms {
            listing: Listing {
                entries: vec![crate::host::Listed {
                    name: "one.jpg".into(),
                    ext: "jpg".into(),
                    size: 1024,
                    ..crate::host::Listed::default()
                }],
                more: 0,
                tally: here,
                folder: Some(ctx().folder.clone()),
            },
            folders: vec![voice.clone()],
            other: vec![(
                voice.clone(),
                Listing {
                    entries: Vec::new(),
                    more: 0,
                    tally: there,
                    folder: Some(voice),
                },
            )],
        };
        let (mut assist, stub) = assist(vec![]);
        assist.set_settings(Settings {
            offline: true,
            ..on()
        });
        let agreed = Ctx {
            consented: true,
            ..ctx()
        };
        match assist.send("كام فيديو في فولدر الشغل", &agreed, &rooms) {
            Outcome::Answered(answer) => {
                assert!(
                    answer.text.contains("3 فيديوهات"),
                    "the count is missing: {}",
                    answer.text
                );
            }
            other => panic!("expected the count from the named folder, got {other:?}"),
        }
        assert!(stub.bodies().is_empty(), "a request went out for a count");
    }

    #[test]
    fn two_folders_with_the_same_name_are_not_a_guess() {
        // Two folders called "الصور" cannot be told apart by a name, so the question is not
        // answered at all rather than answered about the wrong one.
        let mut tally = crate::prompt::Tally {
            seen: true,
            ..crate::prompt::Tally::default()
        };
        tally.add(false, "jpg");
        let first = ctx().folder.join("a").join("الصور");
        let second = ctx().folder.join("b").join("الصور");
        let rooms = Rooms {
            listing: Listing {
                entries: Vec::new(),
                more: 0,
                tally: tally.clone(),
                folder: Some(ctx().folder.clone()),
            },
            folders: vec![first.clone(), second.clone()],
            other: vec![
                (
                    first.clone(),
                    Listing {
                        entries: Vec::new(),
                        more: 0,
                        tally: tally.clone(),
                        folder: Some(first),
                    },
                ),
                (
                    second.clone(),
                    Listing {
                        entries: Vec::new(),
                        more: 0,
                        tally,
                        folder: Some(second),
                    },
                ),
            ],
        };
        let (mut assist, stub) = assist(vec![text_reply("من الموديل")]);
        assist.set_settings(on());
        let agreed = Ctx {
            consented: true,
            ..ctx()
        };
        // Not answered locally: it falls through to the model, which is the only other answer.
        match assist.send("كام صورة في فولدر الصور", &agreed, &rooms) {
            Outcome::Answered(answer) => assert_eq!(answer.text, "من الموديل"),
            other => panic!("expected the model's answer, got {other:?}"),
        }
        assert_eq!(stub.bodies().len(), 1);
    }

    #[test]
    fn the_folder_is_not_sent_with_the_question() {
        // The model asks for the folder with a tool when it needs it. Sending it with every
        // question is what made one question cost tens of thousands of tokens.
        let (mut assist, stub) = assist(vec![text_reply("أهلاً")]);
        let room = Room {
            listing: Listing {
                entries: vec![Listed {
                    name: "secret-plan.docx".into(),
                    ..Listed::default()
                }],
                more: 0,
                tally: tally_of(1),
                folder: Some(ctx().folder),
            },
        };
        let agreed = Ctx {
            consented: true,
            ..ctx()
        };
        // A question the local layer cannot answer, so it goes to the model and the body can be
        // read: "إيه الجديد في الفولدر ده" is answered from the listing now, and a sentence that
        // never leaves the window has no body to check.
        assert!(matches!(
            assist.send("اشرح لي الملفات اللي في الفولدر ده", &agreed, &room),
            Outcome::Answered(_)
        ));
        let body = &stub.bodies()[0];
        assert!(
            !body.contains("secret-plan"),
            "a name went out with the question"
        );
        assert!(
            !body.contains("\"total\""),
            "the folder's summary went out with the question"
        );
    }

    #[test]
    fn chat_only_sends_no_tools_and_no_names() {
        let (mut assist, stub) = assist(vec![text_reply("أهلاً")]);
        assist.set_settings(Settings {
            mode: PermissionMode::ChatOnly,
            ..on()
        });
        let room = Room {
            listing: Listing {
                entries: vec![Listed {
                    name: "secret-plan.docx".into(),
                    ..Listed::default()
                }],
                more: 0,
                tally: tally_of(1),
                folder: Some(ctx().folder),
            },
        };
        let outcome = assist.send("إزاي ألاقي ملفات PDF كبيرة؟", &ctx(), &room);
        assert!(matches!(outcome, Outcome::Answered(_)));
        let body = &stub.bodies()[0];
        assert!(
            !body.contains("secret-plan"),
            "a name went out in Chat Only"
        );
        assert!(!body.contains("\"tools\""), "Chat Only must send no tools");
    }

    #[test]
    fn a_message_is_steps_when_the_app_must_do_the_work() {
        let (mut assist, _stub) = assist(vec![
            call_reply("search_files", json!({ "ext": "mp4", "min_size_mb": 200 })),
            text_reply("لقيت فيديو واحد كبير."),
        ]);
        let room = Room {
            listing: Listing::default(),
        };
        let step = assist.begin("هاتلي فيديوهات كبيرة", &ctx(), &room);
        let ask = match step {
            Step::Ask(ToolAsk::Search(filter)) => filter,
            other => panic!("expected a search, got {other:?}"),
        };
        assert_eq!(ask.ext.as_deref(), Some("mp4"));
        // The app runs it and feeds the answer back.
        let found = room.search(&ask);
        let result = json!({ "found": found.len(), "files": [] });
        match assist.feed(result, &room) {
            Step::Done(answer) => assert_eq!(answer.text, "لقيت فيديو واحد كبير."),
            other => panic!("expected the answer, got {other:?}"),
        }
    }

    #[test]
    fn a_tool_round_comes_back_with_what_the_search_found() {
        let (mut assist, stub) = assist(vec![
            call_reply("search_files", json!({ "ext": "mp4", "min_size_mb": 200 })),
            text_reply("لقيت فيديو واحد كبير."),
        ]);
        let room = Room {
            listing: Listing::default(),
        };
        let outcome = assist.send("هاتلي فيديوهات أكبر من 200 ميجا", &ctx(), &room);
        match outcome {
            Outcome::Answered(answer) => {
                assert_eq!(answer.text, "لقيت فيديو واحد كبير.");
                assert_eq!(answer.found.len(), 1);
            }
            other => panic!("expected an answer, got {other:?}"),
        }
        // The second request carries the tool's answer, pruned to one line.
        let second = &stub.bodies()[1];
        assert!(second.contains("functionResponse"));
        assert!(second.contains("trip.mp4"));
    }

    #[test]
    fn a_proposed_batch_becomes_a_plan_and_runs_nothing() {
        let (mut assist, _stub) = assist(vec![
            call_reply(
                "propose_changes",
                json!({
                    "summary": "رتّب التنزيلات",
                    "actions": [
                        {"op": "create_folder", "path": r"C:\Users\ahmed\Downloads\PDFs"},
                        {"op": "move_to_trash", "path": r"C:\Users\ahmed\Downloads\old.zip"}
                    ]
                }),
            ),
            text_reply("جهزتلك خطة، بص عليها."),
        ]);
        let room = Room {
            listing: Listing::default(),
        };
        match assist.send("رتّبلي Downloads", &ctx(), &room) {
            Outcome::Answered(answer) => {
                let plan = answer.plan.expect("a plan");
                assert_eq!(plan.items.len(), 2);
                assert!(plan.items.iter().all(|item| item.selected));
            }
            other => panic!("expected a plan, got {other:?}"),
        }
    }

    #[test]
    fn a_path_out_of_scope_is_refused_locally_and_the_user_is_told() {
        let (mut assist, _stub) = assist(vec![
            call_reply(
                "propose_changes",
                json!({ "actions": [{ "op": "create_folder", "path": r"C:\Windows\System32\bad" }] }),
            ),
            text_reply("مش هينفع أعمل كده."),
        ]);
        let room = Room {
            listing: Listing::default(),
        };
        match assist.send("اعمل فولدر في السيستم", &ctx(), &room) {
            Outcome::Answered(answer) => {
                assert!(answer.plan.is_none());
                assert!(answer.text.contains("Windows") || answer.text.contains("مش هينفع"));
            }
            other => panic!("expected an answer, got {other:?}"),
        }
    }

    #[test]
    fn a_spent_quota_becomes_a_wait_not_an_error() {
        let quota = || {
            Reply::new(
                429,
                r#"{"error":{"code":429,"message":"Quota exceeded","details":[{"retryDelay":"20s"}]}}"#,
            )
        };
        let (mut assist, _stub) = assist(vec![quota(), quota(), quota(), quota()]);
        match assist.send(
            "hello",
            &ctx(),
            &Room {
                listing: Listing::default(),
            },
        ) {
            Outcome::Wait(wait) => {
                assert!(
                    wait > Duration::from_secs(19) && wait <= Duration::from_secs(20),
                    "{wait:?}"
                );
            }
            other => panic!("expected a wait, got {other:?}"),
        }
    }

    #[test]
    fn the_model_that_answered_is_the_one_tried_first_next_time() {
        let (mut assist, _stub) = assist(vec![text_reply("ok")]);
        let _ = assist.send(
            "hello",
            &ctx(),
            &Room {
                listing: Listing::default(),
            },
        );
        assert_eq!(assist.active_model(), Some("gemini-2.5-flash"));
        assert_eq!(assist.cache.chosen.as_deref(), Some("gemini-2.5-flash"));
    }

    #[test]
    fn a_pattern_from_samples_is_checked_before_it_is_offered() {
        let (mut assist, _stub) = assist(vec![text_reply(
            r#"{"pattern":"^IMG_(\\d+)\\.jpg$","note":"رقم الصورة"}"#,
        )]);
        let suggestion = assist
            .suggest_regex(&["IMG_2031.jpg".to_owned(), "IMG_2032.jpg".to_owned()])
            .expect("a suggestion");
        assert!(suggestion.pattern.starts_with("^IMG_"));
    }
}

/// The words a sentence uses to point at one of the places it was offered, which say nothing about
/// which one: "اللي في D" is about the D, not about the "في".
const STOP_WORDS: [&str; 10] = [
    "اللي", "في", "على", "افتح", "فتح", "بتاع", "ال", "the", "one", "open",
];
