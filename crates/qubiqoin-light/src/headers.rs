// Derived from Genoryn Krypton (krypton-light/src/lib.rs, `CompactVerifier`
// header checks and `seed_history`); see NOTICE.

//! The verified header chain of a light client.
//!
//! **Every header after the trusted starting point is checked as a full node
//! checks it** (specification section 8.2): version, linkage to its parent,
//! timestamp after the median of the last eleven blocks, not before its
//! parent's and not in the future, the difficulty the rule of section 8.4
//! sets after the preceding verified headers, and its KryptoHash proof of work. This is the rule upstream
//! introduced in 1.0.53 (audit finding L-1): before it, a light wallet
//! checked a sampled proof of the tip and then applied blocks whose proof of
//! work nobody had checked, so a server could show it a chain of cheap
//! blocks. Nothing in this module accepts a header on the strength of a
//! sampled proof.
//!
//! The trusted starting point is the genesis block, which the client
//! computes itself from the network parameters; no server supplies it. A
//! chain that starts at genesis also tracks the header MMR, so rule 5 of
//! section 8.2 (`mmr_root`) is checked for every header as well. A release
//! that carries a checkpoint may instead start at the checkpoint block
//! ([`HeaderChain::from_checkpoint`]); at launch there is none
//! (`checkpoint: None`).
//!
//! The chain can only grow in work: [`HeaderChain::adopt`] replaces a suffix
//! of the chain by a verified [`Branch`] only when the branch carries
//! strictly more total work.

use crate::error::{LightError, Result};
use qubiqoin_core::consensus::{self, ParentContext};
use qubiqoin_core::difficulty::WINDOW;
use qubiqoin_core::mmr::{self, MmrNode};
use qubiqoin_core::types::{BlockHeader, genesis_block};
use qubiqoin_core::{ChainParams, CoreError, Hash32};
use qubiqoin_pow::Verifier;
use std::sync::Arc;

/// Headers the consensus checks of the next header look back over.
pub const HEADER_HISTORY: usize = WINDOW + 1;

/// How far ahead of this computer's clock a header may be dated, beyond the
/// consensus drift of 300 seconds: a light wallet runs on machines whose
/// clock is set by hand. A header beyond it is not invalid, only too early.
pub const CLOCK_SKEW_SECS: u64 = 2 * 3600;

/// The peaks of the header MMR: enough to compute the root after every
/// append, in logarithmic space.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Peaks {
    /// Left to right, as `qubiqoin_core::mmr::peaks` orders them.
    nodes: Vec<MmrNode>,
    leaves: u64,
}

impl Peaks {
    pub(crate) fn push(&mut self, leaf: MmrNode) {
        let mut node = leaf;
        // The new leaf merges with the peak to its left while the leaf count
        // has trailing ones, exactly as `qubiqoin_core::mmr::append`.
        let mut n = self.leaves;
        while n & 1 == 1 {
            match self.nodes.pop() {
                Some(left) => node = MmrNode::parent(&left, &node),
                None => break,
            }
            n >>= 1;
        }
        self.nodes.push(node);
        self.leaves = self.leaves.saturating_add(1);
    }
    pub(crate) fn root(&self) -> Hash32 {
        mmr::root_from_peaks(&self.nodes, self.leaves)
    }
}

/// Everything the checks of the next header need about the chain before it.
#[derive(Clone, Debug)]
struct Cursor {
    parent: BlockHeader,
    parent_hash: Hash32,
    /// (timestamp, difficulty) of the last 91 blocks (all of them on a
    /// shorter chain), oldest first, ending with `parent`.
    history: Vec<(u64, u128)>,
    /// The MMR over every block up to and including `parent`. `None` on a
    /// chain that started at a checkpoint, where the earlier blocks are not
    /// known.
    peaks: Option<Peaks>,
    /// Sum of the difficulties of every block up to and including `parent`
    /// (saturating, as MMR work sums).
    work: u128,
}

