// Derived from Genoryn Krypton (kryptond/src/rpc.rs: json_rpc); see NOTICE.

//! JSON-RPC (`POST /rpc`), `docs/spec/api.md` section 3.
//!
//! Method names, parameter order and result field names follow Bitcoin Core
//! wherever the meaning is the same. Amounts are decimal QBQ with exactly
//! eight fractional digits, written from integers: no amount passes through
//! a floating-point number on its way out. Error codes are Bitcoin Core's.
//!
//! A request with `"jsonrpc": "2.0"` is answered in JSON-RPC 2.0 form with
//! HTTP 200; a request without it is answered in Bitcoin Core's legacy form
//! (`result`, `error` and `id` always present; HTTP 404 for an unknown
//! method, 500 for other errors).

use crate::api::ApiError;
use crate::node::{Node, USER_AGENT};
use crate::rest::{address_of, load_tx, parse_name};
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use qubiqoin_core::address::Address;
use qubiqoin_core::consensus::median_time_past;
use qubiqoin_core::emission::{COIN, format_amount};
use qubiqoin_core::tx::TxOut;
use qubiqoin_core::{Hash32, OutPoint, Transaction};
use serde_json::Value;
use std::sync::Arc;

// Bitcoin Core's RPC error codes.
pub const RPC_INVALID_REQUEST: i64 = -32600;
pub const RPC_METHOD_NOT_FOUND: i64 = -32601;
pub const RPC_INVALID_PARAMS: i64 = -32602;
pub const RPC_INTERNAL_ERROR: i64 = -32603;
pub const RPC_PARSE_ERROR: i64 = -32700;
pub const RPC_MISC_ERROR: i64 = -1;
pub const RPC_TYPE_ERROR: i64 = -3;
pub const RPC_INVALID_ADDRESS_OR_KEY: i64 = -5;
pub const RPC_INVALID_PARAMETER: i64 = -8;
pub const RPC_DATABASE_ERROR: i64 = -20;
pub const RPC_DESERIALIZATION_ERROR: i64 = -22;
pub const RPC_VERIFY_ERROR: i64 = -25;
pub const RPC_VERIFY_REJECTED: i64 = -26;
pub const RPC_VERIFY_ALREADY_IN_CHAIN: i64 = -27;
/// Not a Bitcoin Core code: the client's request budget is spent.
pub const RPC_LIMIT_EXCEEDED: i64 = -32005;

/// Requests in one batch.
const MAX_BATCH: usize = 20;

/// A JSON value that can carry an amount or a large integer exactly.
#[derive(Clone, Debug, PartialEq)]
pub enum Rv {
    Null,
    Bool(bool),
    /// An integer of any size, written in full.
    Int(i128),
    Big(u128),
    /// Qubit, written as decimal QBQ with exactly eight fractional digits.
    Amount(u64),
    /// An estimate (hash rate, progress). Never an amount.
    Float(f64),
    Str(String),
    Arr(Vec<Rv>),
    Obj(Vec<(String, Rv)>),
}

impl Rv {
    pub fn write(&self, out: &mut String) {
        match self {
            Rv::Null => out.push_str("null"),
            Rv::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Rv::Int(i) => out.push_str(&i.to_string()),
            Rv::Big(u) => out.push_str(&u.to_string()),
            Rv::Amount(q) => out.push_str(&format_amount(*q)),
            Rv::Float(f) => match serde_json::Number::from_f64(*f) {
                Some(n) => out.push_str(&n.to_string()),
                None => out.push_str("null"),
            },
            Rv::Str(s) => out.push_str(&Value::String(s.clone()).to_string()),
            Rv::Arr(v) => {
                out.push('[');
                for (i, x) in v.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    x.write(out);
                }
                out.push(']');
            }
            Rv::Obj(v) => {
                out.push('{');
                for (i, (k, x)) in v.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    out.push_str(&Value::String(k.clone()).to_string());
                    out.push(':');
                    x.write(out);
                }
                out.push('}');
            }
        }
    }
    pub fn to_json_string(&self) -> String {
        let mut s = String::new();
        self.write(&mut s);
        s
    }
    /// A plain JSON value as it arrived in a request (an `id`).
    pub fn from_value(v: &Value) -> Rv {
        match v {
            Value::Null => Rv::Null,
            Value::Bool(b) => Rv::Bool(*b),
            Value::Number(n) => match (n.as_i64(), n.as_u64(), n.as_f64()) {
                (Some(i), _, _) => Rv::Int(i as i128),
                (_, Some(u), _) => Rv::Big(u as u128),
                (_, _, Some(f)) => Rv::Float(f),
                _ => Rv::Null,
            },
            Value::String(s) => Rv::Str(s.clone()),
            Value::Array(a) => Rv::Arr(a.iter().map(Rv::from_value).collect()),
            Value::Object(o) => Rv::Obj(
                o.iter()
                    .map(|(k, v)| (k.clone(), Rv::from_value(v)))
                    .collect(),
            ),
        }
    }
}

