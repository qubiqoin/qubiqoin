//! Rolling observations of the public, unfunded order book. Rows contain
//! amounts, not identities, and cannot create orders, trades or a market price.
use crate::quote;
use qubiqoin_wallet_core::{file, market::Action};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;

const DAY: u64 = 86_400;
const DAYS: usize = 30;
const STORE: &str = "daily-samples-v1";

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Terms {
    qbq_qubits: u64,
    btc_sats: u64,
}
impl Terms {
    fn valid(self) -> bool {
        const MAX: u64 = 2_100_000_000_000_000;
        (100_000..=MAX).contains(&self.qbq_qubits) && (2_000..=MAX).contains(&self.btc_sats)
    }
    fn cheaper(self, other: Self) -> bool {
        u128::from(self.btc_sats) * u128::from(other.qbq_qubits)
            < u128::from(other.btc_sats) * u128::from(self.qbq_qubits)
    }
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Sample {
    day: u64,
    at: u64,
    ask: Option<Terms>,
    bid: Option<Terms>,
    fx_cents: Option<u64>,
    fx_at: Option<u64>,
}
impl Sample {
    pub fn observe<'a>(
        at: u64,
        open: impl Iterator<Item = &'a Action>,
        fx: Option<&Value>,
    ) -> Self {
        let mut sample = Self {
            day: at / DAY * DAY,
            at,
            ask: None,
            bid: None,
            fx_cents: fx.and_then(|f| f["cents"].as_u64()),
            fx_at: fx.and_then(|f| f["at"].as_u64()),
        };
        for action in open {
            let p = Terms {
                qbq_qubits: action.qbq_qubits,
                btc_sats: action.btc_sats,
            };
            match action.side.as_str() {
                "sell" if sample.ask.is_none_or(|a| p.cheaper(a)) => sample.ask = Some(p),
                "buy" if sample.bid.is_none_or(|b| b.cheaper(p)) => sample.bid = Some(p),
                _ => {}
            }
        }
        sample
    }

    fn valid(self) -> bool {
        self.day == self.at / DAY * DAY
            && self.ask.is_none_or(Terms::valid)
            && self.bid.is_none_or(Terms::valid)
            && match (self.fx_cents, self.fx_at) {
                (None, None) => true,
                (Some(cents), Some(t)) => {
                    (1..100_000_000_000).contains(&cents)
                        && t > 0
                        && t <= self.at
                        && self.at - t < 120
                }
                _ => false,
            }
    }
}

#[derive(Clone, Default)]
pub(super) struct History(Vec<Sample>);

impl History {
    pub fn load(root: &Path) -> Self {
        let path = root.join(STORE);
        if let Some(rows) = quote::bounded::<Vec<Sample>>(&path, 16_384)
            && rows.len() <= DAYS
            && rows.iter().all(|r| r.valid())
            && rows.windows(2).all(|w| w[0].day < w[1].day)
        {
            return Self(rows);
        }
        if path.exists() {
            eprintln!("Ignoring invalid daily sample cache.");
        }
        Self::default()
    }

    fn append(&mut self, sample: Sample) {
        self.0
            .retain(|s| s.day < sample.day && sample.day - s.day < DAYS as u64 * DAY);
        self.0.push(sample);
    }

    pub fn snapshot(&self, current: Sample) -> Value {
        let mut copy = self.clone();
        copy.append(current);
        json!(copy.0)
    }

    // Only the timer calls this. A client reading the market can never
    // trigger a sync or influence the observation schedule.
    pub fn checkpoint(&mut self, sample: Sample) -> Option<Self> {
        if self.0.last().is_some_and(|prev| prev.at >= sample.at) {
            return None;
        }
        self.append(sample);
        Some(self.clone())
    }

    pub fn persist(&self, root: &Path) -> bool {
        serde_json::to_vec(&self.0)
            .is_ok_and(|bytes| file::write_atomic(&root.join(STORE), &bytes).is_ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_unfunded_extremes_are_independent_of_fx_and_side() {
        let ask = |side: &str, q, b| Action {
            kind: "publish".into(),
            id: String::new(),
            side: side.into(),
            qbq_qubits: q,
            btc_sats: b,
            created: 1_800_000_000,
            expires: 1_800_000_600,
            nonce: "ab".repeat(16),
        };
        let max = 2_100_000_000_000_000;
        let open = [
            ask("sell", max - 1, max),
            ask("sell", max, max - 1),
            ask("buy", max, max - 1),
            ask("buy", max - 1, max),
        ];
        let fx = json!({"cents":100,"at":1_800_000_010});
        let row = Sample::observe(1_800_000_020, open.iter(), Some(&fx));
        assert!(row.valid());
        assert_eq!(row.ask.unwrap().btc_sats, max - 1);
        assert_eq!(row.bid.unwrap().btc_sats, max);
        assert_eq!(row.fx_cents, Some(100));
        assert_eq!(row.fx_at, Some(1_800_000_010));
    }

    #[test]
    fn rolling_utc_observations_survive_restart_and_preserve_gaps() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let mut h = History::load(root);
        let sample = |n| Sample::observe(20_000 * DAY + n, std::iter::empty(), None);
        for i in 0..=31 {
            h.checkpoint(sample(i * DAY)).unwrap();
        }
        let last = h.checkpoint(sample(31 * DAY + 60)).unwrap();
        assert!(last.persist(root));
        let mut saved = History::load(root);
        assert_eq!(saved.0.len(), DAYS);
        assert_eq!(saved.0[0].day, sample(2 * DAY).day);
        assert_eq!(saved.0.last().unwrap().at, sample(31 * DAY + 60).at);
        assert!(saved.checkpoint(sample(31 * DAY)).is_none());
        assert_eq!(saved.snapshot(sample(0)), json!([sample(0)]));
        let rows = saved.snapshot(sample(33 * DAY));
        assert_eq!(rows.as_array().unwrap().len(), 29);
        assert_eq!(rows[28], json!(sample(33 * DAY)));
        assert!(rows[28]["ask"].is_null() && rows[28]["fx_at"].is_null());
        assert_eq!(saved.snapshot(sample(61 * DAY)), json!([sample(61 * DAY)]));
    }

    #[test]
    fn malformed_cache_never_produces_a_price() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let blank = json!(Sample::observe(20_000 * DAY, std::iter::empty(), None));
        let mut bad = blank.clone();
        bad["ask"] = json!({"btc_sats":2000,"qbq_qubits":0});
        let mut stale = blank.clone();
        stale["fx_cents"] = json!(100);
        stale["fx_at"] = json!(20_000 * DAY - 120);
        for row in [
            json!([bad]),
            json!([blank, blank]),
            json!([stale]),
            json!({"broken":1}),
        ] {
            std::fs::write(root.join(STORE), row.to_string()).unwrap();
            assert!(History::load(root).0.is_empty());
        }
    }
}
