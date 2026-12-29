// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Hams drawn: 60 poses and 11 loops, in his palette and in the hidden one.
//!
//! The drawings are the vectors in `assets/hams/pose` and `assets/hams/cycle`, one file each, the
//! same character throughout. They are drawn at exactly the pixels they take, the way file icons
//! are (`crate::file_icons`): GPUI's own SVG images are drawn bigger and shrunk, and a 48 px
//! character loses its edges that way. A drawing is read once per pose, palette and size, and kept.
//!
//! The hidden palette is not a second set of files: `shadow` swaps every colour of the drawing for
//! the dark purple one when it is first drawn, so any pose can go purple.
//!
//! Nothing here asks for a frame by itself. A loop is a pose chosen by the clock (`Cycle::at`); the
//! caller decides when to ask again.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AnyElement, App, Global, Pixels, RenderImage, SvgRenderer, SvgSize, Window, img, prelude::*,
    size,
};

/// A pose: what he is doing with his body and his face.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Pose {
    Idle,
    LookR,
    LookL,
    LookUp,
    LookDown,
    SwayR,
    SwayL,
    Settle,
    Crouch,
    Launch,
    FlyR,
    FlyL,
    FlyUp,
    Dive,
    Brake,
    Land,
    Skid,
    Happy,
    Laugh,
    Love,
    Shy,
    Excited,
    Sad,
    Cry,
    Angry,
    Grumpy,
    Annoyed,
    Furious,
    Bored,
    Doze,
    Sleep,
    Wake,
    Stretch,
    Think,
    Hmm,
    Idea,
    Confused,
    Search,
    Work,
    PointR,
    PointL,
    PointUp,
    Wave,
    Nod,
    Shake,
    Shrug,
    Success,
    Error,
    Warn,
    Loading,
    Oops,
    Sly,
    Peek,
    Vanish,
    Blink,
    Proud,
    Relieved,
    Snore,
    Read,
    Listen,
}

/// A loop: drawings that follow one another and close on themselves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Cycle {
    Breathe,
    Think,
    Loading,
    Sleep,
    Walk,
    Celebrate,
    Wait,
    Search,
    Write,
    Drag,
    Warn,
}

impl Cycle {
    /// How many drawings the loop has.
    pub(crate) fn drawings(self) -> u8 {
        frames(self).len() as u8
    }

    /// How long one turn of the loop takes.
    pub(crate) const fn period(self) -> Duration {
        match self {
            Cycle::Breathe => Duration::from_millis(4000),
            Cycle::Think => Duration::from_millis(3000),
            Cycle::Loading => Duration::from_millis(1200),
            Cycle::Sleep => Duration::from_millis(4000),
            Cycle::Walk => Duration::from_millis(800),
            Cycle::Celebrate => Duration::from_millis(1000),
            Cycle::Wait => Duration::from_millis(5000),
            Cycle::Search => Duration::from_millis(1600),
            Cycle::Write => Duration::from_millis(900),
            Cycle::Drag => Duration::from_millis(800),
            Cycle::Warn => Duration::from_millis(1200),
        }
    }

    /// The drawing that is showing `since` the loop started.
    pub(crate) fn at(self, since: Duration) -> u8 {
        let period = self.period().as_millis().max(1);
        let at = since.as_millis() % period;
        let step = (period / u128::from(self.drawings())).max(1);
        (at / step).min(u128::from(self.drawings() - 1)) as u8
    }
}

/// Which palette he is drawn in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Palette {
    /// Hams as he always is: the pale body with the lilac rim.
    Light,
    /// The hidden one: dark purple with red horns.
    Shadow,
}

impl Palette {
    /// The palette `hidden` asks for.
    pub(crate) const fn of(hidden: bool) -> Self {
        if hidden { Self::Shadow } else { Self::Light }
    }
}

