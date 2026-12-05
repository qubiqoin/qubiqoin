//! `GET /v1/health`: indicators computed from chain data and from what this
//! node observes, together with the thresholds that produced the status.
//!
//! There is deliberately no percentage score: a single number would hide
//! which indicator is off. The answer lists every indicator, every
//! threshold and the reasons for a status other than `ok`. The thresholds
//! are this software's published opinion, not consensus, and a reader may
//! apply their own.

use crate::api::{ApiError, R};
use crate::node::Node;
use crate::stats::{CONCENTRATION_WINDOW, DAY_WINDOW, ppm};
use axum::Json;
use axum::extract::State;
use qubiqoin_core::difficulty::TARGET_SPACING;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Average block time below which the chain is called fast (seconds).
pub const BLOCK_TIME_MIN: f64 = TARGET_SPACING as f64 / 2.0;
/// Average block time above which the chain is called slow (seconds).
pub const BLOCK_TIME_MAX: f64 = TARGET_SPACING as f64 * 2.0;
/// One payout address credited with at least this part of the work over
/// the window is a warning: it could out-mine everyone else together.
pub const TOP1_WARNING_PPM: u64 = 500_000;
/// One payout address credited with at least this part is worth noting.
pub const TOP1_DEGRADED_PPM: u64 = 333_334;
/// The three largest payout addresses together.
pub const TOP3_DEGRADED_PPM: u64 = 750_000;
/// A reorganization this deep within 24 hours is a warning.
pub const REORG_WARNING_DEPTH: u64 = 6;
/// A reorganization this deep within 24 hours is worth noting.
pub const REORG_DEGRADED_DEPTH: u64 = 3;
/// The hash rate fell by at least this much in 24 hours (parts per million
/// of the earlier rate, negative).
pub const HASHRATE_DROP_DEGRADED_PPM: i64 = -500_000;
/// Blocks over which the hash rate is estimated.
pub const HASHRATE_WINDOW: usize = 60;
/// Block intervals the average block time must cover before it is judged.
/// Fewer say too little: with exponential block times the average of 20
/// intervals is outside half to double the target about once in 2,000.
pub const BLOCK_TIME_MIN_INTERVALS: usize = 20;
/// Blocks a chain must have before the concentration of work is judged.
pub const CONCENTRATION_MIN_BLOCKS: u64 = 20;

pub fn thresholds() -> Value {
    json!({
        "block_time_min": BLOCK_TIME_MIN,
        "block_time_max": BLOCK_TIME_MAX,
        "top1_share_warning_ppm": TOP1_WARNING_PPM,
        "top1_share_degraded_ppm": TOP1_DEGRADED_PPM,
        "top3_share_degraded_ppm": TOP3_DEGRADED_PPM,
        "reorg_warning_depth": REORG_WARNING_DEPTH,
        "reorg_degraded_depth": REORG_DEGRADED_DEPTH,
        "hashrate_change_24h_degraded_ppm": HASHRATE_DROP_DEGRADED_PPM,
        "concentration_window_blocks": CONCENTRATION_WINDOW,
        "hashrate_window_blocks": HASHRATE_WINDOW,
        "block_time_window_blocks": crate::stats::BLOCK_TIME_WINDOW,
        "block_time_min_intervals": BLOCK_TIME_MIN_INTERVALS,
        "concentration_min_blocks": CONCENTRATION_MIN_BLOCKS,
        "peers_min": 1,
    })
}

/// The indicators a status is derived from.
#[derive(Clone, Debug, Default)]
pub struct Indicators {
    pub blocks: u64,
    /// The average block time and the intervals it is over (see
    /// `Stats::block_time`); `None` below height 2.
    pub block_time: Option<(f64, usize)>,
    pub hashrate_change_24h_ppm: Option<i64>,
    pub top1_share_ppm: u64,
    pub top3_share_ppm: u64,
    pub reorg_max_depth: u64,
    pub peers: usize,
    pub partition_suspected: bool,
}

