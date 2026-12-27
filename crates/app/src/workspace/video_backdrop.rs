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

use gpui::{AnyElement, Context, Window, px, prelude::*};

use crate::services::Services;
use crate::video_host::{Command, PlayState, Report, VideoSession};
use crate::workspace::Workspace;

/// The largest frame worth making: the window is never bigger than the screen.
const MAX: (u32, u32) = (3840, 2160);

/// The window's video background.
pub(crate) struct VideoBackdrop {
    /// The file the settings name.
    path: Option<PathBuf>,
    /// The host playing it, while one does.
    session: Option<VideoSession>,
    /// The ring of frames the host writes into, once it opened.
    texture: Option<crate::platform::SharedTexture>,
    /// What the host last said it was doing.
    state: PlayState,
    /// What the settings ask of it: play, or pause.
    wanted: bool,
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
            state: PlayState::Paused,
            wanted: true,
            failed: false,
        }
    }

    /// Follows the settings: opens the file they name, closes one they no longer do, and plays or
    /// pauses with them.
    pub(crate) fn sync(
        &mut self,
        path: Option<&Path>,
        paused: bool,
        services: &Services,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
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
        self.state = PlayState::Paused;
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
        let Some(session) = services.shell.open_video(file, MAX) else {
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
        self.state = if self.wanted {
            PlayState::Playing
        } else {
            PlayState::Paused
        };
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(report) = reports.recv_async().await {
                let alive = this.update_in(cx, |this, window, cx| {
                    this.video_backdrop.report(id, report, window, cx);
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// One report from the host: a frame to draw, a size that changed, the end (back to the start
    /// for the loop), or the video failing (the picture takes its place).
    fn report(&mut self, id: u64, report: Report, window: &mut Window, cx: &mut Context<Workspace>) {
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
                if let Some(session) = &self.session {
                    session.keep_handles(&handles);
                }
                // A file with no picture (a sound track only) is no wallpaper.
                if width == 0 || height == 0 {
                    self.failed = true;
                } else {
                    self.texture = Some(crate::explorer::preview::video::ring(
                        handles, width, height,
                    ));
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
                self.texture = Some(crate::explorer::preview::video::ring(
                    handles, width, height,
                ));
                cx.notify();
            }
            Report::Frame { index, .. } => {
                if let Some(texture) = &self.texture {
                    texture.current.store(index, std::sync::atomic::Ordering::Release);
                }
                cx.notify();
            }
            Report::State { state, .. } => {
                // The loop: the host stops at the end, so it is sent back to the start, which is
                // what a wallpaper does. Nothing else is asked of it.
                if state == PlayState::Ended && self.wanted {
                    if let Some(session) = &self.session {
                        session.send(Command::Seek { seconds: 0. });
                        session.send(Command::Play);
                    }
                    return;
                }
                self.state = state;
                cx.notify();
            }
            // Where it is: nothing here reads the time.
            Report::Position { .. } => {}
            // A decoder that failed mid-file, or a system that plays no videos at all: the still
            // picture is the background, and the log has the reason (`video_host.rs`).
            Report::Error { .. } | Report::Unavailable { .. } => {
                self.failed = true;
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

impl Drop for VideoBackdrop {
    fn drop(&mut self) {
        // The session's own `Drop` closes the host.
        self.session = None;
        self.texture = None;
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
        let (path, paused) = {
            let settings = &crate::settings::SettingsStore::global(cx).read(cx).settings;
            (
                settings.background_video.clone(),
                settings.background_video_paused
                    || hidden
                    || (settings.background_video_pause_unfocused && !window.is_window_active()),
            )
        };
        let services = self.services.clone();
        self.video_backdrop
            .sync(path.as_deref(), paused, &services, window, cx);
    }
}
