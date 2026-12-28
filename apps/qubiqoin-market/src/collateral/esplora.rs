//! Public Bitcoin deposit observations using the Blockstream Esplora API.
//! Both services must agree. The transaction, header PoW, inclusion branch
//! and output are checked locally. This is NOT full-node consensus validation.
//! We still rely on the services for canonical block selection, height, MTP
//! and spent status. No endpoint here accepts or broadcasts transactions.

use super::{
    Evidence, Terms,
    bitcoin::{canonical_hex, witness},
};
use ::bitcoin::{
    BlockHash, CompactTarget, Network, Script, Target, Transaction, Txid,
    block::{Header, Version},
    consensus,
    constants::genesis_block,
    merkle_tree,
};
use reqwest::{StatusCode, blocking::Client, header::CACHE_CONTROL};
use serde::{Deserialize, de::DeserializeOwned};
use std::{
    collections::VecDeque,
    io::Read,
    sync::{LazyLock, Mutex},
    thread,
    time::{Duration, Instant},
};

const SOURCES: [&str; 2] = ["https://blockstream.info/api", "https://mempool.space/api"];
const TIMEOUT: Duration = Duration::from_secs(15);
const UNAVAILABLE: &str = "Both Bitcoin data sources must be current and agree.";
const INVALID: &str = "Bitcoin deposit is not confirmed, locked and available on both sources.";
type Check<T> = Result<T, &'static str>;

// Shared across requests and the observer. A normal idle hour needs about
// 240 tip checks plus two requests per new block / five-minute refresh.
// Leave capacity for health checks even under a burst of new publications.
#[derive(Default)]
struct Budget {
    calls: VecDeque<Instant>,
    proofs: VecDeque<Instant>,
    blocked: Option<Instant>,
}
impl Budget {
    fn allow(&mut self, at: Instant, health: bool) -> Check<()> {
        for q in [&mut self.calls, &mut self.proofs] {
            while q
                .front()
                .is_some_and(|t| at.saturating_duration_since(*t) >= Duration::from_secs(3600))
            {
                q.pop_front();
            }
        }
        if self.blocked.is_some_and(|until| at < until)
            || self.calls.len() >= 640
            || (!health && self.proofs.len() >= 340)
        {
            return Err(UNAVAILABLE);
        }
        self.calls.push_back(at);
        if !health {
            self.proofs.push_back(at);
        }
        Ok(())
    }
    fn throttle(&mut self, at: Instant, seconds: u64) {
        let until = at + Duration::from_secs(seconds.clamp(60, 86400));
        self.blocked = Some(self.blocked.map_or(until, |t| t.max(until)));
    }
}
static RATE: LazyLock<Mutex<Budget>> = LazyLock::new(Mutex::default);

#[derive(Default)]
pub(super) struct TipCache(Option<(Instant, Block)>);
impl TipCache {
    fn matching(&self, id: &str, time: u64, tick: Instant) -> Option<&Block> {
        let (at, b) = self.0.as_ref()?;
        (b.id == id
            && tick.saturating_duration_since(*at) < Duration::from_secs(300)
            && b.fresh(time).is_ok())
        .then_some(b)
    }
}

struct Sources<'a> {
    health: bool,
    // The parent builds this client without redirect or proxy support.
    client: &'a Client,
    start: Instant,
}

fn agree<T: Eq>(a: T, b: T) -> Check<T> {
    if a == b { Ok(a) } else { Err(UNAVAILABLE) }
}

