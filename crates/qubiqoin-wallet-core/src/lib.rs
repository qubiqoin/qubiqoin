// Derived from Genoryn Krypton (krypton-wallet-core/src/lib.rs); see NOTICE.

//! Wallet engine of QUBIQOIN: it holds users' keys and builds the
//! transactions that move their money.
//!
//! Upstream's wallet core served a shielded note system. What is kept from
//! it is the recovery phrase format ([`keys`]), the encrypted wallet file
//! ([`file`]) and the password estimate ([`password`]), each under QUBIQOIN
//! domain tags and formats. Everything else is written for the transparent
//! UTXO system of `docs/spec/consensus-v1.md`; upstream's proof, coin and
//! swap modules are not ported.
//!
//! Module map:
//!
//! * [`keys`]: the recovery phrase (24 tokens `word-NN`, not BIP-39) and
//!   hardened-only key derivation (`docs/spec/wallet-keys.md`).
//! * [`file`], [`password`]: the encrypted wallet file and recovery bundle
//!   container; password strength.
//! * [`state`]: what the wallet file holds.
//! * [`chain`]: the [`ChainSource`] trait. This crate does no network I/O.
//! * [`wallet`]: the [`Wallet`]: addresses, balances, the signing engine,
//!   the dry run and broadcast.
//! * [`scan`]: scanning with compact filters, verified against headers;
//!   reorganisations.
//! * [`send`]: coin selection, exact sizes and fees, fee bumping, sweeps.
//! * [`guard`]: Transaction Guard v1, pure checks on a payment.
//! * [`descriptor`], [`contracts`]: contract descriptors, spend paths and
//!   the recovery bundle (`docs/spec/descriptors-and-recovery.md`).
//! * [`psqt`], [`transfer`]: partially signed transactions, their text
//!   form and chunking (`docs/spec/psqt.md`).
//! * [`qid`]: Q-ID names and the atomic sale.
//! * [`message`]: signed login and ownership messages.
//!
//! Rules this crate keeps everywhere:
//!
//! * Secrets are wiped when dropped and never appear in `Debug` or
//!   `Display` output, in errors or in panics.
//! * A failure of the operating system's random number generator is an
//!   error. Nothing is ever derived from the clock or another weak source.
//! * A transaction leaves the wallet only as a [`wallet::VerifiedTx`]:
//!   fully authorized and accepted by the consensus code of
//!   `qubiqoin-core` in a dry run.

#![forbid(unsafe_code)]

// The fixtures of the integration tests (`tests/common`) name this crate
// from outside; the unit test that uses them needs the same name.
#[cfg(test)]
extern crate self as qubiqoin_wallet_core;

pub mod chain;
pub mod contracts;
pub mod descriptor;
pub mod domains;
pub mod error;
pub mod file;
pub mod guard;
pub mod keys;
#[cfg(not(target_os = "android"))]
pub mod locked_quote;
pub mod market;
pub mod message;
pub mod password;
pub mod psqt;
pub mod qid;
pub mod relay;
#[cfg(test)]
mod scale;
pub mod scan;
pub mod send;
pub mod state;
pub mod transfer;
#[cfg(test)]
mod unconfirmed_tests;
pub mod wallet;

pub use chain::{ChainSource, ChainTip, FeeEstimate, NameEvent, NameInfo, SourceError};
pub use error::{PhraseError, Result, WalletError};
pub use keys::{KeyPath, MasterSeed, Purpose, RecoveryPhrase};
pub use psqt::Psqt;
pub use send::{Plan, PlanSpec};
pub use wallet::{Balance, Broadcast, SignOptions, Submission, VerifiedTx, Wallet, WalletOptions};
