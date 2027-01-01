// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! A video behind the window: the same decoder Quick Look plays with (`video_host`), in a host of
//! its own, muted and looping, drawn under everything the window draws.
//!
//! The settings name the file (`background_video`). The video stands where the background picture
//! stands and under the same rules — where it shows, and the veils cards take over it
//! (`theme::backdrop_on_files`, `theme::card_raised`) — and it stands in for it: the picture is
//! drawn first, and a video that opened covers it. A file that can't play (no decoder on this
//! system, a broken file) leaves the picture in its place and nothing fails: the window is drawn
//! as it is without one.
//!
//! A wallpaper is a picture, so it is silent, it loops (the host's `ended` sends it back to the
//! start), and it stops when nothing can see it: the window hidden or minimized, and — when the
//! setting says so — while the app is in the background. Drawing a frame per frame is the cost of
//! the feature, and a window nobody sees has no reason to pay it.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use gpui::{AnyElement, App, Context, Window, div, prelude::*, px};

use crate::explorer::Services;
use crate::video_host::{Command, PlayState, Report, VideoSession};
use crate::workspace::Workspace;

/// The largest frame worth making when the screen can't be read: the window is never bigger than
/// the screen it is on, and this is the largest screen Atheer draws a window on.
const MAX_SCREEN: (u32, u32) = (2560, 1440);

/// The smallest frame worth making: under this a wallpaper reads as a blurred picture the moment
/// the window is big.
const MIN_FRAME: (u32, u32) = (640, 360);

/// The largest frame worth making: the screen's own size, so a 4K wallpaper on a 1440p screen
/// decodes at 1440p. The pixels nobody sees are paid for by the decoder, by the copy into the
/// ring and by the video memory the card has little of (a 4K ring is about six times a 1440p
/// one). Held between [`MIN_FRAME`] and [`MAX_SCREEN`], so a small window doesn't make a frame
/// that reads as a blurred picture once the window is big.
fn max_frame(window: &Window, cx: &App) -> (u32, u32) {
    // The host makes its frames in device pixels. A display's bounds are logical ones, so they
    // take the window's scale; the window's own drawable area is already device pixels.
    let size = match window.display(cx) {
        Some(display) => {
            let scale = window.scale_factor();
            display.visible_bounds().size.map(|side| side * scale)
        }
        None => window.viewport_size(),
    };
    let side = |value: f32, low: u32, high: u32| (value.round().max(1.) as u32).clamp(low, high);
    (
        side(f32::from(size.width), MIN_FRAME.0, MAX_SCREEN.0),
        side(f32::from(size.height), MIN_FRAME.1, MAX_SCREEN.1),
    )
}

/// Names each ring of frames this window draws, so two of them are never taken for one another.
static NEXT_RING: AtomicU64 = AtomicU64::new(1);

/// A new ring of textures from a host's handles; its first frame is texture 0. The same shape
/// Quick Look's own frames take (`explorer/preview/video.rs`), made here rather than reached for
/// there: the wallpaper owns its ring, and Quick Look's module keeps its own to itself. On Linux
/// the one handle is the ring's shared memory, mapped here.
fn ring(handles: Vec<u64>, width: u32, height: u32) -> crate::platform::SharedTexture {
    let id = NEXT_RING.fetch_add(1, Ordering::Relaxed);
    let handles: Arc<[u64]> = Arc::from(handles);
    let current = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    #[cfg(target_os = "linux")]
    return crate::platform::SharedTexture::new(id, handles, current, width, height);
    #[cfg(not(target_os = "linux"))]
    crate::platform::SharedTexture {
        id,
        handles,
        current,
        width,
        height,
    }
}

/// Why the video the settings name last failed to play, and which file it was. The settings page
/// says it under the video's own file, so a video that can't play is not a picture that came back
/// with no word about it. The reason itself, for a report, is in the log (`video_host.rs`).
static FAILURE: parking_lot::Mutex<Option<(PathBuf, String)>> = parking_lot::Mutex::new(None);

/// Why `path` failed to play, if it did: the line the settings page shows under its file.
pub(crate) fn failure(path: &Path) -> Option<String> {
    let failed = FAILURE.lock();
    let Some((failed, reason)) = failed.as_ref() else {
        return None;
    };
    (failed == path).then(|| reason.clone())
}

/// Records why `path` failed to play, for the settings page.
fn note_failure(path: &Path, reason: String) {
    *FAILURE.lock() = Some((path.to_path_buf(), reason));
}

/// The video opened and plays: what failed before it is no longer the truth.
fn clear_failure() {
    *FAILURE.lock() = None;
}

