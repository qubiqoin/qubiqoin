// Derived from Genoryn Krypton (apps/krypton-miner/src/main.rs); see NOTICE.

//! The `qubiqoin-miner` program. Everything is in the library
//! (`qubiqoin_miner`); see `docs/mining/README.md` for how to use it.

#![forbid(unsafe_code)]

use clap::Parser as _;
use std::process::ExitCode;

fn main() -> ExitCode {
    qubiqoin_miner::miner::run(qubiqoin_miner::cli::Args::parse())
}
