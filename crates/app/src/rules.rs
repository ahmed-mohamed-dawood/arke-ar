//! Rules that file new files for the user, the DropIt idea: a rule watches a folder, and a file
//! that appears there and matches it is copied or moved to where the rule says, or into one of
//! the desktop widgets.
//!
//! The rules are the user's, in `settings.json` next to the widgets (`Settings::rules`); a
//! background thread (`watch`) reads them every couple of seconds, so a change in Settings takes
//! effect without a restart. What a rule matches is either a whole kind of file (`Category`) or
//! the extensions the user picked, or pasted, minus the ones the rule leaves out. The first rule
//! that matches a file acts on it, so two rules cannot fight over one file.
//!
//! Only files that appear after the rules started are filed (`new_only`): what was already in the
//! folder is left alone. A name already taken in the destination gets " (2)", " (3)" and so on, so
//! nothing is overwritten, and a file another program has open is left for the next pass.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{
    AnyElement, App, ClipboardItem, Global, MouseButton, MouseDownEvent, SharedString, div,
    prelude::*, px,
};
use rust_i18n::t;
use serde::{Deserialize, Serialize};

use crate::settings::SettingsStore;
use crate::theme;
use crate::widgets::{self, WidgetKind};

/// How often the folders are looked at again.
const EVERY: Duration = Duration::from_secs(2);

/// A kind of file, with the extensions it covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Category {
    Images,
    Text,
    Documents,
    Sheets,
    Slides,
    Video,
    Audio,
    Archive,
    Shortcuts,
    Code,
}

impl Category {
    /// Every kind, in the order the page lists them.
    pub(crate) const ALL: [Self; 10] = [
        Self::Images,
        Self::Text,
        Self::Documents,
        Self::Sheets,
        Self::Slides,
        Self::Video,
        Self::Audio,
        Self::Archive,
        Self::Shortcuts,
        Self::Code,
    ];

    /// Its name (a locale key).
    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Images => "rules.cat_images",
            Self::Text => "rules.cat_text",
            Self::Documents => "rules.cat_documents",
            Self::Sheets => "rules.cat_sheets",
            Self::Slides => "rules.cat_slides",
            Self::Video => "rules.cat_video",
            Self::Audio => "rules.cat_audio",
            Self::Archive => "rules.cat_archive",
            Self::Shortcuts => "rules.cat_shortcuts",
            Self::Code => "rules.cat_code",
        }
    }

    /// The extensions of this kind, lowercase, without the dot: the list the page shows.
    pub(crate) fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Images => &[
                "png", "jpg", "jpeg", "gif", "bmp", "webp", "tif", "tiff", "heic", "heif", "avif",
                "ico", "svg", "raw", "cr2", "nef", "arw", "dng", "psd", "ai", "eps",
            ],
            Self::Text => &["txt", "md", "rtf", "log", "nfo", "srt", "vtt", "tex"],
            Self::Documents => &["pdf", "doc", "docx", "odt", "pages", "epub", "mobi", "djvu"],
            Self::Sheets => &["xls", "xlsx", "xlsm", "csv", "tsv", "ods", "numbers"],
            Self::Slides => &["ppt", "pptx", "pptm", "pps", "ppsx", "odp", "key"],
            Self::Video => &[
                "mp4", "mkv", "avi", "mov", "wmv", "flv", "webm", "m4v", "mpg", "mpeg", "3gp",
                "ts", "m2ts", "vob",
            ],
            Self::Audio => &[
                "mp3", "wav", "flac", "aac", "m4a", "ogg", "opus", "wma", "aiff", "alac", "mid",
                "midi",
            ],
            Self::Archive => &[
                "zip", "rar", "7z", "tar", "gz", "bz2", "xz", "iso", "cab", "zst", "lz", "lzma",
            ],
            Self::Shortcuts => &["lnk", "url", "desktop", "appref-ms", "webloc"],
            Self::Code => &[
                "rs", "py", "js", "ts", "jsx", "tsx", "c", "h", "cpp", "hpp", "cs", "java", "kt",
                "go", "rb", "php", "swift", "html", "css", "scss", "json", "xml", "yml", "yaml",
                "toml", "ini", "cfg", "sh", "ps1", "bat", "sql", "lua", "dart", "vue", "svelte",
            ],
        }
    }
}

/// What the rule does with a file it matched.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RuleAction {
    /// Into the destination, leaving the source empty.
    #[default]
    Move,
    /// Into the destination, keeping the original.
    Copy,
}

impl RuleAction {
    pub(crate) const ALL: [Self; 2] = [Self::Move, Self::Copy];

    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Move => "rules.action_move",
            Self::Copy => "rules.action_copy",
        }
    }
}

