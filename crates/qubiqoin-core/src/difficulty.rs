//! Difficulty adjustment (specification section 8.4): a relative exponential
//! moving average with target spacing `T = 60` and averaging constant
//! `N = 60`, retargeted every block from the parent and the grandparent.
//!
//! ```text
//! blocks 1 and 2:  the initial difficulty
//! otherwise:       next = ceil( D * 3600 / (3540 + s) ), limited to [F, 2^128 - 1]
//!                  D = parent.difficulty, s = parent.timestamp - grandparent.timestamp
//!                  F = MIN_INITIAL_DIFFICULTY if initial >= MIN_INITIAL_DIFFICULTY, else 1
//! ```
//!
//! It replaced upstream's LWMA-1 before genesis (audit finding QBQ-C-2,
//! decision 0004). `s < 0` cannot occur on a valid chain (rule 2a of section
//! 8.2); [`checked_next_difficulty`] reports it so header validation rejects
//! the history, and [`next_difficulty`] treats it as `s = 0`.

use crate::params::MIN_INITIAL_DIFFICULTY;

pub const TARGET_SPACING: u64 = 60;
/// The averaging constant `N` of section 8.4 (committed by the genesis).
pub const AVERAGING_BLOCKS: u64 = 60;
/// Blocks before the parent that a node keeps and hands in as history
/// (`WINDOW + 1` entries with the parent). The rule reads the last two
/// entries and rule 2 of section 8.2 the last eleven; the depth is not a
/// consensus parameter.
pub const WINDOW: usize = 90;
/// No history yields a difficulty below this.
pub const MIN_DIFFICULTY: u128 = 1;

/// `N * T`.
const NT: u128 = (AVERAGING_BLOCKS * TARGET_SPACING) as u128;
/// `(N - 1) * T`.
const BASE: u128 = ((AVERAGING_BLOCKS - 1) * TARGET_SPACING) as u128;

/// The floor `F` of section 8.4 for a network with this initial difficulty:
/// `MIN_INITIAL_DIFFICULTY` if the initial difficulty is at least that,
/// otherwise 1. By section 2 that is `MIN_INITIAL_DIFFICULTY` on every
/// network except devnet, and 1 on devnet (initial difficulty 200).
pub fn floor(initial: u128) -> u128 {
    if initial >= MIN_INITIAL_DIFFICULTY {
        MIN_INITIAL_DIFFICULTY
    } else {
        MIN_DIFFICULTY
    }
}

/// `history` holds (timestamp, difficulty) of the most recent blocks, oldest
/// first, ending with the parent of the block being created; the genesis
/// block is an entry like any other.
///
/// Total: a parent dated before the grandparent, which no valid chain
/// contains, counts as `s = 0`. Validation uses [`checked_next_difficulty`],
/// which rejects that history.
pub fn next_difficulty(history: &[(u64, u128)], initial: u128) -> u128 {
    match history {
        [.., (t_gp, _), (t_p, d)] if history.len() >= 3 => {
            step(*d, t_p.saturating_sub(*t_gp)).max(floor(initial))
        }
        _ => initial,
    }
}

/// [`next_difficulty`], or `None` if the parent's timestamp is below the
/// grandparent's (`s < 0`), which a valid chain cannot contain.
pub fn checked_next_difficulty(history: &[(u64, u128)], initial: u128) -> Option<u128> {
    match history {
        [.., (t_gp, _), (t_p, _)] if history.len() >= 3 && t_p < t_gp => None,
        _ => Some(next_difficulty(history, initial)),
    }
}