/// `ok`, `degraded` or `warning`, with the reasons. Pure: the same
/// indicators always give the same answer.
pub fn status_of(i: &Indicators) -> (&'static str, Vec<String>) {
    let mut warning = Vec::new();
    let mut degraded = Vec::new();
    // The rhythm of the chain is judged from the time between mined blocks
    // (never the wait from the genesis timestamp to block 1), and only once
    // enough intervals exist.
    if let Some((avg, intervals)) = i.block_time
        && intervals >= BLOCK_TIME_MIN_INTERVALS
    {
        if avg > BLOCK_TIME_MAX {
            degraded.push(format!(
                "the last {intervals} blocks arrived {avg:.0} s apart on average, above {BLOCK_TIME_MAX:.0} s"
            ));
        }
        if avg < BLOCK_TIME_MIN {
            degraded.push(format!(
                "the last {intervals} blocks arrived {avg:.0} s apart on average, below {BLOCK_TIME_MIN:.0} s"
            ));
        }
    }
    // The first blocks of a chain say nothing about who mines it.
    if i.blocks >= CONCENTRATION_MIN_BLOCKS {
        if i.top1_share_ppm >= TOP1_WARNING_PPM {
            warning.push(format!(
                "one payout address was credited with {} ppm of the work of the last {CONCENTRATION_WINDOW} blocks",
                i.top1_share_ppm
            ));
        } else if i.top1_share_ppm >= TOP1_DEGRADED_PPM {
            degraded.push(format!(
                "one payout address was credited with {} ppm of the work of the last {CONCENTRATION_WINDOW} blocks",
                i.top1_share_ppm
            ));
        }
        if i.top3_share_ppm >= TOP3_DEGRADED_PPM && i.top1_share_ppm < TOP1_WARNING_PPM {
            degraded.push(format!(
                "three payout addresses were credited with {} ppm of the work of the last {CONCENTRATION_WINDOW} blocks",
                i.top3_share_ppm
            ));
        }
    }
    if i.reorg_max_depth >= REORG_WARNING_DEPTH {
        warning.push(format!(
            "a reorganization of {} blocks in the last 24 hours",
            i.reorg_max_depth
        ));
    } else if i.reorg_max_depth >= REORG_DEGRADED_DEPTH {
        degraded.push(format!(
            "a reorganization of {} blocks in the last 24 hours",
            i.reorg_max_depth
        ));
    }
    if i.hashrate_change_24h_ppm
        .is_some_and(|c| c <= HASHRATE_DROP_DEGRADED_PPM)
    {
        degraded.push("the hash rate fell by half or more in 24 hours".into());
    }
    if i.partition_suspected {
        warning.push("this node suspects it is cut off from part of the network".into());
    }
    if i.peers == 0 {
        degraded.push("this node has no peers".into());
    }
    if !warning.is_empty() {
        warning.extend(degraded);
        ("warning", warning)
    } else if !degraded.is_empty() {
        ("degraded", degraded)
    } else {
        ("ok", vec![])
    }
}

