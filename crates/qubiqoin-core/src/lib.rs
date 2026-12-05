// Derived from Genoryn Krypton (krypton-core/src/lib.rs); see NOTICE.

//! Consensus types and rules of QUBIQOIN.
//!
//! The normative description is `docs/spec/consensus-v1.md`. Where this crate
//! and that text disagree, that is a bug to be reported.
//!
//! Module map:
//!
//! * [`codec`]: canonical, bounded binary encoding.
//! * [`params`]: networks, chain parameters and consensus limits.
//! * [`emission`], [`mmr`], [`reward`]: issuance, the header Merkle Mountain
//!   Range and proportional rewards, unchanged in behaviour from upstream.
//! * [`difficulty`]: a relative exponential moving average (section 8.4),
//!   which replaced upstream's LWMA-1 before genesis (decision 0004).
//! * [`policy`]: QScript v1, a typed spending policy (specification section 4).
//! * [`tx`]: transactions (section 5).
//! * [`sighash`]: signature hash (section 6).
//! * [`address`]: Bech32m addresses (section 7).
//! * [`types`]: headers and blocks (section 8).
//! * [`names`]: Q-ID names (section 9).
//! * [`filter`]: compact block filters (section 11).
//! * [`consensus`]: contextual validation of headers, shares, transactions
//!   and blocks.

#![forbid(unsafe_code)]

pub mod address;
pub mod codec;
pub mod consensus;
pub mod difficulty;
pub mod emission;
pub mod filter;
pub mod mmr;
pub mod names;
pub mod params;
pub mod policy;
pub mod reward;
pub mod sighash;
#[cfg(any(test, feature = "testutil"))]
pub mod testutil;
pub mod tx;
pub mod types;

pub use params::{ChainParams, Network};
pub use tx::{OutPoint, Transaction, TxOut};
pub use types::{Block, BlockHeader};

pub type Hash32 = [u8; 32];

#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum CoreError {
    /// The bytes are not the canonical encoding of the object.
    #[error("decode: {0}")]
    Decode(&'static str),
    /// The object breaks a consensus rule.
    #[error("invalid: {0}")]
    Invalid(&'static str),
    /// An input refers to an output that does not exist or was spent before
    /// (the two cannot be told apart from the unspent output set).
    #[error("input is missing or already spent")]
    MissingInput,
    /// An input refers to an output already spent earlier in the same block
    /// (or in the same overlay of pending transactions).
    #[error("double spend")]
    DoubleSpend,
    /// The header timestamp is too far in the future. The block is not
    /// invalid: it must be reconsidered later, never remembered as invalid.
    #[error("timestamp too far in the future")]
    Future,
    /// The chain state could not be read. This says nothing about the object
    /// being validated: it is neither valid nor invalid, and nothing may be
    /// applied or remembered about it.
    #[error("storage: {0}")]
    Storage(String),
}

impl CoreError {
    /// True when the object was not judged and must be looked at again
    /// (too early, or the state could not be read).
    pub fn is_retry_later(&self) -> bool {
        matches!(self, Self::Future | Self::Storage(_))
    }
}

pub type Result<T> = core::result::Result<T, CoreError>;

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
