//! When to look for a release. The desktop wallet and the node use the same
//! rule (`docs/spec/releases-and-upgrades.md`, section 17):
//!
//! * the first check runs [`STARTUP_DELAY`] after the program started;
//! * after a check that succeeded, the next one runs `interval + jitter`
//!   later, where `interval` is [`CHECK_INTERVAL`] (15 minutes) unless the
//!   user chose a longer one, and `jitter` is drawn uniformly from
//!   `0..=`[`CHECK_JITTER`] (5 minutes) for every check anew;
//! * after `f` failed checks in a row the delay is
//!   `min(interval * 2^(f-1), max(interval, MAX_RETRY_DELAY)) + jitter`:
//!   15, 30, 60, 120, then 240 minutes with the default interval;
//! * with automatic checks turned off there is no next check;
//! * at most one check-and-download runs at a time ([`Gate`]).
//!
//! Nothing here decides what a check accepts: that is [`crate::Updater`].

use rand_core::{OsRng, RngCore as _};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// The default time between two checks, and the shortest one a user can
/// choose: 15 minutes.
pub const CHECK_INTERVAL: Duration = Duration::from_secs(15 * 60);
/// Largest random delay added to every scheduled check: 5 minutes. It keeps
/// installations that started at the same moment from asking the sources at
/// the same moment ever after.
pub const CHECK_JITTER: Duration = Duration::from_secs(5 * 60);
/// The longest interval a user can choose: one day. Longer would let the
/// staleness warning ([`crate::STALE_AFTER`]) appear without a real cause.
pub const MAX_CHECK_INTERVAL: Duration = Duration::from_secs(24 * 3600);
/// Upper bound of the delay after failed checks, unless the chosen interval
/// is longer: 4 hours.
pub const MAX_RETRY_DELAY: Duration = Duration::from_secs(4 * 3600);
/// When the first check runs after the program started.
pub const STARTUP_DELAY: Duration = Duration::from_secs(10);

/// How a check (with its download, if any) ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Signed release information was obtained (and the file of a newer
    /// release, if there was one to fetch, was downloaded and verified).
    Success,
    /// No source gave a signed manifest, or the download failed.
    Failure,
}

/// A user's interval, brought into range: at least [`CHECK_INTERVAL`], at
/// most [`MAX_CHECK_INTERVAL`]. `None` (automatic checks off) stays `None`.
pub fn clamp_interval(interval: Option<Duration>) -> Option<Duration> {
    interval.map(|i| i.clamp(CHECK_INTERVAL, MAX_CHECK_INTERVAL))
}

/// The delay before the next check, after `failures` failed checks in a row
/// (0 after a success), with `jitter` added (at most [`CHECK_JITTER`]).
pub fn delay(interval: Duration, failures: u32, jitter: Duration) -> Duration {
    let base = if failures == 0 {
        interval
    } else {
        let factor = 1u32 << (failures - 1).min(16);
        interval
            .saturating_mul(factor)
            .min(MAX_RETRY_DELAY.max(interval))
    };
    base + jitter.min(CHECK_JITTER)
}

/// A fresh random jitter, uniform over `0..=CHECK_JITTER` in milliseconds,
/// from the operating system's random source.
pub fn random_jitter() -> Duration {
    let span = CHECK_JITTER.as_millis() as u64 + 1;
    Duration::from_millis(OsRng.next_u64() % span)
}

/// The schedule of one program.
#[derive(Clone, Debug)]
pub struct Schedule {
    interval: Option<Duration>,
    failures: u32,
    next: Option<Instant>,
}

impl Schedule {
    /// The schedule of a program that started at `started`. `interval` is
    /// the user's choice (`None`: automatic checks off), clamped by
    /// [`clamp_interval`].
    pub fn new(interval: Option<Duration>, started: Instant) -> Self {
        let interval = clamp_interval(interval);
        Self {
            interval,
            failures: 0,
            next: interval.map(|_| started + STARTUP_DELAY),
        }
    }

    pub fn interval(&self) -> Option<Duration> {
        self.interval
    }

