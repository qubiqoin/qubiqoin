//! Verification of block data against a **verified** header.
//!
//! Every function here takes a header and says what a piece of served data
//! is worth relative to it. The header must come from the verified chain
//! ([`crate::headers::HeaderChain`]); with a header a server merely showed,
//! these checks prove nothing.
//!
//! What each check proves, and what it does not:
//!
//! * [`verify_filter`]: the served bytes are the filter the block's header
//!   commits to (`filter_hash`, specification section 11). It does **not**
//!   prove the filter lists the right elements: that is a consensus rule
//!   (`filter_hash` must be the hash of the filter built from the block),
//!   checked by every full node when it validates the block, and vouched for
//!   by the proof of work on and after that header.
//! * [`verify_tx_inclusion`]: the transaction's inputs and outputs (its
//!   `txid`) are in the block. It does **not** check signatures, does not
//!   authenticate the witness bytes served with it (the `txid` does not
//!   cover them; see [`TxProof::witness`]), and says nothing about whether
//!   its outputs are still unspent.
//! * [`verify_block`]: the served block is exactly the body the header
//!   commits to (`tx_root`, `witness_root`, `share_root`), witnesses
//!   included. It does **not** validate the block: no signature, no input,
//!   no reward is checked.
//! * [`verify_payouts`]: the served list is the reward payouts of the block
//!   (`payout_digest`), with the outpoints consensus gives them.
//! * [`verify_signatures`]: the PQ-DUAL-v1 authorizations of a transaction
//!   are valid for the spent outputs given, checked on this device with the
//!   consensus code. It does **not** prove the spent outputs exist or are
//!   unspent beyond what the caller proved about them.
//!
//! No upstream counterpart: upstream's light client verified shielded
//! compact blocks against note-tree roots.

use crate::error::{LightError, Result};
use crate::merkle::{self, InclusionProof, Tree};
use qubiqoin_core::consensus::{self, StateView, TxContext, TxEffects, TxOverlay, Utxo};
use qubiqoin_core::filter::{self, Filter};
use qubiqoin_core::names::NameRecord;
use qubiqoin_core::params::MAX_PAYOUTS_PER_BLOCK;
use qubiqoin_core::reward::{self, Account, Payout, RewardView};
use qubiqoin_core::tx::{OutPoint, Transaction, TxOut};
use qubiqoin_core::types::{Block, BlockHeader};
use qubiqoin_core::{ChainParams, CoreError, Hash32};
use std::collections::BTreeMap;

/// The largest filter a block can have. A filter codes each element in
/// about 21 bits plus a share of at most `F / 2^19` unary bits in total; a
/// 4 MiB block holds fewer than 200,000 elements. Larger input is refused
/// before it is hashed.
pub const MAX_FILTER_BYTES: usize = 1 << 20;

/// Checks that `bytes` is the compact filter committed by the verified
/// `header` and decodes it strictly.
pub fn verify_filter(header: &BlockHeader, bytes: &[u8]) -> Result<Filter> {
    if bytes.len() > MAX_FILTER_BYTES {
        return Err(LightError::Invalid(format!(
            "filter of block {} is larger than any block's filter",
            header.height
        )));
    }
    if filter::filter_hash(bytes) != header.filter_hash {
        return Err(LightError::Invalid(format!(
            "filter of block {} does not match the header's filter_hash",
            header.height
        )));
    }
    // The bytes are the committed ones. A committed filter that does not
    // decode would mean an invalid block was mined on; it is still refused.
    Filter::decode(bytes).map_err(|e| {
        LightError::Invalid(format!(
            "filter of block {} is malformed: {e}",
            header.height
        ))
    })
}

/// The 32-byte elements a wallet looks for in filters: policy commitments
/// (its addresses, the owners and targets of names) and name hashes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WatchSet {
    elements: Vec<Hash32>,
}