impl From<bool> for Rv {
    fn from(v: bool) -> Self {
        Rv::Bool(v)
    }
}
impl From<u64> for Rv {
    fn from(v: u64) -> Self {
        Rv::Int(v as i128)
    }
}
impl From<u32> for Rv {
    fn from(v: u32) -> Self {
        Rv::Int(v as i128)
    }
}
impl From<usize> for Rv {
    fn from(v: usize) -> Self {
        Rv::Int(v as i128)
    }
}
impl From<i64> for Rv {
    fn from(v: i64) -> Self {
        Rv::Int(v as i128)
    }
}
impl From<u128> for Rv {
    fn from(v: u128) -> Self {
        Rv::Big(v)
    }
}
impl From<f64> for Rv {
    fn from(v: f64) -> Self {
        Rv::Float(v)
    }
}
impl From<&str> for Rv {
    fn from(v: &str) -> Self {
        Rv::Str(v.to_string())
    }
}
impl From<String> for Rv {
    fn from(v: String) -> Self {
        Rv::Str(v)
    }
}
impl From<Vec<Rv>> for Rv {
    fn from(v: Vec<Rv>) -> Self {
        Rv::Arr(v)
    }
}
impl<T: Into<Rv>> From<Option<T>> for Rv {
    fn from(v: Option<T>) -> Self {
        v.map_or(Rv::Null, Into::into)
    }
}

macro_rules! obj {
    ($($k:literal => $v:expr),* $(,)?) => {
        Rv::Obj(vec![$(($k.to_string(), Rv::from($v))),*])
    };
}

fn hexs(h: &[u8]) -> String {
    hex::encode(h)
}

#[derive(Debug, Clone, PartialEq)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
}

impl RpcError {
    pub fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
    fn internal(e: impl std::fmt::Display) -> Self {
        tracing::warn!("internal error: {e}");
        Self::new(RPC_DATABASE_ERROR, "internal error; try again later")
    }
}

impl From<ApiError> for RpcError {
    fn from(e: ApiError) -> Self {
        let code = match e.code {
            "not_found" => RPC_INVALID_ADDRESS_OR_KEY,
            "not_available_in_this_mode" => RPC_MISC_ERROR,
            "internal" => RPC_DATABASE_ERROR,
            "decode" => RPC_DESERIALIZATION_ERROR,
            "already_confirmed" => RPC_VERIFY_ALREADY_IN_CHAIN,
            "missing_inputs" => RPC_VERIFY_ERROR,
            "bad_request" => RPC_INVALID_PARAMETER,
            "busy" | "rate_limited" => RPC_LIMIT_EXCEEDED,
            // Every other code is the mempool rule that rejected a transaction.
            _ => RPC_VERIFY_REJECTED,
        };
        let message = if code == RPC_VERIFY_REJECTED || code == RPC_VERIFY_ERROR {
            format!("{} ({})", e.message, e.code)
        } else {
            e.message
        };
        RpcError::new(code, message)
    }
}

type Rr = Result<Rv, RpcError>;

struct Params<'a>(&'a [Value]);

impl Params<'_> {
    fn get(&self, i: usize) -> Option<&Value> {
        self.0.get(i).filter(|v| !v.is_null())
    }
    fn str(&self, i: usize, what: &str) -> Result<&str, RpcError> {
        self.get(i)
            .and_then(Value::as_str)
            .ok_or_else(|| RpcError::new(RPC_TYPE_ERROR, format!("{what} must be a string")))
    }
    fn u64(&self, i: usize, what: &str) -> Result<u64, RpcError> {
        self.get(i)
            .and_then(Value::as_u64)
            .ok_or_else(|| RpcError::new(RPC_TYPE_ERROR, format!("{what} must be a number")))
    }
    fn hash(&self, i: usize, what: &str) -> Result<Hash32, RpcError> {
        let s = self.str(i, what)?;
        if s.len() != 64 {
            return Err(RpcError::new(
                RPC_INVALID_PARAMETER,
                format!("{what} must be of length 64 (not {})", s.len()),
            ));
        }
        hex::decode(s)
            .ok()
            .and_then(|v| v.try_into().ok())
            .ok_or_else(|| {
                RpcError::new(
                    RPC_INVALID_PARAMETER,
                    format!("{what} must be hexadecimal string"),
                )
            })
    }
    /// A verbosity given as a number or a boolean, as Bitcoin Core accepts.
    fn verbosity(&self, i: usize, default: u64) -> Result<u64, RpcError> {
        match self.get(i) {
            None => Ok(default),
            Some(Value::Bool(b)) => Ok(*b as u64),
            Some(v) => v
                .as_u64()
                .ok_or_else(|| RpcError::new(RPC_TYPE_ERROR, "verbosity must be a number")),
        }
    }
}

