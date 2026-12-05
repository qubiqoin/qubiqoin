// Derived from Genoryn Krypton (kryptond/src/stats.rs); see NOTICE.

//! Network statistics for dashboards: a compact per-block summary kept in
//! memory (built once, extended block by block, rolled back on
//! reorganizations) and aggregated into at most `MAX_POINTS` buckets per
//! request. Also the source of the mining figures of `/v1/health` and
//! `/v1/miner/{address}`.
//!
//! Hash rates are estimates and are the only floating-point numbers the
//! node produces; no amount is ever computed in floating point.

use crate::chain::ChainStore;
use qubiqoin_core::Hash32;
use qubiqoin_core::emission::issued_through;
use qubiqoin_core::reward::share_difficulty;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

const MAX_POINTS: usize = 240;
/// Blocks over which the credited work per payout address is measured.
pub const CONCENTRATION_WINDOW: u64 = 720;
/// A day of blocks.
pub const DAY_WINDOW: u64 = 1_440;
/// Blocks of the average block time in `/v1/info`.
pub const BLOCK_TIME_WINDOW: usize = 90;

#[derive(Clone)]
struct BlockStat {
    hash: Hash32,
    /// Commitment whose header became this block.
    finder: Hash32,
    time: u64,
    difficulty: u128,
    /// Credited shares, the block's own header included.
    shares: u32,
    txs: u32,
    fees: u64,
    pool_after: u64,
    /// (miner commitment, credited weight) of this block: its own header
    /// and every share, weights capped as the reward rule caps them.
    credits: Vec<(Hash32, u128)>,
}

#[derive(Default)]
pub struct Stats {
    blocks: Vec<BlockStat>,
}

impl Stats {
    /// Brings the cache in line with the main chain (cheap when nothing changed).
    pub fn refresh(&mut self, chain: &dyn ChainStore) {
        let tip = chain.tip().height();
        while let Some(last) = self.blocks.last() {
            let h = self.blocks.len() as u64 - 1;
            if h <= tip && chain.main_hash(h).ok().flatten() == Some(last.hash) {
                break;
            }
            self.blocks.pop();
        }
        for h in self.blocks.len() as u64..=tip {
            let Ok(Some(b)) = chain.block_at(h) else {
                break;
            };
            let hash = b.hash();
            let info = chain.block_info(&hash).ok().flatten();
            let d = b.header.difficulty.max(1);
            let cap = d.saturating_mul(qubiqoin_core::params::MAX_SHARE_WEIGHT);
            let mut credits: Vec<(Hash32, u128)> = Vec::new();
            if h > 0 {
                credits.push((b.header.miner, d));
                for s in &b.shares {
                    credits.push((s.miner, s.difficulty.min(cap)));
                }
            }
            self.blocks.push(BlockStat {
                hash,
                finder: b.header.miner,
                time: b.header.timestamp,
                difficulty: b.header.difficulty,
                shares: b.shares.len() as u32 + (h > 0) as u32,
                txs: b.txs.len() as u32,
                fees: info.as_ref().map_or(0, |i| i.fees),
                pool_after: info.as_ref().map_or(0, |i| i.pool_after),
                credits,
            });
        }
    }

    pub fn height(&self) -> u64 {
        self.blocks.len().saturating_sub(1) as u64
    }

    /// Distinct payout commitments credited over the last `window` blocks.
    pub fn active_miners(&self, window: u64) -> usize {
        let n = self.blocks.len();
        let from = n.saturating_sub(window as usize).max(1);
        self.blocks
            .get(from.min(n)..)
            .unwrap_or(&[])
            .iter()
            .flat_map(|b| b.credits.iter().map(|c| &c.0))
            .collect::<HashSet<_>>()
            .len()
    }

    /// Hash rate over the `window` blocks ending `back` blocks before the
    /// tip, estimated from credited shares: every credited share, the
    /// block's own header included, stands for `share_difficulty` hashes on
    /// average.
    pub fn hashrate_at(&self, window: usize, back: usize) -> f64 {
        let n = self.blocks.len().saturating_sub(back);
        if n < 3 {
            return 0.0;
        }
        let from = n.saturating_sub(window).max(2);
        let (Some(s), Some(before)) = (self.blocks.get(from..n), self.blocks.get(from - 1)) else {
            return 0.0;
        };
        let dt = s
            .last()
            .map(|b| b.time)
            .unwrap_or(0)
            .saturating_sub(before.time);
        let work: f64 = s
            .iter()
            .map(|b| share_difficulty(b.difficulty) as f64 * b.shares as f64)
            .sum();
        work / dt.max(1) as f64
    }

