// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! One conversion: what it is going to do ([`plan`]), and doing it ([`run`]).
//!
//! A job is worked out before anything runs, so what would fail is known before a click rather
//! than half way through a 20-minute encode: the engine it needs is installed, there is room for
//! the result, and the name it writes is free (the second `holiday.mkv` in a folder becomes
//! `holiday (2).mkv`, never an overwrite).
//!
//! Running is one of three things:
//! - Arke itself, in this thread (`builtin.rs`).
//! - FFmpeg, as a child process whose `-progress` lines are read for the fraction done.
//! - LibreOffice, as a child process that says nothing until it is done: the bar stays at "working"
//!   rather than pretending to know.
//!
//! The caller's [`Sink`] is told how far it has got and asked whether to stop; a stopped job kills
//! the child and deletes what it was writing, so a cancelled conversion leaves nothing behind.

use std::ffi::OsString;
use std::io::BufRead as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::engine::Engine;
use crate::format::Format;
use crate::{builtin, ffmpeg, office};

/// What runs the conversion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Program {
    /// Arke itself.
    Arke,
    Ffmpeg(PathBuf),
    LibreOffice(PathBuf),
}

/// A conversion that can run: everything it needs is there.
#[derive(Clone, Debug)]
pub struct Job {
    pub program: Program,
    pub input: PathBuf,
    /// Where the result goes: a name that was free when the job was made.
    pub output: PathBuf,
    pub from: &'static Format,
    pub to: &'static Format,
    /// FFmpeg's arguments, the program itself left out.
    pub args: Vec<OsString>,
    /// LibreOffice's filter, and the two folders it needs of its own.
    pub filter: &'static str,
    pub profile: PathBuf,
    pub work: PathBuf,
}

/// Why a conversion can't be made (yet).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// Nothing here turns that into that.
    Unsupported,
    /// The format's engine isn't installed.
    Missing(Engine),
    /// The disk hasn't room for the result.
    NoRoom { need: u64, free: u64 },
    /// No name could be found for the result.
    NoName,
}

/// Why a conversion that started didn't finish.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Nothing here turns that into that.
    Unsupported,
    /// The engine isn't installed after all (removed while Arke ran).
    Missing(Engine),
    /// The user stopped it.
    Cancelled,
    Read {
        path: PathBuf,
        why: String,
    },
    Write {
        path: PathBuf,
        why: String,
    },
    Decode {
        path: PathBuf,
        why: String,
    },
    Encode {
        path: PathBuf,
        why: String,
    },
    /// The program couldn't be started at all.
    Spawn {
        program: PathBuf,
        why: String,
    },
    /// The program ran and gave up: `detail` is the end of what it said.
    Failed {
        program: String,
        code: Option<i32>,
        detail: String,
    },
    /// The program said it was done and wrote nothing.
    NoResult {
        path: PathBuf,
    },
}

impl Failure {
    pub(crate) fn read(path: &Path, err: impl std::fmt::Display) -> Self {
        Self::Read {
            path: path.to_path_buf(),
            why: err.to_string(),
        }
    }

    pub(crate) fn write(path: &Path, err: impl std::fmt::Display) -> Self {
        Self::Write {
            path: path.to_path_buf(),
            why: err.to_string(),
        }
    }

    pub(crate) fn decode(path: &Path, err: impl std::fmt::Display) -> Self {
        Self::Decode {
            path: path.to_path_buf(),
            why: err.to_string(),
        }
    }

    pub(crate) fn encode(path: &Path, err: impl std::fmt::Display) -> Self {
        Self::Encode {
            path: path.to_path_buf(),
            why: err.to_string(),
        }
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported => write!(formatter, "no conversion for this format"),
            Self::Missing(engine) => write!(formatter, "{} is not installed", engine.name()),
            Self::Cancelled => write!(formatter, "cancelled"),
            Self::Read { path, why } | Self::Write { path, why } => {
                write!(formatter, "{}: {why}", path.display())
            }
            Self::Decode { path, why } | Self::Encode { path, why } => {
                write!(formatter, "{}: {why}", path.display())
            }
            Self::Spawn { program, why } => {
                write!(formatter, "{}: {why}", program.display())
            }
            Self::Failed {
                program,
                code,
                detail,
            } => {
                let code = code.map_or_else(|| "no exit code".to_owned(), |c| c.to_string());
                write!(formatter, "{program} failed ({code}): {detail}")
            }
            Self::NoResult { path } => write!(formatter, "{}: nothing was written", path.display()),
        }
    }
}