impl Cursor {
    /// The consensus checks of a header that extends `parent`. Returns the
    /// header's hash.
    fn check(
        &self,
        params: &ChainParams,
        pow: &Verifier,
        h: &BlockHeader,
        now: u64,
    ) -> Result<Hash32> {
        // On a chain that started at a checkpoint the MMR of the earlier
        // blocks is unknown, so rule 5 cannot be checked: the header's own
        // root is passed, which makes that one comparison vacuous. Every
        // other rule is checked in full.
        let mmr_root = match &self.peaks {
            Some(p) => p.root(),
            None => h.mmr_root,
        };
        let ctx = ParentContext {
            parent: &self.parent,
            history: &self.history,
            mmr_root,
        };
        match consensus::check_header(params, pow, &ctx, h, now.saturating_add(CLOCK_SKEW_SECS)) {
            Ok(()) => {}
            Err(CoreError::Future) => return Err(LightError::Future { height: h.height }),
            Err(e) => return Err(LightError::Invalid(format!("header {}: {e}", h.height))),
        }
        let hash = h.hash();
        // Not consensus: which of two valid chains this release keeps.
        if let Some(cp) = params.checkpoint {
            if h.height == cp.height && hex::encode(hash) != cp.hash {
                return Err(LightError::Invalid(format!(
                    "header {}: the chain does not pass through this release's checkpoint",
                    h.height
                )));
            }
            if h.height > cp.height && h.difficulty < cp.min_difficulty() {
                return Err(LightError::Invalid(format!(
                    "header {}: difficulty far below the checkpoint",
                    h.height
                )));
            }
        }
        Ok(hash)
    }

    /// Checks only that `h` links to `parent` (for headers this client
    /// verified in full before it wrote them to its own state file).
    fn check_link(&self, h: &BlockHeader) -> Result<Hash32> {
        if !h.version_is_valid()
            || self.parent.height.checked_add(1) != Some(h.height)
            || h.prev != self.parent_hash
        {
            return Err(LightError::Local(format!(
                "stored header {} does not extend the header before it",
                h.height
            )));
        }
        Ok(h.hash())
    }

    fn advance(&mut self, h: &BlockHeader, hash: Hash32) {
        if let Some(p) = &mut self.peaks {
            p.push(MmrNode::leaf(&hash, h.difficulty));
        }
        self.work = self.work.saturating_add(h.difficulty);
        self.history.push((h.timestamp, h.difficulty));
        if self.history.len() > HEADER_HISTORY {
            self.history.remove(0);
        }
        self.parent = h.clone();
        self.parent_hash = hash;
    }
}

/// A chain of fully verified headers from the trusted starting point.
#[derive(Clone)]
pub struct HeaderChain {
    params: ChainParams,
    pow: Arc<Verifier>,
    genesis_hash: Hash32,
    /// Headers just before the starting point, oldest first (empty on a
    /// chain that starts at genesis). They only feed the difficulty and
    /// median-time rules of the first headers after a checkpoint.
    pre: Vec<BlockHeader>,
    /// The verified headers, starting with the trusted one.
    headers: Vec<BlockHeader>,
    hashes: Vec<Hash32>,
    /// Per header: the total work of the chain up to and including it.
    works: Vec<u128>,
    tip: Cursor,
}

impl core::fmt::Debug for HeaderChain {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("HeaderChain")
            .field("network", &self.params.network)
            .field("start", &self.start_height())
            .field("height", &self.height())
            .field("tip", &hex::encode(self.tip_hash()))
            .field("work", &self.work())
            .finish()
    }
}

/// A verified sequence of headers that extends a [`HeaderChain`] from one of
/// its heights (the fork point). Building one does not change the chain; it
/// replaces the chain's suffix only through [`HeaderChain::adopt`], and only
/// with strictly more work.
#[derive(Clone)]
pub struct Branch {
    params: ChainParams,
    pow: Arc<Verifier>,
    fork_height: u64,
    fork_hash: Hash32,
    cursor: Cursor,
    headers: Vec<BlockHeader>,
    hashes: Vec<Hash32>,
    works: Vec<u128>,
}

