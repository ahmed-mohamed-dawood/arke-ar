// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The track Windows' media session is playing: what it is, who made it, whether it is playing,
//! where it is, and the buttons that control it.
//!
//! The source is `GlobalSystemMediaTransportControlsSessionManager`, the same one the volume flyout
//! reads: whatever player holds the system's media session (Spotify, a browser tab, Media Player)
//! publishes its track there, and Windows tells this module when the session, its properties, its
//! playback state or its position changed. Nothing is polled, and a machine with no player open
//! has no session, which is `None` rather than an error.
//!
//! The session's events arrive on threads of Windows' own, so each one only sets an event; the
//! watcher thread does the WinRT calls and publishes the snapshot.

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    CurrentSessionChangedEventArgs, GlobalSystemMediaTransportControlsSession,
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus, MediaPropertiesChangedEventArgs,
    PlaybackInfoChangedEventArgs, SessionsChangedEventArgs, TimelinePropertiesChangedEventArgs,
};
use windows::Storage::Streams::{DataReader, IRandomAccessStreamReference};
use windows::core::RuntimeType;
use windows_future::{AsyncOperationCompletedHandler, IAsyncOperation};

use super::{Channel, Event, Feed, Subscription, Woke, wait};
use crate::windows::fileops::Com;

/// A cover larger than this is not an album cover: the widget would never show it, and holding it
/// would be the only cost.
const MAX_COVER: u64 = 8 * 1024 * 1024;

/// How long a WinRT call may take before the widget gives up on it.
const CALL_TIMEOUT: Duration = Duration::from_secs(10);

/// The track now, as the dock's media widget shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Track {
    /// The track's title, as the player names it.
    pub title: String,
    /// Who performs it; empty when the player names no artist.
    pub artist: String,
    /// The album it is from; empty when the player names none.
    pub album: String,
    /// The cover as the bytes of the image file the player supplied (PNG or JPEG), when it has
    /// one.
    pub cover: Option<Vec<u8>>,
    /// Whether the player says it is playing (rather than paused, stopped or changing).
    pub playing: bool,
    /// Where the track is, and how long it is, in milliseconds. A player that reports no timeline
    /// has both at zero.
    pub position_ms: u64,
    /// The track's length, in milliseconds.
    pub length_ms: u64,
}

impl Track {
    /// Whether there is anything to show: a session with no title is a player that has just
    /// started and not named anything yet.
    fn is_empty(&self) -> bool {
        self.title.is_empty() && self.artist.is_empty() && self.album.is_empty()
    }
}

/// The track now. `None` when no player holds the media session.
pub fn track() -> Option<Track> {
    // On a thread of its own: the caller may be a single-threaded apartment, which would wait
    // forever for a completion it has to dispatch itself.
    let (tx, rx) = flume::bounded(1);
    std::thread::Builder::new()
        .name("media read".into())
        .spawn(move || {
            let _ = tx.send(read_now());
        })
        .ok()?;
    rx.recv_timeout(CALL_TIMEOUT).ok()?
}

/// One read of the current session, on a thread that is free to wait for Windows' own threads.
fn read_now() -> Option<Track> {
    let _com = Com::init_waiting().ok()?;
    let manager = manager()?;
    let session = current(&manager)?;
    let track = read(&session, &mut Cover::default())?;
    (!track.is_empty()).then_some(track)
}

/// Starts the player playing. False when no player holds the session or it refused.
pub fn play() -> bool {
    on_session(|session| {
        let operation = session.TryPlayAsync().ok();
        operation.is_some_and(|operation| block_on(operation).unwrap_or(false))
    })
}

/// Pauses the player. False when no player holds the session or it refused.
pub fn pause() -> bool {
    on_session(|session| {
        let operation = session.TryPauseAsync().ok();
        operation.is_some_and(|operation| block_on(operation).unwrap_or(false))
    })
}

/// Skips to the next track. False when no player holds the session or it refused.
pub fn next() -> bool {
    on_session(|session| {
        let operation = session.TrySkipNextAsync().ok();
        operation.is_some_and(|operation| block_on(operation).unwrap_or(false))
    })
}

/// Goes back a track. False when no player holds the session or it refused.
pub fn previous() -> bool {
    on_session(|session| {
        let operation = session.TrySkipPreviousAsync().ok();
        operation.is_some_and(|operation| block_on(operation).unwrap_or(false))
    })
}

