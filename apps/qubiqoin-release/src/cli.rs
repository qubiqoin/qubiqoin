//! Command line of `qubiqoin-release`.

use clap::{ArgAction, Parser, Subcommand};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(
    name = "qubiqoin-release",
    version,
    about = "Builds, signs and verifies QUBIQOIN release manifests",
    long_about = "Builds, signs and verifies QUBIQOIN release manifests.\n\n\
        A release signature is an ML-DSA-87 signature AND an SLH-DSA-SHAKE-256s signature over \
        the manifest bytes. Both are required; there is no single-signature mode.\n\n\
        See docs/operations/release-signing.md and docs/spec/releases-and-upgrades.md."
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Create a release key from operating-system randomness.
    ///
    /// Prints the public fingerprint and nothing else. Refuses to overwrite
    /// existing files.
    Keygen {
        /// Where to write the secret key (hexadecimal seed). Created readable
        /// by its owner only.
        #[arg(long, value_name = "FILE")]
        out_secret: PathBuf,
        /// Where to write the public key (hexadecimal key bundle).
        #[arg(long, value_name = "FILE")]
        out_public: PathBuf,
    },
    /// Print the fingerprint of a public key: SHA3-256 of the key bundle.
    Fingerprint {
        #[arg(long, value_name = "FILE")]
        public: PathBuf,
    },
    /// Build the canonical manifest of a release from its files.
    Manifest {
        /// Release version, for example 1.2.3 or 1.3.0-rc.1.
        #[arg(long, value_name = "SEMVER")]
        version: String,
        /// mainnet, testnet or devnet.
        #[arg(long)]
        network: String,
        /// Whether every wallet must install this release.
        #[arg(long, action = ArgAction::Set, value_name = "true|false")]
        mandatory: bool,
        /// https URL of the release notes.
        #[arg(long, value_name = "URL")]
        notes_url: String,
        /// Oldest version the network still supports.
        #[arg(long, value_name = "SEMVER")]
        min_supported: String,
        /// Sequence number: higher than that of every manifest signed before.
        #[arg(long, value_name = "N")]
        sequence: u64,
        /// Creation time in Unix seconds. Default: now.
        #[arg(long, value_name = "UNIX_SECONDS")]
        created: Option<u64>,
        /// Where to write the manifest. Never overwritten.
        #[arg(long, value_name = "FILE")]
        out: PathBuf,
        /// The release files. Either a file with its conventional name, or
        /// PLATFORM=FILE with PLATFORM one of windows-x64-setup,
        /// windows-x64-portable, linux-x64-deb, linux-x64-tar, hiveos-x64.
        #[arg(required = true, value_name = "ASSET")]
        assets: Vec<String>,
    },
    /// Sign a manifest with both signature components.
    Sign {
        /// Secret key file, or `-` to read the hexadecimal seed from standard
        /// input so that it never has to be on a disk of this machine.
        #[arg(long, value_name = "FILE")]
        secret: String,
        #[arg(long, value_name = "FILE")]
        manifest: PathBuf,
        /// Where to write the signature. Never overwritten.
        #[arg(long, value_name = "FILE")]
        out: PathBuf,
    },
    /// Verify a manifest signature and, optionally, release files.
    Verify {
        #[arg(long, value_name = "FILE")]
        public: PathBuf,
        #[arg(long, value_name = "FILE")]
        manifest: PathBuf,
        #[arg(long, value_name = "FILE")]
        sig: PathBuf,
        /// A release file to check against the manifest: exact name, length,
        /// SHA-256 and SHA3-256. May be given several times.
        #[arg(long, value_name = "FILE")]
        asset: Vec<PathBuf>,
        /// Also require the public key to have this fingerprint.
        #[arg(long, value_name = "HEX")]
        expect_fingerprint: Option<String>,
    },
    /// Write a classic SHA256SUMS file for the files in a directory.
    ///
    /// For people. The updater does not read it; the signed manifest is what
    /// counts.
    Sums {
        #[arg(value_name = "DIR")]
        dir: PathBuf,
    },
}
