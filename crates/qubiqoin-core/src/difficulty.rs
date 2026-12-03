// Derived from Genoryn Krypton (krypton-core/src/difficulty.rs); see NOTICE.

//! LWMA-1 difficulty adjustment (linearly weighted moving average), retargeted
//! every block over the last 90 blocks, integer arithmetic only.
//!
//! Unchanged from upstream (specification section 8.4), except for one case
//! that no valid chain can contain: making the timestamps strictly increasing
//! (`t_i = max(t_i, t_{i-1} + 1)`) overflows when a timestamp is `u64::MAX`.
//! Upstream would wrap (or panic in a build with overflow checks). Here
//! [`checked_next_difficulty`] reports it, so header validation rejects it,
//! and [`next_difficulty`] saturates.

pub const TARGET_SPACING: u64 = 60;
pub const WINDOW: usize = 90;
pub const MIN_DIFFICULTY: u128 = 1;

/// `history` holds (timestamp, difficulty) of the most recent blocks, oldest first,
/// ending with the parent of the block being created.
///
/// Total: for the impossible history in which `t_{i-1} + 1` overflows, the
/// successor saturates at `u64::MAX`. Validation uses
/// [`checked_next_difficulty`], which rejects that history.
pub fn next_difficulty(history: &[(u64, u128)], initial: u128) -> u128 {
    lwma(history, initial, false).unwrap_or(initial)
}

/// [`next_difficulty`], or `None` if making the timestamps strictly
/// increasing overflows `u64` (a timestamp of `2^64 - 1` followed by another
/// entry), which a valid chain cannot contain.
pub fn checked_next_difficulty(history: &[(u64, u128)], initial: u128) -> Option<u128> {
    lwma(history, initial, true)
}

