// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! One request at a time, inside the minute's budget, with the server's own waiting time honoured.
//!
//! The spec asks for a sliding window and single-flight together, and for the function-calling
//! rounds to be counted in the same budget — every round is a request. When the server answers
//! `429` it also says how long to wait, in a header or in the body; that wait becomes a countdown
//! the panel can show, with a cancel button that gives up on the request instead of retrying.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// The window the budget is counted over.
pub const WINDOW: Duration = Duration::from_secs(60);

/// What asking for permission to send came back with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// Send it.
    Go,
    /// A request is already in the air: single-flight means the second one waits.
    Busy,
    /// Too many in the window, or the server asked for a pause. Wait this long.
    Wait(Duration),
}

/// The limiter. `now` is passed in rather than read, so a test can walk a clock forward.
#[derive(Debug)]
pub struct Limiter {
    rpm: u32,
    /// When each request in the window went out.
    hits: VecDeque<Instant>,
    /// Whether a request is in the air.
    in_flight: bool,
    /// Set by a `429`: nothing goes out before this.
    cooldown_until: Option<Instant>,
}

impl Limiter {
    /// A limiter that allows `rpm` requests a minute.
    pub fn new(rpm: u32) -> Self {
        Self {
            rpm: rpm.max(1),
            hits: VecDeque::new(),
            in_flight: false,
            cooldown_until: None,
        }
    }

    /// Changes the budget, keeping what has already been spent.
    pub fn set_rpm(&mut self, rpm: u32) {
        self.rpm = rpm.max(1);
    }

    /// The budget in force.
    pub fn rpm(&self) -> u32 {
        self.rpm
    }

    /// How many requests went out in the last minute.
    pub fn hits(&mut self, now: Instant) -> usize {
        self.forget(now);
        self.hits.len()
    }

    fn forget(&mut self, now: Instant) {
        while let Some(at) = self.hits.front() {
            if now.duration_since(*at) >= WINDOW {
                self.hits.pop_front();
            } else {
                break;
            }
        }
    }

    /// Asks to send. `Go` must be followed by exactly one [`Limiter::release`], however the
    /// request ends.
    pub fn try_acquire(&mut self, now: Instant) -> Slot {
        if let Some(until) = self.cooldown_until {
            if now < until {
                return Slot::Wait(until.duration_since(now));
            }
            self.cooldown_until = None;
        }
        if self.in_flight {
            return Slot::Busy;
        }
        self.forget(now);
        if self.hits.len() >= self.rpm as usize {
            // The window frees up when its oldest request falls out of it.
            let oldest = self.hits.front().copied().unwrap_or(now);
            let wait = WINDOW.saturating_sub(now.duration_since(oldest));
            return Slot::Wait(wait.max(Duration::from_secs(1)));
        }
        self.hits.push_back(now);
        self.in_flight = true;
        Slot::Go
    }

    /// The request is over, whatever it said.
    pub fn release(&mut self) {
        self.in_flight = false;
    }

    /// The server asked for a pause (`429`).
    pub fn cooldown(&mut self, now: Instant, wait: Duration) {
        let until = now + wait;
        self.cooldown_until = Some(match self.cooldown_until {
            Some(had) if had > until => had,
            _ => until,
        });
    }

    /// The user pressed cancel on the countdown.
    pub fn cancel_cooldown(&mut self) {
        self.cooldown_until = None;
    }

    /// What is left of a pause, for the countdown.
    pub fn waiting(&self, now: Instant) -> Option<Duration> {
        self.cooldown_until
            .filter(|until| *until > now)
            .map(|until| until.duration_since(now))
    }
}