impl WatchSet {
    pub fn new() -> Self {
        Self::default()
    }
    /// Watches a policy commitment: matches blocks that pay to it, spend
    /// from it, pay it a reward, or name it as the target of a name.
    pub fn add_commitment(&mut self, commitment: Hash32) -> &mut Self {
        if !self.elements.contains(&commitment) {
            self.elements.push(commitment);
        }
        self
    }
    /// Watches a Q-ID name: matches blocks that create a NAME output for it
    /// (registration, update, transfer, renewal).
    pub fn add_name(&mut self, name: &[u8]) -> &mut Self {
        self.add_commitment(filter::name_element(name))
    }
    pub fn elements(&self) -> &[Hash32] {
        &self.elements
    }
    pub fn is_empty(&self) -> bool {
        self.elements.is_empty()
    }
    /// Whether the block of `header` may contain a watched element. `false`
    /// is certain (given a correctly built filter); `true` may be a false
    /// positive, about one in 784,931 per watched element.
    pub fn matches(&self, header: &BlockHeader, filter: &Filter) -> bool {
        filter.matches_any(&header.prev, header.height, &self.elements)
    }
}

/// Checks that `raw` is the block the verified `header` commits to: the same
/// header, and a body whose transactions, witnesses and shares hash to the
/// header's roots.
pub fn verify_block(header: &BlockHeader, raw: &[u8]) -> Result<Block> {
    let bad = |m: String| LightError::Invalid(format!("block {}: {m}", header.height));
    let block = Block::from_bytes(raw).map_err(|e| bad(e.to_string()))?;
    if block.header != *header {
        return Err(bad("another block was served".into()));
    }
    consensus::check_body_commitments(&block).map_err(|e| bad(e.to_string()))?;
    Ok(block)
}

/// A transaction with the proof that it is in a block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TxProof {
    /// Height of the block that contains the transaction.
    pub height: u64,
    /// The serialized transaction.
    pub tx: Vec<u8>,
    /// Proof of the `txid` against the header's `tx_root`.
    pub proof: InclusionProof,
    /// Proof of the `wtxid` against the header's `witness_root`, at the same
    /// index. Without it the witnesses served with the transaction are
    /// unauthenticated bytes: the `txid` covers inputs and outputs only.
    pub witness: Option<InclusionProof>,
}

/// A transaction proven to be in a verified block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncludedTx {
    pub height: u64,
    /// Position of the transaction in its block.
    pub index: u64,
    pub txid: Hash32,
    pub tx: Transaction,
    /// Whether the witnesses are proven to be the ones in the block.
    pub witness_proven: bool,
}

/// Builds the proof for the transaction at `index` of `block` (what a node
/// serves; also used by the tests).
pub fn prove_tx(block: &Block, index: usize) -> Option<TxProof> {
    let tx = block.txs.get(index)?;
    let txids: Vec<Hash32> = block.txs.iter().map(Transaction::txid).collect();
    let wtxids: Vec<Hash32> = block.txs.iter().map(Transaction::wtxid).collect();
    Some(TxProof {
        height: block.header.height,
        tx: tx.to_bytes(),
        proof: merkle::prove(Tree::Transactions, &txids, index)?,
        witness: merkle::prove(Tree::Witnesses, &wtxids, index),
    })
}

/// Checks that the transaction of `p` is in the block of the verified
/// `header`. If `expected_txid` is given, it must be that transaction.
pub fn verify_tx_inclusion(
    header: &BlockHeader,
    p: &TxProof,
    expected_txid: Option<&Hash32>,
) -> Result<IncludedTx> {
    let bad = |m: &str| LightError::Invalid(format!("transaction proof: {m}"));
    if p.height != header.height {
        return Err(bad("the proof is for another height"));
    }
    let tx = Transaction::from_bytes(&p.tx).map_err(|e| bad(&e.to_string()))?;
    let ids = tx.ids();
    if expected_txid.is_some_and(|want| *want != ids.txid) {
        return Err(bad("another transaction was served"));
    }
    if !p
        .proof
        .verify(Tree::Transactions, &header.tx_root, &ids.txid)
    {
        return Err(bad("the transaction is not under the header's tx_root"));
    }
    let witness_proven = match &p.witness {
        None => false,
        Some(w) => {
            if w.index != p.proof.index
                || w.leaf_count != p.proof.leaf_count
                || !w.verify(Tree::Witnesses, &header.witness_root, &ids.wtxid)
            {
                return Err(bad("the witnesses are not under the header's witness_root"));
            }
            true
        }
    };
    Ok(IncludedTx {
        height: header.height,
        index: p.proof.index,
        txid: ids.txid,
        tx,
        witness_proven,
    })
}