/// One rule, as the settings file keeps it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Rule {
    pub(crate) enabled: bool,
    /// The user's name for it.
    pub(crate) name: String,
    /// The folder it watches; empty is the desktop.
    pub(crate) source: String,
    /// Whole kinds of file it takes.
    pub(crate) categories: Vec<Category>,
    /// Single extensions the user picked or pasted (lowercase, no dot).
    pub(crate) extensions: Vec<String>,
    /// Extensions it leaves alone, whatever else it takes.
    pub(crate) excluded: Vec<String>,
    pub(crate) action: RuleAction,
    /// Where they go; empty when they go into a widget (`into_widget`).
    pub(crate) destination: String,
    /// A widget they go into instead of a folder; `destination` is filled in when the rules are
    /// read, so the thread never has to look at the settings.
    pub(crate) into_widget: Option<WidgetKind>,
    /// Leave what is already in the folder alone.
    pub(crate) new_only: bool,
}

impl Rule {
    /// A rule for `categories` from the desktop into `destination`.
    pub(crate) fn new(name: &str, categories: Vec<Category>, destination: &str) -> Self {
        Self {
            enabled: true,
            name: name.to_string(),
            source: String::new(),
            categories,
            extensions: Vec::new(),
            excluded: Vec::new(),
            action: RuleAction::Move,
            destination: destination.to_string(),
            into_widget: None,
            new_only: true,
        }
    }

    /// The folder it watches.
    pub(crate) fn source_dir(&self) -> PathBuf {
        if self.source.is_empty() {
            widgets::desktop_folder()
        } else {
            PathBuf::from(&self.source)
        }
    }

    /// Whether the file at `path` is one this rule takes.
    pub(crate) fn matches(&self, path: &Path) -> bool {
        let Some(ext) = path.extension() else {
            return false;
        };
        let ext = ext.to_string_lossy().to_lowercase();
        if ext.is_empty() || self.excluded.iter().any(|left| *left == ext) {
            return false;
        }
        if self.extensions.iter().any(|taken| *taken == ext) {
            return true;
        }
        self.categories
            .iter()
            .any(|category| category.extensions().contains(&ext.as_str()))
    }

    /// What it says it takes, in one line.
    fn summary(&self) -> String {
        let mut parts: Vec<String> = self
            .categories
            .iter()
            .map(|category| t!(category.title()).to_string())
            .collect();
        parts.extend(self.extensions.iter().cloned());
        if parts.is_empty() {
            return t!("rules.nothing").to_string();
        }
        parts.join(" · ")
    }
}

/// The rules the thread is running, shared with the settings page.
struct Running(Arc<Mutex<Vec<Rule>>>);

impl Global for Running {}

/// Starts the watcher, and hands it the rules as they are now.
pub(crate) fn start(cx: &mut App) {
    let shared: Arc<Mutex<Vec<Rule>>> = Arc::new(Mutex::new(Vec::new()));
    cx.set_global(Running(Arc::clone(&shared)));
    sync(cx);
    let spawned = std::thread::Builder::new()
        .name("widget-rules".into())
        .spawn(move || watch(shared));
    if let Err(err) = spawned {
        log::warn!("cannot start the filing rules: {err}");
    }
}

/// The rules changed: the thread takes the new ones on its next pass.
pub(crate) fn sync(cx: &mut App) {
    let store = SettingsStore::global(cx);
    let settings = store.read(cx);
    let widgets = settings.settings.widgets.clone();
    let mut rules = settings.settings.rules.clone();
    drop(settings);
    let Some(running) = cx.try_global::<Running>() else {
        return;
    };
    // A rule that files into a widget follows the widget's folder, wherever it is.
    for rule in &mut rules {
        if let Some(kind) = rule.into_widget
            && let Some(widget) = widgets.iter().find(|widget| widget.kind == kind)
        {
            rule.destination = widget.dir().to_string_lossy().into_owned();
        }
    }
    if let Ok(mut held) = running.0.lock() {
        *held = rules;
    }
}

/// The thread: every couple of seconds, the new files in every folder a rule watches.
fn watch(shared: Arc<Mutex<Vec<Rule>>>) {
    let mut seen: HashSet<PathBuf> = HashSet::new();
    // What was in the folders when the rules started is not theirs to file.
    for rule in snapshot(&shared) {
        for path in files_in(&rule.source_dir()) {
            seen.insert(path);
        }
    }
    loop {
        std::thread::sleep(EVERY);
        for rule in snapshot(&shared) {
            if !rule.enabled || rule.destination.is_empty() {
                continue;
            }
            for path in files_in(&rule.source_dir()) {
                if !seen.insert(path.clone()) || !rule.matches(&path) {
                    continue;
                }
                let destination = PathBuf::from(&rule.destination);
                if let Err(err) = file_into(&path, &destination, rule.action) {
                    log::warn!("rule {:?}: {path:?}: {err}", rule.name);
                }
            }
        }
    }
}

