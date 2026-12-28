//! Verify a seller's existing time lock against our own synchronized mainnet
//! DNA. The caller checks the owner's signature and reserves the outpoint.
//! These observations cannot authorize a spend or establish BTC settlement.
use super::{Evidence, Terms};
use qubiqoin_core::{Network, address::Address, emission::MAX_SUPPLY, policy::Policy};
use qubiqoin_wallet_core::market::is_hex;
use reqwest::{StatusCode, blocking::Client};
use serde::{Deserialize, de::DeserializeOwned};
use std::{env, io::Read, time::Duration};

const NETWORK: Network = Network::Mainnet;
const HOLD: u64 = 49 * 86_400;
const MIN_DEPTH: u64 = 6;
const MAX_MTP_SKEW: u64 = 2 * 3_600;
const UNAVAILABLE: &str = "The local QBQ node could not verify the deposit.";
const WRONG_CHAIN: &str = "Wait for a synchronized QBQ Mainnet node and a fresh chain clock.";
const INVALID: &str = "Expected a QBQ deposit locked to the seller for at least 49 days.";
const MISMATCH: &str =
    "The QBQ deposit is spent, pending a spend or differs from the signed terms.";
const CHANGED: &str = "The QBQ tip changed while checking the deposit. Refresh and retry.";

type Check<T> = Result<T, &'static str>;

fn port(value: Option<&str>) -> Check<u16> {
    match value {
        None => Ok(NETWORK.params().api_port),
        Some(s) if s.len() <= 5 && s.bytes().all(|b| b.is_ascii_digit()) => {
            s.parse::<u16>().ok().filter(|&p| p != 0).ok_or(UNAVAILABLE)
        }
        _ => Err(UNAVAILABLE),
    }
}

fn node_port() -> Check<u16> {
    match env::var("QBQ_MARKET_QBQ_PORT") {
        Ok(value) => port(Some(&value)),
        Err(env::VarError::NotPresent) => port(None),
        Err(_) => Err(UNAVAILABLE),
    }
}

fn read_json<T: DeserializeOwned>(reader: impl Read, limit: u64) -> Check<T> {
    let mut buf = Vec::new();
    reader
        .take(limit + 1)
        .read_to_end(&mut buf)
        .map_err(|_| UNAVAILABLE)?;
    if buf.len() as u64 > limit {
        return Err(UNAVAILABLE);
    }
    serde_json::from_slice(&buf).map_err(|_| UNAVAILABLE)
}

// The caller supplies a blocking client with proxies and redirects disabled.
// Only the configured numeric port varies. No address or URL from an order
// is accepted here. Read directly, bypassing any public API cache.
fn get<T: DeserializeOwned>(client: &Client, port: u16, path: &str, limit: u64) -> Check<T> {
    let url = format!("http://127.0.0.1:{port}/v1/{path}");
    let reply = client
        .get(&url)
        .timeout(Duration::from_secs(3))
        .header(reqwest::header::CACHE_CONTROL, "no-cache, no-store")
        .send()
        .map_err(|_| UNAVAILABLE)?;
    if reply.status() != StatusCode::OK
        || reply.url().as_str() != url
        || reply.content_length().is_some_and(|length| length > limit)
    {
        return Err(UNAVAILABLE);
    }
    read_json(reply, limit)
}

fn hash(value: &str) -> bool {
    is_hex(value, 64) && value.bytes().any(|b| b != b'0')
}

#[derive(Deserialize)]
struct Info {
    network: String,
    chain_id: String,
    genesis: String,
    synced: bool,
    peers: u64,
    best_peer_height: u64,
    height: u64,
    tip: String,
    median_time: u64,
}

impl Info {
    fn validate(&self, now: u64) -> Check<()> {
        let params = NETWORK.params();
        if self.network != NETWORK.as_str()
            || self.chain_id != params.chain_id
            || self.genesis != hex::encode(params.genesis_hash())
            || !self.synced
            || self.peers == 0
            || self.best_peer_height > self.height
            || self.height < MIN_DEPTH
            || !hash(&self.tip)
            || self.median_time < params.genesis_time
            || self.median_time.abs_diff(now) > MAX_MTP_SKEW
        {
            return Err(WRONG_CHAIN);
        }
        Ok(())
    }
}