/// The methods, with their help text.
pub const METHODS: &[(&str, &str)] = &[
    (
        "getblockchaininfo",
        "getblockchaininfo\nState of the chain: chain, blocks, headers, bestblockhash, difficulty, mediantime, verificationprogress, initialblockdownload, chainwork, pruned.",
    ),
    (
        "getblockcount",
        "getblockcount\nHeight of the most-work fully validated chain. The genesis block has height 0.",
    ),
    ("getbestblockhash", "getbestblockhash\nHash of the tip."),
    (
        "getblockhash",
        "getblockhash height\nHash of the main-chain block at that height.",
    ),
    (
        "getblock",
        "getblock \"blockhash\" ( verbosity )\nverbosity 0: the block as hex. 1: an object with the transaction ids. 2: an object with the decoded transactions. Amounts are in QBQ.",
    ),
    (
        "getblockheader",
        "getblockheader \"blockhash\" ( verbose )\nverbose true: an object. false: the 300-byte header as hex.",
    ),
    (
        "getrawtransaction",
        "getrawtransaction \"txid\" ( verbose )\nverbose false: the transaction as hex. true: txid, hash (the wtxid), size, vin, vout, and for a confirmed transaction blockhash, confirmations, time, blocktime.",
    ),
    (
        "sendrawtransaction",
        "sendrawtransaction \"hexstring\"\nSubmits a signed transaction to the mempool and the network. Returns the txid.",
    ),
    (
        "gettxout",
        "gettxout \"txid\" n ( include_mempool )\nDetails of an unspent output, or null.",
    ),
    (
        "getmempoolinfo",
        "getmempoolinfo\nloaded, size, bytes, usage, total_fee, maxmempool, mempoolminfee, minrelaytxfee. When enabled, adaptive contains PAY rates in integer qubits per 1000 bytes and queue capacity in bytes.",
    ),
    (
        "getrawmempool",
        "getrawmempool ( verbose )\nThe transaction ids in the mempool, or an object per transaction.",
    ),
    (
        "estimatesmartfee",
        "estimatesmartfee conf_target\nfeerate in QBQ per 1000 bytes for confirmation within conf_target blocks, and blocks.",
    ),
    (
        "validateaddress",
        "validateaddress \"address\"\nisvalid, address, scriptPubKey (the 32-byte policy commitment as hex).",
    ),
    (
        "getnetworkinfo",
        "getnetworkinfo\nversion, subversion, protocolversion, localservices, connections, relayfee. No address is listed.",
    ),
    (
        "getpeerinfo",
        "getpeerinfo\nThe connected peers without their addresses.",
    ),
    (
        "getconnectioncount",
        "getconnectioncount\nNumber of connected peers.",
    ),
    (
        "getmininginfo",
        "getmininginfo\nblocks, difficulty, networkhashps, pooledtx, chain, and the reward pool.",
    ),
    (
        "getnetworkhashps",
        "getnetworkhashps ( nblocks )\nEstimated network hashes per second over the last nblocks blocks (default 120).",
    ),
    ("uptime", "uptime\nSeconds this node has been running."),
    (
        "help",
        "help ( \"command\" )\nLists the methods, or describes one.",
    ),
    (
        "name_resolve",
        "name_resolve \"name\"\nThe target address of an active Q-ID name.",
    ),
    (
        "name_info",
        "name_info \"name\"\nname, state, owner, target, outpoint, registered, expiry, fee_to_register.",
    ),
    (
        "name_history",
        "name_history \"name\"\nOperations on a name, newest first (archive nodes).",
    ),
    (
        "name_list",
        "name_list ( \"owner\" )\nLive names, optionally of one owner address (archive nodes).",
    ),
];

fn script_pub_key(n: &Node, out: &TxOut) -> Rv {
    let kind = match out {
        TxOut::Pay { .. } => "policy",
        TxOut::NameCommit { .. } => "name_commit",
        TxOut::Name { .. } => "name",
        TxOut::Data { .. } => "nulldata",
    };
    match out {
        TxOut::Data { payload } => obj! {
            "type" => kind,
            "hex" => hexs(payload),
        },
        _ => {
            let c = out.commitment().copied().unwrap_or([0; 32]);
            obj! {
                "type" => kind,
                "address" => address_of(n, &c),
                "hex" => hexs(&c),
            }
        }
    }
}

/// The verbose form of a transaction (`vin`, `vout`, ...), without the
/// fields that say where it is.
fn tx_object(n: &Node, tx: &Transaction) -> Vec<(String, Rv)> {
    let ids = tx.ids();
    let vin: Vec<Rv> = tx
        .inputs
        .iter()
        .zip(&tx.witnesses)
        .map(|(i, w)| {
            obj! {
                "txid" => hexs(&i.txid),
                "vout" => i.index,
                "branch" => w.branch as u32,
                "signers" => w.auths.len(),
            }
        })
        .collect();
    let vout: Vec<Rv> = tx
        .outputs
        .iter()
        .enumerate()
        .map(|(j, o)| {
            obj! {
                "value" => Rv::Amount(o.value()),
                "n" => j,
                "scriptPubKey" => script_pub_key(n, o),
            }
        })
        .collect();
    vec![
        ("txid".into(), hexs(&ids.txid).into()),
        ("hash".into(), hexs(&ids.wtxid).into()),
        ("version".into(), Rv::from(tx.version as u32)),
        ("size".into(), ids.size.into()),
        ("vin".into(), vin.into()),
        ("vout".into(), vout.into()),
    ]
}

fn chainwork(work: u128) -> String {
    format!("{work:064x}")
}