/// The colours the drawings use, and the hidden palette's colour for each. Every colour a
/// drawing has is here: a colour that is missing is one that is left as it is, and a light
/// body would come out half light.
const DARKER: [(&str, &str); 28] = [
    ("#FBF7FF", "#9B63C0"),
    ("#EADFFB", "#7B3FA0"),
    ("#C9B6F0", "#5A2578"),
    ("#9A83D2", "#3A1250"),
    ("#B39BE8", "#6E3392"),
    ("#B49BE8", "#6E3392"),
    ("#8A72C4", "#4A1B66"),
    ("#8C74C8", "#4A1B66"),
    ("#5E4A96", "#240A34"),
    ("#5A4A8E", "#240A34"),
    ("#6E5CB4", "#2E0E42"),
    ("#3A2E5C", "#2A0B3A"),
    ("#3A2C58", "#2A0B3C"),
    ("#2A2340", "#0B0210"),
    ("#E4D6FF", "#A64FE0"),
    ("#B49CF0", "#5A1E8A"),
    ("#D9CBF7", "#8E5CBE"),
    ("#B7A2EC", "#4A1B66"),
    ("#F3ECFF", "#D9BCF2"),
    ("#F3EEFF", "#D9BCF2"),
    ("#F3C9FF", "#C25A76"),
    ("#B79BF0", "#D22B3A"),
    ("#C98FB8", "#D9A8CE"),
    ("#BFE0FF", "#A8D4FF"),
    ("#5FBF7F", "#57D48C"),
    ("#E0533F", "#FF6B57"),
    ("#E86FA8", "#FF8FC4"),
    ("#FFFFFF", "#FFFFFF"),
];

