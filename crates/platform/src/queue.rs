// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The operation queue: one line every file operation waits in (#52, #54).
//!
//! The engine's jobs (copies, moves, deletes, and whatever else is long enough to be worth a card)
//! are handed here and started by the queue, never by themselves, so there is one place that
//! decides what runs now and what waits. It decides by, in order:
//!
//! - **Class.** A job a person asked for ([`Class::User`]) goes before anything Atheer does on its
//!   own ([`Class::Background`]): a scan, a thumbnail pass or a sync never stands in front of the
//!   copy the user just asked for.
//! - **Priority.** Within a class, the higher [`JobSpec::priority`] first.
//! - **Order.** Otherwise first come first served, and a job the user moved up in the queue
//!   ([`Scheduler::reorder`]) keeps its place.
//!
//! A job waits for another only when they would be in each other's way ([`Claim`]): items that
//! touch, or two large transfers on one drive. It also waits for what it says it depends on
//! ([`JobSpec::after`]), which is how a series that must run in order is written: unpack, then
//! copy, then delete the archive. A job whose dependency ends without finishing is failed with it
//! rather than left waiting for something that will never come.
//!
//! What the queue does not do is the I/O: a started job runs on its own thread and reports back
//! with [`Scheduler::finish`]. Pausing a running job ([`Scheduler::pause`]) keeps its items but
//! lets its drives go, so the large transfer behind it can start; cancelling a waiting job takes
//! it out of the line and nothing runs ([`Cancel::Waiting`]), while a running one is only told to
//! stop ([`Cancel::Running`]) and ends when it does.
//!
//! Nothing here draws: the queue view asks [`Scheduler::jobs`] and [`Scheduler::order`], and the
//! buttons it draws call the methods below.

mod claim;
mod txn;

pub use claim::{Claim, Conflict, Load};
pub use txn::{Commit, Entry, Journal, Stage, Transaction, TxnError};

/// A job's place in the queue, and what the app names it by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Id(u64);

impl Id {
    /// A job number, for a queue rebuilt from something that kept the numbers ([`Self::get`]).
    pub const fn new(number: u64) -> Self {
        Self(number)
    }

    /// The number itself, for a log line or a saved queue.
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Who asked for a job. A person's operation goes before anything Atheer does by itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Class {
    /// Something Atheer does on its own: a scan, a thumbnail pass, a sync.
    Background,
    /// Something a person asked for, and is waiting for.
    #[default]
    User,
}

/// Where a job is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// In the line, not started.
    Waiting,
    /// Running, on its own thread.
    Running,
    /// Started and held: its items are still its own, its drives are not.
    Paused,
    /// Ended, and it finished what it was asked to do.
    Done,
    /// Ended, and it stopped before finishing because it was cancelled.
    Cancelled,
    /// Ended, and something failed: the reason is the job's own.
    Failed,
}

impl State {
    /// Whether the job has ended, whatever it came to.
    pub const fn ended(self) -> bool {
        matches!(self, Self::Done | Self::Cancelled | Self::Failed)
    }
}

/// How a job ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// It finished what it was asked to do.
    Done,
    /// It stopped because it was cancelled (or the whole queue was).
    Cancelled,
    /// Something failed.
    Failed,
}

/// What cancelling a job came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cancel {
    /// It was waiting: it is out of the line, and nothing ran.
    Waiting,
    /// It is running: it was told to stop, and ends when it does.
    Running,
    /// It had already ended.
    Ended,
}

/// What keeps a waiting job from starting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Blocked {
    /// A job it depends on hasn't finished.
    Dependency(Id),
    /// A running (or paused) job it would be in the way of.
    Claim(Conflict),
}

/// What the queue refuses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueueError {
    /// The job it names isn't in the queue.
    Unknown(Id),
    /// Waiting for `id` would make jobs wait for each other, and none of them would ever start.
    Cycle(Id),
}

/// A job as it is handed to the queue.
#[derive(Clone, Debug)]
pub struct JobSpec {
    /// Who asked for it.
    pub class: Class,
    /// Within its class, the higher the sooner; equal priorities keep their order.
    pub priority: u8,
    /// What it touches while it runs.
    pub claim: Claim,
    /// Jobs that must finish first.
    pub depends_on: Vec<Id>,
    /// What the queue view shows: the app's own words for it.
    pub label: String,
}

