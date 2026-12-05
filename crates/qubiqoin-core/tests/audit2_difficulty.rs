//! Pre-launch delta audit 2026-12-05 (docs/audit/2026-12-05-pre-launch-delta.md):
//! the difficulty rule A of decision 0004 (specification 8.2 rule 2a and 8.4)
//! in Rust against the Python reference implementation in `tools/refimpl`,
//! on adversarial histories.
//!
//! Every case is a history (timestamps that rise, stall, fall, or sit at the
//! ends of u64; difficulties at the floor, near the 128-bit overflow
//! boundary, at 2^128 - 1), an initial difficulty below, at and above
//! `MIN_INITIAL_DIFFICULTY`, and a child header whose timestamp and
//! difficulty are placed on the edges of rules 2, 2a and 4. Rust decides it
//! with `consensus::check_header` (everything before proof of work counts),
//! Python with `next_difficulty`, `next_difficulty_u128` and
//! `check_header_context`. The two must agree on the verdict and on the
//! difficulty the rule prescribes, and the Python 128-bit procedure must
//! equal its unbounded definition.
//!
//! Needs Python 3.9+ (`python`, `python3`, `py`, or `QBQ_AUDIT_PYTHON`);
//! without one it prints SKIPPED and passes, unless
//! `QBQ_AUDIT_REQUIRE_PYTHON=1`. A property that holds: enabled.

use qubiqoin_core::consensus::{ParentContext, check_header, median_time_past};
use qubiqoin_core::difficulty::{checked_next_difficulty, next_difficulty};
use qubiqoin_core::params::MIN_INITIAL_DIFFICULTY;
use qubiqoin_core::types::BlockHeader;
use qubiqoin_core::{CoreError, Network};
use qubiqoin_pow::{PowParams, Verifier};
use std::path::PathBuf;
use std::process::Command;

const DRIVER: &str = r#"
import sys, json
sys.path.insert(0, sys.argv[2])
from qbqref.errors import SpecError
from qbqref.difficulty import next_difficulty, next_difficulty_u128
from qbqref.header import Header, check_header_context

Z = bytes(32)
out = []
for line in open(sys.argv[1], encoding="ascii"):
    c = json.loads(line)
    hist = [(int(t), int(d)) for t, d in c["h"]]
    init = int(c["init"])
    try:
        exp = next_difficulty(hist, init)
        exp128 = next_difficulty_u128(hist, init)
        if exp != exp128:
            out.append("X u128 procedure %d != definition %d" % (exp128, exp))
            continue
        dtxt = str(exp)
    except SpecError:
        exp = None
        dtxt = "none"
    try:
        pt, pd = hist[-1]
        parent = Header(1, c["ph"], Z, Z, Z, Z, Z, Z, Z, Z, pt, pd, 0)
        child = Header(1, c["ph"] + 1, parent.block_hash(), Z, Z, Z, Z, Z, Z, Z, int(c["ts"]), int(c["d"]), 0)
        if exp is None:
            raise SpecError("history-goes-back")
        check_header_context(child, parent, hist, exp)
        verdict = "1"
    except SpecError:
        verdict = "0"
    except Exception as e:
        verdict = "X " + repr(e)
    out.append("%s d=%s" % (verdict, dtxt))
sys.stdout.write("\n".join(out) + "\n")
"#;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn python() -> Option<String> {
    let probe = "import sys; sys.exit(0 if sys.version_info >= (3, 9) else 1)";
    std::env::var("QBQ_AUDIT_PYTHON")
        .ok()
        .into_iter()
        .chain(["python", "python3", "py"].map(String::from))
        .find(|c| {
            Command::new(c)
                .args(["-c", probe])
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false)
        })
}

