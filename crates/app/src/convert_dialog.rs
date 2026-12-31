// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! "Convert to…" (Filee, the light one): the panel that converts what is picked into another
//! format beside it.
//!
//! What can be made from what is [`atheer_core::convert`]'s; this is the panel, the names the
//! converted files land under, and the thread the work runs on so the window stays live. The
//! formats offered are the ones every file picked can be made into, so a mixed selection offers
//! nothing and the menu doesn't open it (`shared_kind`).
//!
//! A picture becomes another picture or one PDF (a page each, in the order picked); a PDF becomes
//! its text; text becomes a PDF. A PDF is never drawn back into a picture, and a text with Arabic
//! letters isn't written into a PDF yet: both are said in the panel rather than done wrong
//! (`atheer_core::convert` says why).
//!
//! The work runs one file at a time on a thread of its own, and the panel counts them; Cancel
//! stops it between two files. A converted file is written beside the original, under its own
//! name with the new extension, and ` (2)`, ` (3)`… while that name is taken (never over the
//! original itself).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use atheer_core::convert::{self, Kind, Options, PageSize, Target};
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, EventEmitter, FocusHandle, Focusable, KeyBinding,
    SharedString, Window, actions, div, prelude::*,
};
use rust_i18n::t;

use crate::components::{Button, ButtonVariant, Dialog, DialogButtons, DialogWidth};
use crate::shell::Shell;
use crate::theme;

actions!(convert_dialog, [ConvertCancel]);

const CONTEXT: &str = "ConvertDialog";

pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", ConvertCancel, Some(CONTEXT))]);
}

/// What the panel tells the window when it closes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ConvertEvent {
    /// Closed: the files that were made are in the folder the pane shows.
    Closed,
}

/// Where the conversion has got to.
enum State {
    /// Nothing has been converted yet: the formats and the options are being picked.
    Choosing,
    /// Converting, `done` of `total` files.
    Working { done: usize, total: usize },
    /// Done: what was made, and what refused and why.
    Finished {
        made: Vec<PathBuf>,
        failed: Vec<(PathBuf, convert::Error)>,
    },
}

/// A step of the work, from its thread to the panel.
#[derive(Clone)]
struct Progress {
    done: usize,
    made: Vec<PathBuf>,
    failed: Vec<(PathBuf, convert::Error)>,
    /// The last one: nothing more comes.
    finished: bool,
}

pub(crate) struct ConvertDialog {
    /// What is being converted, in the order it was picked.
    files: Vec<PathBuf>,
    /// What all of them are.
    kind: Kind,
    target: Target,
    page: PageSize,
    /// Pictures are shrunk to this many pixels on their longer side.
    max_side: Option<u32>,
    /// The names the converted files will land under, beside each of them.
    names: Vec<PathBuf>,
    state: State,
    /// Stops the thread between two files.
    cancel: Arc<AtomicBool>,
    /// Decodes the system code page of a text file, as the reader does.
    shell: Arc<dyn Shell>,
    focus: FocusHandle,
    /// Cancelled, and fading out until the window drops it.
    leaving: bool,
}

impl EventEmitter<ConvertEvent> for ConvertDialog {}

impl Focusable for ConvertDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl ConvertDialog {
    pub(crate) fn new(files: Vec<PathBuf>, shell: Arc<dyn Shell>, cx: &mut Context<Self>) -> Self {
        let kind = convert::shared_kind(&files).unwrap_or(Kind::Image);
        let target = convert::targets(kind)
            .first()
            .copied()
            .unwrap_or(Target::Png);
        let mut this = Self {
            files,
            kind,
            target,
            page: PageSize::default(),
            max_side: None,
            names: Vec::new(),
            state: State::Choosing,
            cancel: Arc::new(AtomicBool::new(false)),
            shell,
            focus: cx.focus_handle(),
            leaving: false,
        };
        this.rename();
        this
    }

    /// The names the converted files will land under. Two files of one name in one folder get one
    /// name each, and nothing is ever written over the file it came from.
    fn rename(&mut self) {
        let mut taken: Vec<PathBuf> = Vec::new();
        self.names = if self.kind == Kind::Image
            && self.target == Target::Pdf
            && self.files.len() > 1
        {
            // One PDF for the batch, named after the first of them and how many went in.
            let Some(first) = self.files.first() else {
                return;
            };
            let stem = format!("{}-{}", stem_of(first), self.files.len());
            vec![free_name(first, &stem, Target::Pdf.extension(), &mut taken)]
        } else {
            self.files
                .iter()
                .map(|file| free_name(file, &stem_of(file), self.target.extension(), &mut taken))
                .collect()
        };
    }