impl Sources<'_> {
    fn get(&self, base: &'static str, path: &str, limit: u64) -> Check<Vec<u8>> {
        let budget = TIMEOUT
            .checked_sub(self.start.elapsed())
            .ok_or(UNAVAILABLE)?;
        let url = format!("{base}/{path}");
        let response = self
            .client
            .get(&url)
            .header(CACHE_CONTROL, "no-cache, no-store")
            .timeout(budget.min(Duration::from_secs(5)))
            .send()
            .map_err(|_| UNAVAILABLE)?;
        if response.status() == StatusCode::TOO_MANY_REQUESTS {
            let seconds = response
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok()?.parse().ok())
                .unwrap_or(90);
            RATE.lock()
                .map_err(|_| UNAVAILABLE)?
                .throttle(Instant::now(), seconds);
            // Only static service names and delays are logged. Never log an
            // observer request path, response body or transaction identifier.
            eprintln!(
                "Market observer paused after HTTP 429 from {base} for {} seconds",
                seconds.clamp(60, 86400)
            );
            return Err(UNAVAILABLE);
        }
        if response.status() != StatusCode::OK
            || response.url().as_str() != url
            || response.content_length().is_some_and(|n| n > limit)
        {
            return Err(UNAVAILABLE);
        }
        let mut bytes = Vec::new();
        response
            .take(limit + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| UNAVAILABLE)?;
        if bytes.len() as u64 > limit || self.start.elapsed() >= TIMEOUT {
            return Err(UNAVAILABLE);
        }
        Ok(bytes)
    }

    // No provider is a fallback. Compare parsed fields rather than JSON
    // formatting. Work on both sources simultaneously to limit tip skew.
    fn both<T: Eq + Send>(
        &self,
        path: &str,
        limit: u64,
        parse: impl Fn(Vec<u8>) -> Check<T> + Sync,
    ) -> Check<T> {
        // Charge the pair before spawning either worker. If either provider
        // requests a pause we must not keep polling it through the other leg.
        RATE.lock()
            .map_err(|_| UNAVAILABLE)?
            .allow(Instant::now(), self.health)?;
        thread::scope(|scope| {
            let other = thread::Builder::new()
                .spawn_scoped(scope, || parse(self.get(SOURCES[1], path, limit)?))
                .map_err(|_| UNAVAILABLE)?;
            let first = self.get(SOURCES[0], path, limit).and_then(&parse);
            let second = other.join().map_err(|_| UNAVAILABLE)?;
            agree(first?, second?)
        })
    }

    fn json<T: Eq + Send + DeserializeOwned>(&self, path: &str) -> Check<T> {
        self.both(path, 16_384, |b| {
            serde_json::from_slice(&b).map_err(|_| UNAVAILABLE)
        })
    }

    fn block_id(&self, path: &str) -> Check<String> {
        self.both(path, 80, |b| {
            let id = std::str::from_utf8(&b).map_err(|_| UNAVAILABLE)?.trim();
            if !canonical_hex(id, 32) {
                return Err(UNAVAILABLE);
            }
            Ok(id.to_owned())
        })
    }

    fn block(&self, id: &str) -> Check<Block> {
        let block: Block = self.json(&format!("block/{id}"))?;
        block.validate(id)?;
        Ok(block)
    }

    fn tip(&self, now: u64) -> Check<Block> {
        if self.block_id("block-height/0")?
            != genesis_block(Network::Bitcoin).block_hash().to_string()
        {
            return Err(UNAVAILABLE);
        }
        let block = self.block(&self.block_id("blocks/tip/hash")?)?;
        block.fresh(now)?;
        Ok(block)
    }
}

#[derive(Deserialize, PartialEq, Eq)]
struct Block {
    id: String,
    height: u64,
    version: i32,
    previousblockhash: String,
    merkle_root: String,
    timestamp: u32,
    mediantime: u64,
    bits: u32,
    nonce: u32,
    tx_count: u32,
}

