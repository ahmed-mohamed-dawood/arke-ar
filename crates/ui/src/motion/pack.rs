// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The animation packs of the Atheer themes site (`atheer.animations/1`), read and turned into
//! what GPUI can draw.
//!
//! The themes site publishes one catalog, `animations/index.json`, and the app draws from the same
//! file: it is compiled in ([`CATALOG_JSON`]), so a build can never disagree with the page it was
//! built from, and nothing is read from disk at runtime. The numbers live there, not here: the
//! durations, the easing curves and the keyframes of the sixty animations (ten packs of six).
//!
//! What a pack decides is *feel*: how long a window takes to leave, how far it slides, how it
//! fades. Each pack has the six motions a window has: [`Event::Move`] (a file moved), `Delete`,
//! `Copy`, `Maximize`, `Minimize` and `Close`.
//!
//! # What GPUI can and cannot draw
//!
//! GPUI draws no `transform` on an element: a catalog keyframe's `scale` and `rotate` have no
//! counterpart here, and `filter: blur()` has none either. What is drawn is [`Track::opacity`],
//! and [`Track::translate_x`]/[`Track::translate_y`] (as `left`/`top`). So two packs differ in
//! the app by their duration, their curve, their opacity and their distance, not by growing or
//! turning: the page is richer than the app, on purpose, until the renderer itself can transform.
//!
//! # Reduced motion
//!
//! Windows' "Animation effects" (and the app's own switch) reach [`super::enabled`]. Off, the
//! catalog's own fallback is used ([`Package::reduce_motion_fallback`], `fade` for every pack):
//! a short fade, and nothing else. [`track`] returns an identity track then, so a caller
//! that still runs its animation draws the end state at once.

use std::collections::BTreeSet;
use std::sync::{OnceLock, RwLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// The catalog version this build reads. A file that says another is not used.
pub const SCHEMA: &str = "atheer.animations/1";

/// The pack a build starts on: the spring the site calls "Mac", the one the owner asked for.
pub const DEFAULT_PACK: &str = "mac";

/// The pack reduced motion falls back to, if a pack names one this build does not have.
pub const FADE_PACK: &str = "fade";

/// The catalog, compiled in. The themes site writes it; `tools/animations` regenerates it.
pub const CATALOG_JSON: &str = include_str!("../../assets/animations/index.json");

/// A motion a window has, and the id it is known by in the catalog.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Event {
    /// A file moved: it lands in its new place.
    Move,
    /// A file deleted: it leaves.
    Delete,
    /// A file copied: the copy is taken.
    Copy,
    /// The window grew to fill the screen.
    Maximize,
    /// The window went to the taskbar.
    Minimize,
    /// The window closed.
    Close,
}

impl Event {
    /// Every motion, in the order the catalog and the site list them.
    pub const ALL: [Self; 6] = [
        Self::Move,
        Self::Delete,
        Self::Copy,
        Self::Maximize,
        Self::Minimize,
        Self::Close,
    ];

    /// Its id in the catalog (`move`, `delete`, `copy`, `maximize`, `minimize`, `close`).
    pub const fn id(self) -> &'static str {
        match self {
            Self::Move => "move",
            Self::Delete => "delete",
            Self::Copy => "copy",
            Self::Maximize => "maximize",
            Self::Minimize => "minimize",
            Self::Close => "close",
        }
    }
}

// ---------------------------------------------------------------- the catalog

/// `animations/index.json`: every pack, and the motions each one has.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Catalog {
    /// [`SCHEMA`], which the file must name.
    pub schema: String,
    /// The day the site last wrote it.
    #[serde(default)]
    pub updated_at: Option<String>,
    /// How many animations it holds, as the site counted them.
    #[serde(default)]
    pub count: usize,
    /// The packs, in the order the site lists them (the default one first).
    pub packages: Vec<Package>,
}

