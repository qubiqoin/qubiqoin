//! A blocking HTTP client for the REST API of one node
//! (`docs/spec/api.md` section 2).
//!
//! Everything a node sends is untrusted input:
//!
//! * every request has a connect timeout and a total timeout;
//! * every answer is read up to a fixed size for its kind and refused
//!   beyond it, before it is parsed;
//! * redirects are never followed (a node has no reason to redirect, and a
//!   redirect could point the wallet at another host);
//! * the system proxy configuration is ignored: the wallet talks to the node
//!   it was given and to nothing in between that it was not told about;
//! * every field is checked for its documented shape, and a malformed
//!   answer is an error, never a panic.
//!
//! This layer verifies nothing against the chain: its results are what one
//! node said. Verification is the job of [`crate::NodeSource`].

use crate::error::{ClientError, Result, clean_text};
use qubiqoin_core::address::Address;
use qubiqoin_core::mmr::MmrProof;
use qubiqoin_core::reward::Payout;
use qubiqoin_core::tx::OutPoint;
use qubiqoin_core::types::{BlockHeader, HEADER_LEN};
use qubiqoin_core::{Hash32, Network};
use qubiqoin_light::FlyProof;
use qubiqoin_wallet_core::chain::PrivacyReducing;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::io::Read;
use std::time::Duration;

/// Headers per request the node serves at most.
pub const MAX_HEADERS: u32 = 2000;
/// Filters per request the node serves at most.
pub const MAX_FILTERS: u32 = 500;

const KIB: u64 = 1024;
const MIB: u64 = 1024 * 1024;
/// Small JSON objects (info, fee, one name, one output).
const LIMIT_SMALL: u64 = 256 * KIB;
/// 2000 headers in hex are 1.2 MB.
const LIMIT_HEADERS: u64 = 4 * MIB;
/// The light client's bound for a batch of filters.
const LIMIT_FILTERS: u64 = 64 * MIB;
/// A block is at most 4 MiB.
const LIMIT_RAW_BLOCK: u64 = 4 * MIB + 4 * KIB;
/// A block summary lists every transaction of a block.
const LIMIT_BLOCK_JSON: u64 = 32 * MIB;
/// A transaction is at most 1 MiB, twice that in hex.
const LIMIT_TX: u64 = 2 * MIB + 64 * KIB;
/// A page of an address listing or the mempool summary.
const LIMIT_PAGE: u64 = 4 * MIB;
/// A sampled proof: up to 200 samples and about 100 recent headers.
const LIMIT_PROOF: u64 = 8 * MIB;

/// How a [`NodeClient`] behaves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientOptions {
    /// Time allowed to open the connection.
    pub connect_timeout: Duration,
    /// Time allowed for one whole request, answer included.
    pub timeout: Duration,
    /// Sent as `User-Agent`.
    pub user_agent: String,
}

impl Default for ClientOptions {
    fn default() -> Self {
        Self {
            connect_timeout: Duration::from_secs(5),
            timeout: Duration::from_secs(30),
            user_agent: concat!("qubiqoin-client/", env!("CARGO_PKG_VERSION")).to_string(),
        }
    }
}

/// `GET /v1/info`.
#[derive(Clone, Debug, PartialEq)]
pub struct NodeInfo {
    pub network: Network,
    pub chain_id: String,
    pub version: String,
    pub capabilities: Vec<String>,
    pub height: u64,
    pub tip: Hash32,
    pub genesis: Hash32,
    pub median_time: u64,
    pub difficulty: u128,
    /// Estimate, hashes per second.
    pub hashrate: f64,
    /// Average of the last blocks, seconds.
    pub block_time_avg: f64,
    pub peers: u64,
    pub mempool_count: u64,
    pub mempool_bytes: u64,
    pub pool: u64,
    pub issued: u64,
    pub subsidy: u64,
    pub qid_open_height: u64,
    pub synced: bool,
    pub best_peer_height: u64,
}

impl NodeInfo {
    /// Whether the node keeps the address, name-history and rich-list
    /// indexes.
    pub fn is_archive(&self) -> bool {
        self.capabilities.iter().any(|c| c == "archive")
    }
}

/// `GET /v1/header/{height|hash}`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeaderRecord {
    pub header: BlockHeader,
    pub hash: Hash32,
    /// Total work of the chain up to this block, as the node states it.
    pub work: u128,
}

/// One entry of `GET /v1/filters`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilterEntry {
    pub height: u64,
    pub block_hash: Hash32,
    pub filter: Vec<u8>,
}

/// One transaction of a block summary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockTxSummary {
    pub txid: Hash32,
    pub fee: Option<u64>,
    pub size: u64,
    pub inputs: u64,
    pub outputs: u64,
}

/// One reward payout of a block summary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PayoutInfo {
    pub index: u32,
    pub address: Address,
    pub value: u64,
    pub outpoint: OutPoint,
}

/// `GET /v1/block/{height|hash}`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockSummary {
    pub header: BlockHeader,
    pub hash: Hash32,
    pub work: u128,
    pub size: u64,
    /// Zero for a block that is not on the node's main chain.
    pub confirmations: u64,
    pub shares: u64,
    pub share_miners: u64,
    pub txs: Vec<BlockTxSummary>,
    /// Empty for a block that is not on the node's main chain.
    pub payouts: Vec<PayoutInfo>,
    pub fees: Option<u64>,
    pub subsidy: u64,
    pub pool_after: Option<u64>,
}

impl BlockSummary {
    /// The payouts as consensus defines them, in the order of the block's
    /// `payout_digest`.
    pub fn payout_list(&self) -> Vec<Payout> {
        self.payouts
            .iter()
            .map(|p| Payout {
                owner: p.address.commitment,
                value: p.value,
            })
            .collect()
    }
}

/// Where a transaction is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TxStatus {
    Mempool,
    Confirmed,
}

/// One input of `GET /v1/tx/{txid}`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TxInputInfo {
    pub outpoint: OutPoint,
    pub value: Option<u64>,
    pub address: Option<String>,
    pub kind: Option<String>,
    pub reward: Option<bool>,
    pub branch: u8,
    pub signers: u64,
}

/// One output of `GET /v1/tx/{txid}` or an unspent output.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TxOutputInfo {
    pub index: u32,
    /// `pay`, `data`, `name_commit` or `name`.
    pub kind: String,
    pub value: u64,
    pub address: Option<String>,
    pub spent_by: Option<Hash32>,
    /// Text that came from a transaction: data, never markup.
    pub name: Option<String>,
    pub op: Option<String>,
    pub target: Option<String>,
    pub data: Option<Vec<u8>>,
}

/// `GET /v1/tx/{txid}`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TxInfo {
    pub txid: Hash32,
    pub wtxid: Hash32,
    pub size: u64,
    pub fee: Option<u64>,
    pub status: TxStatus,
    pub height: Option<u64>,
    pub block: Option<Hash32>,
    pub confirmations: u64,
    pub inputs: Vec<TxInputInfo>,
    pub outputs: Vec<TxOutputInfo>,
}

/// `GET /v1/utxo/{txid}/{index}`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UtxoInfo {
    pub outpoint: OutPoint,
    pub output: TxOutputInfo,
    /// Height of the block that created the output.
    pub height: u64,
    pub confirmations: u64,
    /// A reward payout.
    pub reward: bool,
    pub spendable_height: u64,
}