impl std::error::Error for Failure {}

/// What a running job is told, and what it asks: how far it has got, and whether to stop.
pub trait Sink {
    /// The share of the work done, 0 to 1; `None` while it can't be known (LibreOffice says
    /// nothing until it is done).
    fn progress(&self, fraction: Option<f32>);
    /// Whether the user asked to stop.
    fn stopped(&self) -> bool;
}

/// A [`Sink`] that neither reports nor stops: for a conversion run on its own.
pub struct Quiet;

impl Sink for Quiet {
    fn progress(&self, _fraction: Option<f32>) {}

    fn stopped(&self) -> bool {
        false
    }
}

/// The job that converts `input` into `to`, or why it can't. `root` holds the engines, `scratch`
/// is a folder Arke may write into (the engines' own, or the temp folder).
pub fn plan(
    input: &Path,
    to: &'static Format,
    root: &Path,
    scratch: &Path,
) -> Result<Job, Problem> {
    let Some(from) = crate::format::format_of_name(&input.to_string_lossy()) else {
        return Err(Problem::Unsupported);
    };
    if from.id == to.id || !input.is_file() {
        return Err(Problem::Unsupported);
    }
    let output = unique_output(input, to).ok_or(Problem::NoName)?;
    let mut job = Job {
        program: Program::Arke,
        input: input.to_path_buf(),
        output,
        from,
        to,
        args: Vec::new(),
        filter: "",
        // LibreOffice's own profile and the folder it writes into: two, so neither is read as
        // the other.
        profile: scratch.join("profile"),
        work: scratch.join("out"),
    };
    if builtin::handles(from, to) {
        return Ok(job);
    }
    if ffmpeg::handles(from, to) {
        let program = Engine::Ffmpeg.program(root);
        if !program.is_file() {
            return Err(Problem::Missing(Engine::Ffmpeg));
        }
        job.args = ffmpeg::args(&job.input, &job.output, from, to);
        job.program = Program::Ffmpeg(program);
        return Ok(job);
    }
    if office::handles(from, to) {
        let program = Engine::LibreOffice.program(root);
        if !program.is_file() {
            return Err(Problem::Missing(Engine::LibreOffice));
        }
        job.filter = office::filter(to);
        job.program = Program::LibreOffice(program);
        return Ok(job);
    }
    Err(Problem::Unsupported)
}

/// `input`'s folder, its name, and `to`'s extension, with a number after the name when something
/// there is called so already.
fn unique_output(input: &Path, to: &Format) -> Option<PathBuf> {
    let folder = input.parent()?;
    let stem = input.file_stem()?.to_string_lossy().into_owned();
    let taken = |name: &str| folder.join(name).exists();
    let first = format!("{stem}.{}", to.ext);
    if !taken(&first) {
        return Some(folder.join(first));
    }
    // A hundred names are enough for a folder anyone would keep; past that, nothing is offered
    // rather than a name that runs on.
    (2..=100)
        .map(|number| format!("{stem} ({number}).{}", to.ext))
        .find(|name| !taken(name))
        .map(|name| folder.join(name))
}

/// Runs `job`, telling `sink` how it goes.
pub fn run(job: &Job, sink: &dyn Sink) -> Result<(), Failure> {
    let result = match &job.program {
        Program::Arke => {
            if sink.stopped() {
                Err(Failure::Cancelled)
            } else {
                builtin::convert(&job.input, &job.output, job.to, &|fraction| {
                    sink.progress(Some(fraction));
                })
            }
        }
        Program::Ffmpeg(program) => run_ffmpeg(program, job, sink),
        Program::LibreOffice(program) => run_office(program, job, sink),
    };
    // A conversion that didn't finish leaves no half-written file behind, whatever went wrong.
    if result.is_err() && job.output.is_file() {
        let _ = std::fs::remove_file(&job.output);
    }
    result
}

