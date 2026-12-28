//! Verify a single, buyer-owned Bitcoin timelock on our own Bitcoin Core.
//! An eligible output proves a hold, not an HTLC, fill or settlement.
//! No caller supplies a URL, credentials, chain observations or spend.

use super::{Evidence, Terms};
use bitcoin::{
    CompressedPublicKey, Network, ScriptBuf,
    blockdata::constants::genesis_block,
    opcodes::all::{OP_CHECKSIG, OP_CLTV, OP_DROP},
    script::Builder,
    secp256k1::{Message, Secp256k1, ecdsa::Signature},
};
use reqwest::blocking::Client;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json, value::RawValue};
use std::{
    fs::File,
    io::Read,
    path::PathBuf,
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

const OFFLINE: &str = "Bitcoin Core unavailable.";
const INVALID: &str = "Invalid Bitcoin collateral.";
const BAD_SIGNATURE: &str = "Invalid Bitcoin ownership signature.";
const LIMIT: u64 = 64 * 1024;
const MAX_AGE: u64 = 7200;
const RPC_BUDGET: Duration = Duration::from_secs(8);
type Checked<T> = Result<T, &'static str>;

pub(super) fn canonical_hex(text: &str, bytes: usize) -> bool {
    text.len() == bytes * 2
        && text
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

fn key(owner: &str) -> Checked<CompressedPublicKey> {
    if !canonical_hex(owner, 33) {
        return Err(INVALID);
    }
    owner.parse().map_err(|_| INVALID)
}

/// Compact r || s, with a canonical low S. The caller commits to the entire
/// action and both networks in the supplied domain-separated digest.
pub(super) fn verify(owner: &str, digest: [u8; 32], sig: &str) -> Checked<()> {
    let owner = key(owner)?;
    if !canonical_hex(sig, 64) {
        return Err(BAD_SIGNATURE);
    }
    let mut bytes = [0u8; 64];
    hex::decode_to_slice(sig, &mut bytes).map_err(|_| BAD_SIGNATURE)?;
    let mut signature = Signature::from_compact(&bytes).map_err(|_| BAD_SIGNATURE)?;
    signature.normalize_s();
    if signature.serialize_compact() != bytes {
        return Err(BAD_SIGNATURE);
    }
    Secp256k1::verification_only()
        .verify_ecdsa(&Message::from_digest(digest), &signature, &owner.0)
        .map_err(|_| BAD_SIGNATURE)
}

pub(super) fn witness(owner: &str, unlock: u64) -> Checked<ScriptBuf> {
    if !(500_000_000..=u64::from(u32::MAX)).contains(&unlock) {
        return Err(INVALID);
    }
    Ok(Builder::new()
        .push_int(unlock as i64)
        .push_opcode(OP_CLTV)
        .push_opcode(OP_DROP)
        .push_slice(key(owner)?.to_bytes())
        .push_opcode(OP_CHECKSIG)
        .into_script())
}

// Parse the actual JSON number, never a binary float. Bitcoin Core prints a
// plain decimal amount in BTC. Reject extra precision, exponent and strings.
fn satoshis(raw: &RawValue) -> Checked<u64> {
    let amount = raw.get();
    let (whole, fraction) = amount.split_once('.').unwrap_or((amount, ""));
    if whole.is_empty()
        || whole.len() > 8
        || fraction.len() > 8
        || !whole
            .bytes()
            .chain(fraction.bytes())
            .all(|c| c.is_ascii_digit())
    {
        return Err(INVALID);
    }
    let units = whole.parse::<u64>().map_err(|_| INVALID)?;
    let part = fraction
        .bytes()
        .fold(0u64, |n, c| n * 10 + u64::from(c - b'0'));
    let sats = units * 100_000_000 + part * 10u64.pow(8 - fraction.len() as u32);
    if sats == 0 || sats > 2_100_000_000_000_000 {
        return Err(INVALID);
    }
    Ok(sats)
}

#[derive(Deserialize)]
struct Reply<'a> {
    id: String,
    error: Option<Value>,
    #[serde(borrow)]
    result: &'a RawValue,
}

fn decode<T: DeserializeOwned>(body: &[u8], method: &str) -> Checked<T> {
    let reply: Reply<'_> = serde_json::from_slice(body).map_err(|_| OFFLINE)?;
    if reply.id != method || reply.error.is_some() {
        return Err(OFFLINE);
    }
    serde_json::from_str(reply.result.get()).map_err(|_| OFFLINE)
}

struct Core<'a> {
    client: &'a Client,
    url: String,
    cookie: Zeroizing<String>,
    started: Instant,
}