/// `GET /v1/fee`: rates in qubit per 1000 bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FeeInfo {
    pub min_relay: u64,
    pub next: u64,
    pub six: u64,
    pub day: u64,
    /// The smallest payment output the node relays, if it says.
    pub dust_threshold: Option<u64>,
}

/// The state of a name as a node reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameStatus {
    Available,
    Active,
    Grace,
    OpeningSoon,
}

/// `GET /v1/name/{name}`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameAnswer {
    pub name: String,
    pub state: NameStatus,
    pub owner: Option<Address>,
    pub target: Option<Address>,
    pub outpoint: Option<OutPoint>,
    pub registered: Option<u64>,
    pub expiry: Option<u64>,
    pub fee_to_register: u64,
}

/// One operation of `GET /v1/name/{name}/history`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameHistoryEntry {
    pub height: u64,
    pub txid: Hash32,
    /// `0` REGISTER, `1` UPDATE, `2` RENEW.
    pub op: u8,
    pub owner: Address,
    pub target: Address,
}

/// `GET /v1/miner/{address}`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MinerAccount {
    pub address: String,
    /// Credits not paid out yet, in qubit.
    pub unpaid: u64,
    /// Height of the first credit since the last payout.
    pub since: Option<u64>,
    pub next_payout_height: Option<u64>,
    pub recent_shares: u64,
    pub recent_blocks: u64,
    pub estimated_share_ppm: u64,
}

/// `GET /v1/address/{address}` (archive node).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddressSummary {
    pub address: String,
    pub commitment: Hash32,
    pub confirmed: u64,
    pub immature: u64,
    /// Net of pending transactions; can be negative.
    pub unconfirmed: i64,
    pub utxo_count: u64,
    pub tx_count: u64,
    pub first_seen_height: Option<u64>,
    pub names: u64,
}

/// One entry of `GET /v1/address/{address}/txs` (archive node).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddressTx {
    pub height: u64,
    pub txid: Hash32,
    pub received: u64,
    pub sent: u64,
    /// True for a reward payout (the id is then a payout id, not a
    /// transaction id).
    pub reward: bool,
    pub confirmations: u64,
}

/// One page of a listing with the cursor of the next page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next: Option<String>,
}

/// One entry of `GET /v1/mempool`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MempoolTx {
    pub txid: Hash32,
    pub fee: u64,
    pub size: u64,
    pub fee_per_kb: u64,
}

/// `GET /v1/mempool`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MempoolSummary {
    pub count: u64,
    pub bytes: u64,
    pub txs: Vec<MempoolTx>,
}

/// `GET /v1/mmrproof`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MmrProofAnswer {
    pub height: u64,
    pub tip: u64,
    pub proof: MmrProof,
}

/// A client for the REST API of one node. Cheap to clone; safe to share
/// between threads.
#[derive(Clone)]
pub struct NodeClient {
    base: reqwest::Url,
    http: reqwest::blocking::Client,
    loopback: bool,
}

impl core::fmt::Debug for NodeClient {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("NodeClient")
            .field("url", &self.url())
            .field("loopback", &self.loopback)
            .finish()
    }
}

// ---- Wire helpers: every field of an answer goes through one of these ----

pub(crate) fn hash_from_hex(s: &str) -> Result<Hash32> {
    if s.len() != 64 {
        return Err(ClientError::invalid("a hash is 64 hexadecimal characters"));
    }
    hex::decode(s)
        .ok()
        .and_then(|v| Hash32::try_from(v).ok())
        .ok_or_else(|| ClientError::invalid("a hash is 64 hexadecimal characters"))
}

/// `txid:index`, one text per outpoint.
pub fn outpoint_from_text(s: &str) -> Result<OutPoint> {
    let bad = || ClientError::invalid("an outpoint is written txid:index");
    let (txid, index) = s.split_once(':').ok_or_else(bad)?;
    if index.is_empty() || index.len() > 10 || !index.bytes().all(|b| b.is_ascii_digit()) {
        return Err(bad());
    }
    Ok(OutPoint {
        txid: hash_from_hex(txid)?,
        index: index.parse().map_err(|_| bad())?,
    })
}

/// The text form of an outpoint: `txid:index`.
pub fn outpoint_to_text(o: &OutPoint) -> String {
    format!("{}:{}", hex::encode(o.txid), o.index)
}

fn u128_from_text(s: &str) -> Result<u128> {
    if s.is_empty() || s.len() > 39 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ClientError::invalid("expected a decimal number"));
    }
    s.parse()
        .map_err(|_| ClientError::invalid("expected a decimal number"))
}

fn hex_bytes(s: &str, max: usize) -> Result<Vec<u8>> {
    if s.len() > max.saturating_mul(2) {
        return Err(ClientError::invalid("a hexadecimal field is too long"));
    }
    hex::decode(s).map_err(|_| ClientError::invalid("a field is not hexadecimal"))
}

/// The node writes a header's `nonce` as a decimal string (it can exceed
/// 2^53, which many JSON readers cannot hold); nodes before that wrote a
/// number. Both are read: a string is turned into the number the header
/// type expects. Anything else is left for the strict parser to refuse.
fn nonce_to_number(header: &mut serde_json::Value) {
    let Some(n) = header.get_mut("nonce") else {
        return;
    };
    let parsed = match n.as_str() {
        Some(s) if !s.is_empty() && s.len() <= 20 && s.bytes().all(|b| b.is_ascii_digit()) => {
            s.parse::<u64>().ok()
        }
        _ => None,
    };
    if let Some(x) = parsed {
        *n = serde_json::Value::from(x);
    }
}

/// [`nonce_to_number`] for every header of a sampled proof.
fn flyclient_nonces(v: &mut serde_json::Value) {
    if let Some(tip) = v.get_mut("tip") {
        nonce_to_number(tip);
    }
    if let Some(recent) = v.get_mut("recent").and_then(|r| r.as_array_mut()) {
        recent.iter_mut().for_each(nonce_to_number);
    }
    if let Some(samples) = v.get_mut("samples").and_then(|s| s.as_array_mut()) {
        for s in samples {
            if let Some(h) = s.get_mut("header") {
                nonce_to_number(h);
            }
        }
    }
}

fn name_status(s: &str) -> Result<NameStatus> {
    Ok(match s {
        "available" => NameStatus::Available,
        "active" => NameStatus::Active,
        "grace" => NameStatus::Grace,
        "opening_soon" => NameStatus::OpeningSoon,
        _ => return Err(ClientError::invalid("unknown name state")),
    })
}

fn is_loopback_host(url: &reqwest::Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    // An IPv6 host is written in brackets.
    let bare = host
        .strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .unwrap_or(host);
    bare.parse::<std::net::IpAddr>()
        .is_ok_and(|ip| ip.is_loopback())
}

// ---- Raw answer shapes ----

#[derive(Deserialize)]
struct RawMempoolCount {
    count: u64,
    bytes: u64,
}

#[derive(Deserialize)]
struct RawInfo {
    network: String,
    chain_id: String,
    version: String,
    capabilities: Vec<String>,
    height: u64,
    tip: String,
    genesis: String,
    median_time: u64,
    difficulty: String,
    #[serde(default)]
    hashrate: f64,
    /// `null` on a chain too short to have one.
    #[serde(default)]
    block_time_avg: Option<f64>,
    peers: u64,
    mempool: RawMempoolCount,
    pool: u64,
    issued: u64,
    subsidy: u64,
    qid_open_height: u64,
    synced: bool,
    best_peer_height: u64,
}