    pub fn hashrate(&self, window: usize) -> f64 {
        self.hashrate_at(window, 0)
    }

    /// The average block time: seconds between consecutive blocks, over the
    /// last `window` intervals, and how many intervals that was.
    ///
    /// An interval is the time from one block to the next. The interval
    /// from the genesis block to block 1 is never one of them: the genesis
    /// timestamp is fixed when a network is defined, so that interval is
    /// the wait before the first miner started, not a block time. A chain
    /// of height `h` therefore has `h - 1` intervals, and the average is
    /// over the last `min(window, h - 1)` of them. `None` below height 2,
    /// where there is no interval to average.
    pub fn block_time(&self, window: usize) -> Option<(f64, usize)> {
        let n = self.blocks.len();
        let last = n.checked_sub(1)?;
        // Never before block 1.
        let from = last.saturating_sub(window).max(1);
        let intervals = last.checked_sub(from).filter(|i| *i > 0)?;
        let span = self
            .blocks
            .get(last)?
            .time
            .saturating_sub(self.blocks.get(from)?.time);
        Some((span as f64 / intervals as f64, intervals))
    }

    /// Credited work per payout commitment over the last `window` blocks:
    /// (per commitment, total).
    pub fn credited_work(&self, window: u64) -> (HashMap<Hash32, u128>, u128) {
        let n = self.blocks.len();
        let from = n.saturating_sub(window as usize).max(1);
        let mut by: HashMap<Hash32, u128> = HashMap::new();
        let mut total = 0u128;
        for b in self.blocks.get(from.min(n)..).unwrap_or(&[]) {
            for (m, w) in &b.credits {
                let e = by.entry(*m).or_default();
                *e = e.saturating_add(*w);
                total = total.saturating_add(*w);
            }
        }
        (by, total)
    }

    /// Shares (the block's own header included) and blocks found by
    /// `miner` over the last `window` blocks, and its part of the credited
    /// work in parts per million.
    pub fn miner_activity(&self, miner: &Hash32, window: u64) -> (u64, u64, u64) {
        let n = self.blocks.len();
        let from = n.saturating_sub(window as usize).max(1);
        let mut shares = 0u64;
        let mut blocks = 0u64;
        for b in self.blocks.get(from.min(n)..).unwrap_or(&[]) {
            if b.finder == *miner {
                blocks += 1;
            }
            shares += b.credits.iter().filter(|c| c.0 == *miner).count() as u64;
        }
        let (by, total) = self.credited_work(window);
        let ppm = ppm(by.get(miner).copied().unwrap_or(0), total);
        (shares, blocks, ppm)
    }