fn header_object(
    n: &Node,
    hash: &Hash32,
) -> Result<(Vec<(String, Rv)>, qubiqoin_core::BlockHeader), RpcError> {
    let rec = n
        .chain
        .header_record(hash)
        .map_err(RpcError::internal)?
        .ok_or_else(|| RpcError::new(RPC_INVALID_ADDRESS_OR_KEY, "Block not found"))?;
    let h = rec.header;
    let tip = n.chain.tip().height();
    let main = n.chain.is_main(hash).map_err(RpcError::internal)?;
    let confirmations: i64 = if main {
        (tip + 1).saturating_sub(h.height) as i64
    } else {
        -1
    };
    // Median time past of the block itself: over the blocks ending with it.
    let mut history = Vec::new();
    if main {
        let from = h
            .height
            .saturating_sub(qubiqoin_core::params::MEDIAN_TIME_WINDOW as u64 - 1);
        for x in from..=h.height {
            if let Some(hd) = n.chain.header_at(x).map_err(RpcError::internal)? {
                history.push((hd.timestamp, hd.difficulty));
            }
        }
    } else {
        history.push((h.timestamp, h.difficulty));
    }
    let next = if main {
        n.chain
            .main_hash(h.height + 1)
            .map_err(RpcError::internal)?
    } else {
        None
    };
    let mut o: Vec<(String, Rv)> = vec![
        ("hash".into(), hexs(hash).into()),
        ("confirmations".into(), confirmations.into()),
        ("height".into(), h.height.into()),
        ("version".into(), h.version.into()),
        ("versionHex".into(), format!("{:08x}", h.version).into()),
        ("merkleroot".into(), hexs(&h.tx_root).into()),
        ("witnessroot".into(), hexs(&h.witness_root).into()),
        ("time".into(), h.timestamp.into()),
        ("mediantime".into(), median_time_past(&history).into()),
        // Decimal strings: both can exceed 2^53 (the number rule of
        // `docs/spec/api.md` section 1). Bitcoin Core writes numbers here;
        // its nonce has 32 bits and its difficulty is a float.
        ("nonce".into(), h.nonce.to_string().into()),
        ("difficulty".into(), h.difficulty.to_string().into()),
        ("chainwork".into(), chainwork(rec.work).into()),
        ("miner".into(), address_of(n, &h.miner).into()),
    ];
    if h.height > 0 {
        o.push(("previousblockhash".into(), hexs(&h.prev).into()));
    }
    if let Some(nx) = next {
        o.push(("nextblockhash".into(), hexs(&nx).into()));
    }
    Ok((o, h))
}

fn hashps(n: &Node, window: usize) -> f64 {
    let mut s = n.stats.lock();
    s.refresh(&*n.chain);
    s.hashrate(window)
}

/// `blocks / best known height` with six decimals, in integers.
fn progress(blocks: u64, best: u64) -> Rv {
    if best <= blocks {
        return Rv::Float(1.0);
    }
    let ppm = crate::stats::ppm(blocks as u128, best as u128);
    Rv::Float(ppm as f64 / 1_000_000.0)
}

