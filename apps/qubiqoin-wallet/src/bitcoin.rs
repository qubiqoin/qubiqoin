//! One recoverable native SegWit account per unlocked mainnet wallet.
//! The hosted service sees only public address queries, transaction IDs and
//! the final signed transaction. It cannot choose an output or a signing fee.
use crate::{app::App, echange::parse_btc_input};
use anyhow::{Context, Result, bail, ensure};
use qubiqoin_swap::bitcoin::{
    Address, Amount, CompressedPublicKey, Network, OutPoint, ScriptBuf, Sequence, Transaction,
    TxIn, TxOut, Txid, Witness,
    absolute::LockTime,
    consensus::{deserialize, encode::serialize_hex},
    ecdsa,
    secp256k1::{Message, Secp256k1, SecretKey},
    sighash::{EcdsaSighashType, SighashCache},
    transaction::Version,
};
use qubiqoin_wallet_core::{RecoveryPhrase, Wallet};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    io::Read,
    sync::atomic::Ordering,
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

pub(crate) mod collateral;

const PROVIDER: &str = "https://blockstream.info/api";
const MAX_INPUTS: usize = 8;
const MIN_OUTPUT: u64 = 600;
const MAX_FEE: u64 = 100_000;
const REVIEW_TIME: Duration = Duration::from_secs(120);
const MAX_SATS: u64 = 21_000_000 * 100_000_000;

struct LocalKey(SecretKey);
impl Drop for LocalKey {
    fn drop(&mut self) {
        self.0.non_secure_erase();
    }
}
impl LocalKey {
    // These labels and context are wallet recovery format. Never rename them.
    fn derive(words: RecoveryPhrase) -> Result<Self> {
        let seed = words.master_seed("");
        let secret = seed.derive_secret("QBQ/Bitcoin/main/P2WPKH/v1", b"account/0/receive/0");
        Ok(Self(SecretKey::from_slice(&*secret)?))
    }
    fn address(&self, network: Network) -> Address {
        let key = CompressedPublicKey(self.0.public_key(&Secp256k1::new()));
        Address::p2wpkh(&key, network)
    }
}

/// A quote proves control of an existing, buyer-owned timelock. No transaction
/// or user-supplied digest may be passed to the Bitcoin signer.
pub(crate) fn quote_owner(words: RecoveryPhrase) -> Result<String> {
    let key = LocalKey::derive(words)?;
    Ok(key.0.public_key(&Secp256k1::new()).to_string())
}
pub(crate) fn prove_locked_quote(
    words: RecoveryPhrase,
    intent: qubiqoin_wallet_core::locked_quote::Intent,
) -> Result<qubiqoin_wallet_core::locked_quote::Proof> {
    intent
        .validate(qubiqoin_core::now())
        .map_err(anyhow::Error::msg)?;
    let key = LocalKey::derive(words)?;
    let secp = Secp256k1::new();
    let public = key.0.public_key(&secp);
    ensure!(
        intent.terms.side == "buy" && intent.terms.owner == public.to_string(),
        "Use the original Bitcoin account."
    );
    let message = Message::from_digest(intent.digest());
    let sig = secp.sign_ecdsa(&message, &key.0);
    secp.verify_ecdsa(&message, &sig, &public)?;
    Ok(qubiqoin_wallet_core::locked_quote::Proof {
        intent,
        key: public.to_string(),
        signature: hex::encode(sig.serialize_compact()),
    })
}