    /// Bucketed series for blocks whose time is within `seconds` of the tip (0 = all).
    pub fn series(&self, seconds: u64) -> Value {
        let n = self.blocks.len();
        if n < 2 {
            return json!([]);
        }
        let Some(tip) = self.blocks.last() else {
            return json!([]);
        };
        // Block 1's interval includes the wait before launch: start after it.
        let first_useful = 2.min(n - 1);
        let start = if seconds == 0 {
            first_useful
        } else {
            let cut = tip.time.saturating_sub(seconds);
            self.blocks
                .partition_point(|b| b.time < cut)
                .max(first_useful)
        };
        let Some(range) = self.blocks.get(start..) else {
            return json!([]);
        };
        if range.is_empty() {
            return json!([]);
        }
        let per = range.len().div_ceil(MAX_POINTS).max(1);
        let mut out = Vec::new();
        let mut first = start;
        for chunk in range.chunks(per) {
            let (Some(prev), Some(last)) = (self.blocks.get(first - 1), chunk.last()) else {
                break;
            };
            let dt = last.time.saturating_sub(prev.time).max(1);
            // Hashrate over at least 10 blocks: single blocks are too noisy to plot.
            let end = first + chunk.len();
            let from = end.saturating_sub(chunk.len().max(10)).max(1);
            let hr_dt = last
                .time
                .saturating_sub(self.blocks.get(from - 1).map_or(0, |b| b.time))
                .max(1);
            let work: f64 = self
                .blocks
                .get(from..end)
                .unwrap_or(&[])
                .iter()
                .map(|b| share_difficulty(b.difficulty) as f64 * b.shares as f64)
                .sum();
            let miners: HashSet<&Hash32> = chunk
                .iter()
                .flat_map(|b| b.credits.iter().map(|c| &c.0))
                .collect();
            let height = (first + chunk.len() - 1) as u64;
            out.push(json!({
                "height": height,
                "time": last.time,
                "difficulty": (chunk.iter().map(|b| b.difficulty).fold(0u128, |a, d| a.saturating_add(d)) / chunk.len() as u128).to_string(),
                "hashrate": work / hr_dt as f64,
                "block_time": dt as f64 / chunk.len() as f64,
                "issued": issued_through(height),
                "pool": last.pool_after,
                "shares": chunk.iter().map(|b| b.shares as u64).sum::<u64>(),
                "miners": miners.len(),
                "txs": chunk.iter().map(|b| b.txs as u64).sum::<u64>(),
                "fees": chunk.iter().map(|b| b.fees).fold(0u64, |a, f| a.saturating_add(f)),
            }));
            first += chunk.len();
        }
        json!(out)
    }
}

/// `part / total` in parts per million, in integers.
pub fn ppm(part: u128, total: u128) -> u64 {
    if total == 0 {
        return 0;
    }
    // Scale both down together when the product would not fit.
    let (mut p, mut t) = (part, total);
    while p > u128::MAX / 1_000_000 {
        p >>= 1;
        t >>= 1;
    }
    if t == 0 {
        return 0;
    }
    u64::try_from(p * 1_000_000 / t).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_per_million_are_exact_in_integers() {
        assert_eq!(ppm(0, 0), 0);
        assert_eq!(ppm(1, 2), 500_000);
        assert_eq!(ppm(1, 3), 333_333);
        assert_eq!(ppm(7, 7), 1_000_000);
        assert_eq!(ppm(u128::MAX / 2, u128::MAX), 499_999);
    }

    #[test]
    fn an_empty_cache_answers_without_panicking() {
        let s = Stats::default();
        assert_eq!(s.hashrate(60), 0.0);
        assert_eq!(s.block_time(90), None);
        assert_eq!(s.active_miners(10), 0);
        assert_eq!(s.series(0), json!([]));
        assert_eq!(s.miner_activity(&[1; 32], 720), (0, 0, 0));
    }

    fn chain_with_times(times: &[u64]) -> Stats {
        Stats {
            blocks: times
                .iter()
                .enumerate()
                .map(|(i, t)| BlockStat {
                    hash: [i as u8; 32],
                    finder: [1; 32],
                    time: *t,
                    difficulty: 200,
                    shares: 1,
                    txs: 0,
                    fees: 0,
                    pool_after: 0,
                    credits: Vec::new(),
                })
                .collect(),
        }
    }

    /// The finding of the website run: a network whose genesis timestamp is
    /// hours older than its first block showed a block time of many minutes
    /// (and a degraded status) for its first ninety blocks.
    #[test]
    fn the_wait_before_the_first_block_is_not_a_block_time() {
        // Genesis at 0; the first block ten hours later; then one a minute.
        let mut times = vec![0u64, 36_000];
        assert_eq!(chain_with_times(&times[..1]).block_time(90), None);
        assert_eq!(
            chain_with_times(&times).block_time(90),
            None,
            "one block: no interval between two mined blocks yet"
        );
        for i in 1..=100u64 {
            times.push(36_000 + 60 * i);
            let s = chain_with_times(&times);
            let (avg, intervals) = s.block_time(90).unwrap();
            assert_eq!(avg, 60.0, "at height {}", times.len() - 1);
            assert_eq!(intervals as u64, i.min(90));
        }
        // A shorter window is over its own intervals only.
        let s = chain_with_times(&[0, 36_000, 36_010, 36_030, 36_060]);
        assert_eq!(s.block_time(2), Some((25.0, 2)));
        assert_eq!(s.block_time(90), Some((20.0, 3)));
    }
}