async fn call(n: &Arc<Node>, method: &str, params: &[Value]) -> Rr {
    let p = Params(params);
    let chain = &n.chain;
    let internal = RpcError::internal;
    Ok(match method {
        "getblockchaininfo" => {
            let tip = chain.tip();
            let history = chain
                .recent_history(qubiqoin_core::params::MEDIAN_TIME_WINDOW)
                .map_err(internal)?;
            let best = n.best_peer_height().max(tip.height());
            obj! {
                "chain" => chain.params().network.as_str(),
                "blocks" => tip.height(),
                "headers" => best,
                "bestblockhash" => hexs(&tip.hash),
                "difficulty" => tip.header.difficulty.to_string(),
                "time" => tip.header.timestamp,
                "mediantime" => median_time_past(&history),
                "verificationprogress" => progress(tip.height(), best),
                "initialblockdownload" => !n.synced(),
                "chainwork" => chainwork(tip.work),
                "pruned" => matches!(chain.mode(), crate::chain::StoreMode::Pruned { .. }),
                "warnings" => "",
            }
        }
        "getblockcount" => chain.tip().height().into(),
        "getbestblockhash" => hexs(&chain.tip().hash).into(),
        "getblockhash" => {
            let h = p.u64(0, "height")?;
            let hash = chain
                .main_hash(h)
                .map_err(internal)?
                .ok_or_else(|| RpcError::new(RPC_INVALID_PARAMETER, "Block height out of range"))?;
            hexs(&hash).into()
        }
        "getblock" => {
            let hash = p.hash(0, "blockhash")?;
            let verbosity = p.verbosity(1, 1)?;
            let (mut o, header) = header_object(n, &hash)?;
            let block = chain.block(&hash).map_err(internal)?.ok_or_else(|| {
                RpcError::new(RPC_MISC_ERROR, "Block not available (pruned data)")
            })?;
            if verbosity == 0 {
                return Ok(hexs(&block.to_bytes()).into());
            }
            let info = chain.block_info(&hash).map_err(internal)?;
            let main = chain.is_main(&hash).map_err(internal)?;
            o.push((
                "size".into(),
                info.as_ref()
                    .map_or_else(|| block.encoded_len(), |i| i.size)
                    .into(),
            ));
            o.push(("nTx".into(), block.txs.len().into()));
            let tx: Vec<Rv> = if verbosity >= 2 {
                let fees = crate::rest::tx_fees(&block, info.as_ref());
                block
                    .txs
                    .iter()
                    .zip(fees)
                    .map(|(t, fee)| {
                        let mut v = tx_object(n, t);
                        v.push(("fee".into(), fee.map(Rv::Amount).into()));
                        Rv::Obj(v)
                    })
                    .collect()
            } else {
                block.txs.iter().map(|t| hexs(&t.txid()).into()).collect()
            };
            o.push(("tx".into(), tx.into()));
            o.push(("shares".into(), block.shares.len().into()));
            // Mining rewards are not transactions: the outputs this block
            // created by consensus.
            let payouts: Vec<Rv> = if main {
                chain
                    .payouts_at(header.height)
                    .map_err(internal)?
                    .iter()
                    .enumerate()
                    .map(|(j, pay)| {
                        let op = qubiqoin_core::reward::payout_outpoint(
                            &header.prev,
                            header.height,
                            j as u32,
                        );
                        obj! {
                            "txid" => hexs(&op.txid),
                            "vout" => op.index,
                            "address" => address_of(n, &pay.owner),
                            "value" => Rv::Amount(pay.value),
                        }
                    })
                    .collect()
            } else {
                vec![]
            };
            o.push(("payouts".into(), payouts.into()));
            Rv::Obj(o)
        }
        "getblockheader" => {
            let hash = p.hash(0, "blockhash")?;
            let verbose = p.verbosity(1, 1)? != 0;
            let (o, header) = header_object(n, &hash)?;
            if verbose {
                Rv::Obj(o)
            } else {
                hexs(&header.to_bytes()).into()
            }
        }
        "getrawtransaction" => {
            let txid = p.hash(0, "txid")?;
            let verbose = p.verbosity(1, 0)? != 0;
            let d = load_tx(n, &txid)?.ok_or_else(|| {
                RpcError::new(
                    RPC_INVALID_ADDRESS_OR_KEY,
                    "No such mempool or blockchain transaction",
                )
            })?;
            if !verbose {
                return Ok(hexs(&d.tx.to_bytes()).into());
            }
            let mut o = tx_object(n, &d.tx);
            o.push(("hex".into(), hexs(&d.tx.to_bytes()).into()));
            o.push(("fee".into(), d.fee.map(Rv::Amount).into()));
            if let Some(loc) = d.location {
                o.push(("blockhash".into(), hexs(&loc.block).into()));
                o.push(("confirmations".into(), d.confirmations.into()));
                o.push(("time".into(), d.block_time.into()));
                o.push(("blocktime".into(), d.block_time.into()));
            }
            Rv::Obj(o)
        }
        "sendrawtransaction" => {
            let raw = hex::decode(p.str(0, "hexstring")?.trim()).map_err(|_| {
                RpcError::new(
                    RPC_DESERIALIZATION_ERROR,
                    "TX decode failed. Make sure the tx has at least one input.",
                )
            })?;
            match crate::rest::submit_raw(n, &raw).await {
                Ok(id) => hexs(&id).into(),
                // Bitcoin Core answers with the txid when the transaction
                // is in the mempool already.
                Err(e) if e.code == "already_known" => {
                    let id = Transaction::from_bytes(&raw)
                        .map(|t| t.txid())
                        .map_err(|e| RpcError::new(RPC_DESERIALIZATION_ERROR, e.to_string()))?;
                    hexs(&id).into()
                }
                Err(e) => return Err(e.into()),
            }
        }
        "gettxout" => {
            let o = OutPoint {
                txid: p.hash(0, "txid")?,
                index: u32::try_from(p.u64(1, "n")?)
                    .map_err(|_| RpcError::new(RPC_INVALID_PARAMETER, "n out of range"))?,
            };
            let include_mempool = match p.get(2) {
                None => true,
                Some(v) => v.as_bool().ok_or_else(|| {
                    RpcError::new(RPC_TYPE_ERROR, "include_mempool must be a boolean")
                })?,
            };
            let tip = chain.tip();
            if include_mempool {
                let mp = n.mempool.lock();
                if mp.spender(&o).is_some() {
                    return Ok(Rv::Null);
                }
                if let Some(out) = mp.output(&o)
                    && out.is_spendable()
                {
                    return Ok(obj! {
                        "bestblock" => hexs(&tip.hash),
                        "confirmations" => 0u64,
                        "value" => Rv::Amount(out.value()),
                        "scriptPubKey" => script_pub_key(n, out),
                        "coinbase" => false,
                    });
                }
            }
            match chain.utxo(&o).map_err(internal)? {
                None => Rv::Null,
                Some(u) => obj! {
                    "bestblock" => hexs(&tip.hash),
                    "confirmations" => (tip.height() + 1).saturating_sub(u.height),
                    "value" => Rv::Amount(u.output.value()),
                    "scriptPubKey" => script_pub_key(n, &u.output),
                    // There is no coinbase transaction; this marks a reward
                    // output created by consensus, which matures like one.
                    "coinbase" => u.reward,
                },
            }
        }
        "getmempoolinfo" => {
            let mp = n.mempool.lock();
            let total_fee = mp.total_fee();
            let min = mp.policy().min_relay_fee_per_kb;
            let mut info = obj! {
                "loaded" => true,
                "size" => mp.len(),
                "bytes" => mp.bytes(),
                "usage" => mp.bytes(),
                "total_fee" => Rv::Amount(total_fee),
                "maxmempool" => mp.policy().max_pool_bytes,
                "mempoolminfee" => Rv::Amount(min),
                "minrelaytxfee" => Rv::Amount(min),
                "incrementalrelayfee" => Rv::Amount(min),
                "unbroadcastcount" => 0u64,
                "fullrbf" => true,
            };
            if mp.adaptive().is_some()
                && let Rv::Obj(fields) = &mut info
            {
                let quote = crate::rest::fee_quote(&mp);
                fields.push(("adaptive".into(), Rv::from_value(&quote["adaptive"])));
            }
            info
        }
        "getrawmempool" => {
            let verbose = p.verbosity(0, 0)? != 0;
            let mp = n.mempool.lock();
            let entries = mp.by_rate();
            if !verbose {
                Rv::Arr(entries.iter().map(|e| hexs(&e.txid).into()).collect())
            } else {
                Rv::Obj(
                    entries
                        .iter()
                        .map(|e| {
                            (
                                hexs(&e.txid),
                                obj! {
                                    "vsize" => e.size,
                                    "weight" => e.size,
                                    "time" => e.added,
                                    "fees" => obj! {
                                        "base" => Rv::Amount(e.fee),
                                        "modified" => Rv::Amount(e.fee),
                                    },
                                    "depends" => Rv::Arr(
                                        e.parents.iter().map(|x| hexs(x).into()).collect()
                                    ),
                                    "wtxid" => hexs(&e.wtxid),
                                    "bip125-replaceable" => true,
                                },
                            )
                        })
                        .collect(),
                )
            }
        }
        "estimatesmartfee" => {
            let target = p.u64(0, "conf_target")?;
            if !(1..=1008).contains(&target) {
                return Err(RpcError::new(
                    RPC_INVALID_PARAMETER,
                    "Invalid conf_target, must be between 1 and 1008",
                ));
            }
            let per_kb = n
                .mempool
                .lock()
                .fee_per_kb_within(target as usize, Node::template_tx_room());
            obj! {
                "feerate" => Rv::Amount(per_kb),
                "blocks" => target,
            }
        }
        "validateaddress" => {
            let s = p.str(0, "address")?;
            match Address::decode_for(chain.params().network, s) {
                Ok(a) => obj! {
                    "isvalid" => true,
                    "address" => a.encode(),
                    "scriptPubKey" => hexs(&a.commitment),
                    "isscript" => false,
                    "iswitness" => false,
                },
                Err(e) => obj! {
                    "isvalid" => false,
                    "error" => e.to_string(),
                },
            }
        }
        "getnetworkinfo" => {
            let st = n.net.status();
            let caps = n.options.capabilities;
            let min = n.mempool.lock().policy().min_relay_fee_per_kb;
            obj! {
                "version" => version_number(),
                "subversion" => format!("/{}/", USER_AGENT.replace('/', ":")),
                "protocolversion" => qubiqoin_p2p::session::PROTOCOL_VERSION as u32,
                "localservices" => format!("{:016x}", caps.bits()),
                "localservicesnames" => Rv::Arr(
                    crate::node::cap_names(caps).into_iter().map(Rv::from).collect()
                ),
                "localrelay" => true,
                "timeoffset" => 0u64,
                "networkactive" => true,
                "connections" => st.outbound + st.inbound,
                "connections_in" => st.inbound,
                "connections_out" => st.outbound,
                "relayfee" => Rv::Amount(min),
                "incrementalfee" => Rv::Amount(min),
                // Never listed: no response of this node contains an address.
                "localaddresses" => Rv::Arr(vec![]),
                "warnings" => "",
            }
        }
        "getpeerinfo" => {
            if n.options.public_api {
                return Err(RpcError::new(
                    RPC_MISC_ERROR,
                    "this node serves the public API only; getpeerinfo is turned off (getconnectioncount gives the count)",
                ));
            }
            let now_hour = qubiqoin_p2p::message::round_to_hour(qubiqoin_core::now());
            Rv::Arr(
                n.net
                    .public_peers()
                    .iter()
                    .map(|peer| {
                        obj! {
                            "id" => peer.id.clone(),
                            "inbound" => peer.inbound,
                            "subver" => peer.user_agent.clone(),
                            "services" => format!("{:016x}", peer.capabilities.bits()),
                            "servicesnames" => Rv::Arr(
                                crate::node::cap_names(peer.capabilities).into_iter().map(Rv::from).collect()
                            ),
                            "conntime" => peer.connected_since,
                            "connected_for" => now_hour.saturating_sub(peer.connected_since),
                            // Milliseconds, rounded up to a multiple of 10.
                            "pingtime_ms" => peer.latency_ms,
                            "startingheight" => peer.height,
                            "synced_blocks" => peer.height,
                            "connection_type" => if peer.inbound {
                                "inbound"
                            } else {
                                "outbound-full-relay"
                            },
                        }
                    })
                    .collect(),
            )
        }
        "getconnectioncount" => n.net.ready_peers().len().into(),
        "getmininginfo" => {
            let tip = chain.tip();
            obj! {
                "blocks" => tip.height(),
                "difficulty" => tip.header.difficulty.to_string(),
                "networkhashps" => hashps(n, 120),
                "pooledtx" => n.mempool.lock().len(),
                "chain" => chain.params().network.as_str(),
                "sharedifficulty" => qubiqoin_core::reward::share_difficulty(tip.header.difficulty).to_string(),
                "pendingshares" => n.shares.lock().shares.len(),
                "rewardpool" => Rv::Amount(chain.pool().map_err(internal)?),
                "subsidy" => Rv::Amount(qubiqoin_core::emission::subsidy(tip.height() + 1)),
                "warnings" => "",
            }
        }
        "getnetworkhashps" => {
            let nblocks = match p.get(0) {
                None => 120,
                Some(v) => v.as_u64().filter(|x| *x > 0).ok_or_else(|| {
                    RpcError::new(RPC_INVALID_PARAMETER, "nblocks must be positive")
                })?,
            };
            hashps(n, nblocks.min(10_000) as usize).into()
        }
        "uptime" => n.started.elapsed().as_secs().into(),
        "help" => match p.get(0) {
            None => {
                let mut s = String::from("== Blockchain, mempool, network, mining, names ==\n");
                for (name, _) in METHODS {
                    s.push_str(name);
                    s.push('\n');
                }
                s.into()
            }
            Some(v) => {
                let name = v
                    .as_str()
                    .ok_or_else(|| RpcError::new(RPC_TYPE_ERROR, "command must be a string"))?;
                match METHODS.iter().find(|(m, _)| *m == name) {
                    Some((_, text)) => (*text).into(),
                    None => format!("help: unknown command: {name}").into(),
                }
            }
        },
        "name_resolve" => {
            let name = parse_name(p.str(0, "name")?)?;
            let v = crate::rest::name_value(n, &name)?;
            match (v["state"].as_str(), v["target"].as_str()) {
                (Some("active"), Some(target)) => target.into(),
                _ => {
                    return Err(RpcError::new(
                        RPC_INVALID_ADDRESS_OR_KEY,
                        "the name is not active",
                    ));
                }
            }
        }
        "name_info" => {
            let name = parse_name(p.str(0, "name")?)?;
            let v = crate::rest::name_value(n, &name)?;
            let mut o = Vec::new();
            for k in [
                "name",
                "state",
                "registrable",
                "owner",
                "target",
                "outpoint",
                "registered",
                "expiry",
                "grace_end",
                "updated_height",
            ] {
                o.push((k.to_string(), Rv::from_value(&v[k])));
            }
            o.push((
                "fee_to_register".into(),
                Rv::Amount(v["fee_to_register"].as_u64().unwrap_or(0)),
            ));
            Rv::Obj(o)
        }
        "name_history" => {
            let name = parse_name(p.str(0, "name")?)?;
            Rv::Arr(
                crate::rest::name_history_value(n, &name)?
                    .iter()
                    .map(Rv::from_value)
                    .collect(),
            )
        }
        "name_list" => {
            let owner = match p.get(0) {
                None => None,
                Some(v) => {
                    let s = v
                        .as_str()
                        .ok_or_else(|| RpcError::new(RPC_TYPE_ERROR, "owner must be a string"))?;
                    Some(
                        crate::rest::parse_address(n, s)
                            .map_err(|e| RpcError::new(RPC_INVALID_ADDRESS_OR_KEY, e.message))?,
                    )
                }
            };
            let (names, _) =
                crate::rest::names_value(n, owner.as_ref(), 0, crate::rest::MAX_LIMIT)?;
            Rv::Arr(names.iter().map(Rv::from_value).collect())
        }
        _ => return Err(RpcError::new(RPC_METHOD_NOT_FOUND, "Method not found")),
    })
}