/// Starts hearing about the media session, and returns the subscription that is sent each change.
pub fn watch() -> Option<Subscription<Track>> {
    CHANNEL
        .get_or_init(|| Channel::new("media"))
        .subscribe(watching)
}

static CHANNEL: OnceLock<Channel<Track>> = OnceLock::new();

fn watching(feed: &Feed<Track>, stop: Arc<Event>) {
    let Ok(_com) = Com::init_waiting() else {
        log::warn!("the media watch has no COM; the widget won't follow the player");
        return;
    };
    let Some(changed) = Event::new() else {
        return;
    };
    let Some(manager) = manager() else {
        return;
    };
    let listening = listen(&manager, &changed);
    let mut watched = Watched::default();
    feed.publish(refresh(&manager, &mut watched, &changed));
    loop {
        match wait(&stop, Some(&changed), false) {
            Some(Woke::Changed) => {
                changed.reset();
                feed.publish(refresh(&manager, &mut watched, &changed));
            }
            // The last subscription has gone, or the wait itself failed.
            Some(Woke::Stop) | Some(Woke::Message) | None => break,
        }
    }
    listening.stop(&manager);
    watched.stop();
}

/// Registers for the manager's own changes: a new session, and a new current session.
fn listen(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
    changed: &Arc<Event>,
) -> Listening {
    let mut listening = Listening::default();
    let session_changed = Arc::clone(changed);
    let handler = TypedEventHandler::new(
        move |_sender: windows::core::Ref<GlobalSystemMediaTransportControlsSessionManager>,
              _args: windows::core::Ref<SessionsChangedEventArgs>| {
            session_changed.set();
            Ok(())
        },
    );
    match manager.SessionsChanged(&handler) {
        Ok(token) => listening.sessions = Some(token),
        Err(err) => log::debug!("could not hear the media sessions: {err}"),
    }
    let current_changed = Arc::clone(changed);
    let handler = TypedEventHandler::new(
        move |_sender: windows::core::Ref<GlobalSystemMediaTransportControlsSessionManager>,
              _args: windows::core::Ref<CurrentSessionChangedEventArgs>| {
            current_changed.set();
            Ok(())
        },
    );
    match manager.CurrentSessionChanged(&handler) {
        Ok(token) => listening.current = Some(token),
        Err(err) => log::debug!("could not hear the current media session: {err}"),
    }
    listening
}

/// The manager's two registrations, removed when it goes.
#[derive(Default)]
struct Listening {
    sessions: Option<i64>,
    current: Option<i64>,
}

impl Listening {
    fn stop(&self, manager: &GlobalSystemMediaTransportControlsSessionManager) {
        if let Some(token) = self.sessions {
            if let Err(err) = manager.RemoveSessionsChanged(token) {
                log::debug!("could not stop hearing the media sessions: {err}");
            }
        }
        if let Some(token) = self.current {
            if let Err(err) = manager.RemoveCurrentSessionChanged(token) {
                log::debug!("could not stop hearing the current media session: {err}");
            }
        }
    }
}

/// The session being shown, with its own registrations and the cover already fetched for it.
#[derive(Default)]
struct Watched {
    session: Option<Current>,
}

impl Watched {
    fn stop(&mut self) {
        if let Some(current) = self.session.take() {
            current.stop();
        }
    }
}

/// One session, its three tokens, and the cover that belongs to the track it last described.
struct Current {
    session: GlobalSystemMediaTransportControlsSession,
    properties: Option<i64>,
    playback: Option<i64>,
    timeline: Option<i64>,
    cover: Cover,
}

/// The cover art and the track it was fetched for: a timeline change doesn't fetch it again, and a
/// new track does.
#[derive(Default)]
struct Cover {
    described: Option<(String, String, String)>,
    bytes: Option<Vec<u8>>,
}

impl Current {
    fn stop(&self) {
        if let Some(token) = self.properties {
            if let Err(err) = self.session.RemoveMediaPropertiesChanged(token) {
                log::debug!("could not stop hearing the track: {err}");
            }
        }
        if let Some(token) = self.playback {
            if let Err(err) = self.session.RemovePlaybackInfoChanged(token) {
                log::debug!("could not stop hearing the playback: {err}");
            }
        }
        if let Some(token) = self.timeline {
            if let Err(err) = self.session.RemoveTimelinePropertiesChanged(token) {
                log::debug!("could not stop hearing the position: {err}");
            }
        }
    }
}