#[derive(Deserialize, Clone, Debug)]
struct Status {
    confirmed: bool,
}
#[derive(Deserialize, Clone, Debug)]
struct Coin {
    #[serde(deserialize_with = "read_txid")]
    txid: Txid,
    vout: u32,
    value: u64,
    status: Status,
}
fn read_txid<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Txid, D::Error> {
    String::deserialize(d)?
        .parse()
        .map_err(serde::de::Error::custom)
}
impl Coin {
    fn prev(&self) -> OutPoint {
        OutPoint::new(self.txid, self.vout)
    }
    fn verify(&self, raw: &[u8], source: &Address) -> Result<()> {
        let tx: Transaction =
            deserialize(raw).context("The Bitcoin provider returned an invalid transaction.")?;
        let out = tx
            .output
            .get(self.vout as usize)
            .context("Missing Bitcoin output.")?;
        ensure!(
            tx.compute_txid() == self.txid
                && out.value.to_sat() == self.value
                && out.script_pubkey == source.script_pubkey(),
            "Bitcoin output verification failed."
        );
        Ok(())
    }
}
fn totals(coins: &[Coin]) -> Result<(u64, u64)> {
    ensure!(
        coins.len() <= 5000,
        "Too many Bitcoin outputs for the light account."
    );
    let mut seen = HashSet::new();
    let (mut confirmed, mut pending) = (0u64, 0u64);
    for c in coins {
        ensure!(
            seen.insert(c.prev())
                && c.value <= MAX_SATS
                && confirmed + pending + c.value <= MAX_SATS,
            "Invalid Bitcoin output list."
        );
        if c.status.confirmed {
            confirmed += c.value;
        } else {
            pending += c.value;
        }
    }
    Ok((confirmed, pending))
}
struct Light {
    client: reqwest::blocking::Client,
    started: Instant,
}
impl Light {
    fn new() -> Result<Self> {
        Ok(Self {
            client: reqwest::blocking::Client::builder()
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(12))
                .no_proxy()
                .https_only(true)
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
            started: Instant::now(),
        })
    }
    fn request(&self, path: &str, raw: Option<String>, limit: usize) -> Result<Vec<u8>> {
        ensure!(
            self.started.elapsed() < Duration::from_secs(45),
            "Bitcoin service timed out. Try again."
        );
        #[cfg(test)]
        if let Some(result) = crate::market::funding::tests::bitcoin(path, &raw) {
            return result;
        }
        let url = format!("{PROVIDER}/{path}");
        let r=match raw{
            None=>self.client.get(url),
            Some(hex)=>self.client.post(url).header("Content-Type","text/plain").body(hex),
        }.send().map_err(|_|anyhow::anyhow!("Cannot reach the Bitcoin service. Your receiving address remains available offline."))?;
        ensure!(
            r.status().is_success(),
            "Bitcoin service returned {}. Retry later.",
            r.status().as_u16()
        );
        let mut bytes = Vec::new();
        r.take(limit as u64 + 1).read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= limit, "Unexpected Bitcoin response size.");
        Ok(bytes)
    }
    fn coins(&self, source: &Address) -> Result<Vec<Coin>> {
        let result = self.request(&format!("address/{source}/utxo"), None, 2_000_000)?;
        let coins: Vec<Coin> =
            serde_json::from_slice(&result).context("Invalid Bitcoin balance response.")?;
        totals(&coins)?;
        Ok(coins)
    }
    fn check_inputs(&self, plan: &Payment) -> Result<()> {
        for c in &plan.coins {
            let raw = self.request(&format!("tx/{}/raw", c.txid), None, 4_000_000)?;
            c.verify(&raw, &plan.source)?;
        }
        Ok(())
    }
}

struct Payment {
    source: Address,
    dest: Address,
    coins: Vec<Coin>,
    tx: Transaction,
    fee: u64,
    rate: u64,
}
impl Payment {
    fn spendable(coins: &mut Vec<Coin>, rate: u64) -> Result<()> {
        ensure!((1..=100).contains(&rate), "Choose 1–100 sat/vB.");
        totals(coins)?;
        coins.retain(|c| c.status.confirmed && c.value > 69 * rate);
        coins.sort_by_key(|c| (std::cmp::Reverse(c.value), c.prev()));
        coins.truncate(MAX_INPUTS);
        Ok(())
    }

    // A single standard destination, empty scriptSigs, at most eight inputs.
    // 10 header and count bytes, 9 output bytes before its script, 41 per
    // outpoint plus sequence. Include SegWit framing and a conservative
    // ceiling for two compressed-key P2WPKH witness elements per input.
    fn no_change_fee(count: usize, script_len: usize, rate: u64) -> u64 {
        (19 + script_len as u64 + 41 * count as u64 + 1 + 28 * count as u64) * rate
    }

