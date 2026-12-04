// Derived from Genoryn Krypton (krypton-light/src/client.rs, `NodeClient`:
// the set of requests a light client makes); see NOTICE.

//! Where a light client gets its data from.
//!
//! A [`Source`] is anything that answers the requests below: an HTTP client
//! for a node's API (`docs/spec/api.md`; implemented by the wallet, which
//! owns the network stack), a peer connection, or the in-memory test chain
//! ([`crate::memory`]). Nothing a source returns is believed: every answer is
//! verified against the client's own verified headers, or is explicitly a
//! claim.
//!
//! An implementation reports a transport problem, a missing object or an
//! answer it cannot serve as [`LightError::Unavailable`], and an answer that
//! does not even decode as [`LightError::Invalid`].
//!
//! # Bounds an implementation must enforce (upstream finding L-7)
//!
//! The client bounds what it can: it never asks for more than
//! [`MAX_HEADERS_PER_REQUEST`] headers or [`MAX_FILTERS_PER_REQUEST`]
//! filters, rejects an answer with more items than it asked for, and refuses
//! filters, blocks and proofs above their consensus sizes. What it cannot
//! bound is how many bytes a transport reads before it hands over an answer:
//! an HTTP implementation must stop reading at [`MAX_RESPONSE_BYTES`].

use crate::error::{LightError, Result};
use crate::flyclient::FlyProof;
use crate::verify::TxProof;
use qubiqoin_core::Hash32;
use qubiqoin_core::mmr::MmrProof;
use qubiqoin_core::reward::Payout;
use qubiqoin_core::tx::OutPoint;
use qubiqoin_core::types::BlockHeader;

/// Headers per request (`GET /v1/headers`, `docs/spec/api.md`).
pub const MAX_HEADERS_PER_REQUEST: u32 = 2000;
/// Filters per request (`GET /v1/filters`).
pub const MAX_FILTERS_PER_REQUEST: u32 = 500;
/// The most bytes a transport should read for one answer: the largest
/// honest answer is 500 filters or 2000 headers in hex, a few megabytes; a
/// raw block is at most 4 MiB.
pub const MAX_RESPONSE_BYTES: u64 = 64 << 20;

/// What a source says its best chain is. A claim: used to decide what to
/// ask for, never as a fact.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TipClaim {
    pub height: u64,
    pub hash: Hash32,
}

/// What a source says the current record of a name is. A claim: the client
/// proves the record's transaction is in a verified block before it uses
/// any of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NameClaim {
    /// The NAME output that holds the name.
    pub outpoint: OutPoint,
    /// Height of the block that contains the transaction of `outpoint`.
    pub height: u64,
    /// Height of the registration, as the source reports it.
    pub registered: u64,
    /// Last height at which the record is active, as the source reports it.
    pub expiry: u64,
}

/// A provider of chain data. See the module documentation.
pub trait Source {
    /// A name for this source in reports (a URL, a peer id). Not trusted.
    fn label(&self) -> String;

    /// The tip of the source's best chain (`GET /v1/info`).
    fn tip(&self) -> Result<TipClaim>;

    /// Up to `count` consecutive headers of the source's best chain starting
    /// at height `from` (`GET /v1/headers?from=&count=`). Fewer are returned
    /// only when the chain ends.
    fn headers(&self, from: u64, count: u32) -> Result<Vec<BlockHeader>>;

    /// A sampled proof of the source's tip for the given heights
    /// (`GET /v1/flyclient`).
    fn flyclient(&self, heights: &[u64]) -> Result<FlyProof>;

    /// Proof that the block at `height` is in the MMR committed by the
    /// header at height `tip` (`GET /v1/mmrproof?height=&tip=`).
    fn mmr_proof(&self, height: u64, tip: u64) -> Result<MmrProof>;

    /// The compact filters of up to `count` consecutive blocks starting at
    /// height `from` (`GET /v1/filters?from=&count=`).
    fn filters(&self, from: u64, count: u32) -> Result<Vec<Vec<u8>>>;

    /// The serialized block at `height` (`GET /v1/rawblock/{height}`).
    fn block(&self, height: u64) -> Result<Vec<u8>>;

    /// A confirmed transaction with its inclusion proof. A source that does
    /// not serve proofs returns [`LightError::Unavailable`] (the default);
    /// the client then asks for the whole block where it knows the height.
    fn tx_proof(&self, txid: &Hash32) -> Result<TxProof> {
        let _ = txid;
        Err(LightError::unavailable(
            "this source does not serve inclusion proofs",
        ))
    }

    /// The reward payouts of the block at `height`, in the order of its
    /// `payout_digest` (`GET /v1/block/{height}`, field `payouts`).
    fn payouts(&self, height: u64) -> Result<Vec<Payout>>;

    /// The current record of `name`, or `None` if the source knows none
    /// (`GET /v1/name/{name}`).
    fn name(&self, name: &[u8]) -> Result<Option<NameClaim>>;
}

impl<S: Source + ?Sized> Source for Box<S> {
    fn label(&self) -> String {
        (**self).label()
    }
    fn tip(&self) -> Result<TipClaim> {
        (**self).tip()
    }
    fn headers(&self, from: u64, count: u32) -> Result<Vec<BlockHeader>> {
        (**self).headers(from, count)
    }
    fn flyclient(&self, heights: &[u64]) -> Result<FlyProof> {
        (**self).flyclient(heights)
    }
    fn mmr_proof(&self, height: u64, tip: u64) -> Result<MmrProof> {
        (**self).mmr_proof(height, tip)
    }
    fn filters(&self, from: u64, count: u32) -> Result<Vec<Vec<u8>>> {
        (**self).filters(from, count)
    }
    fn block(&self, height: u64) -> Result<Vec<u8>> {
        (**self).block(height)
    }
    fn tx_proof(&self, txid: &Hash32) -> Result<TxProof> {
        (**self).tx_proof(txid)
    }
    fn payouts(&self, height: u64) -> Result<Vec<Payout>> {
        (**self).payouts(height)
    }
    fn name(&self, name: &[u8]) -> Result<Option<NameClaim>> {
        (**self).name(name)
    }
}
