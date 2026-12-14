//! Tests of the node as a whole: in-process development-network nodes on
//! the loopback address, and the `qubiqoind` binary itself.
//!
//! One test binary, so the signed transaction fixtures (about two seconds
//! per signature pair) are made once.

mod adaptive;
mod api;
mod cli;
mod common;
mod mining;
mod partition;
mod pool;
mod public;
mod sync;
