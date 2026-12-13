//! The connection between a QUBIQOIN wallet and one or several nodes.
//!
//! `qubiqoin-wallet-core` does no network I/O: it asks a
//! [`qubiqoin_wallet_core::ChainSource`] for headers, filters, blocks and a
//! few lookups. This crate is that source over the REST API of
//! `qubiqoind` (`docs/spec/api.md` section 2), and it does not believe the
//! node.
//!
//! # What to use
//!
//! ```no_run
//! use qubiqoin_client::{Mode, NodeSource, NodeSourceOptions};
//! use qubiqoin_core::Network;
//!
//! // The wallet's own node on this computer:
//! let source = NodeSource::local(Network::Devnet, "http://127.0.0.1:42334")?;
//! // or nodes that are not trusted:
//! // let source = NodeSource::remote(Network::Devnet, &urls)?;
//!
//! // 1. Move the verified chain to the nodes' best chain.
//! let status = source.refresh()?;
//! println!("verified tip {} ({} of {} nodes agree)",
//!     status.tip.height, status.agreeing, status.nodes.len());
//! // 2. Hand the source to the wallet: `wallet.sync(&source)`,
//! //    `wallet.finalize_psqt(.., &source, ..)`, `wallet.broadcast(.., &source)`.
//! # Ok::<(), qubiqoin_client::ClientError>(())
//! ```
//!
//! * [`NodeSource`]: the verified chain source. `Send + Sync`. Implements
//!   `ChainSource`. **Its chain moves only in [`NodeSource::refresh`]**
//!   (`ChainSource::tip` asks nobody), so a wallet that synchronised stays
//!   synchronised while it signs for several seconds.
//!   [`NodeSource::sync_wallet`] does both steps.
//! * [`Mode`]: [`Mode::LocalFullNode`] or [`Mode::RemoteLight`], for the
//!   wallet to show. [`NodeSource::verification_of`] says how far each kind
//!   of answer is verified in the mode; [`NodeSource::utxo_verified`] and
//!   [`NodeSource::resolve_name`] return the [`Verification`] level of the
//!   particular answer.
//! * [`SyncStatus`], [`NodeStatus`], [`NodeOutcome`]: how many nodes agree
//!   with the verified tip, and which were dropped and why.
//! * [`NodeClient`]: the plain REST client for one node, with typed
//!   answers and no verification. Use it for what a wallet shows as "the
//!   node says" (mining account, mempool, node information).
//! * [`HttpSource`]: `qubiqoin-light`'s `Source` over one node, for code
//!   that drives a `LightClient` itself.
//! * [`amount`]: exact parsing and printing of decimal QBQ.
//! * [`private_file`]: files only their owner can read (a daemon's
//!   authentication cookie, a recovery phrase written to a file).
//!
//! # What is verified, and what stays trusted
//!
//! The client computes the genesis block itself from the network
//! parameters. From there:
//!
//! | Answer | Check | Level | What stays trusted |
//! |---|---|---|---|
//! | header | every header from genesis: linkage, timestamp, difficulty (section 8.4), KryptoHash proof of work, header MMR root (`qubiqoin-light`, the node's own `check_header`) | [`Verification::HeaderVerified`] | that the heaviest chain shown is the heaviest that exists; that the block's contents are valid (the proof of work vouches for that) |
//! | compact filter | hashes to the verified header's `filter_hash`, decodes strictly | [`Verification::FilterVerified`] | that the filter lists the right elements (a consensus rule full nodes check) |
//! | block | same header; body hashes to `tx_root`, `witness_root`, `share_root` | [`Verification::BlockVerified`] | that the block is valid: no signature, input or reward is checked |
//! | payouts | at most 64, hash to `payout_digest` | [`Verification::PayoutsVerified`] | that the amounts follow the reward rule |
//! | unspent output | the output is created in a verified block (its transaction hashes to the outpoint's id and is in the block; a reward is in the committed payout list); all usable nodes say it is unspent | [`Verification::InclusionProven`] | **that it is unspent**: headers commit to no set of unspent outputs (`consensus-v1.md` section 9.6) |
//! | name record | the record's transaction is in a verified block; every committed filter from there to the tip was examined and every matching block applied | [`Verification::Name`] with the light client's level | operations hidden by a wrongly built filter; validity of the operations |
//! | fee estimate, mining account, mempool, address index | none possible | [`Verification::Claim`] | the node |
//!
//! In [`Mode::LocalFullNode`] the same checks run, and the answers that
//! headers do not commit to (unspent outputs, name records, fees) are
//! reported as [`Verification::OwnNode`]: validated state of a node the
//! user runs, on this computer. That mode is refused for anything but one
//! node on a loopback address.
//!
//! A node that serves data failing a check is **dropped**: it is not asked
//! again for the life of the `NodeSource`, and with several nodes the next
//! one is asked. One honest node is enough for verified data to be right.
//! What verification cannot give is completeness: a single node can show
//! an old chain or withhold a transaction. Several independent nodes are
//! the defence, and [`SyncStatus::agreeing`] says how many agreed on the
//! tip.
//!
//! Two deliberate details:
//!
//! * A node whose headers fail verification is dropped at once, unless the
//!   tip it reports changed while its headers were being read: a node that
//!   reorganises between two requests serves a batch that does not link,
//!   and that cannot be told from a forged batch. Such a node is asked once
//!   more, and must then pass (its headers verify, or, if its tip is on the
//!   verified chain by then, it serves the headers below that tip exactly
//!   as verified). Nothing from a failed run is ever kept.
//! * Blocks are fetched by hash, and a filter or payout list that belongs
//!   to another block than the verified one at its height counts as
//!   unavailable (the node is on another branch at that moment), not as a
//!   lie. Data for the right block that fails its check is a fault.
//!
//! # Limits
//!
//! Every request has a connect and a total timeout; every answer is read
//! up to a fixed size for its kind and refused beyond it; redirects are
//! not followed; system proxies are ignored. A malformed answer is an
//! error, never a panic. Text from a node is shortened and stripped of
//! control characters before it appears in an error.

#![forbid(unsafe_code)]

pub mod amount;
pub mod change;
pub mod error;
pub mod express;
pub mod http;
pub mod light_source;
pub mod private_file;
pub mod source;

pub use error::{ClientError, Result};
pub use http::{
    AddressSummary, AddressTx, BlockSummary, BlockTxSummary, ClientOptions, FeeInfo, FilterEntry,
    HeaderRecord, MempoolSummary, MempoolTx, MinerAccount, NameAnswer, NameHistoryEntry,
    NameStatus, NodeClient, NodeInfo, Page, PayoutInfo, TxInfo, TxInputInfo, TxOutputInfo,
    TxStatus, UtxoInfo, outpoint_from_text, outpoint_to_text,
};
pub use light_source::HttpSource;
pub use source::{
    Answer, Mode, NodeOutcome, NodeSource, NodeSourceOptions, NodeStatus, ResolvedName, SyncStatus,
    Verification, Verified,
};

// The types of the other crates that appear in this crate's API.
pub use qubiqoin_light::{NameLevel, ResolveMode};
pub use qubiqoin_wallet_core::chain::PrivacyReducing;
pub use qubiqoin_wallet_core::{ChainSource, ChainTip, FeeEstimate, NameInfo, SourceError};
