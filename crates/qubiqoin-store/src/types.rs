// Derived from Genoryn Krypton (krypton-store/src/lib.rs: `Tip`, `Outcome`,
// `HeaderRecord` and the status constants); see NOTICE.

//! Public data types of the store: options, node modes and query results.

use qubiqoin_core::consensus::Utxo;
use qubiqoin_core::names::NameRecord;
use qubiqoin_core::reward::Account;
use qubiqoin_core::{BlockHeader, Hash32, OutPoint, Transaction};
use std::fmt;
use std::sync::Arc;

/// The smallest window a pruned node may keep: two days of blocks.
pub const MIN_PRUNE_KEEP: u64 = 2_880;

/// What a store keeps. Chosen when the store is opened and recorded in the
/// database.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeMode {
    /// Validates everything, keeps every block body, undo record and filter.
    /// No address indexes.
    Full,
    /// Full, plus the address, history, name-history, rich-list and spent-by
    /// indexes.
    Archive,
    /// Validates everything; keeps block bodies, undo records and filters
    /// only for the last `keep` blocks (at least [`MIN_PRUNE_KEEP`]).
    Pruned { keep: u64 },
}

/// The name the node uses for [`NodeMode`].
pub type StoreMode = NodeMode;

impl NodeMode {
    pub fn as_str(self) -> &'static str {
        match self {
            NodeMode::Full => "full",
            NodeMode::Archive => "archive",
            NodeMode::Pruned { .. } => "pruned",
        }
    }
    pub fn is_archive(self) -> bool {
        matches!(self, NodeMode::Archive)
    }
    pub fn is_pruned(self) -> bool {
        matches!(self, NodeMode::Pruned { .. })
    }
}

impl fmt::Display for NodeMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NodeMode::Pruned { keep } => write!(f, "pruned, keep {keep}"),
            m => f.write_str(m.as_str()),
        }
    }
}

/// Bounds on stored block bodies that are not on the main chain.
///
/// The side branch with the most work is never evicted, so the bounds apply
/// to everything else (see `docs/spec/store.md`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SideLimits {
    pub max_blocks: u64,
    pub max_bytes: u64,
}

impl Default for SideLimits {
    fn default() -> Self {
        Self {
            max_blocks: 16_384,
            max_bytes: 4 << 30,
        }
    }
}

/// When a commit reaches the disk.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Durability {
    /// Every commit is flushed before it returns (the default).
    #[default]
    Immediate,
    /// Commits are flushed some time later. After a power failure the
    /// database is consistent but may be some blocks behind. For initial
    /// synchronization and tests.
    Eventual,
}

/// Progress of a long operation at open (index build, pruning).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    /// "build-indexes" or "prune".
    pub phase: &'static str,
    pub done: u64,
    pub total: u64,
}

pub type ProgressFn = Arc<dyn Fn(Progress) + Send + Sync>;

/// Options of [`crate::Chain::open_with`].
#[derive(Clone)]
pub struct StoreOptions {
    /// The mode to run in. `None` keeps the mode recorded in the database
    /// ([`NodeMode::Full`] for a new one).
    pub mode: Option<NodeMode>,
    pub side: SideLimits,
    pub durability: Durability,
    /// Page cache of the database engine in bytes (`None`: engine default).
    pub cache_bytes: Option<usize>,
    /// Called during index builds and pruning at open.
    pub progress: Option<ProgressFn>,
    /// Ask the database engine to verify the checksums of all its pages
    /// before the store is used. Slow (reads the whole file); for a start
    /// after a crash of the machine or when the disk is suspected. The
    /// outcome is in [`OpenReport::notes`]; a file the engine cannot repair
    /// is [`crate::StoreError::ResyncRequired`].
    pub verify_engine: bool,
}

impl Default for StoreOptions {
    fn default() -> Self {
        Self {
            mode: None,
            side: SideLimits::default(),
            durability: Durability::Immediate,
            cache_bytes: None,
            progress: None,
            verify_engine: false,
        }
    }
}

impl fmt::Debug for StoreOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StoreOptions")
            .field("mode", &self.mode)
            .field("side", &self.side)
            .field("durability", &self.durability)
            .field("cache_bytes", &self.cache_bytes)
            .field("progress", &self.progress.is_some())
            .field("verify_engine", &self.verify_engine)
            .finish()
    }
}

impl StoreOptions {
    pub fn with_mode(mode: NodeMode) -> Self {
        Self {
            mode: Some(mode),
            ..Self::default()
        }
    }
}