/// Checks that `payouts` are the reward payouts of the block of the verified
/// `header`, and returns them with the outpoints consensus gives them
/// (specification section 10.1).
pub fn verify_payouts(header: &BlockHeader, payouts: &[Payout]) -> Result<Vec<(OutPoint, Payout)>> {
    if payouts.len() > MAX_PAYOUTS_PER_BLOCK
        || reward::payout_digest(payouts) != header.payout_digest
    {
        return Err(LightError::Invalid(format!(
            "payouts of block {} do not match the header's payout_digest",
            header.height
        )));
    }
    Ok(payouts
        .iter()
        .enumerate()
        .map(|(j, p)| {
            (
                reward::payout_outpoint(&header.prev, header.height, j as u32),
                *p,
            )
        })
        .collect())
}

/// An output the caller has proven to exist on the verified chain: by
/// [`verify_tx_inclusion`] or [`verify_block`] for a transaction output, by
/// [`verify_payouts`] for a reward output.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProvenOutput {
    pub outpoint: OutPoint,
    pub output: TxOut,
    /// Height of the block that created it.
    pub height: u64,
    /// Whether it is a reward output (spendable only once mature).
    pub reward: bool,
}

impl ProvenOutput {
    /// Output `index` of a transaction proven to be in a block.
    pub fn from_tx(tx: &IncludedTx, index: u32) -> Option<Self> {
        let output = tx.tx.outputs.get(index as usize)?.clone();
        if !output.is_spendable() {
            return None;
        }
        Some(Self {
            outpoint: OutPoint {
                txid: tx.txid,
                index,
            },
            output,
            height: tx.height,
            reward: false,
        })
    }
    /// One of the payouts returned by [`verify_payouts`] for the block at
    /// `height`.
    pub fn from_payout(height: u64, outpoint: OutPoint, payout: &Payout) -> Self {
        Self {
            outpoint,
            output: TxOut::Pay {
                value: payout.value,
                commitment: payout.owner,
            },
            height,
            reward: true,
        }
    }
}

/// The state a transaction is checked against when the only outputs known
/// are the ones the caller proved.
struct ProvenView {
    outputs: BTreeMap<OutPoint, Utxo>,
    names: BTreeMap<Vec<u8>, NameRecord>,
}

impl RewardView for ProvenView {
    fn pool(&self) -> u64 {
        0
    }
    fn account(&self, _owner: &Hash32) -> Option<Account> {
        None
    }
    fn due_accounts(&self, _max_since: u64, _limit: usize) -> Vec<(Hash32, Account)> {
        Vec::new()
    }
}

impl StateView for ProvenView {
    fn utxo(&self, outpoint: &OutPoint) -> qubiqoin_core::Result<Option<Utxo>> {
        Ok(self.outputs.get(outpoint).cloned())
    }
    fn name(&self, name: &[u8]) -> qubiqoin_core::Result<Option<NameRecord>> {
        Ok(self.names.get(name).copied())
    }
    fn main_hash(&self, _height: u64) -> qubiqoin_core::Result<Option<Hash32>> {
        Ok(None)
    }
    fn share_seen(&self, _hash: &Hash32) -> qubiqoin_core::Result<bool> {
        Ok(false)
    }
}

/// Verifies a transaction on this device with the consensus code
/// (`check_tx` and then every PQ-DUAL-v1 signature pair), as the
/// transaction of a block at `height` whose parent has median-time-past
/// `mtp`, spending exactly the outputs in `spent`.
///
/// On success it proves: the transaction is well formed; every input spends
/// one of the given outputs under that output's policy, with the branch
/// conditions met at `height` and both signatures of every required
/// participant valid; inputs cover outputs and the name fee.
///
/// It does **not** prove that the given outputs are unspent (a light client
/// has no set of unspent outputs), so by itself it does not prove the
/// transaction can be, or was validly, included.
///
/// `name_records` are the records of names the transaction updates or
/// renews, if the caller has verified them; without the record such a
/// transaction is refused (a name operation needs the record it spends).
pub fn verify_signatures(
    params: &ChainParams,
    height: u64,
    mtp: u64,
    tx: &Transaction,
    spent: &[ProvenOutput],
    name_records: &[(Vec<u8>, NameRecord)],
) -> Result<TxEffects> {
    let view = ProvenView {
        outputs: spent
            .iter()
            .map(|p| {
                (
                    p.outpoint,
                    Utxo {
                        output: p.output.clone(),
                        height: p.height,
                        reward: p.reward,
                    },
                )
            })
            .collect(),
        names: name_records.iter().cloned().collect(),
    };
    let ctx = TxContext::new(params, height, mtp);
    consensus::check_tx_full(&ctx, &view, &TxOverlay::new(), tx).map_err(|e| match e {
        CoreError::MissingInput => {
            LightError::Invalid("transaction spends an output that was not proven".into())
        }
        e => LightError::Invalid(format!("transaction: {e}")),
    })
}

