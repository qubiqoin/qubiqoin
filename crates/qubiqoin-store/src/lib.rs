// Derived from Genoryn Krypton (krypton-store/src/lib.rs); see NOTICE.

//! Persistent chain state of QUBIQOIN (redb) with fork choice by cumulative
//! work.
//!
//! Every block is fully validated before it joins the main chain; side
//! branches are stored after a header and proof-of-work check and adopted
//! only when they carry strictly more work. Undo records make
//! reorganizations exact, and every change of the main chain (a connect, a
//! disconnect, a whole reorganization) is one database transaction.
//!
//! The design, the tables and what is and is not guaranteed are described in
//! `docs/spec/store.md`.
//!
//! Module map:
//!
//! * [`Chain`] (`chain`): opening, fork choice, connect, disconnect, reorg.
//! * `validate`: templates, shares and mempool checks against the tip.
//! * [`Snapshot`] (`snapshot`): read-only, snapshot-consistent queries.
//! * [`View`] (`view`): the state view handed to consensus validation.
//! * `modes`: full, archive and pruned nodes and the changes between them.
//! * `index`: the archive indexes.
//! * `recover`: consistency check at open, rollback and corruption recovery.
//! * `records`, `tables`: stored encodings, checksums and table definitions.

#![forbid(unsafe_code)]

mod chain;
mod error;
mod hooks;
mod index;
mod modes;
mod records;
mod recover;
mod snapshot;
mod tables;
mod types;
mod validate;
mod view;

#[cfg(test)]
mod tests;

pub use chain::{Chain, MAX_ADMITTED};
pub use error::{ChainError, Result, StoreError};
pub use snapshot::{Snapshot, is_payout_position};
pub use types::*;
pub use view::View;