impl Branch {
    /// Verifies `h` in full on top of the branch and appends it.
    pub fn push(&mut self, h: &BlockHeader, now: u64) -> Result<()> {
        let hash = self.cursor.check(&self.params, &self.pow, h, now)?;
        self.cursor.advance(h, hash);
        self.headers.push(h.clone());
        self.hashes.push(hash);
        self.works.push(self.cursor.work);
        Ok(())
    }
    /// Height of the last block the branch shares with the chain.
    pub fn fork_height(&self) -> u64 {
        self.fork_height
    }
    pub fn tip_height(&self) -> u64 {
        self.cursor.parent.height
    }
    pub fn tip_hash(&self) -> Hash32 {
        self.cursor.parent_hash
    }
    /// Total verified work of the chain that ends with this branch.
    pub fn work(&self) -> u128 {
        self.cursor.work
    }
    /// Number of headers verified on this branch.
    pub fn len(&self) -> usize {
        self.headers.len()
    }
    pub fn is_empty(&self) -> bool {
        self.headers.is_empty()
    }
}

fn not_launched(params: &ChainParams) -> Result<()> {
    if params.is_launched() {
        Ok(())
    } else {
        // `qubiqoin_core::params`: software must refuse to run a network
        // whose genesis is not frozen.
        Err(LightError::Request(format!(
            "{} has not launched: its genesis block is not frozen",
            params.network.as_str()
        )))
    }
}

impl HeaderChain {
    /// A chain holding only the genesis block of the network, which is
    /// computed here from the parameters and trusted as the definition of
    /// the network.
    pub fn new(params: ChainParams) -> Result<Self> {
        not_launched(&params)?;
        let genesis = genesis_block(&params).header;
        let genesis_hash = genesis.hash();
        let pow = Arc::new(Verifier::new(params.pow, genesis_hash));
        let mut peaks = Peaks::default();
        peaks.push(MmrNode::leaf(&genesis_hash, genesis.difficulty));
        let tip = Cursor {
            parent: genesis.clone(),
            parent_hash: genesis_hash,
            history: vec![(genesis.timestamp, genesis.difficulty)],
            peaks: Some(peaks),
            work: genesis.difficulty,
        };
        Ok(Self {
            params,
            pow,
            genesis_hash,
            pre: Vec::new(),
            works: vec![genesis.difficulty],
            headers: vec![genesis],
            hashes: vec![genesis_hash],
            tip,
        })
    }

    /// A chain that starts at this release's checkpoint block instead of the
    /// genesis block. `checkpoint` must hash to the checkpoint of `params`,
    /// and `before` must hold the headers just before it, oldest first, as
    /// far back as the difficulty rule looks (90 of them, or all down to the
    /// genesis block): they must link up to the checkpoint.
    ///
    /// The headers of `before` are tied to the checkpoint by their hashes
    /// only; their own proof of work is vouched for by the checkpoint. On
    /// such a chain the `mmr_root` of later headers cannot be recomputed
    /// (the earlier blocks are not known) and is not checked.
    pub fn from_checkpoint(
        params: ChainParams,
        checkpoint: BlockHeader,
        before: &[BlockHeader],
    ) -> Result<Self> {
        not_launched(&params)?;
        let Some(cp) = params.checkpoint else {
            return Err(LightError::Request(
                "this release has no checkpoint: start at the genesis block".into(),
            ));
        };
        let hash = checkpoint.hash();
        if checkpoint.height != cp.height || hex::encode(hash) != cp.hash {
            return Err(LightError::invalid(
                "the header is not this release's checkpoint",
            ));
        }
        let need = (WINDOW as u64).min(checkpoint.height);
        if (before.len() as u64) < need {
            return Err(LightError::invalid(
                "the earlier headers are not known as far back as the difficulty rule looks",
            ));
        }
        let mut next = &checkpoint;
        for h in before.iter().rev() {
            if next.prev != h.hash() || h.height.checked_add(1) != Some(next.height) {
                return Err(LightError::invalid(
                    "earlier headers do not link to the checkpoint",
                ));
            }
            next = h;
        }
        let keep = before.len().saturating_sub(WINDOW);
        let pre: Vec<BlockHeader> = before.get(keep..).unwrap_or(&[]).to_vec();
        let mut history: Vec<(u64, u128)> =
            pre.iter().map(|h| (h.timestamp, h.difficulty)).collect();
        history.push((checkpoint.timestamp, checkpoint.difficulty));
        let genesis_hash = genesis_block(&params).hash();
        let pow = Arc::new(Verifier::new(params.pow, genesis_hash));
        let tip = Cursor {
            parent: checkpoint.clone(),
            parent_hash: hash,
            history,
            peaks: None,
            work: cp.work,
        };
        Ok(Self {
            params,
            pow,
            genesis_hash,
            pre,
            headers: vec![checkpoint],
            hashes: vec![hash],
            works: vec![cp.work],
            tip,
        })
    }

