// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! What FFmpeg is asked to do: the arguments of one conversion, and the two lines of its output
//! that say how far it has got.
//!
//! Every conversion re-encodes: the sound and the picture are made for the format they go into,
//! rather than copied into a container that may not hold them (an MP4's H.264 does not belong in
//! WebM, and a copy that only works sometimes is worse than a conversion that always does). The
//! settings are the ones that keep a phone video watchable and a laptop able to encode it: H.264 at
//! `veryfast`, VP9 in WebM (the one that takes its time), and a GIF at 12 frames a second, 480
//! pixels wide.
//!
//! Progress comes from `-progress pipe:1`: a line of `key=value` every second, of which
//! `out_time_us` is how much of the file is done. The length to divide it by is read from the
//! input first (`-i` alone, whose output says `Duration:`), because the progress itself never
//! says how long the file is.

use std::ffi::OsString;
use std::path::Path;

use crate::format::{Format, Kind};

/// Whether FFmpeg does `from` into `to`.
pub fn handles(from: &Format, to: &Format) -> bool {
    if from.id == to.id {
        return false;
    }
    match (from.kind, to.kind) {
        (Kind::Video, Kind::Video | Kind::Audio) => true,
        (Kind::Audio, Kind::Audio) => true,
        // A video's frames as an animation, and an animation back into a video.
        (Kind::Video, Kind::Image) => to.id == "gif",
        (Kind::Image, Kind::Video) => from.id == "gif",
        (Kind::Image, Kind::Image) => to.id == "avif",
        _ => false,
    }
}

/// The arguments that convert `input` into `output`, without the program itself.
pub fn args(input: &Path, output: &Path, from: &Format, to: &Format) -> Vec<OsString> {
    let mut args: Vec<OsString> = [
        // No banner in the output, and nothing read from a keyboard Arke doesn't have.
        "-hide_banner",
        "-nostdin",
        // The name was free when it was picked; nothing of the user's is overwritten anyway.
        "-y",
        // Progress as `key=value` lines on the standard output, which the caller reads.
        "-progress",
        "pipe:1",
        "-nostats",
        "-i",
    ]
    .iter()
    .map(OsString::from)
    .collect();
    args.push(input.into());
    match to.kind {
        Kind::Video => video(&mut args, to),
        Kind::Audio => audio(&mut args, to),
        Kind::Image if to.id == "gif" => {
            args.extend(
                [
                    "-vf",
                    // 12 frames a second and no wider than 480: a GIF that opens on a phone
                    // rather than one that fills its storage.
                    "fps=12,scale=480:-1:flags=lanczos",
                    "-loop",
                    "0",
                    "-an",
                ]
                .iter()
                .map(OsString::from),
            );
        }
        Kind::Image => {
            // AVIF: one still picture, encoded by libaom on the processor.
            args.extend(
                [
                    "-c:v",
                    "libaom-av1",
                    "-still-picture",
                    "1",
                    "-crf",
                    "30",
                    "-cpu-used",
                    "8",
                    "-b:v",
                    "0",
                    "-frames:v",
                    "1",
                ]
                .iter()
                .map(OsString::from),
            );
        }
        _ => {}
    }
    let _ = from;
    args.push(output.into());
    args
}

/// The picture and sound settings of a video target.
fn video(args: &mut Vec<OsString>, to: &Format) {
    let settings: &[&str] = match to.id {
        // H.264 with AAC: what every phone, television and player reads. `faststart` puts the
        // index at the front, so the file plays while it is still being read.
        "mp4" => &[
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "20",
            "-c:a",
            "aac",
            "-b:a",
            "160k",
            "-movflags",
            "+faststart",
        ],
        "mov" => &[
            "-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-c:a", "aac", "-b:a", "160k",
        ],
        "mkv" => &[
            "-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-c:a", "aac", "-b:a", "160k",
        ],
        // The web's own pair, and the slowest of the list on a processor without a video encoder.
        "webm" => &[
            "-c:v",
            "libvpx-vp9",
            "-crf",
            "32",
            "-b:v",
            "0",
            "-row-mt",
            "1",
            "-c:a",
            "libopus",
            "-b:a",
            "96k",
        ],
        // AVI is the old format it is: MPEG-4 video and MP3 sound.
        "avi" => &[
            "-c:v",
            "mpeg4",
            "-q:v",
            "4",
            "-c:a",
            "libmp3lame",
            "-b:a",
            "192k",
        ],
        _ => &["-c", "copy"],
    };
    args.extend(settings.iter().map(OsString::from));
}