/// One pack: its name, its own duration and curve, and the six motions it gives them to.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Package {
    /// Its id, the value the setting keeps (`mac`, `silk`, `snap`…).
    pub id: String,
    /// Its Arabic name, as the site shows it.
    pub name_ar: String,
    /// Its English name.
    #[serde(default)]
    pub name_en: String,
    /// One line about what it feels like, in Arabic.
    #[serde(default)]
    pub description: String,
    /// How long its motions take, in milliseconds.
    pub duration_ms: u32,
    /// Its curve, as CSS writes it (`cubic-bezier(.32,.72,0,1)`).
    pub easing: String,
    /// Whether the site marks it on for someone who never chose.
    #[serde(default)]
    pub default_on: bool,
    /// The pack reduced motion uses instead, [`FADE_PACK`] for every pack the site wrote.
    #[serde(default = "fade")]
    pub reduce_motion_fallback: String,
    /// Its motions.
    pub animations: Vec<Animation>,
}

/// `fade`, as the default of [`Package::reduce_motion_fallback`].
fn fade() -> String {
    FADE_PACK.to_owned()
}

/// One motion: its own duration and curve, over its keyframes.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Animation {
    /// Which motion it is ([`Event::id`]).
    pub id: String,
    /// Its Arabic name (`نقل`, `مسح`…).
    pub name_ar: String,
    /// How long it takes, in milliseconds.
    pub duration_ms: u32,
    /// Its curve, as CSS writes it.
    pub easing: String,
    /// Its poses, earliest first, `offset` running 0 to 1.
    pub keyframes: Vec<Keyframe>,
}

/// One pose of a motion.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Keyframe {
    /// Where in the motion it is, 0 (start) to 1 (end).
    pub offset: f32,
    /// The transform there, as CSS writes it: `translateX(-22px) scale(0.96)`.
    #[serde(default)]
    pub transform: String,
    /// The opacity there.
    #[serde(default = "opaque")]
    pub opacity: f32,
    /// The filter there: `blur(6px)`, which GPUI does not draw.
    #[serde(default)]
    pub filter: String,
}

/// `1`, as the default of [`Keyframe::opacity`].
fn opaque() -> f32 {
    1.
}

/// What the motions are of when no catalog could be read: nothing, so every event is the identity.
static EMPTY: OnceLock<Package> = OnceLock::new();

/// The catalog this build carries, read once.
pub fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| match serde_json::from_str::<Catalog>(CATALOG_JSON) {
        Ok(catalog) if catalog.schema == SCHEMA => catalog,
        Ok(catalog) => {
            log::error!(
                "the animation catalog is `{}`, not `{SCHEMA}`: no motion",
                catalog.schema
            );
            empty()
        }
        Err(e) => {
            log::error!("the animation catalog does not read: {e}");
            empty()
        }
    })
}

/// A catalog with no pack, for a build whose file does not read.
fn empty() -> Catalog {
    Catalog {
        schema: SCHEMA.to_owned(),
        updated_at: None,
        count: 0,
        packages: Vec::new(),
    }
}

/// The packs, in the site's order.
pub fn packs() -> &'static [Package] {
    &catalog().packages
}

/// The pack with `id`, if the catalog has one.
pub fn package(id: &str) -> Option<&'static Package> {
    catalog().packages.iter().find(|p| p.id == id)
}

/// The id of the pack the user chose (the default one until they choose).
pub fn selected_id() -> String {
    SELECTED
        .get_or_init(|| RwLock::new(DEFAULT_PACK.to_owned()))
        .read()
        .map(|id| id.clone())
        .unwrap_or_else(|_| DEFAULT_PACK.to_owned())
}

/// Takes `id` as the chosen pack. One the catalog does not have is kept as it is: a catalog that
/// loses a pack, and gets it back, keeps the user's choice.
pub fn set_selected(id: &str) {
    if let Ok(mut chosen) = SELECTED
        .get_or_init(|| RwLock::new(DEFAULT_PACK.to_owned()))
        .write()
    {
        *chosen = id.to_owned();
    }
}

