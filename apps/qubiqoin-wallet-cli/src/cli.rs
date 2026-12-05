//! The command line of `qubiqoin-wallet-cli`.

use clap::{Args, Parser, Subcommand};
use std::path::PathBuf;

const AFTER_HELP: &str = "\
The wallet's password is asked for on the terminal. For automation it can be
given in the environment variable QUBIQOIN_WALLET_PASSWORD instead; that is
less safe: other programs of the same user can read a process's environment,
and it stays in a shell's history if it is set on the command line.

The recovery phrase is shown once, by `new`, and only on a terminal or in a
file only you can read (--phrase-out). It is never accepted as an argument or
from the environment.

Amounts are decimal QBQ with up to 8 fractional digits (1 qubit is
0.00000001 QBQ). Fee rates are QBQ per 1000 bytes.";

#[derive(Parser, Debug)]
#[command(
    name = "qubiqoin-wallet-cli",
    version,
    about = "QUBIQOIN command-line wallet",
    after_help = AFTER_HELP
)]
pub struct Cli {
    /// mainnet, testnet or devnet
    #[arg(
        long,
        global = true,
        default_value = "mainnet",
        env = "QUBIQOIN_NETWORK"
    )]
    pub network: String,
    /// The wallet file (default: wallet.qbq in the user's QUBIQOIN directory
    /// for the network)
    #[arg(long, global = true, env = "QUBIQOIN_WALLET")]
    pub wallet: Option<PathBuf>,
    /// Node API URL, repeatable (default: the network's API port on this
    /// computer)
    #[arg(long = "node", global = true)]
    pub nodes: Vec<String>,
    /// Verify the node as a light client does even if it is one node on this
    /// computer. Several nodes, or a node elsewhere, are always verified so
    #[arg(long, global = true)]
    pub light: bool,
    /// Do not contact a node (for a signing computer that is never online)
    #[arg(long, global = true)]
    pub offline: bool,
    /// Print the result as JSON
    #[arg(long, global = true)]
    pub json: bool,
    /// Let --out replace a file that exists. Without it a command never
    /// writes over a file; the wallet file and its header cache are never
    /// written over, with or without it
    #[arg(long, global = true)]
    pub overwrite: bool,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Args, Debug, Clone)]