    fn build(
        source: Address,
        dest: Address,
        sats: u64,
        rate: u64,
        mut coins: Vec<Coin>,
    ) -> Result<Self> {
        ensure!(source != dest, "Choose a different Bitcoin destination.");
        ensure!(
            (MIN_OUTPUT..=MAX_SATS).contains(&sats),
            "Enter at least 600 satoshis."
        );
        Self::spendable(&mut coins, rate)?;
        let mut tx = Transaction {
            version: Version::TWO,
            lock_time: LockTime::ZERO,
            input: Vec::new(),
            output: vec![TxOut {
                value: Amount::from_sat(sats),
                script_pubkey: dest.script_pubkey(),
            }],
        };
        let mut total = 0;
        for (index, c) in coins.iter().enumerate() {
            total += c.value;
            tx.input.push(TxIn {
                previous_output: c.prev(),
                script_sig: ScriptBuf::new(),
                sequence: Sequence::ENABLE_RBF_NO_LOCKTIME,
                witness: Witness::new(),
            });
            let base = Self::no_change_fee(tx.input.len(), tx.output[0].script_pubkey.len(), rate);
            if total < sats + base {
                continue;
            }
            let with_change = base + 31 * rate;
            if total >= sats + with_change + MIN_OUTPUT {
                tx.output.push(TxOut {
                    value: Amount::from_sat(total - sats - with_change),
                    script_pubkey: source.script_pubkey(),
                });
            }
            let fee = total - tx.output.iter().map(|out| out.value.to_sat()).sum::<u64>();
            ensure!(
                fee <= MAX_FEE && fee <= sats / 4,
                "Bitcoin fee exceeds the safety limit. Choose a lower fee rate or a larger amount."
            );
            coins.truncate(index + 1);
            return Ok(Self {
                source,
                dest,
                coins,
                tx,
                fee,
                rate,
            });
        }
        bail!("Insufficient confirmed Bitcoin for this amount and fee using up to eight inputs.")
    }

    fn review(&self, token: &str) -> Value {
        json!({"review":token, "address":self.dest.to_string(), "sats":self.tx.output[0].value.to_sat(),
            "source":self.source.to_string(),"fee":self.fee,"rate":self.rate,"inputs":self.coins.len(),
            "change":self.tx.output.get(1).map_or(0,|out|out.value.to_sat()),"txid":self.tx.compute_txid().to_string()})
    }

    fn sign(mut self, key: &LocalKey, network: Network) -> Result<Transaction> {
        ensure!(
            key.address(network) == self.source,
            "Bitcoin account changed."
        );
        let secp = Secp256k1::new();
        let pk = key.0.public_key(&secp);
        let mode = EcdsaSighashType::All;
        for (index, c) in self.coins.iter().enumerate() {
            let hash = SighashCache::new(&self.tx).p2wpkh_signature_hash(
                index,
                &self.source.script_pubkey(),
                Amount::from_sat(c.value),
                mode,
            )?;
            let message = Message::from(hash);
            let signature = secp.sign_ecdsa(&message, &key.0);
            secp.verify_ecdsa(&message, &signature, &pk)?;
            self.tx.input[index].witness = Witness::p2wpkh(
                &ecdsa::Signature {
                    signature,
                    sighash_type: mode,
                },
                &pk,
            );
        }
        ensure!(
            self.tx.vsize() as u64 * self.rate <= self.fee,
            "Fee rate check failed."
        );
        Ok(self.tx)
    }
}

pub(crate) struct Review {
    owner: String,
    generation: u64,
    payment: Payment,
    token: String,
    at: Instant,
}
impl Review {
    pub(crate) fn valid(&self) -> bool {
        self.at.elapsed() < REVIEW_TIME
    }
    fn current(&self, owner: &str, generation: u64) -> bool {
        self.owner == owner && self.generation == generation && self.valid()
    }
}

fn active(app: &App, id: &str) -> Result<Address> {
    let session = app.session.lock();
    let opened = session
        .as_ref()
        .filter(|s| s.id == id)
        .context("Wallet changed. Unlock and try again.")?;
    ensure!(
        app.vault
            .lock()
            .entry(id)
            .is_some_and(|e| e.backup_confirmed),
        "Confirm your recovery backup in Security before using Bitcoin."
    );
    Ok(LocalKey::derive(opened.wallet.recovery_phrase()?)?.address(Network::Bitcoin))
}

