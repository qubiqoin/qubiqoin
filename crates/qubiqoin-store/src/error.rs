// Derived from Genoryn Krypton (krypton-store/src/lib.rs: `ChainError`); see NOTICE.

//! Errors of the chain store.
//!
//! Two different things can go wrong when a block is processed and they are
//! never mixed up: the block breaks a consensus rule ([`ChainError::Invalid`])
//! or this node could not read or write its own database
//! ([`ChainError::Storage`]). Only the first says anything about the block.

use crate::types::NodeMode;
use qubiqoin_core::{CoreError, Hash32};

/// A failure of the store itself. None of these says anything about the
/// validity of a block or a transaction.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// The database engine or the file system failed.
    #[error("database: {0}")]
    Db(String),
    /// The chain state could not be read while something was being validated.
    #[error("state could not be read: {0}")]
    Read(String),
    /// A stored record does not verify (checksum, length or encoding).
    #[error("corrupt {what}{}{}: {detail}", fmt_height(.height), fmt_hash(.hash))]
    Corrupt {
        /// Which record: "block body", "undo record", "tip pointer", ...
        what: &'static str,
        height: Option<u64>,
        hash: Option<Hash32>,
        detail: String,
    },
    /// The database cannot be repaired from its own contents. The node has to
    /// set it aside and synchronize again. The store deletes nothing itself.
    #[error("resync required: {0}")]
    ResyncRequired(String),
    /// The query needs an index or data this node mode does not keep.
    #[error("not available in this mode ({mode}): {what}")]
    NotAvailableInThisMode { what: &'static str, mode: NodeMode },
    /// The block body, undo record or filter at this height was pruned.
    #[error("height {height} is pruned; block data is kept from height {available_from}")]
    Pruned { height: u64, available_from: u64 },
    /// The database was opened in a mode it cannot be converted to.
    #[error("mode change refused: {0}")]
    ModeChange(String),
    /// The running supply totals would break `issued == pool + unpaid + utxo_total`.
    #[error(
        "supply invariant violated at height {height}: issued {issued}, pool {pool}, unpaid {unpaid}, outputs {utxo_total}"
    )]
    SupplyInvariant {
        height: u64,
        issued: u64,
        pool: u64,
        unpaid: u64,
        utxo_total: u64,
    },
    /// State changes that do not fit the stored state (a bug or corruption).
    #[error("inconsistent state: {0}")]
    Inconsistent(String),
    /// The database belongs to another genesis block.
    #[error("database belongs to a different chain")]
    ForeignGenesis,
    /// Wrong options or arguments.
    #[error("{0}")]
    Config(String),
    /// A consensus function failed outside block validation (for example
    /// building a template).
    #[error("{0}")]
    Core(CoreError),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    /// A failure injected by a test.
    #[error("injected failure at {0}")]
    Injected(&'static str),
}

fn fmt_height(h: &Option<u64>) -> String {
    h.map(|h| format!(" at height {h}")).unwrap_or_default()
}

fn fmt_hash(h: &Option<Hash32>) -> String {
    h.map(|h| format!(" ({})", hex::encode(h)))
        .unwrap_or_default()
}

impl StoreError {
    pub(crate) fn corrupt(what: &'static str, detail: impl Into<String>) -> Self {
        Self::Corrupt {
            what,
            height: None,
            hash: None,
            detail: detail.into(),
        }
    }
    pub(crate) fn corrupt_at(
        what: &'static str,
        height: Option<u64>,
        hash: Option<Hash32>,
        detail: impl Into<String>,
    ) -> Self {
        Self::Corrupt {
            what,
            height,
            hash,
            detail: detail.into(),
        }
    }
    /// Whether the error reports damaged database content.
    pub fn is_corruption(&self) -> bool {
        matches!(self, Self::Corrupt { .. } | Self::ResyncRequired(_))
    }
}

macro_rules! db_error {
    ($($t:ty),*) => {
        $(impl From<$t> for StoreError {
            fn from(e: $t) -> Self {
                StoreError::Db(e.to_string())
            }
        })*
    };
}

db_error!(
    redb::Error,
    redb::DatabaseError,
    redb::StorageError,
    redb::TableError,
    redb::TransactionError,
    redb::CommitError
);

pub type Result<T> = std::result::Result<T, StoreError>;

/// Why a block was not accepted.
#[derive(Debug, thiserror::Error)]
pub enum ChainError {
    /// The block breaks a consensus rule, or is too early
    /// ([`CoreError::Future`], which is not permanent).
    #[error("invalid block: {0}")]
    Invalid(CoreError),
    /// This node's storage failed. The block was not judged.
    #[error("storage: {0}")]
    Storage(#[from] StoreError),
}

impl From<CoreError> for ChainError {
    /// A state-read failure reported by consensus code is a storage error,
    /// never a verdict on the block.
    fn from(e: CoreError) -> Self {
        match e {
            CoreError::Storage(s) => ChainError::Storage(StoreError::Read(s)),
            e => ChainError::Invalid(e),
        }
    }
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