#[derive(Deserialize)]
struct RawHeaders {
    headers: Vec<String>,
}

#[derive(Deserialize)]
struct RawHeaderRecord {
    #[serde(flatten)]
    header: BlockHeader,
    hash: String,
    work: String,
}

#[derive(Deserialize)]
struct RawFilter {
    height: u64,
    hash: String,
    filter: String,
}

#[derive(Deserialize)]
struct RawFilters {
    filters: Vec<RawFilter>,
}

#[derive(Deserialize)]
struct RawBlockTx {
    txid: String,
    fee: Option<u64>,
    size: u64,
    inputs: u64,
    outputs: u64,
}

#[derive(Deserialize)]
struct RawPayout {
    index: u32,
    address: String,
    value: u64,
    outpoint: String,
}

#[derive(Deserialize)]
struct RawBlock {
    #[serde(flatten)]
    header: BlockHeader,
    hash: String,
    work: String,
    size: u64,
    confirmations: u64,
    shares: u64,
    share_miners: u64,
    txs: Vec<RawBlockTx>,
    payouts: Vec<RawPayout>,
    fees: Option<u64>,
    subsidy: u64,
    pool_after: Option<u64>,
}

#[derive(Deserialize)]
struct RawTxInput {
    txid: String,
    index: u32,
    value: Option<u64>,
    address: Option<String>,
    kind: Option<String>,
    reward: Option<bool>,
    branch: u8,
    signers: u64,
}

// Unspent-output listings can omit spent_by. For an unconfirmed payment
// we need the transaction endpoint to explicitly report a spender or null.
fn reported_spender<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(d).map(Some)
}

#[derive(Deserialize)]
struct RawOutput {
    index: u32,
    kind: String,
    value: u64,
    address: Option<String>,
    #[serde(default, deserialize_with = "reported_spender")]
    spent_by: Option<Option<String>>,
    name: Option<String>,
    op: Option<String>,
    target: Option<String>,
    data: Option<String>,
}

#[derive(Deserialize)]
struct RawTx {
    txid: String,
    wtxid: String,
    size: u64,
    fee: Option<u64>,
    status: String,
    height: Option<u64>,
    block: Option<String>,
    confirmations: u64,
    inputs: Vec<RawTxInput>,
    outputs: Vec<RawOutput>,
}

#[derive(Deserialize)]
struct RawRawTx {
    hex: String,
}

#[derive(Deserialize)]
struct RawUtxo {
    #[serde(flatten)]
    output: RawOutput,
    txid: String,
    height: u64,
    confirmations: u64,
    reward: bool,
    spendable_height: u64,
}

#[derive(Deserialize)]
struct RawEstimates {
    next: u64,
    six: u64,
    day: u64,
}

#[derive(Deserialize)]
struct RawFee {
    min_relay: u64,
    estimates: RawEstimates,
    dust_threshold: Option<u64>,
}

#[derive(Deserialize)]
struct RawName {
    name: String,
    state: String,
    owner: Option<String>,
    target: Option<String>,
    outpoint: Option<String>,
    registered: Option<u64>,
    expiry: Option<u64>,
    fee_to_register: u64,
}

#[derive(Deserialize)]
struct RawNameEvent {
    height: u64,
    txid: String,
    op: String,
    owner: String,
    target: String,
}

#[derive(Deserialize)]
struct RawNameHistory {
    history: Vec<RawNameEvent>,
}

#[derive(Deserialize)]
struct RawMiner {
    address: String,
    unpaid: u64,
    since: Option<u64>,
    next_payout_height: Option<u64>,
    recent_shares: u64,
    recent_blocks: u64,
    estimated_share_ppm: u64,
}

#[derive(Deserialize)]
struct RawBalance {
    confirmed: u64,
    immature: u64,
    unconfirmed: i64,
}

#[derive(Deserialize)]
struct RawAddress {
    address: String,
    commitment: String,
    balance: RawBalance,
    utxo_count: u64,
    tx_count: u64,
    first_seen_height: Option<u64>,
    names: u64,
}

#[derive(Deserialize)]
struct RawAddressUtxos {
    utxos: Vec<RawUtxo>,
    next: Option<String>,
}

#[derive(Deserialize)]
struct RawAddressTx {
    height: u64,
    txid: String,
    received: u64,
    sent: u64,
    kind: String,
    confirmations: u64,
}

#[derive(Deserialize)]
struct RawAddressTxs {
    txs: Vec<RawAddressTx>,
    next: Option<String>,
}

#[derive(Deserialize)]
struct RawMempoolTx {
    txid: String,
    fee: u64,
    size: u64,
    fee_per_kb: u64,
}

#[derive(Deserialize)]
struct RawMempool {
    count: u64,
    bytes: u64,
    txs: Vec<RawMempoolTx>,
}

#[derive(Deserialize)]
struct RawSubmit {
    txid: String,
}

#[derive(Deserialize)]
struct RawMmrProof {
    height: u64,
    tip: u64,
    proof: MmrProof,
}

#[derive(Deserialize)]
struct RawErrorBody {
    error: RawError,
}

#[derive(Deserialize)]
struct RawError {
    #[serde(default)]
    code: String,
    #[serde(default)]
    message: String,
}

fn convert_output(o: RawOutput) -> Result<TxOutputInfo> {
    Ok(TxOutputInfo {
        index: o.index,
        kind: clean_text(&o.kind),
        value: o.value,
        address: o.address.as_deref().map(clean_text),
        spent_by: o
            .spent_by
            .flatten()
            .as_deref()
            .map(hash_from_hex)
            .transpose()?,
        name: o.name.as_deref().map(clean_text),
        op: o.op.as_deref().map(clean_text),
        target: o.target.as_deref().map(clean_text),
        data: o.data.as_deref().map(|d| hex_bytes(d, 80)).transpose()?,
    })
}

fn convert_utxo(u: RawUtxo) -> Result<UtxoInfo> {
    let txid = hash_from_hex(&u.txid)?;
    let output = convert_output(u.output)?;
    Ok(UtxoInfo {
        outpoint: OutPoint {
            txid,
            index: output.index,
        },
        output,
        height: u.height,
        confirmations: u.confirmations,
        reward: u.reward,
        spendable_height: u.spendable_height,
    })
}

/// The path segment of a block named by its height.
fn by_height(height: u64) -> String {
    height.to_string()
}

fn scan_backoff(path: &str, status: u16, attempts: u8, after: Option<&str>) -> Option<Duration> {
    if attempts >= 2
        || !matches!(status, 429 | 503)
        || !(path.starts_with("v1/filters?") || path.starts_with("v1/headers?"))
    {
        return None;
    }
    let seconds = match after {
        Some(value) => value.parse::<u64>().ok()?.max(1),
        None => 1 << attempts,
    };
    (seconds <= 10).then(|| Duration::from_secs(seconds))
}

impl NodeClient {
    /// A client for the node at `url` (`http://127.0.0.1:40334`,
    /// `https://node.example.org`), with the default options.
    pub fn new(url: &str) -> Result<Self> {
        Self::with_options(url, &ClientOptions::default())
    }

