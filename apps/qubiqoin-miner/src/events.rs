// Derived from Genoryn Krypton (apps/krypton-miner/src/main.rs: the `start`,
// `status`, `share`, `block` and `stopped` JSON lines and `fmt_rate`); the
// states and the `error` event are new. See NOTICE.

//! What the miner reports, to a person or to a program.
//!
//! Without `--json` the miner writes readable lines to standard error. With
//! `--json` it writes one JSON object per line to standard output (and
//! nothing else there); the schema is documented in `docs/mining/README.md`
//! and summarised here. Every object has `"event"`:
//!
//! | `event` | Fields |
//! |---|---|
//! | `started` | `version`, `node`, `address`, `network`, `backend` (as requested), `pid` |
//! | `device` | `backend` (`cpu`, `cuda`, `opencl`), `index`, `name`, `memory_mib` (CUDA), `threads` (CPU) |
//! | `state` | `state` and state-specific fields (below) |
//! | `dataset` | `epoch`, `backend`, `seconds` (cache and dataset), `dataset_bytes` |
//! | `hashrate` | `hashrate_hs`, `interval_hashes`, `interval_mining_secs`, `interval_secs`, `device`, the totals (below), `network_hashrate_hs`, `network_fraction`, `unpaid` |
//! | `share` | `result` (`accepted`, `stale`, `rejected`), `reason` (not for `accepted`), `height`, `hash` (accepted) |
//! | `block` | `height`, `hash` |
//! | `telemetry` | `source` (`nvml`), `gpus`: one object per NVIDIA card (see [`crate::telemetry`]); absent without the NVIDIA driver |
//! | `error` | `fatal` (bool), `code`, `message`, and `fallback` when the miner continues on another backend |
//! | `stopped` | `reason` (`stop`, `error`), `clean` (bool), and the totals |
//!
//! The totals are `hashes`, `mining_secs`, `uptime_secs`, `height`,
//! `accepted_shares` (shares and blocks), `blocks`, `stale_shares`,
//! `rejected_shares` and `last_share_at` (Unix seconds, 0 before the first).
//!
//! States (`state` events are written on every change, and again for every
//! retry while a state lasts):
//!
//! | `state` | Meaning | Extra fields |
//! |---|---|---|
//! | `checking_node` | No answer from the node yet, or it stopped answering | `attempt`, `retry_in_ms`, `reason` |
//! | `waiting_for_work` | The node answers, but not with work this miner accepts | `attempt`, `retry_in_ms`, `reason`, `code` |
//! | `preparing_dataset` | Building the epoch's cache and dataset; nothing is hashed | `epoch`, `backend` |
//! | `mining` | Searching | `height`, `difficulty`, `share_difficulty`, `epoch`, `job_id` |
//! | `paused` | Asked to pause on standard input | |
//! | `stopped` | Ended in order | |
//! | `error` | Ended by a fatal error | |
//!
//! A `hashrate` event is written only for time actually spent searching:
//! while the miner waits for the node or prepares a dataset there is no
//! hashrate to report, and none is made up.

use serde_json::{Value, json};
use std::io::Write as _;
use std::sync::Mutex;

/// The states a miner can be in. See the module documentation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    CheckingNode,
    PreparingDataset,
    WaitingForWork,
    Mining,
    Paused,
    Stopped,
    Error,
}

impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CheckingNode => "checking_node",
            Self::PreparingDataset => "preparing_dataset",
            Self::WaitingForWork => "waiting_for_work",
            Self::Mining => "mining",
            Self::Paused => "paused",
            Self::Stopped => "stopped",
            Self::Error => "error",
        }
    }
}

/// Where reports go. Shared by the mining loop, the reporter thread and the
/// standard-input watcher.
pub struct Output {
    json: bool,
    state: Mutex<Option<State>>,
}

impl Output {
    pub fn new(json: bool) -> Self {
        Self {
            json,
            state: Mutex::new(None),
        }
    }

    pub fn is_json(&self) -> bool {
        self.json
    }

    /// The state last announced.
    pub fn state(&self) -> Option<State> {
        self.state.lock().map(|s| *s).unwrap_or(None)
    }