    /// Failed checks in a row.
    pub fn failures(&self) -> u32 {
        self.failures
    }

    /// When the next automatic check is due; `None` when they are off.
    pub fn next(&self) -> Option<Instant> {
        self.next
    }

    /// Whether an automatic check is due at `now`.
    pub fn due(&self, now: Instant) -> bool {
        self.next.is_some_and(|next| now >= next)
    }

    /// The user changed the interval. Turned off: no next check. Changed or
    /// turned on: the next check is one new interval from `now`, or earlier
    /// if one was due earlier.
    pub fn set_interval(&mut self, interval: Option<Duration>, now: Instant) {
        let interval = clamp_interval(interval);
        if interval == self.interval {
            return;
        }
        self.interval = interval;
        self.next = interval.map(|i| {
            let fresh = now + i;
            self.next.map_or(fresh, |n| n.min(fresh))
        });
    }

    /// Records how a check ended at `now` and returns when the next one is
    /// due. `jitter` is normally [`random_jitter`]; tests pass fixed values.
    pub fn record(&mut self, outcome: Outcome, now: Instant, jitter: Duration) -> Option<Instant> {
        self.failures = match outcome {
            Outcome::Success => 0,
            Outcome::Failure => self.failures.saturating_add(1),
        };
        self.next = self.interval.map(|i| now + delay(i, self.failures, jitter));
        self.next
    }
}

/// At most one check-and-download at a time in a program: the scheduled one
/// and one a person asked for share a gate. Whoever does not get in does not
/// wait; the caller says that a check is already running.
#[derive(Clone, Debug, Default)]
pub struct Gate(Arc<AtomicBool>);

/// Held while a check or download runs; dropping it opens the gate.
#[derive(Debug)]
pub struct GateGuard(Arc<AtomicBool>);

impl Gate {
    pub fn new() -> Self {
        Self::default()
    }

    /// Enters, or `None` if a check or download is running.
    pub fn try_enter(&self) -> Option<GateGuard> {
        self.0
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .ok()
            .map(|_| GateGuard(self.0.clone()))
    }

