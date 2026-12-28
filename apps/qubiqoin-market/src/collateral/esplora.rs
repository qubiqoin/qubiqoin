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
    io::Read,
    thread,
    time::{Duration, Instant},
};

const SOURCES: [&str; 2] = ["https://blockstream.info/api", "https://mempool.space/api"];
const TIMEOUT: Duration = Duration::from_secs(15);
const UNAVAILABLE: &str = "Both Bitcoin data sources must be current and agree.";
const INVALID: &str = "Bitcoin deposit is not confirmed, locked and available on both sources.";
type Check<T> = Result<T, &'static str>;

struct Sources<'a> {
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

pub(super) fn health(client: &Client, now: u64) -> Check<()> {
    let sources = Sources {
        client,
        start: Instant::now(),
    };
    sources.tip(now).map(|_| ())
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