    /// Rebuilds a chain from headers this client verified earlier and wrote
    /// to its own state file. With `verify_at = Some(now)` every header is
    /// verified again in full; with `None` only the links between them are
    /// checked (the file is then trusted like the wallet file next to it).
    pub(crate) fn from_stored(
        params: ChainParams,
        pre: &[BlockHeader],
        headers: &[BlockHeader],
        verify_at: Option<u64>,
    ) -> Result<Self> {
        let Some((first, rest)) = headers.split_first() else {
            return Err(LightError::Local("the stored chain is empty".into()));
        };
        let mut chain = if first.height == 0 {
            let chain = Self::new(params)?;
            if chain.genesis_hash != first.hash() || !pre.is_empty() {
                return Err(LightError::Local(
                    "the stored chain is for another network".into(),
                ));
            }
            chain
        } else {
            Self::from_checkpoint(params, first.clone(), pre)
                .map_err(|e| LightError::Local(format!("stored checkpoint: {e}")))?
        };
        for h in rest {
            match verify_at {
                Some(now) => chain
                    .append(h, now)
                    .map_err(|e| LightError::Local(format!("stored chain: {e}")))?,
                None => {
                    let hash = chain.tip.check_link(h)?;
                    chain.push_verified(h, hash);
                }
            }
        }
        Ok(chain)
    }

    fn push_verified(&mut self, h: &BlockHeader, hash: Hash32) {
        self.tip.advance(h, hash);
        self.headers.push(h.clone());
        self.hashes.push(hash);
        self.works.push(self.tip.work);
    }

    pub fn params(&self) -> &ChainParams {
        &self.params
    }
    /// The proof-of-work verifier of this chain (seeded with its genesis).
    pub fn pow(&self) -> &Arc<Verifier> {
        &self.pow
    }
    pub fn genesis_hash(&self) -> Hash32 {
        self.genesis_hash
    }
    /// Height of the trusted starting point (0 at launch).
    pub fn start_height(&self) -> u64 {
        self.headers.first().map_or(0, |h| h.height)
    }
    /// The verified tip.
    pub fn tip(&self) -> &BlockHeader {
        &self.tip.parent
    }
    pub fn tip_hash(&self) -> Hash32 {
        self.tip.parent_hash
    }
    pub fn height(&self) -> u64 {
        self.tip.parent.height
    }
    /// Total verified work: the sum of the difficulties of every block from
    /// the genesis block through the tip.
    pub fn work(&self) -> u128 {
        self.tip.work
    }
    /// The headers before the starting point that seed the difficulty rule
    /// (empty on a chain that starts at genesis).
    pub fn pre_headers(&self) -> &[BlockHeader] {
        &self.pre
    }
    /// Every verified header, starting with the trusted one.
    pub fn headers(&self) -> &[BlockHeader] {
        &self.headers
    }

