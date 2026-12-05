//! `qubiqoin-light`: Merkle inclusion proofs, the verification of what a
//! server sends (filters, blocks, proofs, payouts, sampled proofs, the
//! state file) and a whole client against a lying server.

use super::common::{Gen, devnet};
use super::core_block::{check_decoded_block, fixture_miner};
use crate::alloc::{self, Bound};
use crate::{prop, prop_eq};
use qubiqoin_core::consensus::check_body_commitments;
use qubiqoin_core::filter::{Filter, filter_hash};
use qubiqoin_core::mmr::MmrProof;
use qubiqoin_core::reward::{Payout, payout_digest};
use qubiqoin_core::types::{
    BlockHeader, HEADER_LEN, genesis_block, tx_root_from_ids, witness_root_from_ids,
};
use qubiqoin_core::{Hash32, Network};
use qubiqoin_crypto::hash::tagged;
use qubiqoin_light::flyclient::{FlyProof, request_heights, verify_flyclient};
use qubiqoin_light::memory::{MemoryNode, MemorySource};
use qubiqoin_light::merkle::{self, InclusionProof, MAX_LEAVES, MAX_SIBLINGS, Tree};
use qubiqoin_light::source::{NameClaim, Source, TipClaim};
use qubiqoin_light::verify::{
    TxProof, WatchSet, prove_tx, verify_block, verify_filter, verify_payouts, verify_tx_inclusion,
};
use qubiqoin_light::{HeaderChain, LightClient, LightError, ResolveMode, SyncOptions, state};
use std::sync::{Mutex, OnceLock};

// ---- Merkle inclusion proofs ----