/// Checks a transaction a server says is waiting in its mempool, before a
/// wallet shows it (upstream audit finding L-5: pending payments were shown
/// without any check).
///
/// The bytes must decode strictly, be the transaction with id
/// `expected_txid`, and pass [`verify_signatures`] as a transaction of the
/// next block after `tip_height` (whose median-time-past is `tip_mtp`),
/// spending outputs the caller has proven.
///
/// A pending transaction that passes is well formed and authorized by the
/// owners of the outputs it spends. Nothing proves it will ever be in a
/// block: its inputs may be spent already, or be spent by another
/// transaction first.
pub fn check_pending_tx(
    params: &ChainParams,
    tip_height: u64,
    tip_mtp: u64,
    raw: &[u8],
    expected_txid: &Hash32,
    spent: &[ProvenOutput],
) -> Result<(Transaction, TxEffects)> {
    let tx = Transaction::from_bytes(raw)
        .map_err(|e| LightError::Invalid(format!("pending transaction: {e}")))?;
    if tx.txid() != *expected_txid {
        return Err(LightError::invalid(
            "pending transaction: another transaction was served",
        ));
    }
    let next = tip_height
        .checked_add(1)
        .ok_or_else(|| LightError::Request("height overflow".into()))?;
    let fx = verify_signatures(params, next, tip_mtp, &tx, spent, &[])?;
    Ok((tx, fx))
}

#[cfg(test)]
mod tests {
    use super::*;
    use qubiqoin_core::Network;
    use qubiqoin_core::types::genesis_block;

    #[test]
    fn the_genesis_filter_verifies_and_matches_nothing() {
        let g = genesis_block(&Network::Devnet.params()).header;
        let empty = filter::build_filter(&[0; 32], 0, &[]);
        let f = verify_filter(&g, &empty).unwrap();
        assert!(f.is_empty());
        let mut watch = WatchSet::new();
        watch.add_commitment([7; 32]).add_name(b"alice");
        assert_eq!(watch.elements().len(), 2);
        watch.add_commitment([7; 32]);
        assert_eq!(watch.elements().len(), 2, "no duplicates");
        assert_eq!(watch.elements()[1], filter::name_element(b"alice"));
        assert!(!watch.matches(&g, &f));
        // Any other bytes are not the committed filter.
        assert!(verify_filter(&g, &[]).is_err());
        assert!(verify_filter(&g, &[1, 0, 0, 0]).is_err());
        let other = filter::build_filter(&[0; 32], 0, &[[7; 32]]);
        let e = verify_filter(&g, &other).unwrap_err();
        assert!(e.is_fault() && e.to_string().contains("filter_hash"), "{e}");
        // Oversized input is refused before hashing.
        let e = verify_filter(&g, &vec![0u8; MAX_FILTER_BYTES + 1]).unwrap_err();
        assert!(e.to_string().contains("larger"), "{e}");
    }

    #[test]
    fn the_genesis_block_and_its_payouts_verify() {
        let b = genesis_block(&Network::Devnet.params());
        assert_eq!(verify_block(&b.header, &b.to_bytes()).unwrap(), b);
        assert_eq!(verify_payouts(&b.header, &[]).unwrap(), vec![]);
        let fake = Payout {
            owner: [1; 32],
            value: 5,
        };
        assert!(verify_payouts(&b.header, &[fake]).is_err());
        assert!(verify_payouts(&b.header, &[fake; 65]).is_err());
        // A block of another network is not the committed block.
        let t = genesis_block(&Network::Testnet.params());
        assert!(verify_block(&b.header, &t.to_bytes()).is_err());
        assert!(verify_block(&b.header, &[]).is_err());
        assert!(prove_tx(&b, 0).is_none());
    }
}
