//! Security audit 2026-12-04: difficulty, Merkle structures, rewards and
//! names, without signatures (fast).
//!
//! * `qbq_c_2_...` demonstrated finding QBQ-C-2 and was ignored until the fix
//!   landed (decision 0004: the relative EMA of section 8.4 and rule 2a of
//!   section 8.2). It is enabled and passes.
//! * Every other test confirms a property that holds, measures, or records a
//!   behaviour the report lists as informational.

use qubiqoin_core::consensus::median_time_past;
use qubiqoin_core::difficulty::{TARGET_SPACING, next_difficulty};
use qubiqoin_core::mmr::{MemMmr, MmrNode, MmrProof, prove, verify, verify_work};
use qubiqoin_core::names::is_valid_name;
use qubiqoin_core::params::{MAX_PAYOUTS_PER_BLOCK, MAX_SHARES_PER_BLOCK, Network};
use qubiqoin_core::reward::{self, Account, RewardView};
use qubiqoin_core::testutil::{MemChain, TestRng};
use qubiqoin_core::types::{tx_root_from_ids, witness_root_from_ids};
use qubiqoin_core::{Hash32, emission};
use qubiqoin_crypto::hash::tagged_parts;
use std::collections::{BTreeMap, BTreeSet};

// ---------------------------------------------------------------------------
// Difficulty (specification section 8.4)
// ---------------------------------------------------------------------------

/// The lowest timestamp rules 2 and 2a of section 8.2 allow after `window`:
/// above the median of the last eleven and not below the parent's.
fn lowest(window: &[(u64, u128)]) -> u64 {
    (median_time_past(window) + 1).max(window.last().unwrap().0)
}

/// A miner with all of the hashrate chooses every timestamp, within the
/// rules a timestamp has (above the median of the last eleven, not below the
/// parent's, at most 300 seconds ahead of the clock). Returns the mean real seconds per block over
/// the second half of the run; infinity when the strategy drives the
/// difficulty beyond a million times the honest level (it only slows the
/// miner down). An honest miner gets about 60.
fn mean_interval(strategy: &dyn Fn(u64, u64, u64, &mut TestRng) -> u64) -> f64 {
    const HASHRATE: u128 = 1_000;
    const BLOCKS: u64 = 6_000;
    let initial = HASHRATE * TARGET_SPACING as u128;
    let mut rng = TestRng(7);
    let mut now = 1_000_000u64;
    let mut history: Vec<(u64, u128)> = vec![(now, initial)];
    let mut half = now;
    for i in 0..BLOCKS {
        let from = history.len().saturating_sub(91);
        let window = &history[from..];
        let d = next_difficulty(window, initial);
        if d > initial * 1_000_000 {
            return f64::INFINITY;
        }
        // The expected time to find the block at this difficulty.
        now += ((d / HASHRATE) as u64).max(1);
        let lo = lowest(window);
        // Whatever the strategy wants, the rules bound it (a miner whose
        // clock is behind the lowest valid timestamp must use that).
        let ts = strategy(i, lo, now + 300, &mut rng).clamp(lo, (now + 300).max(lo));
        history.push((ts, d));
        if i == BLOCKS / 2 {
            half = now;
        }
    }
    (now - half) as f64 / (BLOCKS - BLOCKS / 2 - 1) as f64
}

