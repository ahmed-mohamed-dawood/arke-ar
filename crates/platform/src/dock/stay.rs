// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! When the dock acts on a change it sees.
//!
//! The dock steps out of the way while a window stands over it and comes back when the pointer
//! reaches it. Both of those are read from the screen, and the screen answers differently from one
//! moment to the next: an auto-hide taskbar slides in and out under the dock, a window maximises or
//! restores, a work area moves by the height of a bar. Acting on the first answer of each tick is
//! what makes a dock blink — visible, gone, visible, gone.
//!
//! So a wanted state has to hold for [`HOLD_MS`] before the dock acts on it. That costs a third of
//! a second on a real change, which nobody sees, and it costs nothing on a flicker, which is the
//! point. Pure: the clock is the caller's, and what is passed in is how long the change has held.

/// How long a wanted state has to hold before the dock acts on it, milliseconds.
pub const HOLD_MS: u64 = 350;

/// What to do with a wanted state, and what is now held: `(act, held)`.
///
/// `held` is the change the dock is waiting on: which state, and how long it has held so far
/// (`elapsed_ms`). A wanted state that is what the dock already shows is no change at all, so
/// nothing is held; a change that differs from the one held starts a new wait at zero. `act` says
/// whether the dock should apply the wanted state now. Pure.
#[must_use]
pub fn settled(
    shown: bool,
    wanted: bool,
    held: Option<(bool, u64)>,
    elapsed_ms: u64,
    hold_ms: u64,
) -> (bool, Option<(bool, u64)>) {
    if wanted == shown {
        return (false, None);
    }
    match held {
        Some((was, _)) if was == wanted => (elapsed_ms >= hold_ms, Some((wanted, elapsed_ms))),
        _ => (false, Some((wanted, 0))),
    }
}

#[cfg(test)]
mod tests {
    use super::{HOLD_MS, settled};

    #[test]
    fn a_change_that_holds_long_enough_is_acted_on() {
        let (act, held) = settled(true, false, None, 0, HOLD_MS);
        assert!(!act, "the first sight of a change only starts the wait");
        assert_eq!(held, Some((false, 0)));
        let (act, held) = settled(true, false, held, 200, HOLD_MS);
        assert!(!act, "too soon");
        assert_eq!(held, Some((false, 200)), "the wait keeps counting");
        let (act, _) = settled(true, false, held, HOLD_MS, HOLD_MS);
        assert!(act, "held long enough");
    }

    #[test]
    fn a_change_that_flips_back_never_acts() {
        // the dock is hidden and wants to show, then wants to hide again
        let (act, held) = settled(false, true, None, 0, HOLD_MS);
        assert!(!act);
        let (act, held) = settled(false, false, held, 100, HOLD_MS);
        assert!(!act, "back to what is shown");
        assert_eq!(held, None);
        let (act, held) = settled(false, true, None, 200, HOLD_MS);
        assert!(!act, "a fresh wait, not the old one");
        assert_eq!(held, Some((true, 0)));
    }

    #[test]
    fn nothing_happens_when_the_wanted_state_is_what_is_shown() {
        assert_eq!(
            settled(true, true, Some((true, 9_000)), 9_000, HOLD_MS),
            (false, None)
        );
        assert_eq!(settled(false, false, None, 0, HOLD_MS), (false, None));
    }

    #[test]
    fn a_wait_that_is_interrupted_starts_over() {
        let (_, held) = settled(true, false, None, 0, HOLD_MS);
        let (act, held) = settled(true, true, held, 900, HOLD_MS);
        assert!(!act);
        assert_eq!(held, None, "the change went away");
    }
}