fn run_driver(lines: &[String]) -> Option<Vec<String>> {
    let Some(py) = python() else {
        assert!(
            std::env::var("QBQ_AUDIT_REQUIRE_PYTHON").is_err(),
            "no Python interpreter found and QBQ_AUDIT_REQUIRE_PYTHON is set"
        );
        eprintln!("SKIPPED: no Python 3.9+ interpreter found (set QBQ_AUDIT_PYTHON)");
        return None;
    };
    let dir = std::env::temp_dir();
    let stem = format!("qbq-audit2-difficulty-{}", std::process::id());
    let script = dir.join(format!("{stem}.py"));
    let input = dir.join(format!("{stem}.jsonl"));
    std::fs::write(&script, DRIVER).unwrap();
    std::fs::write(&input, lines.join("\n")).unwrap();
    let out = Command::new(py)
        .arg(&script)
        .arg(&input)
        .arg(repo_root().join("tools").join("refimpl"))
        .output()
        .unwrap();
    let _ = std::fs::remove_file(&script);
    let _ = std::fs::remove_file(&input);
    assert!(
        out.status.success(),
        "the reference driver failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Some(
        String::from_utf8(out.stdout)
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect(),
    )
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn u128(&mut self) -> u128 {
        (u128::from(self.next()) << 64) | u128::from(self.next())
    }
}

const NT: u128 = 3600;

fn difficulty(r: &mut Rng) -> u128 {
    let boundary = u128::MAX / NT;
    match r.below(16) {
        0 => 1,
        1 => 2,
        2 => MIN_INITIAL_DIFFICULTY - 1,
        3 => MIN_INITIAL_DIFFICULTY,
        4 => MIN_INITIAL_DIFFICULTY + 1,
        5 => 6_000_000_000,
        6 => u128::MAX,
        7 => u128::MAX - u128::from(r.below(4000)),
        8 => boundary
            .wrapping_add(u128::from(r.below(8000)))
            .wrapping_sub(4000),
        9 => (boundary * 3540 / 3600)
            .wrapping_add(u128::from(r.below(8000)))
            .wrapping_sub(4000),
        10 => r.u128(),
        11 => r.u128() >> r.below(128),
        12 => u128::from(r.next()),
        13 => u128::from(r.below(10_000_000)) + 1,
        14 => 3540 + u128::from(r.below(200)),
        _ => u128::from(r.below(70)) + 1,
    }
}

fn step(r: &mut Rng) -> u64 {
    match r.below(10) {
        0 | 1 => 0,
        2 => 1,
        3 => 59,
        4 => 60,
        5 => 61,
        6 => 3660,
        7 => r.below(1_000_000),
        8 => r.next() >> r.below(64),
        _ => r.below(120),
    }
}

fn history(r: &mut Rng) -> Vec<(u64, u128)> {
    let len = match r.below(12) {
        0 => 1,
        1 => 2,
        2 => 3,
        3 => 91,
        4 => 92,
        _ => 1 + r.below(14) as usize,
    };
    let mode = r.below(5);
    let mut t: u64 = match r.below(4) {
        0 => 0,
        1 => u64::MAX - r.below(100_000),
        2 => 1_796_342_400,
        _ => r.next(),
    };
    let mut h = Vec::with_capacity(len);
    for _ in 0..len {
        h.push((t, difficulty(r)));
        t = match mode {
            // Arbitrary order: a history no valid chain has.
            0 => r.next(),
            // Mostly rising, with an occasional step back.
            1 if r.below(5) == 0 => t.saturating_sub(r.below(100)),
            _ => t.saturating_add(step(r)),
        };
    }
    h
}

fn initial(r: &mut Rng) -> (Network, u128) {
    match r.below(8) {
        0 => (Network::Devnet, 1),
        1 => (Network::Devnet, 200),
        2 => (Network::Devnet, MIN_INITIAL_DIFFICULTY - 1),
        3 => (Network::Devnet, MIN_INITIAL_DIFFICULTY),
        4 => (Network::Testnet, MIN_INITIAL_DIFFICULTY),
        5 => (Network::Testnet, 20_000_000),
        6 => (Network::Testnet, 6_000_000_000),
        _ => (Network::Testnet, u128::MAX - u128::from(r.below(3))),
    }
}