pub(crate) fn handle(app: &App, op: &str, mut input: Value) -> Result<Value> {
    ensure!(
        app.network == qubiqoin_core::Network::Mainnet && !app.opts.fixture,
        "The built-in Bitcoin account requires QBQ mainnet."
    );
    ensure!(
        !app.updating.load(Ordering::SeqCst) && !app.quitting.load(Ordering::SeqCst),
        "Wallet is closing."
    );
    let id = app.active_id().context("Unlock your wallet.")?;
    ensure!(
        input["wallet"].as_str() == Some(&id),
        "Wallet changed. Open Bitcoin again."
    );
    // Local controls remain available even while a provider query is in
    // flight. Neither operation alters a reviewed transaction.
    if op == "account-receive" {
        let address = active(app, &id)?.to_string();
        return Ok(json!({"network":"bitcoin", "address":address}));
    }
    if op == "account-live" {
        let enabled = input["enabled"]
            .as_bool()
            .context("Choose whether to enable live balance.")?;
        if enabled {
            active(app, &id)?;
        }
        let mut settings = app.settings.lock();
        let mut next = settings.clone();
        if enabled {
            next.bitcoin_live.insert(id.clone());
        } else {
            next.bitcoin_live.remove(&id);
        }
        crate::settings::save(&app.dir, &next)
            .context("Could not save the Bitcoin balance preference.")?;
        *settings = next;
        return Ok(json!({"wallet":id, "enabled":enabled}));
    }
    let _gate = app
        .bitcoin_gate
        .try_lock()
        .context("A Bitcoin request is already in progress.")?;
    if op == "account-discard" {
        let mut slot = app.bitcoin_review.lock();
        if slot
            .as_ref()
            .is_some_and(|r| Some(r.token.as_str()) == input["review"].as_str())
        {
            *slot = None;
        }
        return Ok(json!({"ok":true}));
    }
    // The same wallet can be locked and reopened during a provider lookup.
    // Bind the review to this unlock, even if its address stays the same.
    let epoch = crate::market::btc_generation(app, &id)?;
    let source = active(app, &id)?;
    let address = source.to_string();
    match op {
        "account-status" | "account-poll" => {
            if op == "account-poll" {
                ensure!(
                    app.settings.lock().bitcoin_live.contains(&id),
                    "Enable live balance for this wallet before polling."
                );
            }
            let mut coins = Light::new()?.coins(&source)?;
            let reserved = crate::market::funding::reserved_btc(app, &id)?;
            coins.retain(|coin| !reserved.contains(&coin.prev()));
            let (sats, pending) = totals(&coins)?;
            let outputs = coins.len();
            let max_lock = collateral::maximum(coins)?;
            ensure!(
                crate::market::btc_generation(app, &id)? == epoch,
                "Wallet changed."
            );
            Ok(
                json!({"network":"bitcoin","address":address,"sats":sats,"pending":pending,"outputs":outputs,"max_lock":max_lock}),
            )
        }
        "account-review" => {
            let dest = input["address"]
                .as_str()
                .unwrap_or("")
                .trim()
                .parse::<Address<_>>()
                .context("Enter a valid Bitcoin address.")?
                .require_network(Network::Bitcoin)
                .context("Choose a Bitcoin mainnet destination.")?;
            let sats = parse_btc_input(input["amount"].as_str().unwrap_or(""))?;
            let rate = input["rate"].as_u64().context("Enter a whole fee rate.")?;
            let client = Light::new()?;
            let mut coins = client.coins(&source)?;
            let reserved = crate::market::funding::reserved_btc(app, &id)?;
            coins.retain(|coin| !reserved.contains(&coin.prev()));
            let payment = Payment::build(source, dest, sats, rate, coins)?;
            client.check_inputs(&payment)?;
            let token = hex::encode(rand::random::<[u8; 32]>());
            let summary = payment.review(&token);
            let guard = app.session.lock();
            ensure!(
                guard.as_ref().is_some_and(|s| s.id == id)
                    && app.market_session.lock().generation() == epoch
                    && !app.updating.load(Ordering::SeqCst)
                    && !app.quitting.load(Ordering::SeqCst),
                "Wallet changed."
            );
            *app.bitcoin_review.lock() = Some(Review {
                payment,
                owner: id,
                generation: epoch,
                token,
                at: Instant::now(),
            });
            Ok(summary)
        }
        "account-send" => {
            let mut password = Zeroizing::new(String::new());
            if let Value::String(s) = input["password"].take() {
                *password = s;
            }
            ensure!(
                !password.is_empty() && input["confirmed"] == true,
                "Confirm the payment with your wallet password."
            );
            let plan = app
                .bitcoin_review
                .lock()
                .take()
                .context("Review the payment first.")?;
            ensure!(
                plan.current(&id, epoch)
                    && Some(plan.token.as_str()) == input["review"].as_str()
                    && plan.payment.source == source,
                "Payment changed or expired. Review again."
            );
            let path = app
                .vault
                .lock()
                .path_of(&id)
                .context("Wallet unavailable.")?;
            let fresh = Wallet::open(&path, &password, None).map_err(|_| {
                anyhow::anyhow!("Could not unlock this wallet. Review the payment again.")
            })?;
            drop(password);
            let client = Light::new()?;
            let mut coins = client.coins(&source)?;
            let reserved = crate::market::funding::reserved_btc(app, &id)?;
            coins.retain(|coin| !reserved.contains(&coin.prev()));
            ensure!(
                plan.payment.coins.iter().all(|c| coins
                    .iter()
                    .any(|n| n.prev() == c.prev() && n.value == c.value && n.status.confirmed)),
                "Bitcoin inputs changed. Check your balance and review again."
            );
            let session = app.session.lock();
            ensure!(
                session.as_ref().is_some_and(|s| s.id == id)
                    && plan.current(&id, app.market_session.lock().generation())
                    && !app.updating.load(Ordering::SeqCst)
                    && !app.quitting.load(Ordering::SeqCst)
                    && !app.signing.is_active(),
                "Wallet busy or review expired."
            );
            let key = LocalKey::derive(fresh.recovery_phrase()?)?;
            drop(fresh);
            let signed = plan.payment.sign(&key, Network::Bitcoin)?;
            drop(key);
            let txid = signed.compute_txid().to_string();
            let reply = client.request("tx", Some(serialize_hex(&signed)), 256);
            drop(session);
            let accepted = reply
                .as_ref()
                .ok()
                .and_then(|b| std::str::from_utf8(b).ok())
                .is_some_and(|s| s.trim() == txid);
            Ok(json!({"txid":txid,"accepted":accepted}))
        }
        _ => bail!("Unknown Bitcoin operation."),
    }
}