fn lwma(history: &[(u64, u128)], initial: u128, strict: bool) -> Option<u128> {
    if history.len() < 7 {
        return Some(initial);
    }
    let n = (history.len() - 1).min(WINDOW);
    let h = history.get(history.len() - n - 1..)?;
    let &(first_ts, _) = h.first()?;
    let t = TARGET_SPACING as u128;
    let mut weighted: u128 = 0;
    let mut sum_d: u128 = 0;
    let mut prev_ts = first_ts;
    for (i, &(ts, d)) in h.iter().enumerate().skip(1) {
        let successor = match prev_ts.checked_add(1) {
            Some(s) => s,
            None if strict => return None,
            None => u64::MAX,
        };
        let this_ts = ts.max(successor);
        let solve = (this_ts - prev_ts).min(6 * TARGET_SPACING) as u128;
        prev_ts = this_ts;
        weighted += solve * i as u128;
        sum_d = sum_d.saturating_add(d);
    }
    let n = n as u128;
    let floor = n * n * t / 20;
    let weighted = weighted.max(floor).max(1);
    // next = avg(D) * T * n(n+1)/2 / weighted  =  sum_d * T * (n+1) / (2 * weighted)
    let next = sum_d.saturating_mul(t).saturating_mul(n + 1) / (2 * weighted);
    Some(next.max(MIN_DIFFICULTY))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn simulate(hashrate: u128, start: u128, blocks: usize) -> Vec<(u64, u128)> {
        let mut hist = vec![(0u64, start)];
        let mut ts = 0u64;
        for _ in 0..blocks {
            let d = next_difficulty(&hist[hist.len().saturating_sub(WINDOW + 1)..], start);
            ts += ((d / hashrate) as u64).max(1);
            hist.push((ts, d));
        }
        hist
    }
    #[test]
    fn converges_to_target_spacing() {
        let hist = simulate(1_000_000, 1_000, 600);
        let last = hist.last().unwrap().1;
        let ideal = 60_000_000u128;
        assert!(
            last > ideal * 8 / 10 && last < ideal * 12 / 10,
            "difficulty {last} vs {ideal}"
        );
    }
    #[test]
    fn stable_with_constant_hashrate() {
        let hist = simulate(500, 30_000, 400);
        for w in hist[300..].windows(2) {
            let st = w[1].0 - w[0].0;
            assert!((40..=80).contains(&st), "solve time {st}");
        }
    }
    #[test]
    fn future_and_out_of_order_timestamps_are_bounded() {
        let mut hist: Vec<(u64, u128)> = (0..100).map(|i| (i * 60, 1000)).collect();
        hist.push((10_000_000, 1000));
        let d = next_difficulty(&hist, 1000);
        assert!(
            d > 850,
            "one far-future timestamp must not collapse difficulty: {d}"
        );
        let mut hist: Vec<(u64, u128)> = (0..100).map(|i| (i * 60, 1000)).collect();
        hist.push((0, 1000));
        assert!(next_difficulty(&hist, 1000) <= 1100);
    }

    // ---- QUBIQOIN additions ----

    /// The upstream function, copied verbatim (krypton-core/src/difficulty.rs at
    /// the derivation baseline), as the reference of the differential test.
    fn upstream_next_difficulty(history: &[(u64, u128)], initial: u128) -> u128 {
        if history.len() < 7 {
            return initial;
        }
        let n = (history.len() - 1).min(WINDOW);
        let h = &history[history.len() - n - 1..];
        let t = TARGET_SPACING as u128;
        let mut weighted: u128 = 0;
        let mut sum_d: u128 = 0;
        let mut prev_ts = h[0].0;
        for (i, &(ts, d)) in h.iter().enumerate().skip(1) {
            let this_ts = ts.max(prev_ts + 1);
            let solve = (this_ts - prev_ts).min(6 * TARGET_SPACING) as u128;
            prev_ts = this_ts;
            weighted += solve * i as u128;
            sum_d = sum_d.saturating_add(d);
        }
        let n = n as u128;
        let floor = n * n * t / 20;
        let weighted = weighted.max(floor).max(1);
        let next = sum_d.saturating_mul(t).saturating_mul(n + 1) / (2 * weighted);
        next.max(MIN_DIFFICULTY)
    }

    fn xorshift(s: &mut u64) -> u64 {
        *s ^= *s << 13;
        *s ^= *s >> 7;
        *s ^= *s << 17;
        *s
    }

    #[test]
    fn identical_to_upstream_on_random_histories() {
        let mut s = 0x243F_6A88_85A3_08D3u64;
        for case in 0..20_000 {
            let len = (xorshift(&mut s) % 200) as usize;
            let style = xorshift(&mut s) % 5;
            let mut ts = xorshift(&mut s) % 2_000_000_000;
            let mut hist = Vec::with_capacity(len);
            for _ in 0..len {
                let step = match style {
                    // Regular blocks.
                    0 => 30 + xorshift(&mut s) % 60,
                    // Bursts and stalls.
                    1 => xorshift(&mut s) % 2000,
                    // Equal timestamps.
                    2 => 0,
                    // Out-of-order timestamps.
                    _ => xorshift(&mut s) % 400,
                };
                ts = if style >= 3 && xorshift(&mut s).is_multiple_of(3) {
                    ts.saturating_sub(step)
                } else {
                    ts + step
                };
                let d = match xorshift(&mut s) % 4 {
                    0 => 1,
                    1 => (xorshift(&mut s) % 1_000_000) as u128,
                    2 => xorshift(&mut s) as u128 * xorshift(&mut s) as u128,
                    _ => u128::MAX >> (xorshift(&mut s) % 128),
                };
                hist.push((ts, d));
            }
            let initial = 1 + (xorshift(&mut s) % 1_000_000) as u128;
            assert_eq!(
                next_difficulty(&hist, initial),
                upstream_next_difficulty(&hist, initial),
                "case {case}, history of {len}"
            );
        }
    }

    #[test]
    fn specification_rules() {
        // Fewer than 7 entries: the initial difficulty.
        for len in 0..7u64 {
            let hist: Vec<(u64, u128)> = (0..len).map(|i| (i * 60, 5)).collect();
            assert_eq!(next_difficulty(&hist, 777), 777);
        }
        // A perfectly regular chain keeps its difficulty.
        for len in [7usize, 8, 50, 91, 92, 200] {
            let hist: Vec<(u64, u128)> = (0..len as u64).map(|i| (i * 60, 1000)).collect();
            assert_eq!(next_difficulty(&hist, 1), 1000, "history of {len}");
        }
        // Only the last 91 entries matter.
        let mut hist: Vec<(u64, u128)> = (0..300u64).map(|i| (i * 60, 1000)).collect();
        let want = next_difficulty(&hist[300 - 91..], 1);
        for e in hist.iter_mut().take(300 - 91) {
            *e = (0, u128::MAX);
        }
        assert_eq!(next_difficulty(&hist, 1), want);
        // Hand-computed case, n = 6: solve times 60, 60, 120, 60, 360 (clamped
        // from 1000), 1 (timestamp not after its predecessor).
        let hist = [
            (1000u64, 100u128),
            (1060, 100),
            (1120, 200),
            (1240, 300),
            (1300, 400),
            (2300, 500),
            (2000, 600),
        ];
        let weighted = 60 + 60 * 2 + 120 * 3 + 60 * 4 + 360 * 5 + 6;
        let sum_d = 100 + 200 + 300 + 400 + 500 + 600u128;
        assert_eq!(weighted, 2586);
        assert_eq!(
            next_difficulty(&hist, 1),
            sum_d * 60 * 7 / (2 * weighted as u128)
        );
        assert_eq!(next_difficulty(&hist, 1), 170);
        // The minimum is 1 and extreme inputs neither overflow nor panic.
        let hist = [(0u64, 0u128); 7];
        assert_eq!(next_difficulty(&hist, 9), 1);
        let hist = [(u64::MAX, u128::MAX); 120];
        assert!(next_difficulty(&hist, 9) >= 1);
        let hist: Vec<(u64, u128)> = (0..120u64).map(|i| (u64::MAX - i, u128::MAX)).collect();
        assert!(next_difficulty(&hist, 9) >= 1);
    }

    #[test]
    fn timestamp_overflow_is_reported_not_wrapped() {
        // Agrees with next_difficulty wherever nothing overflows.
        let regular: Vec<(u64, u128)> = (0..100u64).map(|i| (i * 60, 1000)).collect();
        assert_eq!(checked_next_difficulty(&regular, 1), Some(1000));
        assert_eq!(checked_next_difficulty(&regular[..3], 5), Some(5));
        // u64::MAX as the newest timestamp has no successor to compute: fine.
        let mut hist = regular.clone();
        hist.push((u64::MAX, 1000));
        assert_eq!(
            checked_next_difficulty(&hist, 1),
            Some(next_difficulty(&hist, 1))
        );
        // u64::MAX followed by another entry: t + 1 overflows.
        hist.push((5, 1000));
        assert_eq!(checked_next_difficulty(&hist, 1), None);
        assert!(next_difficulty(&hist, 1) >= 1);
        // The same when the maximum is only reached by the strictly-increasing rule.
        let mut hist: Vec<(u64, u128)> = (0..8u64).map(|i| (u64::MAX - 3 + i.min(2), 7)).collect();
        assert_eq!(checked_next_difficulty(&hist, 1), None);
        // Outside the window it does not matter.
        hist.extend(regular.iter().copied());
        assert_eq!(checked_next_difficulty(&hist, 1), Some(1000));
        // With fewer than 7 entries the timestamps are not looked at.
        assert_eq!(checked_next_difficulty(&[(u64::MAX, 1); 6], 3), Some(3));
    }
}