    pub fn busy(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

impl Drop for GateGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: Duration = Duration::from_secs(60);

    #[test]
    fn the_first_check_runs_at_start_and_then_every_interval_plus_jitter() {
        let t0 = Instant::now();
        let mut s = Schedule::new(Some(CHECK_INTERVAL), t0);
        assert_eq!(s.next(), Some(t0 + STARTUP_DELAY));
        assert!(!s.due(t0));
        assert!(s.due(t0 + STARTUP_DELAY));
        let t1 = t0 + STARTUP_DELAY;
        assert_eq!(
            s.record(Outcome::Success, t1, Duration::ZERO),
            Some(t1 + 15 * MIN)
        );
        assert_eq!(
            s.record(Outcome::Success, t1, CHECK_JITTER),
            Some(t1 + 20 * MIN)
        );
        // A jitter larger than allowed is cut to the allowed one.
        assert_eq!(
            s.record(Outcome::Success, t1, 60 * MIN),
            Some(t1 + 20 * MIN)
        );
        assert_eq!(s.failures(), 0);
    }

    #[test]
    fn the_jitter_stays_within_five_minutes_and_varies() {
        let draws: Vec<Duration> = (0..200).map(|_| random_jitter()).collect();
        assert!(draws.iter().all(|d| *d <= CHECK_JITTER));
        let distinct: std::collections::BTreeSet<_> = draws.iter().collect();
        assert!(distinct.len() > 150, "{} distinct values", distinct.len());
        let t0 = Instant::now();
        let mut s = Schedule::new(Some(CHECK_INTERVAL), t0);
        for _ in 0..50 {
            let next = s.record(Outcome::Success, t0, random_jitter()).unwrap();
            assert!(next >= t0 + 15 * MIN && next <= t0 + 20 * MIN);
        }
    }

    #[test]
    fn failures_back_off_up_to_four_hours_and_a_success_resets() {
        let t0 = Instant::now();
        let mut s = Schedule::new(Some(CHECK_INTERVAL), t0);
        let mut seen = Vec::new();
        for _ in 0..8 {
            let next = s.record(Outcome::Failure, t0, Duration::ZERO).unwrap();
            seen.push((next - t0).as_secs() / 60);
        }
        assert_eq!(seen, [15, 30, 60, 120, 240, 240, 240, 240]);
        assert_eq!(s.failures(), 8);
        assert_eq!(
            s.record(Outcome::Success, t0, Duration::ZERO),
            Some(t0 + 15 * MIN)
        );
        assert_eq!(s.failures(), 0);
        // Thousands of failures neither overflow nor exceed the cap.
        for _ in 0..5000 {
            s.record(Outcome::Failure, t0, CHECK_JITTER);
        }
        assert_eq!(s.next(), Some(t0 + MAX_RETRY_DELAY + CHECK_JITTER));
        // A chosen interval longer than the cap is its own cap.
        let day = Duration::from_secs(24 * 3600);
        assert_eq!(delay(day, 3, Duration::ZERO), day);
        assert_eq!(delay(day, 0, Duration::ZERO), day);
    }

    #[test]
    fn the_user_can_lengthen_the_interval_or_turn_checks_off_but_not_shorten_it() {
        assert_eq!(clamp_interval(Some(MIN)), Some(CHECK_INTERVAL));
        assert_eq!(
            clamp_interval(Some(Duration::from_secs(30 * 86_400))),
            Some(MAX_CHECK_INTERVAL)
        );
        assert_eq!(clamp_interval(None), None);
        let t0 = Instant::now();
        let off = Schedule::new(None, t0);
        assert_eq!(off.next(), None);
        assert!(!off.due(t0 + Duration::from_secs(365 * 86_400)));
        let mut s = Schedule::new(Some(CHECK_INTERVAL), t0);
        s.record(Outcome::Success, t0, Duration::ZERO);
        s.set_interval(Some(60 * MIN), t0 + MIN);
        assert_eq!(s.interval(), Some(60 * MIN));
        // The check already due at t0 + 15 min stays where it was.
        assert_eq!(s.next(), Some(t0 + 15 * MIN));
        assert_eq!(
            s.record(Outcome::Success, t0 + 15 * MIN, Duration::ZERO),
            Some(t0 + 75 * MIN)
        );
        s.set_interval(None, t0 + 16 * MIN);
        assert_eq!(s.next(), None);
        assert_eq!(s.record(Outcome::Success, t0 + 17 * MIN, MIN), None);
        s.set_interval(Some(CHECK_INTERVAL), t0 + 20 * MIN);
        assert_eq!(s.next(), Some(t0 + 35 * MIN));
    }

    #[test]
    fn never_two_checks_or_downloads_at_once() {
        let gate = Gate::new();
        let held = gate.try_enter().expect("the first one gets in");
        assert!(gate.busy());
        assert!(gate.try_enter().is_none(), "the second one does not");
        // Many threads at once, while one holds the gate: none gets in.
        let entered = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..16 {
                scope.spawn(|| {
                    if gate.try_enter().is_some() {
                        entered.fetch_add(1, Ordering::SeqCst);
                    }
                });
            }
        });
        assert_eq!(entered.load(Ordering::SeqCst), 0);
        drop(held);
        assert!(!gate.busy());
        // Released: exactly one of many racing threads gets in at a time.
        let inside = std::sync::atomic::AtomicUsize::new(0);
        let most = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..16 {
                scope.spawn(|| {
                    for _ in 0..200 {
                        if let Some(guard) = gate.try_enter() {
                            let now = inside.fetch_add(1, Ordering::SeqCst) + 1;
                            most.fetch_max(now, Ordering::SeqCst);
                            std::thread::yield_now();
                            inside.fetch_sub(1, Ordering::SeqCst);
                            drop(guard);
                        }
                    }
                });
            }
        });
        assert_eq!(most.load(Ordering::SeqCst), 1);
    }
}