    /// One JSON line on standard output (with `--json`), flushed, so a
    /// program reading the stream sees every event as it happens.
    fn emit(&self, v: &Value) {
        if !self.json {
            return;
        }
        let mut out = std::io::stdout().lock();
        // A closed pipe is not a reason to stop mining.
        let _ = writeln!(out, "{v}");
        let _ = out.flush();
    }

    /// A line for a person, on standard error (without `--json`).
    pub fn say(&self, text: &str) {
        if !self.json {
            eprintln!("{text}");
        }
    }

    /// An event with the given name; `fields` must be a JSON object.
    /// `human` is what a person reads instead.
    pub fn event(&self, name: &str, fields: Value, human: &str) {
        let mut v = json!({ "event": name });
        if let (Some(obj), Some(extra)) = (v.as_object_mut(), fields.as_object()) {
            for (k, x) in extra {
                obj.insert(k.clone(), x.clone());
            }
        }
        self.emit(&v);
        if !human.is_empty() {
            self.say(human);
        }
    }

    /// Announces a state. Written on every call: a state that lasts (a node
    /// that stays unreachable) is announced again for every retry.
    pub fn enter(&self, state: State, fields: Value, human: &str) {
        if let Ok(mut s) = self.state.lock() {
            *s = Some(state);
        }
        let mut v = json!({ "event": "state", "state": state.as_str() });
        if let (Some(obj), Some(extra)) = (v.as_object_mut(), fields.as_object()) {
            for (k, x) in extra {
                obj.insert(k.clone(), x.clone());
            }
        }
        self.emit(&v);
        if !human.is_empty() {
            self.say(human);
        }
    }

    /// An error. `fatal` errors end the miner.
    pub fn error(&self, fatal: bool, code: &str, message: &str, extra: Value) {
        let mut fields = json!({ "fatal": fatal, "code": code, "message": message });
        if let (Some(obj), Some(more)) = (fields.as_object_mut(), extra.as_object()) {
            for (k, x) in more {
                obj.insert(k.clone(), x.clone());
            }
        }
        self.event("error", fields, "");
        if !self.json {
            eprintln!("{}: {message}", if fatal { "error" } else { "warning" });
        }
    }
}

pub fn fmt_qbq(qubit: u64) -> String {
    format!("{}.{:08}", qubit / 100_000_000, qubit % 100_000_000)
}

pub fn fmt_rate(r: f64) -> String {
    if r >= 1e9 {
        format!("{:.2} GH/s", r / 1e9)
    } else if r >= 1e6 {
        format!("{:.2} MH/s", r / 1e6)
    } else if r >= 1e3 {
        format!("{:.2} kH/s", r / 1e3)
    } else {
        format!("{r:.2} H/s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_have_the_documented_names() {
        let names: Vec<&str> = [
            State::CheckingNode,
            State::PreparingDataset,
            State::WaitingForWork,
            State::Mining,
            State::Paused,
            State::Stopped,
            State::Error,
        ]
        .iter()
        .map(|s| s.as_str())
        .collect();
        assert_eq!(
            names,
            [
                "checking_node",
                "preparing_dataset",
                "waiting_for_work",
                "mining",
                "paused",
                "stopped",
                "error"
            ]
        );
        // Every state is in the module documentation and in the user guide.
        let guide = include_str!("../../../docs/mining/README.md");
        for n in names {
            assert!(guide.contains(&format!("`{n}`")), "{n} is not documented");
        }
    }

    #[test]
    fn a_state_is_remembered() {
        let out = Output::new(false);
        assert_eq!(out.state(), None);
        out.enter(State::CheckingNode, json!({}), "");
        assert_eq!(out.state(), Some(State::CheckingNode));
        out.enter(State::Mining, json!({"height": 5}), "");
        assert_eq!(out.state(), Some(State::Mining));
    }

    #[test]
    fn amounts_and_rates_are_formatted() {
        assert_eq!(fmt_qbq(0), "0.00000000");
        assert_eq!(fmt_qbq(123_456_789), "1.23456789");
        assert_eq!(fmt_qbq(500_000_000), "5.00000000");
        assert_eq!(fmt_rate(0.0), "0.00 H/s");
        assert_eq!(fmt_rate(1_500.0), "1.50 kH/s");
        assert_eq!(fmt_rate(2_500_000.0), "2.50 MH/s");
        assert_eq!(fmt_rate(3.2e9), "3.20 GH/s");
    }
}