/// The window's video background.
pub(crate) struct VideoBackdrop {
    /// The file the settings name.
    path: Option<PathBuf>,
    /// The host playing it, while one does.
    session: Option<VideoSession>,
    /// The ring of frames the host writes into, once it opened.
    texture: Option<crate::platform::SharedTexture>,
    /// What the settings ask of it: play, or pause.
    wanted: bool,
    /// The most frames a second the settings ask for, 0 until a session is told.
    rate: u32,
    /// How strongly it shows, 0 to 1: the same `background_opacity` the picture takes.
    opacity: f32,
    /// The host could not play this file, so the still picture stands in for it.
    failed: bool,
}

impl VideoBackdrop {
    /// Nothing playing: the settings have not named a video yet.
    pub(crate) fn new() -> Self {
        Self {
            path: None,
            session: None,
            texture: None,
            wanted: true,
            rate: 0,
            opacity: 1.,
            failed: false,
        }
    }

    /// Follows the settings: opens the file they name, closes one they no longer do, and plays or
    /// pauses with them.
    pub(crate) fn sync(
        &mut self,
        path: Option<&Path>,
        paused: bool,
        rate: u32,
        opacity: f32,
        services: &Services,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.opacity = opacity;
        if self.path.as_deref() != path {
            self.close();
            self.path = path.map(Path::to_path_buf);
            self.failed = false;
            if let Some(file) = self.path.clone() {
                self.open(&file, services, window, cx);
            }
        }
        let wanted = !paused;
        if wanted != self.wanted {
            self.wanted = wanted;
            if let Some(session) = &self.session {
                session.send(if wanted {
                    Command::Play
                } else {
                    Command::Pause
                });
            }
        }
        // The frames a second the settings ask for: a card that is also drawing the window is
        // not asked for sixty. A session that just opened is told here.
        if rate != self.rate {
            self.rate = rate;
            if let Some(session) = &self.session {
                session.send(Command::FrameRate { max_fps: rate });
            }
        }
    }

    /// Whether a video is up: the window draws it in the picture's place.
    pub(crate) fn showing(&self) -> bool {
        self.texture.is_some() && !self.failed
    }