pub const STATUS_VALID: u8 = 1;
pub const STATUS_INVALID: u8 = 2;
pub const STATUS_UNVERIFIED: u8 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockStatus {
    /// Fully validated and on the main chain.
    Valid,
    /// Can never be valid.
    Invalid,
    /// Header and proof of work checked; not (or no longer) on the main chain.
    Unverified,
}

/// A stored header with the cumulative work of its branch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeaderRecord {
    pub header: BlockHeader,
    /// Sum of the difficulties from genesis to this block.
    pub work: u128,
    /// [`STATUS_VALID`], [`STATUS_INVALID`] or [`STATUS_UNVERIFIED`].
    pub status: u8,
}

impl HeaderRecord {
    pub fn block_status(&self) -> BlockStatus {
        match self.status {
            STATUS_VALID => BlockStatus::Valid,
            STATUS_INVALID => BlockStatus::Invalid,
            _ => BlockStatus::Unverified,
        }
    }
}

/// The main-chain tip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tip {
    pub header: BlockHeader,
    pub hash: Hash32,
    /// Sum of the difficulties from genesis to this block.
    pub work: u128,
}

impl Tip {
    pub fn height(&self) -> u64 {
        self.header.height
    }
    /// Blocks in the MMR (genesis included).
    pub fn mmr_leaves(&self) -> u64 {
        self.header.height.saturating_add(1)
    }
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockRef {
    pub height: u64,
    pub hash: Hash32,
}

/// What a reorganization did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReorgEvent {
    /// Height of the last block both chains share.
    pub fork_height: u64,
    /// Blocks removed from the main chain, old tip first.
    pub disconnected: Vec<BlockRef>,
    /// Blocks added to the main chain, lowest first.
    pub connected: Vec<BlockRef>,
    /// Transactions of the disconnected blocks that are not in the connected
    /// ones, oldest block first, for the mempool and wallets. Bounded: when
    /// there were more than the bound, the oldest are left out and
    /// `returned_truncated` is set.
    pub returned_txs: Vec<Transaction>,
    pub returned_truncated: bool,
}

/// The totals of the supply invariant (specification section 10.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Supply {
    pub height: u64,
    /// `sum of subsidy(1..=height)`.
    pub issued: u64,
    pub pool: u64,
    /// Sum of all unpaid account balances.
    pub unpaid_credits: u64,
    /// Sum of the values of all unspent outputs.
    pub utxo_total: u64,
    /// Part of `utxo_total`: reward outputs the next block cannot spend yet.
    pub immature_rewards: u64,
}

impl Supply {
    /// `issued == pool + unpaid_credits + utxo_total`.
    pub fn is_balanced(&self) -> bool {
        self.issued as u128
            == self.pool as u128 + self.unpaid_credits as u128 + self.utxo_total as u128
    }
}

/// Where a confirmed transaction is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TxLocation {
    pub height: u64,
    pub block: Hash32,
    /// Position in the block.
    pub index: u32,
}

/// A confirmed transaction with its place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TxRecord {
    pub location: TxLocation,
    pub tx: Transaction,
}

/// What the store remembers about a main-chain block besides its bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockInfo {
    /// Encoded size in bytes.
    pub size: usize,
    pub n_txs: u32,
    pub n_shares: u32,
    pub fees: u64,
    pub subsidy: u64,
    /// Total credited to shares by this block.
    pub credited: u64,
    pub pool_after: u64,
    pub n_payouts: u32,
    pub payout_total: u64,
    /// Outputs of earlier blocks this block spent, with what they were
    /// (filled by `block_info`; empty in `block_summaries`).
    pub spent: Vec<(OutPoint, Utxo)>,
}

/// One row of a block listing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockSummary {
    pub height: u64,
    pub hash: Hash32,
    pub header: BlockHeader,
    pub info: BlockInfo,
}

/// What this store can serve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ServiceInfo {
    pub mode: NodeMode,
    pub tip_height: u64,
    /// Headers, the main-chain index, MMR proofs, payouts, block summaries
    /// and the transaction index cover every height from 0.
    pub headers_from: u64,
    /// Lowest main-chain height whose block body, undo record and filter are
    /// stored (0 unless pruned). A reorganization cannot fork below
    /// `bodies_from - 1`.
    pub bodies_from: u64,
    /// Whether the archive queries are available.
    pub address_index: bool,
}