pub fn health_value(n: &Node) -> R<Value> {
    {
        let mut s = n.stats.lock();
        s.refresh(&*n.chain);
    }
    let s = n.stats.lock();
    let blocks = s.height();
    let hashrate = s.hashrate(HASHRATE_WINDOW);
    let earlier = s.hashrate_at(HASHRATE_WINDOW, DAY_WINDOW as usize);
    let change = (blocks > DAY_WINDOW + HASHRATE_WINDOW as u64 && earlier > 0.0).then(|| {
        let c = (hashrate - earlier) / earlier * 1_000_000.0;
        // Kept inside what every JSON reader holds exactly.
        c.clamp(-1e15, 1e15) as i64
    });
    let block_time = s.block_time(crate::stats::BLOCK_TIME_WINDOW);
    let (by, total) = s.credited_work(CONCENTRATION_WINDOW);
    drop(s);
    let mut work: Vec<u128> = by.into_values().collect();
    work.sort_unstable_by(|a, b| b.cmp(a));
    let top1 = ppm(work.first().copied().unwrap_or(0), total);
    let top3 = ppm(
        work.iter().take(3).fold(0u128, |a, w| a.saturating_add(*w)),
        total,
    );

    let now = n.now();
    let (reorg_count, reorg_max) = {
        let r = n.reorgs.lock();
        let recent = r.iter().filter(|x| x.time.saturating_add(86_400) > now);
        recent.fold((0u64, 0u64), |(c, m), x| (c + 1, m.max(x.depth)))
    };

    let map = n.net.network_map();
    let mut versions: BTreeMap<String, u64> = BTreeMap::new();
    for o in &map {
        let v = o.user_agent.clone().unwrap_or_else(|| "unknown".into());
        *versions.entry(v).or_default() += 1;
    }
    let st = n.net.status();
    // Seeds in numbers and one state. The configuration is never echoed: a
    // seed can be configured by address, and no answer of this node holds
    // an address.
    let seeds = seeds_value(
        st.seeds_configured,
        st.seeds_resolving,
        st.counters.seed_resolutions,
        st.counters.seed_answers,
    );

    let indicators = Indicators {
        blocks,
        block_time,
        hashrate_change_24h_ppm: change,
        top1_share_ppm: top1,
        top3_share_ppm: top3,
        reorg_max_depth: reorg_max,
        peers: st.outbound + st.inbound,
        partition_suspected: st.partition_since.is_some(),
    };
    let (status, reasons) = status_of(&indicators);
    Ok(json!({
        "height": blocks,
        "hashrate": hashrate,
        "hashrate_change_24h_ppm": change,
        // Null below height 2. Over `block_time_window` intervals between
        // mined blocks; judged from `block_time_min_intervals` on.
        "block_time_avg": block_time.map(|b| b.0),
        "block_time_window": block_time.map_or(0, |b| b.1),
        "top1_share_ppm": top1,
        "top3_share_ppm": top3,
        "reorgs_24h": {"count": reorg_count, "max_depth": reorg_max},
        "nodes_observed": map.len(),
        "versions": versions,
        "seeds": seeds,
        "peers": st.outbound + st.inbound,
        "status": status,
        "reasons": reasons,
        "thresholds": thresholds(),
    }))
}

/// The DNS seeds as `/v1/health` shows them: counts and a state.
///
/// * `none`: no seed is configured (`--no-seeds`, or a network without);
/// * `not_asked`: configured, and this node has had no reason to ask yet;
/// * `resolving`: being asked now, with no answer so far;
/// * `answering`: at least one question was answered with addresses;
/// * `not_answering`: asked, and no question was ever answered.
pub fn seeds_value(configured: usize, resolving: bool, resolutions: u64, answers: u64) -> Value {
    let state = if configured == 0 {
        "none"
    } else if answers > 0 {
        "answering"
    } else if resolving {
        "resolving"
    } else if resolutions == 0 {
        "not_asked"
    } else {
        "not_answering"
    };
    json!({
        "configured": configured,
        "state": state,
        "resolutions": resolutions,
        "answers": answers,
    })
}

