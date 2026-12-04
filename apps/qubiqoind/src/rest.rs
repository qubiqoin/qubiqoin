// Derived from Genoryn Krypton (kryptond/src/rpc.rs: the REST handlers);
// see NOTICE.

//! The REST handlers of `docs/spec/api.md` section 2.
//!
//! Amounts are integers in qubit. Hashes are lower-case hex, addresses
//! Bech32m. Values that can exceed 2^53 (difficulty, work) are decimal
//! strings. Archive endpoints answer 501 `not_available_in_this_mode` on a
//! node whose store has no archive indexes.

use crate::api::{ApiError, R};
use crate::chain::{ArchiveResult, BlockInfo, ChainStore, TxLocation};
use crate::mempool::TxReject;
use crate::mining::MiningError;
use crate::node::{Node, TxOrigin, USER_AGENT};
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use qubiqoin_core::address::Address;
use qubiqoin_core::consensus::{Utxo, median_time_past};
use qubiqoin_core::emission::{self, subsidy};
use qubiqoin_core::mmr::MmrNode;
use qubiqoin_core::reward;
use qubiqoin_core::tx::{NameOp, TxOut};
use qubiqoin_core::{Block, BlockHeader, Hash32, OutPoint, Transaction};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

pub type S = State<Arc<Node>>;

/// Default and largest page of a listing.
pub const DEFAULT_LIMIT: usize = 50;
pub const MAX_LIMIT: usize = 200;

fn ise(e: impl std::fmt::Display) -> ApiError {
    ApiError::internal(e)
}

pub fn parse_hash(s: &str) -> R<Hash32> {
    if s.len() != 64 {
        return Err(ApiError::bad("expected 64 hex characters"));
    }
    hex::decode(s)
        .ok()
        .and_then(|v| v.try_into().ok())
        .ok_or_else(|| ApiError::bad("expected 64 hex characters"))
}

pub fn address_of(n: &Node, commitment: &Hash32) -> String {
    Address::new(n.chain.params().network, *commitment).encode()
}

pub fn parse_address(n: &Node, s: &str) -> R<Hash32> {
    Address::decode_for(n.chain.params().network, s)
        .map(|a| a.commitment)
        .map_err(|e| ApiError::bad(format!("address: {e}")))
}

/// Unwraps an archive query: 501 on a node without the archive indexes.
pub fn arch<T>(r: ArchiveResult<T>) -> R<T> {
    match r {
        Ok(Ok(v)) => Ok(v),
        Ok(Err(_)) => Err(ApiError::not_in_this_mode()),
        Err(e) => Err(ise(e)),
    }
}

/// A block named by its height or its hash.
pub fn block_hash_of(chain: &dyn ChainStore, id: &str) -> R<Hash32> {
    if id.len() == 64 {
        return parse_hash(id);
    }
    let height: u64 = id
        .parse()
        .map_err(|_| ApiError::bad("expected a height or a 64-character block hash"))?;
    chain
        .main_hash(height)
        .map_err(ise)?
        .ok_or_else(|| ApiError::not_found("no block at that height"))
}

#[derive(Deserialize, Default)]
pub struct PageQ {
    pub limit: Option<usize>,
    pub cursor: Option<String>,
}

impl PageQ {
    /// (offset, limit). The cursor is opaque to clients; here it is the
    /// offset of the next entry.
    pub fn resolve(&self) -> R<(u64, usize)> {
        let limit = self.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
        let offset = match self.cursor.as_deref() {
            None | Some("") => 0,
            Some(c) => c
                .parse::<u64>()
                .map_err(|_| ApiError::bad("unknown cursor"))?,
        };
        Ok((offset, limit))
    }
}

pub fn cursor(next: Option<u64>) -> Value {
    match next {
        Some(n) => json!(n.to_string()),
        None => Value::Null,
    }
}

pub fn kind_name(o: &TxOut) -> &'static str {
    match o {
        TxOut::Pay { .. } => "pay",
        TxOut::Data { .. } => "data",
        TxOut::NameCommit { .. } => "name_commit",
        TxOut::Name { .. } => "name",
    }
}

pub fn op_name(op: &NameOp) -> &'static str {
    match op {
        NameOp::Register { .. } => "register",
        NameOp::Update => "update",
        NameOp::Renew => "renew",
    }
}

pub fn op_code_name(code: u8) -> &'static str {
    match code {
        0 => "register",
        1 => "update",
        _ => "renew",
    }
}

// ---------------------------------------------------------------------------
// Chain
// ---------------------------------------------------------------------------

pub fn capabilities_json(n: &Node) -> Value {
    json!(crate::node::cap_names(n.options.capabilities))
}

pub fn info_value(n: &Node) -> Value {
    let tip = n.chain.tip();
    let p = n.chain.params();
    let history = n
        .chain
        .recent_history(qubiqoin_core::params::MEDIAN_TIME_WINDOW)
        .unwrap_or_default();
    let (hashrate, block_time_avg) = {
        let s = n.stats.lock();
        (
            s.hashrate(60),
            s.block_time_avg(crate::stats::BLOCK_TIME_WINDOW),
        )
    };
    let (count, bytes) = {
        let mp = n.mempool.lock();
        (mp.len(), mp.bytes())
    };
    json!({
        "network": p.network.as_str(),
        "chain_id": p.chain_id,
        "version": USER_AGENT,
        "capabilities": capabilities_json(n),
        "height": tip.height(),
        "tip": hex::encode(tip.hash),
        "genesis": hex::encode(n.chain.genesis_hash()),
        "median_time": median_time_past(&history),
        "difficulty": tip.header.difficulty.to_string(),
        "hashrate": hashrate,
        "block_time_avg": block_time_avg,
        "peers": n.net.ready_peers().len(),
        "mempool": {"count": count, "bytes": bytes},
        "pool": n.chain.pool().unwrap_or(0),
        "issued": emission::issued_through(tip.height()),
        "subsidy": subsidy(tip.height() + 1),
        "qid_open_height": p.qid_open_height,
        "synced": n.synced(),
        "best_peer_height": n.best_peer_height(),
    })
}

