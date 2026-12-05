//! `qubiqoin-light`'s [`Source`] over the HTTP API of one node.
//!
//! [`HttpSource`] answers every request of the light client with one REST
//! call (two for a name), and verifies nothing itself: the light client
//! does.
//!
//! # Blocks, filters and payouts are asked for by height
//!
//! The light client asks by height, and a node answers by height from the
//! chain it follows at that moment. If the node has just moved to another
//! branch, an honest answer is for another block than the header the client
//! verified, and the client would take the mismatch for a lie and drop the
//! node. An `HttpSource` that was given the hashes of the client's verified
//! chain ([`ChainHashes`], kept up to date by [`crate::NodeSource`]) closes
//! that gap: it fetches a block by its hash, and it reports a filter or a
//! payout list that belongs to another block than the verified one as
//! *unavailable*, not as invalid. Data for the right block that fails its
//! check is still a fault.
//!
//! # Where the trait and the node API do not fit
//!
//! * `Source::tx_proof`: the node has no route that serves a transaction
//!   with its Merkle inclusion proof. The proof is built here instead: the
//!   node is asked which block holds the transaction (`GET /v1/tx/{txid}`,
//!   a claim), that block is fetched, and the proof is computed from it.
//!   The light client checks the proof against the verified header, so a
//!   wrong block or a wrong height proves nothing. This is what lets the
//!   light client follow the history of a name record back to its
//!   registration and derive its expiry instead of believing it.
//! * `Source::name`: the client needs the height of the block that holds
//!   the record's output. `GET /v1/name/{name}` does not state it; it is
//!   taken from `GET /v1/utxo/{txid}/{index}` (a second request).
//! * `Source` has no `Send` bound, so a `LightClient` cannot move between
//!   threads. [`crate::NodeSource`] keeps it on a thread of its own.

use crate::error::ClientError;
use crate::http::NodeClient;
use qubiqoin_core::mmr::MmrProof;
use qubiqoin_core::reward::Payout;
use qubiqoin_core::types::{Block, BlockHeader};
use qubiqoin_core::{Hash32, Network};
use qubiqoin_light::source::{NameClaim, Source, TipClaim};
use qubiqoin_light::{FlyProof, LightError, TxProof};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

/// The hashes of a verified header chain by height, shared between the
/// owner of the chain and its [`HttpSource`]s (one thread).
#[derive(Debug, Default)]
pub struct ChainHashes {
    start: Cell<u64>,
    hashes: RefCell<Vec<Hash32>>,
}

impl ChainHashes {
    pub fn new() -> Rc<Self> {
        Rc::new(Self::default())
    }

    /// The verified hash at `height`, if the chain holds it.
    pub fn at(&self, height: u64) -> Option<Hash32> {
        let i = usize::try_from(height.checked_sub(self.start.get())?).ok()?;
        self.hashes.borrow().get(i).copied()
    }

    /// Makes the table equal to `chain`, rewriting only the part that
    /// changed.
    pub fn update(&self, chain: &qubiqoin_light::HeaderChain) {
        let start = chain.start_height();
        let mut v = self.hashes.borrow_mut();
        if self.start.get() != start {
            v.clear();
            self.start.set(start);
        }
        let len = usize::try_from(chain.height().saturating_sub(start).saturating_add(1))
            .unwrap_or(usize::MAX);
        // The longest prefix that is still right.
        let mut keep = v.len().min(len);
        while keep > 0 {
            let height = start.saturating_add(keep as u64 - 1);
            if v.get(keep - 1).copied() == chain.hash_at(height) {
                break;
            }
            keep -= 1;
        }
        v.truncate(keep);
        for i in keep..len {
            match chain.hash_at(start.saturating_add(i as u64)) {
                Some(h) => v.push(h),
                None => break,
            }
        }
    }
}

/// What an [`HttpSource`] shares with the code that drives the light
/// client.
#[derive(Debug, Default)]
pub struct SourceLink {
    /// The verified chain's hashes; empty when the source is used alone.
    pub hashes: Rc<ChainHashes>,
    /// Set once the node was dropped: it is not asked again.
    pub dropped: Cell<bool>,
    /// The filters of the last answer, as served (not verified), by height.
    pub served_filters: RefCell<HashMap<u64, Vec<u8>>>,
    /// The tip the node reported last (height, hash). A claim.
    pub last_tip: Cell<Option<(u64, Hash32)>>,
}

/// One node as a light-client [`Source`].
#[derive(Debug)]
pub struct HttpSource {
    client: NodeClient,
    network: Network,
    link: Rc<SourceLink>,
}

fn light(e: ClientError) -> LightError {
    e.into()
}

fn unavailable(m: impl Into<String>) -> LightError {
    LightError::Unavailable(m.into())
}

impl HttpSource {
    /// A source over `client` for a light client of `network`, used on its
    /// own (see the module documentation about answers by height).
    pub fn new(client: NodeClient, network: Network) -> Self {
        Self::linked(client, network, Rc::new(SourceLink::default()))
    }

    /// A source that shares `link` with the code driving the light client.
    pub fn linked(client: NodeClient, network: Network, link: Rc<SourceLink>) -> Self {
        Self {
            client,
            network,
            link,
        }
    }

    pub fn client(&self) -> &NodeClient {
        &self.client
    }

    fn usable(&self) -> Result<(), LightError> {
        if self.link.dropped.get() {
            Err(unavailable("this node was dropped"))
        } else {
            Ok(())
        }
    }
}

impl Source for HttpSource {
    fn label(&self) -> String {
        self.client.url()
    }