pub async fn health(State(n): State<Arc<Node>>) -> R<Json<Value>> {
    tokio::task::spawn_blocking(move || health_value(&n))
        .await
        .map_err(ApiError::internal)?
        .map(Json)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn healthy() -> Indicators {
        Indicators {
            blocks: 5_000,
            block_time: Some((61.0, 90)),
            hashrate_change_24h_ppm: Some(20_000),
            top1_share_ppm: 120_000,
            top3_share_ppm: 300_000,
            reorg_max_depth: 1,
            peers: 8,
            partition_suspected: false,
        }
    }

    #[test]
    fn a_quiet_chain_is_ok() {
        assert_eq!(status_of(&healthy()), ("ok", vec![]));
    }

    #[test]
    fn every_threshold_changes_the_status_and_says_why() {
        let cases: Vec<(Indicators, &str)> = vec![
            (
                Indicators {
                    block_time: Some((130.0, 90)),
                    ..healthy()
                },
                "degraded",
            ),
            (
                Indicators {
                    block_time: Some((20.0, 90)),
                    ..healthy()
                },
                "degraded",
            ),
            (
                Indicators {
                    top1_share_ppm: 400_000,
                    ..healthy()
                },
                "degraded",
            ),
            (
                Indicators {
                    top1_share_ppm: 510_000,
                    top3_share_ppm: 800_000,
                    ..healthy()
                },
                "warning",
            ),
            (
                Indicators {
                    top3_share_ppm: 760_000,
                    ..healthy()
                },
                "degraded",
            ),
            (
                Indicators {
                    reorg_max_depth: 3,
                    ..healthy()
                },
                "degraded",
            ),
            (
                Indicators {
                    reorg_max_depth: 6,
                    ..healthy()
                },
                "warning",
            ),
            (
                Indicators {
                    hashrate_change_24h_ppm: Some(-600_000),
                    ..healthy()
                },
                "degraded",
            ),
            (
                Indicators {
                    partition_suspected: true,
                    ..healthy()
                },
                "warning",
            ),
            (
                Indicators {
                    peers: 0,
                    ..healthy()
                },
                "degraded",
            ),
        ];
        for (i, want) in cases {
            let (status, reasons) = status_of(&i);
            assert_eq!(status, want, "{i:?}");
            assert!(!reasons.is_empty(), "{i:?}");
        }
    }

    #[test]
    fn a_young_chain_is_not_judged_by_its_first_blocks() {
        let i = Indicators {
            blocks: 5,
            block_time: Some((1.0, 4)),
            top1_share_ppm: 1_000_000,
            top3_share_ppm: 1_000_000,
            ..healthy()
        };
        assert_eq!(status_of(&i).0, "ok");
    }

    /// The finding of the website run: a block time is judged only from
    /// enough intervals between mined blocks, and the reason names them.
    #[test]
    fn the_block_time_is_judged_from_enough_intervals_and_says_how_many() {
        for (block_time, want) in [
            (None, "ok"),
            (Some((1_845.0, BLOCK_TIME_MIN_INTERVALS - 1)), "ok"),
            (Some((1_845.0, BLOCK_TIME_MIN_INTERVALS)), "degraded"),
            (Some((119.0, 90)), "ok"),
            (Some((31.0, 90)), "ok"),
        ] {
            let i = Indicators {
                block_time,
                ..healthy()
            };
            assert_eq!(status_of(&i).0, want, "{block_time:?}");
        }
        let (_, reasons) = status_of(&Indicators {
            block_time: Some((130.4, 57)),
            ..healthy()
        });
        assert_eq!(
            reasons,
            ["the last 57 blocks arrived 130 s apart on average, above 120 s"]
        );
    }

    #[test]
    fn seeds_are_counts_and_a_state_never_names() {
        let state = |c, r, n, a| {
            seeds_value(c, r, n, a)["state"]
                .as_str()
                .unwrap()
                .to_string()
        };
        assert_eq!(state(0, false, 0, 0), "none");
        assert_eq!(state(2, false, 0, 0), "not_asked");
        assert_eq!(state(2, true, 0, 0), "resolving");
        assert_eq!(state(2, false, 4, 0), "not_answering");
        assert_eq!(state(2, true, 4, 1), "answering");
        let v = seeds_value(2, false, 4, 1);
        let mut keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
        keys.sort();
        assert_eq!(keys, ["answers", "configured", "resolutions", "state"]);
    }

    #[test]
    fn the_thresholds_are_published_and_there_is_no_score() {
        let t = thresholds();
        for k in [
            "block_time_min",
            "block_time_max",
            "top1_share_warning_ppm",
            "top3_share_degraded_ppm",
            "reorg_warning_depth",
            "hashrate_change_24h_degraded_ppm",
        ] {
            assert!(t.get(k).is_some(), "{k}");
        }
        assert!(t.get("score").is_none());
    }
}
