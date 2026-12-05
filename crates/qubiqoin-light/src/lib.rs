// Derived from Genoryn Krypton (krypton-light/src/lib.rs); see NOTICE.

//! Light client verification for QUBIQOIN.
//!
//! A light client never trusts a server for validity, only for availability.
//! The protocol is specified in `docs/spec/light-client.md`; this crate is
//! its implementation, without any network code: where the data comes from
//! is a [`Source`], implemented by the caller.
//!
//! What is verified, in the order a wallet uses it:
//!
//! 1. **Headers** ([`headers`]). Every header after the trusted starting
//!    point (the genesis block, which the client computes itself) is checked
//!    as a full node checks it: version, linkage, timestamp, the difficulty
//!    the rule of section 8.4 sets, proof of work, and the header MMR root. A sampled
//!    proof alone is never enough for a header the client relies on.
//! 2. **Work claims** ([`flyclient`]). FlyClient-style sampled MMR proofs
//!    are used only to compare the total work candidate chains claim before
//!    their headers are downloaded.
//! 3. **Most verified work** ([`state`]). The client remembers the work of
//!    the heaviest chain it has verified, persists it only after
//!    verification succeeded, and never accepts a chain with less.
//! 4. **Filters, transactions, blocks, payouts** ([`verify`], [`merkle`]).
//!    Each is checked against a verified header: a compact filter against
//!    `filter_hash`, a transaction by a Merkle inclusion proof against
//!    `tx_root`, a block against all its roots, payouts against
//!    `payout_digest`.
//! 5. **Names** ([`names`]). A Q-ID record is proven by the inclusion of its
//!    transaction and kept current by scanning later filters.
//!
//! [`client::LightClient`] ties these together over several sources.
//!
//! What a light client does **not** do: it validates no transaction, holds
//! no set of unspent outputs, and checks no signature unless asked to
//! ([`verify::verify_signatures`]). It relies on the proof of work on a
//! block for the validity of what the block contains.
//!
//! Upstream's shielded parts (compact blocks of notes and nullifiers, the
//! note-tree frontier, private witnesses, trial decryption) are not carried
//! over: QUBIQOIN is transparent.

#![forbid(unsafe_code)]

pub mod client;
pub mod error;
pub mod flyclient;
pub mod headers;
#[cfg(feature = "testutil")]
pub mod memory;
pub mod merkle;
pub mod names;
pub mod source;
pub mod state;
pub mod verify;

pub use client::{LightClient, SourceOutcome, SyncOptions, SyncReport};
pub use error::{LightError, Result};
pub use flyclient::{FlyProof, FlySample, WorkClaim, sample_heights, verify_flyclient};
pub use headers::{Branch, CLOCK_SKEW_SECS, HEADER_HISTORY, HeaderChain};
pub use merkle::{InclusionProof, Tree};
pub use names::{NameLevel, NameResolution, NameState, ResolveMode, VerifiedRecord};
pub use source::{NameClaim, Source, TipClaim};
pub use verify::{IncludedTx, ProvenOutput, TxProof, WatchSet};
