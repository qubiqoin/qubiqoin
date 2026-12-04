//! Where chain data comes from.
//!
//! This crate does no network I/O. The node client, the light client and
//! the tests implement [`ChainSource`]; the wallet asks it for headers,
//! filters, blocks and a few lookups, and checks what can be checked:
//!
//! | Data | Checked by the wallet against |
//! |---|---|
//! | header at a height | the hash of the block before it (linkage); the genesis hash |
//! | compact filter | `header.filter_hash` |
//! | block | the header itself, `header.tx_root`, `header.witness_root` |
//! | payouts of a block | `header.payout_digest` |
//!
//! What the wallet cannot check is that the headers are the chain with the
//! most work. **An implementation must hand out only headers it has
//! verified** (a full node its own chain; a light client headers whose
//! proof of work, difficulty and linkage it checked). Answers of
//! [`ChainSource::utxo`], [`ChainSource::name_record`] and
//! [`ChainSource::name_history`] cannot be proven to the wallet either:
//! headers commit to no state. The wallet uses them for outputs it does not
//! own (a name bought from someone, a counterparty's input) and, before a
//! transaction leaves the wallet, the final check is still the consensus
//! code of `qubiqoin-core` over these answers.

use qubiqoin_core::Hash32;
use qubiqoin_core::consensus::Utxo;
use qubiqoin_core::names::NameRecord;
use qubiqoin_core::reward::Payout;
use qubiqoin_core::tx::{OutPoint, Transaction, TxOut};
use qubiqoin_core::types::{Block, BlockHeader};

/// A failure of the chain source.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SourceError {
    /// The source could not be reached or could not answer.
    #[error("unavailable: {0}")]
    Unavailable(String),
    /// The source refused a transaction; the text is the rule it named.
    #[error("rejected: {0}")]
    Rejected(String),
}

pub type SourceResult<T> = core::result::Result<T, SourceError>;

/// The best block of the source's chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChainTip {
    pub height: u64,
    pub hash: Hash32,
}

/// Fee rates in qubit per 1000 bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FeeEstimate {
    /// The lowest rate nodes relay.
    pub min_relay: u64,
    /// Expected to confirm in the next block.
    pub next: u64,
    /// Within about six blocks.
    pub six: u64,
    /// Within about a day.
    pub day: u64,
}

/// The chain state of a name and the output that holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameInfo {
    pub record: NameRecord,
    /// The NAME output at `record.outpoint` (owner commitment and target).
    pub output: TxOut,
    /// Height of the block that created that output.
    pub height: u64,
}

/// One operation in the history of a name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameEvent {
    pub height: u64,
    /// `0` REGISTER, `1` UPDATE, `2` RENEW.
    pub op: u8,
    pub owner: Hash32,
    pub target: Hash32,
}

/// Proof that the caller read the warning: a query by address tells the
/// server which addresses belong to one wallet.
#[derive(Clone, Copy, Debug)]
pub struct PrivacyReducing;

pub trait ChainSource {
    /// Height and hash of the best block.
    fn tip(&self) -> SourceResult<ChainTip>;
    /// The main-chain header at `height`, or `None` above the tip.
    fn header(&self, height: u64) -> SourceResult<Option<BlockHeader>>;
    /// Up to `count` consecutive headers starting at `from`.
    fn headers(&self, from: u64, count: u32) -> SourceResult<Vec<BlockHeader>> {
        let mut out = Vec::new();
        for h in from..from.saturating_add(u64::from(count)) {
            match self.header(h)? {
                Some(header) => out.push(header),
                None => break,
            }
        }
        Ok(out)
    }
    /// The compact filter of the block at `height` (consensus section 11).
    fn filter(&self, height: u64) -> SourceResult<Option<Vec<u8>>>;
    /// The block at `height`.
    fn block(&self, height: u64) -> SourceResult<Option<Block>>;
    /// The reward payouts of the block at `height`, in the order of its
    /// `payout_digest`. A block carries no payout list in its body, so a
    /// wallet needs this to learn the value and index of a reward output.
    fn payouts(&self, height: u64) -> SourceResult<Option<Vec<Payout>>>;
    /// The unspent output at `outpoint`, if it exists and is unspent.
    fn utxo(&self, outpoint: &OutPoint) -> SourceResult<Option<Utxo>>;
    /// Hands a fully signed transaction to the network; returns its txid.
    fn submit_tx(&self, tx: &Transaction) -> SourceResult<Hash32>;
    fn fee_estimate(&self) -> SourceResult<FeeEstimate>;
    /// The record of `name`, if one was ever made (it may have expired).
    fn name_record(&self, name: &[u8]) -> SourceResult<Option<NameInfo>>;
    /// The operations on `name`, newest first, at most `limit`. `None` when
    /// the source keeps no name history (it is an archive-node index).
    fn name_history(&self, _name: &[u8], _limit: usize) -> SourceResult<Option<Vec<NameEvent>>> {
        Ok(None)
    }

    /// **Privacy-reducing.** Unspent outputs of one commitment, from an
    /// address index. `None` when the source has no such index. The wallet
    /// never calls this by itself: scanning uses compact filters.
    fn address_utxos(
        &self,
        _ack: PrivacyReducing,
        _commitment: &Hash32,
    ) -> SourceResult<Option<Vec<(OutPoint, Utxo)>>> {
        Ok(None)
    }
    /// **Privacy-reducing.** Ids and heights of the transactions that
    /// touch one commitment, from an address index.
    fn address_history(
        &self,
        _ack: PrivacyReducing,
        _commitment: &Hash32,
    ) -> SourceResult<Option<Vec<(Hash32, u64)>>> {
        Ok(None)
    }
}

impl From<SourceError> for crate::error::WalletError {
    fn from(e: SourceError) -> Self {
        Self::Source(e.to_string())
    }
}