    fn index_of(&self, height: u64) -> Option<usize> {
        usize::try_from(height.checked_sub(self.start_height())?)
            .ok()
            .filter(|i| *i < self.headers.len())
    }
    /// The verified header at `height`, if the chain holds it.
    pub fn header(&self, height: u64) -> Option<&BlockHeader> {
        self.headers.get(self.index_of(height)?)
    }
    /// Hash of the verified header at `height`.
    pub fn hash_at(&self, height: u64) -> Option<Hash32> {
        self.hashes.get(self.index_of(height)?).copied()
    }
    /// Whether the block with this hash at this height is on the verified chain.
    pub fn contains(&self, height: u64, hash: &Hash32) -> bool {
        self.hash_at(height) == Some(*hash)
    }
    /// Total work of the verified chain up to and including the block at
    /// `height`.
    pub fn work_at(&self, height: u64) -> Option<u128> {
        self.works.get(self.index_of(height)?).copied()
    }

    /// (timestamp, difficulty) of the last 91 blocks ending with the block
    /// at `height`, oldest first.
    fn history_ending_at(&self, height: u64) -> Option<Vec<(u64, u128)>> {
        let end = self.index_of(height)? + 1;
        let known = self.pre.len() + end;
        let skip = known.saturating_sub(HEADER_HISTORY);
        Some(
            self.pre
                .iter()
                .chain(self.headers.get(..end)?.iter())
                .skip(skip)
                .map(|h| (h.timestamp, h.difficulty))
                .collect(),
        )
    }

    /// Median-time-past of the block at `height`: what `after_time`
    /// conditions of the transactions of block `height + 1` are compared
    /// with.
    pub fn mtp_at(&self, height: u64) -> Option<u64> {
        Some(consensus::median_time_past(
            &self.history_ending_at(height)?,
        ))
    }

    /// Confirmations of a block at `height`, counted from the **verified**
    /// tip (never from a height a server names): 1 for the tip itself,
    /// `None` for a height the chain has not verified.
    pub fn confirmations(&self, height: u64) -> Option<u64> {
        self.index_of(height)?;
        Some(self.height() - height + 1)
    }

    fn cursor_at(&self, height: u64) -> Result<Cursor> {
        if height == self.height() {
            return Ok(self.tip.clone());
        }
        let (Some(i), Some(history)) = (self.index_of(height), self.history_ending_at(height))
        else {
            return Err(LightError::Request(format!(
                "height {height} is not on the verified chain"
            )));
        };
        let (Some(parent), Some(parent_hash), Some(work), Some(upto), Some(hashes)) = (
            self.headers.get(i),
            self.hashes.get(i),
            self.works.get(i),
            self.headers.get(..=i),
            self.hashes.get(..=i),
        ) else {
            return Err(LightError::Request(format!(
                "height {height} is not on the verified chain"
            )));
        };
        // The MMR peaks at an earlier height are rebuilt from the headers up
        // to it (two hashes per header; forks below the tip are rare).
        let mut peaks = self.tip.peaks.as_ref().map(|_| Peaks::default());
        if let Some(p) = &mut peaks {
            for (h, hash) in upto.iter().zip(hashes) {
                p.push(MmrNode::leaf(hash, h.difficulty));
            }
        }
        Ok(Cursor {
            parent: parent.clone(),
            parent_hash: *parent_hash,
            history,
            peaks,
            work: *work,
        })
    }

    /// Checks `h` as the next header after the tip, without appending it.
    pub fn check_next(&self, h: &BlockHeader, now: u64) -> Result<()> {
        self.tip.check(&self.params, &self.pow, h, now).map(|_| ())
    }

    /// Verifies `h` in full as the next header after the tip and appends it.
    /// `now` is this computer's clock in Unix seconds.
    pub fn append(&mut self, h: &BlockHeader, now: u64) -> Result<()> {
        let hash = self.tip.check(&self.params, &self.pow, h, now)?;
        self.push_verified(h, hash);
        Ok(())
    }

