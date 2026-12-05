// Derived from Genoryn Krypton (apps/kryptond); see NOTICE.

//! `qubiqoind`: the QUBIQOIN full node (a "DNA").
//!
//! * [`chain`]: the chain state as the node sees it (a trait); [`store`],
//!   its implementation over `qubiqoin-store`; [`memstore`], an in-memory
//!   one for nodes without a data directory.
//! * [`node`]: peer protocol logic: hash-first sync, block, transaction and
//!   share relay, reorganizations, local-only peer scoring.
//! * [`mempool`]: the transaction pool and its relay policy.
//! * [`mining`]: block templates, jobs, submitted solutions, and a CPU
//!   miner for development networks.
//! * [`api`], [`rest`], [`rpc`]: the HTTP interface of `docs/spec/api.md`.
//! * [`guard`]: per-client request budgets.
//! * [`stats`], [`health`], [`netmap`]: statistics, health indicators and
//!   the network map.
//! * [`namemarket`]: relay of Q-ID name listings and offers.
//! * [`portmap`], [`reach`]: opening the port on a home router, and
//!   answering whether a node can be reached.
//! * [`service`], [`cli`]: starting, stopping and the command line.
//!
//! There is no remote control anywhere in this crate: no endpoint, message,
//! flag or file lets anyone else stop the node, change its rules or make
//! it ban a peer, and no key or address is privileged.

#![forbid(unsafe_code)]

pub mod api;
pub mod cache;
pub mod chain;
pub mod cli;
pub mod geo;
pub mod guard;
pub mod headersync;
pub mod health;
pub mod mempool;
pub mod memstore;
pub mod mining;
pub mod namemarket;
pub mod netmap;
pub mod node;
pub mod portmap;
pub mod powgate;
pub mod reach;
pub mod rest;
pub mod rpc;
pub mod service;
pub mod stats;
pub mod store;

pub use node::USER_AGENT;
