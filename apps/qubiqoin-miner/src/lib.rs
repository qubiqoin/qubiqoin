// Derived from Genoryn Krypton (apps/krypton-miner/src/main.rs); see NOTICE.

//! qubiqoin-miner: mines QUBIQOIN on the CPU or on GPUs (CUDA / OpenCL).
//!
//! The miner never needs a wallet or keys: it asks a node for work paying to
//! your address, searches nonces against the share target, and submits every
//! share. Rewards are proportional to the shares you find (specification
//! section 10), so the miner must stay online to deliver them. Every GPU
//! solution is re-verified on the CPU before submission.
//!
//! What differs from upstream, besides the names:
//!
//! * The node's work is verified before it is hashed ([`work`]): the header
//!   must pay the configured address, and the fields beside it must agree
//!   with what the miner derives itself, epoch seed included.
//! * A GPU backend that was asked for explicitly never turns into CPU
//!   mining ([`engine`]); upstream's build without a GPU feature did.
//! * The miner reports what it is doing as distinct states and never
//!   reports a hashrate for time it did not search ([`events`]).
//! * A Q-ID name is not accepted as a payout address, and there is no way to
//!   give the miner a key or a recovery phrase ([`cli`]).
//!
//! The library exists so that the tests can reach the parts; the program is
//! `src/main.rs`.

#![forbid(unsafe_code)]

pub mod cli;
pub mod control;
pub mod engine;
pub mod events;
pub mod miner;
pub mod node;
pub mod telemetry;
pub mod work;
