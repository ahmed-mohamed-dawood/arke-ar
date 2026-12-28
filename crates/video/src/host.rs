// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The host's side: plays what Atheer asks, one video at a time, with a [`Player`] (Media
//! Foundation's on Windows, GStreamer's in `atheer-video-host` on Linux, a fake one in tests), and
//! reports what happens. It reads commands from its input until Atheer closes it, or until it has
//! had nothing open for the idle time it is given.

use std::io::{BufRead, Write};
use std::path::Path;
use std::time::{Duration, Instant};

use crate::protocol::{Command, PlayState, Report, decode, encode};

/// How often the host looks for a new frame while playing (and for a while after a command,
/// so a seek while paused shows its frame at once).
const TICK: Duration = Duration::from_millis(4);
/// ... and while paused.
const PAUSED_TICK: Duration = Duration::from_millis(50);
/// How long after a command the host keeps looking for frames at [`TICK`].
const BUSY: Duration = Duration::from_secs(1);
/// While playing, the host reports the position at least this often, frames or not.
pub const HEARTBEAT: Duration = Duration::from_millis(500);

/// What the host asks the player to open.
#[derive(Clone, Copy, Debug)]
pub struct OpenRequest<'a> {
    /// The video file.
    pub path: &'a Path,
    /// The LUID of the adapter Atheer renders with (Windows; 0 elsewhere).
    pub adapter_luid: u64,
    /// Atheer's process.
    pub atheer_pid: u32,
    /// The largest frame worth making, in device pixels.
    pub max_width: u32,
    /// See `max_width`.
    pub max_height: u32,
}

/// A video opened and ready to play.
#[derive(Clone, Debug, PartialEq)]
pub struct Opened {
    /// The frames' width (0 with the height: sound only).
    pub width: u32,
    /// The frames' height.
    pub height: u32,
    /// Length in seconds, when known.
    pub duration: Option<f64>,
    /// Whether it has sound.
    pub has_audio: bool,
    /// The handles of the frames' memory (see [`crate::protocol`]).
    pub handles: Vec<u64>,
    /// The adapter the decoder got (Windows).
    pub adapter_luid: u64,
}

/// Why a video didn't open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenError {
    /// This video can't be played (no codec for it, a damaged file...): why, for the log.
    CantPlay(String),
    /// No video can be played here: what the player plays with is missing.
    Unavailable(String),
}

impl From<String> for OpenError {
    fn from(text: String) -> Self {
        Self::CantPlay(text)
    }
}

/// What the player reports between ticks.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Playback started.
    Playing,
    /// Playback paused.
    Paused,
    /// Playback reached the end.
    Ended,
    /// The picture changed size: a new ring.
    Resized {
        /// The new frames' width.
        width: u32,
        /// The new frames' height.
        height: u32,
        /// The new ring's handles.
        handles: Vec<u64>,
    },
    /// Playback failed.
    Error(String),
}