fn snapshot(shared: &Arc<Mutex<Vec<Rule>>>) -> Vec<Rule> {
    shared.lock().map(|rules| rules.clone()).unwrap_or_default()
}

/// The files directly in `dir`; empty when it cannot be read.
fn files_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(reading) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    reading
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.path())
        .collect()
}

/// Puts `from` into `dir`, as `action` says, never over a file that is already there.
fn file_into(from: &Path, dir: &Path, action: RuleAction) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let name = from
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stem = Path::new(&name)
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| name.clone());
    let ext = Path::new(&name)
        .extension()
        .map(|ext| format!(".{}", ext.to_string_lossy()))
        .unwrap_or_default();
    let mut target = dir.join(&name);
    let mut n = 2;
    while target.exists() {
        if n > 999 {
            return Err(std::io::Error::other("no free name"));
        }
        target = dir.join(format!("{stem} ({n}){ext}"));
        n += 1;
    }
    match action {
        RuleAction::Copy => {
            std::fs::copy(from, &target)?;
        }
        RuleAction::Move => {
            if std::fs::rename(from, &target).is_err() {
                // Another volume: copy it over, and only then let the original go.
                std::fs::copy(from, &target)?;
                std::fs::remove_file(from)?;
            }
        }
    }
    Ok(())
}

/// The words the copy button puts on the clipboard: a prompt for any assistant, in Arabic and
/// English, that answers with the extensions the user can paste back into a rule.
pub(crate) const PROMPT: &str = "أنا بجهز قاعدة تنظيم ملفات على ويندوز، وعايز قايمة بكل امتدادات \
نوع معين من الملفات. اكتبلي الامتدادات بس، مفصولة بمسافة أو سطر جديد، من غير نقطة قبل كل \
امتداد ومن غير أي شرح أو ترقيم. مثال على الشكل: png jpg jpeg gif webp\n\n\
I am setting up a Windows file-organising rule and need every extension of one kind of file. \
Answer with the extensions only, separated by spaces or new lines, without the leading dot and \
without numbering or commentary. Example shape: png jpg jpeg gif webp";

/// Copies [`PROMPT`] for the user to hand to an assistant.
pub(crate) fn copy_prompt(cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(PROMPT.to_string()));
}

/// Splits what the user pasted into extensions: spaces, commas, semicolons and new lines, with or
/// without the dot, in any case.
pub(crate) fn parse_extensions(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for word in text.split(|c: char| c.is_whitespace() || c == ',' || c == ';' || c == '|') {
        let word = word.trim().trim_start_matches('*').trim_start_matches('.');
        if word.is_empty() || word.len() > 12 {
            continue;
        }
        let word = word.to_lowercase();
        if word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            && !out.contains(&word)
        {
            out.push(word);
        }
    }
    out
}

// --- Settings > Widgets > Rules ---------------------------------------------------------

