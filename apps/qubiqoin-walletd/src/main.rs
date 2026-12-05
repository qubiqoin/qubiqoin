//! The `qubiqoin-walletd` binary.

use clap::Parser;

fn main() {
    let args = qubiqoin_walletd::config::Args::parse();
    std::process::exit(qubiqoin_walletd::server::main_with(&args));
}
