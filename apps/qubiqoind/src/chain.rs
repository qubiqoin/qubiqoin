// Derived from Genoryn Krypton (the public interface of krypton-store/src/lib.rs
// as kryptond used it); see NOTICE.

//! The chain state as the node sees it.
//!
//! The node is written against the [`ChainStore`] trait. Its method names are
//! upstream `krypton-store`'s where the meaning is unchanged (`tip`,
//! `header_record`, `block`, `has_block`, `main_hash`, `is_main`, `locator`,
//! `hashes_after`, `process_block`, `take_disconnected_txs`, `template`,
//! `share_includable`, `share_height`, `account`, `pool`, `payouts_at`,
//! `mmr_proof`) and it adds the queries of the transparent system: unspent
//! outputs, names, filters, supply, the storage mode and the archive indexes.
//!
//! Two things implement it: [`crate::memstore::MemStore`], and an adapter
//! over `qubiqoin-store` once that crate is available.

use qubiqoin_core::consensus::{PendingTx, TxOverlay, Utxo};
use qubiqoin_core::mmr::MmrProof;
use qubiqoin_core::names::NameRecord;
use qubiqoin_core::reward::{Account, Payout};
use qubiqoin_core::{Block, BlockHeader, ChainParams, CoreError, Hash32, OutPoint, Transaction};
use qubiqoin_pow::Verifier;
use std::sync::Arc;

/// What a store keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreMode {
    /// Validates everything, keeps every block, no address indexes.
    Full,
    /// Full, plus the address, name-history and rich-list indexes.
    Archive,
    /// Validates everything, keeps only the last `keep` block bodies.
    Pruned { keep: u64 },
}

impl StoreMode {
    pub fn as_str(self) -> &'static str {
        match self {
            StoreMode::Full => "full",
            StoreMode::Archive => "archive",
            StoreMode::Pruned { .. } => "pruned",
        }
    }
    pub fn is_archive(self) -> bool {
        matches!(self, StoreMode::Archive)
    }
}

/// The main-chain tip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TipInfo {
    pub header: BlockHeader,
    pub hash: Hash32,
    /// Sum of the difficulties from genesis to this block.
    pub work: u128,
}

impl TipInfo {
    pub fn height(&self) -> u64 {
        self.header.height
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockStatus {
    /// Fully validated on the main chain at some time.
    Valid,
    /// Can never be valid.
    Invalid,
    /// Header and proof of work checked; body not yet validated (side branch).
    Unverified,
}

#[derive(Clone, Debug)]
pub struct HeaderRecord {
    pub header: BlockHeader,
    pub work: u128,
    pub status: BlockStatus,
}

/// What became of a processed block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The block is the new tip. `reorg_depth` blocks of the old main chain
    /// were disconnected to get there (0 for a plain extension).
    Connected {
        reorg_depth: u64,
    },
    /// Stored on a side branch, or not stored at all (a cheap branch).
    SideChain,
    AlreadyKnown,
    Orphan {
        missing: Hash32,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum ChainError {
    #[error("invalid block: {0}")]
    Invalid(#[from] CoreError),
    #[error("storage: {0}")]
    Storage(#[from] anyhow::Error),
}

impl ChainError {
    /// Whether the block can never become valid. A timestamp "in the future"
    /// can (clocks differ), and a state that could not be read says nothing
    /// about the block, so neither is remembered as invalid.
    pub fn is_permanent(&self) -> bool {
        matches!(self, ChainError::Invalid(e) if !e.is_retry_later())
    }
    /// Whether the error is this node's own problem.
    pub fn is_local(&self) -> bool {
        matches!(
            self,
            ChainError::Storage(_) | ChainError::Invalid(CoreError::Storage(_))
        )
    }
}

/// The totals of `GET /v1/supply`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Supply {
    pub height: u64,
    pub issued: u64,
    pub pool: u64,
    pub unpaid_credits: u64,
    pub utxo_total: u64,
    /// Part of `utxo_total`: reward outputs that are not spendable yet.
    pub immature_rewards: u64,
}

/// Where a confirmed transaction is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TxLocation {
    pub height: u64,
    pub block: Hash32,
    pub index: u32,
}

/// What the store remembers about a connected block besides its bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockInfo {
    /// Encoded size in bytes.
    pub size: usize,
    pub n_txs: u32,
    pub n_shares: u32,
    pub fees: u64,
    pub pool_after: u64,
    /// Outputs of earlier blocks this block spent, with what they were.
    pub spent: Vec<(OutPoint, Utxo)>,
}

/// One unspent output with its outpoint, for listings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UtxoEntry {
    pub outpoint: OutPoint,
    pub utxo: Utxo,
}

/// Archive view of one address (a policy commitment).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AddressSummary {
    pub confirmed: u64,
    pub immature: u64,
    pub utxo_count: u64,
    pub tx_count: u64,
    pub first_seen_height: Option<u64>,
    /// Names whose record is owned by this address.
    pub names: u64,
}

