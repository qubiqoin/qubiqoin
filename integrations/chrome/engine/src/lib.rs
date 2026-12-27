//! A single-address QBQ wallet for a disposable, local extension worker.
//! No networking, clock, filesystem or Chrome APIs are available to the wallet engine.
//! Every signature covers all inputs, their previous outputs and all destinations.
#![forbid(unsafe_code)]

use qubiqoin_core::{
    Hash32, Network, OutPoint, Transaction, TxOut,
    address::Address,
    consensus::{StateView, TxContext, TxOverlay, Utxo, check_tx_full},
    emission::MAX_SUPPLY,
    names::NameRecord,
    policy::Policy,
    reward::{Account, RewardView},
    sighash::{SighashCache, SighashFlag},
    tx::{Auth, TX_VERSION, Witness},
};
use qubiqoin_crypto::{
    aead,
    kdf::{Argon2Params, argon2id},
    pqdual::SecretBundle,
};
use qubiqoin_wallet_core::{
    KeyPath, RecoveryPhrase,
    keys::Purpose,
    market::{self, Action, Signed},
    password::strength,
    relay::AdaptiveRelay,
    send::{PAY_OUTPUT_BYTES, RELAY_DUST_THRESHOLD, SINGLE_OWNER_INPUT_BYTES, fee_for},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use wasm_bindgen::prelude::*;
use zeroize::Zeroizing;

const NETWORK: Network = Network::Mainnet;
const KDF: Argon2Params = Argon2Params {
    m_cost_kib: 64 * 1024,
    t_cost: 3,
    p_cost: 1,
};
const AAD: &[u8] = b"Qubiqoin/chrome/v1/mainnet/receive/0/0";
const MAX_INPUTS: usize = 8;
const MAX_FEE: u64 = 1_000_000; // 0.01 QBQ absolute ceiling
type Checked<T> = Result<T, &'static str>;

fn keys(phrase: &RecoveryPhrase) -> SecretBundle {
    phrase
        .master_seed("")
        .secret_bundle(NETWORK, &KeyPath::new(0, Purpose::Receive, 0))
}

fn policy(secret: &SecretBundle) -> Checked<Policy> {
    Policy::single(secret.public().key_id()).map_err(|_| "Could not derive the wallet policy.")
}

fn address(phrase: &RecoveryPhrase) -> Checked<String> {
    Ok(Address::new(NETWORK, policy(&keys(phrase))?.commitment()).encode())
}

fn decrypt(encoded: &str, password: &str) -> Checked<RecoveryPhrase> {
    let failure = "Incorrect password or damaged wallet.";
    if encoded.len() != 240 || password.len() > 512 {
        return Err(failure);
    }
    let raw = hex::decode(encoded).map_err(|_| failure)?;
    let salt: &[u8; 32] = raw[..32].try_into().map_err(|_| failure)?;
    let nonce: &[u8; 24] = raw[32..56].try_into().map_err(|_| failure)?;
    let key = argon2id(password.as_bytes(), salt, KDF).map_err(|_| failure)?;
    let entropy = Zeroizing::new(aead::open(&key, nonce, AAD, &raw[56..]).map_err(|_| failure)?);
    Ok(RecoveryPhrase::from_entropy(
        entropy.as_slice().try_into().map_err(|_| failure)?,
    ))
}

#[wasm_bindgen]
pub fn generate() -> Result<String, String> {
    Ok(RecoveryPhrase::generate()
        .map_err(|_| "Secure randomness unavailable.")?
        .to_text()
        .to_string())
}

#[wasm_bindgen]
pub fn protect(words: &str, password: &str) -> Result<String, String> {
    if password.len() > 512 || password.chars().count() < 14 || !strength(password).ok {
        return Err(
            "Use a stronger password with at least 14 characters. Avoid patterns and common words."
                .into(),
        );
    }
    let phrase = RecoveryPhrase::parse(words)
        .map_err(|_| "Expected 24 QBQ word-number pairs in order, with a valid checksum.")?;
    let mut salt = [0; 32];
    let mut nonce = [0; 24];
    getrandom::getrandom(&mut salt)
        .and_then(|_| getrandom::getrandom(&mut nonce))
        .map_err(|_| "Secure randomness unavailable.")?;
    let key =
        argon2id(password.as_bytes(), &salt, KDF).map_err(|_| "Could not protect this wallet.")?;
    let cipher = aead::seal(&key, &nonce, AAD, phrase.entropy());
    let vault = hex::encode([salt.as_slice(), &nonce, &cipher].concat());
    Ok(
        json!({"v":1,"address":address(&phrase)?,"vault":vault,"market":market::identity(&phrase)})
            .to_string(),
    )
}

#[wasm_bindgen]
pub fn backup(vault: &str, password: &str, owner: &str) -> Result<String, String> {
    let phrase = decrypt(vault, password)?;
    if address(&phrase)? != owner {
        return Err("Address does not match this wallet.".into());
    }
    Ok(phrase.to_text().to_string())
}

#[derive(Deserialize)]
struct Coin {
    address: String,
    txid: String,
    index: u32,
    kind: String,
    value: u64,
    height: u64,
    reward: bool,
    spendable_height: u64,
    confirmations: u64,
    #[serde(default)]
    spent: bool,
    spent_by: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    owner: String,
    to: String,
    amount: u64,
    height: u64,
    genesis: String,
    rate: u64,
    relay: Value,
    coins: Vec<Coin>,
}

const BAD_POLICY: &str = "Unexpected relay policy. Refresh rates before reviewing.";

fn relay_dust(reply: &Value) -> Checked<u64> {
    if reply["min_relay"] != 1_000 {
        return Err(BAD_POLICY);
    }
    reply["dust_threshold"]
        .as_u64()
        .filter(|dust| (RELAY_DUST_THRESHOLD..=111_468).contains(dust))
        .ok_or(BAD_POLICY)
}

/// Preliminary menu for the smallest payment. The actual signed size is
/// checked every time a payment is reviewed or signed.
#[wasm_bindgen]
pub fn fee_floor(response: &str) -> Result<u32, String> {
    let reply: Value = serde_json::from_str(response).map_err(|_| BAD_POLICY)?;
    relay_dust(&reply)?;
    let Some(relay) = AdaptiveRelay::from_response(&reply)? else {
        return Ok(1_000);
    };
    Ok(relay.floor(6 + SINGLE_OWNER_INPUT_BYTES + PAY_OUTPUT_BYTES)? as u32)
}

fn check_rate(relay: &Value, rate: u64, size: usize, fee: u64) -> Checked<()> {
    match rate {
        1 | 10 => {
            AdaptiveRelay::check_discount(relay, size, rate)?;
            if fee != fee_for(size, rate) {
                return Err(
                    "Change would be too small and increase this fee. Adjust the amount or review Compatible.",
                );
            }
        }
        1_000 => {
            AdaptiveRelay::from_response(relay)?;
        }
        _ => return Err(BAD_POLICY),
    }
    Ok(())
}
// A PAY-to-PAY transfer needs only the selected input records. Consensus validation
// rejects invalid signatures, fees, policy encodings and immature reward spends.
struct Inputs(BTreeMap<OutPoint, Utxo>);
impl RewardView for Inputs {
    fn pool(&self) -> u64 {
        0
    }
    fn account(&self, _: &Hash32) -> Option<Account> {
        None
    }
    fn due_accounts(&self, _: u64, _: usize) -> Vec<(Hash32, Account)> {
        vec![]
    }
}
impl StateView for Inputs {
    fn utxo(&self, p: &OutPoint) -> qubiqoin_core::Result<Option<Utxo>> {
        Ok(self.0.get(p).cloned())
    }
    fn name(&self, _: &[u8]) -> qubiqoin_core::Result<Option<NameRecord>> {
        Err(qubiqoin_core::CoreError::Invalid("PAY inputs only"))
    }
    fn main_hash(&self, _: u64) -> qubiqoin_core::Result<Option<Hash32>> {
        Err(qubiqoin_core::CoreError::Invalid("PAY inputs only"))
    }
    fn share_seen(&self, _: &Hash32) -> qubiqoin_core::Result<bool> {
        Err(qubiqoin_core::CoreError::Invalid("PAY inputs only"))
    }
}

struct Payment {
    tx: Transaction,
    inputs: Inputs,
    owner: Hash32,
    height: u64,
    fee: u64,
    change: u64,
    bytes: usize,
    rate: u64,
}

fn prepare(request: &str) -> Checked<Payment> {
    let bad = "Invalid or incomplete payment data. Refresh and try again.";
    if request.len() > 1_048_576 {
        return Err(bad);
    }
    let r: Request = serde_json::from_str(request).map_err(|_| bad)?;
    if r.genesis != qubiqoin_core::params::MAINNET_GENESIS_HASH
        || r.height == 0
        || r.height >= 9_007_199_254_740_991
    {
        return Err("Mainnet identity or height unavailable.");
    }
    let dust = relay_dust(&r.relay)?;
    if !matches!(r.rate, 1 | 10 | 1_000) {
        return Err(BAD_POLICY);
    }
    if r.amount < dust || r.amount > MAX_SUPPLY {
        return Err("Amount outside the allowed range or below the network minimum.");
    }
    let owner = Address::decode_for(NETWORK, &r.owner)
        .map_err(|_| bad)?
        .commitment;
    let recipient = Address::decode_for(NETWORK, &r.to)
        .map_err(|_| "Check the mainnet receiving address.")?
        .commitment;
    if recipient == owner {
        return Err("Choose a destination outside this wallet.");
    }
    let mut available = BTreeMap::new();
    for coin in r.coins {
        if coin.address != r.owner
            || coin.height == 0
            || coin.height > r.height
            || coin.value > MAX_SUPPLY
        {
            return Err(bad);
        }
        if coin.kind != "pay"
            || coin.spent
            || coin.spent_by.is_some()
            || coin.value == 0
            || coin.confirmations == 0
            || coin.spendable_height > r.height
            || (coin.reward && coin.height + NETWORK.params().reward_maturity > r.height)
        {
            continue;
        }
        let mut txid = [0; 32];
        hex::decode_to_slice(coin.txid, &mut txid).map_err(|_| bad)?;
        let point = OutPoint {
            txid,
            index: coin.index,
        };
        let utxo = Utxo {
            height: coin.height,
            reward: coin.reward,
            output: TxOut::Pay {
                value: coin.value,
                commitment: owner,
            },
        };
        if available.insert(point, utxo).is_some() {
            return Err("Duplicate funding output. Refresh or check another node.");
        }
    }
    let mut coins: Vec<_> = available.into_iter().collect();
    coins.sort_by_key(|(_, u)| std::cmp::Reverse(u.output.value()));
    let mut tx = Transaction {
        version: TX_VERSION,
        inputs: vec![],
        outputs: vec![TxOut::Pay {
            value: r.amount,
            commitment: recipient,
        }],
        witnesses: vec![],
    };
    let mut inputs = Inputs(BTreeMap::new());
    let mut total = 0;
    for (point, utxo) in coins.into_iter().take(MAX_INPUTS) {
        total += utxo.output.value();
        if total > MAX_SUPPLY {
            return Err(bad);
        }
        tx.inputs.push(point);
        inputs.0.insert(point, utxo);
        let size = 6 + tx.inputs.len() * SINGLE_OWNER_INPUT_BYTES + PAY_OUTPUT_BYTES;
        let Some(excess) = total.checked_sub(r.amount) else {
            continue;
        };
        let minimum = fee_for(size, r.rate);
        if excess < minimum {
            continue;
        }
        let with_change = fee_for(size + PAY_OUTPUT_BYTES, r.rate);
        let (fee, change, bytes) = if excess >= with_change + dust {
            let change = excess - with_change;
            tx.outputs.push(TxOut::Pay {
                value: change,
                commitment: owner,
            });
            (with_change, change, size + PAY_OUTPUT_BYTES)
        } else {
            (excess, 0, size)
        };
        if fee > MAX_FEE {
            return Err("Fee exceeds 0.01 QBQ. Use the desktop wallet to inspect the inputs.");
        }
        check_rate(&r.relay, r.rate, bytes, fee)?;
        return Ok(Payment {
            tx,
            inputs,
            owner,
            height: r.height,
            fee,
            change,
            bytes,
            rate: r.rate,
        });
    }
    Err("Insufficient mature funds in the eight largest available inputs, including the fee.")
}

#[wasm_bindgen]
pub fn review(request: &str) -> Result<String, String> {
    let p = prepare(request)?;
    Ok(json!({"txid":hex::encode(p.tx.txid()),"fee":p.fee,"change":p.change,"bytes":p.bytes,
              "rate":p.rate,"remainder":p.fee - fee_for(p.bytes, p.rate),
              "inputs":p.tx.inputs.len(),"outpoints":p.tx.inputs.iter().map(|i|format!("{}:{}",hex::encode(i.txid),i.index)).collect::<Vec<_>>()}).to_string())
}

fn authorize(mut p: Payment, secret: &SecretBundle, expected: &str) -> Checked<Value> {
    let bad = "Payment verification failed. Nothing was sent.";
    let policy = policy(secret)?;
    if policy.commitment() != p.owner || hex::encode(p.tx.txid()) != expected {
        return Err("Payment changed. Start a new review.");
    }
    let public = secret.public();
    let params = NETWORK.params();
    let spent: Vec<_> =
        p.tx.inputs
            .iter()
            .map(|i| p.inputs.0[i].output.clone())
            .collect();
    let cache = SighashCache::new(params.domain(), &p.tx, &spent).map_err(|_| bad)?;
    let mut witnesses = Vec::new();
    for index in 0..spent.len() {
        let digest = cache
            .auth_message(index, SighashFlag::All, 0, &public.key_id())
            .map_err(|_| bad)?;
        let sig = secret.sign_auth(&digest).map_err(|_| bad)?;
        let auth = Auth {
            key_index: 0,
            sighash_flag: SighashFlag::All.to_u8(),
            key_bundle: Box::new(public.to_bytes()),
            ml_sig: sig.ml_sig,
            slh_sig: sig.slh_sig,
        };
        witnesses.push(Witness {
            policy: policy.encode(),
            branch: 0,
            preimage: None,
            auths: vec![auth],
        });
    }
    p.tx.witnesses = witnesses;
    let effects = check_tx_full(
        &TxContext::new(&params, p.height + 1, 0),
        &p.inputs,
        &TxOverlay::new(),
        &p.tx,
    )
    .map_err(|_| bad)?;
    if effects.fee != p.fee || effects.size != p.bytes || hex::encode(effects.txid) != expected {
        return Err(bad);
    }
    Ok(json!({"txid":expected,"hex":hex::encode(p.tx.to_bytes())}))
}

#[wasm_bindgen]
pub fn sign(request: &str, expected: &str, vault: &str, password: &str) -> Result<String, String> {
    let payment = prepare(request)?;
    let secret = keys(&decrypt(vault, password)?);
    Ok(authorize(payment, &secret, expected)?.to_string())
}

// Market signatures use their own key and a closed, typed message domain.
// No generic signing primitive or spend key is exported to the page.
fn market_phrase(vault: &str, password: &str, owner: &str) -> Checked<RecoveryPhrase> {
    let phrase = decrypt(vault, password)?;
    if address(&phrase)? != owner {
        return Err("The selected wallet changed. Open it again.");
    }
    Ok(phrase)
}

#[wasm_bindgen]
pub fn market_identity(vault: &str, password: &str, owner: &str) -> Result<String, String> {
    Ok(market::identity(&market_phrase(vault, password, owner)?))
}

#[derive(Deserialize)]
struct Proof {
    publish: Signed,
    matching: Option<Signed>,
    cancel: Option<Signed>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Intent {
    action: Action,
    maker: String,
    taker: Option<String>,
    issued: u64,
    proof: Option<Proof>,
}

const CHANGED: &str = "The request or its signatures changed. Check the live market again.";
const CANCEL_ONLY: &str = "Only cancellation of an existing request is available.";

impl Intent {
    fn check(&self, owner: &str, now: u64) -> Checked<()> {
        if self.action.kind != "cancel" {
            return Err(CANCEL_ONLY);
        }
        self.action.fresh(now)?;
        let proof = self.proof.as_ref().ok_or(CHANGED)?;
        let original = &proof.publish;
        if proof.cancel.is_some()
            || !self.action.follows(original)
            || original.action.created != self.issued
            || self.issued > now + market::SKEW
            || original.verify()? != self.maker
        {
            return Err(CHANGED);
        }
        let matched = if let Some(m) = &proof.matching {
            if m.action.kind != "match"
                || !m.action.follows(original)
                || m.action.created > now + market::SKEW
            {
                return Err(CHANGED);
            }
            Some(m.verify()?)
        } else {
            None
        };
        if self.taker != matched || matched.as_ref() == Some(&self.maker) {
            return Err(CHANGED);
        }
        if owner == self.maker || matched.as_deref() == Some(owner) {
            Ok(())
        } else {
            Err(CHANGED)
        }
    }
}

fn checked_envelope(signed: &Signed, owner: &str) -> Checked<String> {
    if signed.action.kind != "cancel" {
        return Err(CANCEL_ONLY);
    }
    if signed.verify()? != owner {
        return Err(CHANGED);
    }
    Ok(json!({"id":signed.id(),"signed":signed}).to_string())
}

#[wasm_bindgen]
pub fn market_sign(
    request: &str,
    now: u32,
    vault: &str,
    password: &str,
    owner: &str,
    identity: &str,
) -> Result<String, String> {
    if request.len() > 350_000 {
        return Err(CHANGED.into());
    }
    let intent: Intent = serde_json::from_str(request).map_err(|_| CHANGED)?;
    intent.check(identity, u64::from(now))?;
    let phrase = market_phrase(vault, password, owner)?;
    if market::identity(&phrase) != identity {
        return Err(CHANGED.into());
    }
    let signed = market::sign(&phrase, intent.action)?;
    Ok(checked_envelope(&signed, identity)?)
}

/// An explicit retry can reuse only a previously signed cancellation.
#[wasm_bindgen]
pub fn market_verify(request: &str, identity: &str) -> Result<String, String> {
    if request.len() > 100_000 {
        return Err(CHANGED.into());
    }
    let signed: Signed = serde_json::from_str(request).map_err(|_| CHANGED)?;
    Ok(checked_envelope(&signed, identity)?)
}

#[cfg(test)]
mod market_tests {
    use super::*;

    #[test]
    fn only_participant_cancellations_can_be_signed_or_retried() {
        let maker = RecoveryPhrase::generate().unwrap();
        let taker = RecoveryPhrase::generate().unwrap();
        let maker_id = market::identity(&maker);
        let taker_id = market::identity(&taker);
        let t = 1_800_000_000;
        let publication = Action {
            kind: "publish".into(),
            side: "sell".into(),
            id: String::new(),
            qbq_qubits: 100_000_000,
            btc_sats: 10_000,
            nonce: "1".repeat(32),
            created: t,
            expires: t + 3600,
        };
        let original = market::sign(&maker, publication.clone()).unwrap();
        let mut intent = Intent {
            action: publication.clone(),
            maker: maker_id.clone(),
            issued: 0,
            taker: None,
            proof: None,
        };
        assert_eq!(intent.check(&maker_id, t), Err(CANCEL_ONLY));
        assert_eq!(checked_envelope(&original, &maker_id), Err(CANCEL_ONLY));
        intent.action = Action {
            kind: "match".into(),
            id: original.id(),
            created: t + 1,
            ..publication
        };
        intent.issued = t;
        intent.proof = Some(Proof {
            publish: original,
            matching: None,
            cancel: None,
        });
        assert_eq!(intent.check(&taker_id, t + 1), Err(CANCEL_ONLY));
        let matched = market::sign(&taker, intent.action.clone()).unwrap();
        assert_eq!(checked_envelope(&matched, &taker_id), Err(CANCEL_ONLY));

        intent.action.kind = "cancel".into();
        assert!(intent.check(&maker_id, t + 2).is_ok());
        assert!(intent.check(&taker_id, t + 2).is_err());
        intent.proof.as_mut().unwrap().matching = Some(matched);
        intent.taker = Some(taker_id.clone());
        assert!(intent.check(&taker_id, t + 2).is_ok());
        assert!(intent.check(&"0".repeat(64), t + 2).is_err());
        assert!(intent.check(&maker_id, t + 3600).is_err());
        let cancellation = market::sign(&taker, intent.action.clone()).unwrap();
        assert!(checked_envelope(&cancellation, &taker_id).is_ok());
        assert!(checked_envelope(&cancellation, &maker_id).is_err());
        intent.action.btc_sats += 1;
        assert!(intent.check(&maker_id, t + 2).is_err());
    }
}
