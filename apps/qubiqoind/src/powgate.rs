//! Which proof-of-work checks a peer can make this node pay for (audit
//! finding QBQ-C-3 of `docs/audit/2026-12-04-core-and-crypto.md`).
//!
//! Checking a header's proof of work needs the cache of the header's epoch
//! (16,384 blocks): 16 MiB that take about 0.2 s to build with the standard
//! parameters, built before it is known whether the proof is valid. The
//! verifier keeps a few. Consensus already ties a header to a parent this
//! node knows (height, timestamp and difficulty are checked first), so a
//! peer cannot name an arbitrary height; but it can extend old blocks of
//! many different epochs with headers that then fail, and each such header
//! used to cost a cache.
//!
//! The rule, applied by the node before a block or a header from a peer
//! reaches a proof-of-work check ([`classify`]):
//!
//! * **Free.** The epoch of the tip (and of the next block): the node needs
//!   that cache for its own chain whatever anybody sends. And any epoch
//!   whose cache the verifier holds: the check costs a millisecond.
//! * **Cold**, everything else: an epoch far from the tip whose cache would
//!   have to be built for this one header.
//!   * A block nobody asked for is not checked at all. It is useless data,
//!     scored as such.
//!   * A block or a header this node asked for (the download of a branch,
//!     a proof by headers) is checked while the budget lasts
//!     ([`ColdBudget`]): a few cold epochs per peer and for the node, then
//!     one every half minute. Beyond it the check waits: the block is
//!     fetched again later, a proof by headers goes on from where it
//!     stopped. Nothing is refused for good and nobody is scored.
//!
//! A legitimate deep synchronization is not slowed down: blocks that
//! connect to the tip are in the tip's epoch; a long side branch crosses
//! into a new epoch once per 16,384 blocks and every block after the first
//! finds the cache; only a proof by headers of a branch spanning many
//! epochs can meet the budget, and then proceeds at one epoch per half
//! minute (32,768 blocks a minute).
//!
//! What an attacker can still do: one cold check per token of the budget,
//! each with a header that fails and gets its sender banned locally. That
//! is at most [`COLD_BURST`] caches at once and two a minute for the whole
//! node, whatever the number of peers.

use parking_lot::Mutex;
use qubiqoin_core::params::SHARE_WINDOW;
use qubiqoin_p2p::PeerId;
use std::collections::HashMap;
use std::time::Instant;

/// Cold checks the node allows at once, for all peers together.
pub const COLD_BURST: f64 = 4.0;
/// Seconds after which the node allows one more.
pub const COLD_REFILL_SECS: f64 = 30.0;
/// Cold checks one peer may cause at once.
pub const COLD_PEER_BURST: f64 = 2.0;
/// Seconds after which one peer may cause one more.
pub const COLD_PEER_REFILL_SECS: f64 = 60.0;

/// What a proof-of-work check at some height costs this node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cost {
    /// Nothing beyond the hash: the cache is there, or is the one the node
    /// needs for its own chain.
    Free,
    /// A cache would be built for an epoch far from the tip.
    Cold,
}

/// The cost of checking a header that claims `height`, on a node whose tip
/// is at `tip_height`; `has_cache(epoch)` says whether the verifier holds
/// the cache of an epoch.
pub fn classify(tip_height: u64, height: u64, has_cache: impl Fn(u64) -> bool) -> Cost {
    let epoch = qubiqoin_pow::epoch_of(height);
    let from = qubiqoin_pow::epoch_of(tip_height.saturating_sub(SHARE_WINDOW));
    let to = qubiqoin_pow::epoch_of(tip_height.saturating_add(1));
    if (from..=to).contains(&epoch) || has_cache(epoch) {
        Cost::Free
    } else {
        Cost::Cold
    }
}

/// What the node does with a block or header before its proof of work is
/// checked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gate {
    /// Check it.
    Check,
    /// Not now: the budget for cold epochs is spent. Try again later.
    Wait,
    /// Never: nobody asked for it and it is far from the tip.
    Unasked,
}

#[derive(Clone, Copy, Debug)]
struct Bucket {
    tokens: f64,
    at: Instant,
}

impl Bucket {
    fn refill(&mut self, cap: f64, every_secs: f64, now: Instant) {
        let gained = now.saturating_duration_since(self.at).as_secs_f64() / every_secs;
        self.tokens = (self.tokens + gained).min(cap);
        self.at = now;
    }
}