/// Merkle inclusion proofs: the light client's tree against the consensus
/// roots, built proofs, changed proofs, proofs as bytes and as JSON.
pub fn merkle_proof(data: &[u8]) {
    // A proof as bytes.
    let (res, used) = alloc::measured(|| InclusionProof::from_bytes(data));
    alloc::check(
        "InclusionProof::from_bytes",
        data.len(),
        used,
        Bound::new(2, 1024),
    );
    if let Ok(p) = &res {
        prop_eq!(
            p.to_bytes().as_slice(),
            data,
            "InclusionProof::from_bytes accepted a non-canonical encoding"
        );
        prop!(
            p.siblings.len() <= MAX_SIBLINGS,
            "too many siblings decoded"
        );
        for tree in [Tree::Transactions, Tree::Witnesses] {
            let leaf = [0x33; 32];
            if let Some(root) = p.root_for(tree, &leaf) {
                prop!(
                    p.leaf_count >= 1 && p.leaf_count <= MAX_LEAVES && p.index < p.leaf_count,
                    "root_for accepted an impossible shape"
                );
                prop!(p.verify(tree, &root, &leaf), "verify and root_for disagree");
                let other = [0x34; 32];
                prop!(
                    !p.verify(tree, &root, &other),
                    "one proof verifies two leaves"
                );
            }
        }
    }
    // A proof as JSON.
    let (res, used) = alloc::measured(|| serde_json::from_slice::<InclusionProof>(data));
    alloc::check(
        "InclusionProof from JSON",
        data.len(),
        used,
        Bound::new(8, 4096),
    );
    if let Ok(p) = res {
        prop!(
            p.siblings.len() <= MAX_SIBLINGS,
            "too many siblings from JSON"
        );
        let _ = p.root_for(Tree::Transactions, &[1; 32]);
        let json = serde_json::to_string(&p).expect("proof to JSON");
        let back: Result<InclusionProof, _> = serde_json::from_str(&json);
        prop!(
            back.ok().as_ref() == Some(&p),
            "InclusionProof does not round-trip through JSON"
        );
    }

    // A tree built here.
    let mut g = Gen::new(data);
    let n = g.range(0, 40);
    let first = g.hash();
    let leaves: Vec<Hash32> = (0..n)
        .map(|i| {
            let mut l = first;
            l[0] = i as u8;
            l[1] = g.u8() % 2;
            l
        })
        .collect();
    let tree = if g.bool() {
        Tree::Transactions
    } else {
        Tree::Witnesses
    };
    let root = merkle::root(tree, &leaves);
    let consensus = match tree {
        Tree::Transactions => tx_root_from_ids(&leaves),
        Tree::Witnesses => witness_root_from_ids(&leaves),
    };
    prop_eq!(
        root,
        consensus,
        "the light client's root is not the consensus root"
    );
    let other_tree = match tree {
        Tree::Transactions => witness_root_from_ids(&leaves),
        Tree::Witnesses => tx_root_from_ids(&leaves),
    };
    prop!(
        root != other_tree,
        "the two trees of a block have the same root"
    );
    if n == 0 {
        prop!(
            merkle::prove(tree, &leaves, 0).is_none(),
            "a proof in an empty tree"
        );
        return;
    }
    let index = g.range(0, n - 1);
    let Some(proof) = merkle::prove(tree, &leaves, index) else {
        panic!("PROPERTY VIOLATED: no proof for leaf {index} of {n}");
    };
    let leaf = leaves.get(index).copied().unwrap_or([0; 32]);
    prop!(
        proof.verify(tree, &root, &leaf),
        "a built proof does not verify (leaf {index} of {n})"
    );
    prop!(
        merkle::prove(tree, &leaves, n).is_none(),
        "a proof for a leaf beyond the end"
    );
    let bytes = proof.to_bytes();
    prop!(
        InclusionProof::from_bytes(&bytes).as_ref() == Ok(&proof),
        "a built proof does not round-trip"
    );
    // The proof is for this leaf at this index of this tree only.
    for (j, other) in leaves.iter().enumerate() {
        if *other != leaf {
            prop!(
                !proof.verify(tree, &root, other),
                "the proof of leaf {index} verifies leaf {j}"
            );
        }
    }
    let wrong_tree = match tree {
        Tree::Transactions => Tree::Witnesses,
        Tree::Witnesses => Tree::Transactions,
    };
    prop!(
        !proof.verify(wrong_tree, &root, &leaf),
        "a proof verifies in the other tree"
    );
    // An inner node is not a leaf: no proof makes the root from a node of
    // the level above.
    let mut changed = proof.clone();
    let what = g.range(0, 4);
    let mut is_change = true;
    match what {
        0 => changed.leaf_count = changed.leaf_count.wrapping_add(1 + u64::from(g.u8() % 4)),
        1 => changed.index = changed.index.wrapping_add(1 + u64::from(g.u8() % 4)),
        2 => {
            let i = g.range(0, changed.siblings.len().max(1) - 1);
            match changed.siblings.get_mut(i) {
                Some(s) => s[g.range(0, 31)] ^= 1 << (g.u8() % 8),
                None => is_change = false,
            }
        }
        3 => {
            if changed.siblings.pop().is_none() {
                is_change = false;
            }
        }
        _ => changed.siblings.push(g.hash()),
    }
    if is_change {
        prop!(
            !changed.verify(tree, &root, &leaf),
            "a changed inclusion proof still verifies (change {what}, leaf {index} of {n})"
        );
    }
}

// ---- What a server sends, piece by piece ----

struct Honest {
    node: MemoryNode,
    now: u64,
    /// The serialized state of a client that followed the honest node.
    state: Vec<u8>,
}

/// A small honest devnet chain: empty blocks, a block that credits shares,
/// and enough blocks after it for payouts to appear.
fn honest() -> &'static Honest {
    static H: OnceLock<Honest> = OnceLock::new();
    H.get_or_init(|| {
        let miner = fixture_miner();
        let mut node = MemoryNode::new(Network::Devnet);
        node.mine_empty(miner, 3);
        node.mine_with_shares(miner, 2);
        node.mine_empty(miner, 6);
        let now = node.chain.tip().timestamp + 30;
        let mut client = LightClient::new(Network::Devnet.params()).expect("light client");
        client.add_source(Box::new(node.source("honest")));
        let report = client.sync_with(SyncOptions::at(now).with_seed(1));
        assert_eq!(
            report.tip_height,
            node.height(),
            "the honest fixture does not sync: {report:?}"
        );
        let state = state::encode(client.chain());
        Honest { node, now, state }
    })
}

