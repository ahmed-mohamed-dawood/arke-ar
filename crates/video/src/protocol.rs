//! The messages between Mova and a video host: one JSON object per line, over the host's input
//! ([`Command`]) and output ([`Report`]).
//!
//! Mova → host: `open` (path, Mova's adapter LUID and process id, the largest frame worth making),
//! then `play`, `pause`, `seek` (seconds), `volume` (0 to 1), `mute`, and `close`. Commands after
//! an `open` are for that video; an `open` replaces whatever was playing.
//!
//! Host → Mova, each naming the session its `open` gave: `opened` (frame size, length, whether it
//! has sound, the handles of the frames' memory and the adapter the decoder got), `frame` (which
//! picture of the ring holds the newest frame, and the position in seconds), `position` (while
//! playing, so a picture that doesn't change still shows progress), `resized` (the picture changed
//! size mid-stream: a new ring, new handles), `state` (playing, paused, ended), `error` (a line for
//! the log; Quick Look shows its own words), `unavailable` (videos can't be played on this system
//! at all), and `closed`.
//!
//! The handles in `opened` and `resized` are Mova's to close, also for a report that arrives
//! after Mova moved on. What they are is the system's:
//! - Windows: a ring of Direct3D 11 textures, as NT handles the host already duplicated into
//!   Mova's process.
//! - Linux: one sealed memfd holding the whole ring ([`crate::ring`]). The host writes its own
//!   descriptor numbers; the descriptors themselves travel with the line ([`crate::wire`]), and
//!   Mova's reader puts the numbers they got in its process in their place before anyone sees
//!   the report.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// What Mova asks of the host.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Command {
    /// Plays `path` (paused until `play`), replacing what was open. `adapter` is the LUID of the
    /// adapter Mova renders with (Windows; 0 elsewhere), `pid` Mova's process; frames are made no
    /// larger than `max_width` × `max_height`.
    Open {
        /// Names the video in the host's reports.
        session: u64,
        /// The file.
        path: PathBuf,
        /// See above.
        adapter: u64,
        /// See above.
        pid: u32,
        /// See above.
        max_width: u32,
        /// See above.
        max_height: u32,
    },
    /// Plays (from the start again after the end).
    Play,
    /// Pauses.
    Pause,
    /// Goes to this many seconds from the start.
    Seek {
        /// See above.
        seconds: f64,
    },
    /// 0 (silent) to 1 (full).
    Volume {
        /// See above.
        level: f64,
    },
    /// Mutes or unmutes.
    Mute {
        /// See above.
        muted: bool,
    },
    /// Stops and closes the video.
    Close,
    /// The shape of a file's sound (#27): `buckets` slices of its loudness, worked out from the
    /// samples the host's decoder gives. Answers with [`Report::Waveform`] or
    /// [`Report::WaveformFailed`], naming `id` rather than a session: it isn't about a video that
    /// is open, and it doesn't open one.
    Waveform {
        /// Names the answer.
        id: u64,
        /// The audio file.
        path: PathBuf,
        /// Slices wanted.
        buckets: usize,
    },
}

/// Whether a video plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayState {
    /// It plays.
    Playing,
    /// It is paused.
    Paused,
    /// It reached its end.
    Ended,
}