/// The chosen pack's id, shared by every window.
static SELECTED: OnceLock<RwLock<String>> = OnceLock::new();

/// The pack the app draws with: the chosen one, the default one if that is gone, and the fade the
/// catalog names for reduced motion when motion is off.
pub fn effective() -> &'static Package {
    let chosen = package(&selected_id());
    let chosen = chosen.or_else(|| package(DEFAULT_PACK));
    let Some(chosen) = chosen else {
        return EMPTY.get_or_init(|| Package {
            id: DEFAULT_PACK.to_owned(),
            name_ar: String::new(),
            name_en: String::new(),
            description: String::new(),
            duration_ms: 0,
            easing: "linear".to_owned(),
            default_on: true,
            reduce_motion_fallback: FADE_PACK.to_owned(),
            animations: Vec::new(),
        });
    };
    if super::enabled() {
        return chosen;
    }
    package(&chosen.reduce_motion_fallback).unwrap_or(chosen)
}

/// The chosen pack's name for the user: its Arabic one in Arabic, its English one everywhere
/// else (and its id when the site left the English name out).
pub fn label(id: &str, arabic: bool) -> String {
    let Some(pack) = package(id) else {
        return id.to_owned();
    };
    if arabic {
        pack.name_ar.clone()
    } else if pack.name_en.is_empty() {
        pack.id.clone()
    } else {
        pack.name_en.clone()
    }
}

// ---------------------------------------------------------------- the motions

/// The motion `event` of `pack`.
pub fn animation(pack: &'static Package, event: Event) -> Option<&'static Animation> {
    pack.animations.iter().find(|a| a.id == event.id())
}

/// The motion `event` of the pack the app draws with.
pub fn current(event: Event) -> Option<&'static Animation> {
    animation(effective(), event)
}

/// How long `event` takes with the pack the app draws with: the catalog's own duration, or
/// `fallback` when the pack has no such motion.
pub fn duration(event: Event, fallback: Duration) -> Duration {
    match current(event) {
        Some(anim) if anim.duration_ms > 0 => Duration::from_millis(u64::from(anim.duration_ms)),
        _ => fallback,
    }
}

/// How long `event` takes, scaled by `share` and kept between `least` and `most`: the app's own
/// surfaces keep the pace they were tuned to, and a pack bends it rather than replacing it.
pub fn scaled(event: Event, fallback: Duration, share: f32, least: u64, most: u64) -> Duration {
    let base = duration(event, fallback).as_millis() as f32;
    let ms = (base * share).round().clamp(least as f32, most as f32);
    Duration::from_millis(ms as u64)
}

/// The curve `event` takes with the pack the app draws with, or a plain ease-out.
pub fn curve(event: Event) -> CubicBezier {
    current(event)
        .and_then(|anim| CubicBezier::parse(&anim.easing))
        .unwrap_or_else(CubicBezier::ease_out)
}

/// What `event` looks like at `t` (0 to 1, already eased by the caller) with the pack the app
/// draws with: the keyframes alone, no curve of their own. For an element drawn through
/// `with_animation`, whose `t` the pack's curve has already shaped.
pub fn pose(event: Event, t: f32) -> Track {
    if !super::enabled() {
        return Track::identity();
    }
    match current(event) {
        Some(anim) => anim.sample(t),
        None => Track::identity(),
    }
}

/// What `event` looks like at `t` (0 to 1, linear) with the pack the app draws with: the curve is
/// applied here, and the identity comes back when motion is off.
pub fn track(event: Event, t: f32) -> Track {
    if !super::enabled() {
        return Track::identity();
    }
    match current(event) {
        Some(anim) => anim.sample(anim.progress(t)),
        None => Track::identity(),
    }
}