pub async fn info(State(n): S) -> Json<Value> {
    Json(info_value(&n))
}

/// Height of the next block whose subsidy is lower than the one before.
pub fn next_halving_height(height: u64) -> u64 {
    let era = height.saturating_sub(1) / emission::HALVING_INTERVAL;
    (era + 1)
        .saturating_mul(emission::HALVING_INTERVAL)
        .saturating_add(1)
}

pub async fn supply(State(n): S) -> R<Json<Value>> {
    let s = n.chain.supply().map_err(ise)?;
    Ok(Json(json!({
        "height": s.height,
        "issued": s.issued,
        "pool": s.pool,
        "unpaid_credits": s.unpaid_credits,
        "utxo_total": s.utxo_total,
        "immature_rewards": s.immature_rewards,
        "max_supply": emission::MAX_SUPPLY,
        "subsidy": subsidy(s.height + 1),
        "next_halving_height": next_halving_height(s.height + 1),
    })))
}

pub fn header_json(h: &BlockHeader, work: u128) -> R<Value> {
    let mut v = serde_json::to_value(h).map_err(ise)?;
    if let Some(o) = v.as_object_mut() {
        o.insert("hash".into(), json!(hex::encode(h.hash())));
        o.insert("work".into(), json!(work.to_string()));
    }
    Ok(v)
}

pub async fn header_one(State(n): S, Path(id): Path<String>) -> R<Json<Value>> {
    let hash = block_hash_of(&*n.chain, &id)?;
    let rec = n
        .chain
        .header_record(&hash)
        .map_err(ise)?
        .ok_or_else(|| ApiError::not_found("header not found"))?;
    Ok(Json(header_json(&rec.header, rec.work)?))
}

#[derive(Deserialize)]
pub struct RangeQ {
    from: Option<u64>,
    count: Option<u64>,
}

pub async fn headers_raw(State(n): S, Query(q): Query<RangeQ>) -> R<Json<Value>> {
    let from = q.from.unwrap_or(0);
    let count = q.count.unwrap_or(2000).min(2000);
    let tip = n.chain.tip().height();
    let mut out = Vec::new();
    let mut h = from;
    while h <= tip && (out.len() as u64) < count {
        match n.chain.header_at(h).map_err(ise)? {
            Some(hd) => out.push(hex::encode(hd.to_bytes())),
            None => break,
        }
        h += 1;
    }
    Ok(Json(
        json!({"from": from, "count": out.len(), "headers": out}),
    ))
}

/// The fee of every transaction of a block, from what the block spent.
pub fn tx_fees(block: &Block, info: Option<&BlockInfo>) -> Vec<Option<u64>> {
    let mut known: HashMap<OutPoint, u64> = HashMap::new();
    if let Some(i) = info {
        for (o, u) in &i.spent {
            known.insert(*o, u.output.value());
        }
    }
    let mut fees = Vec::with_capacity(block.txs.len());
    for tx in &block.txs {
        let mut input: Option<u64> = Some(0);
        for i in &tx.inputs {
            input = match (input, known.get(i)) {
                (Some(a), Some(v)) => a.checked_add(*v),
                _ => None,
            };
        }
        let out = tx.output_value();
        fees.push(match (input, out) {
            (Some(i), Some(o)) => i.checked_sub(o),
            _ => None,
        });
        let txid = tx.txid();
        for (j, o) in tx.outputs.iter().enumerate() {
            known.insert(
                OutPoint {
                    txid,
                    index: j as u32,
                },
                o.value(),
            );
        }
    }
    fees
}

pub fn payouts_json(n: &Node, block: &Block, main: bool) -> R<Vec<Value>> {
    if !main {
        return Ok(vec![]);
    }
    let payouts = n.chain.payouts_at(block.header.height).map_err(ise)?;
    Ok(payouts
        .iter()
        .enumerate()
        .map(|(j, p)| {
            let o = reward::payout_outpoint(&block.header.prev, block.header.height, j as u32);
            json!({
                "index": j,
                "address": address_of(n, &p.owner),
                "value": p.value,
                "outpoint": crate::namemarket::format_outpoint(&o),
            })
        })
        .collect())
}

pub async fn block_one(State(n): S, Path(id): Path<String>) -> R<Json<Value>> {
    let hash = block_hash_of(&*n.chain, &id)?;
    let rec = n
        .chain
        .header_record(&hash)
        .map_err(ise)?
        .ok_or_else(|| ApiError::not_found("block not found"))?;
    let Some(b) = n.chain.block(&hash).map_err(ise)? else {
        // The header is known but the body is not kept (a pruned node).
        return Err(ApiError::not_in_this_mode());
    };
    let info = n.chain.block_info(&hash).map_err(ise)?;
    let tip = n.chain.tip().height();
    let main = n.chain.is_main(&hash).map_err(ise)?;
    let confirmations = if main {
        (tip + 1).saturating_sub(b.header.height)
    } else {
        0
    };
    let fees = tx_fees(&b, info.as_ref());
    let txs: Vec<Value> = b
        .txs
        .iter()
        .zip(&fees)
        .map(|(t, fee)| {
            json!({
                "txid": hex::encode(t.txid()),
                "fee": fee,
                "size": t.size(),
                "inputs": t.inputs.len(),
                "outputs": t.outputs.len(),
            })
        })
        .collect();
    let mut miners: Vec<&Hash32> = b.shares.iter().map(|s| &s.miner).collect();
    miners.sort();
    miners.dedup();
    let mut v = header_json(&b.header, rec.work)?;
    if let Some(o) = v.as_object_mut() {
        o.insert(
            "size".into(),
            json!(info.as_ref().map_or_else(|| b.encoded_len(), |i| i.size)),
        );
        o.insert("confirmations".into(), json!(confirmations));
        o.insert(
            "miner_address".into(),
            json!(address_of(&n, &b.header.miner)),
        );
        o.insert("shares".into(), json!(b.shares.len()));
        o.insert("share_miners".into(), json!(miners.len()));
        o.insert("txs".into(), json!(txs));
        o.insert("payouts".into(), json!(payouts_json(&n, &b, main)?));
        o.insert("fees".into(), json!(info.as_ref().map(|i| i.fees)));
        o.insert("subsidy".into(), json!(subsidy(b.header.height)));
        o.insert(
            "pool_after".into(),
            json!(info.as_ref().map(|i| i.pool_after)),
        );
    }
    Ok(Json(v))
}