/// What the host tells Mova, about the session its `open` named.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "report", rename_all = "snake_case")]
pub enum Report {
    /// Ready: the frames' size (0 × 0: sound only), the length in seconds (`None`: unknown),
    /// whether there's sound, the handles of the frames' memory (see the module), and the LUID of
    /// the adapter the decoder's device is on (Windows).
    Opened {
        /// The session.
        session: u64,
        /// See above.
        width: u32,
        /// See above.
        height: u32,
        /// See above.
        duration: Option<f64>,
        /// See above.
        has_audio: bool,
        /// See above.
        handles: Vec<u64>,
        /// See above.
        #[serde(default)]
        adapter: u64,
    },
    /// The ring's picture `index` holds the newest frame, at `position` seconds.
    Frame {
        /// The session.
        session: u64,
        /// See above.
        index: usize,
        /// See above.
        position: f64,
    },
    /// Where playback is, sent while playing even when the picture doesn't change.
    Position {
        /// The session.
        session: u64,
        /// In seconds.
        position: f64,
    },
    /// The picture changed size: frames now come in a new ring of this size, with these handles.
    Resized {
        /// The session.
        session: u64,
        /// See above.
        width: u32,
        /// See above.
        height: u32,
        /// See above.
        handles: Vec<u64>,
    },
    /// It plays, paused or reached its end.
    State {
        /// The session.
        session: u64,
        /// See above.
        state: PlayState,
    },
    /// The video can't be played (here, or any further): why, for the log.
    Error {
        /// The session.
        session: u64,
        /// See above.
        text: String,
    },
    /// No video can be played on this system: what the host plays with is missing (GStreamer or
    /// its base plugins). Why, for the log; Quick Look then shows videos as it does without a
    /// player, and stops asking.
    Unavailable {
        /// The session.
        session: u64,
        /// See above.
        text: String,
    },
    /// Closed, as asked.
    Closed {
        /// The session.
        session: u64,
    },
    /// The shape of a file's sound (#27): the loudest sample in each of `peaks`' slices, from 0 to
    /// 1, with what the file says of itself.
    Waveform {
        /// The [`Command::Waveform`] it answers.
        id: u64,
        /// One value per slice, from 0 (silence) to 1.
        peaks: Vec<f32>,
        /// Samples per second, when the decoder says.
        rate: Option<u32>,
        /// Channels, when the decoder says.
        channels: Option<u16>,
        /// Length in seconds, when it can be told.
        seconds: Option<f64>,
    },
    /// The sound's shape couldn't be worked out: why, for the log.
    WaveformFailed {
        /// The [`Command::Waveform`] it answers.
        id: u64,
        /// See above.
        text: String,
    },
}

impl Report {
    /// The session the report is about.
    pub const fn session(&self) -> u64 {
        match self {
            Self::Opened { session, .. }
            | Self::Frame { session, .. }
            | Self::Position { session, .. }
            | Self::Resized { session, .. }
            | Self::State { session, .. }
            | Self::Error { session, .. }
            | Self::Unavailable { session, .. }
            | Self::Closed { session } => *session,
            // Not about a video that is open.
            Self::Waveform { .. } | Self::WaveformFailed { .. } => 0,
        }
    }

    /// The waveform request a report answers, if it answers one.
    pub const fn waveform_id(&self) -> Option<u64> {
        match self {
            Self::Waveform { id, .. } | Self::WaveformFailed { id, .. } => Some(*id),
            _ => None,
        }
    }

    /// The handles the report hands over (Mova's to close).
    pub fn handles(&self) -> &[u64] {
        match self {
            Self::Opened { handles, .. } | Self::Resized { handles, .. } => handles,
            _ => &[],
        }
    }

    /// The same, to put the numbers they got in Mova's process in their place (Linux).
    pub fn handles_mut(&mut self) -> Option<&mut Vec<u64>> {
        match self {
            Self::Opened { handles, .. } | Self::Resized { handles, .. } => Some(handles),
            _ => None,
        }
    }
}

/// One message as its line (without the line break).
pub fn encode<T: Serialize>(message: &T) -> Option<String> {
    serde_json::to_string(message).ok()
}

