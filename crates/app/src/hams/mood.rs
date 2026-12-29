// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! What Hams is doing when nothing is asked of him: the clock decides, and a click interrupts.
//!
//! The drawings say what he can look like; this says which one he shows. It is a plain state
//! machine with no window in it, so the timings can be read (and tested) without starting one.
//!
//! Nothing here asks for a frame: the window ticks, the mood answers with one drawing or one loop,
//! and a mood that has not changed is not drawn again.

use std::time::Duration;

use super::art::{Cycle, Pose};

/// How long nothing has to happen before he starts to drift, then doze, then sleep, then snore.
const BORED_AFTER: Duration = Duration::from_secs(3 * 60);
const DOZE_AFTER: Duration = Duration::from_secs(5 * 60);
const ASLEEP_AFTER: Duration = Duration::from_secs(7 * 60);
const SNORE_AFTER: Duration = Duration::from_secs(15 * 60);
/// The shortest the clock is allowed to sleep: a mood that is already due cannot spin it.
const LEAST: Duration = Duration::from_secs(1);
/// How long a click's reaction lasts before he stands again.
pub(crate) const REACTION: Duration = Duration::from_millis(900);
/// How long waking up lasts: the eyes open, then he stands.
pub(crate) const WAKING: Duration = Duration::from_millis(700);

/// What he is doing with himself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mood {
    /// Standing and breathing.
    Awake,
    /// Nothing has happened for a few minutes.
    Bored,
    /// Nearly asleep.
    Dozing,
    /// Asleep, breathing slowly.
    Asleep,
    /// Asleep long enough to snore.
    Snoring,
    /// Woken by a click, still blinking.
    Waking,
    /// Pleased by a click.
    Pleased,
    /// Woken rudely, and not over it yet.
    Grumpy,
}

/// What he shows: one drawing, or a loop that turns from its own clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    Still(Pose),
    Loop(Cycle),
}

impl Mood {
    /// The mood that follows this one, given how long nothing has happened and how long the
    /// current mood has been held. A reaction always ends; the drift only moves one way.
    pub(crate) fn after(self, quiet: Duration, held: Duration) -> Self {
        match self {
            Self::Waking if held >= WAKING => Self::Awake,
            Self::Pleased | Self::Grumpy if held >= REACTION => Self::Awake,
            Self::Waking | Self::Pleased | Self::Grumpy => self,
            _ if quiet >= SNORE_AFTER => Self::Snoring,
            _ if quiet >= ASLEEP_AFTER => Self::Asleep,
            _ if quiet >= DOZE_AFTER => Self::Dozing,
            _ if quiet >= BORED_AFTER => Self::Bored,
            _ => Self::Awake,
        }
    }

    /// How long until this mood could change on its own: the nearest threshold ahead. One that is
    /// already due gets [`LEAST`], so it cannot spin the clock. The window sleeps exactly this
    /// long, so a mood that cannot change for three minutes costs nothing for three minutes.
    pub(crate) fn next(self, quiet: Duration, held: Duration) -> Duration {
        let left = match self {
            Self::Waking => WAKING.saturating_sub(held),
            Self::Pleased | Self::Grumpy => REACTION.saturating_sub(held),
            _ => [BORED_AFTER, DOZE_AFTER, ASLEEP_AFTER, SNORE_AFTER]
                .into_iter()
                .map(|limit| limit.saturating_sub(quiet))
                .min()
                .unwrap_or(BORED_AFTER),
        };
        if left.is_zero() {
            LEAST
        } else {
            left
        }
    }

    /// The mood a click leaves him in: pleased if he was up, woken if he was drifting, and not
    /// pleased at all if the click woke him out of a sleep.
    pub(crate) fn poked(self) -> Self {
        match self {
            Self::Asleep | Self::Snoring => Self::Grumpy,
            Self::Bored | Self::Dozing | Self::Waking => Self::Waking,
            Self::Awake | Self::Pleased | Self::Grumpy => Self::Pleased,
        }
    }