/// `major * 10000 + minor * 100 + patch`, as Bitcoin Core numbers versions.
fn version_number() -> u64 {
    let mut parts = env!("CARGO_PKG_VERSION")
        .split('.')
        .map(|p| p.parse::<u64>().unwrap_or(0));
    let (a, b, c) = (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    );
    a * 10_000 + b * 100 + c
}

/// One request: (response text, HTTP status of the legacy form).
async fn one(n: &Arc<Node>, req: &Value, client: Option<std::net::IpAddr>) -> (String, StatusCode) {
    let id = Rv::from_value(req.get("id").unwrap_or(&Value::Null));
    let v2 = req.get("jsonrpc").and_then(Value::as_str) == Some("2.0");
    let result: Rr = async {
        let method = req
            .get("method")
            .and_then(Value::as_str)
            .ok_or_else(|| RpcError::new(RPC_INVALID_REQUEST, "Missing method"))?;
        if let (Some(class), Some(ip)) = (crate::guard::Class::rpc_method(method), client)
            && !n.guard.allow(ip, class)
        {
            return Err(RpcError::new(
                RPC_LIMIT_EXCEEDED,
                "too many requests from your address; slow down",
            ));
        }
        let empty = Vec::new();
        let params = match req.get("params") {
            None | Some(Value::Null) => &empty,
            Some(Value::Array(a)) => a,
            Some(_) => {
                return Err(RpcError::new(
                    RPC_INVALID_REQUEST,
                    "Params must be an array (named parameters are not supported)",
                ));
            }
        };
        call(n, method, params).await
    }
    .await;
    let mut out = String::new();
    match (&result, v2) {
        (Ok(r), true) => {
            Rv::Obj(vec![
                ("jsonrpc".into(), "2.0".into()),
                ("result".into(), r.clone()),
                ("id".into(), id),
            ])
            .write(&mut out);
        }
        (Ok(r), false) => {
            Rv::Obj(vec![
                ("result".into(), r.clone()),
                ("error".into(), Rv::Null),
                ("id".into(), id),
            ])
            .write(&mut out);
        }
        (Err(e), _) => {
            let err = obj! {"code" => e.code, "message" => e.message.clone()};
            let mut fields = Vec::new();
            if v2 {
                fields.push(("jsonrpc".to_string(), Rv::from("2.0")));
            } else {
                fields.push(("result".to_string(), Rv::Null));
            }
            fields.push(("error".into(), err));
            fields.push(("id".into(), id));
            Rv::Obj(fields).write(&mut out);
        }
    }
    let status = match (&result, v2) {
        (Ok(_), _) | (Err(_), true) => StatusCode::OK,
        (Err(e), false) if e.code == RPC_METHOD_NOT_FOUND => StatusCode::NOT_FOUND,
        (Err(e), false) if e.code == RPC_INVALID_REQUEST => StatusCode::BAD_REQUEST,
        (Err(_), false) => StatusCode::INTERNAL_SERVER_ERROR,
    };
    (out, status)
}