fn binary(v: Vec<u8>) -> Response {
    ([(header::CONTENT_TYPE, "application/octet-stream")], v).into_response()
}

pub async fn raw_block(State(n): S, Path(id): Path<String>) -> R<Response> {
    let hash = block_hash_of(&*n.chain, &id)?;
    match n.chain.block(&hash).map_err(ise)? {
        Some(b) => Ok(binary(b.to_bytes())),
        None if n.chain.header_record(&hash).map_err(ise)?.is_some() => {
            Err(ApiError::not_in_this_mode())
        }
        None => Err(ApiError::not_found("block not found")),
    }
}

#[derive(Deserialize)]
pub struct BlocksQ {
    before: Option<u64>,
    limit: Option<usize>,
}

pub async fn blocks_list(State(n): S, Query(q): Query<BlocksQ>) -> R<Json<Value>> {
    let tip = n.chain.tip().height();
    let limit = q.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    // `before` is exclusive: the newest block listed is `before - 1`.
    let mut h = match q.before {
        Some(0) => return Ok(Json(json!({"blocks": [], "next": Value::Null}))),
        Some(b) => (b - 1).min(tip),
        None => tip,
    };
    let node = n.clone();
    let v = tokio::task::spawn_blocking(move || -> R<Value> {
        let mut out = Vec::new();
        while let Some(hash) = node.chain.main_hash(h).map_err(ise)? {
            let Some(rec) = node.chain.header_record(&hash).map_err(ise)? else {
                break;
            };
            let info = node.chain.block_info(&hash).map_err(ise)?;
            out.push(json!({
                "height": h,
                "hash": hex::encode(hash),
                "time": rec.header.timestamp,
                "difficulty": rec.header.difficulty.to_string(),
                "miner": address_of(&node, &rec.header.miner),
                "txs": info.as_ref().map(|i| i.n_txs),
                "shares": info.as_ref().map(|i| i.n_shares),
                "size": info.as_ref().map(|i| i.size),
                "fees": info.as_ref().map(|i| i.fees),
                "subsidy": subsidy(h),
            }));
            if h == 0 || out.len() >= limit {
                break;
            }
            h -= 1;
        }
        let next = if h == 0 { Value::Null } else { json!(h) };
        Ok(json!({"blocks": out, "next": next}))
    })
    .await
    .map_err(ise)??;
    Ok(Json(v))
}

/// A transaction with what is known about where it is and what it spends.
pub struct TxDetail {
    pub tx: Arc<Transaction>,
    /// The output each input spends, where it can be resolved.
    pub spent: Vec<Option<Utxo>>,
    pub fee: Option<u64>,
    pub location: Option<TxLocation>,
    /// Timestamp of the block that holds it.
    pub block_time: Option<u64>,
    pub confirmations: u64,
}

/// Finds a transaction in the mempool or on the main chain.
pub fn load_tx(n: &Node, txid: &Hash32) -> R<Option<TxDetail>> {
    if let Some(e) = n.mempool.lock().get(txid) {
        return Ok(Some(TxDetail {
            tx: e.tx.clone(),
            spent: e
                .effects
                .spent
                .iter()
                .map(|(_, u)| Some(u.clone()))
                .collect(),
            fee: Some(e.fee),
            location: None,
            block_time: None,
            confirmations: 0,
        }));
    }
    let Some(loc) = n.chain.tx_location(txid).map_err(ise)? else {
        return Ok(None);
    };
    let Some(block) = n.chain.block(&loc.block).map_err(ise)? else {
        return Err(ApiError::not_in_this_mode());
    };
    let Some(tx) = block.txs.get(loc.index as usize).cloned() else {
        return Err(ise("transaction index points outside its block"));
    };
    let info = n.chain.block_info(&loc.block).map_err(ise)?;
    let mut known: HashMap<OutPoint, Utxo> = HashMap::new();
    if let Some(i) = &info {
        for (o, u) in &i.spent {
            known.insert(*o, u.clone());
        }
    }
    for t in block.txs.iter().take(loc.index as usize) {
        let id = t.txid();
        for (j, out) in t.outputs.iter().enumerate() {
            known.insert(
                OutPoint {
                    txid: id,
                    index: j as u32,
                },
                Utxo {
                    output: out.clone(),
                    height: loc.height,
                    reward: false,
                },
            );
        }
    }
    let spent: Vec<Option<Utxo>> = tx.inputs.iter().map(|i| known.get(i).cloned()).collect();
    let fee = spent
        .iter()
        .try_fold(0u64, |a, u| a.checked_add(u.as_ref()?.output.value()))
        .and_then(|i| i.checked_sub(tx.output_value()?));
    let tip = n.chain.tip().height();
    Ok(Some(TxDetail {
        tx: Arc::new(tx),
        spent,
        fee,
        location: Some(loc),
        block_time: Some(block.header.timestamp),
        confirmations: (tip + 1).saturating_sub(loc.height),
    }))
}

/// Who spends an output: a pending transaction, or (archive) a confirmed one.
fn spent_by(n: &Node, o: &OutPoint) -> R<Option<Hash32>> {
    if let Some(id) = n.mempool.lock().spender(o) {
        return Ok(Some(id));
    }
    match n.chain.spent_by(o).map_err(ise)? {
        Ok(v) => Ok(v),
        Err(_) => Ok(None),
    }
}