/// The half of the question that holds: no choice of timestamps makes
/// blocks come faster than honest timestamps do (no time warp downwards).
/// The other half, upwards, is QBQ-C-2 below.
#[test]
fn timestamps_cannot_talk_the_difficulty_down() {
    type Strategy = Box<dyn Fn(u64, u64, u64, &mut TestRng) -> u64>;
    let mut strategies: Vec<(String, Strategy)> = vec![
        ("honest".into(), Box::new(|_, _, hi, _| hi - 300)),
        ("always the latest".into(), Box::new(|_, _, hi, _| hi)),
        ("always the earliest".into(), Box::new(|_, lo, _, _| lo)),
        (
            "alternating".into(),
            Box::new(|i, lo, hi, _| if i.is_multiple_of(2) { hi } else { lo }),
        ),
        (
            "random".into(),
            Box::new(|_, lo, hi, r| lo + r.below(hi - lo + 1)),
        ),
    ];
    for k in [2u64, 3, 5, 6, 7, 11, 12, 45, 89, 90, 91, 180] {
        strategies.push((
            format!("honest, the latest every {k} blocks"),
            Box::new(move |i, _, hi, _| if i.is_multiple_of(k) { hi } else { hi - 300 }),
        ));
        strategies.push((
            format!("the latest every {k} blocks, else the earliest"),
            Box::new(move |i, lo, hi, _| if i.is_multiple_of(k) { hi } else { lo }),
        ));
        strategies.push((
            format!("the earliest every {k} blocks, else the latest"),
            Box::new(move |i, lo, hi, _| if i.is_multiple_of(k) { lo } else { hi }),
        ));
        strategies.push((
            format!("{k} latest then {k} earliest"),
            Box::new(move |i, lo, hi, _| if (i / k).is_multiple_of(2) { hi } else { lo }),
        ));
    }
    let honest = mean_interval(strategies[0].1.as_ref());
    assert!((59.0..=61.0).contains(&honest), "honest spacing {honest}");
    let mut fastest = (f64::MAX, String::new());
    let mut slower = 0;
    for (name, s) in &strategies {
        let secs = mean_interval(s.as_ref());
        slower += u32::from(secs > honest * 1.02);
        if secs < fastest.0 {
            fastest = (secs, name.clone());
        }
    }
    eprintln!(
        "{} timestamp strategies: honest {honest:.2} s per block, fastest {:.2} s ({}), {slower} slower than honest",
        strategies.len(),
        fastest.0,
        fastest.1
    );
    // No strategy makes blocks come more than two percent faster than
    // honest timestamps do.
    assert!(
        fastest.0 >= honest * 0.98,
        "timestamps alone speed blocks up: {} s with strategy {:?}",
        fastest.0,
        fastest.1
    );
}

/// What QBQ-C-2 measures. The honest miners have hashrate 1 (60,000 hashes
/// per block at equilibrium). For `hours` of real time a miner with `m` times
/// that hashrate joins; honest miners keep finding one block in `m + 1`, with
/// true timestamps. The joining miner stamps its blocks with the clock
/// (`backdate = false`) or with the lowest value the rules allow,
/// `max(median of the last eleven + 1, parent's timestamp)` (`backdate =
/// true`). Then it leaves. A miner whose clock is below that value uses it.
///
/// Returns (highest difficulty reached / honest difficulty, hours the honest
/// miners need for the first block alone, hours for their next 90 blocks).
/// Times are expectations (difficulty / hashrate), not samples.
fn join_and_leave(m: u128, hours: u64, backdate: bool) -> (f64, f64, f64) {
    const HONEST: u128 = 1_000;
    let initial = HONEST * TARGET_SPACING as u128;
    let mut now = 1_000_000_000u64;
    let mut history: Vec<(u64, u128)> = vec![(now, initial)];
    let window = |h: &[(u64, u128)]| h[h.len().saturating_sub(91)..].to_vec();
    for _ in 0..300 {
        let w = window(&history);
        let d = next_difficulty(&w, initial);
        now += ((d / HONEST) as u64).max(1);
        history.push((now.max(lowest(&w)), d));
    }
    let start = now;
    let mut peak = 0u128;
    let mut k = 0u128;
    while now - start < hours * 3600 {
        let w = window(&history);
        let d = next_difficulty(&w, initial);
        peak = peak.max(d);
        now += ((d / (HONEST * (m + 1))) as u64).max(1);
        k += 1;
        let ts = if backdate && !k.is_multiple_of(m + 1) {
            lowest(&w)
        } else {
            now.max(lowest(&w))
        };
        history.push((ts, d));
    }
    let left = now;
    let mut first = 0u64;
    for i in 0..90 {
        let w = window(&history);
        let d = next_difficulty(&w, initial);
        peak = peak.max(d);
        now += ((d / HONEST) as u64).max(1);
        history.push((now.max(lowest(&w)), d));
        if i == 0 {
            first = now - left;
        }
    }
    (
        peak as f64 / initial as f64,
        first as f64 / 3600.0,
        (now - left) as f64 / 3600.0,
    )
}