impl JobSpec {
    /// A job a person asked for, of no special priority.
    pub fn new(label: impl Into<String>, claim: Claim) -> Self {
        Self {
            class: Class::User,
            priority: 0,
            claim,
            depends_on: Vec::new(),
            label: label.into(),
        }
    }

    /// Something Atheer does on its own: it goes behind everything a person asked for.
    #[must_use]
    pub fn background(mut self) -> Self {
        self.class = Class::Background;
        self
    }

    /// Its place among the jobs of its class.
    #[must_use]
    pub fn priority(mut self, priority: u8) -> Self {
        self.priority = priority;
        self
    }

    /// Jobs that must finish first.
    #[must_use]
    pub fn after(mut self, jobs: impl IntoIterator<Item = Id>) -> Self {
        self.depends_on.extend(jobs);
        self
    }
}

/// A job in the queue.
#[derive(Clone, Debug)]
pub struct Job {
    /// What the queue knows it by.
    pub id: Id,
    /// Who asked for it.
    pub class: Class,
    /// Its place among the jobs of its class.
    pub priority: u8,
    /// What it touches while it runs.
    pub claim: Claim,
    /// Jobs that must finish first.
    pub depends_on: Vec<Id>,
    /// What the queue view shows.
    pub label: String,
    /// Where it is.
    pub state: State,
}

/// A hold on the queue, taken by whoever paused it: a window, a scan, a transfer. Nothing waiting
/// starts while one is held. It belongs to the one that took it, so a pause cannot outlive the
/// window that set it: when the window goes, so does its hold ([`Scheduler::release`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Hold(u64);

/// The queue: every job, the line of the ones waiting, and the holds that keep it from starting.
#[derive(Debug, Default)]
pub struct Scheduler {
    jobs: Vec<Job>,
    /// The waiting jobs, in the order they were put in the line: what the classes, the priorities
    /// and a reordering do is read from here when something is started.
    line: Vec<Id>,
    next_id: u64,
    /// Who paused the queue, one entry per holder: the last one to let go lets the line go on.
    holds: Vec<Hold>,
    next_hold: u64,
}

impl Scheduler {
    /// An empty queue that starts jobs as they come.
    pub fn new() -> Self {
        Self::default()
    }

    /// Puts `spec` in the queue. Its dependencies must be jobs the queue already knows.
    pub fn submit(&mut self, spec: JobSpec) -> Result<Id, QueueError> {
        for dependency in &spec.depends_on {
            if self.job(*dependency).is_none() {
                return Err(QueueError::Unknown(*dependency));
            }
        }
        self.next_id += 1;
        let id = Id(self.next_id);
        self.jobs.push(Job {
            id,
            class: spec.class,
            priority: spec.priority,
            claim: spec.claim,
            depends_on: spec.depends_on,
            label: spec.label,
            state: State::Waiting,
        });
        self.line.push(id);
        Ok(id)
    }

    /// Makes `id` wait for `on`, unless that would make them wait for each other.
    pub fn add_dependency(&mut self, id: Id, on: Id) -> Result<(), QueueError> {
        if self.job(id).is_none() {
            return Err(QueueError::Unknown(id));
        }
        if self.job(on).is_none() {
            return Err(QueueError::Unknown(on));
        }
        if id == on || self.depends_on(on, id) {
            return Err(QueueError::Cycle(id));
        }
        if let Some(job) = self.job_mut(id)
            && !job.depends_on.contains(&on)
        {
            job.depends_on.push(on);
        }
        Ok(())
    }

    /// The jobs that can start now, started: everything whose dependencies have finished and that
    /// nothing running is in the way of, in the queue's own order. Empty while the queue is held.
    pub fn start(&mut self) -> Vec<Id> {
        if self.is_held() {
            return Vec::new();
        }
        let order = self.in_order();
        let mut started: Vec<Id> = Vec::new();
        for id in order {
            if !self.line.contains(&id) || self.blocked(id).is_some() {
                continue;
            }
            // Two of this batch must not start into each other either.
            if started
                .iter()
                .any(|chosen| self.conflict_between(*chosen, id).is_some())
            {
                continue;
            }
            if let Some(job) = self.job_mut(id) {
                job.state = State::Running;
                started.push(id);
            }
        }
        self.line.retain(|waiting| !started.contains(waiting));
        started
    }