/// One rule's card: what it takes, where from, where to.
fn rule_card(rule: &Rule, index: usize, _cx: &mut App) -> AnyElement {
    let on = rule.enabled;
    let switch = crate::components::Switch::new(SharedString::from(format!("rule-{index}")), on)
        .on_toggle(move |_, _window, cx: &mut App| {
            SettingsStore::global(cx).update(cx, |store, cx| {
                store.update(
                    |settings| {
                        if let Some(rule) = settings.rules.get_mut(index) {
                            rule.enabled = !rule.enabled;
                        }
                    },
                    cx,
                );
            });
            sync(cx);
        });
    let mut actions = Vec::new();
    for action in RuleAction::ALL {
        let chosen = rule.action == action;
        actions.push(
            div()
                .px(theme::s_12())
                .py(theme::s_4())
                .rounded(theme::R_FULL)
                .border_1()
                .border_color(if chosen {
                    theme::here_line()
                } else {
                    theme::line()
                })
                .bg(if chosen {
                    theme::selection()
                } else {
                    theme::surface()
                })
                .text_size(theme::fs_12())
                .text_color(if chosen {
                    theme::text()
                } else {
                    theme::text_muted()
                })
                .child(SharedString::from(t!(action.title()).to_string()))
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, move |_: &MouseDownEvent, _window, cx| {
                    SettingsStore::global(cx).update(cx, |store, cx| {
                        store.update(
                            |settings| {
                                if let Some(rule) = settings.rules.get_mut(index) {
                                    rule.action = action;
                                }
                            },
                            cx,
                        );
                    });
                    sync(cx);
                })
                .into_any_element(),
        );
    }
    let mut categories = Vec::new();
    for category in Category::ALL {
        let chosen = rule.categories.contains(&category);
        categories.push(
            div()
                .px(theme::s_12())
                .py(theme::s_4())
                .rounded(theme::R_FULL)
                .border_1()
                .border_color(if chosen {
                    theme::here_line()
                } else {
                    theme::line()
                })
                .bg(if chosen {
                    theme::selection()
                } else {
                    theme::surface()
                })
                .text_size(theme::fs_12())
                .text_color(if chosen {
                    theme::text()
                } else {
                    theme::text_muted()
                })
                .child(SharedString::from(t!(category.title()).to_string()))
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, move |_: &MouseDownEvent, _window, cx| {
                    SettingsStore::global(cx).update(cx, |store, cx| {
                        store.update(
                            |settings| {
                                if let Some(rule) = settings.rules.get_mut(index) {
                                    if let Some(at) =
                                        rule.categories.iter().position(|c| *c == category)
                                    {
                                        rule.categories.remove(at);
                                    } else {
                                        rule.categories.push(category);
                                    }
                                }
                            },
                            cx,
                        );
                    });
                    sync(cx);
                })
                .into_any_element(),
        );
    }
    let where_to = if rule.into_widget.is_some() {
        t!("rules.into_widget").to_string()
    } else if rule.destination.is_empty() {
        t!("rules.no_destination").to_string()
    } else {
        rule.destination.clone()
    };
    div()
        .flex()
        .flex_col()
        .gap(theme::s_12())
        .p(theme::s_16())
        .rounded(theme::r_paper())
        .bg(theme::card())
        .border_1()
        .border_color(theme::line())
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(theme::s_12())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(theme::s_2())
                        .min_w(px(0.))
                        .child(
                            div()
                                .text_size(theme::fs_14())
                                .text_color(theme::text())
                                .child(SharedString::from(rule.name.clone())),
                        )
                        .child(
                            div()
                                .text_size(theme::fs_12())
                                .text_color(theme::text_muted())
                                .child(SharedString::from(rule.summary())),
                        ),
                )
                .child(switch),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(theme::s_8())
                .child(SharedString::from(format!(
                    "{} → {}",
                    t!("rules.from"),
                    where_to
                )))
                .children(actions),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(theme::s_8())
                .children(categories),
        )
        .into_any_element()
}

/// The rules section of Settings > Widgets.
pub(crate) fn page(cx: &mut App) -> Vec<AnyElement> {
    let rules = SettingsStore::global(cx).read(cx).settings.rules.clone();
    let mut out = Vec::new();
    out.push(
        div()
            .flex()
            .flex_col()
            .gap(theme::s_4())
            .child(
                div()
                    .text_size(theme::fs_15())
                    .text_color(theme::text())
                    .child(SharedString::from(t!("rules.title").to_string())),
            )
            .child(
                div()
                    .text_size(theme::fs_12())
                    .text_color(theme::text_muted())
                    .child(SharedString::from(t!("rules.intro").to_string())),
            )
            .into_any_element(),
    );
    if rules.is_empty() {
        out.push(
            div()
                .text_size(theme::fs_12())
                .text_color(theme::text_muted())
                .child(SharedString::from(t!("rules.none").to_string()))
                .into_any_element(),
        );
    }
    for (index, rule) in rules.iter().enumerate() {
        out.push(rule_card(rule, index, cx));
    }
    let add = div()
        .px(theme::s_16())
        .py(theme::s_8())
        .rounded(theme::R_FULL)
        .border_1()
        .border_color(theme::line())
        .bg(theme::surface())
        .text_size(theme::fs_13())
        .text_color(theme::text())
        .cursor_pointer()
        .child(SharedString::from(t!("rules.add").to_string()))
        .on_mouse_down(MouseButton::Left, |_: &MouseDownEvent, _window, cx| {
            SettingsStore::global(cx).update(cx, |store, cx| {
                store.update(
                    |settings| {
                        let destination = settings
                            .widgets
                            .iter()
                            .find(|widget| widget.kind == WidgetKind::DeskBox)
                            .map(|widget| widget.dir().to_string_lossy().into_owned())
                            .unwrap_or_default();
                        settings.rules.push(Rule::new(
                            "Images",
                            vec![Category::Images],
                            &destination,
                        ));
                    },
                    cx,
                );
            });
            sync(cx);
        })
        .into_any_element();
    let prompt = div()
        .px(theme::s_16())
        .py(theme::s_8())
        .rounded(theme::R_FULL)
        .border_1()
        .border_color(theme::line())
        .bg(theme::surface())
        .text_size(theme::fs_13())
        .text_color(theme::text())
        .cursor_pointer()
        .child(SharedString::from(t!("rules.copy_prompt").to_string()))
        .on_mouse_down(MouseButton::Left, |_: &MouseDownEvent, _window, cx| {
            copy_prompt(cx);
        })
        .into_any_element();
    out.push(
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(theme::s_8())
            .child(add)
            .child(prompt)
            .into_any_element(),
    );
    out
}