/// QBQ-C-2, the numbers (no assertion beyond sanity): how far the difficulty
/// goes and how long the chain needs afterwards.
#[test]
fn measure_difficulty_after_a_large_miner_joins_and_leaves() {
    eprintln!("  m  hours  timestamps   peak difficulty   first block   next 90 blocks");
    for (m, hours) in [
        (5u128, 6u64),
        (10, 2),
        (10, 6),
        (10, 12),
        (20, 2),
        (20, 6),
        (100, 2),
    ] {
        for backdate in [false, true] {
            let (peak, first, ninety) = join_and_leave(m, hours, backdate);
            eprintln!(
                "{m:3}  {hours:5}  {:10}   {peak:12.1} x   {first:9.2} h   {ninety:11.1} h",
                if backdate { "backdated" } else { "true" }
            );
        }
    }
    // With true timestamps the difficulty follows the hashrate ...
    let (peak, _, ninety) = join_and_leave(10, 6, false);
    assert!((10.0..13.0).contains(&peak), "{peak}");
    // ... and 90 blocks, an hour and a half of normal operation, then take
    // under four hours (3.74 h by the Python reference implementation's rule
    // in the same arithmetic; the rule before decision 0004 needed 4.8 h).
    assert!((3.5..4.0).contains(&ninety), "{ninety}");
}

/// QBQ-C-2. Timestamps alone must not raise the difficulty beyond what the
/// hashrate behind them justifies.
///
/// A miner with ten times the hashrate of everybody else stamps its blocks
/// with the lowest timestamp the rules allow. Under the rule before decision
/// 0004 (LWMA-1 with a 360-second solve-time clamp) the lost time never
/// returned and the difficulty reached 66 times the honest level after six
/// hours, where ten times the hashrate justifies about 11. Under the relative
/// EMA with rule 2a a backdated block can only repeat its parent's timestamp,
/// and the next honest block's solve time counts in full.
///
/// Fixed means: under the same attack the difficulty stays within twice what
/// true timestamps give for the same hashrate (the Python reference
/// implementation's rule in the same arithmetic: 13.05 / 11.00 = 1.19).
#[test]
fn qbq_c_2_backdated_timestamps_cannot_raise_the_difficulty_beyond_the_hashrate() {
    let (justified, _, _) = join_and_leave(10, 6, false);
    let (reached, first, ninety) = join_and_leave(10, 6, true);
    eprintln!(
        "QBQ-C-2: ten times the hashrate for six hours: difficulty {justified:.1} x with true timestamps, {reached:.1} x with backdated ones; afterwards the first block takes {first:.2} h and 90 blocks take {ninety:.1} h"
    );
    assert!(
        reached <= 2.0 * justified,
        "backdated timestamps raised the difficulty to {reached:.1} times the honest level; the hashrate justifies {justified:.1}"
    );
}