    /// Starts the waiting job `id` as it is: for a caller that decides itself what may run beside
    /// what, with rules of its own that are stricter than these ([`Self::start`] is the queue's own
    /// reading of them). The job leaves the line, and the queue goes on counting it as running.
    pub fn begin(&mut self, id: Id) -> bool {
        let Some(job) = self.job_mut(id) else {
            return false;
        };
        if job.state != State::Waiting {
            return false;
        }
        job.state = State::Running;
        self.line.retain(|waiting| *waiting != id);
        true
    }

    /// What keeps the waiting job `id` from starting now; `None` when it could start.
    pub fn blocked(&self, id: Id) -> Option<Blocked> {
        let job = self.job(id)?;
        if job.state != State::Waiting {
            return None;
        }
        for dependency in &job.depends_on {
            if self.job(*dependency).is_none_or(|d| d.state != State::Done) {
                return Some(Blocked::Dependency(*dependency));
            }
        }
        self.jobs
            .iter()
            .filter(|other| other.id != id && matches!(other.state, State::Running | State::Paused))
            .find_map(|other| self.conflict_between(id, other.id).map(Blocked::Claim))
    }

    /// Records how `id` ended, and fails the jobs that were waiting for it when it didn't finish.
    pub fn finish(&mut self, id: Id, outcome: Outcome) {
        let state = match outcome {
            Outcome::Done => State::Done,
            Outcome::Cancelled => State::Cancelled,
            Outcome::Failed => State::Failed,
        };
        if let Some(job) = self.job_mut(id) {
            job.state = state;
        }
        self.line.retain(|waiting| *waiting != id);
        if outcome != Outcome::Done {
            self.fail_dependents(id);
        }
    }

    /// Holds a running job: it keeps its items and gives its drives back, so the large transfer
    /// behind it on the same drive can start.
    pub fn pause(&mut self, id: Id) -> bool {
        match self.job_mut(id) {
            Some(job) if job.state == State::Running => {
                job.state = State::Paused;
                true
            }
            _ => false,
        }
    }

    /// Puts a paused job back in the line. It starts again when nothing is in its way.
    pub fn resume(&mut self, id: Id) -> bool {
        let Some(job) = self.job_mut(id) else {
            return false;
        };
        if job.state != State::Paused {
            return false;
        }
        job.state = State::Waiting;
        if !self.line.contains(&id) {
            self.line.push(id);
        }
        true
    }

    /// Cancels `id`: a waiting job is out of the line and nothing runs; a running one is told to
    /// stop, and the caller stops it.
    pub fn cancel(&mut self, id: Id) -> Cancel {
        let Some(state) = self.job(id).map(|job| job.state) else {
            return Cancel::Ended;
        };
        match state {
            State::Waiting | State::Paused => {
                if let Some(job) = self.job_mut(id) {
                    job.state = State::Cancelled;
                }
                self.line.retain(|waiting| *waiting != id);
                self.fail_dependents(id);
                Cancel::Waiting
            }
            State::Running => Cancel::Running,
            State::Done | State::Cancelled | State::Failed => Cancel::Ended,
        }
    }

    /// Moves the waiting job `id` in front of the waiting job `before`: the user's own ordering,
    /// which the classes and priorities still come before.
    pub fn reorder(&mut self, id: Id, before: Id) -> bool {
        let Some(at) = self.line.iter().position(|waiting| *waiting == id) else {
            return false;
        };
        if !self.line.contains(&before) {
            return false;
        }
        self.line.remove(at);
        match self.line.iter().position(|waiting| *waiting == before) {
            Some(to) => self.line.insert(to, id),
            None => self.line.push(id),
        }
        true
    }

    /// Holds the queue: nothing waiting starts until every hold is released. A running job goes on.
    pub fn hold(&mut self) -> Hold {
        self.next_hold += 1;
        let hold = Hold(self.next_hold);
        self.holds.push(hold);
        hold
    }

