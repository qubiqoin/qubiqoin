//! Randomized exponential backoff for reconnection.
//!
//! Upstream redialed every 8 seconds without any backoff. Here the wait after
//! the `n`-th consecutive failure is `base * 2^(n-1)`, capped, and then moved
//! by a uniformly random factor in `[1 - jitter, 1 + jitter]` so that nodes
//! which lost the same peer at the same moment do not all return at once.

use rand::Rng;
use std::time::Duration;

/// Wait after the first failure.
pub const BACKOFF_BASE: Duration = Duration::from_secs(5);
/// Each further consecutive failure multiplies the wait by this.
pub const BACKOFF_FACTOR: u32 = 2;
/// The nominal wait never exceeds this.
pub const BACKOFF_CAP: Duration = Duration::from_secs(3600);
/// The wait is moved by at most this share of itself, either way.
pub const BACKOFF_JITTER_PERCENT: u64 = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackoffPolicy {
    pub base: Duration,
    pub cap: Duration,
}

impl Default for BackoffPolicy {
    fn default() -> Self {
        Self {
            base: BACKOFF_BASE,
            cap: BACKOFF_CAP,
        }
    }
}

impl BackoffPolicy {
    /// The wait after `failures` consecutive failures, before jitter.
    /// Zero failures means no wait.
    pub fn nominal(&self, failures: u32) -> Duration {
        if failures == 0 {
            return Duration::ZERO;
        }
        let base = self.base.as_millis().min(u128::from(u64::MAX)) as u64;
        let cap = self.cap.as_millis().min(u128::from(u64::MAX)) as u64;
        let mut wait = base;
        for _ in 1..failures {
            wait = wait.saturating_mul(u64::from(BACKOFF_FACTOR));
            if wait >= cap {
                break;
            }
        }
        Duration::from_millis(wait.min(cap))
    }

    /// The smallest and largest wait jitter can produce.
    pub fn bounds(&self, failures: u32) -> (Duration, Duration) {
        let n = self.nominal(failures).as_millis() as u64;
        let spread = n / 100 * BACKOFF_JITTER_PERCENT + n % 100 * BACKOFF_JITTER_PERCENT / 100;
        (
            Duration::from_millis(n - spread),
            Duration::from_millis(n.saturating_add(spread)),
        )
    }

    /// A wait drawn uniformly from [`BackoffPolicy::bounds`].
    pub fn delay(&self, failures: u32, rng: &mut impl Rng) -> Duration {
        let (lo, hi) = self.bounds(failures);
        let (lo, hi) = (lo.as_millis() as u64, hi.as_millis() as u64);
        if hi <= lo {
            return Duration::from_millis(lo);
        }
        Duration::from_millis(rng.gen_range(lo..=hi))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_schedule_doubles_from_five_seconds_to_one_hour() {
        let p = BackoffPolicy::default();
        let secs: Vec<u64> = (0..=14).map(|n| p.nominal(n).as_secs()).collect();
        assert_eq!(
            secs,
            vec![
                0, 5, 10, 20, 40, 80, 160, 320, 640, 1280, 2560, 3600, 3600, 3600, 3600
            ]
        );
        // Nothing overflows however often a peer failed.
        assert_eq!(p.nominal(u32::MAX), Duration::from_secs(3600));
        assert_eq!(p.nominal(64), Duration::from_secs(3600));
        assert_eq!(p.nominal(65), Duration::from_secs(3600));
    }

    #[test]
    fn jitter_stays_within_twenty_percent_and_uses_the_range() {
        let p = BackoffPolicy::default();
        assert_eq!(
            p.bounds(1),
            (Duration::from_secs(4), Duration::from_secs(6))
        );
        assert_eq!(
            p.bounds(3),
            (Duration::from_secs(16), Duration::from_secs(24))
        );
        assert_eq!(
            p.bounds(20),
            (Duration::from_secs(2880), Duration::from_secs(4320))
        );
        assert_eq!(p.bounds(0), (Duration::ZERO, Duration::ZERO));
        let mut rng = rand::thread_rng();
        for failures in [1u32, 2, 5, 11, 12, 40] {
            let (lo, hi) = p.bounds(failures);
            let (mut min, mut max) = (Duration::MAX, Duration::ZERO);
            for _ in 0..4000 {
                let d = p.delay(failures, &mut rng);
                assert!(d >= lo && d <= hi, "{d:?} outside {lo:?}..{hi:?}");
                min = min.min(d);
                max = max.max(d);
            }
            // The draws spread over the range rather than sitting at its centre.
            let width = hi - lo;
            assert!(min < lo + width / 10, "{failures}: {min:?}");
            assert!(max > hi - width / 10, "{failures}: {max:?}");
        }
        assert_eq!(p.delay(0, &mut rng), Duration::ZERO);
    }

    #[test]
    fn a_custom_policy_keeps_the_same_shape() {
        let p = BackoffPolicy {
            base: Duration::from_millis(100),
            cap: Duration::from_millis(1000),
        };
        let ms: Vec<u128> = (1..=6).map(|n| p.nominal(n).as_millis()).collect();
        assert_eq!(ms, vec![100, 200, 400, 800, 1000, 1000]);
    }
}
