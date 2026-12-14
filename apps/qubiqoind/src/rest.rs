// Derived from Genoryn Krypton (kryptond/src/rpc.rs: the REST handlers);
// see NOTICE.

//! The REST handlers of `docs/spec/api.md` section 2.
//!
//! Amounts are integers in qubit. Hashes are lower-case hex, addresses
//! Bech32m. The number rule of `docs/spec/api.md` section 1 holds for every
//! answer: a JSON number is an integer below 2^53 by construction or an
//! estimate; an integer that can reach 2^53 (`nonce`, `difficulty`, `work`,
//! `share_difficulty`) is a decimal string. Archive endpoints answer 501
//! `not_available_in_this_mode` on a node whose store has no archive
//! indexes.

use crate::api::{ApiError, R};
use crate::cache::Cache;
use crate::chain::{ArchiveResult, BlockInfo, ChainStore, StoreMode, TxLocation};
use crate::mempool::{
    ECONOMY_RATE, FRAME_BYTES, MIN_RELAY_FEE_PER_KB, Mempool, STANDARD_RATE, TxReject,
};
use crate::mining::MiningError;
use crate::node::{Node, TxOrigin, USER_AGENT};
use axum::Json;
use axum::extract::{Extension, Path, Query, State};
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
    Ok(resolve_block(chain, id, None)?.hash)
}

/// The block an identifier in a path stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockRef {
    pub hash: Hash32,
    /// The identifier was a height: the answer is for whatever block the
    /// main chain has there now.
    pub by_height: bool,
}

/// The answer of a height-addressed request whose `expect_hash` is not the
/// block the main chain has at that height: 409 `chain_changed`, with the
/// height and the hash that is there now.
pub fn chain_changed(height: u64, now: Option<&Hash32>) -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "chain_changed",
        match now {
            Some(h) => format!(
                "the block at height {height} is {}, not the expected one: the chain changed",
                hex::encode(h)
            ),
            None => format!("there is no block at height {height} any more: the chain changed"),
        },
    )
    .with("height", json!(height))
    .with("hash", json!(now.map(hex::encode)))
}

/// Refuses with [`chain_changed`] unless the main chain has `expected` at
/// `height`.
pub fn expect_at(chain: &dyn ChainStore, height: u64, expected: Option<&str>) -> R<()> {
    let Some(e) = expected.filter(|e| !e.is_empty()) else {
        return Ok(());
    };
    let want = parse_hash(e)?;
    let now = chain.main_hash(height).map_err(ise)?;
    if now == Some(want) {
        Ok(())
    } else {
        Err(chain_changed(height, now.as_ref()))
    }
}

/// A block named by its height or its hash. A request by height answers
/// for the block the main chain has there at that moment; `expect` (the
/// query parameter `expect_hash`) makes it fail with [`chain_changed`]
/// when that is another block than the caller means.
pub fn resolve_block(chain: &dyn ChainStore, id: &str, expect: Option<&str>) -> R<BlockRef> {
    let expect = expect.filter(|e| !e.is_empty());
    if id.len() == 64 {
        let hash = parse_hash(id)?;
        if let Some(e) = expect
            && parse_hash(e)? != hash
        {
            return Err(ApiError::bad(
                "expect_hash is another hash than the one in the path",
            ));
        }
        return Ok(BlockRef {
            hash,
            by_height: false,
        });
    }
    let height: u64 = id
        .parse()
        .map_err(|_| ApiError::bad("expected a height or a 64-character block hash"))?;
    let now = chain.main_hash(height).map_err(ise)?;
    if let Some(e) = expect {
        let want = parse_hash(e)?;
        if now != Some(want) {
            return Err(chain_changed(height, now.as_ref()));
        }
    }
    Ok(BlockRef {
        hash: now.ok_or_else(|| ApiError::not_found("no block at that height"))?,
        by_height: true,
    })
}

/// `?expect_hash=`: see [`resolve_block`].
#[derive(Deserialize, Default)]
pub struct ExpectQ {
    pub expect_hash: Option<String>,
}