fn respond(status: StatusCode, body: String) -> Response {
    (status, [(header::CONTENT_TYPE, "application/json")], body).into_response()
}

pub async fn json_rpc(
    State(n): State<Arc<Node>>,
    axum::extract::ConnectInfo(peer): axum::extract::ConnectInfo<std::net::SocketAddr>,
    h: HeaderMap,
    body: Bytes,
) -> Response {
    let client = n.guard.client(peer, &h);
    let req: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => {
            let err = obj! {
                "result" => Rv::Null,
                "error" => obj! {"code" => RPC_PARSE_ERROR, "message" => "Parse error"},
                "id" => Rv::Null,
            };
            return respond(StatusCode::BAD_REQUEST, err.to_json_string());
        }
    };
    match &req {
        Value::Array(batch) => {
            if batch.is_empty() || batch.len() > MAX_BATCH {
                let err = obj! {
                    "result" => Rv::Null,
                    "error" => obj! {
                        "code" => RPC_INVALID_REQUEST,
                        "message" => format!("a batch holds 1 to {MAX_BATCH} requests"),
                    },
                    "id" => Rv::Null,
                };
                return respond(StatusCode::BAD_REQUEST, err.to_json_string());
            }
            let mut out = String::from("[");
            for (i, r) in batch.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&one(&n, r, client).await.0);
            }
            out.push(']');
            respond(StatusCode::OK, out)
        }
        Value::Object(_) => {
            let (body, status) = one(&n, &req, client).await;
            respond(status, body)
        }
        _ => {
            let err = obj! {
                "result" => Rv::Null,
                "error" => obj! {
                    "code" => RPC_INVALID_REQUEST,
                    "message" => "Top-level object parse error",
                },
                "id" => Rv::Null,
            };
            respond(StatusCode::BAD_REQUEST, err.to_json_string())
        }
    }
}