impl<'a> Core<'a> {
    fn open(client: &'a Client) -> Checked<Self> {
        let port = std::env::var("QBQ_MARKET_BTC_PORT")
            .ok()
            .and_then(|s| s.parse::<u16>().ok())
            .filter(|p| *p != 0)
            .ok_or(OFFLINE)?;
        let path = PathBuf::from(std::env::var_os("QBQ_MARKET_BTC_COOKIE").ok_or(OFFLINE)?);
        if !path.is_absolute() || !path.symlink_metadata().is_ok_and(|m| m.is_file()) {
            return Err(OFFLINE);
        }
        let file = File::open(path).map_err(|_| OFFLINE)?;
        let meta = file.metadata().map_err(|_| OFFLINE)?;
        if !meta.is_file() || meta.len() > 256 {
            return Err(OFFLINE);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // Permit a dedicated read-only service group, never other users.
            if meta.permissions().mode() & 0o137 != 0 {
                return Err(OFFLINE);
            }
        }
        let mut cookie = Zeroizing::new(String::new());
        file.take(257)
            .read_to_string(&mut cookie)
            .map_err(|_| OFFLINE)?;
        let password = cookie
            .trim_end()
            .strip_prefix("__cookie__:")
            .ok_or(OFFLINE)?;
        if cookie.len() > 256 || !canonical_hex(password, 32) {
            return Err(OFFLINE);
        }
        Ok(Self {
            client,
            url: format!("http://127.0.0.1:{port}/"),
            cookie,
            started: Instant::now(),
        })
    }

    // The supplied blocking client must disable proxies and redirects.
    fn rpc<T: DeserializeOwned>(&self, method: &'static str, params: Value) -> Checked<T> {
        let time = RPC_BUDGET
            .checked_sub(self.started.elapsed())
            .ok_or(OFFLINE)?;
        let password = self
            .cookie
            .trim_end()
            .strip_prefix("__cookie__:")
            .ok_or(OFFLINE)?;
        let response = self
            .client
            .post(&self.url)
            .timeout(time)
            .basic_auth("__cookie__", Some(password))
            .json(&json!({"jsonrpc":"2.0","id":method,"method":method,"params":params}))
            .send()
            .map_err(|_| OFFLINE)?;
        if response.status() != reqwest::StatusCode::OK || response.url().as_str() != self.url {
            return Err(OFFLINE);
        }
        let mut body = Vec::new();
        response
            .take(LIMIT + 1)
            .read_to_end(&mut body)
            .map_err(|_| OFFLINE)?;
        if body.len() > LIMIT as usize || self.started.elapsed() >= RPC_BUDGET {
            return Err(OFFLINE);
        }
        decode(&body, method)
    }

    fn tip(&self, now: u64) -> Checked<Tip> {
        let tip: Tip = self.rpc("getblockchaininfo", json!([]))?;
        tip.validate(now)?;
        Ok(tip)
    }

    fn mainnet(&self, now: u64) -> Checked<Tip> {
        let genesis: String = self.rpc("getblockhash", json!([0]))?;
        if genesis != genesis_block(Network::Bitcoin).block_hash().to_string() {
            return Err(OFFLINE);
        }
        self.tip(now)
    }
}

