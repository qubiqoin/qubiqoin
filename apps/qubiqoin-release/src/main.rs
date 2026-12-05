// Derived from Genoryn Krypton (apps/krypton-release/src/main.rs); see NOTICE.

//! qubiqoin-release: the release signing tool.
//!
//! ```text
//! qubiqoin-release keygen --out-secret <file> --out-public <file>
//!                         [--role release|root] [--test-only]
//! qubiqoin-release fingerprint --public <file>
//! qubiqoin-release check-key --secret <file> --public <file>
//! qubiqoin-release manifest --version <semver> --network <mainnet|testnet|devnet>
//!                           --mandatory <true|false> --notes-url <url>
//!                           --min-supported <semver> --sequence <n>
//!                           [--lifetime-days <1..90>]
//!                           [--rollout <default|immediate|steps>]
//!                           [--rollout-start <unix seconds>] [--halt]
//!                           --out <file> <asset files...>
//! qubiqoin-release sign --secret <file|-> --manifest <file> --out <sig file>
//!                       [--log <file>]
//! qubiqoin-release verify --public <file> --manifest <file> --sig <sig file>
//!                         [--asset <file>...] [--expect-fingerprint <hex>]
//! qubiqoin-release rotate --root-secret <file|-> --epoch <n>
//!                         --new-public <file> --out <record file> [--log <file>]
//! qubiqoin-release revoke --root-secret <file|-> --epoch <n>
//!                         --out <record file> [--log <file>]
//! qubiqoin-release verify-key-record --root-public <file> --record <file>
//!                         --sig <sig file> [--expect-fingerprint <hex>]
//! qubiqoin-release sums <dir>
//! ```
//!
//! What is signed is the canonical manifest (`docs/spec/releases-and-upgrades.md`),
//! not a list of checksums as upstream: the version, the network, the
//! sequence number, the issue time and the lifetime are inside the signed
//! bytes. A signature is valid only if BOTH ML-DSA-87 (FIPS 204) and
//! SLH-DSA-SHAKE-256s (FIPS 205) verify.
//!
//! A secret key is stored encrypted under a passphrase (`keyfile`), and the
//! passphrase is typed on the terminal (`passphrase`). The tool keeps a log
//! of what each key has signed and refuses a sequence number or an epoch
//! that is not above the last one (`signlog`).
//!
//! Every failure ends with a non-zero exit status. Upstream's coin-list
//! signing (`sign-coins`, `verify-coins`) is not carried over: QUBIQOIN has
//! no tokens.

mod cli;
mod commands;
mod keyfile;
mod passphrase;
mod secure_file;
mod signlog;

use clap::Parser as _;
use std::process::ExitCode;

fn main() -> ExitCode {
    let cli = cli::Cli::parse();
    match commands::run(cli, &mut passphrase::Console) {
        Ok(text) => {
            print!("{text}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("qubiqoin-release: error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory as _;

    #[test]
    fn the_command_line_definition_is_consistent() {
        super::cli::Cli::command().debug_assert();
    }
}
