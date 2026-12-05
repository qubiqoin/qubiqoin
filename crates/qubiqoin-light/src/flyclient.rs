// Derived from Genoryn Krypton (krypton-light/src/lib.rs, `FlyProof`,
// `sample_heights`, `verify_flyclient`); see NOTICE.

//! FlyClient-style sampled proofs, used for **one thing only**: comparing
//! the total work candidate chains claim before any header is downloaded.
//!
//! Every header commits (`mmr_root`) to the work-weighted Merkle mountain
//! range over all blocks before it. A server proves a tip by sending the tip
//! header, the most recent headers, and a random sample of older headers
//! each with its MMR inclusion proof. [`verify_flyclient`] checks the proof
//! of work of the tip, of every sample and of every recent header, the
//! inclusion of every sample, the difficulty rule over the recent window,
//! and the checkpoint rules, and returns a [`WorkClaim`].
//!
//! A [`WorkClaim`] is a claim, not a verified chain. A sampled proof leaves
//! almost every header unchecked, and upstream audit finding L-1 showed what
//! follows from treating it as more: a server showed a light wallet a chain
//! of blocks nobody had worked for. So nothing in this crate lets a
//! `WorkClaim` stand in for a header: it only decides which server's headers
//! are downloaded first, and whether a server claims anything worth
//! downloading at all. The headers themselves are then verified one by one
//! ([`crate::headers`]), and only that result is ever remembered.

use crate::error::{LightError, Result};
use crate::headers::CLOCK_SKEW_SECS;
use qubiqoin_core::consensus::{expected_difficulty, median_time_past};
use qubiqoin_core::difficulty::WINDOW;
use qubiqoin_core::mmr::{self, MmrNode, MmrProof};
use qubiqoin_core::params::{MAX_FUTURE_DRIFT, MEDIAN_TIME_WINDOW};
use qubiqoin_core::types::BlockHeader;
use qubiqoin_core::{ChainParams, Hash32};
use qubiqoin_pow::Verifier;
use std::collections::BTreeSet;

/// Samples a client asks for besides the genesis block and the checkpoint.
pub const SAMPLE_COUNT: usize = 48;

/// Recent headers a server may send beyond the difficulty window.
pub const MAX_EXTRA_RECENT: u64 = 64;

/// One sampled header with its inclusion proof against the tip's MMR root.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FlySample {
    pub header: BlockHeader,
    pub proof: MmrProof,
}

/// What a server sends to back the total work of its tip.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FlyProof {
    pub tip: BlockHeader,
    /// The most recent headers, oldest first, ending with `tip`'s parent.
    pub recent: Vec<BlockHeader>,
    pub samples: Vec<FlySample>,
}

/// The total work a server's tip commits to, as far as a sampled proof can
/// show it. **Not a verified chain**: see the module documentation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkClaim {
    pub tip_height: u64,
    pub tip_hash: Hash32,
    /// Work of every block before the tip, as committed by the tip's MMR
    /// root, plus the tip's own difficulty.
    pub total_work: u128,
}