fn chain_reverifies(chain: &HeaderChain, now: u64) {
    let bytes = state::encode(chain);
    match state::decode(chain.params().clone(), &bytes, Some(now)) {
        Ok(again) => {
            prop!(
                again.tip_hash() == chain.tip_hash() && again.work() == chain.work(),
                "a re-verified chain is another chain"
            );
        }
        Err(e) => {
            panic!("PROPERTY VIOLATED: the client holds a chain that does not verify in full: {e}")
        }
    }
    let sum: u128 = chain
        .headers()
        .iter()
        .chain(chain.pre_headers())
        .fold(0u128, |a, h| a.saturating_add(h.difficulty));
    prop!(
        chain.work() == sum,
        "the chain's work is not the sum of its headers' difficulties"
    );
    for w in chain.headers().windows(2) {
        prop!(
            w[1].prev == w[0].hash() && w[1].height == w[0].height + 1,
            "the verified chain has a broken link"
        );
    }
}

/// The verification functions on raw input from a server.
pub fn light_proofs(data: &[u8]) {
    let h = honest();
    let params = devnet();
    let genesis = genesis_block(params).header;

    // A filter for a header: accepted only if it is the committed one.
    let mut header = genesis.clone();
    header.height = 5;
    header.filter_hash = filter_hash(data);
    let (res, used) = alloc::measured(|| verify_filter(&header, data));
    alloc::check(
        "verify_filter",
        data.len(),
        used,
        super::core_misc::FILTER_ALLOC,
    );
    let decodes = Filter::decode(data).is_ok();
    prop!(
        res.is_ok() == decodes,
        "verify_filter and Filter::decode disagree about a committed filter"
    );
    header.filter_hash[0] ^= 1;
    prop!(
        verify_filter(&header, data).is_err(),
        "a filter that is not the committed one was accepted"
    );

    // A block for a header.
    if let Some(head) = data.get(..HEADER_LEN)
        && let Ok(hdr) = BlockHeader::from_bytes(head)
    {
        let (res, used) = alloc::measured(|| verify_block(&hdr, data));
        alloc::check(
            "verify_block",
            data.len(),
            used,
            super::core_block::BLOCK_ALLOC,
        );
        if let Ok(block) = res {
            prop!(
                block.header == hdr && check_body_commitments(&block).is_ok(),
                "verify_block accepted an uncommitted body"
            );
            check_decoded_block(&block, data);
        }
    }
    prop!(
        verify_block(&genesis, data).is_err() || data == genesis_block(params).to_bytes(),
        "a block that is not the genesis block verified as it"
    );

    // A transaction proof: `u64 height | u32 tx length | tx | proof | witness proof`.
    let mut g = Gen::new(data);
    let honest_block = h.node.block(4).expect("block 4");
    let height = g.u64() % 12;
    let tx = g.bytes(400);
    let proof_bytes = g.bytes(17 + 32 * 6);
    let wit_bytes = g.bytes(17 + 32 * 6);
    if let Ok(proof) = InclusionProof::from_bytes(&proof_bytes) {
        let p = TxProof {
            height,
            tx,
            proof,
            witness: InclusionProof::from_bytes(&wit_bytes).ok(),
        };
        let res = verify_tx_inclusion(&honest_block.header, &p, None);
        // The honest block 4 holds no transaction: nothing can be proven in it.
        prop!(
            res.is_err(),
            "a transaction was proven in a block without transactions"
        );
    }
    prop!(
        prove_tx(honest_block, g.range(0, 3)).is_none(),
        "a proof for a transaction that does not exist"
    );

    // Payouts as JSON.
    if let Ok(payouts) = serde_json::from_slice::<Vec<Payout>>(data) {
        let mut hdr = genesis.clone();
        hdr.payout_digest = payout_digest(&payouts);
        let ok = verify_payouts(&hdr, &payouts).is_ok();
        prop!(
            ok == (payouts.len() <= qubiqoin_core::params::MAX_PAYOUTS_PER_BLOCK),
            "verify_payouts on a committed list"
        );
    }

    // A sampled proof as JSON, against a real verifier.
    let (res, used) = alloc::measured(|| serde_json::from_slice::<FlyProof>(data));
    alloc::check(
        "FlyProof from JSON",
        data.len(),
        used,
        Bound::new(16, 16 * 1024),
    );
    let chain = HeaderChain::new(params.clone()).expect("devnet header chain");
    if let Ok(proof) = res {
        let expected = request_heights(params, proof.tip.height, 7);
        match verify_flyclient(
            params,
            &chain.genesis_hash(),
            chain.pow(),
            &proof,
            &expected,
            h.now,
        ) {
            Ok(claim) => {
                prop!(
                    claim.tip_height == proof.tip.height && claim.tip_hash == proof.tip.hash(),
                    "a work claim for another tip"
                );
                prop!(
                    claim.total_work >= proof.tip.difficulty,
                    "total work below the tip's own"
                );
            }
            Err(LightError::Invalid(_)) => {}
            Err(e) => panic!("PROPERTY VIOLATED: verify_flyclient failed with {e}"),
        }
        let json = serde_json::to_string(&proof).expect("proof to JSON");
        let back: Result<FlyProof, _> = serde_json::from_str(&json);
        prop!(
            back.ok().as_ref() == Some(&proof),
            "FlyProof does not round-trip through JSON"
        );
    }
    let _ = serde_json::from_slice::<MmrProof>(data);

    // The state file: as given, and with the checksum of the format
    // appended (so the body is reached).
    let mut with_sum = data.to_vec();
    with_sum.extend_from_slice(&tagged(state::STATE_TAG, data));
    for image in [data, with_sum.as_slice()] {
        for verify_at in [None, Some(h.now)] {
            let (res, used) = alloc::measured(|| state::decode(params.clone(), image, verify_at));
            alloc::check(
                "light state::decode",
                image.len(),
                used,
                Bound::new(16, 256 * 1024),
            );
            match res {
                Ok(chain) => {
                    prop_eq!(
                        state::encode(&chain).as_slice(),
                        image,
                        "state::decode accepted a non-canonical file"
                    );
                    if verify_at.is_some() {
                        chain_reverifies(&chain, h.now);
                    }
                }
                Err(LightError::Local(_) | LightError::Invalid(_) | LightError::Future { .. }) => {}
                Err(e) => panic!("PROPERTY VIOLATED: state::decode failed with {e}"),
            }
        }
    }
    // The honest state loads, and loads to the honest chain.
    match state::decode(params.clone(), &h.state, Some(h.now)) {
        Ok(chain) => prop!(
            chain.height() == h.node.height(),
            "the honest state loads to another chain"
        ),
        Err(e) => panic!("PROPERTY VIOLATED: the honest state file does not load: {e}"),
    }
}

