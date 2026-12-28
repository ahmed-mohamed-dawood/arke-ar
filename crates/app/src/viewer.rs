// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Atheer's own picture viewer: the window a picture opens in, instead of the program Windows
//! has for the type (Photos, or whatever else `.png` was last given to).
//!
//! One window, one picture at a time, in the folder's own order (the order the list shows it in),
//! so Next and Previous walk the folder the way the user sorted it. The picture fits the window
//! until the wheel zooms it around the pointer; a drag pans it, a double click goes between the
//! fit and the picture's own size, and Escape closes the window. The window is Atheer's own, drawn
//! by it as Properties and the dock are: the tab the picture was opened from keeps its place and
//! its selection, and nothing outside Atheer is started.
//!
//! The picture is decoded by Atheer's own decoder ([`atheer_core::thumbs::decode_photo`]); the types it
//! has none for (HEIC, AVIF, JPEG XL), and files too big to read into memory, come from Windows'
//! own picture of them, as Quick Look's do (#824). When neither gives one, the window says so and
//! offers to hand the file to the program Windows has for it, rather than showing an empty stage.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use atheer_core::Fs;
use atheer_core::filetype::FileKind;
use atheer_core::thumbs::Thumbnail;
use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, FocusHandle, Focusable, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Render, RenderImage, ScrollEvent,
    SharedString, Size, TitlebarOptions, Window, WindowBackgroundAppearance, WindowBounds,
    WindowControlArea, WindowHandle, WindowOptions, div, img, point, prelude::*, px, size,
};
use rust_i18n::t;

use crate::chrome::ChromeExt as _;
use crate::components::{Button, ButtonVariant};
use crate::explorer::Services;
use crate::explorer::preview::zoom;
use crate::shell::Shell;
use crate::theme::{self, UiFont as _};

/// The picture is decoded at most this long on its longer side: sharp enough zoomed in on a 4K
/// screen, and well inside the decoder's own memory budget.
const PICTURE_SIDE: u32 = 3840;
/// A file larger than this is not read into memory to decode: Windows' picture of it is shown
/// instead, as Quick Look shows one for the pictures Atheer has no decoder for (#824).
const MAX_SOURCE: u64 = 128 * 1024 * 1024;
/// How far in the picture zooms: eight times its fit.
const ZOOM_MAX: f32 = 8.;
/// One wheel notch's zoom, as Quick Look's.
const ZOOM_STEP: f32 = 1.2;
/// The window as it opens, and the smallest it goes; the screen caps the first.
const START: (f32, f32) = (1000., 700.);
const MIN: (f32, f32) = (420., 320.);

/// The viewer window that is open, if any. A picture opened while it is up shows in it, rather
/// than piling windows up.
#[derive(Default)]
struct Open(Option<WindowHandle<Viewer>>);

impl gpui::Global for Open {}

/// Whether `name` is a picture the viewer takes, by its extension.
pub(crate) fn is_picture_name(name: &str) -> bool {
    let Some((_, extension)) = name.rsplit_once('.') else {
        return false;
    };
    matches!(
        atheer_core::filetype::kind_for_extension(&extension.to_ascii_lowercase()),
        FileKind::Image
    )
}

/// Whether `path` is a picture, by its name.
pub(crate) fn is_picture(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(is_picture_name)
}

/// Shows `path` in the viewer, stepping through `order` (the pictures of its folder, in the order
/// the list has them) with Next and Previous. The window opens in the middle of the screen, or
/// comes forward when it is open already.
pub(crate) fn open(path: PathBuf, order: Vec<PathBuf>, services: &Services, cx: &mut App) {
    let (order, at) = with_picture(path, order);
    if let Some(handle) = cx.default_global::<Open>().0.take() {
        let shown = handle.update(cx, |viewer, window, cx| {
            viewer.show(order.clone(), at, cx);
            window.activate_window();
        });
        if shown.is_ok() {
            cx.default_global::<Open>().0 = Some(handle);
            return;
        }
        // The window is gone (closed since it was opened): a new one opens below.
    }
    let options = window_options(&order, at, cx);
    let services = services.clone();
    let opened = cx.open_window(options, move |window, cx| {
        cx.new(|cx| Viewer::new(services, order, at, window, cx))
    });
    match opened {
        Ok(handle) => cx.default_global::<Open>().0 = Some(handle),
        Err(err) => log::error!("the picture viewer could not be opened: {err:#}"),
    }
}