#[derive(Debug, Deserialize, Eq, PartialEq)]
struct Tip {
    chain: String,
    blocks: u64,
    headers: u64,
    bestblockhash: String,
    initialblockdownload: bool,
    mediantime: u64,
    time: u64,
}

impl Tip {
    fn validate(&self, now: u64) -> Checked<()> {
        if self.chain != "main"
            || self.initialblockdownload
            || self.blocks != self.headers
            || self.blocks < 6
            || !canonical_hex(&self.bestblockhash, 32)
            || self.bestblockhash.bytes().all(|c| c == b'0')
            || self.mediantime.abs_diff(now) > MAX_AGE
            || self.time.abs_diff(now) > MAX_AGE
        {
            return Err(OFFLINE);
        }
        Ok(())
    }
}

#[derive(Deserialize)]
struct Script {
    hex: String,
}

#[derive(Deserialize)]
struct Unspent {
    bestblock: String,
    confirmations: u64,
    coinbase: bool,
    value: Box<RawValue>,
    #[serde(rename = "scriptPubKey")]
    script: Script,
}

fn eligible(
    before: Tip,
    after: Tip,
    observed: Option<Unspent>,
    expected_script: &ScriptBuf,
    amount: u64,
    expires: u64,
) -> Checked<Evidence> {
    let coin = observed.ok_or(INVALID)?;
    if before != after
        || coin.bestblock != before.bestblockhash
        || coin.coinbase
        || !(6..=before.blocks).contains(&coin.confirmations)
        || before.mediantime >= expires
        || coin.script.hex != hex::encode(expected_script.as_bytes())
        || satoshis(&coin.value)? != amount
    {
        return Err(INVALID);
    }
    Ok(Evidence {
        tip: before.bestblockhash,
        height: before.blocks,
        confirmations: coin.confirmations,
        mtp: before.mediantime,
    })
}

pub(super) fn health(client: &Client, now: u64) -> Checked<()> {
    Core::open(client)?.mainnet(now).map(|_| ())
}