/// `ceil(d * 3600 / (3540 + s))`, saturating at `2^128 - 1`, in 128-bit
/// arithmetic: `d = q * den + r`, so the quotient is `q * 3600 + ceil(r * 3600 / den)`
/// with `den < 2^65`, `r * 3600 < 2^77` and the tail at most 3600.
fn step(d: u128, s: u64) -> u128 {
    let den = BASE + s as u128;
    let (q, r) = (d / den, d % den);
    let tail = (r * NT).div_ceil(den);
    if q > (u128::MAX - tail) / NT {
        u128::MAX
    } else {
        q * NT + tail
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The definition, for inputs where `d * 3600` fits in u128.
    fn small(d: u128, s: u64) -> u128 {
        (d * NT).div_ceil(BASE + s as u128)
    }

    #[test]
    fn constants() {
        assert_eq!((NT, BASE), (3600, 3540));
        assert_eq!(floor(0), 1);
        assert_eq!(floor(200), 1);
        assert_eq!(floor(999_999), 1);
        assert_eq!(floor(1_000_000), 1_000_000);
        assert_eq!(floor(20_000_000), 1_000_000);
        assert_eq!(floor(6_000_000_000), 1_000_000);
    }

    #[test]
    fn blocks_one_and_two_have_the_initial_difficulty() {
        for len in 0..3u64 {
            let hist: Vec<(u64, u128)> = (0..len).map(|i| (i * 1000, 5)).collect();
            assert_eq!(next_difficulty(&hist, 777), 777);
            assert_eq!(checked_next_difficulty(&hist, 777), Some(777));
        }
        // Even with timestamps going backwards: they are not read.
        assert_eq!(checked_next_difficulty(&[(9, 1), (3, 1)], 777), Some(777));
    }

    #[test]
    fn hand_computed_steps() {
        let h = |s: u64, d: u128| [(0u64, 1u128), (1_000, 1), (1_000 + s, d)];
        // 60 s keeps the difficulty, 0 s raises it by 1/59 (rounded up),
        // 3,660 s halves it.
        assert_eq!(next_difficulty(&h(60, 6_000_000), 1), 6_000_000);
        assert_eq!(next_difficulty(&h(0, 5_900_000), 1), 6_000_000);
        assert_eq!(next_difficulty(&h(0, 5_900_001), 1), 6_000_002);
        assert_eq!(next_difficulty(&h(3_660, 6_000_000), 1), 3_000_000);
        // Rounding up: 1 rises to 2 after a solve time under 60 and stays at 1 after one of 60 or more.
        assert_eq!(next_difficulty(&h(59, 1), 1), 2);
        assert_eq!(next_difficulty(&h(60, 1), 1), 1);
        assert_eq!(next_difficulty(&h(1_000_000, 1), 1), 1);
        // Only the last two entries are read.
        let mut long: Vec<(u64, u128)> = (0..300u64).map(|i| (i * 7, u128::MAX)).collect();
        long.extend_from_slice(&h(120, 3_660_000)[1..]);
        assert_eq!(next_difficulty(&long, 1), 3_600_000);
    }

    #[test]
    fn the_floor_is_the_minimum_initial_difficulty_except_on_devnet() {
        let h = |s: u64, d: u128| [(0u64, 1u128), (1_000, 1), (1_000 + s, d)];
        // A long stall on a network that started at 20,000,000: no lower than 1,000,000.
        assert_eq!(
            next_difficulty(&h(1_000_000, 20_000_000), 20_000_000),
            1_000_000
        );
        assert_eq!(next_difficulty(&h(60, 1_000_000), 20_000_000), 1_000_000);
        // From the floor the rule rises again after a fast block (no trap).
        assert_eq!(next_difficulty(&h(0, 1_000_000), 20_000_000), 1_016_950);
        // Devnet (initial 200): the floor is 1, as in the research vectors.
        assert_eq!(next_difficulty(&h(100_000, 2_000), 200), 70);
        assert_eq!(next_difficulty(&h(1_000_000, 2_000), 200), 8);
        assert_eq!(next_difficulty(&h(0, 200), 200), 204);
    }

    #[test]
    fn extremes_neither_overflow_nor_wrap() {
        let h = |s: u64, d: u128| [(0u64, 1u128), (0, 1), (s, d)];
        assert_eq!(next_difficulty(&h(0, u128::MAX), 1), u128::MAX);
        assert_eq!(next_difficulty(&h(60, u128::MAX), 1), u128::MAX);
        // The largest solve time: a 65-bit denominator.
        // (2^128 - 1) * 3600 / (2^64 + 3539) lies strictly between
        // 3599 * 2^64 and 3600 * 2^64.
        let d = next_difficulty(&h(u64::MAX, u128::MAX), 1);
        assert!(d > 3599u128 << 64 && d < 3600u128 << 64, "{d}");
        assert_eq!(next_difficulty(&h(u64::MAX, 1), 1), 1);
    }

    #[test]
    fn a_parent_before_its_grandparent_is_reported_not_wrapped() {
        let hist = [(0u64, 1u128), (1_000, 7), (999, 6_000)];
        assert_eq!(checked_next_difficulty(&hist, 1), None);
        assert_eq!(next_difficulty(&hist, 1), small(6_000, 0));
        let hist = [(0u64, 1u128), (u64::MAX, 7), (0, 6_000)];
        assert_eq!(checked_next_difficulty(&hist, 1), None);
        // Equal timestamps are valid (s = 0).
        let hist = [(0u64, 1u128), (1_000, 7), (1_000, 5_900)];
        assert_eq!(checked_next_difficulty(&hist, 1), Some(6_000));
    }

    fn xorshift(s: &mut u64) -> u64 {
        *s ^= *s << 13;
        *s ^= *s >> 7;
        *s ^= *s << 17;
        *s
    }

    #[test]
    fn split_division_equals_the_plain_quotient() {
        let mut x = 0x243F_6A88_85A3_08D3u64;
        for case in 0..200_000 {
            let d = match xorshift(&mut x) % 3 {
                0 => (xorshift(&mut x) % 1_000_000_000) as u128,
                1 => xorshift(&mut x) as u128 * (xorshift(&mut x) % 1_000_000) as u128,
                _ => (u128::MAX / NT) >> (xorshift(&mut x) % 128),
            };
            let s = match xorshift(&mut x) % 3 {
                0 => xorshift(&mut x) % 200,
                1 => xorshift(&mut x) % 100_000,
                _ => xorshift(&mut x),
            };
            assert_eq!(step(d, s), small(d, s), "case {case}: d {d}, s {s}");
        }
    }
}