impl Block {
    fn validate(&self, expected: &str) -> Check<()> {
        if self.id != expected
            || self.tx_count == 0
            || self.tx_count > 100_000
            || !canonical_hex(&self.previousblockhash, 32)
            || !canonical_hex(&self.merkle_root, 32)
        {
            return Err(UNAVAILABLE);
        }
        let header = Header {
            version: Version::from_consensus(self.version),
            prev_blockhash: self.previousblockhash.parse().map_err(|_| UNAVAILABLE)?,
            merkle_root: self.merkle_root.parse().map_err(|_| UNAVAILABLE)?,
            time: self.timestamp,
            bits: CompactTarget::from_consensus(self.bits),
            nonce: self.nonce,
        };
        let target = header.target();
        if target == Target::ZERO
            || target > Target::MAX_ATTAINABLE_MAINNET
            || target.to_compact_lossy() != header.bits
            || header.validate_pow(target).map_err(|_| UNAVAILABLE)?
                != expected.parse::<BlockHash>().map_err(|_| UNAVAILABLE)?
        {
            return Err(UNAVAILABLE);
        }
        Ok(())
    }
    fn fresh(&self, now: u64) -> Check<()> {
        if self.height < 6
            || self.height > u64::from(u32::MAX)
            || now.abs_diff(self.mediantime) > 7200
            || now.abs_diff(u64::from(self.timestamp)) > 7200
        {
            return Err(UNAVAILABLE);
        }
        Ok(())
    }
}

#[derive(Deserialize, PartialEq, Eq)]
struct Branch {
    block_height: u64,
    pos: u32,
    merkle: Vec<String>,
}

impl Branch {
    fn confirmations(&self, tip: u64) -> Check<u64> {
        if self.block_height == 0 || self.block_height > tip || tip - self.block_height < 5 {
            return Err(INVALID);
        }
        Ok(tip - self.block_height + 1)
    }

    fn verify(&self, id: Txid, block: &Block) -> Check<()> {
        if self.block_height != block.height
            || self.pos == 0
            || self.pos >= block.tx_count
            || self.merkle.len() > 17
        {
            return Err(INVALID);
        }
        let (mut hash, mut pos, mut count) = (id, self.pos, block.tx_count);
        for sibling in &self.merkle {
            if count <= 1 || !canonical_hex(sibling, 32) {
                return Err(INVALID);
            }
            let other = sibling.parse::<Txid>().map_err(|_| INVALID)?;
            // Bitcoin duplicates only the last node of an odd-width layer.
            if (other == hash) != ((pos ^ 1) >= count) {
                return Err(INVALID);
            }
            let pair = if pos & 1 == 0 {
                [hash, other]
            } else {
                [other, hash]
            };
            hash = merkle_tree::calculate_root(pair.into_iter()).ok_or(INVALID)?;
            pos /= 2;
            count = count.div_ceil(2);
        }
        if count != 1 || pos != 0 || hash.to_string() != block.merkle_root {
            return Err(INVALID);
        }
        Ok(())
    }
}

fn output(raw: &[u8], txid: Txid, vout: u32, amount: u64, script: &Script) -> Check<()> {
    let tx: Transaction = consensus::deserialize(raw).map_err(|_| INVALID)?;
    let out = tx.output.get(vout as usize).ok_or(INVALID)?;
    if tx.compute_txid() != txid
        || tx.is_coinbase()
        || tx.input.is_empty()
        || out.value.to_sat() != amount
        || out.script_pubkey.as_script() != script
    {
        return Err(INVALID);
    }
    Ok(())
}

#[derive(Deserialize)]
struct Outspend {
    spent: bool,
    txid: Option<String>,
    vin: Option<u32>,
    status: Option<serde_json::Value>,
}
fn unspent(bytes: Vec<u8>) -> Check<()> {
    let v: Outspend = serde_json::from_slice(&bytes).map_err(|_| UNAVAILABLE)?;
    if v.spent || v.txid.is_some() || v.vin.is_some() || v.status.is_some() {
        return Err(INVALID);
    }
    Ok(())
}

pub(super) fn health(client: &Client, now: u64, cache: &mut TipCache) -> Check<String> {
    let start = Instant::now();
    let sources = Sources {
        client,
        start,
        health: true,
    };
    // Both providers must return the same live hash on every sweep.
    // Reuse only the checked header for that exact hash. A failed request
    // cannot fall back to cached readiness.
    let hash = sources.block_id("blocks/tip/hash")?;
    if cache.matching(&hash, now, start).is_none() {
        if sources.block_id("block-height/0")?
            != genesis_block(Network::Bitcoin).block_hash().to_string()
        {
            return Err(UNAVAILABLE);
        }
        let block = sources.block(&hash)?;
        block.fresh(now)?;
        cache.0 = Some((start, block));
    }
    Ok(hash)
}

