// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The show: a full-window layer that looks like the console of someone breaking into a machine
//! that is not this one.
//!
//! The point of view is the operator's, never the viewer's: the commands are typed here, the
//! files come out of the target, and every warning is the target noticing the operator. Nothing
//! on it says anything about the computer it runs on, and nothing on it is in danger. That
//! difference is the whole joke: the person watching is in on it, not the victim of it.
//!
//! It is a joke and nothing else. Nothing here reads a file, starts a program, opens a socket,
//! asks the system anything or changes a setting: every character on it is written in this file,
//! and the only thing that moves is what this module draws. The counter, the addresses, the
//! hashes and the file names are made up and the same for everyone, so nothing on the screen is
//! ever true of the computer it runs on.
//!
//! What it draws: a terminal on the left typing real Rust, a "target" panel on the right whose
//! numbers climb, a log strip along the bottom, and a glitch now and then. After
//! [`ESCALATE`] seconds it does it once, loudly: the screen takes a red wash for a fifth of a
//! second, a banner comes in, the counter jumps, and it settles back into the same show. Nothing
//! flickers faster than twice a second and no wash lasts more than [`GLITCH`], which is the
//! limit eyes are safe under.
//!
//! Off is off: nothing in this module runs until [`start`] is called from the switch in
//! Settings, and the layer is not built at all while [`running`] is false. While it runs it asks
//! for one frame at a time, so the show is the only thing the window draws.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use gpui::{AnyElement, Context, Rgba, canvas, div, prelude::*, px};
use rust_i18n::t;

use super::Workspace;
use crate::theme;

/// Seconds before the show escalates, once.
const ESCALATE: f32 = 45.;
/// How long the red wash of the escalation, and of a glitch, stays on the screen.
const GLITCH: f32 = 0.2;
/// The line under the terminal that says what this is.
static RUNNING: AtomicBool = AtomicBool::new(false);
/// How many shows this run of the program has played, so two in the same second still differ.
static RUNS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
/// The Esc presses counted, and when the last one was: three quickly end the show.
static ESCAPES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static LAST_ESC: parking_lot::Mutex<Option<Instant>> = parking_lot::Mutex::new(None);

/// When the show started. One show at a time, as one window runs it at a time.
static STARTED: parking_lot::Mutex<Option<Instant>> = parking_lot::Mutex::new(None);

/// Whether the show is on: false until the switch in Settings is turned on.
pub(crate) fn running() -> bool {
    RUNNING.load(Ordering::Relaxed)
}

/// Turns the show on, from the top of the script.
pub(crate) fn start() {
    // A second call while the show runs is not a second show.
    if running() {
        return;
    }
    // A new run every time: the clock and a counter, so no two shows are the same.
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64);
    let runs = RUNS.fetch_add(1, Ordering::Relaxed) as u64;
    *SCRIPT.lock() = Some(make(nanos ^ (runs.wrapping_mul(0x9e37_79b9_7f4a_7c15))));
    *STARTED.lock() = Some(Instant::now());
    RUNNING.store(true, Ordering::Relaxed);
}

/// Ends the show, wherever it got to.
pub(crate) fn stop() {
    *SCRIPT.lock() = None;
    *STARTED.lock() = None;
    RUNNING.store(false, Ordering::Relaxed);
}

/// Ends the show and clears the switch in Settings, so the next `start` is a fresh run and the
/// window comes back as it was. Every way out goes through here: the button, Esc, and the switch.
pub(crate) fn stop_with(cx: &mut gpui::App) {
    stop();
    crate::settings::SettingsStore::global(cx).update(cx, |store, cx| {
        if store.settings.prank {
            store.settings.prank = false;
            cx.notify();
        }
    });
}

/// The switch in Settings: on starts the show, off ends it.
pub(crate) fn toggle() {
    if running() {
        stop();
    } else {
        start();
    }
}

/// A color role in the code the terminal types.
#[derive(Clone, Copy)]
enum Tone {
    /// Ordinary code.
    Plain,
    /// `fn`, `let`, `for`: what the eye lands on first.
    Key,
    /// A name being called.
    Call,
    /// A comment: the quietest thing on the screen.
    Comment,
    /// A string or a number.
    Literal,
    /// An error line, in the danger color.
    Bad,
    /// A line that worked.
    Good,
}