/// The catalog's complaints: an empty list is a catalog this build can draw from.
pub fn problems(catalog: &Catalog) -> Vec<String> {
    catalog.validate()
}

impl Catalog {
    /// Reads a catalog from `json`, refusing another version.
    pub fn parse(json: &str) -> Result<Self, String> {
        let catalog: Self =
            serde_json::from_str(json).map_err(|e| format!("the catalog does not read: {e}"))?;
        if catalog.schema != SCHEMA {
            return Err(format!(
                "the catalog is `{}`, not `{SCHEMA}`",
                catalog.schema
            ));
        }
        Ok(catalog)
    }

    /// Everything wrong with it: a pack or motion repeated, a duration of zero, a curve that does
    /// not read, keyframes that do not run 0 to 1 in order, an opacity outside it.
    pub fn validate(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut ids = BTreeSet::new();
        for pack in &self.packages {
            if !ids.insert(pack.id.clone()) {
                out.push(format!("{}: repeated pack", pack.id));
            }
            if pack.duration_ms == 0 {
                out.push(format!("{}: a duration of zero", pack.id));
            }
            if CubicBezier::parse(&pack.easing).is_none() {
                out.push(format!("{}: `{}` is no curve", pack.id, pack.easing));
            }
            let mut motions = BTreeSet::new();
            for event in Event::ALL {
                if pack.animations.iter().all(|a| a.id != event.id()) {
                    out.push(format!("{}: no {}", pack.id, event.id()));
                }
            }
            for anim in &pack.animations {
                if !motions.insert(anim.id.clone()) {
                    out.push(format!("{}/{}: repeated motion", pack.id, anim.id));
                }
                if anim.duration_ms == 0 {
                    out.push(format!("{}/{}: a duration of zero", pack.id, anim.id));
                }
                if CubicBezier::parse(&anim.easing).is_none() {
                    out.push(format!(
                        "{}/{}: `{}` is no curve",
                        pack.id, anim.id, anim.easing
                    ));
                }
                if anim.keyframes.is_empty() {
                    out.push(format!("{}/{}: no keyframes", pack.id, anim.id));
                    continue;
                }
                let mut last = -1.;
                for keyframe in &anim.keyframes {
                    if !(0. ..=1.).contains(&keyframe.offset) {
                        out.push(format!("{}/{}: an offset outside 0..1", pack.id, anim.id));
                    }
                    if keyframe.offset < last {
                        out.push(format!("{}/{}: offsets out of order", pack.id, anim.id));
                    }
                    last = keyframe.offset;
                    if !(0. ..=1.).contains(&keyframe.opacity) {
                        out.push(format!("{}/{}: an opacity outside 0..1", pack.id, anim.id));
                    }
                }
            }
        }
        out
    }
}

impl Package {
    /// The motion `event` of this pack.
    pub fn motion(&self, event: Event) -> Option<&Animation> {
        self.animations.iter().find(|a| a.id == event.id())
    }
}

impl Animation {
    /// `t` (0 to 1, linear) after this motion's curve.
    pub fn progress(&self, t: f32) -> f32 {
        CubicBezier::parse(&self.easing).map_or(t, |curve| curve.eval(t))
    }

    /// What the motion looks like at `t` (0 to 1, after [`Self::progress`]): between the two
    /// keyframes around it, by its distance in offset.
    pub fn sample(&self, t: f32) -> Track {
        let t = t.clamp(0., 1.);
        if self.keyframes.is_empty() {
            return Track::identity();
        }
        let mut i = 0;
        while i + 1 < self.keyframes.len() && self.keyframes[i + 1].offset < t {
            i += 1;
        }
        let a = &self.keyframes[i];
        let b = self.keyframes.get(i + 1).unwrap_or(a);
        let span = (b.offset - a.offset).max(1e-6);
        let f = ((t - a.offset) / span).clamp(0., 1.);
        let (from, to) = (
            Transform::parse(&a.transform),
            Transform::parse(&b.transform),
        );
        Track {
            translate_x: lerp(from.translate_x, to.translate_x, f),
            translate_y: lerp(from.translate_y, to.translate_y, f),
            scale: lerp(from.scale, to.scale, f),
            rotate_deg: lerp(from.rotate_deg, to.rotate_deg, f),
            opacity: lerp(a.opacity, b.opacity, f),
            blur: lerp(blur_of(&a.filter), blur_of(&b.filter), f),
        }
    }
}