    /// An empty branch that starts after the verified block at `height`.
    pub fn branch_at(&self, height: u64) -> Result<Branch> {
        let cursor = self.cursor_at(height)?;
        Ok(Branch {
            params: self.params.clone(),
            pow: self.pow.clone(),
            fork_height: height,
            fork_hash: cursor.parent_hash,
            cursor,
            headers: Vec::new(),
            hashes: Vec::new(),
            works: Vec::new(),
        })
    }

    /// Replaces everything after the branch's fork point by the branch, if
    /// and only if the resulting chain carries **strictly more** total work
    /// than the current one. Returns whether the chain changed. A branch with
    /// equal or less work is not an error: it is a valid chain that is not
    /// better.
    pub fn adopt(&mut self, branch: Branch) -> Result<bool> {
        if self.hash_at(branch.fork_height) != Some(branch.fork_hash) {
            return Err(LightError::Request(
                "the branch does not start on this chain".into(),
            ));
        }
        if branch.work() <= self.work() {
            return Ok(false);
        }
        let Some(keep) = self.index_of(branch.fork_height) else {
            return Err(LightError::Request(
                "the branch does not start on this chain".into(),
            ));
        };
        self.headers.truncate(keep + 1);
        self.hashes.truncate(keep + 1);
        self.works.truncate(keep + 1);
        self.headers.extend(branch.headers);
        self.hashes.extend(branch.hashes);
        self.works.extend(branch.works);
        self.tip = branch.cursor;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qubiqoin_core::Network;
    use qubiqoin_core::mmr::MemMmr;

    #[test]
    fn peaks_give_the_root_of_the_full_mmr() {
        let mut full = MemMmr::default();
        let mut peaks = Peaks::default();
        assert_eq!(peaks.root(), full.root());
        for i in 0..300u64 {
            let leaf = MmrNode::leaf(&[(i % 251) as u8; 32], 1 + i as u128 * 7);
            full.push(leaf);
            peaks.push(leaf);
            assert_eq!(peaks.root(), full.root(), "{} leaves", i + 1);
            assert_eq!(peaks.nodes.len(), (i + 1).count_ones() as usize);
        }
    }

    #[test]
    fn a_new_chain_holds_only_its_own_genesis() {
        let p = Network::Devnet.params();
        let c = HeaderChain::new(p.clone()).unwrap();
        assert_eq!(c.height(), 0);
        assert_eq!(c.start_height(), 0);
        assert_eq!(c.tip_hash(), p.genesis_hash());
        assert_eq!(c.genesis_hash(), p.genesis_hash());
        assert_eq!(c.work(), p.initial_difficulty);
        assert_eq!(c.header(0), Some(&genesis_block(&p).header));
        assert!(c.header(1).is_none());
        assert_eq!(c.confirmations(0), Some(1));
        assert_eq!(c.confirmations(1), None);
        assert_eq!(c.mtp_at(0), Some(p.genesis_time));
        assert!(c.contains(0, &p.genesis_hash()));
        assert!(!c.contains(0, &[0; 32]));
        // A testnet chain has another genesis and another verifier seed.
        let t = HeaderChain::new(Network::Testnet.params()).unwrap();
        assert_ne!(t.genesis_hash(), c.genesis_hash());
    }

    /// Mainnet has no genesis yet: software must refuse to run it.
    #[test]
    fn a_network_that_has_not_launched_is_refused() {
        let p = Network::Mainnet.params();
        assert!(!p.is_launched(), "update this test when mainnet is frozen");
        let e = HeaderChain::new(p).unwrap_err();
        assert!(matches!(e, LightError::Request(_)), "{e}");
        assert!(e.to_string().contains("not launched"), "{e}");
    }

    #[test]
    fn without_a_checkpoint_the_chain_starts_at_genesis() {
        let p = Network::Devnet.params();
        assert!(p.checkpoint.is_none(), "there is no checkpoint at launch");
        let g = genesis_block(&p).header;
        let e = HeaderChain::from_checkpoint(p, g, &[]).unwrap_err();
        assert!(e.to_string().contains("no checkpoint"), "{e}");
    }
}