/// The sound of a file, in the target's format, the picture left out.
fn audio(args: &mut Vec<OsString>, to: &Format) {
    let settings: &[&str] = match to.id {
        "mp3" => &["-vn", "-c:a", "libmp3lame", "-b:a", "192k"],
        "wav" => &["-vn", "-c:a", "pcm_s16le"],
        "flac" => &["-vn", "-c:a", "flac"],
        "m4a" => &["-vn", "-c:a", "aac", "-b:a", "192k"],
        "ogg" => &["-vn", "-c:a", "libvorbis", "-q:a", "5"],
        "opus" => &["-vn", "-c:a", "libopus", "-b:a", "96k"],
        "wma" => &["-vn", "-c:a", "wmav2", "-b:a", "192k"],
        _ => &["-vn"],
    };
    args.extend(settings.iter().map(OsString::from));
}

/// How long the file `ffmpeg -i` described is, in seconds, from the `Duration:` line of its
/// output. `None` for a file that doesn't say (a live stream, a broken file).
pub fn duration(output: &str) -> Option<f64> {
    let at = output.find("Duration:")?;
    let rest = output[at + "Duration:".len()..].trim_start();
    let stamp = rest.split(',').next()?.trim();
    clock(stamp)
}

/// A `HH:MM:SS.ss` stamp as seconds.
pub fn clock(stamp: &str) -> Option<f64> {
    let mut parts = stamp.split(':');
    let hours: f64 = parts.next()?.trim().parse().ok()?;
    let minutes: f64 = parts.next()?.trim().parse().ok()?;
    let seconds: f64 = parts.next()?.trim().parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some(hours.mul_add(3600.0, minutes.mul_add(60.0, seconds)))
}

/// The seconds of the conversion done, from one line of `-progress` output. Both the `_us` and the
/// `_ms` line are in microseconds (FFmpeg's `out_time_ms` is misnamed), and `out_time` is the same
/// as a stamp.
pub fn out_time(line: &str) -> Option<f64> {
    let (key, value) = line.trim().split_once('=')?;
    match key {
        "out_time_us" | "out_time_ms" => {
            let micros: f64 = value.trim().parse().ok()?;
            Some(micros / 1_000_000.0)
        }
        "out_time" => clock(value.trim()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::format_of;

    #[test]
    fn an_mp4_becomes_a_webm_with_the_web_pair() {
        let args = args(
            Path::new("in.mp4"),
            Path::new("out.webm"),
            format_of("mp4").unwrap(),
            format_of("webm").unwrap(),
        );
        let text: Vec<String> = args
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert!(text.contains(&"libvpx-vp9".to_owned()), "{text:?}");
        assert!(text.contains(&"libopus".to_owned()), "{text:?}");
        assert_eq!(text.last().map(String::as_str), Some("out.webm"));
        assert!(text.iter().any(|arg| arg == "in.mp4"));
    }

    #[test]
    fn a_videos_sound_comes_out_without_the_picture() {
        let args = args(
            Path::new("in.mkv"),
            Path::new("out.mp3"),
            format_of("mkv").unwrap(),
            format_of("mp3").unwrap(),
        );
        let text: Vec<String> = args
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert!(text.contains(&"-vn".to_owned()), "{text:?}");
        assert!(text.contains(&"libmp3lame".to_owned()), "{text:?}");
    }

    #[test]
    fn a_video_becomes_an_animation_and_an_animation_a_video() {
        assert!(handles(
            format_of("mp4").unwrap(),
            format_of("gif").unwrap()
        ));
        assert!(handles(
            format_of("gif").unwrap(),
            format_of("mp4").unwrap()
        ));
        assert!(!handles(
            format_of("png").unwrap(),
            format_of("mp4").unwrap()
        ));
    }

    #[test]
    fn the_length_of_a_file_is_read_from_what_ffmpeg_says_of_it() {
        let output = "Input #0, mov,mp4,m4a,3gp,3g2,mj2, from 'a.mp4':\n  \
             Duration: 00:01:23.45, start: 0.000000, bitrate: 1200 kb/s\n";
        assert_eq!(duration(output), Some(83.45));
        assert_eq!(duration("  Duration: N/A, bitrate: N/A"), None);
        assert_eq!(duration("nothing here"), None);
    }

    #[test]
    fn progress_lines_are_seconds() {
        assert_eq!(out_time("out_time_us=1500000"), Some(1.5));
        assert_eq!(out_time("out_time_ms=1500000"), Some(1.5));
        assert_eq!(out_time("out_time=00:00:02.500000"), Some(2.5));
        assert_eq!(out_time("frame=42"), None);
        assert_eq!(out_time("out_time_us=N/A"), None);
    }
}