/// What the host plays with.
pub trait Player: Sized {
    /// Opens a video, paused.
    fn open(request: &OpenRequest<'_>) -> Result<(Self, Opened), OpenError>;
    /// Plays (from the start again after the end).
    fn play(&self);
    /// Pauses.
    fn pause(&self);
    /// Moves to `seconds`.
    fn seek(&self, seconds: f64);
    /// Sets the volume (0 to 1).
    fn set_volume(&self, level: f64);
    /// Mutes or unmutes.
    fn set_muted(&self, muted: bool);
    /// Whether it plays.
    fn playing(&self) -> bool;
    /// Where playback is, in seconds.
    fn position(&self) -> f64;
    /// What happened since the last call.
    fn events(&mut self) -> Vec<Event>;
    /// A new frame, if one is ready: which picture of the ring holds it, and its position.
    fn tick(&mut self) -> Option<(usize, f64)>;
}

/// Plays what Atheer asks on the host's input with `P`, telling it with `send`, until Atheer closes
/// the input or nothing has been open for `idle`. `send` returns false once Atheer can't be told
/// anything any more.
pub fn serve<P: Player>(idle: Duration, mut send: impl FnMut(&Report) -> bool) {
    let (tx, rx) = flume::unbounded::<Command>();
    let reader = std::thread::Builder::new()
        .name("video-host-in".into())
        .spawn(move || {
            for line in std::io::stdin().lock().lines() {
                let Ok(line) = line else { break };
                if let Some(command) = decode(&line)
                    && tx.send(command).is_err()
                {
                    return;
                }
            }
            // Atheer closed the input: it is gone, or done with this host. A player stuck in its
            // decoder wouldn't notice; the process ends all the same.
            #[cfg(unix)]
            {
                std::thread::sleep(Duration::from_secs(2));
                std::process::exit(0);
            }
        });
    if let Err(err) = reader {
        log::error!("video host: can't read commands: {err}");
        return;
    }
    let mut open: Option<(u64, P)> = None;
    let mut busy_until = Instant::now();
    let mut reported = Instant::now();
    // The most frames a second this video is shown at, 0 for its own rate (`FrameRate`), and
    // when the last frame went: a capped video is looked at no more often than that.
    let mut max_fps = 0u32;
    let mut shown = Instant::now();
    loop {
        let wait = match &open {
            Some((_, player)) if player.playing() || Instant::now() < busy_until => {
                // A tick that can't show a frame is a wake-up for nothing.
                frame_gap(max_fps)
                    .map_or(TICK, |gap| gap.saturating_sub(shown.elapsed()).max(TICK))
            }
            Some(_) => PAUSED_TICK,
            None => idle,
        };
        match rx.recv_timeout(wait) {
            Ok(command) => {
                busy_until = Instant::now() + BUSY;
                if !carry_out(command, &mut open, &mut max_fps, &mut send) {
                    break;
                }
            }
            // Idle long enough with nothing open, or Atheer is gone.
            Err(flume::RecvTimeoutError::Timeout) => {
                if open.is_none() {
                    break;
                }
            }
            Err(flume::RecvTimeoutError::Disconnected) => break,
        }
        let Some((session, player)) = open.as_mut() else {
            continue;
        };
        let session = *session;
        let mut ok = true;
        for event in player.events() {
            let report = match event {
                Event::Playing => Report::State {
                    session,
                    state: PlayState::Playing,
                },
                Event::Paused => Report::State {
                    session,
                    state: PlayState::Paused,
                },
                Event::Ended => Report::State {
                    session,
                    state: PlayState::Ended,
                },
                Event::Resized {
                    width,
                    height,
                    handles,
                } => Report::Resized {
                    session,
                    width,
                    height,
                    handles,
                },
                Event::Error(text) => Report::Error { session, text },
            };
            ok &= send(&report);
        }
        let due = frame_gap(max_fps).is_none_or(|gap| shown.elapsed() >= gap);
        if due && let Some((index, position)) = player.tick() {
            ok &= send(&Report::Frame {
                session,
                index,
                position,
            });
            shown = Instant::now();
            reported = Instant::now();
        } else if player.playing() && reported.elapsed() >= HEARTBEAT {
            ok &= send(&Report::Position {
                session,
                position: player.position(),
            });
            reported = Instant::now();
        }
        if !ok {
            // Atheer is gone.
            break;
        }
    }
}

/// The shortest time between two frames of a video shown at no more than `max_fps` frames a
/// second; `None` when it plays at its own rate.
fn frame_gap(max_fps: u32) -> Option<Duration> {
    (max_fps > 0).then(|| Duration::from_secs(1) / max_fps)
}

/// Carries out one command; false when Atheer can't be told anything any more.
fn carry_out<P: Player>(
    command: Command,
    open: &mut Option<(u64, P)>,
    max_fps: &mut u32,
    send: &mut impl FnMut(&Report) -> bool,
) -> bool {
    match command {
        Command::Open {
            session,
            path,
            adapter,
            pid,
            max_width,
            max_height,
        } => {
            // Whatever played stops first: one video per host.
            *open = None;
            let request = OpenRequest {
                path: &path,
                adapter_luid: adapter,
                atheer_pid: pid,
                max_width,
                max_height,
            };
            match P::open(&request) {
                Ok((player, opened)) => {
                    *open = Some((session, player));
                    send(&Report::Opened {
                        session,
                        width: opened.width,
                        height: opened.height,
                        duration: opened.duration,
                        has_audio: opened.has_audio,
                        handles: opened.handles,
                        adapter: opened.adapter_luid,
                    })
                }
                Err(OpenError::CantPlay(text)) => send(&Report::Error { session, text }),
                Err(OpenError::Unavailable(text)) => send(&Report::Unavailable { session, text }),
            }
        }
        // Nothing to tell the player: the host decides how often it looks for a frame.
        Command::FrameRate { max_fps: fps } => {
            *max_fps = fps;
            true
        }
        Command::Close => match open.take() {
            Some((session, player)) => {
                drop(player);
                send(&Report::Closed { session })
            }
            None => true,
        },
        command => {
            if let Some((_, player)) = open.as_ref() {
                match command {
                    Command::Play => player.play(),
                    Command::Pause => player.pause(),
                    Command::Seek { seconds } => player.seek(seconds),
                    Command::Volume { level } => player.set_volume(level),
                    Command::Mute { muted } => player.set_muted(muted),
                    Command::Open { .. } | Command::Close | Command::FrameRate { .. } => {}
                }
            }
            true
        }
    }
}

/// Sends reports on the host's output, as lines. On Linux the output is a socket, and the
/// descriptors a report names go with its line ([`crate::wire`]); on a terminal or a pipe (a
/// host run by hand) only the line does.
pub fn stdout() -> impl FnMut(&Report) -> bool {
    let mut out = std::io::stdout().lock();
    move |report: &Report| {
        let Some(line) = encode(report) else {
            return false;
        };
        #[cfg(target_os = "linux")]
        {
            use std::os::fd::AsFd as _;

            let mut bytes = line.into_bytes();
            bytes.push(b'\n');
            // The descriptors are the player's, open while it reports them.
            let fds: Vec<i32> = report.handles().iter().map(|&h| h as i32).collect();
            match crate::wire::send(out.as_fd(), &bytes, &fds) {
                Ok(()) => true,
                Err(err) if err.raw_os_error() == Some(libc::ENOTSOCK) => {
                    out.write_all(&bytes).and_then(|()| out.flush()).is_ok()
                }
                Err(_) => false,
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            writeln!(out, "{line}").and_then(|()| out.flush()).is_ok()
        }
    }
}