pub(super) fn check(client: &Client, o: &Terms, now: u64) -> Check<Evidence> {
    if o.side != "buy"
        || now >= o.expires
        || o.unlock <= o.expires
        || !canonical_hex(&o.txid, 32)
        || o.txid.bytes().all(|b| b == b'0')
        || o.vout == u32::MAX
    {
        return Err(INVALID);
    }
    let script = witness(&o.owner, o.unlock)?.to_p2wsh();
    let txid = o.txid.parse::<Txid>().map_err(|_| INVALID)?;
    let sources = Sources {
        health: false,
        client,
        start: Instant::now(),
    };
    let tip = sources.tip(now)?;
    if tip.mediantime >= o.expires {
        return Err(INVALID);
    }
    let path = format!("tx/{txid}");
    let branch: Branch = sources.json(&format!("{path}/merkle-proof"))?;
    let confirmations = branch.confirmations(tip.height)?;
    let block_id = sources.block_id(&format!("block-height/{}", branch.block_height))?;
    let block = sources.block(&block_id)?;
    branch.verify(txid, &block)?;
    let raw = sources.both(&format!("{path}/raw"), 4_000_000, Ok)?;
    output(&raw, txid, o.vout, o.btc_sats, &script)?;
    sources.both(&format!("{path}/outspend/{}", o.vout), 4096, unspent)?;
    if sources.block_id("blocks/tip/hash")? != tip.id {
        return Err(UNAVAILABLE);
    }
    let finished = now.saturating_add(sources.start.elapsed().as_secs());
    tip.fresh(finished)?;
    if finished >= o.expires {
        return Err(INVALID);
    }
    Ok(Evidence {
        tip: tip.id,
        height: tip.height,
        confirmations,
        mtp: tip.mediantime,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::bitcoin::{Amount, OutPoint, TxIn, TxOut, absolute::LockTime, transaction};

    #[test]
    fn budget_keeps_headroom_and_respects_retry_after() {
        let start = Instant::now();
        let mut budget = Budget::default();
        for _ in 0..340 {
            budget.allow(start, false).unwrap();
        }
        assert!(budget.allow(start, false).is_err());
        for _ in 0..300 {
            budget.allow(start, true).unwrap();
        }
        assert!(budget.allow(start, true).is_err());
        let later = start + Duration::from_secs(3600);
        budget.allow(later, true).unwrap();
        budget.throttle(later, 180);
        budget.throttle(later, 10);
        assert!(budget.allow(later, true).is_err());
        assert!(
            budget
                .allow(later + Duration::from_secs(179), false)
                .is_err()
        );
        budget
            .allow(later + Duration::from_secs(180), false)
            .unwrap();
    }
    #[test]
    fn cached_header_expires_and_requires_the_same_live_hash() {
        let at = Instant::now();
        let h = Block {
            height: 900_000,
            ..genesis()
        };
        let t = h.mediantime;
        let hash = h.id.clone();
        let cache = TipCache(Some((at, h)));
        assert!(cache.matching(&hash, t, at).is_some());
        assert!(cache.matching(&hash, t + 7201, at).is_none());
        assert!(
            cache
                .matching(&hash, t, at + Duration::from_secs(300))
                .is_none()
        );
        assert!(cache.matching(&"ff".repeat(32), t, at).is_none());
    }
    fn genesis() -> Block {
        let h = genesis_block(Network::Bitcoin).header;
        Block {
            id: h.block_hash().to_string(),
            height: 0,
            version: h.version.to_consensus(),
            previousblockhash: h.prev_blockhash.to_string(),
            merkle_root: h.merkle_root.to_string(),
            timestamp: h.time,
            mediantime: u64::from(h.time),
            bits: h.bits.to_consensus(),
            nonce: h.nonce,
            tx_count: 1,
        }
    }

    #[test]
    fn header_commitment_and_clock() {
        let b = genesis();
        b.validate(&b.id).unwrap();
        let mut changed = genesis();
        changed.nonce ^= 1;
        assert!(changed.validate(&b.id).is_err());
        assert!(b.validate(&"00".repeat(32)).is_err());
        let mut tip = Block {
            height: 800_000,
            ..genesis()
        };
        let now = tip.mediantime;
        tip.fresh(now).unwrap();
        tip.mediantime -= 7201;
        assert!(tip.fresh(now).is_err());
        tip.mediantime = now;
        tip.timestamp += 7201;
        assert!(tip.fresh(now).is_err());
    }

    #[test]
    fn outspend_and_provider_agreement() {
        unspent(br#"{"spent":false}"#.to_vec()).unwrap();
        for invalid in [
            r#"{"spent":true,"status":{"confirmed":false}}"#,
            r#"{"spent":true}"#,
            r#"{"spent":false,"vin":0}"#,
            r#"{"spent":false,"txid":"inconsistent"}"#,
            r#"{"spent":false,"spent":true}"#,
            r#"{}"#,
            r#"null"#,
        ] {
            assert!(unspent(invalid.as_bytes().to_vec()).is_err());
        }
        assert!(agree(1_u64, 2).is_err());
        assert!(
            agree(
                genesis(),
                Block {
                    height: 1,
                    ..genesis()
                }
            )
            .is_err()
        );
        assert!(agree(genesis(), genesis()).is_ok());
    }

    #[test]
    fn proof_matches_position_height_and_odd_tree_width() {
        let leaf = |i: u8| hex::encode([i; 32]).parse::<Txid>().unwrap();
        let entries = [leaf(1), leaf(2), leaf(3)];
        let root = merkle_tree::calculate_root(entries.into_iter()).unwrap();
        let left = merkle_tree::calculate_root(entries[..2].iter().copied()).unwrap();
        let block = Block {
            height: 100,
            tx_count: 3,
            merkle_root: root.to_string(),
            ..genesis()
        };
        let mut proof = Branch {
            block_height: 100,
            pos: 2,
            merkle: vec![leaf(3).to_string(), left.to_string()],
        };
        assert_eq!(proof.confirmations(105).unwrap(), 6);
        assert!(proof.confirmations(104).is_err());
        assert!(proof.confirmations(99).is_err());
        proof.verify(leaf(3), &block).unwrap();
        assert!(proof.verify(leaf(2), &block).is_err());
        proof.pos = 1;
        assert!(proof.verify(leaf(3), &block).is_err());
        proof.pos = 2;
        proof.block_height += 1;
        assert!(proof.verify(leaf(3), &block).is_err());
        proof.block_height -= 1;
        proof.merkle.push(leaf(4).to_string());
        assert!(proof.verify(leaf(3), &block).is_err());
        proof.merkle.truncate(1);
        assert!(proof.verify(leaf(3), &block).is_err());
    }

    #[test]
    fn unsigned_fixture_must_match_exact_txid_index_sats_and_witness_script() {
        let owner = "0279be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798";
        let script = witness(owner, 1_800_000_000).unwrap().to_p2wsh();
        let other = witness(owner, 1_800_000_001).unwrap().to_p2wsh();
        let input = OutPoint::new("01".repeat(32).parse().unwrap(), 0);
        let tx = Transaction {
            version: transaction::Version::TWO,
            lock_time: LockTime::ZERO,
            input: vec![TxIn {
                previous_output: input,
                ..Default::default()
            }],
            output: vec![TxOut {
                value: Amount::from_sat(12345),
                script_pubkey: script.clone(),
            }],
        };
        let id = tx.compute_txid();
        let raw = consensus::serialize(&tx);
        output(&raw, id, 0, 12345, &script).unwrap();
        assert!(output(&raw, input.txid, 0, 12345, &script).is_err());
        assert!(output(&raw, id, 1, 12345, &script).is_err());
        assert!(output(&raw, id, 0, 12346, &script).is_err());
        assert!(output(&raw, id, 0, 12345, &other).is_err());
        assert!(output(&raw[..raw.len() - 1], id, 0, 12345, &script).is_err());
    }
}