/// QBQ-C-2 on a real chain, from the genesis block: blocks stamped with the
/// lowest timestamp the rules allow (`max(mtp + 1, parent.timestamp)`) pass
/// full validation (`check_block`, proof of work included) whatever the
/// validator's clock says, and from block 3 every one of them raises the
/// difficulty, by the factor 3600 / 3540 rounded up and no more (under the
/// rule before decision 0004 it was 11.66 times at block 7 and 1,648 times
/// the initial difficulty at block 14). The expected values are those of the
/// Python reference implementation (`qbqref.difficulty.next_difficulty`; the
/// first chain of `docs/spec/vectors/ref-difficulty.json`).
#[test]
fn backdated_blocks_from_genesis_are_valid_and_each_raises_the_difficulty() {
    let mut chain = MemChain::new(Network::Devnet);
    let miner = [0x61; 32];
    let genesis_time = chain.params.genesis_time;
    let mut difficulties: Vec<u128> = Vec::new();
    for _ in 0..14 {
        let ts = (chain.mtp() + 1).max(chain.tip().timestamp);
        let mut b = chain.template(miner, vec![], vec![], ts).unwrap();
        assert_eq!(b.header.timestamp, ts);
        chain.mine(&mut b.header);
        // The clock of the validating node is days ahead: no rule says a
        // block is too old.
        chain
            .check_at(&b, genesis_time + 1_000_000)
            .expect("a backdated block is valid");
        chain.accept(&b).unwrap();
        difficulties.push(b.header.difficulty);
    }
    // Fourteen blocks cover a few seconds of chain time.
    assert!(chain.tip().timestamp < genesis_time + 14);
    eprintln!("difficulty of the backdated blocks 1 to 14: {difficulties:?}");
    assert_eq!(
        difficulties,
        [
            200, 200, 204, 208, 212, 216, 220, 224, 228, 232, 236, 240, 245, 250
        ]
    );
}

#[test]
fn one_step_of_the_difficulty_is_bounded() {
    // One block raises the difficulty by at most the factor 3600 / 3540
    // (rounded up), whatever the timestamps, and lowers it in proportion to
    // its own solve time s and no further: next * (3540 + s) >= D * 3600.
    let mut r = TestRng(0xD1FF);
    for _ in 0..20_000 {
        let len = 3 + r.below(120) as usize;
        let mut ts = r.below(1 << 40);
        let base = 1 + r.below(1 << 50) as u128;
        let hist: Vec<(u64, u128)> = (0..len)
            .map(|_| {
                ts += match r.below(3) {
                    0 => r.below(100_000),
                    1 => 0,
                    _ => r.below(120),
                };
                (ts, base + r.below(base as u64) as u128)
            })
            .collect();
        let (d, s) = (hist[len - 1].1, hist[len - 1].0 - hist[len - 2].0);
        let next = next_difficulty(&hist, 1);
        assert!(
            next * 3540 <= d * 3600 + 3540,
            "{next} above {d} * 3600 / 3540"
        );
        assert!(
            next * (3540 + s as u128) >= d * 3600,
            "{next} below {d} * 3600 / (3540 + {s})"
        );
        // Rounded up, never by a whole step.
        assert!(next * (3540 + s as u128) < d * 3600 + 3540 + s as u128);
    }
}

// ---------------------------------------------------------------------------
// Merkle root of section 8.5 and the header MMR of section 8.2.1
// ---------------------------------------------------------------------------

/// Leaves are raw ids, inner nodes are tagged and the root commits to the
/// leaf count. So a list in which a pair of leaves is replaced by its inner
/// node (the second-preimage shape of an untagged tree) never has the root
/// of the original list, and neither has a list with a repeated last leaf.
#[test]
fn the_merkle_root_commits_to_the_shape_of_the_tree() {
    for (root, tag) in [
        (
            tx_root_from_ids as fn(&[Hash32]) -> Hash32,
            "Qubiqoin/txroot/node",
        ),
        (witness_root_from_ids, "Qubiqoin/witnessroot/node"),
    ] {
        let node = |l: &Hash32, r: &Hash32| tagged_parts(tag, &[l, r]);
        let mut seen: BTreeMap<Hash32, Vec<Hash32>> = BTreeMap::new();
        let mut check = |leaves: Vec<Hash32>| {
            let r = root(&leaves);
            if let Some(other) = seen.insert(r, leaves.clone()) {
                assert_eq!(other, leaves, "two leaf lists with one root");
            }
        };
        for n in 0..=17usize {
            let leaves: Vec<Hash32> = (0..n).map(|i| [i as u8 + 1; 32]).collect();
            check(leaves.clone());
            // Every pair of neighbours collapsed into its inner node.
            for i in 0..n.saturating_sub(1) {
                let mut c = leaves.clone();
                c[i] = node(&leaves[i], &leaves[i + 1]);
                c.remove(i + 1);
                check(c);
            }
            // Whole levels collapsed, as often as possible.
            let mut level = leaves.clone();
            while level.len() > 1 {
                level = level
                    .chunks(2)
                    .map(|c| {
                        if c.len() == 2 {
                            node(&c[0], &c[1])
                        } else {
                            c[0]
                        }
                    })
                    .collect();
                check(level.clone());
            }
            // The last leaf repeated.
            if let Some(last) = leaves.last() {
                let mut d = leaves.clone();
                d.push(*last);
                check(d);
            }
        }
    }
}