/// The value `f` of the way from `a` to `b`.
fn lerp(a: f32, b: f32, f: f32) -> f32 {
    a + (b - a) * f
}

/// The radius of `blur(6px)`; zero for anything else, which is also what GPUI draws.
fn blur_of(filter: &str) -> f32 {
    filter
        .trim()
        .strip_prefix("blur(")
        .and_then(|s| s.strip_suffix(')'))
        .and_then(|s| s.trim_end_matches("px").parse::<f32>().ok())
        .unwrap_or(0.)
}

// ---------------------------------------------------------------- the values

/// What a motion asks for at one moment: what GPUI can draw of it, plus the two it cannot
/// (`scale`, `rotate_deg`) and the blur it has no filter for, kept so the app can report them and
/// a later renderer can use them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Track {
    /// How far right of its place, in pixels (negative: left).
    pub translate_x: f32,
    /// How far below its place, in pixels (negative: up).
    pub translate_y: f32,
    /// How large against its place, which GPUI does not draw on an element.
    pub scale: f32,
    /// How far turned, in degrees, which GPUI does not draw on an element.
    pub rotate_deg: f32,
    /// How opaque, 0 to 1, which GPUI draws.
    pub opacity: f32,
    /// How blurred, in pixels, which GPUI does not draw.
    pub blur: f32,
}

impl Track {
    /// The pose a thing rests in: where it is, at its size, opaque.
    pub const fn identity() -> Self {
        Self {
            translate_x: 0.,
            translate_y: 0.,
            scale: 1.,
            rotate_deg: 0.,
            opacity: 1.,
            blur: 0.,
        }
    }
}

/// A keyframe's transform, read.
#[derive(Clone, Copy, Debug)]
pub struct Transform {
    /// See [`Track::translate_x`].
    pub translate_x: f32,
    /// See [`Track::translate_y`].
    pub translate_y: f32,
    /// See [`Track::scale`].
    pub scale: f32,
    /// See [`Track::rotate_deg`].
    pub rotate_deg: f32,
}

impl Transform {
    /// The transform that moves nothing.
    pub const fn identity() -> Self {
        Self {
            translate_x: 0.,
            translate_y: 0.,
            scale: 1.,
            rotate_deg: 0.,
        }
    }

    /// Reads `translateX(px)`, `translateY(px)`, `translate(x,y)`, `scale(n)` and `rotate(deg)`,
    /// in any order, as the site writes them. Anything else in the string is passed over.
    pub fn parse(s: &str) -> Self {
        let mut transform = Self::identity();
        let mut rest = s.trim();
        while let Some(open) = rest.find('(') {
            let name = rest[..open].trim();
            let Some(close) = rest[open..].find(')').map(|i| i + open) else {
                break;
            };
            let arg = rest[open + 1..close].trim();
            let number = |value: &str| {
                value
                    .trim()
                    .trim_end_matches("px")
                    .trim_end_matches("deg")
                    .parse::<f32>()
                    .ok()
            };
            match name {
                "translateX" => transform.translate_x = number(arg).unwrap_or(0.),
                "translateY" => transform.translate_y = number(arg).unwrap_or(0.),
                "translate" => {
                    let mut parts = arg.split(',');
                    transform.translate_x = parts.next().and_then(number).unwrap_or(0.);
                    transform.translate_y = parts.next().and_then(number).unwrap_or(0.);
                }
                "scale" => transform.scale = number(arg).unwrap_or(1.),
                "rotate" => transform.rotate_deg = number(arg).unwrap_or(0.),
                _ => {}
            }
            rest = &rest[close + 1..];
        }
        transform
    }
}