/// One QBQ in qubit, for callers that build amounts.
pub const QBQ: u64 = COIN;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_have_exactly_eight_fractional_digits_and_never_touch_a_float() {
        for (qubit, text) in [
            (0u64, "0.00000000"),
            (1, "0.00000001"),
            (1_000, "0.00001000"),
            (COIN, "1.00000000"),
            (5 * COIN, "5.00000000"),
            (123_456_789, "1.23456789"),
            // 2^53 + 1 qubit: not representable in a binary float.
            (9_007_199_254_740_993, "90071992.54740993"),
            (2_100_000_000_000_000, "21000000.00000000"),
            (u64::MAX, "184467440737.09551615"),
        ] {
            assert_eq!(Rv::Amount(qubit).to_json_string(), text);
        }
    }

    #[test]
    fn objects_keep_their_order_and_escape_their_strings() {
        let v = obj! {
            "b" => 1u64,
            "a" => "x\"y\n<script>",
            "amount" => Rv::Amount(150_000_000),
            "big" => u128::MAX,
            "none" => Option::<u64>::None,
            "list" => Rv::Arr(vec![true.into(), Rv::Null]),
        };
        let s = v.to_json_string();
        assert_eq!(
            s,
            r#"{"b":1,"a":"x\"y\n<script>","amount":1.50000000,"big":340282366920938463463374607431768211455,"none":null,"list":[true,null]}"#
        );
        // It is JSON all the same.
        let parsed: Value = serde_json::from_str(&s).unwrap();
        assert_eq!(parsed["a"], "x\"y\n<script>");
    }

    #[test]
    fn every_documented_method_has_help() {
        for m in [
            "getblockchaininfo",
            "getblockcount",
            "getbestblockhash",
            "getblockhash",
            "getblock",
            "getblockheader",
            "getrawtransaction",
            "sendrawtransaction",
            "gettxout",
            "getmempoolinfo",
            "getrawmempool",
            "estimatesmartfee",
            "validateaddress",
            "getnetworkinfo",
            "getpeerinfo",
            "getconnectioncount",
            "getmininginfo",
            "getnetworkhashps",
            "uptime",
            "help",
            "name_resolve",
            "name_info",
            "name_history",
            "name_list",
        ] {
            assert!(METHODS.iter().any(|(name, _)| *name == m), "{m}");
        }
        assert_eq!(METHODS.len(), 24);
    }

    #[test]
    fn rejections_map_to_bitcoin_cores_codes() {
        let e: RpcError = ApiError::new(StatusCode::BAD_REQUEST, "missing_inputs", "x").into();
        assert_eq!(e.code, RPC_VERIFY_ERROR);
        let e: RpcError = ApiError::new(StatusCode::BAD_REQUEST, "already_confirmed", "x").into();
        assert_eq!(e.code, RPC_VERIFY_ALREADY_IN_CHAIN);
        let e: RpcError = ApiError::new(StatusCode::BAD_REQUEST, "fee_too_low", "x").into();
        assert_eq!(e.code, RPC_VERIFY_REJECTED);
        let e: RpcError = ApiError::new(StatusCode::BAD_REQUEST, "decode", "x").into();
        assert_eq!(e.code, RPC_DESERIALIZATION_ERROR);
        let e: RpcError = ApiError::not_in_this_mode().into();
        assert_eq!(e.code, RPC_MISC_ERROR);
        assert_eq!(version_number(), {
            let v: Vec<u64> = env!("CARGO_PKG_VERSION")
                .split('.')
                .map(|x| x.parse().unwrap())
                .collect();
            v[0] * 10_000 + v[1] * 100 + v[2]
        });
    }
}