    /// What he shows in this mood. `moving` is the app's motion setting: with motion turned off a
    /// loop is not turned, and the mood shows the drawing it would have started from.
    pub(crate) fn act(self, moving: bool) -> Act {
        match self {
            Self::Awake if moving => Act::Loop(Cycle::Breathe),
            Self::Awake => Act::Still(Pose::Idle),
            Self::Bored => Act::Still(Pose::Bored),
            Self::Dozing => Act::Still(Pose::Doze),
            Self::Asleep if moving => Act::Loop(Cycle::Sleep),
            Self::Asleep => Act::Still(Pose::Sleep),
            Self::Snoring => Act::Still(Pose::Snore),
            Self::Waking => Act::Still(Pose::Wake),
            Self::Pleased => Act::Still(Pose::Happy),
            Self::Grumpy => Act::Still(Pose::Annoyed),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quiet(secs: u64) -> Duration {
        Duration::from_secs(secs)
    }

    #[test]
    fn a_quiet_minute_keeps_him_awake() {
        assert_eq!(Mood::Awake.after(quiet(60), quiet(60)), Mood::Awake);
    }

    #[test]
    fn the_drift_goes_bored_then_doze_then_sleep_then_snore() {
        assert_eq!(Mood::Awake.after(quiet(3 * 60), quiet(0)), Mood::Bored);
        assert_eq!(Mood::Bored.after(quiet(5 * 60), quiet(0)), Mood::Dozing);
        assert_eq!(Mood::Dozing.after(quiet(7 * 60), quiet(0)), Mood::Asleep);
        assert_eq!(Mood::Asleep.after(quiet(15 * 60), quiet(0)), Mood::Snoring);
        assert_eq!(Mood::Snoring.after(quiet(60 * 60), quiet(0)), Mood::Snoring);
    }

    #[test]
    fn a_click_on_a_waking_ghost_pleases_him() {
        assert_eq!(Mood::Awake.poked(), Mood::Pleased);
        assert_eq!(Mood::Bored.poked(), Mood::Waking);
        assert_eq!(Mood::Asleep.poked(), Mood::Grumpy);
    }

    #[test]
    fn a_reaction_ends_and_he_stands_again() {
        assert_eq!(Mood::Pleased.after(quiet(0), REACTION), Mood::Awake);
        assert_eq!(Mood::Grumpy.after(quiet(0), REACTION), Mood::Awake);
        assert_eq!(Mood::Waking.after(quiet(0), WAKING), Mood::Awake);
        assert_eq!(Mood::Pleased.after(quiet(0), quiet(0)), Mood::Pleased);
    }

    #[test]
    fn a_reaction_holds_against_a_long_quiet() {
        assert_eq!(Mood::Pleased.after(quiet(60 * 60), quiet(0)), Mood::Pleased);
    }

    #[test]
    fn the_clock_sleeps_until_the_next_threshold() {
        assert_eq!(Mood::Awake.next(quiet(0), quiet(0)), BORED_AFTER);
        assert_eq!(Mood::Awake.next(quiet(3 * 60 - 30), quiet(0)), quiet(30));
        assert_eq!(Mood::Pleased.next(quiet(0), quiet(0)), REACTION);
        // A reaction lasts 900 ms: 800 of them gone leave 100.
        assert_eq!(
            Mood::Pleased.next(quiet(0), Duration::from_millis(800)),
            Duration::from_millis(100)
        );
        // a mood that is already due cannot spin the clock
        assert_eq!(Mood::Bored.next(quiet(60 * 60), quiet(0)), LEAST);
    }

    #[test]
    fn without_motion_a_loop_is_one_drawing() {
        assert_eq!(Mood::Awake.act(true), Act::Loop(Cycle::Breathe));
        assert_eq!(Mood::Awake.act(false), Act::Still(Pose::Idle));
        assert_eq!(Mood::Asleep.act(true), Act::Loop(Cycle::Sleep));
        assert_eq!(Mood::Asleep.act(false), Act::Still(Pose::Sleep));
    }
}