pub(super) fn check(client: &Client, o: &Terms, now: u64) -> Checked<Evidence> {
    if o.side != "buy"
        || now >= o.expires
        || o.unlock <= o.expires
        || !canonical_hex(&o.txid, 32)
        || o.txid.bytes().all(|c| c == b'0')
        || o.vout == u32::MAX
    {
        return Err(INVALID);
    }
    let script = witness(&o.owner, o.unlock)?.to_p2wsh();
    let core = Core::open(client)?;
    let before = core.mainnet(now)?;
    // Include Core's mempool, so a pending spend suppresses the listing.
    // The order journal must separately prevent reusing this exact outpoint.
    let coin = core.rpc("gettxout", json!([o.txid, o.vout, true]))?;
    let after = core.tip(now)?;
    if now.saturating_add(core.started.elapsed().as_secs()) >= o.expires {
        return Err(INVALID);
    }
    eligible(before, after, coin, &script, o.btc_sats, o.expires)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Public fixture only. No signing, transaction creation or network calls.
    const OWNER: &str = "0279be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798";
    const END: u64 = 1_800_000_000;
    const RATE: u64 = 123_456_789;

    #[test]
    fn exact_canonical_buy_script() {
        let script = witness(OWNER, END).unwrap();
        assert_eq!(
            hex::encode(script.as_bytes()),
            format!("0400d2496bb17521{OWNER}ac")
        );
        let target = script.to_p2wsh();
        assert!(target.is_p2wsh());
        assert_ne!(target, witness(OWNER, END + 1).unwrap().to_p2wsh());
        let other = OWNER.replacen("02", "03", 1);
        assert_ne!(target, witness(&other, END).unwrap().to_p2wsh());
        assert!(witness(OWNER, 499_999_999).is_err());
        assert!(witness(OWNER, u64::from(u32::MAX) + 1).is_err());
        for invalid in [
            OWNER.to_uppercase(),
            OWNER[2..].to_string(),
            "00".repeat(33),
        ] {
            assert!(witness(&invalid, END).is_err());
        }
        for invalid in [
            "ff".repeat(64),
            "00".repeat(64),
            "01".repeat(63),
            "AB".repeat(64),
        ] {
            assert!(verify(OWNER, [0; 32], &invalid).is_err());
        }
    }

    #[test]
    fn bitcoin_core_values_remain_exact() {
        for (literal, expected) in [
            ("0.00000001", 1),
            ("1.23456789", RATE),
            ("2.5", 250_000_000),
            ("20999999.99999999", 2_099_999_999_999_999),
            ("21000000", 2_100_000_000_000_000),
        ] {
            let n: &RawValue = serde_json::from_str(literal).unwrap();
            assert_eq!(satoshis(n).unwrap(), expected);
        }
        for literal in [
            "0",
            "-0.3",
            "1e-8",
            "0.000000001",
            "21000000.00000001",
            "123456789",
            r#""1.00""#,
            "null",
            "false",
        ] {
            let n: &RawValue = serde_json::from_str(literal).unwrap();
            assert!(satoshis(n).is_err(), "{literal}");
        }
    }

    fn tip() -> Tip {
        Tip {
            chain: "main".into(),
            blocks: 900000,
            headers: 900000,
            bestblockhash: "ad".repeat(32),
            initialblockdownload: false,
            time: END - 300,
            mediantime: END - 2700,
        }
    }

    #[test]
    fn synchronized_mainnet_only() {
        tip().validate(END).unwrap();
        for bad in [
            Tip {
                chain: "regtest".into(),
                ..tip()
            },
            Tip {
                initialblockdownload: true,
                ..tip()
            },
            Tip {
                headers: 900001,
                ..tip()
            },
            Tip {
                time: END - 7201,
                ..tip()
            },
            Tip {
                mediantime: END - 7201,
                ..tip()
            },
            Tip {
                bestblockhash: "00".repeat(32),
                ..tip()
            },
        ] {
            assert!(bad.validate(END).is_err());
        }
    }

    fn example_response(expected: &ScriptBuf) -> String {
        json!({
            "id":"gettxout", "error":null,
            "result":{
                "value":1.23456789,"bestblock":tip().bestblockhash,"coinbase":false,
                "confirmations":6, "scriptPubKey":{"hex":hex::encode(expected.as_bytes())}
            }
        })
        .to_string()
    }

    #[test]
    fn exact_output_on_same_fresh_tip_only() {
        let script = witness(OWNER, END).unwrap().to_p2wsh();
        let response = example_response(&script);
        let coin = || decode::<Option<Unspent>>(response.as_bytes(), "gettxout").unwrap();
        let accept = |v| eligible(tip(), tip(), v, &script, RATE, END - 1);
        assert_eq!(accept(coin()).unwrap().confirmations, 6);
        let spent = decode(br#"{"id":"gettxout","result":null}"#, "gettxout").unwrap();
        assert!(accept(spent).is_err());
        assert!(eligible(tip(), tip(), coin(), &script, RATE - 1, END - 1).is_err());
        assert!(eligible(tip(), tip(), coin(), &script, RATE, tip().mediantime).is_err());
        assert!(
            eligible(
                tip(),
                Tip {
                    bestblockhash: "ab".repeat(32),
                    ..tip()
                },
                coin(),
                &script,
                RATE,
                END - 1
            )
            .is_err()
        );
        for change in 0..5 {
            let mut v = coin().unwrap();
            match change {
                0 => v.coinbase = true,
                1 => v.confirmations = 5,
                2 => v.confirmations = 900001,
                3 => v.bestblock = "ab".repeat(32),
                _ => v.script.hex.push_str("00"),
            }
            assert!(accept(Some(v)).is_err());
        }
        assert!(decode::<Option<Unspent>>(response.as_bytes(), "other").is_err());
        assert!(
            decode::<Option<Unspent>>(
                br#"{"id":"gettxout","error":{"code":-8},"result":null}"#,
                "gettxout"
            )
            .is_err()
        );
    }
}