pub fn output_json(n: &Node, index: usize, out: &TxOut) -> Value {
    let (name, op, target) = match out {
        TxOut::Name {
            name, op, target, ..
        } => (
            Some(String::from_utf8_lossy(name).into_owned()),
            Some(op_name(op)),
            Some(address_of(n, target)),
        ),
        _ => (None, None, None),
    };
    json!({
        "index": index,
        "kind": kind_name(out),
        "value": out.value(),
        "address": out.commitment().map(|c| address_of(n, c)),
        "name": name,
        "op": op,
        "target": target,
        "data": match out {
            TxOut::Data { payload } => Some(hex::encode(payload)),
            _ => None,
        },
    })
}

pub async fn tx_one(State(n): S, Path(x): Path<String>) -> R<Json<Value>> {
    let txid = parse_hash(&x)?;
    let d = load_tx(&n, &txid)?.ok_or_else(|| ApiError::not_found("transaction not found"))?;
    let inputs: Vec<Value> = d
        .tx
        .inputs
        .iter()
        .zip(&d.tx.witnesses)
        .zip(&d.spent)
        .map(|((i, w), s)| {
            json!({
                "txid": hex::encode(i.txid),
                "index": i.index,
                "value": s.as_ref().map(|u| u.output.value()),
                "address": s.as_ref().and_then(|u| u.output.commitment()).map(|c| address_of(&n, c)),
                "kind": s.as_ref().map(|u| kind_name(&u.output)),
                "reward": s.as_ref().map(|u| u.reward),
                "branch": w.branch,
                "signers": w.auths.len(),
            })
        })
        .collect();
    let mut outputs = Vec::with_capacity(d.tx.outputs.len());
    for (j, out) in d.tx.outputs.iter().enumerate() {
        let mut v = output_json(&n, j, out);
        let o = OutPoint {
            txid,
            index: j as u32,
        };
        let by = if out.is_spendable() {
            spent_by(&n, &o)?
        } else {
            None
        };
        if let Some(m) = v.as_object_mut() {
            m.insert("spent_by".into(), json!(by.map(hex::encode)));
        }
        outputs.push(v);
    }
    Ok(Json(json!({
        "txid": x,
        "wtxid": hex::encode(d.tx.wtxid()),
        "size": d.tx.size(),
        "fee": d.fee,
        "status": if d.location.is_some() { "confirmed" } else { "mempool" },
        "height": d.location.map(|l| l.height),
        "block": d.location.map(|l| hex::encode(l.block)),
        "confirmations": d.confirmations,
        "inputs": inputs,
        "outputs": outputs,
    })))
}

pub async fn raw_tx(State(n): S, Path(x): Path<String>) -> R<Json<Value>> {
    let txid = parse_hash(&x)?;
    let d = load_tx(&n, &txid)?.ok_or_else(|| ApiError::not_found("transaction not found"))?;
    Ok(Json(
        json!({"txid": x, "hex": hex::encode(d.tx.to_bytes())}),
    ))
}

/// The error a rejected transaction is answered with: the rule that
/// rejected it is the code.
pub fn reject_error(e: &TxReject) -> ApiError {
    match e {
        TxReject::Internal(m) => ApiError::internal(m),
        other => ApiError::new(
            StatusCode::BAD_REQUEST,
            other.rule_name(),
            other.to_string(),
        ),
    }
}

/// Decodes and submits a transaction from this machine's API.
pub async fn submit_raw(n: &Arc<Node>, raw: &[u8]) -> R<Hash32> {
    let tx = Transaction::from_bytes(raw).map_err(|e| {
        ApiError::new(
            StatusCode::BAD_REQUEST,
            "decode",
            format!("transaction does not decode: {e}"),
        )
    })?;
    let busy = || {
        ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "busy",
            "busy verifying transactions; retry in a moment",
        )
    };
    let _verifying = tokio::time::timeout(Duration::from_secs(10), n.tx_verify.acquire())
        .await
        .map_err(|_| busy())?
        .map_err(|_| busy())?;
    n.accept_tx(tx, TxOrigin::Local)
        .await
        .map_err(|e| reject_error(&e))
}

#[derive(Deserialize)]
pub struct TxBody {
    hex: String,
}

pub async fn submit_tx(State(n): S, Json(b): Json<TxBody>) -> R<Json<Value>> {
    let raw = hex::decode(b.hex.trim())
        .map_err(|_| ApiError::new(StatusCode::BAD_REQUEST, "decode", "hex is not hexadecimal"))?;
    let id = submit_raw(&n, &raw).await?;
    Ok(Json(json!({"txid": hex::encode(id)})))
}

pub fn utxo_json(n: &Node, o: &OutPoint, u: &Utxo) -> Value {
    let tip = n.chain.tip().height();
    let maturity = n.chain.params().reward_maturity;
    let mut v = output_json(n, o.index as usize, &u.output);
    if let Some(m) = v.as_object_mut() {
        m.insert("txid".into(), json!(hex::encode(o.txid)));
        m.insert("height".into(), json!(u.height));
        m.insert(
            "confirmations".into(),
            json!((tip + 1).saturating_sub(u.height)),
        );
        m.insert("reward".into(), json!(u.reward));
        m.insert(
            "spendable_height".into(),
            json!(if u.reward {
                u.height.saturating_add(maturity)
            } else {
                u.height
            }),
        );
    }
    v
}

pub async fn utxo_one(State(n): S, Path((txid, index)): Path<(String, u32)>) -> R<Json<Value>> {
    let o = OutPoint {
        txid: parse_hash(&txid)?,
        index,
    };
    let u = n
        .chain
        .utxo(&o)
        .map_err(ise)?
        .ok_or_else(|| ApiError::not_found("no such unspent output"))?;
    Ok(Json(utxo_json(&n, &o, &u)))
}