fn header(height: u64, prev: [u8; 32], timestamp: u64, difficulty: u128) -> BlockHeader {
    BlockHeader {
        version: 1,
        height,
        prev,
        mmr_root: [0; 32],
        tx_root: [0; 32],
        witness_root: [0; 32],
        share_root: [0; 32],
        filter_hash: [0; 32],
        payout_digest: [0; 32],
        miner: [0; 32],
        timestamp,
        difficulty,
        nonce: 0,
    }
}

#[test]
fn rule_a_agrees_with_the_python_reference_on_adversarial_histories() {
    let pow = Verifier::new(PowParams::DEVNET, [0x51; 32]);
    let mut r = Rng(0x0004_D1FF_A2A2_2026);
    let mut lines = Vec::new();
    let mut rust = Vec::new();
    let mut labels = Vec::new();
    let mut prepow = 0usize;
    for case in 0..6_000 {
        let hist = history(&mut r);
        let (network, init) = initial(&mut r);
        let mut params = network.params();
        params.initial_difficulty = init;
        params.validate().expect("the cases use valid parameters");
        let (pt, pd) = *hist.last().unwrap();
        // Heights stay in epoch 0 so the one cache serves every check.
        let ph = hist.len() as u64 - 1;
        let parent = header(ph, [0; 32], pt, pd);
        let checked = checked_next_difficulty(&hist, init);
        let mtp = median_time_past(&hist);
        let ts = match r.below(9) {
            0 => pt,
            1 => pt.saturating_sub(1),
            2 => mtp,
            3 => mtp.saturating_add(1),
            4 => pt.saturating_add(1),
            5 => u64::MAX,
            6 => 0,
            7 => pt.saturating_add(r.below(400)),
            _ => mtp.max(pt),
        };
        let expected = checked.unwrap_or(init);
        let d = match r.below(6) {
            0 => expected.wrapping_add(1),
            1 => expected.wrapping_sub(1),
            2 => init,
            _ => expected,
        };
        let child = header(ph + 1, parent.hash(), ts, d);
        let ctx = ParentContext {
            parent: &parent,
            history: &hist,
            mmr_root: [0; 32],
        };
        let verdict = match check_header(&params, &pow, &ctx, &child, u64::MAX) {
            Ok(()) | Err(CoreError::Future) => "1",
            Err(CoreError::Invalid("insufficient proof of work")) => "1",
            Err(_) => "0",
        };
        if verdict == "1" {
            prepow += 1;
            // What check_header let through: the prescribed difficulty.
            assert_eq!(Some(d), checked, "case {case}");
        }
        // Without 2a, next_difficulty (total) equals checked where defined.
        if let Some(c) = checked {
            assert_eq!(next_difficulty(&hist, init), c, "case {case}");
        }
        let dtxt = checked.map_or("none".to_string(), |v| v.to_string());
        rust.push(format!("{verdict} d={dtxt}"));
        let h: Vec<serde_json::Value> = hist
            .iter()
            .map(|(t, d)| serde_json::json!([t.to_string(), d.to_string()]))
            .collect();
        lines.push(
            serde_json::json!({
                "h": h,
                "init": init.to_string(),
                "ph": ph,
                "ts": ts.to_string(),
                "d": d.to_string(),
            })
            .to_string(),
        );
        labels.push(format!(
            "len {} init {init} ts {ts} d {d} last {:?}",
            hist.len(),
            &hist[hist.len().saturating_sub(2)..]
        ));
    }
    eprintln!(
        "rule A: {} cases, {prepow} pass every rule before proof of work",
        rust.len()
    );
    assert!(prepow > 500, "the generator reaches the accepting side");
    let Some(python) = run_driver(&lines) else {
        return;
    };
    assert_eq!(rust.len(), python.len(), "answer count");
    let diffs: Vec<String> = (0..rust.len())
        .filter(|i| rust[*i] != python[*i])
        .take(12)
        .map(|i| {
            format!(
                "  case {i} ({}):\n    rust   {}\n    python {}",
                labels[i], rust[i], python[i]
            )
        })
        .collect();
    assert!(
        diffs.is_empty(),
        "Rust and the Python reference differ:\n{}",
        diffs.join("\n")
    );
    eprintln!("rule A: Rust and Python agree on all {} cases", rust.len());
}