/// The pictures the viewer steps through, and where `path` is among them: the list it came with,
/// or the picture on its own when that list doesn't hold it (a search result, a picture outside
/// the folder shown).
fn with_picture(path: PathBuf, mut order: Vec<PathBuf>) -> (Vec<PathBuf>, usize) {
    if let Some(at) = order.iter().position(|other| *other == path) {
        return (order, at);
    }
    order.insert(0, path);
    (order, 0)
}

/// The name of the picture at `at`, for the window's title bar.
fn name_at(order: &[PathBuf], at: usize) -> String {
    order
        .get(at)
        .and_then(|path| path.file_name())
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}

/// How the window opens: Atheer's own title bar, in the middle of the screen.
fn window_options(order: &[PathBuf], at: usize, cx: &App) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(start_bounds(cx))),
        titlebar: Some(TitlebarOptions {
            title: Some(SharedString::from(name_at(order, at))),
            appears_transparent: true,
            ..Default::default()
        }),
        window_decorations: Some(crate::chrome::DECORATIONS),
        focus: true,
        app_id: crate::app_windows::window_app_id(),
        window_min_size: Some(size(theme::scaled_px(MIN.0), theme::scaled_px(MIN.1))),
        window_background: if theme::mica() {
            WindowBackgroundAppearance::MicaBackdrop
        } else {
            WindowBackgroundAppearance::Opaque
        },
        ..Default::default()
    }
}

/// Where the window opens: the middle of the main screen, most of it, and never larger than the
/// size it starts at.
fn start_bounds(cx: &App) -> Bounds<Pixels> {
    let wanted = size(theme::scaled_px(START.0), theme::scaled_px(START.1));
    let Some(screen) = crate::window_place::main_display(cx).map(|display| display.bounds()) else {
        return Bounds::new(point(px(60.), px(60.)), wanted);
    };
    let room = size(
        wanted.width.min(screen.size.width * 0.8),
        wanted.height.min(screen.size.height * 0.8),
    );
    Bounds::new(
        point(
            screen.origin.x + (screen.size.width - room.width) / 2.,
            screen.origin.y + (screen.size.height - room.height) / 2.,
        ),
        room,
    )
}

/// The title bar's height, and the footer's: the stage is what is left between them, and its size
/// is what the fit and the zoom are worked out in.
fn title_h() -> Pixels {
    theme::h_row_side()
}

fn footer_h() -> Pixels {
    theme::h_ctl_sm() + theme::s_8() * 2.
}

/// The stage's size: the window less its title bar and its footer.
fn stage_size(window: &Window) -> Size<Pixels> {
    let view = window.viewport_size();
    size(
        view.width,
        (view.height - title_h() - footer_h()).max(px(0.)),
    )
}

/// Where the picture sits in the stage when it is fitted: the stage's own bounds, its top-left
/// being the origin the picture is placed from.
fn fit_in(stage: Size<Pixels>, picture: &Picture) -> Bounds<Pixels> {
    zoom::fit_rect(
        Bounds::new(Point::default(), stage),
        picture.width,
        picture.height,
    )
}

/// The top-left the picture takes when it is zoomed from `before` to `after` with `focus` (in the
/// stage) left over the same point of it.
fn zoomed_tl(
    current: Point<Pixels>,
    before: Size<Pixels>,
    after: Size<Pixels>,
    focus: Point<Pixels>,
) -> Point<Pixels> {
    let fraction = |at: Pixels, start: Pixels, span: Pixels| {
        if span > px(0.) {
            (at - start) / span
        } else {
            0.5
        }
    };
    let x = fraction(focus.x, current.x, before.width);
    let y = fraction(focus.y, current.y, before.height);
    point(focus.x - x * after.width, focus.y - y * after.height)
}

/// What the window is showing.
enum State {
    /// The picture is being read and decoded.
    Loading,
    Picture(Picture),
    /// There is no picture to show, and why (or that there is none), said on the stage.
    Failed(String),
}