#[derive(Deserialize)]
struct Output {
    kind: String,
    index: u32,
    value: u64,
    address: Option<String>,
}

#[derive(Deserialize)]
struct Utxo {
    txid: String,
    height: u64,
    confirmations: u64,
    reward: bool,
    #[serde(flatten)]
    output: Output,
}

#[derive(Deserialize)]
struct Transaction {
    txid: String,
    height: u64,
    block: String,
    confirmations: u64,
    status: String,
    in_main_chain: bool,
    outputs: Vec<TxOutput>,
}

#[derive(Deserialize)]
struct TxOutput {
    spent: bool,
    // A missing field is invalid. Only an explicit null confirms that the
    // local mempool has no known spender for this output.
    spent_by: serde_json::Value,
    #[serde(flatten)]
    output: Output,
}

struct Expected<'a> {
    txid: &'a str,
    vout: u32,
    amount: u64,
    address: String,
    unlock: u64,
}

impl<'a> Expected<'a> {
    fn new(txid: &'a str, vout: u32, owner: &str, amount: u64, unlock: u64) -> Check<Self> {
        if !hash(txid)
            || !hash(owner)
            || vout >= u32::from(u16::MAX)
            || !(1..=MAX_SUPPLY).contains(&amount)
        {
            return Err(INVALID);
        }
        let mut key = [0u8; 32];
        hex::decode_to_slice(owner, &mut key).map_err(|_| INVALID)?;
        let policy = Policy::timelock_time(1, &[key], unlock).map_err(|_| INVALID)?;
        Ok(Self {
            txid,
            vout,
            amount,
            address: Address::new(NETWORK, policy.commitment()).encode(),
            unlock,
        })
    }

    fn matches(&self, output: &Output) -> bool {
        output.kind == "pay"
            && output.index == self.vout
            && output.value == self.amount
            && output.address.as_deref() == Some(self.address.as_str())
    }

    fn verify(
        &self,
        before: &Info,
        coin: &Utxo,
        tx: &Transaction,
        after: &Info,
        now: u64,
    ) -> Check<Evidence> {
        before.validate(now)?;
        after.validate(now)?;
        if before.tip != after.tip
            || before.height != after.height
            || before.median_time != after.median_time
        {
            return Err(CHANGED);
        }
        if self.unlock <= now.max(after.median_time) {
            return Err(INVALID);
        }
        let depth = after
            .height
            .checked_sub(coin.height)
            .and_then(|d| d.checked_add(1))
            .ok_or(MISMATCH)?;
        let out = tx.outputs.get(self.vout as usize).ok_or(MISMATCH)?;
        if coin.txid != self.txid
            || coin.reward
            || coin.height == 0
            || coin.confirmations != depth
            || !self.matches(&coin.output)
            || tx.txid != self.txid
            || tx.status != "confirmed"
            || !tx.in_main_chain
            || !hash(&tx.block)
            || tx.height != coin.height
            || tx.confirmations != depth
            || !self.matches(&out.output)
            || out.spent
            || !out.spent_by.is_null()
            || tx
                .outputs
                .iter()
                .enumerate()
                .any(|(i, row)| row.output.index as usize != i)
        {
            return Err(MISMATCH);
        }
        if depth < MIN_DEPTH {
            return Err("Wait for six QBQ confirmations of the seller deposit.");
        }
        Ok(Evidence {
            tip: after.tip.clone(),
            height: after.height,
            confirmations: depth,
            mtp: after.median_time,
        })
    }
}

pub(super) fn health(client: &Client, now: u64) -> Check<()> {
    get::<Info>(client, node_port()?, "info", 65536)?.validate(now)
}