/// Whether a 429 is the day's allowance rather than the minute's. Google's own words say so when
/// the quota is a daily one ("per day", `GenerateRequestsPerDayPerProjectPerModel`), and a wait
/// measured in hours can only be a daily reset: a per-minute window is under a minute.
pub fn is_daily(body: &str, wait: Option<Duration>) -> bool {
    let lower = body.to_lowercase();
    if [
        "per day",
        "perday",
        "daily",
        "requests per day",
        "free_tier_requests",
        "per_day",
    ]
    .iter()
    .any(|word| lower.contains(word))
    {
        return true;
    }
    wait.is_some_and(|wait| wait >= Duration::from_secs(3600))
}

/// How long the server wants the client to wait: its header if it sent one, else the delay in its
/// JSON, else the sentence it wrote in the message. `None` when it didn't say.
pub fn retry_after(header: Option<&str>, body: &str) -> Option<Duration> {
    if let Some(header) = header
        && let Ok(seconds) = header.trim().parse::<u64>()
    {
        return Some(Duration::from_secs(seconds));
    }
    let value: serde_json::Value = serde_json::from_str(body).ok()?;
    let error = value.get("error")?;
    if let Some(details) = error.get("details").and_then(|details| details.as_array()) {
        for detail in details {
            if let Some(delay) = detail.get("retryDelay").and_then(|delay| delay.as_str())
                && let Some(wait) = seconds(delay)
            {
                return Some(wait);
            }
        }
    }
    let message = error.get("message").and_then(|message| message.as_str())?;
    let after = message.split("retry in ").nth(1)?;
    seconds(after)
}

/// "12s" or "1.5s" at the front of `text`.
fn seconds(text: &str) -> Option<Duration> {
    let number: String = text
        .trim()
        .chars()
        .take_while(|ch| ch.is_ascii_digit() || *ch == '.')
        .collect();
    if number.is_empty() {
        return None;
    }
    let value: f64 = number.parse().ok()?;
    if value.is_finite() && value > 0.0 {
        Some(Duration::from_secs_f64(value))
    } else {
        None
    }
}

#[cfg(test)]
#[expect(
    clippy::panic,
    reason = "a test that cannot set up its own data should fail loudly, not return early"
)]
mod tests {
    use super::*;

    #[test]
    fn the_window_frees_exactly_when_the_oldest_request_falls_out() {
        let start = Instant::now();
        let mut limiter = Limiter::new(2);
        for step in 0..2 {
            let now = start + Duration::from_secs(step);
            assert_eq!(limiter.try_acquire(now), Slot::Go);
            limiter.release();
        }
        // One second before the first request is a minute old: still spent, and it says how long.
        assert_eq!(
            limiter.try_acquire(start + Duration::from_secs(59)),
            Slot::Wait(Duration::from_secs(1))
        );
        // At exactly a minute it has fallen out of the window.
        assert_eq!(limiter.try_acquire(start + WINDOW), Slot::Go);
    }

    #[test]
    fn a_smaller_budget_applies_to_what_was_already_spent() {
        let start = Instant::now();
        let mut limiter = Limiter::new(5);
        for _ in 0..3 {
            assert_eq!(limiter.try_acquire(start), Slot::Go);
            limiter.release();
        }
        limiter.set_rpm(2);
        assert_eq!(limiter.rpm(), 2);
        assert!(matches!(limiter.try_acquire(start), Slot::Wait(_)));
    }

    #[test]
    fn a_budget_of_none_is_still_one_request() {
        let now = Instant::now();
        let mut limiter = Limiter::new(0);
        assert_eq!(limiter.rpm(), 1);
        assert_eq!(limiter.try_acquire(now), Slot::Go);
        limiter.release();
        assert!(matches!(limiter.try_acquire(now), Slot::Wait(_)));
    }

    #[test]
    fn the_longer_pause_wins_and_cancel_clears_it() {
        let start = Instant::now();
        let mut limiter = Limiter::new(10);
        limiter.cooldown(start, Duration::from_secs(30));
        // A second `429` asking for less doesn't shorten the wait the first one set.
        limiter.cooldown(start + Duration::from_secs(1), Duration::from_secs(5));
        assert_eq!(
            limiter.waiting(start + Duration::from_secs(2)),
            Some(Duration::from_secs(28))
        );
        limiter.cancel_cooldown();
        assert_eq!(limiter.waiting(start + Duration::from_secs(2)), None);
        assert_eq!(
            limiter.try_acquire(start + Duration::from_secs(2)),
            Slot::Go
        );
    }