/// A picture ready to draw, and its own size in pixels (after the EXIF turn).
struct Picture {
    image: Arc<RenderImage>,
    width: u32,
    height: u32,
}

/// How the picture is shown: how much bigger than the fit, and its top-left in the stage.
#[derive(Clone, Copy)]
struct Zoom {
    factor: f32,
    pan: Point<Pixels>,
}

impl Default for Zoom {
    fn default() -> Self {
        Self {
            factor: 1.,
            pan: Point::default(),
        }
    }
}

impl Focusable for Viewer {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

pub(crate) struct Viewer {
    services: Services,
    /// The pictures Next and Previous step through: the folder's, in the list's order.
    order: Vec<PathBuf>,
    at: usize,
    state: State,
    zoom: Zoom,
    /// The last position of a drag that pans, while the button is down.
    drag: Option<Point<Pixels>>,
    /// Counts the pictures asked for: the answer to an older ask is dropped when it lands.
    asked: u64,
    focus: FocusHandle,
    /// The name on the window, which follows the picture.
    shown_title: String,
}

impl Viewer {
    fn new(
        services: Services,
        order: Vec<PathBuf>,
        at: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // Light or dark, the accent and the material, as the main window has them.
        crate::workspace::apply_theme(window, cx);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut viewer = Self {
            services,
            order,
            at,
            state: State::Loading,
            zoom: Zoom::default(),
            drag: None,
            asked: 0,
            focus,
            shown_title: String::new(),
        };
        viewer.load(cx);
        viewer
    }

    /// Shows `order[at]` in a window that is open already.
    fn show(&mut self, order: Vec<PathBuf>, at: usize, cx: &mut Context<Self>) {
        self.order = order;
        self.at = at;
        self.load(cx);
    }