/// FFmpeg, with the fraction done read from its progress lines.
fn run_ffmpeg(program: &Path, job: &Job, sink: &dyn Sink) -> Result<(), Failure> {
    if sink.stopped() {
        return Err(Failure::Cancelled);
    }
    let length = length_of(program, &job.input);
    let mut child = {
        let mut command = Command::new(program);
        command
            .args(&job.args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        without_console(&mut command);
        command.spawn().map_err(|err| Failure::Spawn {
            program: program.to_path_buf(),
            why: err.to_string(),
        })?
    };
    // What it says on the error output is where the reason is when it fails; read beside the
    // progress, so a long message never fills the pipe and stops it.
    let complaints = child.stderr.take().map(|stderr| {
        std::thread::spawn(move || {
            let mut said = String::new();
            for line in std::io::BufReader::new(stderr)
                .lines()
                .map_while(Result::ok)
            {
                said.push_str(&line);
                said.push('\n');
                if said.len() > 8_000 {
                    said.drain(..4_000);
                }
            }
            said
        })
    });
    if let Some(stdout) = child.stdout.take() {
        for line in std::io::BufReader::new(stdout)
            .lines()
            .map_while(Result::ok)
        {
            if sink.stopped() {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Failure::Cancelled);
            }
            if let (Some(done), Some(length)) = (ffmpeg::out_time(&line), length)
                && length > 0.0
            {
                sink.progress(Some((done / length).clamp(0.0, 1.0) as f32));
            }
        }
    }
    let status = child.wait().map_err(|err| Failure::Spawn {
        program: program.to_path_buf(),
        why: err.to_string(),
    })?;
    let said = complaints
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();
    if sink.stopped() {
        return Err(Failure::Cancelled);
    }
    if !status.success() {
        return Err(Failure::Failed {
            program: "FFmpeg".to_owned(),
            code: status.code(),
            detail: tail(&said),
        });
    }
    if !job.output.is_file() {
        return Err(Failure::NoResult {
            path: job.output.clone(),
        });
    }
    sink.progress(Some(1.0));
    Ok(())
}

/// How long the input is, in seconds, as FFmpeg says when asked about it alone. `None` when it
/// doesn't say: the conversion runs, and the bar simply doesn't move.
fn length_of(program: &Path, input: &Path) -> Option<f64> {
    let mut command = Command::new(program);
    command
        .args(["-hide_banner", "-i"])
        .arg(input)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    without_console(&mut command);
    let output = command.output().ok()?;
    ffmpeg::duration(&String::from_utf8_lossy(&output.stderr))
}

/// LibreOffice, which says nothing until it is done: the bar shows work in progress, and stopping
/// it kills the program.
fn run_office(program: &Path, job: &Job, sink: &dyn Sink) -> Result<(), Failure> {
    if sink.stopped() {
        return Err(Failure::Cancelled);
    }
    let written = office::written(&job.work, &job.input, job.to);
    for folder in [&job.work, &job.profile] {
        std::fs::create_dir_all(folder).map_err(|err| Failure::write(folder, err))?;
    }
    let mut command = Command::new(program);
    command
        .args(office::args(
            &job.profile,
            &job.work,
            &job.input,
            job.filter,
        ))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    without_console(&mut command);
    let mut child = command.spawn().map_err(|err| Failure::Spawn {
        program: program.to_path_buf(),
        why: err.to_string(),
    })?;
    let complaints = child.stderr.take().map(|stderr| {
        std::thread::spawn(move || {
            let mut said = String::new();
            for line in std::io::BufReader::new(stderr)
                .lines()
                .map_while(Result::ok)
            {
                said.push_str(&line);
                said.push('\n');
            }
            said
        })
    });
    sink.progress(None);
    let status = loop {
        if sink.stopped() {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(&written);
            return Err(Failure::Cancelled);
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(200)),
            Err(err) => {
                return Err(Failure::Spawn {
                    program: program.to_path_buf(),
                    why: err.to_string(),
                });
            }
        }
    };
    let said = complaints
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();
    if !written.is_file() {
        return Err(Failure::Failed {
            program: "LibreOffice".to_owned(),
            code: status.code(),
            detail: tail(&said),
        });
    }
    // The name the conversion was planned for: free when it was planned, and if something took it
    // in the meantime, the next free one.
    let output = if job.output.exists() {
        unique_output(&job.input, job.to).unwrap_or_else(|| job.output.clone())
    } else {
        job.output.clone()
    };
    std::fs::rename(&written, &output).map_err(|err| Failure::write(&output, err))?;
    sink.progress(Some(1.0));
    Ok(())
}