/// A proof that was changed in any way does not verify, and no shape
/// panics. The leaf handed to the verifier is the honest one throughout.
#[test]
fn mutated_mmr_proofs_are_rejected() {
    let mut r = TestRng(0x00AA_55AA);
    let mut m = MemMmr::default();
    let mut tried = 0u32;
    for size in 1..=70u64 {
        m.push(MmrNode::leaf(&[size as u8; 32], 100 + size as u128));
        let root = m.root();
        for _ in 0..40 {
            let j = r.below(size);
            let leaf = MmrNode::leaf(&[j as u8 + 1; 32], 101 + j as u128);
            let good = prove(&m, m.leaves, j).unwrap();
            assert!(verify(&root, &leaf, &good));
            let mut p: MmrProof = good.clone();
            match r.below(11) {
                0 if !p.siblings.is_empty() => {
                    let i = r.below(p.siblings.len() as u64) as usize;
                    p.siblings[i].hash[r.below(32) as usize] ^= 1 << r.below(8);
                }
                1 if !p.siblings.is_empty() => {
                    let i = r.below(p.siblings.len() as u64) as usize;
                    p.siblings[i].work ^= 1 << r.below(100);
                }
                2 if p.siblings.len() >= 2 => p.siblings.swap(0, 1),
                3 => {
                    p.siblings.pop();
                }
                4 => p.siblings.push(leaf),
                5 => p.leaf_index ^= 1 << r.below(7),
                6 => p.leaves = p.leaves.wrapping_add(1 + r.below(3)),
                7 => p.peak_index = p.peak_index.wrapping_add(1),
                8 if p.peaks.len() >= 2 => {
                    let i = r.below(p.peaks.len() as u64) as usize;
                    if i != p.peak_index as usize {
                        p.peaks[i].work = p.peaks[i].work.wrapping_add(1);
                    }
                }
                9 => p.peaks.push(leaf),
                10 if p.peaks.len() >= 2 => {
                    let i = r.below(p.peaks.len() as u64) as usize;
                    if i != p.peak_index as usize {
                        p.peaks[i].hash[0] ^= 1;
                    }
                }
                _ => {}
            }
            if p != good {
                tried += 1;
                assert!(!verify(&root, &leaf, &p), "size {size}: {p:?}");
                assert_eq!(verify_work(&root, &leaf, &p), None);
            }
            // An inner node offered as a leaf, with the proof shortened by
            // the level it skips.
            if let Some((first, rest)) = good.siblings.split_first() {
                let inner = if j.is_multiple_of(2) {
                    MmrNode::parent(&leaf, first)
                } else {
                    MmrNode::parent(first, &leaf)
                };
                for index in [j, j / 2] {
                    let mut q = good.clone();
                    q.siblings = rest.to_vec();
                    q.leaf_index = index;
                    assert!(!verify(&root, &inner, &q));
                }
            }
            // The honest leaf with another work value.
            let mut heavier = leaf;
            heavier.work += 1;
            assert!(!verify(&root, &heavier, &good));
        }
    }
    assert!(tried > 1500, "only {tried} mutated proofs were tried");
}

// ---------------------------------------------------------------------------
// Rewards (specification section 10)
// ---------------------------------------------------------------------------

#[derive(Default)]
struct Mem {
    pool: u64,
    accounts: BTreeMap<Hash32, Account>,
}