    /// Reads the picture at `at` and shows it. The read and the decode are off the UI thread, and
    /// the answer lands on this view when it is ready; a picture asked for later wins.
    fn load(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.order.get(self.at).cloned() else {
            return;
        };
        self.asked += 1;
        let asked = self.asked;
        self.replace(State::Loading, cx);
        self.zoom = Zoom::default();
        self.drag = None;
        let fs = Arc::clone(&self.services.fs);
        let shell = Arc::clone(&self.services.shell);
        let decoded = cx.background_spawn(async move { read_picture(&*fs, &*shell, &path) });
        cx.spawn(async move |this, cx| {
            let picture = decoded.await;
            let _ = this.update(cx, |viewer, cx| {
                if viewer.asked != asked {
                    return;
                }
                let state = match picture {
                    Ok((thumbnail, width, height)) => {
                        crate::media::to_render_image(thumbnail).map_or_else(
                            || State::Failed(t!("preview.no_preview").to_string()),
                            |image| {
                                State::Picture(Picture {
                                    image,
                                    width,
                                    height,
                                })
                            },
                        )
                    }
                    Err(why) => State::Failed(why),
                };
                viewer.replace(state, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Shows `state`, letting go of the picture it replaces (out of the GPU's atlas).
    fn replace(&mut self, state: State, cx: &mut Context<Self>) {
        if let State::Picture(before) = std::mem::replace(&mut self.state, state) {
            crate::media::drop_image_later(before.image, cx);
        }
    }

    /// Next (`forward`) or previous picture in the folder's order.
    fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let last = self.order.len().saturating_sub(1);
        let at = if forward {
            (self.at + 1).min(last)
        } else {
            self.at.saturating_sub(1)
        };
        if at == self.at {
            return;
        }
        self.at = at;
        self.load(cx);
    }

    /// The first or the last picture (Home and End).
    fn jump(&mut self, at: usize, cx: &mut Context<Self>) {
        let at = at.min(self.order.len().saturating_sub(1));
        if at == self.at {
            return;
        }
        self.at = at;
        self.load(cx);
    }

    /// Back to the fit, which is how a picture opens.
    fn fit(&mut self, cx: &mut Context<Self>) {
        self.zoom = Zoom::default();
        self.drag = None;
        cx.notify();
    }

    /// Zooms one step in (`closer`) or out, around the middle of the stage.
    fn zoom_step(&mut self, closer: bool, window: &Window, cx: &mut Context<Self>) {
        let factor = if closer {
            self.zoom.factor * ZOOM_STEP
        } else {
            self.zoom.factor / ZOOM_STEP
        };
        self.zoom_to(factor, None, window, cx);
    }

    /// A double click: the picture's own size, or the fit when it is shown at its own size already.
    fn toggle_size(&mut self, at: Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        let factor = if (self.zoom.factor - 1.).abs() < 0.01 {
            self.actual_factor(window)
        } else {
            1.
        };
        self.zoom_to(factor, Some(at), window, cx);
    }

    /// The zoom at which one pixel of the picture is one pixel of the screen.
    fn actual_factor(&self, window: &Window) -> f32 {
        let State::Picture(picture) = &self.state else {
            return 1.;
        };
        let fit = fit_in(stage_size(window), picture);
        if fit.size.width <= px(0.) {
            return 1.;
        }
        let actual = picture.width as f32 / window.scale_factor();
        (actual / f32::from(fit.size.width)).clamp(1., ZOOM_MAX)
    }

    /// Zooms to `factor` (1 is the fit), keeping `around` (in the window, or the middle of the
    /// stage) over the same point of the picture, as image viewers do.
    fn zoom_to(
        &mut self,
        factor: f32,
        around: Option<Point<Pixels>>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let State::Picture(picture) = &self.state else {
            return;
        };
        let stage = stage_size(window);
        let fit = fit_in(stage, picture);
        if fit.size.width <= px(0.) || fit.size.height <= px(0.) {
            return;
        }
        let factor = factor.clamp(1., ZOOM_MAX);
        let before = size(
            fit.size.width * self.zoom.factor,
            fit.size.height * self.zoom.factor,
        );
        let after = size(fit.size.width * factor, fit.size.height * factor);
        let current = zoom::clamp_pan(self.zoom.pan, before, stage);
        // The stage begins under the title bar, and the pointer comes in window coordinates.
        let focus = around.map_or_else(
            || point(stage.width / 2., stage.height / 2.),
            |at| point(at.x, at.y - title_h()),
        );
        let pan = zoomed_tl(current, before, after, focus);
        self.zoom = Zoom {
            factor,
            pan: zoom::clamp_pan(pan, after, stage),
        };
        cx.notify();
    }

    /// Hands the picture to the program Windows has for the type: the way out when the viewer has
    /// no picture to show for it.
    fn open_externally(&self, _: &mut Context<Self>) {
        let Some(path) = self.order.get(self.at).cloned() else {
            return;
        };
        let shell = Arc::clone(&self.services.shell);
        crate::explorer::spawn_thread("viewer-open", move || {
            if let Err(error) = shell.open(&path, None) {
                log::warn!(
                    "the viewer could not hand {} to its program: {error}",
                    path.display()
                );
            }
        });
    }

    fn on_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = &e.keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        // The list's own sense of left and right: in a right-to-left window the next picture is
        // the one to the left.
        let rtl = atheer_ui::direction::is_rtl();
        match e.keystroke.key.as_str() {
            "escape" => window.remove_window(),
            "left" => self.step(rtl, cx),
            "right" => self.step(!rtl, cx),
            "home" => self.jump(0, cx),
            "end" => self.jump(usize::MAX, cx),
            "+" | "=" | "add" => self.zoom_step(true, window, cx),
            "-" | "_" | "subtract" => self.zoom_step(false, window, cx),
            "0" => self.fit(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn pressed(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if e.button != MouseButton::Left {
            return;
        }
        if e.click_count >= 2 {
            self.toggle_size(e.position, window, cx);
            return;
        }
        self.drag = Some(e.position);
        window.focus(&self.focus, cx);
    }

    fn moved(&mut self, e: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if e.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
            return;
        }
        let Some(last) = self.drag else {
            return;
        };
        let moved = e.position - last;
        self.drag = Some(e.position);
        if self.zoom.factor <= 1. {
            return;
        }
        let State::Picture(picture) = &self.state else {
            return;
        };
        let stage = stage_size(window);
        let fit = fit_in(stage, picture);
        let content = size(
            fit.size.width * self.zoom.factor,
            fit.size.height * self.zoom.factor,
        );
        let pan = point(self.zoom.pan.x + moved.x, self.zoom.pan.y + moved.y);
        self.zoom.pan = zoom::clamp_pan(pan, content, stage);
        cx.notify();
    }

    fn released(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.drag = None;
    }

    fn scrolled(&mut self, e: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        // Windows reports a wheel notch as three lines, so three lines (or the same distance in
        // touchpad pixels) make one zoom step.
        let line = theme::scaled_px(20.);
        let notches = zoom::wheel_notches(e.delta.pixel_delta(line).y, line);
        if notches == 0. {
            return;
        }
        let factor = self.zoom.factor * ZOOM_STEP.powf(notches);
        self.zoom_to(factor, Some(e.position), window, cx);
        cx.stop_propagation();
    }

    /// Where the picture is drawn: its size at the zoom, at its top-left in the stage.
    fn picture_element(&self, picture: &Picture, window: &Window) -> AnyElement {
        let stage = stage_size(window);
        let fit = fit_in(stage, picture);
        let content = size(
            fit.size.width * self.zoom.factor,
            fit.size.height * self.zoom.factor,
        );
        let pan = zoom::clamp_pan(self.zoom.pan, content, stage);
        img(Arc::clone(&picture.image))
            .absolute()
            .left(pan.x)
            .top(pan.y)
            .w(content.width)
            .h(content.height)
            .into_any_element()
    }

    /// The stage: the picture over the dark backdrop, and the pointer's way of zooming it.
    fn stage(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let body = match &self.state {
            State::Loading => div().into_any_element(),
            State::Failed(why) => Self::failed(why.clone(), cx),
            State::Picture(picture) => self.picture_element(picture, window),
        };
        div()
            .id("viewer-stage")
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .bg(theme::video_stage())
            .when(self.zoom.factor > 1., |d| {
                d.cursor(gpui::CursorStyle::OpenHand)
            })
            .child(body)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::pressed))
            .on_mouse_move(cx.listener(Self::moved))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::released))
            .on_scroll(cx.listener(Self::scrolled))
            .into_any_element()
    }

    /// No picture to show: said plainly, with the way out to the program Windows has for the type.
    fn failed(why: String, cx: &mut Context<Self>) -> AnyElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(theme::s_12())
            .child(div().text_color(theme::text_muted()).child(why))
            .child(
                Button::new("viewer-open-external", t!("props.act_open").to_string())
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.open_externally(cx))),
            )
            .into_any_element()
    }