// Reuse the disposable Core node from the swap integration tests. These tests
// use native SegWit payments, so the helper's HTLC exercise is unused here.
#[cfg(test)]
#[allow(dead_code)]
#[path = "../../../crates/qubiqoin-swap/tests/regtest/mod.rs"]
pub(crate) mod regtest;

#[cfg(test)]
mod tests {
    use super::*;
    use qubiqoin_swap::bitcoin::consensus::serialize;

    fn account(byte: u8) -> LocalKey {
        LocalKey::derive(RecoveryPhrase::from_entropy(&[byte; 48])).unwrap()
    }

    fn coin(byte: u8, value: u64, confirmed: bool) -> Coin {
        serde_json::from_value(json!({
            "txid":hex::encode([byte; 32]), "vout":0, "value":value,
            "status":{"confirmed":confirmed}
        }))
        .unwrap()
    }

    #[test]
    fn recovery_restores_the_same_native_segwit_account() {
        let first = account(45).address(Network::Bitcoin);
        // A synthetic recovery vector. Changing any derivation label would
        // make existing deposits disappear from a restored account.
        assert_eq!(
            first.to_string(),
            "bc1qyxkhn8seh8uysztxcmm8w5ja3etkjgws50kkhc"
        );
        assert_eq!(first, account(45).address(Network::Bitcoin));
        assert_ne!(first, account(46).address(Network::Bitcoin));
        assert!(first.script_pubkey().is_p2wpkh());
    }

    #[test]
    fn reject_malformed_coins_duplicates_and_unspendable_balances() {
        let good = coin(1, 90_000, true);
        let pending = coin(2, 300_000, false);
        assert_eq!(
            totals(&[good.clone(), pending.clone()]).unwrap(),
            (90_000, 300_000)
        );
        assert!(totals(&[good.clone(), good.clone()]).is_err());
        assert!(totals(&[good.clone(), coin(3, MAX_SATS, false)]).is_err());
        assert!(totals(&[coin(4, u64::MAX, true)]).is_err());
        assert!(
            serde_json::from_value::<Coin>(json!({
                "txid":"invalid", "vout":0, "value":1000, "status":{"confirmed":true}
            }))
            .is_err()
        );
        let source = account(1).address(Network::Regtest);
        let dest = account(2).address(Network::Regtest);
        let plan =
            |amount, rate, coins| Payment::build(source.clone(), dest.clone(), amount, rate, coins);
        assert!(plan(100_000, 2, vec![good.clone(), pending]).is_err());
        assert!(plan(20_000, 0, vec![good.clone()]).is_err());
        assert!(plan(20_000, 101, vec![good.clone()]).is_err());
        assert!(plan(MIN_OUTPUT - 1, 1, vec![good.clone()]).is_err());
        assert!(plan(1_000, 100, vec![good.clone()]).is_err());
        let small = (1..=9).map(|i| coin(i, 10_000, true)).collect();
        assert!(plan(82_000, 1, small).is_err());
        assert!(Payment::build(source.clone(), source, 1_000, 1, vec![good]).is_err());
    }