/// A piece of one line of code, in one color.
#[derive(Clone, Copy)]
struct Seg(&'static str, Tone);

/// One line of the script: when it starts, how fast it is typed, and what it says.
struct Line {
    at: f32,
    rate: f32,
    segs: &'static [Seg],
}

/// The code the terminal types: a small tool that looks like it is doing something enormous.
/// Written to be read by someone who knows Rust, and to look like an intrusion to someone who
/// does not.
const CODE: &[Line] = &[
    Line {
        at: 0.4,
        rate: 34.,
        segs: &[Seg("use ", Tone::Key), Seg("std::fs;", Tone::Plain)],
    },
    Line {
        at: 1.1,
        rate: 30.,
        segs: &[Seg("// target: node 47 of the relay", Tone::Comment)],
    },
    Line {
        at: 2.0,
        rate: 26.,
        segs: &[
            Seg("fn ", Tone::Key),
            Seg("handshake", Tone::Call),
            Seg("(peer: ", Tone::Plain),
            Seg("&str", Tone::Key),
            Seg(") -> ", Tone::Plain),
            Seg("bool", Tone::Key),
            Seg(" {", Tone::Plain),
        ],
    },
    Line {
        at: 3.4,
        rate: 40.,
        segs: &[
            Seg("    let ", Tone::Key),
            Seg("token", Tone::Plain),
            Seg(" = ", Tone::Plain),
            Seg("derive", Tone::Call),
            Seg("(peer);", Tone::Plain),
        ],
    },
    Line {
        at: 4.2,
        rate: 22.,
        segs: &[
            Seg("    if ", Tone::Key),
            Seg("token", Tone::Plain),
            Seg(".is_empty() { ", Tone::Plain),
            Seg("return false", Tone::Bad),
            Seg("; }", Tone::Plain),
        ],
    },
    Line {
        at: 5.6,
        rate: 38.,
        segs: &[
            Seg("    relay", Tone::Call),
            Seg("(", Tone::Plain),
            Seg("\"0x7f3a\"", Tone::Literal),
            Seg(", token);", Tone::Plain),
        ],
    },
    Line {
        at: 6.4,
        rate: 44.,
        segs: &[Seg("    true", Tone::Good)],
    },
    Line {
        at: 7.0,
        rate: 30.,
        segs: &[Seg("}", Tone::Plain)],
    },
    Line {
        at: 8.2,
        rate: 24.,
        segs: &[Seg("// the key is the same on every node", Tone::Comment)],
    },
    Line {
        at: 9.4,
        rate: 32.,
        segs: &[
            Seg("fn ", Tone::Key),
            Seg("derive", Tone::Call),
            Seg("(peer: ", Tone::Plain),
            Seg("&str", Tone::Key),
            Seg(") -> ", Tone::Plain),
            Seg("String", Tone::Key),
            Seg(" {", Tone::Plain),
        ],
    },
    Line {
        at: 10.8,
        rate: 18.,
        segs: &[
            Seg("    let ", Tone::Key),
            Seg("seed", Tone::Plain),
            Seg(" = peer.as_bytes();", Tone::Plain),
        ],
    },
    Line {
        at: 12.4,
        rate: 30.,
        segs: &[
            Seg("    seed", Tone::Plain),
            Seg(".iter()", Tone::Call),
            Seg(".fold(", Tone::Plain),
            Seg("0u64", Tone::Literal),
            Seg(", |acc, b| {", Tone::Plain),
        ],
    },
    Line {
        at: 13.6,
        rate: 42.,
        segs: &[
            Seg("        acc", Tone::Plain),
            Seg(".rotate_left", Tone::Call),
            Seg("(7) ^ ", Tone::Plain),
            Seg("u64", Tone::Key),
            Seg("::from(*b)", Tone::Plain),
        ],
    },
    Line {
        at: 14.6,
        rate: 34.,
        segs: &[Seg("    }).to_string()", Tone::Plain)],
    },
    Line {
        at: 15.4,
        rate: 30.,
        segs: &[Seg("}", Tone::Plain)],
    },
    Line {
        at: 17.0,
        rate: 26.,
        segs: &[
            Seg("fn ", Tone::Key),
            Seg("relay", Tone::Call),
            Seg("(node: ", Tone::Plain),
            Seg("&str", Tone::Key),
            Seg(", key: ", Tone::Plain),
            Seg("String", Tone::Key),
            Seg(") {", Tone::Plain),
        ],
    },
    Line {
        at: 18.6,
        rate: 36.,
        segs: &[
            Seg("    let ", Tone::Key),
            Seg("mut ", Tone::Key),
            Seg("open = ", Tone::Plain),
            Seg("0usize", Tone::Literal),
            Seg(";", Tone::Plain),
        ],
    },
    Line {
        at: 19.4,
        rate: 24.,
        segs: &[
            Seg("    for ", Tone::Key),
            Seg("slot", Tone::Plain),
            Seg(" in ", Tone::Key),
            Seg("0..64", Tone::Literal),
            Seg(" {", Tone::Plain),
        ],
    },
    Line {
        at: 20.8,
        rate: 40.,
        segs: &[
            Seg("        open += ", Tone::Plain),
            Seg("probe", Tone::Call),
            Seg("(node, slot, &key) ", Tone::Plain),
            Seg("as usize", Tone::Key),
            Seg(";", Tone::Plain),
        ],
    },
    Line {
        at: 22.0,
        rate: 30.,
        segs: &[Seg("    }", Tone::Plain)],
    },
    Line {
        at: 22.6,
        rate: 28.,
        segs: &[Seg("    report", Tone::Call), Seg("(open);", Tone::Plain)],
    },
    Line {
        at: 23.6,
        rate: 30.,
        segs: &[Seg("}", Tone::Plain)],
    },
    Line {
        at: 25.0,
        rate: 34.,
        segs: &[
            Seg("fn ", Tone::Key),
            Seg("main", Tone::Call),
            Seg("() {", Tone::Plain),
        ],
    },
    Line {
        at: 26.0,
        rate: 26.,
        segs: &[
            Seg("    for ", Tone::Key),
            Seg("peer", Tone::Plain),
            Seg(" in ", Tone::Key),
            Seg("NODES", Tone::Literal),
            Seg(" {", Tone::Plain),
        ],
    },
    Line {
        at: 27.2,
        rate: 30.,
        segs: &[Seg("        handshake(peer);", Tone::Plain)],
    },
    Line {
        at: 28.4,
        rate: 24.,
        segs: &[Seg("    }", Tone::Plain)],
    },
    Line {
        at: 29.4,
        rate: 30.,
        segs: &[Seg("}", Tone::Plain)],
    },
];

/// The run, as it was made when the show started: the same beats every time, different numbers
/// every time. Nothing in it comes from this computer; the seed is the clock and a counter, and
/// everything below is made up from it.
struct Script {
    /// The target's name, its address, and a second address it keeps coming from.
    host: String,
    ip: String,
    ip2: String,
    /// The console's lines, in order.
    events: Vec<(f32, Tone, String)>,
    /// The addresses the target panel lists.
    nodes: Vec<String>,
    /// What came out of the target.
    pulled: Vec<String>,
    /// Where the bar stops for two seconds, and how many files were reached.
    stall: u32,
    reached: u64,
    /// The little devil's moments.
    hams: Vec<(f32, &'static str)>,
}

/// The run the show is playing, made by [`start`] and dropped by [`stop`].
static SCRIPT: parking_lot::Mutex<Option<Script>> = parking_lot::Mutex::new(None);

/// A small generator: the same shape of run every time, other numbers every time. Not for
/// anything but this, so a plain xorshift is plenty.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    /// A number from `lo` to `hi`, both included.
    fn range(&mut self, lo: u64, hi: u64) -> u64 {
        lo + self.next() % (hi.saturating_sub(lo) + 1)
    }

    fn pick<'a>(&mut self, of: &[&'a str]) -> &'a str {
        of[(self.next() % of.len() as u64) as usize]
    }
}