pub async fn mempool(State(n): S) -> Json<Value> {
    let mp = n.mempool.lock();
    let txs: Vec<Value> = mp
        .by_rate()
        .into_iter()
        .take(500)
        .map(|e| {
            json!({
                "txid": hex::encode(e.txid),
                "fee": e.fee,
                "size": e.size,
                "fee_per_kb": e.fee_per_kb(),
                "added": e.added,
                "depth": e.depth,
            })
        })
        .collect();
    Json(json!({"count": mp.len(), "bytes": mp.bytes(), "txs": txs}))
}

/// Fee suggestions in qubit per 1,000 bytes: mined within about 1, 6 and
/// 1,440 blocks given the current backlog. Fees are a market; these are
/// only estimates.
pub async fn fee(State(n): S) -> Json<Value> {
    let room = Node::template_tx_room();
    let mp = n.mempool.lock();
    Json(json!({
        "min_relay": mp.policy().min_relay_fee_per_kb,
        "estimates": {
            "next": mp.fee_per_kb_within(1, room),
            "six": mp.fee_per_kb_within(6, room),
            "day": mp.fee_per_kb_within(1440, room),
        },
        "dust_threshold": mp.policy().dust_threshold,
    }))
}

fn filter_json(n: &Node, hash: &Hash32) -> R<Option<Value>> {
    let Some(f) = n.chain.filter(hash).map_err(ise)? else {
        return Ok(None);
    };
    let Some(rec) = n.chain.header_record(hash).map_err(ise)? else {
        return Ok(None);
    };
    Ok(Some(json!({
        "height": rec.header.height,
        "hash": hex::encode(hash),
        "filter": hex::encode(&f),
        "filter_hash": hex::encode(qubiqoin_core::filter::filter_hash(&f)),
    })))
}

pub async fn filter_one(State(n): S, Path(id): Path<String>) -> R<Json<Value>> {
    let hash = block_hash_of(&*n.chain, &id)?;
    filter_json(&n, &hash)?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("no filter for that block"))
}

pub async fn filters(State(n): S, Query(q): Query<RangeQ>) -> R<Json<Value>> {
    let from = q.from.unwrap_or(0);
    let count = q.count.unwrap_or(500).min(500);
    let tip = n.chain.tip().height();
    let mut out = Vec::new();
    let mut h = from;
    while h <= tip && (out.len() as u64) < count {
        let Some(hash) = n.chain.main_hash(h).map_err(ise)? else {
            break;
        };
        match filter_json(&n, &hash)? {
            Some(v) => out.push(v),
            None => break,
        }
        h += 1;
    }
    Ok(Json(
        json!({"from": from, "count": out.len(), "filters": out}),
    ))
}

#[derive(Deserialize)]
pub struct MmrQ {
    height: u64,
    tip: Option<u64>,
}

/// Proof that the block at `height` is in the MMR the header at `tip`
/// commits to (the MMR over blocks `0..tip`).
pub async fn mmr_proof(State(n): S, Query(q): Query<MmrQ>) -> R<Json<Value>> {
    let ours = n.chain.tip().height();
    let tip = q.tip.unwrap_or(ours);
    if tip > ours || q.height >= tip {
        return Err(ApiError::not_found(
            "that block is not committed by the header at that tip",
        ));
    }
    let chain = n.chain.clone();
    let height = q.height;
    let (proof, leaf, committing) = tokio::task::spawn_blocking(move || -> R<_> {
        let proof = chain
            .mmr_proof(height, tip - 1)
            .map_err(ise)?
            .ok_or_else(|| ApiError::not_found("no proof for that block"))?;
        let leaf = chain
            .header_at(height)
            .map_err(ise)?
            .ok_or_else(|| ApiError::not_found("no block at that height"))?;
        let committing = chain
            .header_at(tip)
            .map_err(ise)?
            .ok_or_else(|| ApiError::not_found("no block at that tip"))?;
        Ok((proof, leaf, committing))
    })
    .await
    .map_err(ise)??;
    let node = MmrNode::leaf(&leaf.hash(), leaf.difficulty);
    Ok(Json(json!({
        "height": q.height,
        "tip": tip,
        "root": hex::encode(committing.mmr_root),
        "leaf": hex::encode(node.to_bytes()),
        "block": hex::encode(leaf.hash()),
        "proof": serde_json::to_value(&proof).map_err(ise)?,
    })))
}

#[derive(Deserialize)]
pub struct FlyQ {
    heights: Option<String>,
}

/// What a light client needs to check a chain by sampling: the tip header,
/// the recent headers, and for every sampled height its header with a proof
/// under the tip's MMR root.
pub async fn flyclient(State(n): S, Query(q): Query<FlyQ>) -> R<Json<Value>> {
    let tip = n.chain.tip();
    let heights: Vec<u64> = q
        .heights
        .unwrap_or_default()
        .split(',')
        .filter(|s| !s.is_empty())
        .map(|s| s.parse::<u64>().map_err(ApiError::bad))
        .collect::<R<_>>()?;
    if heights.len() > 200 {
        return Err(ApiError::bad("at most 200 samples"));
    }
    let chain = n.chain.clone();
    let v = tokio::task::spawn_blocking(move || -> R<Value> {
        let mut samples = Vec::new();
        if tip.height() > 0 {
            for h in heights {
                if h >= tip.height() {
                    continue;
                }
                let header = chain
                    .header_at(h)
                    .map_err(ise)?
                    .ok_or_else(|| ApiError::not_found("height"))?;
                let proof = chain
                    .mmr_proof(h, tip.height() - 1)
                    .map_err(ise)?
                    .ok_or_else(|| ApiError::not_found("proof"))?;
                samples.push(json!({
                    "header": header,
                    "proof": serde_json::to_value(&proof).map_err(ise)?,
                }));
            }
        }
        let mut recent = Vec::new();
        let start = tip
            .height()
            .saturating_sub(qubiqoin_core::difficulty::WINDOW as u64 + 10);
        for h in start..tip.height() {
            recent.push(
                chain
                    .header_at(h)
                    .map_err(ise)?
                    .ok_or_else(|| ApiError::not_found("height"))?,
            );
        }
        Ok(json!({"tip": tip.header, "recent": recent, "samples": samples}))
    })
    .await
    .map_err(ise)??;
    Ok(Json(v))
}