    fn tip(&self) -> Result<TipClaim, LightError> {
        self.usable()?;
        let info = self.client.info().map_err(light)?;
        let params = self.network.params();
        if info.network != self.network || info.genesis != params.genesis_hash() {
            return Err(LightError::Invalid(
                "the node serves another network or another chain".into(),
            ));
        }
        self.link.last_tip.set(Some((info.height, info.tip)));
        Ok(TipClaim {
            height: info.height,
            hash: info.tip,
        })
    }

    fn headers(&self, from: u64, count: u32) -> Result<Vec<BlockHeader>, LightError> {
        self.usable()?;
        self.client.headers(from, count).map_err(light)
    }

    fn flyclient(&self, heights: &[u64]) -> Result<FlyProof, LightError> {
        self.usable()?;
        self.client.flyclient(heights).map_err(light)
    }

    fn mmr_proof(&self, height: u64, tip: u64) -> Result<MmrProof, LightError> {
        self.usable()?;
        match self.client.mmr_proof(height, tip).map_err(light)? {
            Some(a) => Ok(a.proof),
            None => Err(unavailable("the node has no such proof")),
        }
    }

    fn filters(&self, from: u64, count: u32) -> Result<Vec<Vec<u8>>, LightError> {
        self.usable()?;
        let entries = self.client.filters(from, count).map_err(light)?;
        let mut served = self.link.served_filters.borrow_mut();
        served.clear();
        let mut out = Vec::with_capacity(entries.len());
        for e in entries {
            // A filter of another block than the verified one at this
            // height: the node follows another branch right now.
            if self
                .link
                .hashes
                .at(e.height)
                .is_some_and(|h| h != e.block_hash)
            {
                served.clear();
                return Err(unavailable(format!(
                    "the node has another block at height {}",
                    e.height
                )));
            }
            served.insert(e.height, e.filter.clone());
            out.push(e.filter);
        }
        Ok(out)
    }

    fn block(&self, height: u64) -> Result<Vec<u8>, LightError> {
        self.usable()?;
        let raw = match self.link.hashes.at(height) {
            Some(hash) => self.client.raw_block_by_hash(&hash),
            None => self.client.raw_block(height),
        }
        .map_err(light)?;
        raw.ok_or_else(|| unavailable(format!("the node has no block for height {height}")))
    }

    fn tx_proof(&self, txid: &Hash32) -> Result<TxProof, LightError> {
        self.usable()?;
        // Where the transaction is, is the node's word; what proves it is
        // the block, which the light client checks against its header.
        let Some(height) = self
            .client
            .tx(txid)
            .map_err(light)?
            .and_then(|info| info.height)
        else {
            return Err(unavailable(
                "the node knows no confirmed transaction with this id",
            ));
        };
        let raw = self.block(height)?;
        let block = Block::from_bytes(&raw)
            .map_err(|_| LightError::Invalid(format!("block {height}: does not decode")))?;
        let Some(index) = block.txs.iter().position(|tx| tx.txid() == *txid) else {
            return Err(unavailable(format!(
                "block {height} does not contain the transaction"
            )));
        };
        qubiqoin_light::verify::prove_tx(&block, index)
            .ok_or_else(|| unavailable("no inclusion proof could be built"))
    }

    fn payouts(&self, height: u64) -> Result<Vec<Payout>, LightError> {
        self.usable()?;
        let Some(block) = self.client.block_at(height).map_err(light)? else {
            return Err(unavailable(format!(
                "the node has no block at height {height}"
            )));
        };
        if self.link.hashes.at(height).is_some_and(|h| h != block.hash) {
            return Err(unavailable(format!(
                "the node has another block at height {height}"
            )));
        }
        // The node lists payouts only for blocks of its main chain.
        if block.confirmations == 0 {
            return Err(unavailable("the block left the node's main chain"));
        }
        for p in &block.payouts {
            if p.address.network != self.network {
                return Err(LightError::Invalid(
                    "a payout address is for another network".into(),
                ));
            }
        }
        Ok(block.payout_list())
    }

    fn name(&self, name: &[u8]) -> Result<Option<NameClaim>, LightError> {
        self.usable()?;
        let answer = self.client.name(name).map_err(light)?;
        let (Some(outpoint), Some(registered), Some(expiry)) =
            (answer.outpoint, answer.registered, answer.expiry)
        else {
            return Ok(None);
        };
        // The height of the block that holds the record's output.
        let Some(utxo) = self.client.utxo(&outpoint).map_err(light)? else {
            return Err(unavailable(
                "the record of the name moved while it was being read",
            ));
        };
        Ok(Some(NameClaim {
            outpoint,
            height: utxo.height,
            registered,
            expiry,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qubiqoin_light::HeaderChain;

    #[test]
    fn the_hash_table_follows_the_chain() {
        let params = Network::Devnet.params();
        let chain = HeaderChain::new(params.clone()).unwrap();
        let t = ChainHashes::new();
        assert_eq!(t.at(0), None);
        t.update(&chain);
        assert_eq!(t.at(0), Some(params.genesis_hash()));
        assert_eq!(t.at(1), None);
        // Updating again changes nothing.
        t.update(&chain);
        assert_eq!(t.at(0), Some(params.genesis_hash()));
    }

    #[test]
    fn a_dropped_source_answers_nothing() {
        let client = NodeClient::new("http://127.0.0.1:9").unwrap();
        let link = Rc::new(SourceLink::default());
        let s = HttpSource::linked(client, Network::Devnet, link.clone());
        link.dropped.set(true);
        let e = s.tip().unwrap_err();
        assert!(!e.is_fault(), "{e}");
        assert!(e.to_string().contains("dropped"), "{e}");
        assert!(s.block(1).is_err() && s.payouts(1).is_err() && s.name(b"alice").is_err());
    }
}
