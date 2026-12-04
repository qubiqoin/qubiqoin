//! `qubiqoin-walletd`: the wallet service for exchanges, custodians and
//! payment processors (`docs/spec/api.md` section 4,
//! `docs/integration/walletd.md`).
//!
//! It speaks JSON-RPC with Bitcoin Core's method names, parameter order,
//! result fields and error codes, on this computer only, behind HTTP Basic
//! authentication.
//!
//! How it is built:
//!
//! * [`engine`]: one thread owns the watch-only wallet (addresses, coins,
//!   pending transactions; no key), the [`ledger`] and the verified chain
//!   source, and keeps them up to date with the node.
//! * [`signer`]: one thread holds the keys, and only between
//!   `walletpassphrase` and the end of its timeout. While the wallet is
//!   locked the process holds no key material at all.
//! * [`rpc`], [`send`]: the methods. A send plans on the engine, signs on
//!   the signer and finishes on the engine, so reads are answered while a
//!   withdrawal signs.
//! * [`server`], [`auth`], [`config`]: HTTP, credentials, configuration.
//! * [`json`]: amounts as exact decimals in both directions.

#![forbid(unsafe_code)]

pub mod auth;
pub mod config;
pub mod engine;
pub mod error;
pub mod help;
pub mod json;
pub mod ledger;
pub mod rpc;
pub mod send;
pub mod server;
pub mod signer;