// ---------------------------------------------------------------------------
// Addresses (archive)
// ---------------------------------------------------------------------------

fn mining_json(n: &Node, commitment: &Hash32) -> R<Value> {
    Ok(match n.chain.account(commitment).map_err(ise)? {
        Some(a) => json!({
            "unpaid": a.amount,
            "since": a.since,
            "next_payout_height": a.due_height(n.chain.params().payout_interval),
        }),
        None => Value::Null,
    })
}

pub async fn address_one(State(n): S, Path(a): Path<String>) -> R<Json<Value>> {
    let c = parse_address(&n, &a)?;
    let s = arch(n.chain.address_summary(&c))?;
    let (incoming, outgoing) = n.mempool.lock().pending_for(&c);
    Ok(Json(json!({
        "address": address_of(&n, &c),
        "commitment": hex::encode(c),
        "balance": {
            "confirmed": s.confirmed,
            "immature": s.immature,
            // Net of what pending transactions bring and take; can be negative.
            "unconfirmed": i64::try_from(incoming as i128 - outgoing as i128).unwrap_or(0),
        },
        "utxo_count": s.utxo_count,
        "tx_count": s.tx_count,
        "first_seen_height": s.first_seen_height,
        "mining": mining_json(&n, &c)?,
        "names": s.names,
    })))
}

pub async fn address_utxos(
    State(n): S,
    Path(a): Path<String>,
    Query(q): Query<PageQ>,
) -> R<Json<Value>> {
    let c = parse_address(&n, &a)?;
    let (offset, limit) = q.resolve()?;
    let page = arch(n.chain.address_utxos(&c, offset, limit))?;
    let utxos: Vec<Value> = page
        .items
        .iter()
        .map(|e| utxo_json(&n, &e.outpoint, &e.utxo))
        .collect();
    Ok(Json(json!({"utxos": utxos, "next": cursor(page.next)})))
}

pub async fn address_txs(
    State(n): S,
    Path(a): Path<String>,
    Query(q): Query<PageQ>,
) -> R<Json<Value>> {
    let c = parse_address(&n, &a)?;
    let (offset, limit) = q.resolve()?;
    let page = arch(n.chain.address_txs(&c, offset, limit))?;
    let tip = n.chain.tip().height();
    let txs: Vec<Value> = page
        .items
        .iter()
        .map(|e| {
            json!({
                "height": e.height,
                "txid": hex::encode(e.txid),
                "received": e.received,
                "sent": e.sent,
                "kind": if e.reward { "reward" } else { "tx" },
                "confirmations": (tip + 1).saturating_sub(e.height),
            })
        })
        .collect();
    Ok(Json(json!({"txs": txs, "next": cursor(page.next)})))
}

pub async fn validate_address(State(n): S, Path(a): Path<String>) -> Json<Value> {
    match Address::decode(&a) {
        Ok(addr) => Json(json!({
            "valid": addr.network == n.chain.params().network,
            "network": addr.network.as_str(),
            "commitment": hex::encode(addr.commitment),
        })),
        Err(e) => Json(json!({
            "valid": false,
            "network": Value::Null,
            "commitment": Value::Null,
            "reason": e.to_string(),
        })),
    }
}

pub async fn richlist(State(n): S, Query(q): Query<PageQ>) -> R<Json<Value>> {
    let (offset, limit) = q.resolve()?;
    let page = arch(n.chain.richlist(offset, limit))?;
    let issued = emission::issued_through(n.chain.tip().height());
    let entries: Vec<Value> = page
        .items
        .iter()
        .enumerate()
        .map(|(i, e)| {
            json!({
                "rank": offset + i as u64 + 1,
                "address": address_of(&n, &e.commitment),
                "balance": e.balance,
                "share_ppm": crate::stats::ppm(e.balance as u128, issued as u128),
            })
        })
        .collect();
    Ok(Json(json!({"entries": entries, "next": cursor(page.next)})))
}

/// Lower bounds of the balance bands, in qubit: 0, then 0.01 QBQ and every
/// power of ten up to a million QBQ.
pub fn band_bounds() -> Vec<u64> {
    let mut v = vec![0u64];
    let mut b = emission::COIN / 100;
    while b <= 1_000_000 * emission::COIN {
        v.push(b);
        b = b.saturating_mul(10);
    }
    v
}

pub async fn distribution(State(n): S) -> R<Json<Value>> {
    let chain = n.chain.clone();
    let balances = tokio::task::spawn_blocking(move || chain.balances())
        .await
        .map_err(ise)?;
    let balances = arch(balances)?;
    let bounds = band_bounds();
    let mut bands: Vec<(u64, u64)> = vec![(0, 0); bounds.len()];
    for b in balances {
        let i = bounds.partition_point(|lo| *lo <= b).saturating_sub(1);
        if let Some(band) = bands.get_mut(i) {
            band.0 += 1;
            band.1 = band.1.saturating_add(b);
        }
    }
    let out: Vec<Value> = bounds
        .iter()
        .enumerate()
        .map(|(i, lo)| {
            let max = bounds.get(i + 1).map(|next| next - 1);
            let (addresses, total) = bands.get(i).copied().unwrap_or((0, 0));
            json!({
                "min": lo,
                "max": max.unwrap_or(emission::MAX_SUPPLY),
                "addresses": addresses,
                "total": total,
            })
        })
        .collect();
    let s = n.chain.supply().map_err(ise)?;
    Ok(Json(json!({
        "bands": out,
        "pool": s.pool,
        "unpaid_credits": s.unpaid_credits,
        "immature_rewards": s.immature_rewards,
    })))
}