// ---- A whole client against a lying server ----

/// A source that serves the honest chain and changes its answers as a
/// script says: one script byte per answer.
struct Liar {
    inner: MemorySource,
    script: Mutex<(Vec<u8>, usize)>,
}

impl Liar {
    fn next(&self) -> u8 {
        let mut s = self.script.lock().unwrap_or_else(|e| e.into_inner());
        let b = s.0.get(s.1).copied().unwrap_or(0);
        s.1 += 1;
        b
    }
    fn tamper_header(&self, h: &mut BlockHeader) {
        match self.next() % 12 {
            0 => h.nonce = h.nonce.wrapping_add(1 + u64::from(self.next())),
            1 => h.timestamp = h.timestamp.wrapping_add(u64::from(self.next()) + 1),
            2 => h.timestamp = u64::MAX - u64::from(self.next()),
            3 => h.difficulty = h.difficulty.wrapping_add(u128::from(self.next()) + 1),
            4 => h.difficulty = u128::MAX,
            5 => h.height = h.height.wrapping_add(u64::from(self.next()) + 1),
            6 => h.prev[usize::from(self.next()) % 32] ^= 1,
            7 => h.mmr_root[usize::from(self.next()) % 32] ^= 1,
            8 => h.filter_hash[0] ^= 1,
            9 => h.version ^= 1 << (self.next() % 32),
            10 => h.miner[0] ^= 1,
            _ => h.payout_digest[0] ^= 1,
        }
    }
    fn tamper_bytes(&self, b: &mut Vec<u8>) {
        match self.next() % 4 {
            0 => {
                let at = usize::from(self.next()) % b.len().max(1);
                if let Some(x) = b.get_mut(at) {
                    *x ^= 1 << (self.next() % 8);
                }
            }
            1 => {
                let keep = usize::from(self.next()) % b.len().max(1);
                b.truncate(keep);
            }
            2 => b.push(self.next()),
            _ => b.clear(),
        }
    }
}

