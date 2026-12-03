// Derived from Genoryn Krypton (krypton-core/src/reward.rs); see NOTICE.

//! Proportional mining rewards.
//!
//! Every block's subsidy and fees flow into a consensus-held reward pool. Each
//! header that meets the share target (1/[`SHARE_RATIO`] of the block work) is a
//! *share*; the block that includes it credits its miner a fixed fraction of the
//! pool. The found block counts as a share of its own miner too. A miner with 1 %
//! of the hashrate therefore finds about 1 % of the shares and earns about 1 % of
//! the rewards, without luck deciding who takes a whole block.
//!
//! A share's credit depends only on the pool and its own weight, never on which
//! other shares the block includes, so leaving out other miners' shares gains a
//! block finder nothing; a left-out share stays includable for [`SHARE_WINDOW`]
//! blocks. Credits accrue per miner and are paid as one output
//! `ChainParams::payout_interval` blocks after the first credit, which keeps
//! outputs few and large. Reward outputs are built by consensus from public data
//! (owner commitment, value, parent hash, height, index), carry no signature,
//! and are spent like any other output once mature (specification section 10).
//!
//! The accounting ([`apply`], [`mul_div`]) is unchanged from upstream, bit for
//! bit. The upstream shielded payout notes (`payout_rcm`, `payout_cm`) are
//! replaced by transparent reward outputs ([`payout_outpoint`]).

use crate::codec::Writer;
use crate::params::*;
use crate::tx::OutPoint;
use crate::types::BlockHeader;
use crate::{CoreError, Hash32, Result};
use qubiqoin_crypto::domains;
use qubiqoin_crypto::hash::{tagged, tagged_parts};
use std::collections::BTreeMap;

/// Unpaid credit of one miner.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Account {
    pub amount: u64,
    /// Height of the first credit since the last payout.
    pub since: u64,
}

impl Account {
    pub fn to_bytes(&self) -> [u8; 16] {
        let mut b = [0u8; 16];
        b[..8].copy_from_slice(&self.amount.to_le_bytes());
        b[8..].copy_from_slice(&self.since.to_le_bytes());
        b
    }
    pub fn from_bytes(b: &[u8]) -> Option<Self> {
        let b: &[u8; 16] = b.try_into().ok()?;
        Some(Self {
            amount: u64::from_le_bytes(b[..8].try_into().ok()?),
            since: u64::from_le_bytes(b[8..].try_into().ok()?),
        })
    }
    /// First height at which this account is paid out.
    pub fn due_height(&self, payout_interval: u64) -> u64 {
        self.since.saturating_add(payout_interval)
    }
}

/// A reward output created by consensus: `value` qubit to the policy
/// commitment `owner`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Payout {
    #[serde(with = "hex::serde")]
    pub owner: Hash32,
    pub value: u64,
}

/// Outpoint of payout number `index` of the block at `height` whose parent has
/// hash `parent_hash` (specification section 10.1):
/// `( HP("Qubiqoin/payout/v1", parent_hash, u64(height)), index )`.
///
/// The parent hash makes the outpoint different on every branch.
pub fn payout_outpoint(parent_hash: &Hash32, height: u64, index: u32) -> OutPoint {
    OutPoint {
        txid: tagged_parts(domains::PAYOUT, &[parent_hash, &height.to_le_bytes()]),
        index,
    }
}

pub fn payout_digest(payouts: &[Payout]) -> Hash32 {
    let mut w = Writer::default();
    w.u32(payouts.len() as u32);
    for p in payouts {
        w.raw(&p.owner).u64(p.value);
    }
    tagged(domains::PAYOUTS, &w.0)
}

pub fn share_root(shares: &[BlockHeader]) -> Hash32 {
    let mut w = Writer::default();
    w.u32(shares.len() as u32);
    for s in shares {
        w.raw(&s.hash());
    }
    tagged(domains::SHARES, &w.0)
}

/// Difficulty a share must meet when blocks need `block_difficulty`.
pub fn share_difficulty(block_difficulty: u128) -> u128 {
    (block_difficulty / SHARE_RATIO).max(1)
}

/// `a * b / c` without overflow (b and c are scaled down together when large;
/// the relative error stays below 2^-62).
pub fn mul_div(a: u64, mut b: u128, mut c: u128) -> u128 {
    if c == 0 {
        return 0;
    }
    while b >= 1 << 63 || c >= 1 << 63 {
        b >>= 1;
        c >>= 1;
    }
    if c == 0 {
        return 0;
    }
    a as u128 * b / c
}