/// Heights sampled for a FlyClient check: denser near the tip (where an
/// attacker's fork would start), sparse but present across the whole
/// history. All below `tip_height`, ascending, without duplicates.
pub fn sample_heights(tip_height: u64, count: usize, seed: u64) -> Vec<u64> {
    use rand::{Rng, SeedableRng};
    if tip_height <= 1 {
        return vec![];
    }
    let mut rng = rand::rngs::StdRng::seed_from_u64(seed);
    let mut v: Vec<u64> = (0..count)
        .map(|_| {
            // x in [0,1): density proportional to 1/(1-x) (FlyClient-like).
            let u: f64 = rng.r#gen();
            let delta: f64 = 1.0 / tip_height as f64;
            let x = 1.0 - delta.powf(u);
            ((x * tip_height as f64) as u64).min(tip_height - 1)
        })
        .collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// The heights a client asks a server to prove for a tip at `tip_height`:
/// the genesis block (which ties the proof to this network), this release's
/// checkpoint if it has one, and [`SAMPLE_COUNT`] random heights. Ascending,
/// all below `tip_height`.
pub fn request_heights(params: &ChainParams, tip_height: u64, seed: u64) -> Vec<u64> {
    let mut heights = sample_heights(tip_height, SAMPLE_COUNT, seed);
    if tip_height > 0 {
        heights.push(0);
    }
    if let Some(cp) = params.checkpoint
        && cp.height < tip_height
    {
        heights.push(cp.height);
    }
    heights.sort_unstable();
    heights.dedup();
    heights
}

/// Checks a sampled proof and returns the work it commits to.
///
/// * `expected` are the heights the client asked for (all below the tip
///   height the server reported); every one of them must be proven, and no
///   other.
/// * `now` is this computer's clock in Unix seconds.
///
/// The caller must compare `proof.tip.height` with the height the server
/// reported **before** it drew the samples: a server that names a far
/// greater height than the tip it proves would otherwise have almost every
/// sample fall away (the first half of upstream finding L-1).
/// [`crate::client::LightClient`] does that.
pub fn verify_flyclient(
    params: &ChainParams,
    genesis_hash: &Hash32,
    pow: &Verifier,
    p: &FlyProof,
    expected: &[u64],
    now: u64,
) -> Result<WorkClaim> {
    let bad = |m: String| Err(LightError::Invalid(m));
    let tip = &p.tip;
    if !tip.version_is_valid() {
        return bad("tip has an unsupported version".into());
    }
    let tip_hash = tip.hash();
    if tip.height == 0 {
        // Nothing to sample: the only block is the genesis block, which the
        // client computes itself.
        if tip_hash != *genesis_hash {
            return bad("the server's chain has another genesis block".into());
        }
        if params.checkpoint.is_some() {
            return bad("the server's chain ends before this release's checkpoint".into());
        }
        if !p.recent.is_empty() || !p.samples.is_empty() {
            return bad("a proof for the genesis block carries no headers".into());
        }
        return Ok(WorkClaim {
            tip_height: 0,
            tip_hash,
            total_work: tip.difficulty,
        });
    }
    if !pow.verify(tip.height, &tip.pow_hash(), tip.nonce, tip.difficulty) {
        return bad("tip lacks its proof of work".into());
    }
    // Above the release checkpoint every header must carry real work: a cheap
    // low-difficulty chain presented by a server is refused.
    let cp = params.checkpoint;
    if let Some(cp) = cp
        && tip.height <= cp.height
    {
        return bad(format!(
            "the server's chain ends before this release's checkpoint (block {})",
            cp.height
        ));
    }
    let floor_ok = |h: &BlockHeader| {
        cp.is_none_or(|c| h.height <= c.height || h.difficulty >= c.min_difficulty())
    };
    if !floor_ok(tip) {
        return bad("tip difficulty far below the checkpoint".into());
    }
    // The difficulty rule must be checkable on the latest blocks.
    let need = (WINDOW as u64 + 1).min(tip.height);
    if (p.recent.len() as u64) < need {
        return bad("the server sent too few recent headers to check the difficulty rule".into());
    }
    if p.recent.len() as u64 > need + MAX_EXTRA_RECENT {
        return bad("the server sent too many recent headers".into());
    }
    // No header from the future: a chain whose clock runs ahead could lower
    // its own difficulty quickly (two hours of tolerance for this computer's
    // clock).
    let latest = now
        .saturating_add(MAX_FUTURE_DRIFT)
        .saturating_add(CLOCK_SKEW_SECS);
    if p.recent
        .iter()
        .chain(std::iter::once(tip))
        .any(|h| h.timestamp > latest)
    {
        return bad("the server's chain has blocks dated in the future".into());
    }
    let leaves = tip.height;
    let mut found = BTreeSet::new();
    let mut total_work: Option<u128> = None;
    let mut before_checkpoint: Option<u128> = None;
    let wanted: BTreeSet<u64> = expected.iter().copied().collect();
    if wanted.iter().any(|h| *h >= tip.height) {
        return bad("a requested sample is not below the proven tip".into());
    }
    if p.samples.len() > wanted.len() {
        return bad("the server sent unrequested samples".into());
    }
    for s in &p.samples {
        let h = &s.header;
        // Checked before any proof of work: unrequested samples could only cost CPU.
        if !wanted.contains(&h.height) {
            return bad("the server sent an unrequested sample".into());
        }
        if !found.insert(h.height) {
            return bad(format!("the server sent height {} twice", h.height));
        }
        if s.proof.leaves != leaves || s.proof.leaf_index != h.height {
            return bad(format!(
                "sample {} has a proof of the wrong shape",
                h.height
            ));
        }
        if !h.version_is_valid() {
            return bad(format!("sample {} has an unsupported version", h.height));
        }
        let hash = h.hash();
        if h.height == 0 {
            if hash != *genesis_hash {
                return bad("the server's chain has another genesis block".into());
            }
        } else if !pow.verify(h.height, &h.pow_hash(), h.nonce, h.difficulty) {
            return bad(format!("sample {} lacks its proof of work", h.height));
        }
        let Some((before, total)) =
            mmr::verify_work(&tip.mmr_root, &MmrNode::leaf(&hash, h.difficulty), &s.proof)
        else {
            return bad(format!("sample {} is not in the tip's MMR", h.height));
        };
        // Every proof against the same root must name the same total.
        if total_work.is_some_and(|t| t != total) {
            return bad("samples disagree about the work the tip commits to".into());
        }
        total_work = Some(total);
        if !floor_ok(h) {
            return bad(format!(
                "sample {} has a difficulty far below the checkpoint",
                h.height
            ));
        }
        if let Some(c) = cp
            && h.height == c.height
        {
            if hex::encode(hash) != c.hash {
                return bad("the server's chain does not contain this release's checkpoint".into());
            }
            before_checkpoint = Some(before);
        }
    }
    if let Some(c) = cp
        && !found.contains(&c.height)
    {
        return bad("the server did not prove this release's checkpoint".into());
    }
    // The genesis sample ties the MMR to this network and names its total
    // work: without it the proof says nothing.
    if !found.contains(&0) {
        return bad("the server did not prove the genesis block".into());
    }
    if let Some(e) = expected.iter().find(|e| !found.contains(e)) {
        return bad(format!("the server omitted sampled height {e}"));
    }
    // Recent headers: full linkage, proof of work and the difficulty and
    // median-time rules wherever the window before a header is known.
    let mut prev: Option<(&BlockHeader, Hash32)> = None;
    let mut history: Vec<(u64, u128)> = Vec::new();
    // A recent window that starts at the genesis block is the whole chain:
    // the rules can then be checked for every header of it.
    let complete = p
        .recent
        .first()
        .is_some_and(|h| h.height == 0 && h.hash() == *genesis_hash);
    for h in p.recent.iter().chain(std::iter::once(tip)) {
        if !h.version_is_valid() {
            return bad("a recent header has an unsupported version".into());
        }
        if let Some((pr, pr_hash)) = prev {
            if h.prev != pr_hash || pr.height.checked_add(1) != Some(h.height) {
                return bad("recent headers do not link".into());
            }
            // Rule 2a of section 8.2.
            if h.timestamp < pr.timestamp {
                return bad(format!(
                    "recent header {} is dated before its parent",
                    h.height
                ));
            }
            // Rule A reads the parent and the grandparent only; three
            // known headers before this one (so it is at height 3 or above)
            // are enough (audit finding QBQ-A2-6).
            if (complete || history.len() >= 3)
                && h.difficulty != expected_difficulty(params, &history)
            {
                return bad(format!(
                    "recent header {} does not have the difficulty the rule sets",
                    h.height
                ));
            }
            if (complete || history.len() >= MEDIAN_TIME_WINDOW)
                && h.timestamp <= median_time_past(&history)
            {
                return bad(format!(
                    "recent header {} is dated before the median of the blocks before it",
                    h.height
                ));
            }
        }
        if h.height > 0 && !pow.verify(h.height, &h.pow_hash(), h.nonce, h.difficulty) {
            return bad(format!(
                "recent header {} lacks its proof of work",
                h.height
            ));
        }
        if !floor_ok(h) {
            return bad("recent difficulty far below the checkpoint".into());
        }
        history.push((h.timestamp, h.difficulty));
        prev = Some((h, h.hash()));
    }
    let total = total_work.unwrap_or(0);
    // Since the checkpoint the blocks carry real work on average, not only one by one.
    if let (Some(c), Some(b)) = (cp, before_checkpoint) {
        let blocks = u128::from(tip.height - c.height);
        if total.saturating_sub(b) < blocks.saturating_mul(c.min_difficulty()) {
            return bad("the server's chain carries too little work since the checkpoint".into());
        }
    }
    // The MMR root commits to the work of every block before the tip.
    Ok(WorkClaim {
        tip_height: tip.height,
        tip_hash,
        total_work: total.saturating_add(tip.difficulty),
    })
}

/// Whether the header `h` is the block at its height of the chain that the
/// **verified** header `tip` commits to, given a server's MMR proof.
///
/// `tip` must come from the verified header chain. A proof with altered work
/// values does not verify: every MMR node hashes the work beneath it.
pub fn header_in_chain(h: &BlockHeader, tip: &BlockHeader, proof: &MmrProof) -> bool {
    if h.height >= tip.height {
        return false;
    }
    proof.leaf_index == h.height
        && proof.leaves == tip.height
        && mmr::verify(
            &tip.mmr_root,
            &MmrNode::leaf(&h.hash(), h.difficulty),
            proof,
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    // Ported from upstream `sampling_covers_history_and_recent_blocks`.
    #[test]
    fn sampling_covers_history_and_recent_blocks() {
        let s = sample_heights(1_000_000_000, 80, 42);
        assert!(s.len() > 50);
        assert!(s.iter().any(|&h| h < 500_000_000), "old history sampled");
        assert!(s.iter().any(|&h| h > 999_000_000), "recent blocks sampled");
        assert!(s.iter().all(|&h| h < 1_000_000_000));
        assert!(
            s.windows(2).all(|w| w[0] < w[1]),
            "ascending, no duplicates"
        );
        // The same seed gives the same heights; another seed gives others.
        assert_eq!(s, sample_heights(1_000_000_000, 80, 42));
        assert_ne!(s, sample_heights(1_000_000_000, 80, 43));
        assert!(sample_heights(0, 80, 1).is_empty());
        assert!(sample_heights(1, 80, 1).is_empty());
        assert!(sample_heights(2, 80, 1).iter().all(|&h| h < 2));
    }

    #[test]
    fn requests_always_include_genesis_and_stay_below_the_tip() {
        let p = qubiqoin_core::Network::Devnet.params();
        assert!(request_heights(&p, 0, 7).is_empty());
        assert_eq!(request_heights(&p, 1, 7), vec![0]);
        for tip in [2u64, 5, 90, 91, 92, 5000] {
            let h = request_heights(&p, tip, 7);
            assert_eq!(h.first(), Some(&0), "{tip}");
            assert!(h.iter().all(|x| *x < tip), "{tip}");
            assert!(h.windows(2).all(|w| w[0] < w[1]), "{tip}");
        }
    }
}
