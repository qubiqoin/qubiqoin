// Derived from Genoryn Krypton (krypton-store/src/tests.rs); see NOTICE.

//! Tests of the chain store.
//!
//! * `upstream`: the upstream store tests that still apply, ported.
//! * `reorg`: undo exactness, the long partition, fork choice, failure
//!   injection, double spends and names across branches.
//! * `robust`: corruption, supply accounting, read-error propagation,
//!   side-branch bounds.
//! * `modes`: archive indexes against a brute-force model, index rebuild,
//!   pruning.
//! * `queries`: the read-only API and its snapshot consistency.
//! * `admit`: side branches admitted by proof of header work.

mod admit;
mod modes;
mod queries;
mod reorg;
mod robust;
mod support;
mod upstream;