impl RewardView for Mem {
    fn pool(&self) -> u64 {
        self.pool
    }
    fn account(&self, o: &Hash32) -> Option<Account> {
        self.accounts.get(o).copied()
    }
    fn due_accounts(&self, max_since: u64, limit: usize) -> Vec<(Hash32, Account)> {
        let mut v: Vec<_> = self
            .accounts
            .iter()
            .filter(|(_, a)| a.since <= max_since)
            .map(|(o, a)| (*o, *a))
            .collect();
        v.sort_by_key(|(o, a)| (a.since, *o));
        v.truncate(limit);
        v
    }
}

/// Over random states, shares and difficulties of every size (the
/// saturating ones included): nothing is created or lost, no credit exceeds
/// the pool, zero credits make no account, at most 64 accounts are paid,
/// oldest first, each exactly its balance, and a paid account is gone.
#[test]
fn reward_application_conserves_value_at_every_size() {
    let mut r = TestRng(0x00C0_FFEE);
    let mut scaled = 0u32;
    for _ in 0..4_000 {
        let interval = 1 + r.below(8);
        let height = 1 + r.below(40);
        let d: u128 = match r.below(5) {
            0 => 1 + r.below(100) as u128,
            1 => 1 + r.below(1 << 40) as u128,
            2 => 1u128 << (100 + r.below(28)),
            3 => u128::MAX >> r.below(12),
            _ => 0,
        };
        let mut m = Mem {
            pool: match r.below(4) {
                0 => r.below(300),
                1 => r.below(1 << 40),
                _ => r.below(emission::MAX_SUPPLY),
            },
            ..Default::default()
        };
        for i in 0..r.below(120) {
            let mut o = [0u8; 32];
            o[0] = r.below(3) as u8;
            o[1] = i as u8;
            m.accounts.insert(
                o,
                Account {
                    amount: 1 + r.below(1 << 30),
                    since: r.below(height + 1),
                },
            );
        }
        let n = match r.below(4) {
            0 => r.below(4),
            1 => r.below(70),
            _ => r.below(MAX_SHARES_PER_BLOCK as u64 + 2),
        };
        let shares: Vec<(Hash32, u128)> = (0..n)
            .map(|_| {
                let mut o = [0u8; 32];
                o[0] = r.below(4) as u8;
                o[1] = r.below(12) as u8;
                let w = match r.below(4) {
                    0 => d,
                    1 => d / 32,
                    2 => d.saturating_mul(1 + r.below(9) as u128),
                    _ => r.below(1 << 60) as u128,
                };
                (o, w)
            })
            .collect();
        let inflow = r.below(600_000_000);
        let before: u128 =
            m.pool as u128 + m.accounts.values().map(|a| a.amount as u128).sum::<u128>();
        let fx = reward::apply(&m, height, d, inflow, &shares, interval).unwrap();
        assert!(fx.credited <= m.pool + inflow);
        assert_eq!(fx.pool, m.pool + inflow - fx.credited);
        scaled += u32::from(fx.pool < 1000 && fx.credited > 1_000_000);
        // Apply and re-total.
        let due = m.due_accounts(height.wrapping_sub(interval), MAX_PAYOUTS_PER_BLOCK);
        let mut after = m.accounts.clone();
        for (o, a) in &fx.accounts {
            match a {
                Some(a) => {
                    assert!(a.amount > 0 && a.since <= height);
                    after.insert(*o, *a);
                }
                None => {
                    after.remove(o);
                }
            }
        }
        let paid: u128 = fx.payouts.iter().map(|p| p.value as u128).sum();
        let held: u128 =
            fx.pool as u128 + after.values().map(|a| a.amount as u128).sum::<u128>() + paid;
        assert_eq!(held, before + inflow as u128, "value created or lost");
        // Payouts: the due accounts of the state before the block, in order.
        assert!(fx.payouts.len() <= MAX_PAYOUTS_PER_BLOCK);
        if height >= interval {
            let owners: Vec<Hash32> = fx.payouts.iter().map(|p| p.owner).collect();
            assert_eq!(owners, due.iter().map(|(o, _)| *o).collect::<Vec<_>>());
            for p in &fx.payouts {
                assert!(p.value >= m.accounts[&p.owner].amount);
                assert!(!after.contains_key(&p.owner));
            }
        } else {
            assert!(fx.payouts.is_empty());
        }
        let unique: BTreeSet<Hash32> = fx.accounts.iter().map(|(o, _)| *o).collect();
        assert_eq!(unique.len(), fx.accounts.len());
    }
    assert!(scaled > 0, "the scaled-down case was never reached");
}

