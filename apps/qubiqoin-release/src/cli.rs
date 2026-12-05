//! Command line of `qubiqoin-release`.

use clap::{ArgAction, Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(
    name = "qubiqoin-release",
    version,
    about = "Builds, signs and verifies QUBIQOIN release manifests and key records",
    long_about = "Builds, signs and verifies QUBIQOIN release manifests and key records.\n\n\
        A signature is an ML-DSA-87 signature AND an SLH-DSA-SHAKE-256s signature over the \
        signed bytes. Both are required; there is no single-signature mode.\n\n\
        Two keys exist. The release key signs manifests. The root key signs key records, which \
        replace or revoke the release key, and nothing else; it is kept offline.\n\n\
        A secret key is never on disk in the clear: its file is encrypted under a passphrase \
        that is typed on the terminal. No option, environment variable or file gives a \
        passphrase to this program.\n\n\
        See docs/operations/key-ceremony.md, docs/operations/release-signing.md and \
        docs/spec/releases-and-upgrades.md."
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

/// Which of the two keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum KeyRole {
    /// The key that signs manifests.
    Release,
    /// The offline key that signs key records.
    Root,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Create a key from operating-system randomness.
    ///
    /// Asks for a passphrase on the terminal (twice, not shown), writes the
    /// secret key encrypted under it, and prints the public fingerprint and
    /// nothing else. Refuses to overwrite existing files.
    Keygen {
        /// Where to write the secret key, encrypted. Created readable by its
        /// owner only. Never inside the repository or a synchronised folder.
        #[arg(long, value_name = "FILE")]
        out_secret: PathBuf,
        /// Where to write the public key (hexadecimal key bundle).
        #[arg(long, value_name = "FILE")]
        out_public: PathBuf,
        /// Which key this is. A root key file is refused by `sign`, a release
        /// key file by `rotate` and `revoke`.
        #[arg(long, value_enum, default_value = "release")]
        role: KeyRole,
        /// Make a TEST key: its passphrase may come from standard input, its
        /// key derivation is light, and it never signs anything for mainnet.
        /// For automatic tests; never for a key users depend on.
        #[arg(long)]
        test_only: bool,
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
        /// Sequence number: higher than that of every manifest signed before
        /// for this network with this release key.
        #[arg(long, value_name = "N")]
        sequence: u64,
        /// Issue time in Unix seconds. Default: now.
        #[arg(long, value_name = "UNIX_SECONDS")]
        created: Option<u64>,
        /// How many days after its issue time the manifest is believed.
        /// Wallets refuse it afterwards and warn their users unless a newer
        /// manifest has reached them: re-issue before it runs out.
        #[arg(long, value_name = "1..90", default_value_t = 30,
              value_parser = clap::value_parser!(u32).range(1..=90))]
        lifetime_days: u32,
        /// Who may install the release when (manifest format 4). `default`:
        /// for a release that is not mandatory 1 % at once, 5 % after 1h,
        /// 10 % after 2h, 25 % after 4h, 50 % after 8h, everybody after 12h;
        /// for a mandatory release 5 % at once, 10 % after 15m, 25 % after
        /// 30m, 50 % after 1h, everybody after 2h. `immediate`: everybody at
        /// once. Or steps OFFSET=PERCENT separated by commas, offsets in
        /// s, m, h or d after --rollout-start, both strictly ascending, for
        /// example 0=1,1h=10,6h=100; a list that ends below 100 holds the
        /// rollout at that share.
        #[arg(
            long,
            value_name = "default|immediate|STEPS",
            default_value = "default",
            conflicts_with = "halt"
        )]
        rollout: String,
        /// When the step offsets count from, Unix seconds. Default: the
        /// issue time. A re-issue that continues a rollout keeps its start.
        #[arg(long, value_name = "UNIX_SECONDS", conflicts_with = "halt")]
        rollout_start: Option<u64>,
        /// Halt the rollout of this release: installations that have not
        /// installed it do not install it; those that run it keep it. Give
        /// the same version and files as the manifest it halts, and the next
        /// sequence number.
        #[arg(long)]
        halt: bool,
        /// Where to write the manifest. Never overwritten.
        #[arg(long, value_name = "FILE")]
        out: PathBuf,
        /// The release files. Either a file with its conventional name, or
        /// PLATFORM=FILE with PLATFORM one of windows-x64-setup,
        /// windows-x64-portable, linux-x64-deb, linux-x64-tar, hiveos-x64.
        #[arg(required = true, value_name = "ASSET")]
        assets: Vec<String>,
    },
    /// Sign a manifest with both signature components of the release key.
    ///
    /// Refuses a sequence number that is not above the last one this key
    /// signed for the manifest's network (the signing log).
    Sign {
        /// The encrypted secret key file of the release key; its passphrase
        /// is asked on the terminal. Or `-` to read the bare hexadecimal seed
        /// from standard input, for a key that is kept on an offline medium
        /// or device and never stored on this machine; then --log is needed.
        #[arg(long, value_name = "FILE|-")]
        secret: String,
        #[arg(long, value_name = "FILE")]
        manifest: PathBuf,
        /// Where to write the signature. Never overwritten.
        #[arg(long, value_name = "FILE")]
        out: PathBuf,
        /// The signing log. Default: <secret file>.signing-log.
        #[arg(long, value_name = "FILE")]
        log: Option<PathBuf>,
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
    /// Replace the release key: sign a key record with the root key.
    ///
    /// Wallets that see the record verify manifests with the new release key
    /// only, from then on; the release key before it is dead for them.
    /// Writes the record to --out and its signature to <out>.sig.
    Rotate {
        /// The encrypted secret key file of the root key, or `-` for the bare
        /// hexadecimal seed on standard input (then --log is needed).
        #[arg(long, value_name = "FILE|-")]
        root_secret: String,
        /// Epoch of the record: one above the last key record the root key
        /// signed; 1 for the first.
        #[arg(long, value_name = "N")]
        epoch: u64,
        /// Public key file of the new release key.
        #[arg(long, value_name = "FILE")]
        new_public: PathBuf,
        /// Where to write the key record. Never overwritten.
        #[arg(long, value_name = "FILE")]
        out: PathBuf,
        /// The signing log. Default: <root secret file>.signing-log.
        #[arg(long, value_name = "FILE")]
        log: Option<PathBuf>,
        /// Creation time in Unix seconds. Default: now.
        #[arg(long, value_name = "UNIX_SECONDS")]
        created: Option<u64>,
    },
    /// Revoke the release key without naming a new one.
    ///
    /// Wallets that see the record accept no update at all until a later
    /// `rotate` names a new release key. For the hours or days between
    /// learning that the release key is stolen and having a new one.
    Revoke {
        #[arg(long, value_name = "FILE|-")]
        root_secret: String,
        #[arg(long, value_name = "N")]
        epoch: u64,
        /// Where to write the key record. Never overwritten.
        #[arg(long, value_name = "FILE")]
        out: PathBuf,
        #[arg(long, value_name = "FILE")]
        log: Option<PathBuf>,
        #[arg(long, value_name = "UNIX_SECONDS")]
        created: Option<u64>,
    },
    /// Verify a key record against the root public key.
    VerifyKeyRecord {
        #[arg(long, value_name = "FILE")]
        root_public: PathBuf,
        #[arg(long, value_name = "FILE")]
        record: PathBuf,
        #[arg(long, value_name = "FILE")]
        sig: PathBuf,
        /// Also require the root public key to have this fingerprint.
        #[arg(long, value_name = "HEX")]
        expect_fingerprint: Option<String>,
    },
    /// Check a secret key file or a backup of it: ask for the passphrase,
    /// open the file, and compare the key with a public key file.
    ///
    /// Signs and verifies a test message with the key. Writes nothing.
    CheckKey {
        #[arg(long, value_name = "FILE")]
        secret: PathBuf,
        #[arg(long, value_name = "FILE")]
        public: PathBuf,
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