/// The run's fixed words, with the numbers left to be filled in.
const HAMS_LINES: &[&str] = &[
    "فاكر المهمة السرية بتاعتك؟",
    "دلوقتي شافوك. كمّل عادي.",
    "خد الملف ده وامشي.",
    "أنا عارف كل حاجة.",
    "خلصنا. محدش شاف حاجة.",
];

const FILES: &[&str] = &[
    "index.bin",
    "keys.dat",
    "sessions.db",
    "audit.log",
    "relay.toml",
    "0007.part",
    "users.db",
    "backup.tar",
];

/// Makes the run: one address and one host per show, a port and a count for each line, and the
/// same beats in the same order.
fn make(seed: u64) -> Script {
    let mut rng = Rng(seed | 1);
    let host = format!(
        "{}-{:02}.{}.internal.example",
        rng.pick(&["relay", "edge", "core", "node"]),
        rng.range(1, 40),
        rng.pick(&["mirror", "storage", "north", "inner"])
    );
    let ip = format!("10.42.{}.{}", rng.range(1, 12), rng.range(2, 250));
    let ip2 = format!("10.42.{}.{}", rng.range(1, 12), rng.range(2, 250));
    let port = rng.range(20, 447);
    let open_port = rng.range(20, 447);
    let files = rng.range(12, 900);
    let mut nodes = Vec::new();
    for _ in 0..8 {
        nodes.push(format!("10.42.{}.{}", rng.range(1, 12), rng.range(2, 250)));
    }
    let mut pulled = Vec::new();
    for _ in 0..6 {
        pulled.push(format!(
            "/srv/{}/{}.{}",
            rng.pick(&["data", "var", "srv"]),
            rng.pick(&["index", "keys", "sessions", "audit", "conf", "cache"]),
            rng.pick(&["bin", "dat", "db", "log", "toml", "part"])
        ));
    }
    // The same beats in the same order, each a little later than the last: no two runs land on
    // the same seconds.
    let mut events: Vec<(f32, Tone, String)> = Vec::new();
    let mut at = 0.6_f32;
    at += rng.range(6, 12) as f32 / 10.;
    events.push((
        at,
        Tone::Plain,
        format!("[ cmd ] nmap -sS -p {open_port},{port} {ip}"),
    ));
    at += rng.range(6, 12) as f32 / 10.;
    events.push((
        at,
        Tone::Good,
        format!("[ ok  ] {port}/tcp open ssh   OpenSSH 8.9"),
    ));
    at += rng.range(1, 4) as f32 / 10.;
    events.push((
        at,
        Tone::Bad,
        format!("[ !!  ] {open_port}/tcp filtered, no response"),
    ));
    at += rng.range(30, 50) as f32 / 10.;
    events.push((
        at,
        Tone::Plain,
        format!("[ cmd ] ssh -i ~/.keys/relay_ed25519 ops@{ip}"),
    ));
    at += rng.range(25, 40) as f32 / 10.;
    events.push((
        at,
        Tone::Bad,
        "[ !!  ] Permission denied (publickey)".to_owned(),
    ));
    at += rng.range(1, 4) as f32 / 10.;
    events.push((
        at,
        Tone::Plain,
        "[ ..  ] waiting for response...".to_owned(),
    ));
    at += rng.range(25, 40) as f32 / 10.;
    events.push((
        at,
        Tone::Plain,
        format!(
            "[ cmd ] ssh -i ~/.keys/relay_ed25519 ops@{ip} -p {}",
            rng.range(1000, 9000)
        ),
    ));
    at += rng.range(10, 20) as f32 / 10.;
    events.push((at, Tone::Good, "[ ok  ] authenticated as ops".to_owned()));
    at += rng.range(6, 12) as f32 / 10.;
    events.push((at, Tone::Bad, "[ !!  ] target noticed the login".to_owned()));
    at += rng.range(2, 8) as f32 / 10.;
    events.push((
        at,
        Tone::Bad,
        "[ !!  ] firewall dropped the session".to_owned(),
    ));
    at += rng.range(4, 10) as f32 / 10.;
    events.push((
        at,
        Tone::Plain,
        "[ ..  ] retrying on a different route".to_owned(),
    ));
    at += rng.range(12, 24) as f32 / 10.;
    events.push((
        at,
        Tone::Good,
        format!("[ ok  ] session back, {} ms", rng.range(20, 4000)),
    ));
    at += rng.range(25, 45) as f32 / 10.;
    events.push((
        at,
        Tone::Plain,
        format!(
            "[ cmd ] grep -r {} /srv/data --include=*.bin",
            rng.pick(&["index", "user", "log", "key"])
        ),
    ));
    at += rng.range(12, 24) as f32 / 10.;
    events.push((
        at,
        Tone::Good,
        format!("[ ok  ] /srv/data/index.bin {} MB", rng.range(1, 40)),
    ));
    at += rng.range(6, 12) as f32 / 10.;
    events.push((
        at,
        Tone::Bad,
        "[ !!  ] No such file: /srv/data/index.bin.part".to_owned(),
    ));
    at += rng.range(25, 45) as f32 / 10.;
    events.push((
        at,
        Tone::Plain,
        "[ cmd ] hashcat -m 1400 -a 0 hashes.txt words.txt".to_owned(),
    ));
    at += rng.range(6, 12) as f32 / 10.;
    events.push((
        at,
        Tone::Plain,
        "[ ..  ] waiting for response...".to_owned(),
    ));
    at += rng.range(20, 40) as f32 / 10.;
    events.push((
        at,
        Tone::Good,
        format!("[ ok  ] 1 of 1 recovered, {} s", rng.range(4, 90)),
    ));
    at += rng.range(20, 40) as f32 / 10.;
    events.push((
        at,
        Tone::Plain,
        "[ cmd ] tar -czf /tmp/pull.tgz /srv/data".to_owned(),
    ));
    at += rng.range(6, 12) as f32 / 10.;
    events.push((
        at,
        Tone::Plain,
        format!("[ ..  ] decrypting block {:04}", rng.range(1, 9999)),
    ));
    at += rng.range(12, 24) as f32 / 10.;
    events.push((at, Tone::Bad, "[ !!  ] Connection timed out".to_owned()));
    at += rng.range(4, 10) as f32 / 10.;
    events.push((
        at,
        Tone::Plain,
        "[ ..  ] waiting for response...".to_owned(),
    ));
    at += rng.range(20, 40) as f32 / 10.;
    events.push((at, Tone::Good, format!("[ ok  ] {files} files reached")));
    at += rng.range(20, 40) as f32 / 10.;
    events.push((
        at,
        Tone::Plain,
        "[ ..  ] waiting for response...".to_owned(),
    ));
    at += rng.range(12, 24) as f32 / 10.;
    events.push((at, Tone::Bad, "[ !!  ] target closed the port".to_owned()));
    at += rng.range(4, 10) as f32 / 10.;
    events.push((at, Tone::Plain, format!("[ ..  ] reopening on {open_port}")));
    at += rng.range(4, 10) as f32 / 10.;
    events.push((at, Tone::Good, "[ ok  ] session restored".to_owned()));
    at += rng.range(10, 20) as f32 / 10.;
    events.push((at, Tone::Good, "[ ok  ] done, leaving".to_owned()));
    // The devil speaks five times, spread over the run.
    let hams = HAMS_LINES
        .iter()
        .enumerate()
        .map(|(ix, line)| (at * (0.1 + 0.2 * ix as f32), *line))
        .collect();
    Script {
        host,
        ip,
        ip2,
        events,
        nodes,
        pulled,
        stall: rng.range(94, 98) as u32,
        reached: files,
        hams,
    }
}