    fn title_bar(&self, window: &Window) -> AnyElement {
        div()
            .flex_none()
            .h(title_h())
            .flex()
            .items_center()
            .child(
                div()
                    .id("viewer-titlebar")
                    .caption_area(WindowControlArea::Drag)
                    .flex_1()
                    .h_full()
                    .px(theme::s_16())
                    .flex()
                    .items_center()
                    .gap(theme::s_8())
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(theme::fs_13())
                            .text_color(theme::text_muted())
                            .child(name_at(&self.order, self.at)),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(theme::fs_12())
                            .text_color(theme::text_subtle())
                            .child(self.position_text()),
                    ),
            )
            .child(
                div()
                    .pr(theme::s_8())
                    .child(crate::explorer::caption_buttons(window)),
            )
            .into_any_element()
    }

    /// Where the picture is among the folder's: nothing for a folder with a single picture.
    fn position_text(&self) -> String {
        if self.order.len() < 2 {
            return String::new();
        }
        t!(
            "preview.position",
            index = (self.at + 1).to_string(),
            total = self.order.len().to_string()
        )
        .into_owned()
    }

    /// The percentage the picture is drawn at, its own size being 100%.
    fn percent(&self, window: &Window) -> String {
        let State::Picture(picture) = &self.state else {
            return String::new();
        };
        let fit = fit_in(stage_size(window), picture);
        let actual = picture.width as f32 / window.scale_factor();
        if fit.size.width <= px(0.) || actual <= 0. {
            return String::new();
        }
        let shown = f32::from(fit.size.width) * self.zoom.factor;
        format!("{:.0}%", shown / actual * 100.)
    }