/// `drawn` with the hidden palette's colours.
fn shadow(drawn: &str) -> String {
    let mut out = String::with_capacity(drawn.len());
    let mut rest = drawn;
    while let Some(hash) = rest.find('#') {
        out.push_str(&rest[..hash]);
        match rest.get(hash..hash + 7).and_then(dark_of) {
            Some(dark) => {
                out.push_str(dark);
                rest = &rest[hash + 7..];
            }
            None => {
                out.push('#');
                rest = &rest[hash + 1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The hidden palette's colour for `colour`, when the drawing has one.
fn dark_of(colour: &str) -> Option<&'static str> {
    DARKER
        .iter()
        .find(|(light, _)| light.eq_ignore_ascii_case(colour))
        .map(|(_, dark)| *dark)
}

/// The drawing of a pose, in the light palette (the hidden one is `shadow` of it).
fn pose_svg(pose: Pose) -> &'static str {
    match pose {
        Pose::Idle => include_str!("../../assets/hams/pose/idle.svg"),
        Pose::LookR => include_str!("../../assets/hams/pose/look-r.svg"),
        Pose::LookL => include_str!("../../assets/hams/pose/look-l.svg"),
        Pose::LookUp => include_str!("../../assets/hams/pose/look-up.svg"),
        Pose::LookDown => include_str!("../../assets/hams/pose/look-down.svg"),
        Pose::SwayR => include_str!("../../assets/hams/pose/sway-r.svg"),
        Pose::SwayL => include_str!("../../assets/hams/pose/sway-l.svg"),
        Pose::Settle => include_str!("../../assets/hams/pose/settle.svg"),
        Pose::Crouch => include_str!("../../assets/hams/pose/crouch.svg"),
        Pose::Launch => include_str!("../../assets/hams/pose/launch.svg"),
        Pose::FlyR => include_str!("../../assets/hams/pose/fly-r.svg"),
        Pose::FlyL => include_str!("../../assets/hams/pose/fly-l.svg"),
        Pose::FlyUp => include_str!("../../assets/hams/pose/fly-up.svg"),
        Pose::Dive => include_str!("../../assets/hams/pose/dive.svg"),
        Pose::Brake => include_str!("../../assets/hams/pose/brake.svg"),
        Pose::Land => include_str!("../../assets/hams/pose/land.svg"),
        Pose::Skid => include_str!("../../assets/hams/pose/skid.svg"),
        Pose::Happy => include_str!("../../assets/hams/pose/happy.svg"),
        Pose::Laugh => include_str!("../../assets/hams/pose/laugh.svg"),
        Pose::Love => include_str!("../../assets/hams/pose/love.svg"),
        Pose::Shy => include_str!("../../assets/hams/pose/shy.svg"),
        Pose::Excited => include_str!("../../assets/hams/pose/excited.svg"),
        Pose::Sad => include_str!("../../assets/hams/pose/sad.svg"),
        Pose::Cry => include_str!("../../assets/hams/pose/cry.svg"),
        Pose::Angry => include_str!("../../assets/hams/pose/angry.svg"),
        Pose::Grumpy => include_str!("../../assets/hams/pose/grumpy.svg"),
        Pose::Annoyed => include_str!("../../assets/hams/pose/annoyed.svg"),
        Pose::Furious => include_str!("../../assets/hams/pose/furious.svg"),
        Pose::Bored => include_str!("../../assets/hams/pose/bored.svg"),
        Pose::Doze => include_str!("../../assets/hams/pose/doze.svg"),
        Pose::Sleep => include_str!("../../assets/hams/pose/sleep.svg"),
        Pose::Wake => include_str!("../../assets/hams/pose/wake.svg"),
        Pose::Stretch => include_str!("../../assets/hams/pose/stretch.svg"),
        Pose::Think => include_str!("../../assets/hams/pose/think.svg"),
        Pose::Hmm => include_str!("../../assets/hams/pose/hmm.svg"),
        Pose::Idea => include_str!("../../assets/hams/pose/idea.svg"),
        Pose::Confused => include_str!("../../assets/hams/pose/confused.svg"),
        Pose::Search => include_str!("../../assets/hams/pose/search.svg"),
        Pose::Work => include_str!("../../assets/hams/pose/work.svg"),
        Pose::PointR => include_str!("../../assets/hams/pose/point-r.svg"),
        Pose::PointL => include_str!("../../assets/hams/pose/point-l.svg"),
        Pose::PointUp => include_str!("../../assets/hams/pose/point-up.svg"),
        Pose::Wave => include_str!("../../assets/hams/pose/wave.svg"),
        Pose::Nod => include_str!("../../assets/hams/pose/nod.svg"),
        Pose::Shake => include_str!("../../assets/hams/pose/shake.svg"),
        Pose::Shrug => include_str!("../../assets/hams/pose/shrug.svg"),
        Pose::Success => include_str!("../../assets/hams/pose/success.svg"),
        Pose::Error => include_str!("../../assets/hams/pose/error.svg"),
        Pose::Warn => include_str!("../../assets/hams/pose/warn.svg"),
        Pose::Loading => include_str!("../../assets/hams/pose/loading.svg"),
        Pose::Oops => include_str!("../../assets/hams/pose/oops.svg"),
        Pose::Sly => include_str!("../../assets/hams/pose/sly.svg"),
        Pose::Peek => include_str!("../../assets/hams/pose/peek.svg"),
        Pose::Vanish => include_str!("../../assets/hams/pose/vanish.svg"),
        Pose::Blink => include_str!("../../assets/hams/pose/blink.svg"),
        Pose::Proud => include_str!("../../assets/hams/pose/proud.svg"),
        Pose::Relieved => include_str!("../../assets/hams/pose/relieved.svg"),
        Pose::Snore => include_str!("../../assets/hams/pose/snore.svg"),
        Pose::Read => include_str!("../../assets/hams/pose/read.svg"),
        Pose::Listen => include_str!("../../assets/hams/pose/listen.svg"),
    }
}

/// The drawings of a loop, in the order they turn.
fn frames(cycle: Cycle) -> &'static [&'static str] {
    match cycle {
        Cycle::Breathe => &[
            include_str!("../../assets/hams/cycle/breathe-00.svg"),
            include_str!("../../assets/hams/cycle/breathe-01.svg"),
            include_str!("../../assets/hams/cycle/breathe-02.svg"),
            include_str!("../../assets/hams/cycle/breathe-03.svg"),
            include_str!("../../assets/hams/cycle/breathe-04.svg"),
            include_str!("../../assets/hams/cycle/breathe-05.svg"),
            include_str!("../../assets/hams/cycle/breathe-06.svg"),
            include_str!("../../assets/hams/cycle/breathe-07.svg"),
        ],
        Cycle::Think => &[
            include_str!("../../assets/hams/cycle/think-00.svg"),
            include_str!("../../assets/hams/cycle/think-01.svg"),
            include_str!("../../assets/hams/cycle/think-02.svg"),
            include_str!("../../assets/hams/cycle/think-03.svg"),
            include_str!("../../assets/hams/cycle/think-04.svg"),
            include_str!("../../assets/hams/cycle/think-05.svg"),
        ],
        Cycle::Loading => &[
            include_str!("../../assets/hams/cycle/loading-00.svg"),
            include_str!("../../assets/hams/cycle/loading-01.svg"),
            include_str!("../../assets/hams/cycle/loading-02.svg"),
            include_str!("../../assets/hams/cycle/loading-03.svg"),
            include_str!("../../assets/hams/cycle/loading-04.svg"),
            include_str!("../../assets/hams/cycle/loading-05.svg"),
        ],
        Cycle::Sleep => &[
            include_str!("../../assets/hams/cycle/sleep-00.svg"),
            include_str!("../../assets/hams/cycle/sleep-01.svg"),
            include_str!("../../assets/hams/cycle/sleep-02.svg"),
            include_str!("../../assets/hams/cycle/sleep-03.svg"),
            include_str!("../../assets/hams/cycle/sleep-04.svg"),
            include_str!("../../assets/hams/cycle/sleep-05.svg"),
        ],
        Cycle::Walk => &[
            include_str!("../../assets/hams/cycle/walk-00.svg"),
            include_str!("../../assets/hams/cycle/walk-01.svg"),
            include_str!("../../assets/hams/cycle/walk-02.svg"),
            include_str!("../../assets/hams/cycle/walk-03.svg"),
            include_str!("../../assets/hams/cycle/walk-04.svg"),
            include_str!("../../assets/hams/cycle/walk-05.svg"),
            include_str!("../../assets/hams/cycle/walk-06.svg"),
            include_str!("../../assets/hams/cycle/walk-07.svg"),
        ],
        Cycle::Celebrate => &[
            include_str!("../../assets/hams/cycle/celebrate-00.svg"),
            include_str!("../../assets/hams/cycle/celebrate-01.svg"),
            include_str!("../../assets/hams/cycle/celebrate-02.svg"),
            include_str!("../../assets/hams/cycle/celebrate-03.svg"),
            include_str!("../../assets/hams/cycle/celebrate-04.svg"),
            include_str!("../../assets/hams/cycle/celebrate-05.svg"),
        ],
        Cycle::Wait => &[
            include_str!("../../assets/hams/cycle/wait-00.svg"),
            include_str!("../../assets/hams/cycle/wait-01.svg"),
            include_str!("../../assets/hams/cycle/wait-02.svg"),
            include_str!("../../assets/hams/cycle/wait-03.svg"),
            include_str!("../../assets/hams/cycle/wait-04.svg"),
            include_str!("../../assets/hams/cycle/wait-05.svg"),
        ],
        Cycle::Search => &[
            include_str!("../../assets/hams/cycle/search-00.svg"),
            include_str!("../../assets/hams/cycle/search-01.svg"),
            include_str!("../../assets/hams/cycle/search-02.svg"),
            include_str!("../../assets/hams/cycle/search-03.svg"),
            include_str!("../../assets/hams/cycle/search-04.svg"),
            include_str!("../../assets/hams/cycle/search-05.svg"),
        ],
        Cycle::Write => &[
            include_str!("../../assets/hams/cycle/write-00.svg"),
            include_str!("../../assets/hams/cycle/write-01.svg"),
            include_str!("../../assets/hams/cycle/write-02.svg"),
            include_str!("../../assets/hams/cycle/write-03.svg"),
            include_str!("../../assets/hams/cycle/write-04.svg"),
            include_str!("../../assets/hams/cycle/write-05.svg"),
        ],
        Cycle::Drag => &[
            include_str!("../../assets/hams/cycle/drag-00.svg"),
            include_str!("../../assets/hams/cycle/drag-01.svg"),
            include_str!("../../assets/hams/cycle/drag-02.svg"),
            include_str!("../../assets/hams/cycle/drag-03.svg"),
            include_str!("../../assets/hams/cycle/drag-04.svg"),
            include_str!("../../assets/hams/cycle/drag-05.svg"),
        ],
        Cycle::Warn => &[
            include_str!("../../assets/hams/cycle/warn-00.svg"),
            include_str!("../../assets/hams/cycle/warn-01.svg"),
            include_str!("../../assets/hams/cycle/warn-02.svg"),
            include_str!("../../assets/hams/cycle/warn-03.svg"),
            include_str!("../../assets/hams/cycle/warn-04.svg"),
            include_str!("../../assets/hams/cycle/warn-05.svg"),
        ],
    }
}

/// The drawing of one step of a loop, in the light palette. A step past the last drawing is
/// the last drawing: the clock decides the step, and it is clamped rather than left blank.
fn cycle_svg(cycle: Cycle, step: u8) -> &'static str {
    let drawn = frames(cycle);
    drawn[usize::from(step).min(drawn.len() - 1)]
}

/// A drawing, its palette and the side in pixels it was drawn at.
type Key = (u16, u8, i32);

#[derive(Default)]
struct Drawn(HashMap<Key, Arc<RenderImage>>);

impl Global for Drawn {}

/// How many drawings are kept: a few dozen poses at a few sizes, both palettes.
const KEPT: usize = 512;

/// Hams in `pose`, `palette`, `side` wide.
pub(crate) fn still(pose: Pose, palette: Palette, side: Pixels) -> AnyElement {
    picture(index(pose), 0, pose_svg(pose), palette, side)
}

/// Hams in `cycle`, `since` the loop started.
pub(crate) fn looping(
    cycle: Cycle,
    since: Duration,
    palette: Palette,
    side: Pixels,
) -> AnyElement {
    let step = cycle.at(since);
    picture(1_000 + index_cycle(cycle), step, cycle_svg(cycle, step), palette, side)
}

/// What he is drawn as, for the box it covers: one drawing, or a loop whose drawings share one
/// box.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum What {
    Pose(Pose),
    Cycle(Cycle),
}