    /// A client for the node at `url`. Refused: a scheme other than `http`
    /// or `https`, a URL without a host, credentials in the URL, a query or
    /// a fragment.
    pub fn with_options(url: &str, options: &ClientOptions) -> Result<Self> {
        let bad = |m: &str| ClientError::Config(format!("node URL: {m}"));
        let mut base = reqwest::Url::parse(url.trim()).map_err(|_| bad("not a URL"))?;
        if !matches!(base.scheme(), "http" | "https") {
            return Err(bad("the scheme must be http or https"));
        }
        if base.host().is_none() {
            return Err(bad("there is no host"));
        }
        if !base.username().is_empty() || base.password().is_some() {
            return Err(bad("credentials in the URL are not accepted"));
        }
        if base.query().is_some() || base.fragment().is_some() {
            return Err(bad("a query or a fragment is not accepted"));
        }
        // A base path always ends with a slash, so that joins append to it.
        if !base.path().ends_with('/') {
            let path = format!("{}/", base.path());
            base.set_path(&path);
        }
        let loopback = is_loopback_host(&base);
        let http = reqwest::blocking::Client::builder()
            .connect_timeout(options.connect_timeout)
            .timeout(options.timeout)
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .user_agent(options.user_agent.clone())
            .build()
            .map_err(|e| ClientError::Config(format!("HTTP client: {e}")))?;
        Ok(Self {
            base,
            http,
            loopback,
        })
    }

    /// The address of the node, without a trailing slash.
    pub fn url(&self) -> String {
        self.base.as_str().trim_end_matches('/').to_string()
    }

    /// Whether the node's address is this computer (`127.0.0.0/8`, `::1` or
    /// `localhost`).
    pub fn is_loopback(&self) -> bool {
        self.loopback
    }

    fn endpoint(&self, path: &str) -> Result<reqwest::Url> {
        self.base
            .join(path.trim_start_matches('/'))
            .map_err(|_| ClientError::Config("request path".into()))
    }

    /// Reads an answer up to `limit` bytes. Returns the status and the body.
    fn read(resp: reqwest::blocking::Response, limit: u64) -> Result<(u16, Vec<u8>)> {
        let status = resp.status().as_u16();
        if resp.content_length().is_some_and(|n| n > limit) {
            return Err(ClientError::TooLarge { limit });
        }
        let mut body = Vec::new();
        resp.take(limit.saturating_add(1))
            .read_to_end(&mut body)
            .map_err(|e| ClientError::unavailable(format!("reading the answer: {e}")))?;
        if body.len() as u64 > limit {
            return Err(ClientError::TooLarge { limit });
        }
        Ok((status, body))
    }

    fn transport(e: reqwest::Error) -> ClientError {
        // The text of a transport error can contain the URL; it never
        // contains anything secret, because no request does.
        let kind = if e.is_timeout() {
            "timed out"
        } else if e.is_connect() {
            "cannot connect"
        } else {
            "request failed"
        };
        ClientError::unavailable(kind)
    }

    /// The error a non-success status stands for.
    fn status_error(status: u16, body: &[u8]) -> ClientError {
        let (code, message) = match serde_json::from_slice::<RawErrorBody>(body) {
            Ok(b) => (clean_text(&b.error.code), clean_text(&b.error.message)),
            Err(_) => (String::new(), String::new()),
        };
        match status {
            501 => ClientError::NotAvailable,
            300..=399 => ClientError::invalid("the node answered with a redirect"),
            408 | 429 | 502 | 503 | 504 => {
                ClientError::unavailable(format!("the node answered {status} {code}"))
            }
            _ => ClientError::Http {
                status,
                code,
                message,
            },
        }
    }