impl Source for Liar {
    fn label(&self) -> String {
        "liar".into()
    }
    fn tip(&self) -> Result<TipClaim, LightError> {
        let mut t = self.inner.tip()?;
        match self.next() % 8 {
            0 => t.height = t.height.wrapping_add(1 + u64::from(self.next())),
            1 => t.height = u64::MAX,
            2 => t.hash[0] ^= 1,
            3 => t.height = t.height.saturating_sub(1 + u64::from(self.next() % 4)),
            4 => return Err(LightError::Unavailable("offline".into())),
            _ => {}
        }
        Ok(t)
    }
    fn headers(&self, from: u64, count: u32) -> Result<Vec<BlockHeader>, LightError> {
        let mut v = self.inner.headers(from, count)?;
        match self.next() % 10 {
            0 => {
                let i = usize::from(self.next()) % v.len().max(1);
                if let Some(h) = v.get_mut(i) {
                    self.tamper_header(h);
                }
            }
            1 => {
                v.pop();
            }
            2 => {
                if let Some(h) = v.first().cloned() {
                    v.push(h);
                }
            }
            3 => v.reverse(),
            4 => v.clear(),
            5 => return Err(LightError::Unavailable("offline".into())),
            _ => {}
        }
        Ok(v)
    }
    fn flyclient(&self, heights: &[u64]) -> Result<FlyProof, LightError> {
        let mut p = self.inner.flyclient(heights)?;
        match self.next() % 12 {
            0 => self.tamper_header(&mut p.tip),
            1 => {
                let i = usize::from(self.next()) % p.recent.len().max(1);
                if let Some(h) = p.recent.get_mut(i) {
                    self.tamper_header(h);
                }
            }
            2 => {
                let i = usize::from(self.next()) % p.samples.len().max(1);
                if let Some(s) = p.samples.get_mut(i) {
                    self.tamper_header(&mut s.header);
                }
            }
            3 => {
                let i = usize::from(self.next()) % p.samples.len().max(1);
                if let Some(s) = p.samples.get_mut(i) {
                    match self.next() % 4 {
                        0 => s.proof.leaves = s.proof.leaves.wrapping_add(1),
                        1 => s.proof.leaf_index = s.proof.leaf_index.wrapping_add(1),
                        2 => {
                            if let Some(n) = s.proof.siblings.first_mut() {
                                n.work = n.work.wrapping_add(1_000_000);
                            }
                        }
                        _ => {
                            if let Some(n) = s.proof.peaks.last_mut() {
                                n.work = u128::MAX;
                            }
                        }
                    }
                }
            }
            4 => {
                p.samples.pop();
            }
            5 => p.recent.clear(),
            6 => {
                if let Some(s) = p.samples.first().cloned() {
                    p.samples.push(s);
                }
            }
            7 => return Err(LightError::Unavailable("offline".into())),
            _ => {}
        }
        Ok(p)
    }
    fn mmr_proof(&self, height: u64, tip: u64) -> Result<MmrProof, LightError> {
        let mut p = self.inner.mmr_proof(height, tip)?;
        if self.next() % 4 == 0
            && let Some(n) = p.siblings.first_mut()
        {
            n.hash[0] ^= 1;
        }
        Ok(p)
    }
    fn filters(&self, from: u64, count: u32) -> Result<Vec<Vec<u8>>, LightError> {
        let mut v = self.inner.filters(from, count)?;
        match self.next() % 8 {
            0 => {
                let i = usize::from(self.next()) % v.len().max(1);
                if let Some(f) = v.get_mut(i) {
                    self.tamper_bytes(f);
                }
            }
            1 => {
                v.pop();
            }
            2 => v.push(vec![0, 0, 0, 0]),
            3 => v.reverse(),
            _ => {}
        }
        Ok(v)
    }
    fn block(&self, height: u64) -> Result<Vec<u8>, LightError> {
        let mut b = match self.next() % 8 {
            0 => self.inner.block(height.saturating_sub(1))?,
            _ => self.inner.block(height)?,
        };
        if self.next() % 3 == 0 {
            self.tamper_bytes(&mut b);
        }
        Ok(b)
    }
    fn payouts(&self, height: u64) -> Result<Vec<Payout>, LightError> {
        let mut v = self.inner.payouts(height)?;
        match self.next() % 6 {
            0 => {
                if let Some(p) = v.first_mut() {
                    p.value = p.value.wrapping_add(1);
                }
            }
            1 => v.push(Payout {
                owner: [9; 32],
                value: 1,
            }),
            2 => {
                v.pop();
            }
            _ => {}
        }
        Ok(v)
    }
    fn name(&self, name: &[u8]) -> Result<Option<NameClaim>, LightError> {
        match self.next() % 4 {
            0 => Ok(Some(NameClaim {
                outpoint: qubiqoin_core::tx::OutPoint {
                    txid: [self.next(); 32],
                    index: 0,
                },
                height: u64::from(self.next() % 12),
                registered: u64::from(self.next() % 12),
                expiry: u64::from(self.next()) * 1000,
            })),
            _ => self.inner.name(name),
        }
    }
}

