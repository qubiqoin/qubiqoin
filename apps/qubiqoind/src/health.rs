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
        "peers_min": 1,
    })
}

/// The indicators a status is derived from.
#[derive(Clone, Debug, Default)]
pub struct Indicators {
    pub blocks: u64,
    pub block_time_avg: f64,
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
    // The first blocks of a chain say nothing about its rhythm.
    if i.blocks >= 20 {
        if i.block_time_avg > BLOCK_TIME_MAX {
            degraded.push(format!(
                "blocks arrive every {:.0} s on average, above {BLOCK_TIME_MAX:.0} s",
                i.block_time_avg
            ));
        }
        if i.block_time_avg < BLOCK_TIME_MIN {
            degraded.push(format!(
                "blocks arrive every {:.0} s on average, below {BLOCK_TIME_MIN:.0} s",
                i.block_time_avg
            ));
        }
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
        c.clamp(i64::MIN as f64, i64::MAX as f64) as i64
    });
    let block_time_avg = s.block_time_avg(crate::stats::BLOCK_TIME_WINDOW);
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
    // A seed is a name that resolves to ordinary nodes. This node does not
    // know which of its peers came from which seed (the network layer keeps
    // addresses to itself), so the state is what the configuration says.
    let seeds: Vec<Value> = n
        .options
        .seeds
        .iter()
        .map(|s| json!({"seed": s, "state": "configured"}))
        .collect();

    let indicators = Indicators {
        blocks,
        block_time_avg,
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
        "block_time_avg": block_time_avg,
        "top1_share_ppm": top1,
        "top3_share_ppm": top3,
        "reorgs_24h": {"count": reorg_count, "max_depth": reorg_max},
        "nodes_observed": map.len(),
        "versions": versions,
        "seeds": seeds,
        "seed_resolutions": st.counters.seed_resolutions,
        "peers": st.outbound + st.inbound,
        "status": status,
        "reasons": reasons,
        "thresholds": thresholds(),
    }))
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
            block_time_avg: 61.0,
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
                    block_time_avg: 130.0,
                    ..healthy()
                },
                "degraded",
            ),
            (
                Indicators {
                    block_time_avg: 20.0,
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
            block_time_avg: 1.0,
            top1_share_ppm: 1_000_000,
            top3_share_ppm: 1_000_000,
            ..healthy()
        };
        assert_eq!(status_of(&i).0, "ok");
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