    /// `GET path`: the body of a 200 answer, `None` for 404.
    fn get_bytes(&self, path: &str, limit: u64) -> Result<Option<Vec<u8>>> {
        let mut attempts = 0;
        loop {
            let resp = self
                .http
                .get(self.endpoint(path)?)
                .send()
                .map_err(Self::transport)?;
            let retry_after = resp
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned);
            let (status, body) = Self::read(resp, limit)?;
            // A first scan can outlast the public node's burst allowance.
            // Retry only idempotent bulk reads. Never replay a submission.
            if let Some(wait) = scan_backoff(path, status, attempts, retry_after.as_deref()) {
                attempts += 1;
                std::thread::sleep(wait);
                continue;
            }
            return match status {
                200 => Ok(Some(body)),
                404 => Ok(None),
                _ => Err(Self::status_error(status, &body)),
            };
        }
    }

    fn parse<T: DeserializeOwned>(body: &[u8]) -> Result<T> {
        serde_json::from_slice(body)
            .map_err(|_| ClientError::invalid("the answer does not have the documented shape"))
    }

    fn get_json<T: DeserializeOwned>(&self, path: &str, limit: u64) -> Result<Option<T>> {
        match self.get_bytes(path, limit)? {
            Some(body) => Ok(Some(Self::parse(&body)?)),
            None => Ok(None),
        }
    }

    /// As [`Self::get_json`], after `fix` has brought the fields whose
    /// encoding changed into the form the types expect.
    fn get_json_fixed<T: DeserializeOwned>(
        &self,
        path: &str,
        limit: u64,
        fix: fn(&mut serde_json::Value),
    ) -> Result<Option<T>> {
        let Some(body) = self.get_bytes(path, limit)? else {
            return Ok(None);
        };
        let mut v: serde_json::Value = Self::parse(&body)?;
        fix(&mut v);
        serde_json::from_value(v)
            .map(Some)
            .map_err(|_| ClientError::invalid("the answer does not have the documented shape"))
    }

    fn need<T>(v: Option<T>, what: &str) -> Result<T> {
        v.ok_or_else(|| ClientError::unavailable(format!("the node has no {what}")))
    }

    // ---- Chain ----

    /// `GET /v1/info`: what the node says about itself. A claim.
    pub fn info(&self) -> Result<NodeInfo> {
        let r: RawInfo = Self::need(self.get_json("v1/info", LIMIT_SMALL)?, "info")?;
        let network = Network::parse(&r.network)
            .ok_or_else(|| ClientError::invalid("the node names an unknown network"))?;
        if r.capabilities.len() > 32 {
            return Err(ClientError::invalid("too many capabilities"));
        }
        Ok(NodeInfo {
            network,
            chain_id: clean_text(&r.chain_id),
            version: clean_text(&r.version),
            capabilities: r.capabilities.iter().map(|c| clean_text(c)).collect(),
            height: r.height,
            tip: hash_from_hex(&r.tip)?,
            genesis: hash_from_hex(&r.genesis)?,
            median_time: r.median_time,
            difficulty: u128_from_text(&r.difficulty)?,
            hashrate: r.hashrate,
            block_time_avg: r.block_time_avg.unwrap_or(0.0),
            peers: r.peers,
            mempool_count: r.mempool.count,
            mempool_bytes: r.mempool.bytes,
            pool: r.pool,
            issued: r.issued,
            subsidy: r.subsidy,
            qid_open_height: r.qid_open_height,
            synced: r.synced,
            best_peer_height: r.best_peer_height,
        })
    }

    /// `GET /v1/headers?from=&count=`: up to `count` (at most 2000)
    /// consecutive headers of the node's main chain, decoded strictly.
    /// An answer with more headers than asked for is refused.
    pub fn headers(&self, from: u64, count: u32) -> Result<Vec<BlockHeader>> {
        let count = count.min(MAX_HEADERS);
        if count == 0 {
            return Ok(Vec::new());
        }
        let path = format!("v1/headers?from={from}&count={count}");
        let r: RawHeaders = Self::need(self.get_json(&path, LIMIT_HEADERS)?, "headers")?;
        if r.headers.len() > count as usize {
            return Err(ClientError::invalid("more headers than were asked for"));
        }
        let mut out = Vec::with_capacity(r.headers.len());
        for (i, h) in r.headers.iter().enumerate() {
            let bytes = hex_bytes(h, HEADER_LEN)?;
            let header = BlockHeader::from_bytes(&bytes)
                .map_err(|_| ClientError::invalid("a header does not decode"))?;
            if header.height != from.saturating_add(i as u64) {
                return Err(ClientError::invalid(
                    "the headers are not the consecutive ones asked for",
                ));
            }
            out.push(header);
        }
        Ok(out)
    }

    fn header_record(&self, id: &str) -> Result<Option<HeaderRecord>> {
        let Some(r) = self.get_json_fixed::<RawHeaderRecord>(
            &format!("v1/header/{id}"),
            LIMIT_SMALL,
            nonce_to_number,
        )?
        else {
            return Ok(None);
        };
        let hash = hash_from_hex(&r.hash)?;
        if !r.header.version_is_valid() || r.header.hash() != hash {
            return Err(ClientError::invalid(
                "the header does not hash to the stated hash",
            ));
        }
        Ok(Some(HeaderRecord {
            header: r.header,
            hash,
            work: u128_from_text(&r.work)?,
        }))
    }

    /// `GET /v1/header/{height}`: the main-chain header at `height`.
    pub fn header_at(&self, height: u64) -> Result<Option<HeaderRecord>> {
        let r = self.header_record(&by_height(height))?;
        if r.as_ref().is_some_and(|r| r.header.height != height) {
            return Err(ClientError::invalid("a header of another height"));
        }
        Ok(r)
    }

    /// `GET /v1/header/{hash}`: a header the node knows by its hash, on its
    /// main chain or not.
    pub fn header_by_hash(&self, hash: &Hash32) -> Result<Option<HeaderRecord>> {
        let r = self.header_record(&hex::encode(hash))?;
        if r.as_ref().is_some_and(|r| r.hash != *hash) {
            return Err(ClientError::invalid("another header than asked for"));
        }
        Ok(r)
    }

    /// `GET /v1/filters?from=&count=`: the compact filters of up to `count`
    /// (at most 500) consecutive blocks. An answer with more entries than
    /// asked for, or with other heights, is refused.
    pub fn filters(&self, from: u64, count: u32) -> Result<Vec<FilterEntry>> {
        let count = count.min(MAX_FILTERS);
        if count == 0 {
            return Ok(Vec::new());
        }
        let path = format!("v1/filters?from={from}&count={count}");
        let r: RawFilters = Self::need(self.get_json(&path, LIMIT_FILTERS)?, "filters")?;
        if r.filters.len() > count as usize {
            return Err(ClientError::invalid("more filters than were asked for"));
        }
        let mut out = Vec::with_capacity(r.filters.len());
        for (i, f) in r.filters.iter().enumerate() {
            if f.height != from.saturating_add(i as u64) {
                return Err(ClientError::invalid(
                    "the filters are not the consecutive ones asked for",
                ));
            }
            out.push(FilterEntry {
                height: f.height,
                block_hash: hash_from_hex(&f.hash)?,
                filter: hex_bytes(&f.filter, qubiqoin_light::verify::MAX_FILTER_BYTES)?,
            });
        }
        Ok(out)
    }

    /// `GET /v1/filter/{height}`.
    pub fn filter(&self, height: u64) -> Result<Option<FilterEntry>> {
        let Some(f) = self.get_json::<RawFilter>(&format!("v1/filter/{height}"), LIMIT_FILTERS)?
        else {
            return Ok(None);
        };
        if f.height != height {
            return Err(ClientError::invalid("a filter of another height"));
        }
        Ok(Some(FilterEntry {
            height,
            block_hash: hash_from_hex(&f.hash)?,
            filter: hex_bytes(&f.filter, qubiqoin_light::verify::MAX_FILTER_BYTES)?,
        }))
    }

    fn block_summary(&self, id: &str) -> Result<Option<BlockSummary>> {
        let Some(r) = self.get_json_fixed::<RawBlock>(
            &format!("v1/block/{id}"),
            LIMIT_BLOCK_JSON,
            nonce_to_number,
        )?
        else {
            return Ok(None);
        };
        let hash = hash_from_hex(&r.hash)?;
        if !r.header.version_is_valid() || r.header.hash() != hash {
            return Err(ClientError::invalid(
                "the block header does not hash to the stated hash",
            ));
        }
        if r.payouts.len() > qubiqoin_core::params::MAX_PAYOUTS_PER_BLOCK {
            return Err(ClientError::invalid("more payouts than a block can make"));
        }
        let mut txs = Vec::with_capacity(r.txs.len());
        for t in &r.txs {
            txs.push(BlockTxSummary {
                txid: hash_from_hex(&t.txid)?,
                fee: t.fee,
                size: t.size,
                inputs: t.inputs,
                outputs: t.outputs,
            });
        }
        let mut payouts = Vec::with_capacity(r.payouts.len());
        for (j, p) in r.payouts.iter().enumerate() {
            if p.index as usize != j {
                return Err(ClientError::invalid("the payouts are out of order"));
            }
            payouts.push(PayoutInfo {
                index: p.index,
                address: Address::decode(&p.address)
                    .map_err(|_| ClientError::invalid("a payout address does not decode"))?,
                value: p.value,
                outpoint: outpoint_from_text(&p.outpoint)?,
            });
        }
        Ok(Some(BlockSummary {
            header: r.header,
            hash,
            work: u128_from_text(&r.work)?,
            size: r.size,
            confirmations: r.confirmations,
            shares: r.shares,
            share_miners: r.share_miners,
            txs,
            payouts,
            fees: r.fees,
            subsidy: r.subsidy,
            pool_after: r.pool_after,
        }))
    }

    /// `GET /v1/block/{height}`: the summary of the main-chain block at
    /// `height`, with its reward payouts.
    pub fn block_at(&self, height: u64) -> Result<Option<BlockSummary>> {
        let b = self.block_summary(&by_height(height))?;
        if b.as_ref().is_some_and(|b| b.header.height != height) {
            return Err(ClientError::invalid("a block of another height"));
        }
        Ok(b)
    }

    /// `GET /v1/block/{hash}`: the summary of a block the node knows by its
    /// hash.
    pub fn block_by_hash(&self, hash: &Hash32) -> Result<Option<BlockSummary>> {
        let b = self.block_summary(&hex::encode(hash))?;
        if b.as_ref().is_some_and(|b| b.hash != *hash) {
            return Err(ClientError::invalid("another block than asked for"));
        }
        Ok(b)
    }

    /// The reward payouts of the main-chain block at `height`, in the order
    /// of its `payout_digest` (`GET /v1/block/{height}`, field `payouts`).
    pub fn payouts(&self, height: u64) -> Result<Option<Vec<Payout>>> {
        Ok(self.block_at(height)?.map(|b| b.payout_list()))
    }

    /// `GET /v1/rawblock/{height}`: the serialized block, not decoded.
    pub fn raw_block(&self, height: u64) -> Result<Option<Vec<u8>>> {
        self.get_bytes(&format!("v1/rawblock/{height}"), LIMIT_RAW_BLOCK)
    }

    /// `GET /v1/rawblock/{hash}`.
    pub fn raw_block_by_hash(&self, hash: &Hash32) -> Result<Option<Vec<u8>>> {
        self.get_bytes(
            &format!("v1/rawblock/{}", hex::encode(hash)),
            LIMIT_RAW_BLOCK,
        )
    }

    /// `GET /v1/tx/{txid}`: a transaction of the mempool or the main chain,
    /// decoded by the node.
    pub fn tx(&self, txid: &Hash32) -> Result<Option<TxInfo>> {
        self.tx_detail(txid, false)
    }

    pub(crate) fn tx_with_spenders(&self, txid: &Hash32) -> Result<Option<TxInfo>> {
        self.tx_detail(txid, true)
    }

    fn tx_detail(&self, txid: &Hash32, require_spenders: bool) -> Result<Option<TxInfo>> {
        let path = format!("v1/tx/{}", hex::encode(txid));
        let Some(r) = self.get_json::<RawTx>(&path, LIMIT_PAGE)? else {
            return Ok(None);
        };
        if require_spenders && r.outputs.iter().any(|o| o.spent_by.is_none()) {
            return Err(ClientError::invalid("missing output spender information"));
        }
        if hash_from_hex(&r.txid)? != *txid {
            return Err(ClientError::invalid("another transaction than asked for"));
        }
        let status = match r.status.as_str() {
            "mempool" => TxStatus::Mempool,
            "confirmed" => TxStatus::Confirmed,
            _ => return Err(ClientError::invalid("unknown transaction status")),
        };
        let mut inputs = Vec::with_capacity(r.inputs.len());
        for i in r.inputs {
            inputs.push(TxInputInfo {
                outpoint: OutPoint {
                    txid: hash_from_hex(&i.txid)?,
                    index: i.index,
                },
                value: i.value,
                address: i.address.as_deref().map(clean_text),
                kind: i.kind.as_deref().map(clean_text),
                reward: i.reward,
                branch: i.branch,
                signers: i.signers,
            });
        }
        let outputs = r
            .outputs
            .into_iter()
            .map(convert_output)
            .collect::<Result<Vec<_>>>()?;
        Ok(Some(TxInfo {
            txid: *txid,
            wtxid: hash_from_hex(&r.wtxid)?,
            size: r.size,
            fee: r.fee,
            status,
            height: r.height,
            block: r.block.as_deref().map(hash_from_hex).transpose()?,
            confirmations: r.confirmations,
            inputs,
            outputs,
        }))
    }

    /// `GET /v1/rawtx/{txid}`: the serialized transaction. The bytes are
    /// not decoded here; a caller that decodes them and computes the id
    /// knows whether they are the transaction asked for.
    pub fn raw_tx(&self, txid: &Hash32) -> Result<Option<Vec<u8>>> {
        let path = format!("v1/rawtx/{}", hex::encode(txid));
        match self.get_json::<RawRawTx>(&path, LIMIT_TX)? {
            Some(r) => Ok(Some(hex_bytes(
                &r.hex,
                qubiqoin_core::params::MAX_TX_BYTES,
            )?)),
            None => Ok(None),
        }
    }

    /// `GET /v1/utxo/{txid}/{index}`: the unspent output, or `None`. That it
    /// is unspent is the node's statement; headers commit to no state.
    pub fn utxo(&self, outpoint: &OutPoint) -> Result<Option<UtxoInfo>> {
        let path = format!("v1/utxo/{}/{}", hex::encode(outpoint.txid), outpoint.index);
        let Some(r) = self.get_json::<RawUtxo>(&path, LIMIT_SMALL)? else {
            return Ok(None);
        };
        let u = convert_utxo(r)?;
        if u.outpoint != *outpoint {
            return Err(ClientError::invalid("another output than asked for"));
        }
        Ok(Some(u))
    }

    /// `POST /v1/tx`: hands a serialized transaction to the node. Returns
    /// the id the node gives it, or [`ClientError::Rejected`] with the rule
    /// that refused it.
    pub fn submit_tx(&self, raw: &[u8]) -> Result<Hash32> {
        let body = serde_json::json!({ "hex": hex::encode(raw) });
        let mut request = self.http.post(self.endpoint("v1/tx")?).json(&body);
        // The project gateway distinguishes origin-less native submissions
        // from extension traffic. This marker is public, never authentication.
        if self.base.as_str() == "https://api.qubiqoin.com/" {
            request = request.header("X-QBQ-Wallet", "native-v1");
        }
        let resp = request.send().map_err(Self::transport)?;
        let (status, body) = Self::read(resp, LIMIT_SMALL)?;
        match status {
            200 => {
                let r: RawSubmit = Self::parse(&body)?;
                hash_from_hex(&r.txid)
            }
            400 => {
                let (rule, message) = match serde_json::from_slice::<RawErrorBody>(&body) {
                    Ok(b) => (clean_text(&b.error.code), clean_text(&b.error.message)),
                    Err(_) => ("bad_request".to_string(), String::new()),
                };
                Err(ClientError::Rejected { rule, message })
            }
            _ => Err(Self::status_error(status, &body)),
        }
    }

    /// `GET /v1/fee`: the node's fee estimate. A claim.
    pub fn fee(&self) -> Result<FeeInfo> {
        let r: RawFee = Self::need(self.get_json("v1/fee", LIMIT_SMALL)?, "fee estimate")?;
        Ok(FeeInfo {
            min_relay: r.min_relay,
            next: r.estimates.next,
            six: r.estimates.six,
            day: r.estimates.day,
            dust_threshold: r.dust_threshold,
        })
    }

    /// The size-dependent payment policy from this exact node. Verify
    /// its capability fields locally before using any discounted rate.
    pub fn payment_policy(&self) -> Result<serde_json::Value> {
        Self::need(self.get_json("v1/fee", LIMIT_SMALL)?, "payment policy")
    }

    /// `GET /v1/mempool`: the node's unconfirmed transactions by fee rate.
    pub fn mempool(&self) -> Result<MempoolSummary> {
        let r: RawMempool = Self::need(self.get_json("v1/mempool", LIMIT_PAGE)?, "mempool")?;
        let mut txs = Vec::with_capacity(r.txs.len());
        for t in &r.txs {
            txs.push(MempoolTx {
                txid: hash_from_hex(&t.txid)?,
                fee: t.fee,
                size: t.size,
                fee_per_kb: t.fee_per_kb,
            });
        }
        Ok(MempoolSummary {
            count: r.count,
            bytes: r.bytes,
            txs,
        })
    }

    // ---- Light-client proofs ----

    /// `GET /v1/flyclient?heights=`: a sampled proof of the node's tip for
    /// the heights the caller chose.
    pub fn flyclient(&self, heights: &[u64]) -> Result<FlyProof> {
        if heights.len() > 200 {
            return Err(ClientError::Config("at most 200 sample heights".into()));
        }
        let list: Vec<String> = heights.iter().map(u64::to_string).collect();
        let path = format!("v1/flyclient?heights={}", list.join(","));
        Self::need(
            self.get_json_fixed(&path, LIMIT_PROOF, flyclient_nonces)?,
            "sampled proof",
        )
    }

    /// `GET /v1/mmrproof?height=&tip=`: proof that the block at `height` is
    /// in the MMR the header at height `tip` commits to.
    pub fn mmr_proof(&self, height: u64, tip: u64) -> Result<Option<MmrProofAnswer>> {
        let path = format!("v1/mmrproof?height={height}&tip={tip}");
        let Some(r) = self.get_json::<RawMmrProof>(&path, LIMIT_SMALL)? else {
            return Ok(None);
        };
        if r.height != height || r.tip != tip {
            return Err(ClientError::invalid("a proof for another request"));
        }
        Ok(Some(MmrProofAnswer {
            height,
            tip,
            proof: r.proof,
        }))
    }

    // ---- Names ----

    /// `GET /v1/name/{name}`: the state of a name as this node sees it for
    /// the next block. A claim. `name` is written without `.q`.
    pub fn name(&self, name: &[u8]) -> Result<NameAnswer> {
        if !qubiqoin_core::names::is_valid_name(name) {
            return Err(ClientError::Config("malformed name".into()));
        }
        let text = String::from_utf8_lossy(name).into_owned();
        let r: RawName = Self::need(
            self.get_json(&format!("v1/name/{text}"), LIMIT_SMALL)?,
            "answer for the name",
        )?;
        if r.name != text {
            return Err(ClientError::invalid("an answer for another name"));
        }
        // The node now also answers for a name whose grace period is over:
        // state `expired`, with the last record. Such a name can be
        // registered by anyone, which is what `available` without a record
        // has always meant here.
        let r = if r.state == "expired" {
            RawName {
                state: "available".into(),
                owner: None,
                target: None,
                outpoint: None,
                registered: None,
                expiry: None,
                ..r
            }
        } else {
            r
        };
        let address = |a: &Option<String>| -> Result<Option<Address>> {
            a.as_deref()
                .map(|s| {
                    Address::decode(s)
                        .map_err(|_| ClientError::invalid("a name address does not decode"))
                })
                .transpose()
        };
        Ok(NameAnswer {
            name: text,
            state: name_status(&r.state)?,
            owner: address(&r.owner)?,
            target: address(&r.target)?,
            outpoint: r.outpoint.as_deref().map(outpoint_from_text).transpose()?,
            registered: r.registered,
            expiry: r.expiry,
            fee_to_register: r.fee_to_register,
        })
    }

    /// `GET /v1/name/{name}/history` (archive node): the operations on a
    /// name, newest first. `Err(NotAvailable)` from a node without the index.
    pub fn name_history(&self, name: &[u8]) -> Result<Vec<NameHistoryEntry>> {
        if !qubiqoin_core::names::is_valid_name(name) {
            return Err(ClientError::Config("malformed name".into()));
        }
        let text = String::from_utf8_lossy(name).into_owned();
        let r: RawNameHistory = Self::need(
            self.get_json(&format!("v1/name/{text}/history"), LIMIT_PAGE)?,
            "name history",
        )?;
        let mut out = Vec::with_capacity(r.history.len());
        for e in &r.history {
            let op = match e.op.as_str() {
                "register" => 0,
                "update" => 1,
                "renew" => 2,
                _ => return Err(ClientError::invalid("unknown name operation")),
            };
            let address = |s: &str| {
                Address::decode(s)
                    .map_err(|_| ClientError::invalid("a name address does not decode"))
            };
            out.push(NameHistoryEntry {
                height: e.height,
                txid: hash_from_hex(&e.txid)?,
                op,
                owner: address(&e.owner)?,
                target: address(&e.target)?,
            });
        }
        Ok(out)
    }

    // ---- Mining ----

    /// `GET /v1/miner/{address}`: the reward account of a payout address:
    /// credits earned and not paid out yet, and when they are due.
    pub fn miner(&self, address: &str) -> Result<MinerAccount> {
        let a = Address::decode(address)
            .map_err(|_| ClientError::Config("the address does not decode".into()))?;
        let r: RawMiner = Self::need(
            self.get_json(&format!("v1/miner/{}", a.encode()), LIMIT_SMALL)?,
            "mining account",
        )?;
        Ok(MinerAccount {
            address: clean_text(&r.address),
            unpaid: r.unpaid,
            since: r.since,
            next_payout_height: r.next_payout_height,
            recent_shares: r.recent_shares,
            recent_blocks: r.recent_blocks,
            estimated_share_ppm: r.estimated_share_ppm,
        })
    }

    // ---- Address index (archive node) ----
    //
    // These three requests tell the node which address the caller is
    // interested in. A wallet that asks them for its own addresses hands
    // the node the list of its addresses. They take a `PrivacyReducing`
    // token so that a call site shows it knows.

    /// **Privacy-reducing.** `GET /v1/address/{address}`.
    pub fn address_summary(&self, _ack: PrivacyReducing, address: &str) -> Result<AddressSummary> {
        let a = Address::decode(address)
            .map_err(|_| ClientError::Config("the address does not decode".into()))?;
        let r: RawAddress = Self::need(
            self.get_json(&format!("v1/address/{}", a.encode()), LIMIT_SMALL)?,
            "address summary",
        )?;
        let commitment = hash_from_hex(&r.commitment)?;
        if commitment != a.commitment {
            return Err(ClientError::invalid("a summary of another address"));
        }
        Ok(AddressSummary {
            address: clean_text(&r.address),
            commitment,
            confirmed: r.balance.confirmed,
            immature: r.balance.immature,
            unconfirmed: r.balance.unconfirmed,
            utxo_count: r.utxo_count,
            tx_count: r.tx_count,
            first_seen_height: r.first_seen_height,
            names: r.names,
        })
    }

    /// **Privacy-reducing.** `GET /v1/address/{address}/utxos`: one page of
    /// the unspent outputs of an address. Pass `next` of a page as `cursor`
    /// for the following one.
    pub fn address_utxos(
        &self,
        _ack: PrivacyReducing,
        address: &str,
        cursor: Option<&str>,
    ) -> Result<Page<UtxoInfo>> {
        let path = Self::page_path(address, "utxos", cursor)?;
        let r: RawAddressUtxos = Self::need(self.get_json(&path, LIMIT_PAGE)?, "address outputs")?;
        if r.utxos.len() > 200 {
            return Err(ClientError::invalid("a page larger than the maximum"));
        }
        Ok(Page {
            items: r
                .utxos
                .into_iter()
                .map(convert_utxo)
                .collect::<Result<_>>()?,
            next: r.next.as_deref().map(clean_text),
        })
    }

    /// **Privacy-reducing.** `GET /v1/address/{address}/txs`: one page of
    /// the history of an address, newest first.
    pub fn address_txs(
        &self,
        _ack: PrivacyReducing,
        address: &str,
        cursor: Option<&str>,
    ) -> Result<Page<AddressTx>> {
        let path = Self::page_path(address, "txs", cursor)?;
        let r: RawAddressTxs = Self::need(self.get_json(&path, LIMIT_PAGE)?, "address history")?;
        if r.txs.len() > 200 {
            return Err(ClientError::invalid("a page larger than the maximum"));
        }
        let mut items = Vec::with_capacity(r.txs.len());
        for t in &r.txs {
            items.push(AddressTx {
                height: t.height,
                txid: hash_from_hex(&t.txid)?,
                received: t.received,
                sent: t.sent,
                reward: t.kind == "reward",
                confirmations: t.confirmations,
            });
        }
        Ok(Page {
            items,
            next: r.next.as_deref().map(clean_text),
        })
    }

    fn page_path(address: &str, what: &str, cursor: Option<&str>) -> Result<String> {
        let a = Address::decode(address)
            .map_err(|_| ClientError::Config("the address does not decode".into()))?;
        let mut path = format!("v1/address/{}/{what}?limit=200", a.encode());
        if let Some(c) = cursor {
            // The node's cursors are short and alphanumeric; anything else
            // is not sent.
            if c.is_empty() || c.len() > 64 || !c.bytes().all(|b| b.is_ascii_alphanumeric()) {
                return Err(ClientError::Config("unknown cursor".into()));
            }
            path.push_str("&cursor=");
            path.push_str(c);
        }
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_retry_limited_bulk_reads_with_bounded_delays() {
        use super::scan_backoff;
        let page = "v1/filters?from=10&count=500";
        assert_eq!(
            scan_backoff(page, 429, 0, Some("10")).unwrap().as_secs(),
            10
        );
        assert_eq!(
            scan_backoff("v1/headers?from=2", 503, 1, None)
                .unwrap()
                .as_secs(),
            2
        );
        assert!(scan_backoff(page, 429, 2, Some("1")).is_none());
        assert!(scan_backoff(page, 429, 0, Some("600")).is_none());
        assert!(scan_backoff(page, 400, 0, None).is_none());
        assert!(scan_backoff("v1/tx", 429, 0, None).is_none());
    }

    use super::*;

    #[test]
    fn explicit_null_spender_is_distinct_from_missing_information() {
        let parse = |row| serde_json::from_value::<RawOutput>(row).unwrap().spent_by;
        let mut row = serde_json::json!({"index":0, "kind":"pay", "value":80_000});
        assert_eq!(parse(row.clone()), None);
        row["spent_by"] = serde_json::Value::Null;
        assert_eq!(parse(row.clone()), Some(None));
        row["spent_by"] = "abc".into();
        assert_eq!(parse(row), Some(Some("abc".into())));
    }

    #[test]
    fn urls_are_checked() {
        let c = NodeClient::new("http://127.0.0.1:42334").unwrap();
        assert_eq!(c.url(), "http://127.0.0.1:42334");
        assert!(c.is_loopback());
        assert!(
            NodeClient::new("http://localhost:1/")
                .unwrap()
                .is_loopback()
        );
        assert!(NodeClient::new("http://[::1]:1").unwrap().is_loopback());
        let remote = NodeClient::new("https://node.example.org/api").unwrap();
        assert!(!remote.is_loopback());
        assert_eq!(remote.url(), "https://node.example.org/api");
        assert_eq!(
            remote.endpoint("v1/info").unwrap().as_str(),
            "https://node.example.org/api/v1/info"
        );
        assert!(
            !NodeClient::new("http://127.0.0.1.example.org")
                .unwrap()
                .is_loopback()
        );
        for bad in [
            "",
            "127.0.0.1:42334",
            "ftp://127.0.0.1",
            "file:///etc/passwd",
            "http://user:pw@127.0.0.1",
            "http://user@127.0.0.1",
            "http://127.0.0.1/?x=1",
            "http://127.0.0.1/#x",
        ] {
            let e = NodeClient::new(bad).unwrap_err();
            assert!(matches!(e, ClientError::Config(_)), "{bad}: {e}");
        }
    }

    #[test]
    fn field_shapes_are_checked() {
        assert!(hash_from_hex(&"ab".repeat(32)).is_ok());
        assert!(hash_from_hex(&"ab".repeat(31)).is_err());
        assert!(hash_from_hex(&"zz".repeat(32)).is_err());
        let txid = "11".repeat(32);
        let o = outpoint_from_text(&format!("{txid}:7")).unwrap();
        assert_eq!(o.index, 7);
        assert_eq!(outpoint_to_text(&o), format!("{txid}:7"));
        for bad in [
            txid.clone(),
            format!("{txid}:"),
            format!("{txid}:-1"),
            format!("{txid}:1e3"),
            format!("{txid}:99999999999"),
            format!("{txid}:4294967296"),
            "zz:1".to_string(),
        ] {
            assert!(outpoint_from_text(&bad).is_err(), "{bad}");
        }
        assert_eq!(u128_from_text("200").unwrap(), 200);
        assert!(u128_from_text("").is_err());
        assert!(u128_from_text("-1").is_err());
        assert!(u128_from_text(&"9".repeat(40)).is_err());
        assert!(hex_bytes("abcd", 2).is_ok());
        assert!(hex_bytes("abcdef", 2).is_err());
        assert!(name_status("active").is_ok());
        assert!(name_status("other").is_err());
    }

    #[test]
    fn a_nonce_is_read_as_a_string_or_as_a_number() {
        // Above 2^53: the value a double cannot hold.
        let exact = 17_770_428_986_791_297_048u64;
        let mut v = serde_json::json!({"nonce": exact.to_string(), "height": 3});
        nonce_to_number(&mut v);
        assert_eq!(v["nonce"].as_u64(), Some(exact));
        let mut v = serde_json::json!({"nonce": exact});
        nonce_to_number(&mut v);
        assert_eq!(v["nonce"].as_u64(), Some(exact));
        // Not a u64: left as it is, for the strict parser to refuse.
        for bad in ["", "-1", "1e3", "18446744073709551616", " 7", "0x10"] {
            let mut v = serde_json::json!({"nonce": bad});
            nonce_to_number(&mut v);
            assert_eq!(v["nonce"], bad, "{bad:?}");
        }
        let mut v = serde_json::json!({
            "tip": {"nonce": "1"},
            "recent": [{"nonce": "2"}, {"nonce": 3}],
            "samples": [{"header": {"nonce": "4"}, "proof": {}}],
        });
        flyclient_nonces(&mut v);
        assert_eq!(v["tip"]["nonce"], 1);
        assert_eq!(v["recent"][0]["nonce"], 2);
        assert_eq!(v["recent"][1]["nonce"], 3);
        assert_eq!(v["samples"][0]["header"]["nonce"], 4);
    }

    #[test]
    fn error_statuses_map_to_errors() {
        let body = br#"{"error":{"code":"not_available_in_this_mode","message":"m"}}"#;
        assert_eq!(
            NodeClient::status_error(501, body),
            ClientError::NotAvailable
        );
        assert!(matches!(
            NodeClient::status_error(503, b""),
            ClientError::Unavailable(_)
        ));
        assert!(NodeClient::status_error(302, b"").is_fault());
        let e = NodeClient::status_error(400, br#"{"error":{"code":"bad_request","message":"x"}}"#);
        assert_eq!(
            e,
            ClientError::Http {
                status: 400,
                code: "bad_request".into(),
                message: "x".into()
            }
        );
        // A body that is not the documented error shape still gives an error.
        assert!(matches!(
            NodeClient::status_error(500, b"<html>"),
            ClientError::Http { status: 500, .. }
        ));
    }
}