/// The cache policy of an answer about one block: by hash and independent
/// of the chain, immutable; otherwise by how deep the block is buried.
fn block_cache(r: &BlockRef, pure: bool, confirmations: u64) -> Cache {
    if pure && !r.by_height {
        Cache::Immutable
    } else {
        Cache::by_depth(confirmations)
    }
}

fn confirmations_of(n: &Node, height: u64, main: bool) -> u64 {
    if main {
        (n.chain.tip().height() + 1).saturating_sub(height)
    } else {
        0
    }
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
    let (hashrate, block_time) = {
        let s = n.stats.lock();
        (
            s.hashrate(60),
            s.block_time(crate::stats::BLOCK_TIME_WINDOW),
        )
    };
    let mode = n.chain.mode();
    let (count, bytes) = {
        let mp = n.mempool.lock();
        (mp.len(), mp.bytes())
    };
    json!({
        "network": p.network.as_str(),
        "chain_id": p.chain_id,
        "version": USER_AGENT,
        "capabilities": capabilities_json(n),
        // What this node keeps: `full`, `archive` or `pruned`. Only an
        // archive node knows which transaction spent an output
        // (`spender_index`) and serves the address and name indexes.
        "mode": mode.as_str(),
        "prune_keep": match mode {
            StoreMode::Pruned { keep } => Some(keep),
            _ => None,
        },
        "spender_index": mode.is_archive(),
        "public_api": n.options.public_api,
        "height": tip.height(),
        "tip": hex::encode(tip.hash),
        "genesis": hex::encode(n.chain.genesis_hash()),
        "median_time": median_time_past(&history),
        "difficulty": tip.header.difficulty.to_string(),
        "hashrate": hashrate,
        // Null below height 2: see `Stats::block_time`.
        "block_time_avg": block_time.map(|b| b.0),
        "block_time_window": block_time.map_or(0, |b| b.1),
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

/// The fields of a header as the API writes them: the consensus fields by
/// name, with `nonce` and `difficulty` as decimal strings (both can exceed
/// 2^53).
pub fn header_fields(h: &BlockHeader) -> R<Value> {
    let mut v = serde_json::to_value(h).map_err(ise)?;
    if let Some(o) = v.as_object_mut() {
        o.insert("nonce".into(), json!(h.nonce.to_string()));
        o.insert("difficulty".into(), json!(h.difficulty.to_string()));
    }
    Ok(v)
}

pub fn header_json(h: &BlockHeader, work: u128) -> R<Value> {
    let mut v = header_fields(h)?;
    if let Some(o) = v.as_object_mut() {
        o.insert("hash".into(), json!(hex::encode(h.hash())));
        o.insert("work".into(), json!(work.to_string()));
    }
    Ok(v)
}

/// `GET /v1/header/{height|hash}`: the header with its hash and the work of
/// the chain up to it. Nothing in the answer depends on the state of the
/// chain, so the answer for a hash never changes.
pub async fn header_one(
    State(n): S,
    Path(id): Path<String>,
    Query(q): Query<ExpectQ>,
) -> R<(Extension<Cache>, Json<Value>)> {
    let r = resolve_block(&*n.chain, &id, q.expect_hash.as_deref())?;
    let rec = n
        .chain
        .header_record(&r.hash)
        .map_err(ise)?
        .ok_or_else(|| ApiError::not_found("header not found"))?;
    let conf = confirmations_of(&n, rec.header.height, r.by_height);
    Ok((
        Extension(block_cache(&r, true, conf)),
        Json(header_json(&rec.header, rec.work)?),
    ))
}

/// `from`, `count`, and the two checks of a height-addressed range:
/// `expect_hash` is the hash the caller expects at height `from`,
/// `expect_prev` the one at `from - 1` (the block the caller's own chain
/// ends with). Either fails with 409 `chain_changed` when the main chain
/// has another block there.
#[derive(Deserialize)]
pub struct RangeQ {
    from: Option<u64>,
    count: Option<u64>,
    expect_hash: Option<String>,
    expect_prev: Option<String>,
}

impl RangeQ {
    fn check(&self, chain: &dyn ChainStore, from: u64) -> R<()> {
        expect_at(chain, from, self.expect_hash.as_deref())?;
        match (
            self.expect_prev.as_deref().filter(|e| !e.is_empty()),
            from.checked_sub(1),
        ) {
            (None, _) => Ok(()),
            (Some(e), Some(prev)) => expect_at(chain, prev, Some(e)),
            (Some(_), None) => Err(ApiError::bad("there is no block before height 0")),
        }
    }
}

pub async fn headers_raw(State(n): S, Query(q): Query<RangeQ>) -> R<Json<Value>> {
    let from = q.from.unwrap_or(0);
    let count = q.count.unwrap_or(2000).min(2000);
    q.check(&*n.chain, from)?;
    let tip = n.chain.tip().height();
    let mut out = Vec::new();
    // The hash of the first header served: what the range answered for.
    // Every header after it names its parent, so a reader can tell whether
    // the range is one chain.
    let mut first_hash = None;
    let mut h = from;
    while h <= tip && (out.len() as u64) < count {
        match n.chain.header_at(h).map_err(ise)? {
            Some(hd) => {
                if out.is_empty() {
                    first_hash = Some(hex::encode(hd.hash()));
                }
                out.push(hex::encode(hd.to_bytes()));
            }
            None => break,
        }
        h += 1;
    }
    Ok(Json(json!({
        "from": from,
        "count": out.len(),
        "first_hash": first_hash,
        "headers": out,
    })))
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

pub async fn block_one(
    State(n): S,
    Path(id): Path<String>,
    Query(q): Query<ExpectQ>,
) -> R<(Extension<Cache>, Json<Value>)> {
    let r = resolve_block(&*n.chain, &id, q.expect_hash.as_deref())?;
    let hash = r.hash;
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
        // False for a block of an abandoned branch (or one not yet
        // adopted): then `confirmations` is 0 and `payouts` is empty,
        // because payouts are known only for blocks of the main chain.
        o.insert("in_main_chain".into(), json!(main));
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
    // It carries `confirmations` and `in_main_chain`: never immutable.
    Ok((Extension(block_cache(&r, false, confirmations)), Json(v)))
}

/// The header that names the block a binary answer is: `X-Block-Hash`.
pub const BLOCK_HASH_HEADER: &str = "x-block-hash";

/// `GET /v1/rawblock/{height|hash}`: the serialized block. The block's hash
/// is in the `X-Block-Hash` header and is the `ETag`.
pub async fn raw_block(
    State(n): S,
    Path(id): Path<String>,
    Query(q): Query<ExpectQ>,
) -> R<Response> {
    let r = resolve_block(&*n.chain, &id, q.expect_hash.as_deref())?;
    let hash = r.hash;
    match n.chain.block(&hash).map_err(ise)? {
        Some(b) => {
            let conf = confirmations_of(&n, b.header.height, r.by_height);
            let hex = hex::encode(hash);
            let mut resp = (
                [(header::CONTENT_TYPE, "application/octet-stream")],
                b.to_bytes(),
            )
                .into_response();
            if let (Ok(plain), Ok(tag)) = (
                header::HeaderValue::from_str(&hex),
                header::HeaderValue::from_str(&format!("\"{hex}\"")),
            ) {
                resp.headers_mut().insert(BLOCK_HASH_HEADER, plain);
                resp.headers_mut().insert(header::ETAG, tag);
            }
            resp.extensions_mut().insert(block_cache(&r, true, conf));
            Ok(resp)
        }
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
/// The transaction is in the mempool or in a block of the main chain: one
/// that is only in a block of an abandoned branch is not found (until it
/// is back in the mempool).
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

/// An output in full: every field of every kind of output, `null` where a
/// kind does not have it. `commit_hash` is the commitment of a
/// `name_commit` output; `salt` the salt a `name` output reveals when it
/// registers.
pub fn output_json(n: &Node, index: usize, out: &TxOut) -> Value {
    let (name, op, target, salt) = match out {
        TxOut::Name {
            name, op, target, ..
        } => (
            Some(String::from_utf8_lossy(name).into_owned()),
            Some(op_name(op)),
            Some(address_of(n, target)),
            match op {
                NameOp::Register { salt } => Some(hex::encode(salt)),
                _ => None,
            },
        ),
        _ => (None, None, None, None),
    };
    json!({
        "index": index,
        "kind": kind_name(out),
        "value": out.value(),
        "address": out.commitment().map(|c| address_of(n, c)),
        "name": name,
        "op": op,
        "target": target,
        "salt": salt,
        "commit_hash": match out {
            TxOut::NameCommit { commit_hash, .. } => Some(hex::encode(commit_hash)),
            _ => None,
        },
        "data": match out {
            TxOut::Data { payload } => Some(hex::encode(payload)),
            _ => None,
        },
    })
}

/// The cache policy of an answer about a transaction: nothing for one in
/// the mempool, by depth for a confirmed one.
fn tx_cache(d: &TxDetail) -> Cache {
    if d.location.is_some() {
        Cache::by_depth(d.confirmations)
    } else {
        Cache::NoStore
    }
}

pub async fn tx_one(State(n): S, Path(x): Path<String>) -> R<(Extension<Cache>, Json<Value>)> {
    let txid = parse_hash(&x)?;
    let d = load_tx(&n, &txid)?.ok_or_else(|| ApiError::not_found("transaction not found"))?;
    let confirmed = d.location.is_some();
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
        let spendable = out.is_spendable();
        let by = if spendable { spent_by(&n, &o)? } else { None };
        // Spent by a confirmed transaction: known in every mode, because a
        // spendable output of a confirmed transaction that is not in the
        // set of unspent outputs has been spent. Which transaction spent
        // it is known only with the spender index (`spender_index`).
        let spent = confirmed && spendable && n.chain.utxo(&o).map_err(ise)?.is_none();
        if let Some(m) = v.as_object_mut() {
            m.insert("spent".into(), json!(spent));
            m.insert("spent_by".into(), json!(by.map(hex::encode)));
        }
        outputs.push(v);
    }
    let cache = tx_cache(&d);
    Ok((
        Extension(cache),
        Json(json!({
            "txid": x,
            "wtxid": hex::encode(d.tx.wtxid()),
            "size": d.tx.size(),
            "fee": d.fee,
            "status": if confirmed { "confirmed" } else { "mempool" },
            "in_main_chain": confirmed,
            "height": d.location.map(|l| l.height),
            "block": d.location.map(|l| hex::encode(l.block)),
            "time": d.block_time,
            "confirmations": d.confirmations,
            // Whether this node knows which confirmed transaction spent an
            // output (archive mode). Without it a spent output has
            // `spent: true` and `spent_by: null`.
            "spender_index": n.chain.mode().is_archive(),
            "inputs": inputs,
            "outputs": outputs,
        })),
    ))
}

pub async fn raw_tx(State(n): S, Path(x): Path<String>) -> R<(Extension<Cache>, Json<Value>)> {
    let txid = parse_hash(&x)?;
    let d = load_tx(&n, &txid)?.ok_or_else(|| ApiError::not_found("transaction not found"))?;
    Ok((
        Extension(tx_cache(&d)),
        Json(json!({"txid": x, "hex": hex::encode(d.tx.to_bytes())})),
    ))
}

/// `GET /v1/txproof/{txid}`: a confirmed transaction with the proof that it
/// is in its block, in the form the light client verifies
/// (`qubiqoin_light::verify::verify_tx_inclusion`): the Merkle path of the
/// `txid` under the header's `tx_root`, and the path of the `wtxid` under
/// `witness_root` at the same index (without the second the witnesses
/// would be unauthenticated bytes).
pub async fn tx_proof(State(n): S, Path(x): Path<String>) -> R<(Extension<Cache>, Json<Value>)> {
    let txid = parse_hash(&x)?;
    let Some(loc) = n.chain.tx_location(&txid).map_err(ise)? else {
        return Err(ApiError::not_found(
            "no confirmed transaction with this id (a transaction in the mempool has no proof)",
        ));
    };
    let node = n.clone();
    let v = tokio::task::spawn_blocking(move || -> R<(u64, Value)> {
        let Some(block) = node.chain.block(&loc.block).map_err(ise)? else {
            return Err(ApiError::not_in_this_mode());
        };
        let index = loc.index as usize;
        if block.txs.get(index).map(Transaction::txid) != Some(txid) {
            return Err(ise("the transaction index points at another transaction"));
        }
        let proof = qubiqoin_light::verify::prove_tx(&block, index)
            .ok_or_else(|| ise("no inclusion proof could be built"))?;
        let conf = (node.chain.tip().height() + 1).saturating_sub(loc.height);
        Ok((
            conf,
            json!({
                "txid": hex::encode(txid),
                "height": proof.height,
                "block": hex::encode(loc.block),
                "index": proof.proof.index,
                "tx": hex::encode(&proof.tx),
                "proof": serde_json::to_value(&proof.proof).map_err(ise)?,
                "witness": match &proof.witness {
                    Some(w) => serde_json::to_value(w).map_err(ise)?,
                    None => Value::Null,
                },
                "tx_root": hex::encode(block.header.tx_root),
                "witness_root": hex::encode(block.header.witness_root),
                "confirmations": conf,
            }),
        ))
    })
    .await
    .map_err(ise)??;
    Ok((Extension(Cache::by_depth(v.0)), Json(v.1)))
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

/// Legacy callers and non-PAY transactions always need a compatible quote.
/// Adaptive clients opt into the separate, size-dependent quote. Reading
/// both under the same lock gives a single consistent snapshot.
pub(crate) fn fee_quote(mp: &Mempool) -> Value {
    let [next, six, day] = mp.legacy_estimates([1, 6, 1440], Node::template_tx_room());
    let mut quote = json!({
        "min_relay": mp.policy().min_relay_fee_per_kb,
        "estimates": {"next": next, "six": six, "day": day},
        "dust_threshold": mp.policy().dust_threshold,
    });
    if let Some(window) = mp.adaptive() {
        let min = window.min_relay();
        let tier = match min {
            ECONOMY_RATE => "economy",
            STANDARD_RATE => "standard",
            _ => "legacy",
        };
        // A discount implies the whole queue plus an ordinary payment
        // fits in the next template. Under pressure keep the legacy curve.
        let estimates = if min < MIN_RELAY_FEE_PER_KB {
            json!({"next": min, "six": min, "day": min})
        } else {
            quote["estimates"].clone()
        };
        quote["adaptive"] = json!({
            "version": 1,
            "tier": tier,
            "min_relay": min,
            "estimates": estimates,
            "economy": ECONOMY_RATE,
            "standard": STANDARD_RATE,
            "legacy": MIN_RELAY_FEE_PER_KB,
            "incremental": MIN_RELAY_FEE_PER_KB,
            "used_bytes": window.used_bytes,
            "economy_limit_bytes": window.economy_limit_bytes(),
            "standard_limit_bytes": window.standard_limit_bytes,
            "frame_bytes": FRAME_BYTES,
        });
    }
    quote
}

/// Rates in qubits per 1,000 bytes. A new admission can change a tier
/// immediately, so an adaptive quote must never be cached by a proxy.
pub async fn fee(State(n): S) -> (Extension<Cache>, Json<Value>) {
    let quote = fee_quote(&n.mempool.lock());
    let cache = if quote.get("adaptive").is_some() {
        Cache::NoStore
    } else {
        Cache::of_path("/v1/fee")
    };
    (Extension(cache), Json(quote))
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

/// `GET /v1/filter/{height|hash}`. A block's filter is fixed by its header
/// (`filter_hash`), so the answer for a hash never changes.
pub async fn filter_one(
    State(n): S,
    Path(id): Path<String>,
    Query(q): Query<ExpectQ>,
) -> R<(Extension<Cache>, Json<Value>)> {
    let r = resolve_block(&*n.chain, &id, q.expect_hash.as_deref())?;
    let v =
        filter_json(&n, &r.hash)?.ok_or_else(|| ApiError::not_found("no filter for that block"))?;
    let conf = confirmations_of(&n, v["height"].as_u64().unwrap_or(0), r.by_height);
    Ok((Extension(block_cache(&r, true, conf)), Json(v)))
}

pub async fn filters(State(n): S, Query(q): Query<RangeQ>) -> R<Json<Value>> {
    let from = q.from.unwrap_or(0);
    let count = q.count.unwrap_or(500).min(500);
    q.check(&*n.chain, from)?;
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
    /// The hash the caller expects at `height`.
    expect_hash: Option<String>,
    /// The hash the caller expects at `tip`.
    expect_tip_hash: Option<String>,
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
    expect_at(&*n.chain, q.height, q.expect_hash.as_deref())?;
    expect_at(&*n.chain, tip, q.expect_tip_hash.as_deref())?;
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
        "tip_hash": hex::encode(committing.hash()),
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
                    "header": header_fields(&header)?,
                    "proof": serde_json::to_value(&proof).map_err(ise)?,
                }));
            }
        }
        let mut recent = Vec::new();
        let start = tip
            .height()
            .saturating_sub(qubiqoin_core::difficulty::WINDOW as u64 + 10);
        for h in start..tip.height() {
            recent.push(header_fields(
                &chain
                    .header_at(h)
                    .map_err(ise)?
                    .ok_or_else(|| ApiError::not_found("height"))?,
            )?);
        }
        Ok(json!({
            "tip": header_fields(&tip.header)?,
            "tip_hash": hex::encode(tip.hash),
            "recent": recent,
            "samples": samples,
        }))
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
    // The block of every entry: its hash and its time. Entries of one page
    // often share blocks.
    let mut blocks: HashMap<u64, (Option<String>, Option<u64>)> = HashMap::new();
    let mut txs = Vec::with_capacity(page.items.len());
    for e in &page.items {
        let (block, time) = match blocks.get(&e.height) {
            Some(b) => b.clone(),
            None => {
                let hash = n.chain.main_hash(e.height).map_err(ise)?;
                let time = match &hash {
                    Some(h) => n
                        .chain
                        .header_record(h)
                        .map_err(ise)?
                        .map(|r| r.header.timestamp),
                    None => None,
                };
                let b = (hash.map(hex::encode), time);
                blocks.insert(e.height, b.clone());
                b
            }
        };
        txs.push(json!({
            "height": e.height,
            "block": block,
            // The timestamp of that block, Unix seconds.
            "time": time,
            "txid": hex::encode(e.txid),
            "received": e.received,
            "sent": e.sent,
            "kind": if e.reward { "reward" } else { "tx" },
            "confirmations": (tip + 1).saturating_sub(e.height),
        }));
    }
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

/// How long an answer of `/v1/distribution` may be reused after the tip
/// moved: it reads every balance.
pub const DISTRIBUTION_REUSE: Duration = Duration::from_secs(30);

pub async fn distribution(State(n): S) -> R<Json<Value>> {
    let tip = n.chain.tip().hash;
    if let Some((hash, at, v)) = n.distribution.lock().as_ref()
        && (*hash == tip || at.elapsed() < DISTRIBUTION_REUSE)
    {
        return Ok(Json(v.clone()));
    }
    let v = distribution_value(&n).await?;
    *n.distribution.lock() = Some((tip, std::time::Instant::now(), v.clone()));
    Ok(Json(v))
}

async fn distribution_value(n: &Arc<Node>) -> R<Value> {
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
    Ok(json!({
        "height": s.height,
        "bands": out,
        "pool": s.pool,
        "unpaid_credits": s.unpaid_credits,
        "immature_rewards": s.immature_rewards,
    }))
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

/// The record of a name and its state for the next block.
///
/// States: `opening_soon` (names cannot be registered yet), `available`
/// (never registered), `active`, `grace` (expired, and only its owner can
/// renew it until `grace_end`), `expired` (the grace period is over: anyone
/// can register the name again; the record shown is the last one).
/// `registrable` says whether a REGISTER of the name would be accepted in
/// the next block as far as the name's state goes.
pub fn name_value(n: &Node, name: &[u8]) -> R<Value> {
    let p = n.chain.params();
    let next = n.chain.tip().height() + 1;
    let record = n.chain.name(name).map_err(ise)?;
    let display = String::from_utf8_lossy(name).into_owned();
    let fee = qubiqoin_core::names::name_fee_for_len(name.len());
    let open = next >= p.qid_open_height;
    let Some(r) = record else {
        return Ok(json!({
            "name": display,
            "state": if open { "available" } else { "opening_soon" },
            "registrable": open,
            "owner": Value::Null,
            "target": Value::Null,
            "outpoint": Value::Null,
            "registered": Value::Null,
            "expiry": Value::Null,
            "grace_end": Value::Null,
            "updated_height": Value::Null,
            "fee_to_register": fee,
        }));
    };
    let state = if r.is_active(next) {
        "active"
    } else if r.is_live(next, p.qid_grace) {
        "grace"
    } else {
        "expired"
    };
    let utxo = n.chain.utxo(&r.outpoint).map_err(ise)?;
    // The height of the block that holds the record's output: where the
    // record was written last (by a registration, an update or a renewal).
    let updated_height = match &utxo {
        Some(u) => Some(u.height),
        None => n
            .chain
            .tx_location(&r.outpoint.txid)
            .map_err(ise)?
            .map(|l| l.height),
    };
    let (owner, target) = match utxo {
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
        "state": state,
        "registrable": state == "expired" && open,
        "owner": owner,
        "target": target,
        "outpoint": crate::namemarket::format_outpoint(&r.outpoint),
        "registered": r.registered,
        "expiry": r.expiry,
        "grace_end": r.expiry.saturating_add(p.qid_grace),
        "updated_height": updated_height,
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

/// `GET /v1/name/{name}/history?limit=&cursor=`: newest first, a page at a
/// time.
pub async fn name_history(
    State(n): S,
    Path(name): Path<String>,
    Query(q): Query<PageQ>,
) -> R<Json<Value>> {
    let name = parse_name(&name)?;
    let (offset, limit) = q.resolve()?;
    let all = name_history_value(&n, &name)?;
    let total = all.len();
    let start = usize::try_from(offset).unwrap_or(usize::MAX).min(total);
    let end = start.saturating_add(limit).min(total);
    let page: Vec<Value> = all.into_iter().skip(start).take(end - start).collect();
    Ok(Json(json!({
        "name": String::from_utf8_lossy(&name),
        "history": page,
        "next": cursor((end < total).then_some(end as u64)),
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

/// A `u64` written as a decimal string (the form of the number rule: it
/// can exceed 2^53) or as a JSON number (accepted from programs that write
/// 64-bit integers exactly).
pub fn u64_text_or_number<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
    use serde::de::Error;
    match Value::deserialize(d)? {
        Value::Number(n) => n
            .as_u64()
            .ok_or_else(|| D::Error::custom("expected an unsigned 64-bit integer")),
        Value::String(s)
            if !s.is_empty() && s.len() <= 20 && s.bytes().all(|b| b.is_ascii_digit()) =>
        {
            s.parse().map_err(|_| D::Error::custom("out of range"))
        }
        _ => Err(D::Error::custom(
            "expected an unsigned 64-bit integer as a decimal string or a number",
        )),
    }
}

#[derive(Deserialize)]
pub struct SubmitReq {
    #[serde(deserialize_with = "u64_text_or_number")]
    job_id: u64,
    #[serde(deserialize_with = "u64_text_or_number")]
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
                // The round trip of the last ping, rounded up to a multiple
                // of 10 ms (an exact figure would help to match the two
                // ends of a connection); null before the first pong.
                "latency_ms": p.latency_ms,
            })
        })
        .collect()
}

/// `GET /v1/peers`: how many peers, and each of them without an address.
/// A node in public mode (`--public-api`) gives the counts only.
pub async fn peers(State(n): S) -> Json<Value> {
    let st = n.net.status();
    let peers = if n.options.public_api {
        Vec::new()
    } else {
        peers_value(&n)
    };
    Json(json!({
        "count": st.inbound + st.outbound,
        "inbound": st.inbound,
        "outbound": st.outbound,
        "peers": peers,
    }))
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