/// One command typed with a mistake, taken back, and typed again: the small stumble that makes
/// the rest of the run look like a hand rather than a video.
fn typed_command(now: f32, host: &str) -> Option<String> {
    let full = format!("sqlmap -u https://{host}/login --batch");
    let keep = 24;
    if now < 18.0 {
        return None;
    }
    let head: String = full.chars().take(keep).collect();
    if now < 18.8 {
        let cut = ((now - 18.0) * 30.) as usize;
        return Some(full.chars().take(cut.min(keep)).collect());
    }
    if now < 19.6 {
        return Some(format!("{head}x"));
    }
    if now < 20.0 {
        return Some(head);
    }
    let cut = ((now - 20.0) * 40.) as usize;
    Some(
        full.chars()
            .take((keep + cut).min(full.chars().count()))
            .collect(),
    )
}

fn tone(tone: Tone) -> Rgba {
    match tone {
        Tone::Plain => theme::text(),
        Tone::Key => theme::signal(),
        Tone::Call => theme::text(),
        Tone::Comment => theme::text_subtle(),
        Tone::Literal => theme::signal(),
        Tone::Bad => theme::danger(),
        Tone::Good => theme::signal(),
    }
}

/// How many characters of `line` are on screen at `now`.
fn shown(line: &Line, now: f32) -> Option<usize> {
    if now < line.at {
        return None;
    }
    let total: usize = line.segs.iter().map(|seg| seg.0.chars().count()).sum();
    let typed = ((now - line.at) * line.rate) as usize;
    Some(typed.min(total))
}