/// How the cold checks went, for tests and diagnosis.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ColdStats {
    /// Cold checks allowed.
    pub checked: u64,
    /// Asked-for items put off because the budget was spent.
    pub waited: u64,
    /// Unasked items not checked.
    pub unasked: u64,
}

/// The budget of proof-of-work checks in cold epochs.
#[derive(Default)]
pub struct ColdBudget {
    node: Mutex<Option<Bucket>>,
    peers: Mutex<HashMap<PeerId, Bucket>>,
    stats: Mutex<ColdStats>,
}

impl ColdBudget {
    /// Takes one cold check for `peer` if both the peer's budget and the
    /// node's have one.
    pub fn take(&self, peer: PeerId, now: Instant) -> bool {
        let mut node = self.node.lock();
        let n = node.get_or_insert(Bucket {
            tokens: COLD_BURST,
            at: now,
        });
        n.refill(COLD_BURST, COLD_REFILL_SECS, now);
        let mut peers = self.peers.lock();
        let p = peers.entry(peer).or_insert(Bucket {
            tokens: COLD_PEER_BURST,
            at: now,
        });
        p.refill(COLD_PEER_BURST, COLD_PEER_REFILL_SECS, now);
        if n.tokens >= 1.0 && p.tokens >= 1.0 {
            n.tokens -= 1.0;
            p.tokens -= 1.0;
            true
        } else {
            false
        }
    }

    /// A peer left: its budget goes with it (the node's does not).
    pub fn forget(&self, peer: PeerId) {
        self.peers.lock().remove(&peer);
    }

    /// Decides about one item from `peer` whose check would cost `cost`.
    pub fn gate(&self, cost: Cost, peer: PeerId, asked: bool, now: Instant) -> Gate {
        if cost == Cost::Free {
            return Gate::Check;
        }
        let mut s = self.stats.lock();
        if !asked {
            s.unasked += 1;
            return Gate::Unasked;
        }
        drop(s);
        let ok = self.take(peer, now);
        let mut s = self.stats.lock();
        if ok {
            s.checked += 1;
            Gate::Check
        } else {
            s.waited += 1;
            Gate::Wait
        }
    }

