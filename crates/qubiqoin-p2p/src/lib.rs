// Derived from Genoryn Krypton (krypton-p2p/src/lib.rs); see NOTICE.

//! Peer-to-peer networking for QUBIQOIN.
//!
//! * [`session`]: the hybrid X25519 + ML-KEM-768 handshake and the encrypted,
//!   deterministically rekeyed frames.
//! * [`message`]: the bounded binary messages. Blocks, transactions and
//!   shares are opaque byte strings here; the node layer decodes them.
//! * [`record`]: the node identity key and signed node records.
//! * [`dht`]: the Kademlia-style routing table and iterative lookups.
//! * [`book`]: the persistent peer book (`tried`, `new`, manual peers).
//! * [`backoff`], [`score`], [`evict`], [`netaddr`]: reconnection schedule,
//!   local reputation and bans, inbound eviction, address rules.
//! * [`start`] and [`Handle`]: the running network of one node.
//!
//! The design goal is that nodes keep finding each other when every server
//! run by the project's founder is switched off: seeds are only one of
//! several sources of addresses and are asked only when a node is short of
//! peers; addresses also come from the node's own peer book, from peers, and
//! from the DHT, which any node can be the way into.
//!
//! There is no remote control. No message, seed, key holder or peer can make
//! a node ban, drop or blacklist anyone, shut down, or change its behaviour;
//! every score and every ban is formed locally from a node's own connections
//! and expires by itself. The protocol has no message that carries such a
//! request, and unknown message types are ignored or refused, never obeyed.
//!
//! This crate does not depend on `qubiqoin-core`: the network identity is
//! configuration ([`NetworkIdentity`]).
//!
//! Specifications: `docs/spec/p2p.md`,
//! `docs/spec/peer-discovery-and-reconnection.md`,
//! `docs/spec/node-records-and-network-map.md`.

#![forbid(unsafe_code)]

pub mod api;
pub mod backoff;
pub mod book;
pub mod codec;
pub mod config;
pub mod dht;
pub mod evict;
pub mod fsutil;
mod manager;
pub mod message;
pub mod net;
pub mod netaddr;
pub mod observed;
pub mod record;
pub mod score;
pub mod session;
pub mod tags;

pub use api::{
    ChainHealth, Counters, DetailedPeer, DisconnectReason, Event, Handle, Handler, Locator,
    MapObservation, MapState, NameMarketError, NetworkState, NetworkStatus, NodeKind, NotLoopback,
    PeerId, PeerInfo, PublicPeer, StartError, Tip,
};
pub use config::{Config, ConfigError, NetworkIdentity, Timing};
pub use manager::{
    DISCOVERY_LOOKUPS, MAX_OUTBOUND_PER_GROUP, MAX_PROBES, MIN_OUTBOUND_BEFORE_SEEDS,
    PARTITION_EXTRA_OUTBOUND,
};
pub use message::{AddrEntry, Capabilities, Hello, Message, Nodes, PayloadLimits};
pub use net::{MAX_QUEUED_BYTES, SOFT_QUEUED_BYTES, start};
pub use netaddr::routable;
pub use record::{NodeId, NodeIdentity, NodeRecord};
pub use score::Report;