/// One line of code, cut to the characters typed so far.
fn code_row(number: usize, line: &Line, typed: usize) -> AnyElement {
    let mut left = typed;
    let mut spans: Vec<AnyElement> = Vec::new();
    for seg in line.segs {
        if left == 0 {
            break;
        }
        let text: String = seg.0.chars().take(left).collect();
        left = left.saturating_sub(seg.0.chars().count());
        spans.push(div().text_color(tone(seg.1)).child(text).into_any_element());
    }
    div()
        .flex()
        .items_center()
        .gap(theme::s_8())
        .child(
            div()
                .w(px(28.))
                .text_color(theme::text_subtle())
                .child(format!("{number:>2}"))
                .into_any_element(),
        )
        .child(div().flex().items_center().children(spans))
        .into_any_element()
}

/// The show over the window: `None` while it is off, where nothing is built at all.
pub(crate) fn overlay(cx: &mut Context<Workspace>) -> Option<AnyElement> {
    if !running() {
        return None;
    }
    let started = (*STARTED.lock())?;
    let now = started.elapsed().as_secs_f32();
    let script = SCRIPT.lock();
    let script = script.as_ref()?;
    // The one moment the show raises its voice: the target hangs up, and the run is done.
    let escalate = (ESCALATE..ESCALATE + 3.).contains(&now);
    let wash = (ESCALATE..ESCALATE + GLITCH).contains(&now);
    // A glitch every few seconds, short enough to stay well under the flash limit.
    let glitch = (now % 7.3) < 0.12;
    let files = script.reached + (now * 137.) as u64;
    // A bar that runs smoothly to the end is what gives a fake away: this one stops at 97 for
    // two seconds, as a real one does while the last file is still being written.
    let percent = if now > ESCALATE {
        100
    } else if (21.0..23.0).contains(&now) {
        script.stall
    } else {
        ((now / 26. * 100.) as u32).min(97)
    };

    let mut rows: Vec<AnyElement> = Vec::new();
    for (ix, line) in CODE.iter().enumerate() {
        if let Some(typed) = shown(line, now) {
            rows.push(code_row(ix + 1, line, typed));
        }
    }
    let cursor = div()
        .w(px(7.))
        .h(px(14.))
        .bg(theme::signal())
        .into_any_element();
    if (now * 2.) as u32 % 2 == 0 {
        rows.push(
            div()
                .flex()
                .items_center()
                .gap(theme::s_8())
                .child(
                    div()
                        .w(px(28.))
                        .text_color(theme::text_subtle())
                        .child(format!("{:>2}", CODE.len() + 1))
                        .into_any_element(),
                )
                .child(cursor)
                .into_any_element(),
        );
    }

    let due: Vec<&(f32, Tone, String)> = script
        .events
        .iter()
        .filter(|(at, _, _)| *at <= now)
        .collect();
    let mut logs: Vec<AnyElement> = due
        .iter()
        .rev()
        .take(7)
        .rev()
        .map(|(_, kind, text)| {
            div()
                .text_color(tone(*kind))
                .child(text.clone())
                .into_any_element()
        })
        .collect();
    if let Some(typed) = typed_command(now, &script.host) {
        logs.push(
            div()
                .text_color(theme::text())
                .child(format!("[ cmd ] {typed}"))
                .into_any_element(),
        );
    }

    let nodes: Vec<AnyElement> = script
        .nodes
        .iter()
        .enumerate()
        .map(|(ix, ip)| {
            let live = (now * 3.) as usize % script.nodes.len() == ix;
            div()
                .flex()
                .items_center()
                .gap(theme::s_8())
                .child(
                    div()
                        .w(px(6.))
                        .h(px(6.))
                        .rounded(theme::R_FULL)
                        .bg(if live {
                            theme::signal()
                        } else {
                            theme::text_subtle()
                        }),
                )
                .child(
                    div()
                        .text_color(if live {
                            theme::text()
                        } else {
                            theme::text_muted()
                        })
                        .child(ip.clone()),
                )
                .into_any_element()
        })
        .collect();

    let panel = div()
        .w(px(300.))
        .flex()
        .flex_col()
        .gap(theme::s_8())
        .child(
            div()
                .text_color(theme::text_subtle())
                .child(t!("prank.target").into_owned()),
        )
        .child(div().text_color(theme::text()).child(script.host.clone()))
        .child(
            div()
                .text_color(theme::text_muted())
                .child(script.ip.clone()),
        )
        .child(
            div()
                .text_color(theme::text_subtle())
                .child(script.ip2.clone()),
        )
        .children(nodes)
        .child(div().h(px(1.)).bg(theme::line()))
        .child(
            div()
                .text_color(theme::text_muted())
                .child(t!("prank.reached", count = format_count(files)).into_owned()),
        )
        .child(
            div()
                .text_color(theme::text_muted())
                .child(format!("{percent}%")),
        )
        .child(
            div()
                .h(px(4.))
                .rounded(theme::R_FULL)
                .bg(theme::wash_strong())
                .child(
                    div()
                        .h_full()
                        .w(px(percent as f32 * 2.8))
                        .rounded(theme::R_FULL)
                        .bg(theme::signal()),
                ),
        )
        .into_any_element();

    let exit = div()
        .id("prank-exit")
        .cursor_pointer()
        .text_color(theme::text_subtle())
        .hover(|s| s.text_color(theme::text()))
        .on_click(cx.listener(|_, _: &gpui::ClickEvent, _, cx| stop_with(cx)))
        .child(t!("prank.exit").into_owned())
        .into_any_element();

    // A hand on the mouse: it never goes in a straight line and it stops now and then, which is
    // the whole difference between a screen that moves and someone working.
    let hand = {
        let t = now;
        let x = 240. + 210. * (t * 0.31).sin() + 70. * (t * 0.83).sin();
        let y = 160. + 110. * (t * 0.24).cos() + 40. * (t * 0.71).cos();
        div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(9.))
            .h(px(13.))
            .rounded(theme::r_4())
            .bg(theme::text().opacity(0.85))
            .into_any_element()
    };
    // The clock in the corner, running from a session that started before the show did.
    let clock = {
        let secs = 724_u32 + now as u32;
        div()
            .absolute()
            .top(theme::s_16())
            .right(theme::s_16())
            .text_color(theme::text_subtle())
            .child(format!(
                "{:02}:{:02}:{:02}",
                secs / 3600,
                secs / 60 % 60,
                secs % 60
            ))
            .into_any_element()
    };
    // The peak: what came out of the target.
    let pulled = (now > ESCALATE && now < ESCALATE + 7.).then(|| {
        div()
            .absolute()
            .top(px(240.))
            .right(px(320.))
            .p(theme::s_12())
            .rounded(theme::r_12())
            .bg(theme::overlay())
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(
                div()
                    .text_color(theme::signal())
                    .child(t!("prank.pulled").into_owned()),
            )
            .children(script.pulled.iter().map(|path| {
                div()
                    .text_color(theme::text_muted())
                    .child(path.clone())
                    .into_any_element()
            }))
            .into_any_element()
    });

    // The little devil on the operator's shoulder: one seat in the corner, and only the face
    // changes. Its lines are the ones written above, and nothing it says is recorded anywhere.
    let hams = crate::settings::SettingsStore::global(cx)
        .read(cx)
        .settings
        .prank_hams
        .then(|| {
            script
                .hams
                .iter()
                .rev()
                .find(|(at, _)| *at <= now)
                .map(|(_, line)| *line)
        })
        .flatten()
        .map(|line| {
            div()
                .absolute()
                .bottom(theme::s_16())
                .right(theme::s_16())
                .flex()
                .items_center()
                .gap(theme::s_8())
                .child(
                    div()
                        .max_w(px(280.))
                        .p(theme::s_8())
                        .rounded(theme::r_12())
                        .bg(theme::overlay())
                        .text_color(theme::text_muted())
                        .child(line),
                )
                .child(
                    // The imp: the character in the show's colors, drawn from the theme so it
                    // follows the accent, with the two eyes lit and the two horns over it.
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(1.))
                        .child(
                            div()
                                .flex()
                                .gap(px(3.))
                                .child(div().w(px(2.)).h(px(4.)).bg(theme::danger()))
                                .child(div().w(px(2.)).h(px(4.)).bg(theme::danger())),
                        )
                        .child(
                            div()
                                .w(px(26.))
                                .h(px(24.))
                                .rounded(theme::R_FULL)
                                .bg(theme::danger().opacity(0.85))
                                .flex()
                                .items_center()
                                .justify_center()
                                .gap(px(5.))
                                .child(
                                    div()
                                        .w(px(4.))
                                        .h(px(4.))
                                        .rounded(theme::R_FULL)
                                        .bg(theme::text()),
                                )
                                .child(
                                    div()
                                        .w(px(4.))
                                        .h(px(4.))
                                        .rounded(theme::R_FULL)
                                        .bg(theme::text()),
                                ),
                        ),
                )
                .into_any_element()
        });

    let banner = escalate.then(|| {
        let said = if now < ESCALATE + 1.5 {
            t!("prank.banner").into_owned()
        } else {
            t!("prank.done").into_owned()
        };
        div()
            .absolute()
            .inset_0()
            .when(wash, |d| d.bg(theme::danger().opacity(0.18)))
            .child(
                div()
                    .absolute()
                    .top(px(180.))
                    .left_0()
                    .w_full()
                    .py(theme::s_16())
                    .bg(theme::danger().opacity(0.85))
                    .text_color(theme::text_on_disabled())
                    .text_size(theme::fs_14())
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(said),
            )
            .into_any_element()
    });

    let tear = glitch.then(|| {
        div()
            .absolute()
            .inset_0()
            .bg(theme::signal().opacity(0.10))
            .into_any_element()
    });

    Some(
        div()
            .id("prank")
            .absolute()
            .inset_0()
            .occlude()
            .bg(theme::frame())
            .text_size(theme::fs_12())
            .font_family(theme::mono_font())
            .flex()
            .flex_col()
            .p(theme::s_24())
            .gap(theme::s_16())
            .overflow_hidden()
            .child(
                div()
                    .flex_1()
                    .flex()
                    .gap(theme::s_24())
                    .overflow_hidden()
                    .child(div().flex_1().flex().flex_col().children(rows))
                    .child(panel),
            )
            .child(
                div()
                    .h(px(96.))
                    .flex()
                    .flex_col()
                    .justify_end()
                    .gap(px(2.))
                    .border_t(px(1.))
                    .border_color(theme::line())
                    .pt(theme::s_8())
                    .children(logs),
            )
            .child(div().flex().items_center().justify_between().child(exit))
            .child(hand)
            .child(clock)
            .children(pulled)
            .children(hams)
            .children(banner)
            .children(tear)
            .child(
                // One frame at a time, for as long as the show runs.
                canvas(
                    |_, _, _| (),
                    |_, (), window, _| {
                        if !running() {
                            return;
                        }
                        // Esc three times, quickly, ends it: the show takes every press, so this
                        // is the way out for anyone who does not find the button.
                        window.on_key_event(|event: &gpui::KeyDownEvent, phase, _, cx| {
                            if phase != gpui::DispatchPhase::Bubble
                                || event.is_held
                                || event.keystroke.key.to_string() != "escape"
                            {
                                return;
                            }
                            let now = Instant::now();
                            let mut last = LAST_ESC.lock();
                            let count = match *last {
                                Some(then) if now.duration_since(then).as_millis() < 1500 => {
                                    ESCAPES.fetch_add(1, Ordering::Relaxed) + 1
                                }
                                _ => 1,
                            };
                            ESCAPES.store(count, Ordering::Relaxed);
                            *last = Some(now);
                            drop(last);
                            if count >= 3 {
                                ESCAPES.store(0, Ordering::Relaxed);
                                stop_with(cx);
                            }
                        });
                        crate::redraw::after_this_frame(window);
                    },
                )
                .absolute()
                .size_0(),
            )
            .into_any_element(),
    )
}

/// The counts the panel shows, grouped the way the rest of the app writes them.
fn format_count(count: u64) -> String {
    let digits = count.to_string();
    let mut out = String::new();
    for (ix, ch) in digits.chars().enumerate() {
        if ix > 0 && (digits.len() - ix) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}