    pub fn stats(&self) -> ColdStats {
        *self.stats.lock()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qubiqoin_pow::EPOCH_LENGTH;
    use std::time::Duration;

    #[test]
    fn the_tips_epoch_and_cached_epochs_are_free() {
        let none = |_| false;
        // A young chain: everything it can hold is in the tip's epoch.
        assert_eq!(classify(0, 1, none), Cost::Free);
        assert_eq!(classify(100, 5, none), Cost::Free);
        assert_eq!(classify(100, EPOCH_LENGTH - 1, none), Cost::Free);
        // A height in another epoch than the tip's is cold, in either
        // direction, unless the cache is there.
        assert_eq!(classify(100, EPOCH_LENGTH, none), Cost::Cold);
        assert_eq!(classify(100, 50 * EPOCH_LENGTH, none), Cost::Cold);
        let tip = 5 * EPOCH_LENGTH + 700;
        assert_eq!(classify(tip, tip + 1, none), Cost::Free);
        assert_eq!(classify(tip, 5 * EPOCH_LENGTH, none), Cost::Free);
        assert_eq!(classify(tip, 5 * EPOCH_LENGTH - 1, none), Cost::Cold);
        assert_eq!(classify(tip, 7, none), Cost::Cold);
        assert_eq!(
            classify(tip, 7, |e| e == 0),
            Cost::Free,
            "the cache is held"
        );
        assert_eq!(classify(tip, 3 * EPOCH_LENGTH + 9, |e| e == 0), Cost::Cold);
        // Around an epoch boundary both epochs are the node's own: the
        // next block's, and the one the share window still reaches into.
        let last = 6 * EPOCH_LENGTH - 1;
        assert_eq!(classify(last, last + 1, none), Cost::Free, "the next block");
        let first = 6 * EPOCH_LENGTH;
        assert_eq!(
            classify(first, first - 3, none),
            Cost::Free,
            "a share of the window"
        );
        assert_eq!(
            classify(first + SHARE_WINDOW - 1, first - 1, none),
            Cost::Free
        );
        assert_eq!(classify(first + SHARE_WINDOW, first - 1, none), Cost::Cold);
    }

    #[test]
    fn a_free_check_is_never_held_up_and_an_unasked_cold_one_never_made() {
        let b = ColdBudget::default();
        let now = Instant::now();
        for _ in 0..1_000 {
            assert_eq!(b.gate(Cost::Free, 1, false, now), Gate::Check);
        }
        for _ in 0..1_000 {
            assert_eq!(b.gate(Cost::Cold, 1, false, now), Gate::Unasked);
        }
        assert_eq!(
            b.stats(),
            ColdStats {
                checked: 0,
                waited: 0,
                unasked: 1_000
            }
        );
        // The budget is untouched by either.
        assert_eq!(b.gate(Cost::Cold, 1, true, now), Gate::Check);
    }

    #[test]
    fn cold_checks_are_bounded_per_peer_and_for_the_node() {
        let b = ColdBudget::default();
        let t = Instant::now();
        // One peer: two at once, then one a minute.
        assert_eq!(b.gate(Cost::Cold, 7, true, t), Gate::Check);
        assert_eq!(b.gate(Cost::Cold, 7, true, t), Gate::Check);
        assert_eq!(b.gate(Cost::Cold, 7, true, t), Gate::Wait);
        assert_eq!(
            b.gate(Cost::Cold, 7, true, t + Duration::from_secs(59)),
            Gate::Wait
        );
        assert_eq!(
            b.gate(Cost::Cold, 7, true, t + Duration::from_secs(61)),
            Gate::Check
        );

        // Many peers (an attacker with many addresses): four at once for
        // the whole node, then one every half minute, however many ask.
        let b = ColdBudget::default();
        let mut checked = 0;
        for peer in 0..1_000u64 {
            if b.gate(Cost::Cold, peer, true, t) == Gate::Check {
                checked += 1;
            }
        }
        assert_eq!(checked, COLD_BURST as u64);
        let mut later = 0;
        for (i, peer) in (1_000..2_000u64).enumerate() {
            // One attempt a second for a thousand seconds.
            let now = t + Duration::from_secs(i as u64 + 1);
            if b.gate(Cost::Cold, peer, true, now) == Gate::Check {
                later += 1;
            }
        }
        assert_eq!(later, (1_000.0 / COLD_REFILL_SECS) as u64);
        assert_eq!(b.stats().checked, 4 + 33);
        assert_eq!(b.stats().waited, 996 + 967);

        // A peer that leaves takes its own budget with it, not the node's.
        let b = ColdBudget::default();
        assert!(b.take(1, t) && b.take(1, t) && !b.take(1, t));
        b.forget(1);
        assert!(b.take(1, t), "a new connection starts with its own burst");
        assert!(b.take(1, t));
        assert!(!b.take(2, t), "the node's four are spent");
    }

    /// The finding itself, with the real verifier: peers send headers for
    /// two hundred different epochs, each on a parent this node knows, each
    /// with a proof of work that fails. Before the rule every one of them
    /// built a cache. Now the caches built are the budget's few, whoever
    /// sends and whether or not the node asked.
    #[test]
    fn headers_that_fail_do_not_make_the_node_build_a_cache_per_epoch() {
        use qubiqoin_pow::{PowParams, Verifier};
        let pow = Verifier::new(PowParams::DEVNET, [7; 32]);
        let budget = ColdBudget::default();
        let tip = 9 * EPOCH_LENGTH + 40;
        let now = Instant::now();
        // The node's own chain: its epoch's cache is there.
        assert!(!pow.verify(tip, &[1; 32], 0, u128::MAX));
        assert!(pow.has_cache(9));
        let built = std::cell::RefCell::new(Vec::new());
        let check = |peer: PeerId, epoch: u64, asked: bool| {
            let height = epoch * EPOCH_LENGTH + 5;
            let cost = classify(tip, height, |e| pow.has_cache(e));
            if budget.gate(cost, peer, asked, now) == Gate::Check {
                let had = pow.has_cache(epoch);
                // A proof of work that does not meet its difficulty.
                assert!(!pow.verify(height, &[2; 32], 1, u128::MAX));
                if !had {
                    built.borrow_mut().push(epoch);
                }
            }
        };
        // Unasked, from a hundred peers: nothing is built.
        for epoch in 20..120u64 {
            check(epoch, epoch, false);
        }
        assert!(built.borrow().is_empty(), "{built:?}");
        // Asked for (a download this node started), from a hundred peers.
        for epoch in 120..220u64 {
            check(epoch, epoch, true);
        }
        assert_eq!(built.borrow().len(), COLD_BURST as usize, "{built:?}");
        // The node's own epoch stays free throughout.
        let cost = classify(tip, tip + 1, |e| pow.has_cache(e));
        assert_eq!(budget.gate(cost, 1, false, now), Gate::Check);
        let s = budget.stats();
        assert_eq!((s.checked, s.waited, s.unasked), (4, 96, 100));
    }
}