// ---------------------------------------------------------------------------
// Q-ID names
// ---------------------------------------------------------------------------

/// A name as written in a path: `alice` or `alice.q`.
pub fn parse_name(s: &str) -> R<Vec<u8>> {
    let bare = s.strip_suffix(".q").unwrap_or(s);
    if !qubiqoin_core::names::is_valid_name(bare.as_bytes()) {
        return Err(ApiError::bad(
            "a name is 3 to 32 characters of a-z, 0-9 and single hyphens inside",
        ));
    }
    Ok(bare.as_bytes().to_vec())
}

/// The state of a name for the next block.
pub fn name_value(n: &Node, name: &[u8]) -> R<Value> {
    let p = n.chain.params();
    let next = n.chain.tip().height() + 1;
    let record = n.chain.name(name).map_err(ise)?;
    let live = record.filter(|r| r.is_live(next, p.qid_grace));
    let display = String::from_utf8_lossy(name).into_owned();
    let fee = qubiqoin_core::names::name_fee_for_len(name.len());
    let Some(r) = live else {
        return Ok(json!({
            "name": display,
            "state": if next < p.qid_open_height { "opening_soon" } else { "available" },
            "owner": Value::Null,
            "target": Value::Null,
            "outpoint": Value::Null,
            "registered": Value::Null,
            "expiry": Value::Null,
            "fee_to_register": fee,
        }));
    };
    let (owner, target) = match n.chain.utxo(&r.outpoint).map_err(ise)? {
        Some(Utxo {
            output: TxOut::Name {
                commitment, target, ..
            },
            ..
        }) => (
            Some(address_of(n, &commitment)),
            Some(address_of(n, &target)),
        ),
        _ => (None, None),
    };
    Ok(json!({
        "name": display,
        "state": if r.is_active(next) { "active" } else { "grace" },
        "owner": owner,
        "target": target,
        "outpoint": crate::namemarket::format_outpoint(&r.outpoint),
        "registered": r.registered,
        "expiry": r.expiry,
        "fee_to_register": fee,
    }))
}

pub async fn name_one(State(n): S, Path(name): Path<String>) -> R<Json<Value>> {
    Ok(Json(name_value(&n, &parse_name(&name)?)?))
}

pub fn name_history_value(n: &Node, name: &[u8]) -> R<Vec<Value>> {
    let events = arch(n.chain.name_history(name))?;
    Ok(events
        .iter()
        .map(|e| {
            json!({
                "height": e.height,
                "txid": hex::encode(e.txid),
                "op": op_code_name(e.op),
                "owner": address_of(n, &e.owner),
                "target": address_of(n, &e.target),
            })
        })
        .collect())
}

pub async fn name_history(State(n): S, Path(name): Path<String>) -> R<Json<Value>> {
    let name = parse_name(&name)?;
    let history = name_history_value(&n, &name)?;
    Ok(Json(json!({
        "name": String::from_utf8_lossy(&name),
        "history": history,
    })))
}

#[derive(Deserialize)]
pub struct NamesQ {
    owner: Option<String>,
    limit: Option<usize>,
    cursor: Option<String>,
}

pub fn names_value(
    n: &Node,
    owner: Option<&Hash32>,
    offset: u64,
    limit: usize,
) -> R<(Vec<Value>, Option<u64>)> {
    let page = arch(n.chain.names_by_owner(owner, offset, limit))?;
    let next = n.chain.tip().height() + 1;
    let items = page
        .items
        .iter()
        .map(|e| {
            json!({
                "name": String::from_utf8_lossy(&e.name),
                "state": if e.record.is_active(next) { "active" } else { "grace" },
                "owner": address_of(n, &e.owner),
                "target": address_of(n, &e.target),
                "outpoint": crate::namemarket::format_outpoint(&e.record.outpoint),
                "registered": e.record.registered,
                "expiry": e.record.expiry,
            })
        })
        .collect();
    Ok((items, page.next))
}

pub async fn names_list(State(n): S, Query(q): Query<NamesQ>) -> R<Json<Value>> {
    let owner = match q.owner.as_deref() {
        Some(a) if !a.is_empty() => Some(parse_address(&n, a)?),
        _ => None,
    };
    let (offset, limit) = PageQ {
        limit: q.limit,
        cursor: q.cursor,
    }
    .resolve()?;
    let (names, next) = names_value(&n, owner.as_ref(), offset, limit)?;
    Ok(Json(json!({"names": names, "next": cursor(next)})))
}

pub async fn name_sales(State(n): S, Query(q): Query<PageQ>) -> R<Json<Value>> {
    let (offset, limit) = q.resolve()?;
    let page = arch(n.chain.name_sales(offset, limit))?;
    let sales: Vec<Value> = page
        .items
        .iter()
        .map(|s| {
            json!({
                "name": String::from_utf8_lossy(&s.name),
                "height": s.height,
                "txid": hex::encode(s.txid),
                "price": s.price,
            })
        })
        .collect();
    Ok(Json(json!({"sales": sales, "next": cursor(page.next)})))
}

#[derive(Deserialize)]
pub struct MarketQ {
    name: Option<String>,
}

pub async fn market_list(State(n): S, Query(q): Query<MarketQ>) -> R<Json<Value>> {
    let name = match q.name.as_deref() {
        Some(s) if !s.is_empty() => Some(String::from_utf8_lossy(&parse_name(s)?).into_owned()),
        _ => None,
    };
    let listings: Vec<Value> = n
        .market
        .list(name.as_deref(), qubiqoin_core::now())
        .iter()
        .take(1000)
        .map(|l| {
            json!({
                "id": hex::encode(l.id),
                "name": l.envelope.name,
                "kind": l.envelope.kind,
                "price": l.envelope.price,
                "expires": l.envelope.expires,
                // The partially signed transaction: opaque to this node
                // until the format is specified with the wallet.
                "psqt": l.envelope.payload,
                "outpoint": l.envelope.outpoint,
                "verified": false,
            })
        })
        .collect();
    Ok(Json(json!({"listings": listings})))
}