pub struct Spend {
    /// Fee rate in QBQ per 1000 bytes (default: the node's estimate)
    #[arg(long)]
    pub fee_rate: Option<String>,
    /// The most the transaction may pay in fees, in QBQ (default: the
    /// wallet's ceiling of 1 QBQ)
    #[arg(long)]
    pub max_fee: Option<String>,
    /// The highest fee rate taken from a node's estimate, in QBQ per 1000
    /// bytes (default 0.00010000, ten times the default relay minimum). An
    /// estimate above it stops the command; --fee-rate is your own word
    /// and is not bounded by it
    #[arg(long)]
    pub max_fee_rate: Option<String>,
    /// Do not ask for confirmation
    #[arg(long)]
    pub yes: bool,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    /// Create a wallet. Shows the recovery phrase once: on the terminal, or
    /// in the file given by --phrase-out (never both)
    New {
        /// Write the recovery phrase to this new file, readable by you only,
        /// instead of showing it
        #[arg(long)]
        phrase_out: Option<PathBuf>,
        /// Unused addresses in a row the wallet looks ahead
        #[arg(long, default_value_t = 20)]
        gap_limit: u32,
        /// First height to scan (default: the node's current height)
        #[arg(long)]
        birthday: Option<u64>,
    },
    /// Restore a wallet from its recovery phrase (typed on the terminal, or
    /// read from --phrase-file)
    Restore {
        /// Read the recovery phrase from this file
        #[arg(long)]
        phrase_file: Option<PathBuf>,
        #[arg(long, default_value_t = 20)]
        gap_limit: u32,
        /// First height to scan (default 0: the whole chain)
        #[arg(long, default_value_t = 0)]
        birthday: u64,
    },
    /// A new receiving address
    Address {
        #[arg(long)]
        label: Option<String>,
    },
    /// The address mining rewards are credited to
    MiningAddress {
        /// Switch to the next mining key
        #[arg(long)]
        rotate: bool,
    },
    /// Synchronise and show the balance
    Balance,
    /// Synchronise with the node
    Sync,
    /// The wallet's transactions, newest first
    History {
        #[arg(long, default_value_t = 50)]
        limit: usize,
    },
    /// Pay an address or a Q-ID name (name.q)
    Send {
        /// An address or name.q
        to: String,
        /// Amount in QBQ
        amount: String,
        #[command(flatten)]
        spend: Spend,
        /// Go on although the Transaction Guard calls the payment dangerous
        #[arg(long)]
        allow_dangerous: bool,
    },
    /// Pay several addresses in one transaction
    SendMany {
        /// Payments written address=amount (an address or name.q, an amount
        /// in QBQ)
        #[arg(required = true)]
        payments: Vec<String>,
        #[command(flatten)]
        spend: Spend,
        /// Go on although the Transaction Guard calls a payment dangerous
        #[arg(long)]
        allow_dangerous: bool,
    },
    /// Replace an unconfirmed payment of this wallet by one with a higher
    /// fee
    BumpFee {
        txid: String,
        #[command(flatten)]
        spend: Spend,
    },
    /// The wallet's unspent outputs
    Utxos,
    /// Write an encrypted copy of the wallet to a new file
    Backup {
        destination: PathBuf,
        /// Give the copy a password of its own (asked for)
        #[arg(long)]
        new_password: bool,
    },
    /// Contracts by descriptor: multisig, time locks, inheritance, escrow
    Descriptor {
        #[command(subcommand)]
        command: DescriptorCommand,
    },
    /// Partially signed transactions
    Psqt {
        #[command(subcommand)]
        command: PsqtCommand,
    },
    /// Q-ID names
    Name {
        #[command(subcommand)]
        command: NameCommand,
    },
    /// Sign a login or ownership message with an address of the wallet
    SignMessage {
        /// The domain of the service that asks, for example example.com
        #[arg(long)]
        domain: String,
        /// The nonce the service issued (8 to 64 letters and digits)
        #[arg(long)]
        nonce: String,
        /// What you agree to, in one line
        #[arg(long, default_value = "")]
        statement: String,
        /// The address to sign with (default: the wallet's identity address)
        #[arg(long)]
        address: Option<String>,
        /// Seconds the signature stays valid
        #[arg(long, default_value_t = 600)]
        ttl: u64,
        /// Write the signed message (about 50,000 characters) to this file
        /// instead of printing it
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Verify a signed message (needs no wallet)
    VerifyMessage {
        /// The signed message (Base64), or @file
        message: String,
        #[arg(long)]
        domain: String,
        #[arg(long)]
        nonce: String,
    },
    /// The wallet, the node and how far the node's answers are verified
    Info,
}

#[derive(Subcommand, Debug)]
pub enum DescriptorCommand {
    /// A fresh key of this wallet for a contract: give its id to the others
    Key,
    /// Compose the descriptor of a k-of-n multisignature from key ids
    Multi {
        /// Signatures needed
        k: u8,
        /// Key ids (64 hexadecimal characters each), in any order
        keys: Vec<String>,
    },
    /// Add a contract to the wallet
    Import {
        descriptor: String,
        #[arg(long, default_value = "")]
        label: String,
        /// Height from which the contract may already hold coins
        #[arg(long)]
        scan_from: Option<u64>,
        /// Confirm that the descriptor is backed up outside the wallet (the
        /// wallet pays into a contract only then)
        #[arg(long)]
        backed_up: bool,
    },
    /// The descriptor of a contract of the wallet, by its address
    Export { address: String },
    /// The contracts the wallet knows
    List,
}

#[derive(Subcommand, Debug)]
pub enum PsqtCommand {
    /// Build an unsigned transaction: a payment from the wallet's coins
    /// (--to and --amount), or the spend of a contract output (--spend and
    /// --to)
    Create {
        #[arg(long)]
        to: String,
        #[arg(long)]
        amount: Option<String>,
        /// A contract output to spend, as txid:index
        #[arg(long)]
        spend: Option<String>,
        /// The branch of the contract's policy to spend through
        #[arg(long, default_value_t = 0)]
        branch: u8,
        #[arg(long)]
        fee_rate: Option<String>,
        /// Write the PSQT to this file instead of printing it
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Show what a PSQT does and what it means for this wallet
    Inspect { file: PathBuf },
    /// Sign every input this wallet holds a needed key for
    Sign {
        file: PathBuf,
        /// Write the result to this file (default: back to the same file)
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long)]
        yes: bool,
    },
    /// Merge the signatures of several copies of the same PSQT
    Combine {
        files: Vec<PathBuf>,
        #[arg(long)]
        out: PathBuf,
    },
    /// Check a completely signed PSQT with the consensus code and write the
    /// transaction as hexadecimal text
    Finalize {
        file: PathBuf,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Check a completely signed PSQT and hand the transaction to the node
    Broadcast { file: PathBuf },
}

#[derive(Subcommand, Debug)]
pub enum NameCommand {
    /// Publish the pre-commitment of a name (the first of two steps)
    Commit {
        name: String,
        /// The address the name will resolve to (default: the owner's).
        /// The pre-commitment fixes it; change it later with `name update`
        #[arg(long)]
        target: Option<String>,
        #[command(flatten)]
        spend: Spend,
    },
    /// Register a name whose pre-commitment is old enough
    Register {
        name: String,
        /// The address the name resolves to (default: the owner's)
        #[arg(long)]
        target: Option<String>,
        #[command(flatten)]
        spend: Spend,
    },
    /// Change the address a name resolves to
    Update {
        name: String,
        #[arg(long)]
        target: String,
        #[command(flatten)]
        spend: Spend,
    },
    /// Hand a name to the owner of an address
    Transfer {
        name: String,
        address: String,
        #[command(flatten)]
        spend: Spend,
    },
    /// Extend a name by one period
    Renew {
        name: String,
        #[command(flatten)]
        spend: Spend,
    },
    /// The names of the wallet and its open pre-commitments
    List,
    /// What a name resolves to, and how far that was verified
    Resolve { name: String },
    /// Offer a name for sale: a PSQT that whoever pays the price can complete
    Offer {
        name: String,
        /// Price in QBQ
        price: String,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Buy a name from a sale offer
    Accept {
        file: PathBuf,
        /// The most to pay, in QBQ
        #[arg(long)]
        max_price: String,
        #[arg(long)]
        target: Option<String>,
        #[command(flatten)]
        spend: Spend,
    },
}