/// The box a drawing's own pixels take, in the picture's device pixels: the character, without
/// the room the square he is drawn in leaves around him. His window is only as big as this box,
/// so a click beside him is not a click on him and nothing of him is cut off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Ink {
    pub(crate) left: i32,
    pub(crate) top: i32,
    pub(crate) right: i32,
    pub(crate) bottom: i32,
}

impl Ink {
    /// The box around the pixels that are not transparent, read from the picture itself.
    fn of(image: &RenderImage) -> Option<Self> {
        let size = image.size(0);
        let (width, height) = (size.width.0, size.height.0);
        if width <= 0 || height <= 0 {
            return None;
        }
        let bytes = image.as_bytes(0)?;
        let (w, h) = (width as usize, height as usize);
        if bytes.len() < w * h * 4 {
            return None;
        }
        let (mut left, mut top, mut right, mut bottom) = (w, h, 0, 0);
        for (i, pixel) in bytes.as_chunks::<4>().0.iter().enumerate().take(w * h) {
            if pixel[3] == 0 {
                continue;
            }
            let (x, y) = (i % w, i / w);
            left = left.min(x);
            top = top.min(y);
            right = right.max(x);
            bottom = bottom.max(y);
        }
        if right < left || bottom < top {
            return None;
        }
        Some(Self {
            left: left as i32,
            top: top as i32,
            right: right as i32 + 1,
            bottom: bottom as i32 + 1,
        })
    }