/// One entry of an address history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddressTx {
    pub height: u64,
    /// The transaction, or the payout pseudo-id for a reward output.
    pub txid: Hash32,
    pub received: u64,
    pub sent: u64,
    /// The entry is a consensus-created reward output, not a transaction.
    pub reward: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RichEntry {
    pub commitment: Hash32,
    pub balance: u64,
}

/// One operation in the history of a name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameEvent {
    pub height: u64,
    pub txid: Hash32,
    /// 0 register, 1 update, 2 renew.
    pub op: u8,
    pub owner: Hash32,
    pub target: Hash32,
}

/// A live name with its current owner and target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameEntry {
    pub name: Vec<u8>,
    pub record: NameRecord,
    pub owner: Hash32,
    pub target: Hash32,
}

/// A confirmed transfer that paid the previous owner in the same transaction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameSale {
    pub name: Vec<u8>,
    pub height: u64,
    pub txid: Hash32,
    pub price: u64,
}

/// A page of a listing: the items and where the next page starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page<T> {
    pub items: Vec<T>,
    /// Offset of the next page, or `None` at the end.
    pub next: Option<u64>,
}

/// The answer of an archive query on a store that has no archive indexes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("this query needs the archive indexes")]
pub struct NotArchive;

pub type ArchiveResult<T> = anyhow::Result<Result<T, NotArchive>>;