    #[test]
    fn one_request_at_a_time() {
        let now = Instant::now();
        let mut limiter = Limiter::new(10);
        assert_eq!(limiter.try_acquire(now), Slot::Go);
        assert_eq!(limiter.try_acquire(now), Slot::Busy);
        limiter.release();
        assert_eq!(limiter.try_acquire(now), Slot::Go);
    }

    #[test]
    fn the_window_stops_the_eleventh_request_in_a_minute() {
        let start = Instant::now();
        let mut limiter = Limiter::new(3);
        for step in 0..3 {
            let now = start + Duration::from_secs(step);
            assert_eq!(limiter.try_acquire(now), Slot::Go);
            limiter.release();
        }
        let now = start + Duration::from_secs(3);
        match limiter.try_acquire(now) {
            Slot::Wait(wait) => assert!(wait <= WINDOW, "the wait is inside the window"),
            other => panic!("expected a wait, got {other:?}"),
        }
        // Once the oldest has fallen out of the window there is room again.
        let later = start + WINDOW + Duration::from_secs(1);
        assert_eq!(limiter.try_acquire(later), Slot::Go);
    }

    #[test]
    fn a_function_round_is_a_request_too() {
        let start = Instant::now();
        let mut limiter = Limiter::new(2);
        assert_eq!(limiter.try_acquire(start), Slot::Go);
        limiter.release();
        assert_eq!(limiter.try_acquire(start), Slot::Go);
        limiter.release();
        // The third round of the same message is still a third request.
        assert!(matches!(limiter.try_acquire(start), Slot::Wait(_)));
    }

    #[test]
    fn a_429_stops_everything_until_its_time_is_up_and_cancel_clears_it() {
        let now = Instant::now();
        let mut limiter = Limiter::new(10);
        limiter.cooldown(now, Duration::from_secs(12));
        assert_eq!(limiter.waiting(now), Some(Duration::from_secs(12)));
        assert!(matches!(limiter.try_acquire(now), Slot::Wait(_)));
        limiter.cancel_cooldown();
        assert_eq!(limiter.try_acquire(now), Slot::Go);
    }

    #[test]
    fn the_wait_is_read_from_the_header_first() {
        assert_eq!(retry_after(Some("7"), ""), Some(Duration::from_secs(7)));
    }

    #[test]
    fn the_wait_is_read_from_the_details_or_the_sentence() {
        let details = r#"{"error":{"code":429,"message":"Resource exhausted","details":[
            {"@type":"type.googleapis.com/google.rpc.RetryInfo","retryDelay":"12.5s"}]}}"#;
        assert_eq!(
            retry_after(None, details),
            Some(Duration::from_millis(12_500))
        );
        let sentence = r#"{"error":{"code":429,"message":"Please retry in 30.2s."}}"#;
        assert_eq!(
            retry_after(None, sentence),
            Some(Duration::from_millis(30_200))
        );
        assert_eq!(
            retry_after(None, r#"{"error":{"code":429,"message":"no delay here"}}"#),
            None
        );
    }

    #[test]
    fn a_daily_quota_is_told_apart_from_a_minute() {
        assert!(!is_daily(
            r#"{"error":{"message":"Please retry in 30s."}}"#,
            Some(Duration::from_secs(30))
        ));
        assert!(is_daily(
            r#"{"error":{"message":"Quota exceeded for metric: generate_content_free_tier_requests, limit: 200, per day"}}"#,
            None
        ));
        assert!(is_daily("", Some(Duration::from_secs(66_174))));
    }
}