    /// The box holding both.
    fn union(self, other: Self) -> Self {
        Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }
}

/// The boxes already worked out, by drawing, step and size.
#[derive(Default)]
struct Inked(HashMap<Key, Option<Ink>>);

impl Global for Inked {}

/// The box `what` covers when it is drawn `px` pixels wide, in that picture's own pixels. The
/// drawing is rendered once for the answer and the box kept: a loop is the box of all of its
/// drawings together, so his window does not change size with every frame of it.
pub(crate) fn ink(what: What, palette: Palette, px: i32, cx: &mut App) -> Option<Ink> {
    let px = px.max(1);
    let key = match what {
        What::Pose(pose) => (index(pose), 0, px),
        // A step past the last drawing is the last drawing, so `255` is a box no step of a loop
        // asks for and the union below is kept under it.
        What::Cycle(cycle) => (1_000 + index_cycle(cycle), u8::MAX, px),
    };
    if let Some(kept) = cx.default_global::<Inked>().0.get(&key) {
        return *kept;
    }
    let hidden = palette == Palette::Shadow;
    let renderer = cx.svg_renderer();
    let boxed = match what {
        What::Pose(pose) => ink_of(pose_svg(pose), hidden, px, &renderer),
        What::Cycle(cycle) => {
            let mut boxed: Option<Ink> = None;
            for drawing in frames(cycle) {
                if let Some(ink) = ink_of(drawing, hidden, px, &renderer) {
                    boxed = Some(boxed.map_or(ink, |kept| kept.union(ink)));
                }
            }
            boxed
        }
    };
    cx.default_global::<Inked>().0.insert(key, boxed);
    boxed
}

/// The box one drawing covers at `px`, rendered for the answer and dropped.
fn ink_of(drawing: &str, hidden: bool, px: i32, renderer: &SvgRenderer) -> Option<Ink> {
    let image = render(drawing, hidden, px, renderer)?;
    Ink::of(&image)
}