pub(super) fn check(client: &Client, o: &Terms, now: u64) -> Check<Evidence> {
    if o.side != "sell"
        || o.created
            .checked_add(HOLD)
            .is_none_or(|release| o.unlock < release)
        || o.expires > o.unlock
        || o.expires <= now
        || o.expires <= o.created
    {
        return Err(INVALID);
    }
    let expected = Expected::new(&o.txid, o.vout, &o.owner, o.qbq_qubits, o.unlock)?;
    let port = node_port()?;
    let before: Info = get(client, port, "info", 65536)?;
    before.validate(now)?;
    let coin = get(client, port, &format!("utxo/{}/{}", o.txid, o.vout), 65536)?;
    let tx = get(client, port, &format!("tx/{}", o.txid), 8 << 20)?;
    let after = get(client, port, "info", 65536)?;
    expected.verify(&before, &coin, &tx, &after, now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    const NOW: u64 = 1_800_000_000;
    const RELEASE: u64 = NOW + HOLD;
    const AMOUNT: u64 = 123_456_789;

    fn parse<T: DeserializeOwned>(v: &Value) -> Check<T> {
        read_json(serde_json::to_vec(v).unwrap().as_slice(), 65536)
    }

    fn fixture() -> [Value; 4] {
        let info = json!({
            "network":"mainnet", "chain_id":"qubiqoin-mainnet-1",
            "genesis":hex::encode(NETWORK.params().genesis_hash()),
            "synced":true, "peers":3, "best_peer_height":100,
            "height":100, "tip":"ab".repeat(32), "median_time":NOW - 300
        });
        let commitment = Policy::timelock_time(1, &[[8; 32]], RELEASE)
            .unwrap()
            .commitment();
        let address = Address::new(NETWORK, commitment).encode();
        let coin = json!({
            "index":1, "kind":"pay", "value":AMOUNT, "address":address,
            "txid":"cd".repeat(32), "height":95, "confirmations":6,
            "reward":false, "spendable_height":95
        });
        let tx = json!({
            "txid":"cd".repeat(32), "block":"ef".repeat(32), "status":"confirmed",
            "in_main_chain":true, "height":95, "confirmations":6,
            "outputs":[
                {"index":0, "value":0, "kind":"data", "address":null, "spent":false, "spent_by":null},
                {"index":1, "value":AMOUNT, "kind":"pay", "address":address, "spent":false, "spent_by":null}
            ]
        });
        [info.clone(), coin, tx, info]
    }

    fn inspect([before, coin, tx, after]: &[Value; 4]) -> Check<Evidence> {
        Expected::new(&"cd".repeat(32), 1, &hex::encode([8; 32]), AMOUNT, RELEASE)?.verify(
            &parse(before)?,
            &parse(coin)?,
            &parse(tx)?,
            &parse(after)?,
            NOW,
        )
    }

    #[test]
    fn exact_timelock_and_six_confirmations() {
        let mut f = fixture();
        let evidence = inspect(&f).unwrap();
        assert_eq!(evidence.height, 100);
        assert_eq!(evidence.tip, "ab".repeat(32));
        assert_eq!(evidence.mtp, NOW - 300);
        assert_eq!(evidence.confirmations, 6);
        // Spending unrelated outputs is not a spend of this deposit.
        f[2]["outputs"][0]["spent_by"] = json!("bb".repeat(32));
        assert!(inspect(&f).is_ok());
        for block in [1, 2] {
            f[block]["height"] = json!(96);
            f[block]["confirmations"] = json!(5);
        }
        assert!(inspect(&f).is_err());
    }

    #[test]
    fn reject_disconnected_stale_or_changed_nodes_at_either_boundary() {
        for index in [0, 3] {
            for (field, changed) in [
                ("network", json!("devnet")),
                ("chain_id", json!("other")),
                (
                    "genesis",
                    json!(hex::encode(Network::Devnet.params().genesis_hash())),
                ),
                ("peers", json!(0)),
                ("synced", json!(false)),
                ("best_peer_height", json!(101)),
                ("height", json!(101)),
                ("tip", json!("cd".repeat(32))),
                ("median_time", json!(NOW - 299)),
            ] {
                let mut f = fixture();
                f[index][field] = changed;
                assert!(inspect(&f).is_err(), "{index} {field}");
            }
        }
        for bad in [NOW - MAX_MTP_SKEW - 1, NOW + MAX_MTP_SKEW + 1, 0] {
            let mut f = fixture();
            f[0]["median_time"] = json!(bad);
            f[3]["median_time"] = json!(bad);
            assert!(inspect(&f).is_err());
        }
    }

    #[test]
    fn reject_other_sellers_unlocked_outputs_or_other_deadlines() {
        for policy in [
            Policy::timelock_time(1, &[[9; 32]], RELEASE).unwrap(),
            Policy::timelock_time(1, &[[8; 32]], RELEASE - 1).unwrap(),
            Policy::single([8; 32]).unwrap(),
            Policy::timelock_time(1, &[[8; 32], [9; 32]], RELEASE).unwrap(),
        ] {
            let mut f = fixture();
            let addr = Address::new(NETWORK, policy.commitment()).encode();
            f[1]["address"] = json!(addr);
            f[2]["outputs"][1]["address"] = json!(addr);
            assert!(inspect(&f).is_err());
        }
        let mut f = fixture();
        for i in [0, 3] {
            f[i]["median_time"] = json!(RELEASE);
        }
        let id = "cd".repeat(32);
        let expected = Expected::new(&id, 1, &hex::encode([8; 32]), AMOUNT, RELEASE).unwrap();
        assert!(
            expected
                .verify(
                    &parse(&f[0]).unwrap(),
                    &parse(&f[1]).unwrap(),
                    &parse(&f[2]).unwrap(),
                    &parse(&f[3]).unwrap(),
                    RELEASE - 1
                )
                .is_err()
        );
    }

    #[test]
    fn cross_check_index_and_unspent_state() {
        for (path, changed) in [
            ("/1/txid", json!("aa".repeat(32))),
            ("/1/height", json!(0)),
            ("/1/height", json!(101)),
            ("/1/confirmations", json!(7)),
            ("/1/reward", json!(true)),
            ("/1/index", json!(0)),
            ("/1/value", json!(AMOUNT - 1)),
            ("/1/value", json!(123456789.0)),
            ("/1/address", Value::Null),
            ("/1/kind", json!("name_commit")),
            ("/2/txid", json!("aa".repeat(32))),
            ("/2/block", Value::Null),
            ("/2/height", json!(94)),
            ("/2/confirmations", json!(7)),
            ("/2/in_main_chain", json!(false)),
            ("/2/status", json!("mempool")),
            ("/2/outputs/0/index", json!(1)),
            ("/2/outputs/1/value", json!(AMOUNT + 1)),
            ("/2/outputs/1/address", json!("other")),
            ("/2/outputs/1/kind", json!("name")),
            ("/2/outputs/1/spent", json!(true)),
            ("/2/outputs/1/spent_by", json!("ab".repeat(32))),
            ("/2/outputs/1/spent_by", json!(false)),
        ] {
            let mut rows = json!(fixture());
            *rows.pointer_mut(path).unwrap() = changed;
            assert!(
                inspect(&serde_json::from_value(rows).unwrap()).is_err(),
                "{path}"
            );
        }
        let mut f = fixture();
        f[2]["outputs"][1]
            .as_object_mut()
            .unwrap()
            .remove("spent_by");
        assert!(inspect(&f).is_err());
    }

    #[test]
    fn only_numeric_port_and_bounded_unambiguous_node_replies() {
        assert_eq!(port(None).unwrap(), 40334);
        assert_eq!(port(Some("15000")).unwrap(), 15000);
        for bad in ["", "0", "65536", "40334/x", "+1", "host:80", " 1"] {
            assert!(port(Some(bad)).is_err());
        }
        let order = |id: &str| Expected::new(id, 1, &hex::encode([8; 32]), AMOUNT, RELEASE).is_ok();
        for bad in [
            "a".repeat(63),
            "A".repeat(64),
            "0".repeat(64),
            "../".repeat(22),
        ] {
            assert!(!order(&bad));
        }
        let valid = fixture()[0].to_string();
        assert!(read_json::<Info>(valid.as_bytes(), valid.len() as u64 - 1).is_err());
        let duplicate = valid.replacen('{', "{\"height\":100,", 1);
        assert!(read_json::<Info>(duplicate.as_bytes(), 65536).is_err());
    }
}