    fn footer(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let last = self.order.len().saturating_sub(1);
        let shown = matches!(&self.state, State::Picture(_));
        div()
            .flex_none()
            .h(footer_h())
            .px(theme::s_12())
            .flex()
            .items_center()
            .gap(theme::s_8())
            .child(
                Button::new("viewer-prev", t!("preview.prev_item").to_string())
                    .variant(ButtonVariant::Quiet)
                    .disabled(self.at == 0)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.step(false, cx))),
            )
            .child(
                div()
                    .min_w(theme::scaled_px(64.))
                    .flex()
                    .justify_center()
                    .text_color(theme::text_muted())
                    .child(self.position_text()),
            )
            .child(
                Button::new("viewer-next", t!("preview.next_item").to_string())
                    .variant(ButtonVariant::Quiet)
                    .disabled(self.at >= last)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.step(true, cx))),
            )
            .child(div().flex_1())
            .child(
                Button::new("viewer-fit", t!("preview.zoom_fit").to_string())
                    .variant(ButtonVariant::Quiet)
                    .disabled(!shown)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.fit(cx))),
            )
            .child(
                div()
                    .min_w(theme::scaled_px(44.))
                    .text_color(theme::text_muted())
                    .child(self.percent(window)),
            )
            .into_any_element()
    }
}

impl Render for Viewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The window's own frame: whether it builds names for a screen reader is its own state,
        // not that of the window drawn before it.
        crate::a11y::sync(window);
        // Screen readers (and the taskbar) name the window by its title: it follows the picture.
        let title = name_at(&self.order, self.at);
        if title != self.shown_title {
            window.set_window_title(&title);
            self.shown_title = title;
        }
        div()
            .id("viewer")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme::frame())
            .ui_font()
            .text_size(theme::fs_13())
            .text_color(theme::text())
            .child(self.title_bar(window))
            .child(self.stage(window, cx))
            .child(self.footer(window, cx))
            // Over everything: the edges that resize the window where the system doesn't.
            .children(crate::chrome::resize_frame(window))
    }
}

/// The picture at `path`, ready to draw and in its own size: Atheer's own decoder first, then
/// Windows' picture for a type it has no decoder for (HEIC, AVIF, JPEG XL) or a file too big to
/// read into memory. Background thread.
fn read_picture(
    fs: &dyn Fs,
    shell: &dyn Shell,
    path: &Path,
) -> Result<(Thumbnail, u32, u32), String> {
    if let Ok(bytes) = fs.read(path, MAX_SOURCE)
        && let Ok(photo) = atheer_core::thumbs::decode_photo(&bytes, PICTURE_SIDE)
    {
        return Ok((photo.image, photo.width, photo.height));
    }
    match shell.video_thumbnail(path, PICTURE_SIDE) {
        Ok(Some(picture)) => {
            let (width, height) = (picture.width, picture.height);
            Ok((picture, width, height))
        }
        Ok(None) => Err(t!("preview.no_preview").to_string()),
        Err(error) => {
            log::info!("viewer: no picture for {}: {error}", path.display());
            Err(t!("preview.no_preview").to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{is_picture_name, zoomed_tl};
    use gpui::{point, px, size};

    #[test]
    fn the_names_of_pictures_are_pictures() {
        assert!(is_picture_name("photo.PNG"));
        assert!(is_picture_name("a.b.jpeg"));
        assert!(is_picture_name("scan.tiff"));
        assert!(is_picture_name("camera.CR2"));
        assert!(!is_picture_name("notes.txt"));
        assert!(!is_picture_name("archive.zip"));
        assert!(!is_picture_name("no-extension"));
    }

    #[test]
    fn zooming_keeps_the_point_under_the_pointer() {
        // A 100×100 picture, zoomed to 200×200 with the pointer on its middle: the middle stays
        // under the pointer, so the picture's top-left moves to the middle of the stage less
        // half of what it now is.
        let before = size(px(100.), px(100.));
        let after = size(px(200.), px(200.));
        let current = point(px(150.), px(150.));
        assert_eq!(
            zoomed_tl(current, before, after, point(px(200.), px(200.))),
            point(px(100.), px(100.))
        );
    }

    #[test]
    fn zooming_on_a_corner_leaves_that_corner_where_it_is() {
        let before = size(px(100.), px(100.));
        let after = size(px(400.), px(400.));
        let current = point(px(150.), px(150.));
        assert_eq!(
            zoomed_tl(current, before, after, point(px(150.), px(150.))),
            point(px(150.), px(150.))
        );
    }
}