    #[test]
    fn review_commits_to_inputs_recipient_change_and_fee() {
        let key = account(1);
        let network = Network::Regtest;
        let source = key.address(network);
        let dest = account(2).address(network);
        let build = || {
            Payment::build(
                source.clone(),
                dest.clone(),
                100_000,
                3,
                vec![
                    coin(3, 45_000, true),
                    coin(5, 200_000, false),
                    coin(7, 80_000, true),
                ],
            )
            .unwrap()
        };
        let payment = build();
        let review = payment.review("ticket");
        assert_eq!(review["inputs"], 2);
        assert_eq!(review["address"], dest.to_string());
        assert_eq!(review["sats"], 100_000);
        assert_eq!(review["fee"], payment.fee);
        assert_eq!(review["change"], 25_000 - payment.fee);
        let signed = payment.sign(&key, network).unwrap();
        assert_eq!(review["txid"], signed.compute_txid().to_string());
        assert_eq!(signed.output[0].script_pubkey, dest.script_pubkey());
        assert_eq!(signed.output[1].script_pubkey, source.script_pubkey());
        assert!(signed.input.iter().all(|i| i.witness.len() == 2));
        assert!(review["fee"].as_u64().unwrap() >= signed.vsize() as u64 * 3);
        assert!(build().sign(&account(2), network).is_err());
        assert!(build().sign(&key, Network::Bitcoin).is_err());
        let mut ticket = Review {
            payment: build(),
            owner: "owner".into(),
            generation: 7,
            token: "ticket".into(),
            at: Instant::now(),
        };
        assert!(ticket.current("owner", 7));
        assert!(!ticket.current("other", 7));
        assert!(!ticket.current("owner", 8));
        ticket.at = Instant::now() - REVIEW_TIME;
        assert!(!ticket.current("owner", 7));
    }

    #[test]
    #[ignore = "set QBQ_REGTEST_BIN to an isolated Bitcoin Core test installation"]
    fn signed_payment_mined_by_bitcoin_core() {
        let node = regtest::Regtest::start(qubiqoin_core::now());
        let key = LocalKey::derive(RecoveryPhrase::generate().unwrap()).unwrap();
        let source = key.address(Network::Regtest);
        let dest = node.payout();
        let mut coins = vec![];
        for value in [70_000, 60_000] {
            let tx = node.fund(&source.to_string(), value);
            let raw = serialize(&tx);
            let c = Coin {
                txid: tx.compute_txid(),
                vout: tx
                    .output
                    .iter()
                    .position(|o| o.script_pubkey == source.script_pubkey())
                    .unwrap() as u32,
                value,
                status: Status { confirmed: true },
            };
            c.verify(&raw, &source).unwrap();
            assert!(c.verify(&raw, &dest).is_err());
            assert!(c.verify(&raw[..raw.len() - 1], &source).is_err());
            let mut forged = c.clone();
            forged.value += 1;
            assert!(forged.verify(&raw, &source).is_err());
            forged = c.clone();
            forged.vout = u32::MAX;
            assert!(forged.verify(&raw, &source).is_err());
            coins.push(c);
        }
        let plan = Payment::build(source.clone(), dest.clone(), 100_000, 2, coins).unwrap();
        let fee = plan.fee;
        let signed = plan.sign(&key, Network::Regtest).unwrap();
        let mut changed = signed.clone();
        changed.output[0].value = Amount::from_sat(99_999);
        assert_eq!(node.acceptance(&changed)["allowed"], false);
        assert_eq!(node.acceptance(&signed)["allowed"], true);
        let mined = node.submit_and_mine(&signed);
        assert_eq!(mined.input.len(), 2);
        assert_eq!(mined.output[0].script_pubkey, dest.script_pubkey());
        assert_eq!(mined.output[0].value.to_sat(), 100_000);
        assert_eq!(mined.output[1].script_pubkey, source.script_pubkey());
        assert_eq!(mined.output[1].value.to_sat(), 30_000 - fee);
    }
}