    /// Lets go of one hold. The line goes on only when the last one is released, so one window
    /// letting go doesn't start what another is still holding.
    pub fn release(&mut self, hold: Hold) -> bool {
        let Some(at) = self.holds.iter().position(|held| *held == hold) else {
            return false;
        };
        self.holds.remove(at);
        true
    }

    /// Whether the queue is held by anyone.
    pub fn is_held(&self) -> bool {
        !self.holds.is_empty()
    }

    /// The waiting jobs in the order they would start, as the queue view lists them.
    pub fn order(&self) -> Vec<Id> {
        self.in_order()
    }

    /// The line as the queue reads it: the class first, then the priority, then the order the jobs
    /// were put in (and any reordering). The sort is stable, so equal jobs keep that order.
    fn in_order(&self) -> Vec<Id> {
        let mut order = self.line.clone();
        order.sort_by_key(|id| std::cmp::Reverse(self.rank(*id)));
        order
    }

    /// Where a job stands among the waiting ones.
    fn rank(&self, id: Id) -> (u8, u8) {
        self.job(id)
            .map_or((0, 0), |job| (class_rank(job.class), job.priority))
    }

    /// Every job, in the order they were put in the queue.
    pub fn jobs(&self) -> &[Job] {
        &self.jobs
    }

    /// The job `id`, if the queue knows it.
    pub fn job(&self, id: Id) -> Option<&Job> {
        self.jobs.iter().find(|job| job.id == id)
    }

    /// How many jobs are waiting or running.
    pub fn active(&self) -> usize {
        self.jobs.iter().filter(|job| !job.state.ended()).count()
    }

    fn job_mut(&mut self, id: Id) -> Option<&mut Job> {
        self.jobs.iter_mut().find(|job| job.id == id)
    }

    /// Whether `a` and `b` would be in each other's way while both are started. A paused job holds
    /// its items but not its drives, so a large transfer may start beside it on the same drive.
    fn conflict_between(&self, a: Id, b: Id) -> Option<Conflict> {
        let (mine, theirs) = (self.job(a)?, self.job(b)?);
        match mine.claim.conflict_with(&theirs.claim) {
            Some(Conflict::Drive(_))
                if mine.state == State::Paused || theirs.state == State::Paused =>
            {
                None
            }
            other => other,
        }
    }

    /// Whether `job` waits, directly or through others, for `on`.
    fn depends_on(&self, job: Id, on: Id) -> bool {
        let mut seen: Vec<Id> = Vec::new();
        let mut next: Vec<Id> = vec![job];
        while let Some(at) = next.pop() {
            if seen.contains(&at) {
                continue;
            }
            seen.push(at);
            let Some(job) = self.job(at) else {
                continue;
            };
            for dependency in &job.depends_on {
                if *dependency == on {
                    return true;
                }
                next.push(*dependency);
            }
        }
        false
    }

    /// A job that will never run leaves the jobs waiting for it without anything to wait for: they
    /// fail with it, rather than waiting for a job that has already ended.
    fn fail_dependents(&mut self, ended: Id) {
        let mut failing = vec![ended];
        while let Some(done) = failing.pop() {
            let waiting: Vec<Id> = self
                .jobs
                .iter()
                .filter(|job| job.state == State::Waiting && job.depends_on.contains(&done))
                .map(|job| job.id)
                .collect();
            for id in waiting {
                if let Some(job) = self.job_mut(id) {
                    job.state = State::Failed;
                }
                self.line.retain(|other| *other != id);
                failing.push(id);
            }
        }
    }
}