    /// The formats to pick from, and what each one is called.
    fn format_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut buttons: Vec<AnyElement> = Vec::new();
        for target in convert::targets(self.kind) {
            let target = *target;
            let on = target == self.target;
            let button = Button::new(
                SharedString::from(format!("convert-to-{}", target.extension())),
                format_label(target),
            )
            .variant(if on {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Soft
            })
            .on_click(
                cx.listener(move |this, _: &ClickEvent, _, cx| this.choose_target(target, cx)),
            );
            buttons.push(div().flex_none().child(button).into_any_element());
        }
        vec![
            div()
                .flex()
                .flex_wrap()
                .gap(theme::s_4())
                .children(buttons)
                .into_any_element(),
        ]
    }

    /// The page size of a PDF, and how big a picture goes in.
    fn option_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows = Vec::new();
        if self.target == Target::Pdf {
            let pages: &[(PageSize, &'static str)] = if self.kind == Kind::Image {
                &[
                    (PageSize::A4, "convert.page_a4"),
                    (PageSize::Letter, "convert.page_letter"),
                    (PageSize::Image, "convert.page_image"),
                ]
            } else {
                &[
                    (PageSize::A4, "convert.page_a4"),
                    (PageSize::Letter, "convert.page_letter"),
                ]
            };
            let mut buttons: Vec<AnyElement> = Vec::new();
            for (page, key) in pages {
                let page = *page;
                let on = page == self.page;
                let button = Button::new(
                    SharedString::from(format!("convert-page-{}", page_key(page))),
                    t!(*key).into_owned(),
                )
                .variant(if on {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Soft
                })
                .on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.choose_page(page, cx)),
                );
                buttons.push(div().flex_none().child(button).into_any_element());
            }
            rows.push(self.option_row("convert-pages", t!("convert.page").into_owned(), buttons));
        }
        if self.kind == Kind::Image {
            let sides: [(Option<u32>, &'static str); 3] = [
                (None, "convert.size_original"),
                (Some(1920), "convert.size_1920"),
                (Some(1280), "convert.size_1280"),
            ];
            let mut buttons: Vec<AnyElement> = Vec::new();
            for (side, key) in sides {
                let on = side == self.max_side;
                let button = Button::new(
                    SharedString::from(format!("convert-size-{}", side.unwrap_or(0))),
                    t!(key).into_owned(),
                )
                .variant(if on {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Soft
                })
                .on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.choose_side(side, cx)),
                );
                buttons.push(div().flex_none().child(button).into_any_element());
            }
            rows.push(self.option_row("convert-sizes", t!("convert.size").into_owned(), buttons));
        }
        rows
    }

    /// A named row of choices.
    fn option_row(
        &self,
        id: &'static str,
        heading: String,
        buttons: Vec<AnyElement>,
    ) -> AnyElement {
        div()
            .id(id)
            .flex()
            .flex_col()
            .gap(theme::s_2())
            .child(
                div()
                    .text_size(theme::fs_12())
                    .text_color(theme::text_muted())
                    .child(heading),
            )
            .child(div().flex().flex_wrap().gap(theme::s_4()).children(buttons))
            .into_any_element()
    }

    fn choose_target(&mut self, target: Target, cx: &mut Context<Self>) {
        if self.target == target {
            return;
        }
        self.target = target;
        self.rename();
        cx.notify();
    }

    fn choose_page(&mut self, page: PageSize, cx: &mut Context<Self>) {
        if self.page == page {
            return;
        }
        self.page = page;
        cx.notify();
    }

    fn choose_side(&mut self, side: Option<u32>, cx: &mut Context<Self>) {
        if self.max_side == side {
            return;
        }
        self.max_side = side;
        cx.notify();
    }

    /// Converts the files, one after another on a thread of their own.
    fn start(&mut self, cx: &mut Context<Self>) {
        let files = self.files.clone();
        let names = self.names.clone();
        let (kind, target) = (self.kind, self.target);
        let options = Options {
            page: self.page,
            max_side: self.max_side,
        };
        // A batch of pictures becomes one PDF, so it is one file to make.
        let merged = kind == Kind::Image && target == Target::Pdf && files.len() > 1;
        let total = if merged { 1 } else { files.len() };
        let shell = Arc::clone(&self.shell);
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = Arc::clone(&cancel);
        self.state = State::Working { done: 0, total };
        let (tx, rx) = flume::unbounded();
        atheer_platform::spawn_thread("filee-convert", move || {
            let mut made: Vec<PathBuf> = Vec::new();
            let mut failed: Vec<(PathBuf, convert::Error)> = Vec::new();
            if merged {
                let result = names
                    .first()
                    .map_or(Err(convert::Error::Io), |to| merge(&files, to, &options));
                match result {
                    Ok(()) => made.extend(names.first().cloned()),
                    Err(err) => failed.extend(files.first().cloned().map(|file| (file, err))),
                }
                let _ = tx.send(Progress {
                    done: 1,
                    made,
                    failed,
                    finished: true,
                });
                return;
            }
            for (at, file) in files.iter().enumerate() {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let to = names.get(at);
                let result = to.map_or(Err(convert::Error::Io), |to| {
                    one(file, to, kind, target, &options, shell.as_ref())
                });
                match (result, to) {
                    (Ok(()), Some(to)) => made.push(to.clone()),
                    (Err(err), _) => failed.push((file.clone(), err)),
                    (Ok(()), None) => {}
                }
                let _ = tx.send(Progress {
                    done: at + 1,
                    made: made.clone(),
                    failed: failed.clone(),
                    finished: false,
                });
            }
            // The end, whether every file was converted or Cancel stopped it between two.
            let _ = tx.send(Progress {
                done: files.len(),
                made,
                failed,
                finished: true,
            });
        });
        cx.spawn(async move |this, cx| {
            while let Ok(progress) = rx.recv_async().await {
                let last = progress.finished;
                let _ = this.update(cx, |this, cx| {
                    this.state = if last {
                        State::Finished {
                            made: progress.made,
                            failed: progress.failed,
                        }
                    } else {
                        State::Working {
                            done: progress.done,
                            total,
                        }
                    };
                    cx.notify();
                });
                if last {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        if self.leaving {
            return;
        }
        // The thread stops at the file it is on; what it has made so far stays.
        self.cancel.store(true, Ordering::Relaxed);
        // The window keeps it a moment to fade out (`Workspace::on_convert`).
        self.leaving = true;
        cx.emit(ConvertEvent::Closed);
    }

    /// What the panel says it is about to convert.
    fn intro(&self) -> String {
        match self.files.as_slice() {
            [one] => file_name(one),
            files => t!(
                "convert.intro_many",
                count = atheer_core::format::format_count(files.len())
            )
            .into_owned(),
        }
    }

    /// Where the converted files go, as the panel says it.
    fn output(&self) -> String {
        match self.names.as_slice() {
            [one] => t!("convert.output", name = file_name(one)).into_owned(),
            names => t!(
                "convert.output_many",
                count = atheer_core::format::format_count(names.len())
            )
            .into_owned(),
        }
    }
}

impl Render for ConvertDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let finished = matches!(self.state, State::Finished { .. });
        let working = matches!(self.state, State::Working { .. });
        let mut panel = Dialog::new("convert", t!("convert.title").into_owned())
            .width(DialogWidth::Form)
            .leaving(self.leaving.then(|| "convert-leave".into()))
            .key_context(CONTEXT)
            .focus_scope(&self.focus)
            .on_action(cx.listener(|this, _: &ConvertCancel, _, cx| this.cancel(cx)))
            .on_dismiss(cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| this.cancel(cx)))
            .child(div().text_color(theme::text_muted()).child(self.intro()));
        if !finished {
            panel = panel.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(theme::s_8())
                    .child(
                        div()
                            .text_size(theme::fs_12())
                            .text_color(theme::text_muted())
                            .child(t!("convert.to").into_owned()),
                    )
                    .children(self.format_rows(cx))
                    .children(self.option_rows(cx))
                    .child(
                        div()
                            .text_size(theme::fs_12())
                            .text_color(theme::text_muted())
                            .child(self.output()),
                    ),
            );
        }
        panel = panel.children(self.progress_lines());
        let buttons = if finished {
            DialogButtons::new(
                Button::new("convert-close", t!("convert.close").into_owned())
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.cancel(cx))),
                Button::new("convert-again", t!("convert.again").into_owned())
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.again(cx))),
            )
        } else {
            DialogButtons::new(
                Button::new("convert-cancel", t!("confirm.cancel").into_owned())
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.cancel(cx))),
                Button::new("convert-run", t!("convert.run").into_owned())
                    .disabled(working)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.start(cx))),
            )
        };
        panel.buttons(buttons)
    }
}

