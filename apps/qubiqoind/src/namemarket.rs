//! Relay of name-market messages (`docs/spec/api.md` section 6).
//!
//! A listing (`ask`) or an offer (`bid`) for a Q-ID name is relayed between
//! nodes in the peer-to-peer `NameMarket` message, which carries at most
//! 8,192 bytes. No node is special: every node keeps what it received and
//! serves it at `GET /v1/names/market`.
//!
//! # What is validated, and what is not
//!
//! The partially-signed-transaction format is specified with the wallet and
//! is not available to this crate yet, and one PQ-DUAL-v1 authorization
//! (37,078 bytes) does not fit into a `NameMarket` message at all. So the
//! envelope carries an **opaque** `payload` and this node validates only
//! what the chain state can decide:
//!
//! * the envelope is well formed and bounded;
//! * `name` is a well-formed name whose record is **active** at the next
//!   block;
//! * for an `ask`, `outpoint` is given and **is the record's outpoint**;
//! * `price` is between 1 qubit and the maximum supply;
//! * `expires` is in the future and at most 7 days ahead.
//!
//! It does **not** verify any signature inside `payload`, so a listing here
//! is a claim, not a commitment: `verified` is always `false` in the API
//! until signed listings exist. Whoever takes a listing must verify the
//! transaction it leads to, which consensus then enforces (specification
//! section 9.5).
//!
//! # Envelope
//!
//! The relayed bytes are a JSON object with exactly these members:
//!
//! ```text
//! { "name": "alice", "kind": "ask" | "bid", "price": 150000000,
//!   "expires": 1796400000, "payload": "<hex, at most 3072 bytes>",
//!   "outpoint": "<txid hex>:<index>" }      (outpoint: asks only)
//! ```