/// The chain state. Every method may be called from any thread. Reads that
/// fail return an error; they never answer "not found" for "could not read".
pub trait ChainStore: Send + Sync + 'static {
    fn params(&self) -> &ChainParams;
    fn pow(&self) -> Arc<Verifier>;
    fn genesis_hash(&self) -> Hash32;
    fn mode(&self) -> StoreMode;

    fn tip(&self) -> TipInfo;
    fn header_record(&self, hash: &Hash32) -> anyhow::Result<Option<HeaderRecord>>;
    fn block(&self, hash: &Hash32) -> anyhow::Result<Option<Block>>;
    fn has_block(&self, hash: &Hash32) -> anyhow::Result<bool>;
    fn main_hash(&self, height: u64) -> anyhow::Result<Option<Hash32>>;
    fn is_main(&self, hash: &Hash32) -> anyhow::Result<bool>;
    /// Block locator for sync: recent hashes, then exponentially sparser.
    fn locator(&self) -> anyhow::Result<Vec<Hash32>>;
    /// Main-chain hashes after the first locator entry on the main chain.
    fn hashes_after(&self, locator: &[Hash32], max: usize) -> anyhow::Result<Vec<Hash32>>;

    /// Validates and stores a block, performing fork choice by cumulative
    /// work.
    fn process_block(&self, block: &Block, now: u64) -> Result<Outcome, ChainError>;
    /// Transactions of blocks dropped by reorganizations since the last call,
    /// oldest first.
    fn take_disconnected_txs(&self) -> Vec<Transaction>;

    /// (timestamp, difficulty) of up to 91 blocks ending with the block
    /// `hash`, oldest first, along that block's own branch: what verifying
    /// a header on top of it needs. `None` when the header is not known.
    fn branch_history(&self, hash: &Hash32) -> anyhow::Result<Option<Vec<(u64, u128)>>>;
    /// Admits blocks of a side branch for storage whatever their own
    /// difficulty. The caller has verified from the headers alone that the
    /// branch carries strictly more cumulative work than the tip (see
    /// `crate::headersync`). Admitted blocks are still checked and fully
    /// validated like any other.
    fn admit_side_blocks(&self, hashes: &[Hash32]);

    /// An unmined block on the tip paying `miner` (see
    /// `qubiqoin_core::consensus::build_template`).
    fn template(
        &self,
        miner: Hash32,
        shares: Vec<BlockHeader>,
        txs: Vec<Transaction>,
        timestamp: u64,
    ) -> Result<Block, ChainError>;
    /// Whether a share can be credited by the next block (no proof of work).
    fn share_includable(&self, share: &BlockHeader) -> anyhow::Result<bool>;
    /// Height of the main-chain block that credited a share.
    fn share_height(&self, hash: &Hash32) -> anyhow::Result<Option<u64>>;

    /// Every check of a transaction for the next block except its signatures,
    /// against the chain state plus `overlay`. Also returns the hash of the
    /// tip the check was made on.
    fn check_tx(
        &self,
        overlay: &TxOverlay,
        tx: &Transaction,
    ) -> Result<(PendingTx, Hash32), CoreError>;

    fn utxo(&self, outpoint: &OutPoint) -> anyhow::Result<Option<Utxo>>;
    fn name(&self, name: &[u8]) -> anyhow::Result<Option<NameRecord>>;
    fn account(&self, owner: &Hash32) -> anyhow::Result<Option<Account>>;
    fn pool(&self) -> anyhow::Result<u64>;
    fn supply(&self) -> anyhow::Result<Supply>;
    /// Payouts made by the main-chain block at `height`.
    fn payouts_at(&self, height: u64) -> anyhow::Result<Vec<Payout>>;
    /// Size, fees, pool and spent outputs of a block that is or was on the
    /// main chain.
    fn block_info(&self, hash: &Hash32) -> anyhow::Result<Option<BlockInfo>>;
    /// The compact filter of a main-chain block.
    fn filter(&self, hash: &Hash32) -> anyhow::Result<Option<Vec<u8>>>;
    fn tx_location(&self, txid: &Hash32) -> anyhow::Result<Option<TxLocation>>;
    /// Inclusion proof of block `leaf` in the MMR committed by the block at
    /// `at_height + 1` (the MMR over blocks `0..=at_height`).
    fn mmr_proof(&self, leaf: u64, at_height: u64) -> anyhow::Result<Option<MmrProof>>;
    /// A hash over the complete chain state, equal on two stores exactly when
    /// their main chains and states are equal.
    fn state_digest(&self) -> anyhow::Result<Hash32>;

    // ---- Archive indexes ---------------------------------------------------

    /// The transaction that spent an output (archive).
    fn spent_by(&self, outpoint: &OutPoint) -> ArchiveResult<Option<Hash32>>;
    fn address_summary(&self, commitment: &Hash32) -> ArchiveResult<AddressSummary>;
    fn address_utxos(
        &self,
        commitment: &Hash32,
        offset: u64,
        limit: usize,
    ) -> ArchiveResult<Page<UtxoEntry>>;
    /// Newest first.
    fn address_txs(
        &self,
        commitment: &Hash32,
        offset: u64,
        limit: usize,
    ) -> ArchiveResult<Page<AddressTx>>;
    /// Largest balance first.
    fn richlist(&self, offset: u64, limit: usize) -> ArchiveResult<Page<RichEntry>>;
    /// Every balance, for the distribution bands.
    fn balances(&self) -> ArchiveResult<Vec<u64>>;
    /// Newest first.
    fn name_history(&self, name: &[u8]) -> ArchiveResult<Vec<NameEvent>>;
    fn names_by_owner(
        &self,
        owner: Option<&Hash32>,
        offset: u64,
        limit: usize,
    ) -> ArchiveResult<Page<NameEntry>>;
    /// Newest first.
    fn name_sales(&self, offset: u64, limit: usize) -> ArchiveResult<Page<NameSale>>;

    // ---- Provided ----------------------------------------------------------

    fn header_at(&self, height: u64) -> anyhow::Result<Option<BlockHeader>> {
        match self.main_hash(height)? {
            Some(h) => Ok(self.header_record(&h)?.map(|r| r.header)),
            None => Ok(None),
        }
    }
    fn block_at(&self, height: u64) -> anyhow::Result<Option<Block>> {
        match self.main_hash(height)? {
            Some(h) => self.block(&h),
            None => Ok(None),
        }
    }
    /// (timestamp, difficulty) of up to `n` main-chain blocks ending at the tip.
    fn recent_history(&self, n: usize) -> anyhow::Result<Vec<(u64, u128)>> {
        let tip = self.tip().height();
        let from = (tip + 1).saturating_sub(n as u64);
        let mut out = Vec::with_capacity(n);
        for h in from..=tip {
            if let Some(hd) = self.header_at(h)? {
                out.push((hd.timestamp, hd.difficulty));
            }
        }
        Ok(out)
    }
}

pub type Chain = Arc<dyn ChainStore>;