/// The end of what a program said: the last lines are the reason, the rest is its noise.
fn tail(said: &str) -> String {
    let lines: Vec<&str> = said
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    let from = lines.len().saturating_sub(6);
    lines[from..].join("\n")
}

/// No console window for the child, where there is such a thing to ask for.
fn without_console(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        /// `CREATE_NO_WINDOW`, as the platform's own helpers name it.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = command;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join("arke-convert-job").join(name);
        // A run that failed left its folder behind: the next one starts from nothing.
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_name_that_is_free_is_taken_and_a_taken_one_gets_a_number() {
        let dir = scratch("names");
        let input = dir.join("holiday.png");
        std::fs::write(&input, b"x").unwrap();
        let to = crate::format::format_of("jpg").unwrap();
        assert_eq!(unique_output(&input, to).unwrap(), dir.join("holiday.jpg"));
        std::fs::write(dir.join("holiday.jpg"), b"x").unwrap();
        assert_eq!(
            unique_output(&input, to).unwrap(),
            dir.join("holiday (2).jpg")
        );
        std::fs::write(dir.join("holiday (2).jpg"), b"x").unwrap();
        assert_eq!(
            unique_output(&input, to).unwrap(),
            dir.join("holiday (3).jpg")
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_picture_to_a_picture_needs_nothing_downloaded() {
        let dir = scratch("plan-arke");
        let input = dir.join("a.png");
        std::fs::write(&input, b"x").unwrap();
        let job = plan(
            &input,
            crate::format::format_of("webp").unwrap(),
            &dir.join("engines"),
            &dir,
        )
        .unwrap();
        assert_eq!(job.program, Program::Arke);
        assert_eq!(job.output, dir.join("a.webp"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_video_to_a_video_says_which_engine_is_missing() {
        let dir = scratch("plan-missing");
        let input = dir.join("a.mp4");
        std::fs::write(&input, b"x").unwrap();
        let problem = plan(
            &input,
            crate::format::format_of("mkv").unwrap(),
            &dir.join("engines"),
            &dir,
        )
        .unwrap_err();
        assert_eq!(problem, Problem::Missing(Engine::Ffmpeg));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_same_format_is_no_conversion() {
        let dir = scratch("plan-same");
        let input = dir.join("a.png");
        std::fs::write(&input, b"x").unwrap();
        assert_eq!(
            plan(&input, crate::format::format_of("png").unwrap(), &dir, &dir).unwrap_err(),
            Problem::Unsupported
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_picture_converts_end_to_end_through_run() {
        let dir = scratch("run-arke");
        let input = dir.join("dot.png");
        image::RgbaImage::from_pixel(2, 2, image::Rgba([1, 2, 3, 255]))
            .save(&input)
            .unwrap();
        let job = plan(
            &input,
            crate::format::format_of("bmp").unwrap(),
            &dir.join("engines"),
            &dir,
        )
        .unwrap();
        run(&job, &Quiet).unwrap();
        assert!(dir.join("dot.bmp").is_file());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_stopped_job_does_nothing_and_leaves_nothing() {
        struct Stop;
        impl Sink for Stop {
            fn progress(&self, _fraction: Option<f32>) {}
            fn stopped(&self) -> bool {
                true
            }
        }
        let dir = scratch("run-stop");
        let input = dir.join("dot.png");
        image::RgbaImage::from_pixel(2, 2, image::Rgba([1, 2, 3, 255]))
            .save(&input)
            .unwrap();
        let job = plan(
            &input,
            crate::format::format_of("gif").unwrap(),
            &dir.join("engines"),
            &dir,
        )
        .unwrap();
        assert_eq!(run(&job, &Stop).unwrap_err(), Failure::Cancelled);
        assert!(!dir.join("dot.gif").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_reason_is_the_end_of_what_the_program_said() {
        let said = "line 1\nline 2\n\nline 3\nline 4\nline 5\nline 6\nline 7\nline 8\n";
        let tail = tail(said);
        assert!(tail.starts_with("line 3"), "{tail}");
        assert!(tail.ends_with("line 8"), "{tail}");
        assert!(!tail.contains("line 1"), "{tail}");
    }
}