    /// The frame the host last wrote, over the whole window. `None` until it opens, or when it
    /// could not: the still picture is what shows then.
    ///
    /// Cover, never stretch: the picture keeps its shape and fills the window, and what it has too
    /// much of is cut at the edges — the way a wallpaper is laid. A stretched video is a video
    /// with the wrong shape, and a background is the one place nobody can miss it.
    pub(crate) fn element(&self, window: &Window) -> Option<AnyElement> {
        if !self.showing() {
            return None;
        }
        let texture = self.texture.clone()?;
        let view = window.viewport_size();
        let (vw, vh) = (f32::from(view.width), f32::from(view.height));
        let (tw, th) = (texture.width as f32, texture.height as f32);
        // The larger of the two fits, so neither side is short.
        let scale = if tw > 0. && th > 0. {
            (vw / tw).max(vh / th)
        } else {
            1.
        };
        let (w, h) = (tw * scale, th * scale);
        // Centred: the overflow is shared between the two edges.
        let (left, top) = ((vw - w) / 2., (vh - h) / 2.);
        let frame = |child: AnyElement| {
            div()
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(w))
                .h(px(h))
                .opacity(self.opacity)
                .child(child)
                .into_any_element()
        };
        // The same way Quick Look draws a video's frame (`explorer/preview/video.rs`).
        #[cfg(windows)]
        {
            Some(frame(gpui::surface(texture).size_full().into_any_element()))
        }
        #[cfg(target_os = "linux")]
        {
            let frames = texture.frames()?;
            Some(frame(gpui::surface(frames).size_full().into_any_element()))
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            let _ = texture;
            None
        }
    }

    /// Stops the video and lets its host go. The next window draws it again from the start.
    pub(crate) fn close(&mut self) {
        self.session = None;
        self.texture = None;
        // A session that opens next is told the rate again.
        self.rate = 0;
    }

    /// Opens `file` in a host of its own, and reads what the host says about it on a task of its
    /// own: the reports arrive while the window draws, never on its thread.
    fn open(
        &mut self,
        file: &Path,
        services: &Services,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let Some(session) = services.shell.open_video(file, max_frame(window, cx)) else {
            // No decoder here at all: the still picture stands in, silently.
            self.failed = true;
            return;
        };
        // A wallpaper is a picture: no sound, ever.
        session.send(Command::Mute { muted: true });
        if self.wanted {
            session.send(Command::Play);
        }
        let reports = session.reports.clone();
        let id = session.id;
        self.session = Some(session);
        cx.spawn_in(window, async move |this, cx| {
            // One update per batch: the host reports a frame, and a position or two, while the
            // window draws; each report on its own would be a redraw each.
            while let Ok(first) = reports.recv_async().await {
                let mut batch = vec![first];
                batch.extend(reports.try_iter());
                let alive = this.update_in(cx, |this, window, cx| {
                    this.video_backdrop.reports(id, batch, window, cx);
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// A batch of reports from the host: frames to draw, a size that changed, the end (back to
    /// the start for the loop), or the video failing (the picture takes its place).
    fn reports(
        &mut self,
        id: u64,
        batch: Vec<Report>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        for report in batch {
            self.report(id, report, window, cx);
        }
    }

    /// One report: a frame is presented (nothing is laid out again for it), and anything that
    /// changes what is drawn is a redraw.
    fn report(
        &mut self,
        id: u64,
        report: Report,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if self.session.as_ref().map(|s| s.id) != Some(id) {
            return;
        }
        match report {
            Report::Opened {
                width,
                height,
                handles,
                ..
            } => {
                clear_failure();
                if let Some(session) = &self.session {
                    session.keep_handles(&handles);
                }
                // A file with no picture (a sound track only) is no wallpaper.
                if width == 0 || height == 0 {
                    self.failed = true;
                } else {
                    self.texture = Some(ring(handles, width, height));
                }
                cx.notify();
            }
            Report::Resized {
                width,
                height,
                handles,
                ..
            } => {
                if let Some(session) = &self.session {
                    session.keep_handles(&handles);
                }
                if let (Some(old), Some(session)) = (self.texture.take(), &self.session) {
                    session.release_handles(&old.handles);
                }
                self.texture = Some(ring(handles, width, height));
                cx.notify();
            }
            Report::Frame { index, .. } => {
                if let Some(texture) = &self.texture {
                    texture.current.store(index, Ordering::Release);
                }
                // The frame is the only thing that changed: present it, without laying the window
                // out again (`preview/video.rs` does the same for a playing video).
                window.request_present();
            }
            // The loop: the host stops at the end, so it is sent back to the start, which is what
            // a wallpaper does. Nothing else is asked of it.
            Report::State {
                state: PlayState::Ended,
                ..
            } if self.wanted => {
                if let Some(session) = &self.session {
                    session.send(Command::Seek { seconds: 0. });
                    session.send(Command::Play);
                }
            }
            Report::State { .. } => cx.notify(),
            // Where it is: nothing here reads the time.
            Report::Position { .. } => {}
            // A decoder that failed mid-file, or a system that plays no videos at all: the still
            // picture is the background, the log has the reason (`video_host.rs`), and the
            // settings page says it in words.
            Report::Error { .. } => {
                self.failed = true;
                if let Some(path) = &self.path {
                    let why = rust_i18n::t!("settings.background_video_failed");
                    note_failure(path, why.into_owned());
                }
                self.close();
                cx.notify();
            }
            Report::Unavailable { .. } => {
                self.failed = true;
                if let Some(path) = &self.path {
                    let why = rust_i18n::t!("settings.background_video_no_decoder");
                    note_failure(path, why.into_owned());
                }
                self.close();
                cx.notify();
            }
            Report::Closed { .. } => {
                self.close();
                cx.notify();
            }
        }
    }
}

impl Workspace {
    /// Follows the settings: the video the window shows behind everything, paused when they say
    /// so or while the app is in the background (an optional setting, on by default: a window
    /// nobody is looking at has no reason to draw frames).
    pub(crate) fn sync_video_backdrop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Minimized or hidden, nothing of the window is on the screen, and frames drawn then are
        // paid for and never seen. It goes on playing the moment it is back.
        let hidden = crate::shell::window_ref(window)
            .map(crate::platform::sys::is_minimized)
            .unwrap_or(false);
        let (path, paused, rate, opacity) = {
            let settings = &crate::settings::SettingsStore::global(cx).read(cx).settings;
            (
                settings.background_video.clone(),
                settings.background_video_paused
                    || hidden
                    || (settings.background_video_pause_unfocused && !window.is_window_active()),
                settings.background_video_fps,
                f32::from(settings.background_opacity.clamp(5, 100)) / 100.,
            )
        };
        let services = self.services.clone();
        self.video_backdrop.sync(
            path.as_deref(),
            paused,
            rate,
            opacity,
            &services,
            window,
            cx,
        );
    }
}