/// A line read from the other side; `None` for anything else (in tests, the harness's output).
pub fn decode<T: for<'de> Deserialize<'de>>(line: &str) -> Option<T> {
    serde_json::from_str(line.trim()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every message survives its line: tagged by kind, fields by name.
    #[test]
    fn messages_round_trip() {
        let commands = [
            Command::Open {
                session: 7,
                path: PathBuf::from(r"C:\clips\trip.mp4"),
                adapter: 0x1_0000_00ab,
                pid: 4242,
                max_width: 2560,
                max_height: 1440,
            },
            Command::Play,
            Command::Pause,
            Command::Seek { seconds: 12.5 },
            Command::Volume { level: 0.25 },
            Command::Mute { muted: true },
            Command::Close,
            Command::Waveform {
                id: 3,
                path: PathBuf::from(r"C:\music\track.mp3"),
                buckets: 220,
            },
        ];
        for command in commands {
            let line = encode(&command).unwrap();
            assert!(!line.contains('\n'));
            assert_eq!(decode::<Command>(&line), Some(command));
        }
        let reports = [
            Report::Opened {
                session: 7,
                width: 1920,
                height: 1080,
                duration: Some(61.5),
                has_audio: true,
                handles: vec![0x4a8, 0x4ac, 0x4b0],
                adapter: 0x1_0000_00ab,
            },
            Report::Opened {
                session: 8,
                width: 640,
                height: 360,
                duration: None,
                has_audio: false,
                handles: vec![],
                adapter: 0,
            },
            Report::Frame {
                session: 7,
                index: 2,
                position: 3.25,
            },
            Report::Position {
                session: 7,
                position: 4.5,
            },
            Report::Resized {
                session: 7,
                width: 1280,
                height: 720,
                handles: vec![0x500, 0x504, 0x508],
            },
            Report::State {
                session: 7,
                state: PlayState::Ended,
            },
            Report::Error {
                session: 7,
                text: "can't play the file: no codec".into(),
            },
            Report::Unavailable {
                session: 7,
                text: "GStreamer has no playbin".into(),
            },
            Report::Closed { session: 7 },
            Report::Waveform {
                id: 3,
                peaks: vec![0.0, 0.5, 1.0],
                rate: Some(44100),
                channels: Some(2),
                seconds: Some(184.5),
            },
            Report::WaveformFailed {
                id: 4,
                text: "no codec".to_owned(),
            },
        ];
        for report in reports {
            let line = encode(&report).unwrap();
            assert_eq!(decode::<Report>(&line), Some(report));
        }
    }

    /// The wire format is what the module documents; an `opened` without the adapter (an older
    /// host) still reads.
    #[test]
    fn lines_are_tagged_by_kind() {
        assert_eq!(encode(&Command::Play).unwrap(), r#"{"cmd":"play"}"#);
        assert_eq!(
            encode(&Command::Seek { seconds: 5.0 }).unwrap(),
            r#"{"cmd":"seek","seconds":5.0}"#
        );
        assert_eq!(
            encode(&Report::State {
                session: 3,
                state: PlayState::Playing
            })
            .unwrap(),
            r#"{"report":"state","session":3,"state":"playing"}"#
        );
        assert_eq!(
            encode(&Report::Unavailable {
                session: 3,
                text: "no GStreamer".into()
            })
            .unwrap(),
            r#"{"report":"unavailable","session":3,"text":"no GStreamer"}"#
        );
        assert_eq!(
            decode::<Report>(r#"{"report":"frame","session":3,"index":1,"position":0.5}"#),
            Some(Report::Frame {
                session: 3,
                index: 1,
                position: 0.5
            })
        );
        assert!(matches!(
            decode::<Report>(
                r#"{"report":"opened","session":3,"width":2,"height":2,"duration":null,"has_audio":false,"handles":[]}"#
            ),
            Some(Report::Opened { adapter: 0, .. })
        ));
    }

    /// Lines that aren't messages (the test harness's own output, a truncated line) are skipped.
    #[test]
    fn other_lines_are_skipped() {
        assert_eq!(decode::<Report>("running 1 test"), None);
        assert_eq!(decode::<Report>(r#"{"report":"frame","session":3"#), None);
        assert_eq!(decode::<Command>(r#"{"cmd":"rewind"}"#), None);
        assert_eq!(decode::<Report>(""), None);
    }

    /// Each report names its session, and says which handles it hands over.
    #[test]
    fn reports_name_their_session() {
        assert_eq!(Report::Closed { session: 9 }.session(), 9);
        // A waveform answer names its request, not a session.
        let failed = Report::WaveformFailed {
            id: 4,
            text: String::new(),
        };
        assert_eq!(failed.session(), 0);
        assert_eq!(failed.waveform_id(), Some(4));
        let mut resized = Report::Resized {
            session: 4,
            width: 2,
            height: 2,
            handles: vec![5, 6],
        };
        assert_eq!(resized.session(), 4);
        assert_eq!(resized.handles(), [5, 6]);
        *resized.handles_mut().unwrap() = vec![40];
        assert_eq!(resized.handles(), [40]);
        let mut position = Report::Position {
            session: 4,
            position: 1.,
        };
        assert!(position.handles().is_empty());
        assert!(position.handles_mut().is_none());
    }
}