/// Reward state a block is applied to.
pub trait RewardView {
    fn pool(&self) -> u64;
    fn account(&self, owner: &Hash32) -> Option<Account>;
    /// Accounts with `since <= max_since`, ordered by (since, owner), at most `limit`.
    fn due_accounts(&self, max_since: u64, limit: usize) -> Vec<(Hash32, Account)>;
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RewardEffects {
    /// Pool balance after the block.
    pub pool: u64,
    /// New state of every account the block touched (None = removed after payout).
    pub accounts: Vec<(Hash32, Option<Account>)>,
    pub payouts: Vec<Payout>,
    /// Total credited to shares by this block.
    pub credited: u64,
}

/// Applies a block's rewards. `shares` lists (miner owner, weight) of every share the
/// block credits, the block's own header included; weights are share difficulties.
pub fn apply(
    view: &impl RewardView,
    height: u64,
    difficulty: u128,
    inflow: u64,
    shares: &[(Hash32, u128)],
    payout_interval: u64,
) -> Result<RewardEffects> {
    let pool = view
        .pool()
        .checked_add(inflow)
        .ok_or(CoreError::Invalid("reward pool overflow"))?;
    let difficulty = difficulty.max(1);
    let denom = (POOL_SPREAD * SHARE_RATIO).saturating_mul(difficulty);
    let cap = MAX_SHARE_WEIGHT.saturating_mul(difficulty);
    let mut raw: Vec<u128> = shares
        .iter()
        .map(|(_, w)| mul_div(pool, (*w).min(cap), denom))
        .collect();
    let total: u128 = raw.iter().sum();
    if total > pool as u128 {
        for r in raw.iter_mut() {
            *r = mul_div(pool, *r, total);
        }
    }
    let mut per_owner: BTreeMap<Hash32, u64> = BTreeMap::new();
    let mut credited: u64 = 0;
    for ((owner, _), c) in shares.iter().zip(&raw) {
        let c = (*c).min((pool - credited) as u128) as u64;
        if c == 0 {
            continue;
        }
        *per_owner.entry(*owner).or_default() += c;
        credited += c;
    }
    let mut state: BTreeMap<Hash32, Option<Account>> = BTreeMap::new();
    for (owner, c) in &per_owner {
        let mut a = view.account(owner).unwrap_or(Account {
            amount: 0,
            since: height,
        });
        a.amount = a
            .amount
            .checked_add(*c)
            .ok_or(CoreError::Invalid("account overflow"))?;
        state.insert(*owner, Some(a));
    }
    let mut payouts = Vec::new();
    if height >= payout_interval {
        for (owner, a) in view.due_accounts(height - payout_interval, MAX_PAYOUTS_PER_BLOCK) {
            let a = state.get(&owner).copied().flatten().unwrap_or(a);
            if a.amount > 0 {
                payouts.push(Payout {
                    owner,
                    value: a.amount,
                });
            }
            state.insert(owner, None);
        }
    }
    Ok(RewardEffects {
        pool: pool - credited,
        accounts: state.into_iter().collect(),
        payouts,
        credited,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emission::INITIAL_SUBSIDY;
    const IV: u64 = 360;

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
    impl Mem {
        fn commit(&mut self, fx: &RewardEffects) {
            self.pool = fx.pool;
            for (o, a) in &fx.accounts {
                match a {
                    Some(a) => self.accounts.insert(*o, *a),
                    None => self.accounts.remove(o),
                };
            }
        }
    }

    /// Simulates miners with the given hashrate fractions; shares are drawn in exact
    /// proportion (SHARE_RATIO per block) to isolate the accounting from luck.
    fn simulate(fractions: &[u128], blocks: u64) -> (Vec<u64>, u64, u64) {
        let d = 1_000_000u128;
        let mut m = Mem::default();
        let mut paid = vec![0u64; fractions.len()];
        let mut minted = 0u64;
        let owners: Vec<Hash32> = (0..fractions.len()).map(|i| [i as u8 + 1; 32]).collect();
        let total: u128 = fractions.iter().sum();
        let mut carry = vec![0u128; fractions.len()];
        for h in 1..=blocks {
            let mut shares = Vec::new();
            for (i, f) in fractions.iter().enumerate() {
                carry[i] += f * SHARE_RATIO;
                while carry[i] >= total {
                    carry[i] -= total;
                    shares.push((owners[i], share_difficulty(d) * SHARE_RATIO));
                }
            }
            let inflow = crate::emission::subsidy(h);
            minted += inflow;
            let fx = apply(&m, h, d, inflow, &shares, IV).unwrap();
            for p in &fx.payouts {
                let i = owners.iter().position(|o| *o == p.owner).unwrap();
                paid[i] += p.value;
            }
            m.commit(&fx);
        }
        let unpaid = m.pool + m.accounts.values().map(|a| a.amount).sum::<u64>();
        (paid, minted, unpaid)
    }

    #[test]
    fn rewards_follow_hashrate_and_conserve_supply() {
        let fractions = [880u128, 100, 10, 10];
        let (paid, minted, unpaid) = simulate(&fractions, 3 * IV);
        let total_paid: u64 = paid.iter().sum();
        assert_eq!(total_paid + unpaid, minted, "no coin created or lost");
        for (i, f) in fractions.iter().enumerate() {
            let share = paid[i] as f64 / total_paid as f64;
            let want = *f as f64 / 1000.0;
            assert!((share - want).abs() < 0.004, "miner {i}: {share} vs {want}");
        }
        assert!(paid[2] > 0, "a 1% miner is paid too");
    }

    #[test]
    fn excluding_other_shares_does_not_raise_own_credit() {
        let m = Mem {
            pool: 40 * INITIAL_SUBSIDY,
            ..Default::default()
        };
        let d = 1_000_000u128;
        let me = ([9u8; 32], d);
        let others: Vec<(Hash32, u128)> = (0..31).map(|i| ([i as u8 + 20; 32], d)).collect();
        let alone = apply(&m, 10, d, 0, &[me], IV).unwrap();
        let mut all = vec![me];
        all.extend(others);
        let shared = apply(&m, 10, d, 0, &all, IV).unwrap();
        let mine = |fx: &RewardEffects| {
            fx.accounts
                .iter()
                .find(|(o, _)| *o == me.0)
                .unwrap()
                .1
                .unwrap()
                .amount
        };
        assert_eq!(mine(&alone), mine(&shared));
    }

    #[test]
    fn payouts_are_bounded_and_ordered() {
        let mut m = Mem {
            pool: 0,
            ..Default::default()
        };
        for i in 0..200u32 {
            let mut o = [0u8; 32];
            o[..4].copy_from_slice(&i.to_be_bytes());
            m.accounts.insert(
                o,
                Account {
                    amount: 1,
                    since: (i % 3) as u64,
                },
            );
        }
        let fx = apply(&m, IV + 5, 1000, 0, &[], IV).unwrap();
        assert_eq!(fx.payouts.len(), MAX_PAYOUTS_PER_BLOCK);
        assert!(fx.accounts.iter().all(|(_, a)| a.is_none()));
    }

    #[test]
    fn extreme_difficulties_do_not_overflow() {
        let m = Mem {
            pool: u64::MAX / 2,
            ..Default::default()
        };
        let d = u128::MAX / 64;
        let fx = apply(&m, 1, d, 0, &[([1; 32], d), ([2; 32], u128::MAX)], IV).unwrap();
        assert!(fx.credited <= u64::MAX / 2);
        assert_eq!(fx.pool + fx.credited, u64::MAX / 2);
    }

    // The upstream test `payout_commitment_is_deterministic_and_canonical`
    // covered `payout_cm`, which no longer exists (shielded payout notes were
    // removed). Its replacement for transparent reward outputs:
    #[test]
    fn payout_outpoint_is_deterministic_and_branch_specific() {
        let p = [7u8; 32];
        assert_eq!(payout_outpoint(&p, 7, 0), payout_outpoint(&p, 7, 0));
        assert_eq!(
            payout_outpoint(&p, 7, 3),
            OutPoint {
                txid: tagged_parts("Qubiqoin/payout/v1", &[&p, &7u64.to_le_bytes()]),
                index: 3
            }
        );
        // Same block, different payout.
        assert_eq!(
            payout_outpoint(&p, 7, 0).txid,
            payout_outpoint(&p, 7, 1).txid
        );
        assert_ne!(payout_outpoint(&p, 7, 0), payout_outpoint(&p, 7, 1));
        // Another height or another parent (another branch): another id.
        assert_ne!(
            payout_outpoint(&p, 7, 0).txid,
            payout_outpoint(&p, 8, 0).txid
        );
        assert_ne!(
            payout_outpoint(&p, 7, 0).txid,
            payout_outpoint(&[8u8; 32], 7, 0).txid
        );
    }

    // ---- QUBIQOIN additions ----

    /// `mul_div` as the specification states it (section 10), written
    /// independently of the function under test.
    fn spec_mul_div(a: u64, b: u128, c: u128) -> u128 {
        if c == 0 {
            return 0;
        }
        let (mut b, mut c) = (b, c);
        loop {
            if b < (1u128 << 63) && c < (1u128 << 63) {
                break;
            }
            b /= 2;
            c /= 2;
        }
        if c == 0 {
            return 0;
        }
        (a as u128).checked_mul(b).expect("fits in 128 bits") / c
    }

    #[test]
    fn mul_div_edge_cases() {
        let m63 = 1u128 << 63;
        // Zero denominator, before and after scaling.
        assert_eq!(mul_div(5, 7, 0), 0);
        assert_eq!(mul_div(u64::MAX, u128::MAX, 0), 0);
        assert_eq!(mul_div(5, u128::MAX, 1), 0);
        assert_eq!(mul_div(5, m63, 1), 0);
        assert_eq!(mul_div(5, m63, 2), 5 * (m63 / 2));
        // Plain cases.
        assert_eq!(mul_div(0, 7, 3), 0);
        assert_eq!(mul_div(10, 0, 3), 0);
        assert_eq!(mul_div(10, 7, 3), 23);
        assert_eq!(mul_div(10, 3, 7), 4);
        assert_eq!(mul_div(u64::MAX, 1, 1), u64::MAX as u128);
        assert_eq!(mul_div(u64::MAX, m63 - 1, 1), u64::MAX as u128 * (m63 - 1));
        assert_eq!(mul_div(u64::MAX, m63 - 1, m63 - 1), u64::MAX as u128);
        // Exactly at the scaling threshold.
        assert_eq!(mul_div(100, m63, m63), 100);
        assert_eq!(
            mul_div(100, m63 - 1, m63),
            100 * ((m63 - 1) >> 1) / (m63 >> 1)
        );
        assert_eq!(mul_div(100, m63 - 1, m63), 99);
        assert_eq!(
            mul_div(100, m63, m63 - 1),
            100 * (m63 >> 1) / ((m63 - 1) >> 1)
        );
        // Huge operands scale together.
        assert_eq!(mul_div(1000, u128::MAX, u128::MAX), 1000);
        assert_eq!(mul_div(1000, u128::MAX / 4, u128::MAX), 249);
        assert_eq!(mul_div(1000, u128::MAX, u128::MAX / 4), 4000);
        assert_eq!(mul_div(u64::MAX, u128::MAX, u128::MAX), u64::MAX as u128);
        // The share formula at ordinary sizes: pool * w / (8 * 32 * d).
        assert_eq!(mul_div(500_000_000, 200, 256 * 200), 1_953_125);
        assert_eq!(mul_div(500_000_000, 4 * 200, 256 * 200), 7_812_500);
        assert_eq!(mul_div(1, 200, 256 * 200), 0);
        assert_eq!(mul_div(255, 200, 256 * 200), 0);
        assert_eq!(mul_div(256, 200, 256 * 200), 1);
    }

    #[test]
    fn mul_div_matches_the_specification_text() {
        let mut s = 0x1357_9BDF_0246_8ACEu64;
        let mut next = || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s
        };
        for _ in 0..200_000 {
            let a = next() >> (next() % 64);
            let b = ((next() as u128) << 64 | next() as u128) >> (next() % 128);
            let c = ((next() as u128) << 64 | next() as u128) >> (next() % 128);
            assert_eq!(mul_div(a, b, c), spec_mul_div(a, b, c), "{a} * {b} / {c}");
        }
    }

    /// Specification section 10, steps 1-5, on one hand-computed block.
    #[test]
    fn apply_by_hand() {
        let d = 200u128;
        let (a, b, c) = ([1u8; 32], [2u8; 32], [3u8; 32]);
        let mut m = Mem {
            pool: 1_000_000,
            ..Default::default()
        };
        m.accounts.insert(
            c,
            Account {
                amount: 77,
                since: 2,
            },
        );
        // pool = 1,000,000 + 24,000 = 1,024,000; denominator 8 * 32 * 200 = 51,200.
        // a: own header, weight 200          -> 1,024,000 * 200 / 51,200 = 4,000
        // b: old share, weight 5,000, capped at 4 * d = 800 -> 16,000
        // a: second share, weight 100        -> 2,000
        let fx = apply(&m, 9, d, 24_000, &[(a, 200), (b, 5_000), (a, 100)], 4).unwrap();
        assert_eq!(fx.credited, 22_000);
        assert_eq!(fx.pool, 1_002_000);
        // Height 9 >= interval 4: accounts with since <= 5 are paid: only c.
        assert_eq!(
            fx.payouts,
            vec![Payout {
                owner: c,
                value: 77
            }]
        );
        assert_eq!(
            fx.accounts,
            vec![
                (
                    a,
                    Some(Account {
                        amount: 6_000,
                        since: 9
                    })
                ),
                (
                    b,
                    Some(Account {
                        amount: 16_000,
                        since: 9
                    })
                ),
                (c, None),
            ]
        );
        // An account credited and due in the same block is paid including the
        // new credit, and removed.
        m.commit(&fx);
        let fx = apply(&m, 13, d, 0, &[(a, 200)], 4).unwrap();
        let credit = mul_div(1_002_000, 200, 51_200) as u64;
        assert_eq!(credit, 3_914);
        assert_eq!(
            fx.payouts,
            vec![
                Payout {
                    owner: a,
                    value: 6_000 + credit
                },
                Payout {
                    owner: b,
                    value: 16_000
                }
            ]
        );
        assert_eq!(fx.accounts, vec![(a, None), (b, None)]);
        assert_eq!(fx.pool, 1_002_000 - credit);
        // Before the first interval has passed nothing is paid.
        let fx = apply(&m, 3, d, 0, &[], 4).unwrap();
        assert!(fx.payouts.is_empty());
    }

    #[test]
    fn apply_scales_down_when_credits_exceed_the_pool() {
        // 100 shares at the weight cap ask for 100 * 4/256 of the pool, more
        // than all of it: every credit is scaled by pool / total.
        let d = 1000u128;
        let m = Mem {
            pool: 1_000_003,
            ..Default::default()
        };
        let shares: Vec<(Hash32, u128)> = (0..100u8).map(|i| ([i; 32], 4 * d)).collect();
        let fx = apply(&m, 1, d, 0, &shares, IV).unwrap();
        let raw = mul_div(1_000_003, 4 * d, 256 * d);
        assert_eq!(raw, 15_625);
        let total = raw * 100;
        assert!(total > 1_000_003);
        let each = mul_div(1_000_003, raw, total) as u64;
        assert_eq!(each, 10_000);
        assert_eq!(fx.credited, 100 * each);
        assert_eq!(fx.pool, 3);
        assert!(
            fx.accounts
                .iter()
                .all(|(_, a)| a.unwrap().amount == each && a.unwrap().since == 1)
        );
        // Overflow of the pool is an error, not a wrap.
        let m = Mem {
            pool: u64::MAX,
            ..Default::default()
        };
        assert_eq!(
            apply(&m, 1, d, 1, &[], IV),
            Err(CoreError::Invalid("reward pool overflow"))
        );
    }

    #[test]
    fn digests_and_share_difficulty() {
        assert_eq!(share_difficulty(0), 1);
        assert_eq!(share_difficulty(31), 1);
        assert_eq!(share_difficulty(32), 1);
        assert_eq!(share_difficulty(64), 2);
        assert_eq!(share_difficulty(200), 6);
        assert_eq!(share_difficulty(u128::MAX), u128::MAX / 32);
        assert_eq!(
            payout_digest(&[]),
            tagged("Qubiqoin/payouts", &0u32.to_le_bytes())
        );
        let p = [
            Payout {
                owner: [1; 32],
                value: 5,
            },
            Payout {
                owner: [2; 32],
                value: u64::MAX,
            },
        ];
        let mut bytes = 2u32.to_le_bytes().to_vec();
        bytes.extend_from_slice(&[1; 32]);
        bytes.extend_from_slice(&5u64.to_le_bytes());
        bytes.extend_from_slice(&[2; 32]);
        bytes.extend_from_slice(&u64::MAX.to_le_bytes());
        assert_eq!(payout_digest(&p), tagged("Qubiqoin/payouts", &bytes));
        assert_eq!(
            share_root(&[]),
            tagged("Qubiqoin/shares", &0u32.to_le_bytes())
        );
        let a = Account {
            amount: 9,
            since: 4,
        };
        assert_eq!(Account::from_bytes(&a.to_bytes()), Some(a));
        assert_eq!(Account::from_bytes(&[0; 15]), None);
        assert_eq!(a.due_height(360), 364);
    }
}