/// What opening the database found and did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpenReport {
    /// The database was created by this call.
    pub created: bool,
    /// The tip pointer did not verify and was restored from the main-chain
    /// index: (height, hash) of the restored tip.
    pub tip_repaired: Option<BlockRef>,
    /// The mode recorded before and the mode now, when they differ.
    pub mode_changed: Option<(NodeMode, NodeMode)>,
    /// Heights whose block data was removed by pruning at open.
    pub pruned_blocks: u64,
    /// Blocks replayed to build the archive indexes at open.
    pub indexed_blocks: u64,
    pub notes: Vec<String>,
}

/// What a rollback or a corruption recovery did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveryReport {
    pub from_height: u64,
    /// The tip after the rollback.
    pub to_height: u64,
    /// Blocks removed from the main chain, old tip first.
    pub disconnected: Vec<BlockRef>,
    /// Blocks whose stored body did not verify and was removed. The node
    /// downloads them again.
    pub missing_bodies: Vec<BlockRef>,
    pub notes: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IssueKind {
    BodyMissing,
    BodyCorrupt,
    UndoMissing,
    UndoCorrupt,
    FilterMissing,
    FilterCorrupt,
    HeaderMissing,
    HeaderCorrupt,
}

/// One damaged or missing record found by `verify_integrity`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IntegrityIssue {
    pub height: u64,
    pub hash: Hash32,
    pub kind: IssueKind,
}

/// A name record with the owner and target of the output that holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameInfo {
    pub name: Vec<u8>,
    pub record: NameRecord,
    /// Commitment that controls the record's output (`None` when the record
    /// is no longer live and its output was spent).
    pub owner: Option<Hash32>,
    pub target: Option<Hash32>,
    /// `tip height <= expiry`.
    pub active: bool,
    /// `tip height <= expiry + grace`.
    pub live: bool,
}

/// Unpaid reward credit of one miner and when it is paid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PayoutInfo {
    pub owner: Hash32,
    pub account: Account,
    /// First height at which the account is eligible for payout.
    pub due_height: u64,
    /// Accounts ahead of this one in the payout queue (ordered by first
    /// credit, then owner). At most 64 accounts are paid per block.
    pub queue_position: u64,
}

/// A page of a listing: the items and where the next page starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page<T> {
    pub items: Vec<T>,
    /// Offset of the next page, or `None` at the end.
    pub next: Option<u64>,
}

/// One unspent output with its outpoint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UtxoEntry {
    pub outpoint: OutPoint,
    pub utxo: Utxo,
}

/// Archive view of one address (a policy commitment).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AddressSummary {
    /// Sum of the address's unspent outputs the next block may spend.
    pub confirmed: u64,
    /// Sum of its reward outputs that are not mature yet.
    pub immature: u64,
    pub utxo_count: u64,
    /// Entries in its history (transactions and reward payouts).
    pub tx_count: u64,
    pub first_seen_height: Option<u64>,
}

impl AddressSummary {
    /// `confirmed + immature`: what the rich list is ordered by.
    pub fn total(&self) -> u64 {
        self.confirmed.saturating_add(self.immature)
    }
}

/// One entry of an address history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AddressTx {
    pub height: u64,
    /// Position of the transaction in its block; for a reward payout,
    /// `0x8000_0000 + payout number`.
    pub position: u32,
    /// The transaction id, or the payout pseudo-id (the `txid` part of the
    /// reward outpoint) for a reward output.
    pub txid: Hash32,
    /// Value of the outputs the entry created for this address.
    pub received: u64,
    /// Value of this address's outputs the entry spent.
    pub sent: u64,
    /// The entry is a consensus-created reward output, not a transaction.
    pub reward: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RichEntry {
    pub commitment: Hash32,
    pub balance: u64,
}

/// One operation in the history of a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NameEvent {
    pub height: u64,
    /// Position of the transaction in its block.
    pub position: u32,
    pub txid: Hash32,
    /// 0 register, 1 update, 2 renew.
    pub op: u8,
    pub owner: Hash32,
    pub target: Hash32,
    /// The NAME output that held the name after this operation.
    pub outpoint: OutPoint,
}

/// Addresses whose balance is in `[min, max)` (`max = None`: no upper bound).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DistributionBand {
    pub min: u64,
    pub max: Option<u64>,
    pub addresses: u64,
    pub total: u64,
}

/// The transaction input that spent an output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpentBy {
    pub txid: Hash32,
    pub height: u64,
    /// Index of the spending input.
    pub input: u32,
}