use crate::chain::ChainStore;
use crate::node::Node;
use parking_lot::Mutex;
use qubiqoin_core::{Hash32, OutPoint};
use qubiqoin_p2p::PeerId;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Listings and offers a node keeps at most.
pub const MAX_LISTINGS: usize = 10_000;
/// Listings and offers kept for one name.
pub const MAX_PER_NAME: usize = 16;
/// Bytes of the opaque payload.
pub const MAX_PAYLOAD_BYTES: usize = 3_072;
/// How far ahead a listing may expire (as the network layer's bound).
pub const MAX_LIFETIME_SECS: u64 = qubiqoin_p2p::net::MAX_NAME_MARKET_LIFETIME_SECS;
/// Listings sent to a peer that has just connected.
const FOR_NEW_PEER: usize = 20;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Envelope {
    pub name: String,
    /// `ask` or `bid`.
    pub kind: String,
    /// Qubit.
    pub price: u64,
    /// Unix seconds.
    pub expires: u64,
    /// Opaque bytes, hex.
    pub payload: String,
    /// `txid:index` of the name record's output (asks).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outpoint: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    pub id: Hash32,
    pub envelope: Envelope,
    /// The bytes as relayed.
    pub raw: Vec<u8>,
    pub outpoint: Option<OutPoint>,
    pub received: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MarketError {
    #[error("malformed envelope: {0}")]
    Malformed(String),
    #[error("{0}")]
    Refused(String),
    #[error("already known")]
    Known,
    #[error("storage: {0}")]
    Local(String),
}

#[derive(Default)]
pub struct Market {
    listings: Mutex<HashMap<Hash32, Listing>>,
}

pub fn parse_outpoint(s: &str) -> Option<OutPoint> {
    let (txid, index) = s.split_once(':')?;
    let txid: Hash32 = hex::decode(txid).ok()?.try_into().ok()?;
    if index.is_empty() || !index.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(OutPoint {
        txid,
        index: index.parse().ok()?,
    })
}

pub fn format_outpoint(o: &OutPoint) -> String {
    format!("{}:{}", hex::encode(o.txid), o.index)
}

/// The identifier of a listing: a hash of the relayed bytes.
pub fn listing_id(raw: &[u8]) -> Hash32 {
    qubiqoin_crypto::hash::tagged("Qubiqoin/node/name-market-id/v1", raw)
}

/// Decodes and validates an envelope against the chain state. `expiry` is
/// the expiry of the message that carried it.
pub fn validate(
    chain: &dyn ChainStore,
    raw: &[u8],
    expiry: u64,
    now: u64,
) -> Result<Listing, MarketError> {
    if raw.len() > qubiqoin_p2p::message::MAX_NAME_MARKET_PAYLOAD {
        return Err(MarketError::Malformed("envelope too large".into()));
    }
    let envelope: Envelope =
        serde_json::from_slice(raw).map_err(|e| MarketError::Malformed(e.to_string()))?;
    if envelope.kind != "ask" && envelope.kind != "bid" {
        return Err(MarketError::Malformed("kind must be ask or bid".into()));
    }
    if envelope.expires != expiry {
        return Err(MarketError::Malformed(
            "expires differs from the message expiry".into(),
        ));
    }
    if expiry <= now || expiry > now.saturating_add(MAX_LIFETIME_SECS) {
        return Err(MarketError::Refused(
            "expired, or expires more than 7 days ahead".into(),
        ));
    }
    if envelope.price == 0 || envelope.price > qubiqoin_core::emission::MAX_SUPPLY {
        return Err(MarketError::Malformed("price out of range".into()));
    }
    let payload =
        hex::decode(&envelope.payload).map_err(|_| MarketError::Malformed("payload hex".into()))?;
    if payload.len() > MAX_PAYLOAD_BYTES {
        return Err(MarketError::Malformed("payload too large".into()));
    }
    let name = envelope.name.as_bytes();
    if !qubiqoin_core::names::is_valid_name(name) {
        return Err(MarketError::Malformed("malformed name".into()));
    }
    let record = chain
        .name(name)
        .map_err(|e| MarketError::Local(e.to_string()))?;
    let next = chain.tip().height() + 1;
    let Some(record) = record.filter(|r| r.is_active(next)) else {
        return Err(MarketError::Refused("the name is not active".into()));
    };
    let outpoint = match (&envelope.outpoint, envelope.kind.as_str()) {
        (Some(s), _) => {
            let o = parse_outpoint(s)
                .ok_or_else(|| MarketError::Malformed("outpoint must be txid:index".into()))?;
            if o != record.outpoint {
                return Err(MarketError::Refused(
                    "the listed outpoint is not the name's record".into(),
                ));
            }
            Some(o)
        }
        (None, "ask") => {
            return Err(MarketError::Malformed(
                "an ask names the record's outpoint".into(),
            ));
        }
        (None, _) => None,
    };
    Ok(Listing {
        id: listing_id(raw),
        envelope,
        raw: raw.to_vec(),
        outpoint,
        received: now,
    })
}

impl Market {
    pub fn len(&self) -> usize {
        self.listings.lock().len()
    }
    pub fn is_empty(&self) -> bool {
        self.listings.lock().is_empty()
    }

    /// Keeps a validated listing. Bounded per name and in all: when a bound
    /// is reached the entry that expires soonest makes room.
    pub fn insert(&self, l: Listing) -> Result<(), MarketError> {
        let mut m = self.listings.lock();
        if m.contains_key(&l.id) {
            return Err(MarketError::Known);
        }
        let soonest = |m: &HashMap<Hash32, Listing>, name: Option<&str>| {
            m.values()
                .filter(|x| name.is_none_or(|n| x.envelope.name == n))
                .min_by_key(|x| (x.envelope.expires, x.id))
                .map(|x| (x.id, x.envelope.expires))
        };
        let same = m
            .values()
            .filter(|x| x.envelope.name == l.envelope.name)
            .count();
        if same >= MAX_PER_NAME {
            match soonest(&m, Some(&l.envelope.name)) {
                Some((id, exp)) if exp < l.envelope.expires => {
                    m.remove(&id);
                }
                _ => {
                    return Err(MarketError::Refused(
                        "too many listings for this name".into(),
                    ));
                }
            }
        }
        if m.len() >= MAX_LISTINGS {
            match soonest(&m, None) {
                Some((id, exp)) if exp < l.envelope.expires => {
                    m.remove(&id);
                }
                _ => return Err(MarketError::Refused("the name market is full".into())),
            }
        }
        m.insert(l.id, l);
        Ok(())
    }

    /// Drops what has expired.
    pub fn expire(&self, now: u64) {
        self.listings.lock().retain(|_, l| l.envelope.expires > now);
    }

    /// Drops listings the chain no longer supports: the name is not active
    /// any more, or an ask's outpoint is no longer the record.
    pub fn revalidate(&self, chain: &dyn ChainStore) {
        let next = chain.tip().height() + 1;
        self.listings.lock().retain(|_, l| {
            match chain.name(l.envelope.name.as_bytes()) {
                Ok(Some(r)) => r.is_active(next) && l.outpoint.is_none_or(|o| o == r.outpoint),
                Ok(None) => false,
                // Could not read: keep, and look again later.
                Err(_) => true,
            }
        });
    }

    /// Listings, optionally of one name, soonest expiry last.
    pub fn list(&self, name: Option<&str>, now: u64) -> Vec<Listing> {
        let mut v: Vec<Listing> = self
            .listings
            .lock()
            .values()
            .filter(|l| l.envelope.expires > now)
            .filter(|l| name.is_none_or(|n| l.envelope.name == n))
            .cloned()
            .collect();
        v.sort_by(|a, b| {
            a.envelope
                .name
                .cmp(&b.envelope.name)
                .then(a.envelope.kind.cmp(&b.envelope.kind))
                .then(a.envelope.price.cmp(&b.envelope.price))
                .then(a.id.cmp(&b.id))
        });
        v
    }

    /// A few listings for a peer that has just connected: (expiry, bytes).
    pub fn for_new_peer(&self, now: u64) -> Vec<(u64, Vec<u8>)> {
        let mut v: Vec<(u64, u64, Vec<u8>)> = self
            .listings
            .lock()
            .values()
            .filter(|l| l.envelope.expires > now)
            .map(|l| (l.received, l.envelope.expires, l.raw.clone()))
            .collect();
        v.sort_by_key(|x| std::cmp::Reverse(x.0));
        v.into_iter()
            .take(FOR_NEW_PEER)
            .map(|(_, e, raw)| (e, raw))
            .collect()
    }
}

impl Node {
    /// Validates a name-market envelope against the chain, keeps it and
    /// relays it to the peers (except the one it came from).
    pub fn accept_market(
        &self,
        raw: &[u8],
        expiry: u64,
        from: Option<PeerId>,
    ) -> Result<Listing, MarketError> {
        // The wall clock, as the network layer uses for the same bound.
        let listing = validate(&*self.chain, raw, expiry, qubiqoin_core::now())?;
        self.market.insert(listing.clone())?;
        // The network layer refuses what it relayed already; that is fine.
        let _ = self.net.publish_name_market(raw, expiry, from);
        Ok(listing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listing(name: &str, expires: u64, salt: u8) -> Listing {
        let envelope = Envelope {
            name: name.into(),
            kind: "bid".into(),
            price: 1_000 + salt as u64,
            expires,
            payload: String::new(),
            outpoint: None,
        };
        let raw = serde_json::to_vec(&envelope).unwrap();
        Listing {
            id: listing_id(&raw),
            envelope,
            raw,
            outpoint: None,
            received: 0,
        }
    }

    #[test]
    fn outpoints_are_written_txid_colon_index() {
        let o = OutPoint {
            txid: [0xab; 32],
            index: 7,
        };
        assert_eq!(parse_outpoint(&format_outpoint(&o)), Some(o));
        for bad in ["", "ab:1", &format!("{}:", "ab".repeat(32)), "zz:0"] {
            assert_eq!(parse_outpoint(bad), None, "{bad}");
        }
        assert_eq!(parse_outpoint(&format!("{}:-1", "ab".repeat(32))), None);
    }

    #[test]
    fn unknown_members_are_refused() {
        let ok = r#"{"name":"alice","kind":"bid","price":5,"expires":9,"payload":""}"#;
        assert!(serde_json::from_str::<Envelope>(ok).is_ok());
        let extra = r#"{"name":"alice","kind":"bid","price":5,"expires":9,"payload":"","cmd":"x"}"#;
        assert!(serde_json::from_str::<Envelope>(extra).is_err());
    }

    #[test]
    fn the_market_is_bounded_per_name_and_expires() {
        let m = Market::default();
        for i in 0..MAX_PER_NAME as u8 {
            m.insert(listing("alice", 1_000 + i as u64, i)).unwrap();
        }
        assert_eq!(m.len(), MAX_PER_NAME);
        // One that expires before all of them is refused.
        assert!(matches!(
            m.insert(listing("alice", 500, 200)),
            Err(MarketError::Refused(_))
        ));
        // One that outlives the soonest takes its place.
        m.insert(listing("alice", 5_000, 201)).unwrap();
        assert_eq!(m.len(), MAX_PER_NAME);
        // The same bytes again are known.
        assert_eq!(
            m.insert(listing("alice", 5_000, 201)),
            Err(MarketError::Known)
        );
        m.insert(listing("bob", 2_000, 1)).unwrap();
        assert_eq!(m.list(Some("bob"), 0).len(), 1);
        m.expire(1_010);
        assert!(m.list(Some("alice"), 1_010).len() < MAX_PER_NAME);
        m.expire(10_000);
        assert!(m.is_empty());
    }
}