/// Reads the session and publishes what it says, moving to a new session when there is one.
fn refresh(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
    watched: &mut Watched,
    changed: &Arc<Event>,
) -> Option<Track> {
    let session = current(manager);
    // A different session: let go of the old one's handlers and take the new one's.
    let same = match (&watched.session, &session) {
        (Some(current), Some(session)) => current.session == *session,
        (None, None) => true,
        _ => false,
    };
    if !same {
        watched.stop();
        watched.session = session.map(|session| Current::new(session, changed));
    }
    let current = watched.session.as_mut()?;
    let track = read(&current.session, &mut current.cover)?;
    (!track.is_empty()).then_some(track)
}

impl Current {
    /// A session with its three registrations made: the track, the playback state and the
    /// position each wake the watcher, and each is removed when the session goes.
    fn new(session: GlobalSystemMediaTransportControlsSession, changed: &Arc<Event>) -> Self {
        let mut current = Self {
            session,
            properties: None,
            playback: None,
            timeline: None,
            cover: Cover::default(),
        };
        let properties = Arc::clone(changed);
        let handler = TypedEventHandler::new(
            move |_sender: windows::core::Ref<GlobalSystemMediaTransportControlsSession>,
                  _args: windows::core::Ref<MediaPropertiesChangedEventArgs>| {
                properties.set();
                Ok(())
            },
        );
        match current.session.MediaPropertiesChanged(&handler) {
            Ok(token) => current.properties = Some(token),
            Err(err) => log::debug!("could not hear the track change: {err}"),
        }
        let playback = Arc::clone(changed);
        let handler = TypedEventHandler::new(
            move |_sender: windows::core::Ref<GlobalSystemMediaTransportControlsSession>,
                  _args: windows::core::Ref<PlaybackInfoChangedEventArgs>| {
                playback.set();
                Ok(())
            },
        );
        match current.session.PlaybackInfoChanged(&handler) {
            Ok(token) => current.playback = Some(token),
            Err(err) => log::debug!("could not hear the playback change: {err}"),
        }
        let timeline = Arc::clone(changed);
        let handler = TypedEventHandler::new(
            move |_sender: windows::core::Ref<GlobalSystemMediaTransportControlsSession>,
                  _args: windows::core::Ref<TimelinePropertiesChangedEventArgs>| {
                timeline.set();
                Ok(())
            },
        );
        match current.session.TimelinePropertiesChanged(&handler) {
            Ok(token) => current.timeline = Some(token),
            Err(err) => log::debug!("could not hear the position change: {err}"),
        }
        current
    }
}

/// Reads one session's track. `current` keeps the cover across calls, so a timeline change costs
/// no image fetch.
fn read(session: &GlobalSystemMediaTransportControlsSession, cover: &mut Cover) -> Option<Track> {
    let properties = block_on(session.TryGetMediaPropertiesAsync().ok()?)?;
    let title = properties
        .Title()
        .map(|title| title.to_string())
        .unwrap_or_default();
    let artist = properties
        .Artist()
        .map(|artist| artist.to_string())
        .unwrap_or_default();
    let album = properties
        .AlbumTitle()
        .map(|album| album.to_string())
        .unwrap_or_default();
    let described = (title.clone(), artist.clone(), album.clone());
    if cover.described.as_ref() != Some(&described) {
        cover.bytes = properties
            .Thumbnail()
            .ok()
            .and_then(|thumbnail| cover_bytes(&thumbnail));
        cover.described = Some(described);
    }
    let playing = session
        .GetPlaybackInfo()
        .and_then(|info| info.PlaybackStatus())
        .is_ok_and(|status| {
            status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing
        });
    let (position_ms, length_ms) = session
        .GetTimelineProperties()
        .map(|timeline| {
            let start = timeline
                .StartTime()
                .map_or(0, |time| ticks_to_ms(time.Duration));
            let position = timeline
                .Position()
                .map_or(0, |time| ticks_to_ms(time.Duration));
            let end = timeline
                .EndTime()
                .map_or(0, |time| ticks_to_ms(time.Duration));
            (position.saturating_sub(start), end.saturating_sub(start))
        })
        .unwrap_or((0, 0));
    Some(Track {
        title,
        artist,
        album,
        cover: cover.bytes.clone(),
        playing,
        position_ms,
        length_ms,
    })
}