pub async fn market_post(
    State(n): S,
    Json(envelope): Json<crate::namemarket::Envelope>,
) -> R<Json<Value>> {
    use crate::namemarket::MarketError;
    let raw = serde_json::to_vec(&envelope).map_err(ise)?;
    match n.accept_market(&raw, envelope.expires, None) {
        Ok(l) => Ok(Json(json!({"id": hex::encode(l.id), "accepted": true}))),
        Err(MarketError::Local(e)) => Err(ise(e)),
        Err(MarketError::Known) => Err(ApiError::new(
            StatusCode::CONFLICT,
            "already_known",
            "this listing is known already",
        )),
        Err(e @ MarketError::Malformed(_)) => Err(ApiError::bad(e)),
        Err(e @ MarketError::Refused(_)) => Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "refused",
            e.to_string(),
        )),
    }
}

// ---------------------------------------------------------------------------
// Mining
// ---------------------------------------------------------------------------

fn mining_error(e: MiningError) -> ApiError {
    match e {
        MiningError::BadRequest(m) => ApiError::bad(m),
        MiningError::NotFound(m) => ApiError::not_found(m),
        MiningError::TooMany(m) => ApiError::new(StatusCode::TOO_MANY_REQUESTS, "rate_limited", m),
        MiningError::Busy(m) => ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "busy", m),
        MiningError::Internal(m) => ise(m),
    }
}

#[derive(Deserialize)]
pub struct TemplateReq {
    address: String,
}

pub async fn mining_template(
    State(n): S,
    client: Option<axum::extract::Extension<crate::guard::ClientKey>>,
    Json(r): Json<TemplateReq>,
) -> R<Json<Value>> {
    n.template_for(&r.address, client.map(|c| c.ip))
        .await
        .map(Json)
        .map_err(mining_error)
}

#[derive(Deserialize)]
pub struct SubmitReq {
    job_id: u64,
    nonce: u64,
}

pub async fn mining_submit(State(n): S, Json(r): Json<SubmitReq>) -> R<Json<Value>> {
    n.submit_work(r.job_id, r.nonce)
        .await
        .map(|s| Json(s.to_json()))
        .map_err(mining_error)
}

pub async fn miner_one(State(n): S, Path(a): Path<String>) -> R<Json<Value>> {
    let c = parse_address(&n, &a)?;
    let account = n.chain.account(&c).map_err(ise)?;
    let (shares, blocks, ppm) = n
        .stats
        .lock()
        .miner_activity(&c, crate::stats::CONCENTRATION_WINDOW);
    Ok(Json(json!({
        "address": address_of(&n, &c),
        "unpaid": account.map_or(0, |x| x.amount),
        "since": account.map(|x| x.since),
        "next_payout_height": account.map(|x| x.due_height(n.chain.params().payout_interval)),
        "recent_shares": shares,
        "recent_blocks": blocks,
        "estimated_share_ppm": ppm,
        "window": crate::stats::CONCENTRATION_WINDOW,
    })))
}

pub async fn shares(State(n): S) -> Json<Value> {
    let (pending, accepted, recent) = {
        let sp = n.shares.lock();
        let recent: Vec<Value> = sp
            .recent(20)
            .iter()
            .map(|s| {
                json!({
                    "hash": hex::encode(s.hash()),
                    "height": s.height,
                    "miner": address_of(&n, &s.miner),
                })
            })
            .collect();
        (sp.shares.len(), sp.accepted, recent)
    };
    let tip = n.chain.tip();
    let window = 60u64;
    let (work_by, _) = n.stats.lock().credited_work(window);
    Json(json!({
        "pending": pending,
        "accepted_since_start": accepted,
        "share_difficulty": reward::share_difficulty(tip.header.difficulty).to_string(),
        "share_window": qubiqoin_core::params::SHARE_WINDOW,
        "recent": recent,
        "miners_last_blocks": work_by.len(),
        "window": window,
    }))
}

// ---------------------------------------------------------------------------
// Network
// ---------------------------------------------------------------------------

/// The connected peers as anyone may see them. There is no address in this
/// list, and nothing an address could be computed from: the identifier is
/// a keyed hash whose key never leaves the network layer, and times are
/// rounded to the hour.
pub fn peers_value(n: &Node) -> Vec<Value> {
    let now_hour = qubiqoin_p2p::message::round_to_hour(qubiqoin_core::now());
    n.net
        .public_peers()
        .iter()
        .map(|p| {
            json!({
                "id": p.id,
                "direction": if p.inbound { "inbound" } else { "outbound" },
                "height": p.height,
                "user_agent": p.user_agent,
                "capabilities": crate::node::cap_names(p.capabilities),
                "connected_for": now_hour.saturating_sub(p.connected_since),
                // The network layer's public view carries no latency (it
                // would help match the two ends of a connection).
                "latency_ms": Value::Null,
            })
        })
        .collect()
}

pub async fn peers(State(n): S) -> Json<Value> {
    Json(json!({"peers": peers_value(&n)}))
}

#[derive(Deserialize)]
pub struct StatsQ {
    range: Option<String>,
}

pub async fn stats(State(n): S, Query(q): Query<StatsQ>) -> R<Json<Value>> {
    let range = q.range.unwrap_or_else(|| "24h".into());
    let seconds = match range.as_str() {
        "1h" => 3_600,
        "24h" => 86_400,
        "7d" => 7 * 86_400,
        "30d" => 30 * 86_400,
        "all" => 0,
        _ => return Err(ApiError::bad("range is 1h, 24h, 7d, 30d or all")),
    };
    let stats = n.stats.clone();
    let chain = n.chain.clone();
    let points = tokio::task::spawn_blocking(move || {
        let mut s = stats.lock();
        s.refresh(&*chain);
        s.series(seconds)
    })
    .await
    .map_err(ise)?;
    Ok(Json(json!({"range": range, "points": points})))
}