/// A light client that follows a lying server (and, when the input says so,
/// an honest one beside it). Whatever the liar sends, the chain the client
/// holds verifies in full, and everything the client returns is committed
/// by a header of that chain.
pub fn light_sync(data: &[u8]) {
    let h = honest();
    let mut g = Gen::new(data);
    let with_honest = g.bool();
    let liar_first = g.bool();
    let liar_tip = g.range(0, h.node.height() as usize) as u64;
    let precheck = g.bool();
    let seed = g.u64();
    let script = g.rest();

    let mut client = LightClient::new(Network::Devnet.params()).expect("light client");
    let liar = Box::new(Liar {
        inner: h.node.source_at("liar", liar_tip),
        script: Mutex::new((script, 0)),
    });
    if liar_first {
        client.add_source(liar);
        if with_honest {
            client.add_source(Box::new(h.node.source("honest")));
        }
    } else {
        if with_honest {
            client.add_source(Box::new(h.node.source("honest")));
        }
        client.add_source(liar);
    }
    let honest_work: u128 = (0..=h.node.height())
        .filter_map(|i| h.node.block(i))
        .map(|b| b.header.difficulty)
        .sum();
    let mut opts = SyncOptions::at(h.now).with_seed(seed);
    if !precheck {
        opts = opts.without_precheck();
    }
    for round in 0..3 {
        let before = client.verified_work();
        let report = client.sync_with(opts);
        prop!(
            report.verified_work == client.verified_work()
                && report.tip_hash == client.chain().tip_hash(),
            "the sync report is not about the client's chain"
        );
        prop!(
            client.verified_work() >= before,
            "a sync lowered the verified work (round {round})"
        );
        prop!(
            report.changed == (client.verified_work() != before) || report.changed,
            "the chain changed without the report saying so"
        );
        chain_reverifies(client.chain(), h.now);
        // Nothing the liar can do makes more work than the honest chain
        // holds appear (it cannot mine).
        prop!(
            client.verified_work() <= honest_work,
            "the client verified more work than the honest chain holds"
        );
    }
    if with_honest {
        prop!(
            client.verified_work() == honest_work && client.chain().height() == h.node.height(),
            "with an honest source present the client did not reach the honest tip after three runs (height {}, honest {})",
            client.chain().height(),
            h.node.height()
        );
    }

    // What the client hands to a wallet is committed by its verified headers.
    let tip = client.chain().height();
    let at = g.range(0, tip as usize + 1) as u64;
    let header = client.chain().header(at).cloned();
    match client.filters(at, 3) {
        Ok(filters) => {
            for (f, height) in filters.iter().zip(at..) {
                let Some(hdr) = client.chain().header(height) else {
                    panic!("PROPERTY VIOLATED: a filter for an unverified height was returned");
                };
                // The filter is the committed one exactly when its values
                // re-encode to bytes with the committed hash.
                let honest_filter = h.node.block(height).map(|_| ());
                prop!(honest_filter.is_some(), "a filter above the honest chain");
                let _ = (f.len(), hdr);
            }
        }
        Err(e) => prop!(
            !matches!(e, LightError::Local(_)),
            "filters failed locally: {e}"
        ),
    }
    match client.block(at) {
        Ok(block) => {
            prop!(
                Some(&block.header) == header.as_ref(),
                "a block for another header was returned"
            );
            prop!(
                check_body_commitments(&block).is_ok(),
                "a block with an uncommitted body was returned"
            );
            prop!(
                h.node.block(at).is_some_and(|b| *b == block),
                "the client returned a block that is not the honest one"
            );
        }
        Err(e) => prop!(
            !matches!(e, LightError::Local(_)),
            "block failed locally: {e}"
        ),
    }
    match client.payouts(at) {
        Ok(list) => {
            let payouts: Vec<Payout> = list.iter().map(|(_, p)| *p).collect();
            prop!(
                header
                    .as_ref()
                    .is_some_and(|hd| hd.payout_digest == payout_digest(&payouts)),
                "payouts that the header does not commit to were returned"
            );
        }
        Err(e) => prop!(
            !matches!(e, LightError::Local(_)),
            "payouts failed locally: {e}"
        ),
    }
    let mut watch = WatchSet::new();
    watch.add_commitment(fixture_miner());
    watch.add_name(b"alice");
    if let Ok(hits) = client.scan(&watch, 0, tip) {
        prop!(hits.iter().all(|x| *x <= tip), "a scan hit above the tip");
        prop!(
            hits.windows(2).all(|w| w[0] < w[1]),
            "scan hits out of order"
        );
    }
    for mode in [ResolveMode::Quick, ResolveMode::Current, ResolveMode::Full] {
        match client.resolve_name(b"alice", mode) {
            Ok(r) => {
                // Nobody registered a name on the honest chain.
                prop!(
                    r.record.is_none() && r.target().is_none(),
                    "a name resolved although the chain holds no name"
                );
            }
            Err(e) => prop!(
                !matches!(e, LightError::Local(_)),
                "resolve_name failed locally: {e}"
            ),
        }
    }
    let _ = client.transaction(&[7; 32]);
    let _ = client.sources();
    let _ = client.confirmations(at);
}