/// The cover as the bytes of the image file the player supplied.
fn cover_bytes(reference: &IRandomAccessStreamReference) -> Option<Vec<u8>> {
    let stream = block_on(reference.OpenReadAsync().ok()?)?;
    let size = stream.Size().ok()?;
    if size == 0 || size > MAX_COVER {
        return None;
    }
    let input = stream.GetInputStreamAt(0).ok()?;
    let reader = DataReader::CreateDataReader(&input).ok()?;
    let loaded = block_on(reader.LoadAsync(u32::try_from(size).ok()?).ok()?)?;
    let mut bytes = vec![0u8; usize::try_from(loaded).ok()?];
    reader.ReadBytes(&mut bytes).ok()?;
    Some(bytes)
}

/// 100-nanosecond ticks, as milliseconds.
fn ticks_to_ms(ticks: i64) -> u64 {
    u64::try_from(ticks.max(0) / 10_000).unwrap_or(0)
}

/// The session manager, asked for once per call: it is a singleton inside Windows.
fn manager() -> Option<GlobalSystemMediaTransportControlsSessionManager> {
    block_on(GlobalSystemMediaTransportControlsSessionManager::RequestAsync().ok()?)
}

/// The session the widget shows: the one Windows calls current, which is the player the volume
/// flyout's media keys go to.
fn current(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
) -> Option<GlobalSystemMediaTransportControlsSession> {
    manager.GetCurrentSession().ok()
}

/// Runs `action` on the current session, on a thread of its own: the caller may be a
/// single-threaded apartment, which would wait forever for a completion it must dispatch itself.
fn on_session(
    action: impl FnOnce(&GlobalSystemMediaTransportControlsSession) -> bool + Send + 'static,
) -> bool {
    let (tx, rx) = flume::bounded(1);
    let started = std::thread::Builder::new()
        .name("media key".into())
        .spawn(move || {
            let sent = match Com::init_waiting() {
                Ok(_com) => manager()
                    .and_then(|manager| current(&manager))
                    .is_some_and(|session| action(&session)),
                Err(err) => {
                    log::debug!("no COM for a media key: {err}");
                    false
                }
            };
            let _ = tx.send(sent);
        });
    if started.is_err() {
        return false;
    }
    rx.recv_timeout(CALL_TIMEOUT).unwrap_or(false)
}

/// Waits for a WinRT operation and returns what it produced. The thread must be multithreaded: the
/// completion is delivered on a thread of Windows' own, never on this one.
fn block_on<T: RuntimeType + 'static>(operation: IAsyncOperation<T>) -> Option<T> {
    let (tx, rx) = flume::bounded(1);
    let handler = AsyncOperationCompletedHandler::new(move |_operation, _status| {
        let _ = tx.send(());
        Ok(())
    });
    if let Err(err) = operation.SetCompleted(&handler) {
        log::debug!("could not wait for a media call: {err}");
        return None;
    }
    // The handler may run before SetCompleted returns, so the wait comes after it either way.
    rx.recv_timeout(CALL_TIMEOUT).ok()?;
    operation.GetResults().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ticks are 100 nanoseconds, and a timeline that runs backwards reads as zero rather than
    /// wrapping to a number no widget can show.
    #[test]
    fn ticks_are_milliseconds() {
        assert_eq!(ticks_to_ms(0), 0);
        assert_eq!(ticks_to_ms(10_000), 1);
        assert_eq!(ticks_to_ms(2_000_000), 200);
        assert_eq!(ticks_to_ms(-5), 0);
    }

    /// A session with no title is nothing to show, but a title on its own is.
    #[test]
    fn an_unnamed_session_is_empty() {
        let empty = Track {
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            cover: None,
            playing: false,
            position_ms: 0,
            length_ms: 0,
        };
        assert!(empty.is_empty());
        let named = Track {
            title: "Song".into(),
            ..empty
        };
        assert!(!named.is_empty());
    }

    /// This machine answers, whatever is playing, and nothing panics when nothing is.
    #[test]
    fn this_machine_reports_its_player() {
        let Some(track) = track() else {
            return; // No player holding the session here.
        };
        assert!(!track.is_empty(), "a session with a track has a name");
        if track.length_ms > 0 {
            assert!(track.position_ms <= track.length_ms + 1_000, "{track:?}");
        }
    }
}