impl ConvertDialog {
    /// Back to picking a format, with the same files: a second conversion of the same batch.
    fn again(&mut self, cx: &mut Context<Self>) {
        self.state = State::Choosing;
        self.rename();
        cx.notify();
    }

    /// What the panel says about the work: how far it has got, or what came of it.
    fn progress_lines(&self) -> Vec<Div> {
        let mut lines = Vec::new();
        match &self.state {
            State::Choosing => {}
            State::Working { done, total } => {
                lines.push(
                    div().text_color(theme::text_muted()).child(
                        t!(
                            "convert.working",
                            done = atheer_core::format::format_count(*done),
                            total = atheer_core::format::format_count(*total)
                        )
                        .into_owned(),
                    ),
                );
            }
            State::Finished { made, failed } => {
                if failed.is_empty() {
                    lines.push(
                        div().child(match made.as_slice() {
                            [one] => t!("convert.done_one", name = file_name(one)).into_owned(),
                            _ => t!(
                                "convert.done_many",
                                count = atheer_core::format::format_count(made.len())
                            )
                            .into_owned(),
                        }),
                    );
                } else {
                    lines.push(
                        div().child(
                            t!(
                                "convert.failed_many",
                                count = atheer_core::format::format_count(failed.len()),
                                total =
                                    atheer_core::format::format_count(made.len() + failed.len())
                            )
                            .into_owned(),
                        ),
                    );
                    // The first few, with why: the rest are in the folder, unchanged.
                    for (file, err) in failed.iter().take(4) {
                        lines.push(
                            div()
                                .text_size(theme::fs_12())
                                .text_color(theme::text_muted())
                                .child(
                                    t!(
                                        "convert.failed_one",
                                        name = file_name(file),
                                        why = error_text(*err)
                                    )
                                    .into_owned(),
                                ),
                        );
                    }
                }
            }
        }
        lines
    }
}