// ---------------------------------------------------------------- the curve

/// A `cubic-bezier(x1, y1, x2, y2)` curve, solved for x the way a browser solves it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CubicBezier {
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
}

impl CubicBezier {
    /// Reads `cubic-bezier(…)`, `linear` or `ease`; `None` for anything else.
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        if s == "linear" {
            return Some(Self {
                x1: 0.,
                y1: 0.,
                x2: 1.,
                y2: 1.,
            });
        }
        if s == "ease" {
            return Some(Self {
                x1: 0.25,
                y1: 0.1,
                x2: 0.25,
                y2: 1.,
            });
        }
        let body = s.strip_prefix("cubic-bezier(")?.strip_suffix(')')?;
        let values: Vec<f32> = body
            .split(',')
            .filter_map(|part| part.trim().parse().ok())
            .collect();
        if values.len() != 4 {
            return None;
        }
        Some(Self {
            x1: values[0],
            y1: values[1],
            x2: values[2],
            y2: values[3],
        })
    }

    /// The app's own decelerating curve (quintic), for a pack that names none this build reads.
    pub fn ease_out() -> Self {
        Self {
            x1: 0.22,
            y1: 1.,
            x2: 0.36,
            y2: 1.,
        }
    }

    /// One axis of the curve: `t` along it, from 0 at the start to 1 at the end.
    fn curve(t: f32, a: f32, b: f32) -> f32 {
        let rest = 1. - t;
        3. * rest * rest * t * a + 3. * rest * t * t * b + t * t * t
    }

    /// `y` at `x`: the curve's progress at that part of the motion.
    pub fn eval(&self, x: f32) -> f32 {
        let x = x.clamp(0., 1.);
        let (mut low, mut high) = (0., 1.);
        let mut t = x;
        for _ in 0..18 {
            let at = Self::curve(t, self.x1, self.x2);
            if (at - x).abs() < 1e-4 {
                break;
            }
            if at < x {
                low = t;
            } else {
                high = t;
            }
            t = (low + high) * 0.5;
        }
        Self::curve(t, self.y1, self.y2)
    }
}

/// The pace an app surface takes from the pack: `event`'s duration, held to the pace the app was
/// tuned to (90 to 220 ms, so a long pack never makes a panel feel slow), and its curve.
pub fn pace(event: Event, fallback: Duration) -> (Duration, CubicBezier) {
    // The pack's own length, held between 90 and 420 ms: a pack still reads as itself (snap is
    // quick, cinema is slow), and no surface drags as long as a whole window does. The band is wide
    // on purpose: squeezed into a narrow one, every pack took the same time and the only thing left
    // of it was its name.
    (scaled(event, fallback, 0.9, 90, 420), curve(event))
}