/// What a class comes to in the queue's order.
const fn class_rank(class: Class) -> u8 {
    match class {
        Class::Background => 0,
        Class::User => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn claim(drive: &str, item: &str, load: Load) -> Claim {
        Claim::new(vec![drive.to_owned()], vec![item.to_owned()], load)
    }

    fn user(item: &str) -> JobSpec {
        // The drive the item is on, so two items in the tests only share one when they mean to.
        let drive = item.split([':']).next().unwrap_or("c").to_owned() + ":";
        JobSpec::new(item, claim(&drive, item, Load::Heavy))
    }

    #[test]
    fn what_a_person_asked_for_goes_before_what_mova_does_alone() {
        let mut queue = Scheduler::new();
        let scan = queue.submit(user("c:\\scan").background()).expect("queued");
        let copy = queue.submit(user("c:\\copy")).expect("queued");
        assert_eq!(queue.order(), vec![copy, scan]);
    }

    #[test]
    fn a_higher_priority_goes_first_within_a_class() {
        let mut queue = Scheduler::new();
        let later = queue.submit(user("d:\\later")).expect("queued");
        let sooner = queue
            .submit(user("c:\\sooner").priority(5))
            .expect("queued");
        assert_eq!(queue.order(), vec![sooner, later]);
        assert_eq!(queue.start(), vec![sooner, later]);
    }

    #[test]
    fn two_heavy_transfers_on_one_drive_start_one_after_the_other() {
        let mut queue = Scheduler::new();
        let first = queue.submit(user("c:\\one")).expect("queued");
        let second = queue.submit(user("c:\\two")).expect("queued");
        assert_eq!(queue.start(), vec![first]);
        assert_eq!(
            queue.blocked(second),
            Some(Blocked::Claim(Conflict::Drive("c:".to_owned())))
        );
        queue.finish(first, Outcome::Done);
        assert_eq!(queue.start(), vec![second]);
    }

    #[test]
    fn a_light_job_starts_beside_a_large_transfer() {
        let mut queue = Scheduler::new();
        let copy = queue.submit(user("c:\\one")).expect("queued");
        let delete = queue
            .submit(JobSpec::new("delete", claim("c:", "c:\\gone", Load::Light)))
            .expect("queued");
        assert_eq!(queue.start(), vec![copy, delete]);
    }

    #[test]
    fn a_job_waits_for_what_it_depends_on() {
        let mut queue = Scheduler::new();
        let unpack = queue.submit(user("c:\\one")).expect("queued");
        let then = queue
            .submit(user("c:\\two").after([unpack]))
            .expect("queued");
        assert_eq!(queue.start(), vec![unpack]);
        assert_eq!(queue.blocked(then), Some(Blocked::Dependency(unpack)));
        queue.finish(unpack, Outcome::Done);
        assert_eq!(queue.start(), vec![then]);
    }

    #[test]
    fn a_dependency_that_fails_takes_what_waits_for_it_with_it() {
        let mut queue = Scheduler::new();
        let unpack = queue.submit(user("c:\\one")).expect("queued");
        let then = queue
            .submit(user("c:\\two").after([unpack]))
            .expect("queued");
        let last = queue
            .submit(user("c:\\three").after([then]))
            .expect("queued");
        queue.start();
        queue.finish(unpack, Outcome::Failed);
        assert_eq!(queue.job(then).map(|job| job.state), Some(State::Failed));
        assert_eq!(queue.job(last).map(|job| job.state), Some(State::Failed));
        assert_eq!(queue.active(), 0);
    }

    #[test]
    fn waiting_for_each_other_is_refused() {
        let mut queue = Scheduler::new();
        let first = queue.submit(user("c:\\one")).expect("queued");
        let second = queue.submit(user("d:\\two")).expect("queued");
        // `second` waits for `first`: fine. `first` waiting for `second` too would be a circle.
        assert_eq!(queue.add_dependency(second, first), Ok(()));
        assert_eq!(
            queue.add_dependency(first, second),
            Err(QueueError::Cycle(first))
        );
        assert_eq!(
            queue.add_dependency(second, second),
            Err(QueueError::Cycle(second))
        );
        assert_eq!(
            queue.add_dependency(first, Id(99)),
            Err(QueueError::Unknown(Id(99)))
        );
    }

    #[test]
    fn the_user_can_move_a_waiting_job_up() {
        let mut queue = Scheduler::new();
        let first = queue
            .submit(JobSpec::new("first", claim("c:", "c:\\one", Load::Light)))
            .expect("queued");
        let second = queue
            .submit(JobSpec::new("second", claim("c:", "c:\\two", Load::Light)))
            .expect("queued");
        assert!(queue.reorder(second, first));
        assert_eq!(queue.order(), vec![second, first]);
        assert_eq!(queue.start(), vec![second, first]);
    }

    #[test]
    fn a_cancelled_job_leaves_the_line_and_nothing_runs() {
        let mut queue = Scheduler::new();
        let copy = queue.submit(user("c:\\one")).expect("queued");
        assert_eq!(queue.cancel(copy), Cancel::Waiting);
        assert_eq!(queue.job(copy).map(|job| job.state), Some(State::Cancelled));
        assert!(queue.start().is_empty());
        assert_eq!(queue.cancel(copy), Cancel::Ended);
    }

    #[test]
    fn a_running_job_is_told_to_stop_and_ends_when_it_does() {
        let mut queue = Scheduler::new();
        let copy = queue.submit(user("c:\\one")).expect("queued");
        queue.start();
        assert_eq!(queue.cancel(copy), Cancel::Running);
        assert_eq!(queue.job(copy).map(|job| job.state), Some(State::Running));
        queue.finish(copy, Outcome::Cancelled);
        assert_eq!(queue.job(copy).map(|job| job.state), Some(State::Cancelled));
    }

    #[test]
    fn a_paused_job_keeps_its_items_and_gives_its_drive_back() {
        let mut queue = Scheduler::new();
        let first = queue.submit(user("c:\\one")).expect("queued");
        let second = queue.submit(user("c:\\two")).expect("queued");
        queue.start();
        assert!(queue.pause(first));
        assert_eq!(queue.start(), vec![second]);
        assert!(queue.resume(first));
        assert_eq!(queue.job(first).map(|job| job.state), Some(State::Waiting));
        assert_eq!(queue.order(), vec![first]);
    }

    #[test]
    fn a_held_queue_starts_nothing_until_it_is_let_go() {
        let mut queue = Scheduler::new();
        let hold = queue.hold();
        let copy = queue.submit(user("c:\\one")).expect("queued");
        assert!(queue.start().is_empty());
        assert!(queue.is_held());
        assert!(queue.release(hold));
        assert_eq!(queue.start(), vec![copy]);
    }

    #[test]
    fn the_line_goes_on_when_the_last_hold_lets_go() {
        let mut queue = Scheduler::new();
        let first = queue.hold();
        let second = queue.hold();
        let copy = queue.submit(user("c:\\one")).expect("queued");
        assert!(queue.release(first));
        assert!(queue.is_held(), "the other window still holds it");
        assert!(queue.start().is_empty());
        assert!(queue.release(second));
        assert!(!queue.is_held());
        assert_eq!(queue.start(), vec![copy]);
        // A hold let go twice, or one the queue never gave, changes nothing.
        assert!(!queue.release(first));
        assert!(!queue.release(Hold(99)));
    }

    #[test]
    fn a_job_the_caller_cleared_starts_whatever_the_queues_own_rules_say() {
        let mut queue = Scheduler::new();
        let first = queue.submit(user("c:\\one")).expect("queued");
        let second = queue.submit(user("c:\\two")).expect("queued");
        // Two large transfers on one drive: `start` takes them one at a time. The caller has rules
        // of its own and clears both, so both start.
        assert!(queue.begin(first));
        assert!(queue.begin(second));
        assert_eq!(queue.job(first).map(|job| job.state), Some(State::Running));
        assert_eq!(queue.job(second).map(|job| job.state), Some(State::Running));
        assert!(queue.order().is_empty());
        // One that has started, or that was never queued, doesn't start again.
        assert!(!queue.begin(first));
        assert!(!queue.begin(Id(99)));
    }

    #[test]
    fn nothing_starts_twice() {
        let mut queue = Scheduler::new();
        let copy = queue.submit(user("c:\\one")).expect("queued");
        assert_eq!(queue.start(), vec![copy]);
        assert!(queue.start().is_empty());
    }

    #[test]
    fn jobs_that_are_in_no_ones_way_run_together() {
        let mut queue = Scheduler::new();
        let one = queue.submit(user("c:\\one")).expect("queued");
        let other = queue.submit(user("d:\\two")).expect("queued");
        assert_eq!(queue.start(), vec![one, other]);
    }
}