// ---------------------------------------------------------------------------
// Informational behaviours recorded in the report
// ---------------------------------------------------------------------------

/// QBQ-C-5 (informational). Names are ASCII only, so no Unicode confusable
/// is a name; but ASCII has look-alikes of its own, and those are distinct
/// valid names.
#[test]
fn unicode_confusables_are_not_names_but_ascii_lookalikes_are() {
    // Cyrillic, Greek, full-width, combining marks, zero-width characters,
    // punycode and case.
    for bad in [
        "p\u{430}ypal",
        "\u{440}aypal",
        "paypa\u{217}",
        "pay\u{200b}pal",
        "pay\u{200d}pal",
        "paypal\u{301}",
        "\u{ff50}aypal",
        "\u{3b1}lice",
        "xn--pypal-4ve",
        "PayPal",
        "paypal ",
        " paypal",
        "pay.pal",
        "pay_pal",
        "paypal\u{0}",
    ] {
        assert!(!is_valid_name(bad.as_bytes()), "{bad:?}");
    }
    for (a, b) in [
        ("paypal", "paypa1"),
        ("google", "goog1e"),
        ("google", "g00gle"),
        ("microsoft", "rnicrosoft"),
        ("vv-bank", "w-bank"),
        ("cl0ud", "d0ud"),
    ] {
        assert!(is_valid_name(a.as_bytes()) && is_valid_name(b.as_bytes()));
        assert_ne!(a, b);
    }
}

/// QBQ-C-6 (informational). The share target is `max(1, d / 32)`. Below a
/// block difficulty of 64 it is 1, which every header meets: shares cost
/// nothing, and one block can carry 256 of them and empty the reward pool
/// into its miner's account. Mainnet starts nine orders of magnitude above
/// this; the test records the boundary on a development chain.
#[test]
fn below_difficulty_64_shares_are_free_and_one_block_takes_the_pool() {
    let mut params = Network::Devnet.params();
    params.initial_difficulty = 40;
    let mut chain = MemChain::with_params(params);
    let (others, greedy) = ([1u8; 32], [2u8; 32]);
    chain.extend_empty(others, 3);
    let pool_before = chain.pool;
    assert_eq!(reward::share_difficulty(40), 1);
    assert_eq!(reward::share_difficulty(63), 1);
    assert_eq!(reward::share_difficulty(64), 2);
    let shares: Vec<_> = (0..MAX_SHARES_PER_BLOCK as u64)
        .map(|i| chain.share(greedy, i + 1))
        .collect();
    // Finding a share took about one hash each (the nonce moved by a few).
    let tries: u64 = shares
        .iter()
        .enumerate()
        .map(|(i, s)| s.nonce - ((i as u64 + 1) << 32))
        .sum();
    assert!(
        tries < 2 * MAX_SHARES_PER_BLOCK as u64,
        "{tries} hashes for 256 shares"
    );
    let block = chain.mine_block(greedy, shares, vec![]);
    assert_eq!(block.shares.len(), MAX_SHARES_PER_BLOCK);
    let fx = chain.accept(&block).unwrap();
    chain.check_supply().unwrap();
    let inflow = pool_before + emission::subsidy(chain.height());
    eprintln!(
        "pool {} + subsidy -> credited {} to one miner, {} left",
        pool_before, fx.reward.credited, fx.reward.pool
    );
    assert!(fx.reward.credited > inflow - 1000 && fx.reward.pool < 1000);
}