/// QBQ-A2-3, the mechanism (consensus behaves as decision 0004 says; the
/// finding is what the node does with it). A block dated at the future
/// limit of the node that accepts it obliges every child, honest ones
/// included, to carry that date or a later one (rule 2a). A node whose
/// clock is a few seconds behind finds the parent and every possible child
/// "too early" until its clock catches up; `qubiqoind` drops such blocks
/// instead of holding them (node.rs, `Report::TooEarly`). Without rule 2a
/// an honest child could carry its miner's own clock and be valid there.
#[test]
fn a_parent_at_the_future_limit_makes_every_child_too_early_for_a_slower_clock() {
    let pow = Verifier::new(PowParams::DEVNET, [0x52; 32]);
    let mut params = Network::Devnet.params();
    params.initial_difficulty = 1;
    let p_ts = 1_900_000_000u64;
    // The median of these is p_ts - 1000, below every clock used here.
    let hist = [(p_ts - 2000, 1u128), (p_ts - 1000, 1), (p_ts, 1)];
    let parent = header(2, [0; 32], p_ts, 1);
    let ctx = ParentContext {
        parent: &parent,
        history: &hist,
        mmr_root: [0; 32],
    };
    let child = |ts: u64| header(3, parent.hash(), ts, 1);
    // The node that accepted the parent at its future limit accepts the
    // honest child stamped with the parent's time.
    let now_a = p_ts - 300;
    assert_eq!(
        check_header(&params, &pow, &ctx, &child(p_ts), now_a),
        Ok(())
    );
    // Five seconds behind: no child can be valid there, whatever its date.
    let now_b = now_a - 5;
    for ts in [p_ts, p_ts + 1, p_ts + 60, p_ts + 10_000] {
        assert_eq!(
            check_header(&params, &pow, &ctx, &child(ts), now_b),
            Err(CoreError::Future),
            "ts {ts}"
        );
    }
    // The child an honest miner with that clock would stamp without rule 2a.
    assert_eq!(
        check_header(&params, &pow, &ctx, &child(now_b), now_b),
        Err(CoreError::Invalid("timestamp below the parent's"))
    );
}

/// Rule 2a together with rule 2 and section 8.4: on any valid chain, a
/// miner choosing timestamps cannot make the difficulty of a block fall
/// below what an even spacing of the same total time gives (decision 0004,
/// "Timestamps cannot speed up issuance"). Checked exhaustively on short
/// schedules: for every split of a total reported time over two blocks,
/// the product is lowest when the split is even (up to rounding up).
#[test]
fn uneven_spacing_never_yields_a_lower_difficulty_than_even_spacing() {
    let floor_free = 1u128; // devnet floor, so the floor never hides a fall
    for d0 in [6_000_000_000u128, 1_000_003, 777_777_777_777] {
        for total in [0u64, 1, 59, 60, 119, 120, 121, 600, 7_321] {
            let after = |a: u64, b: u64| {
                let h1 = [(0u64, 1u128), (0, 1), (a, d0)];
                let d1 = next_difficulty(&h1, floor_free);
                let h2 = [(0u64, 1u128), (a, d0), (a + b, d1)];
                next_difficulty(&h2, floor_free)
            };
            let even = after(total / 2, total - total / 2);
            for a in 0..=total.min(400) {
                let uneven = after(a, total - a);
                // Rounding up can move a result by at most a couple of units.
                assert!(
                    uneven + 2 >= even,
                    "d0 {d0} total {total}: split {a}/{} gives {uneven}, even gives {even}",
                    total - a
                );
            }
        }
    }
}