/// The same for a surface with a pace of its own: `share` of the pack's length, between `least` and
/// `most`, and the pack's own curve. A menu opening, a switch turning and a surface leaving are
/// what a person meets all day, so they take the pack's curve too: with only what enters reading
/// the pack, every pack looked like the same animation.
pub fn paced(
    event: Event,
    fallback: Duration,
    share: f32,
    least: u64,
    most: u64,
) -> (Duration, CubicBezier) {
    (scaled(event, fallback, share, least, most), curve(event))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the app can actually draw of a pack: the duration, and where the window is at the
    /// start, the middle and the end. Scale, rotation and blur are not in it — GPUI draws none of
    /// them, so two packs that differ only in those two are one animation to the user.
    fn drawn(pack: &Package, event: Event) -> String {
        let Some(animation) = pack.motion(event) else {
            return String::from("none");
        };
        let at = |t: f32| {
            let track = animation.sample(t);
            format!(
                "{:.1}/{:.1}/{:.2}",
                track.translate_x, track.translate_y, track.opacity
            )
        };
        format!(
            "{}ms {} {} {}",
            animation.duration_ms,
            at(0.),
            at(0.5),
            at(1.)
        )
    }

    /// Every pack moves a window, in its own way. The packs used to differ only in how fast a
    /// window faded — the distance was on `move` alone, and a closing, minimising or maximising
    /// window did the same fade in all ten — so the choice was saved and the motion was the same.
    #[test]
    fn each_pack_moves_a_window_its_own_way() {
        let mut seen: std::collections::HashMap<String, &str> = std::collections::HashMap::new();
        for pack in packs() {
            for event in [
                Event::Move,
                Event::Delete,
                Event::Copy,
                Event::Maximize,
                Event::Minimize,
                Event::Close,
            ] {
                let Some(animation) = pack.motion(event) else {
                    panic!("{} has no {event:?}", pack.id);
                };
                let track = animation.sample(0.);
                let end = animation.sample(1.);
                let moves = track.translate_x.abs() + track.translate_y.abs() > 0.5
                    || end.translate_x.abs() + end.translate_y.abs() > 0.5;
                assert!(moves, "{} {event:?} does not move", pack.id);
            }
            let signature = [
                Event::Move,
                Event::Delete,
                Event::Copy,
                Event::Maximize,
                Event::Minimize,
                Event::Close,
            ]
            .map(|event| drawn(pack, event))
            .join("|");
            if let Some(other) = seen.insert(signature, &pack.id) {
                panic!("{} and {} draw the same motion", other, pack.id);
            }
        }
    }

    /// The pose a keyframe names, as the app would draw it there.
    fn pose(keyframe: &Keyframe) -> Track {
        let transform = Transform::parse(&keyframe.transform);
        Track {
            translate_x: transform.translate_x,
            translate_y: transform.translate_y,
            scale: transform.scale,
            rotate_deg: transform.rotate_deg,
            opacity: keyframe.opacity,
            blur: blur_of(&keyframe.filter),
        }
    }

    /// A motion that enters must not be over before its last keyframe.
    ///
    /// The catalog used to carry the arrival pose on a keyframe at 0.40-0.65 of the timeline and
    /// then hold it to the end, so a 340 ms move was finished in 62 ms and a 420 ms one in 67, and
    /// every pack read as the same animation. The generator that writes this catalog lives outside
    /// this repository, and a regeneration can put those offsets back; this is the line that stops
    /// it, and it is here rather than in the generator because this repository is what ships.
    #[test]
    fn an_entering_motion_does_not_arrive_before_its_last_keyframe() {
        for pack in packs() {
            for event in [Event::Move, Event::Copy, Event::Maximize] {
                let anim = pack.motion(event).expect("every pack has every motion");
                let last = anim.keyframes.last().expect("a last keyframe");
                let end = pose(last);
                for keyframe in anim.keyframes.iter().rev().skip(1) {
                    let earlier = pose(keyframe);
                    let already_there = (earlier.translate_x - end.translate_x).abs() < 1e-3
                        && (earlier.translate_y - end.translate_y).abs() < 1e-3
                        && (earlier.scale - end.scale).abs() < 1e-3
                        && (earlier.opacity - end.opacity).abs() < 1e-3
                        && (earlier.blur - end.blur).abs() < 1e-3;
                    assert!(
                        !already_there,
                        "{}/{}: at offset {} it already sits where it ends and holds to {}; \
                         the motion is over in the first part of its {} ms",
                        pack.id, anim.id, keyframe.offset, last.offset, anim.duration_ms
                    );
                }
            }
        }
    }

    #[test]
    fn the_catalog_this_build_carries_is_whole() {
        let catalog = catalog();
        assert_eq!(catalog.schema, SCHEMA);
        assert_eq!(problems(catalog), Vec::<String>::new());
        assert_eq!(packs().len(), 10);
        assert_eq!(
            packs()
                .iter()
                .map(|pack| pack.animations.len())
                .sum::<usize>(),
            60
        );
        // The default the site marks, and the one the build starts on, are there.
        assert!(package(DEFAULT_PACK).is_some_and(|pack| pack.default_on));
        assert!(package(FADE_PACK).is_some());
    }

    #[test]
    fn every_pack_has_the_six_motions_and_they_run_from_start_to_end() {
        for pack in packs() {
            for event in Event::ALL {
                let anim = pack.motion(event).expect("every pack has every motion");
                assert_eq!(
                    anim.keyframes.first().map(|k| k.offset),
                    Some(0.),
                    "{}",
                    pack.id
                );
                assert_eq!(
                    anim.keyframes.last().map(|k| k.offset),
                    Some(1.),
                    "{}",
                    pack.id
                );
                // The last pose is the one the last keyframe names, whatever it says.
                let last = anim.keyframes.last().expect("a last keyframe");
                let end = anim.sample(1.);
                assert!(
                    (end.opacity - last.opacity).abs() < 1e-3,
                    "{}/{}",
                    pack.id,
                    anim.id
                );
                assert!(
                    (end.translate_x - Transform::parse(&last.transform).translate_x).abs() < 1e-3
                );
                assert!(
                    (end.translate_y - Transform::parse(&last.transform).translate_y).abs() < 1e-3
                );
            }
        }
    }

    #[test]
    fn a_transform_reads_as_the_site_writes_it() {
        let t = Transform::parse("translateX(-22px) scale(0.96)");
        assert_eq!((t.translate_x, t.scale), (-22., 0.96));
        let t = Transform::parse("translate(12px,-6px) rotate(-2deg)");
        assert_eq!(
            (t.translate_x, t.translate_y, t.rotate_deg),
            (12., -6., -2.)
        );
        let t = Transform::parse("translate(0,0) scale(0.985)");
        assert_eq!((t.translate_x, t.translate_y, t.scale), (0., 0., 0.985));
    }

    #[test]
    fn a_curve_starts_at_nothing_ends_at_one_and_springs_early() {
        let mac = CubicBezier::parse("cubic-bezier(.32,.72,0,1)").expect("a curve");
        assert!(mac.eval(0.).abs() < 1e-3);
        assert!((mac.eval(1.) - 1.).abs() < 1e-3);
        // The spring lands most of the way in its first half.
        assert!(mac.eval(0.5) > 0.6);
        assert!(CubicBezier::parse("wobble").is_none());
    }

    #[test]
    fn a_motion_between_two_keyframes_gives_what_lies_between() {
        let anim = Animation {
            id: "move".to_owned(),
            name_ar: "نقل".to_owned(),
            duration_ms: 340,
            easing: "linear".to_owned(),
            keyframes: vec![
                Keyframe {
                    offset: 0.,
                    transform: "translateX(-22px) scale(0.96)".to_owned(),
                    opacity: 0.35,
                    filter: "blur(6px)".to_owned(),
                },
                Keyframe {
                    offset: 1.,
                    transform: "translateX(0px) scale(1)".to_owned(),
                    opacity: 1.,
                    filter: "blur(0px)".to_owned(),
                },
            ],
        };
        let half = anim.sample(0.5);
        assert!(half.translate_x < 0. && half.translate_x > -22.);
        assert!(half.opacity > 0.35 && half.opacity < 1.);
        assert!(half.blur > 0. && half.blur < 6.);
    }

    #[test]
    fn a_broken_catalog_is_refused() {
        assert!(Catalog::parse("{}").is_err());
        assert!(Catalog::parse(r#"{"schema":"atheer.animations/2","packages":[]}"#).is_err());
        let empty = Catalog::parse(r#"{"schema":"atheer.animations/1","packages":[]}"#)
            .expect("an empty catalog reads");
        assert!(empty.validate().is_empty());
    }
}