fn picture(
    key: u16,
    step: u8,
    drawing: &'static str,
    palette: Palette,
    side: Pixels,
) -> AnyElement {
    let hidden = palette == Palette::Shadow;
    img(move |window: &mut Window, cx: &mut App| {
        let px = (f32::from(side) * window.scale_factor()).round().max(1.) as i32;
        drawn((key, step, px), drawing, hidden, window, cx).map(Ok)
    })
    .size(side)
    .flex_none()
    .into_any_element()
}

fn render(
    drawing: &str,
    hidden: bool,
    px: i32,
    renderer: &SvgRenderer,
) -> Option<Arc<RenderImage>> {
    let text = if hidden { shadow(drawing) } else { drawing.to_owned() };
    let side = gpui::DevicePixels(px);
    renderer
        .parse_svg(text.as_bytes())
        .and_then(|svg| renderer.render_parsed(&svg, SvgSize::ExactSize(size(side, side))))
        .inspect_err(|err| log::warn!("hams drawing: {err}"))
        .ok()
}

fn drawn(
    key: Key,
    drawing: &'static str,
    hidden: bool,
    window: &mut Window,
    cx: &mut App,
) -> Option<Arc<RenderImage>> {
    if let Some(image) = cx.default_global::<Drawn>().0.get(&key) {
        return Some(Arc::clone(image));
    }
    let image = render(drawing, hidden, key.2, &cx.svg_renderer())?;
    let kept = &mut cx.default_global::<Drawn>().0;
    if kept.len() >= KEPT {
        let old = std::mem::take(kept);
        for (_, image) in old {
            cx.drop_image(image, Some(window));
        }
    }
    cx.default_global::<Drawn>().0.insert(key, Arc::clone(&image));
    Some(image)
}

/// A pose's place in the list, for the drawing's key.
const fn index(pose: Pose) -> u16 {
    match pose {
        Pose::Idle => 0,
        Pose::LookR => 1,
        Pose::LookL => 2,
        Pose::LookUp => 3,
        Pose::LookDown => 4,
        Pose::SwayR => 5,
        Pose::SwayL => 6,
        Pose::Settle => 7,
        Pose::Crouch => 8,
        Pose::Launch => 9,
        Pose::FlyR => 10,
        Pose::FlyL => 11,
        Pose::FlyUp => 12,
        Pose::Dive => 13,
        Pose::Brake => 14,
        Pose::Land => 15,
        Pose::Skid => 16,
        Pose::Happy => 17,
        Pose::Laugh => 18,
        Pose::Love => 19,
        Pose::Shy => 20,
        Pose::Excited => 21,
        Pose::Sad => 22,
        Pose::Cry => 23,
        Pose::Angry => 24,
        Pose::Grumpy => 25,
        Pose::Annoyed => 26,
        Pose::Furious => 27,
        Pose::Bored => 28,
        Pose::Doze => 29,
        Pose::Sleep => 30,
        Pose::Wake => 31,
        Pose::Stretch => 32,
        Pose::Think => 33,
        Pose::Hmm => 34,
        Pose::Idea => 35,
        Pose::Confused => 36,
        Pose::Search => 37,
        Pose::Work => 38,
        Pose::PointR => 39,
        Pose::PointL => 40,
        Pose::PointUp => 41,
        Pose::Wave => 42,
        Pose::Nod => 43,
        Pose::Shake => 44,
        Pose::Shrug => 45,
        Pose::Success => 46,
        Pose::Error => 47,
        Pose::Warn => 48,
        Pose::Loading => 49,
        Pose::Oops => 50,
        Pose::Sly => 51,
        Pose::Peek => 52,
        Pose::Vanish => 53,
        Pose::Blink => 54,
        Pose::Proud => 55,
        Pose::Relieved => 56,
        Pose::Snore => 57,
        Pose::Read => 58,
        Pose::Listen => 59,
    }
}

/// A loop's place in the list, for the drawing's key.
const fn index_cycle(cycle: Cycle) -> u16 {
    match cycle {
        Cycle::Breathe => 0,
        Cycle::Think => 1,
        Cycle::Loading => 2,
        Cycle::Sleep => 3,
        Cycle::Walk => 4,
        Cycle::Celebrate => 5,
        Cycle::Wait => 6,
        Cycle::Search => 7,
        Cycle::Write => 8,
        Cycle::Drag => 9,
        Cycle::Warn => 10,
    }
}