/// What a conversion that refused says, in the reader's language.
fn error_text(err: convert::Error) -> String {
    let key = match err {
        convert::Error::Io => "convert.err_io",
        convert::Error::Image => "convert.err_image",
        convert::Error::NoText => "convert.err_no_text",
        convert::Error::NotRepresentable => "convert.err_latin",
        convert::Error::Empty => "convert.err_empty",
        convert::Error::Unsupported => "convert.err_unsupported",
    };
    t!(key).into_owned()
}

/// The formats as the panel names them: their usual letters, in every language.
fn format_label(target: Target) -> &'static str {
    match target {
        Target::Png => "PNG",
        Target::Jpeg => "JPEG",
        Target::Webp => "WebP",
        Target::Bmp => "BMP",
        Target::Tiff => "TIFF",
        Target::Gif => "GIF",
        Target::Pdf => "PDF",
        Target::Txt => "TXT",
    }
}

/// The id a page size's button gets.
const fn page_key(page: PageSize) -> &'static str {
    match page {
        PageSize::A4 => "a4",
        PageSize::Letter => "letter",
        PageSize::Image => "image",
    }
}

/// `path`'s name, for the panel's sentences.
fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// `path`'s name without its extension: what the converted file is named after.
fn stem_of(path: &Path) -> String {
    path.file_stem().map_or_else(
        || "converted".to_owned(),
        |stem| stem.to_string_lossy().into_owned(),
    )
}

/// `stem.ext` beside `source`, or `stem (2).ext` and on while that name is taken: `taken` are the
/// names this batch has already given out, so two files of one name get one name each.
fn free_name(source: &Path, stem: &str, extension: &str, taken: &mut Vec<PathBuf>) -> PathBuf {
    let folder = source.parent().unwrap_or_else(|| Path::new("."));
    let mut nth = 1;
    loop {
        let name = if nth == 1 {
            format!("{stem}.{extension}")
        } else {
            format!("{stem} ({nth}).{extension}")
        };
        let candidate = folder.join(name);
        if candidate != source && !candidate.exists() && !taken.contains(&candidate) {
            taken.push(candidate.clone());
            return candidate;
        }
        nth += 1;
        if nth > 999 {
            return folder.join(format!("{stem} ({nth}).{extension}"));
        }
    }
}

/// Reads each picture and writes one PDF beside the first of them.
fn merge(files: &[PathBuf], to: &Path, options: &Options) -> Result<(), convert::Error> {
    let mut pictures: Vec<Vec<u8>> = Vec::with_capacity(files.len());
    for file in files {
        pictures.push(std::fs::read(file).map_err(|_why| convert::Error::Io)?);
    }
    let borrowed: Vec<&[u8]> = pictures.iter().map(Vec::as_slice).collect();
    let pdf = convert::pdf_from_images(&borrowed, options)?;
    std::fs::write(to, pdf).map_err(|_why| convert::Error::Io)
}

/// Reads one file, converts it, and writes the result beside it.
fn one(
    file: &Path,
    to: &Path,
    kind: Kind,
    target: Target,
    options: &Options,
    shell: &dyn Shell,
) -> Result<(), convert::Error> {
    let bytes = std::fs::read(file).map_err(|_why| convert::Error::Io)?;
    let legacy = |bytes: &[u8]| shell.decode_ansi(bytes);
    let converted = convert::convert(&bytes, kind, target, options, &legacy)?;
    std::fs::write(to, converted).map_err(|_why| convert::Error::Io)
}
