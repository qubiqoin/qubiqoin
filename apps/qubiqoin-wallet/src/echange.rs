//! Echange is a bilateral devnet/regtest desk. A transfer of public terms
//! between wallets is not authority to spend. Reconstruct and observe first.
use crate::{amount, app::App, settings, spend};
use anyhow::{Context, Result, bail, ensure};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use btc::{
    Amount, CompressedPublicKey, FeeRate,
    secp256k1::{Secp256k1, SecretKey},
};
use qubiqoin_core::now;
use qubiqoin_swap::{ChainView, Contract, Deposits, Leg, Progress, Terms, bitcoin as btc};
use qubiqoin_wallet_core::{ChainSource, Wallet};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{io::Read, sync::Arc, time::Duration};
use zeroize::Zeroizing;

// No RPC endpoint, credentials or method names are ever supplied by JavaScript.
pub(crate) struct Core {
    client: reqwest::blocking::Client,
    cookie: Zeroizing<String>,
    url: String,
    network: btc::Network,
}
impl Core {
    fn connect(app: &App) -> Result<Self> {
        let (network, chain, port, env) = if app.devnet() {
            (
                btc::Network::Regtest,
                "regtest",
                18443,
                "QBQ_BITCOIN_REGTEST_COOKIE",
            )
        } else {
            ensure!(
                app.network == qubiqoin_core::Network::Mainnet,
                "Bitcoin unavailable on this network."
            );
            (
                btc::Network::Bitcoin,
                "main",
                8332,
                "QBQ_BITCOIN_MAIN_COOKIE",
            )
        };
        let path = std::env::var_os(env).with_context(|| {
            format!("Set {env} to your local Bitcoin Core cookie and restart the wallet.")
        })?;
        let cookie = Zeroizing::new(
            std::fs::read_to_string(path)
                .context("Cannot read the configured Bitcoin Core cookie.")?,
        );
        ensure!(
            cookie.starts_with("__cookie__:") && cookie.len() < 256,
            "Invalid Bitcoin Core cookie."
        );
        let name = std::env::var("QBQ_BITCOIN_WALLET").unwrap_or_else(|_| "qubiqoin".into());
        ensure!(
            !name.is_empty()
                && name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_')),
            "Use a simple Bitcoin Core wallet name."
        );
        let core = Self {
            network,
            cookie,
            url: format!("http://127.0.0.1:{port}/wallet/{name}"),
            client: reqwest::blocking::Client::builder()
                .timeout(Duration::from_secs(6))
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
        };
        let info = core.rpc("getblockchaininfo", json!([]))?;
        ensure!(
            info["chain"] == chain && info["initialblockdownload"] == false,
            "Check the Bitcoin Core network and wait for synchronization."
        );
        Ok(core)
    }
    pub(crate) fn rpc(&self, method: &str, params: Value) -> Result<Value> {
        let mut data = Vec::new();
        let password = self
            .cookie
            .trim()
            .strip_prefix("__cookie__:")
            .context("Invalid cookie.")?;
        let response = self
            .client
            .post(&self.url)
            .basic_auth("__cookie__", Some(password))
            .json(&json!({"jsonrpc":"2.0","id":"qbq","method":method,"params":params}))
            .send()
            .map_err(|_| anyhow::anyhow!("Bitcoin Core did not respond on loopback."))?;
        ensure!(
            response.status().is_success(),
            "Bitcoin Core refused the request. Check wallet and cookie."
        );
        response.take(8_400_001).read_to_end(&mut data)?;
        ensure!(data.len() <= 8_400_000, "Bitcoin response too large.");
        let reply: Value = serde_json::from_slice(&data)?;
        ensure!(
            reply["id"] == "qbq" && reply["error"].is_null() && reply.get("result").is_some(),
            "Bitcoin Core could not complete {method}. Check the wallet, balance and indexes."
        );
        Ok(reply["result"].clone())
    }
    fn receive(&self, label: &str) -> Result<btc::Address> {
        let raw = self.rpc("getnewaddress", json!([label, "bech32"]))?;
        let address = raw
            .as_str()
            .context("Missing Bitcoin address.")?
            .parse::<btc::Address<_>>()?
            .require_network(self.network)?;
        ensure!(
            self.rpc("getaddressinfo", json!([raw]))?["ismine"] == true,
            "Bitcoin Core could not verify this address."
        );
        Ok(address)
    }

    fn psbt(&self, to: &str, sats: u64) -> Result<Value> {
        let address = to
            .parse::<btc::Address<_>>()?
            .require_network(self.network)?;
        ensure!(
            sats > 0 && sats <= Amount::MAX_MONEY.to_sat(),
            "Invalid Bitcoin amount."
        );
        let amount = format!("{}.{:08}", sats / 100_000_000, sats % 100_000_000);
        let res = self.rpc(
            "walletcreatefundedpsbt",
            json!([[],[{(address.to_string()):amount}],0,{"fee_rate":2,"lockUnspents":false},true]),
        )?;
        let fee = btc_sats(&res["fee"])?;
        ensure!(fee <= sats / 4 && fee <= 100_000, "Excessive Bitcoin fee.");
        let encoded = res["psbt"]
            .as_str()
            .context("Bitcoin Core did not return a PSBT.")?;
        let decoded = self.rpc("decodepsbt", json!([encoded]))?;
        // Core 32 defaults to PSBTv2. In v0 the same information lives
        // in the single unsigned transaction.
        let (list, script_key, amount_key) = match decoded["psbt_version"].as_u64() {
            Some(2) => (&decoded["outputs"], "script", "amount"),
            Some(0) | None => (&decoded["tx"]["vout"], "scriptPubKey", "value"),
            _ => bail!("Unsupported PSBT version."),
        };
        let outputs = list.as_array().context("Missing Bitcoin outputs.")?;
        ensure!(
            (1..=2).contains(&outputs.len()) && btc_sats(&decoded["fee"])? == fee,
            "Unexpected PSBT outputs or fee."
        );
        let expected = hex::encode(address.script_pubkey().as_bytes());
        let mut found = false;
        for out in outputs {
            let script = &out[script_key];
            if script["hex"] == expected {
                ensure!(
                    !found && btc_sats(&out[amount_key])? == sats,
                    "PSBT payment does not match the requested amount."
                );
                found = true;
            } else {
                let raw = hex::decode(script["hex"].as_str().context("Missing change script.")?)?;
                let change =
                    btc::Address::from_script(btc::Script::from_bytes(&raw), self.network)?;
                ensure!(
                    self.rpc("getaddressinfo", json!([change.to_string()]))?["ismine"] == true,
                    "Bitcoin change must belong to this wallet."
                );
            }
        }
        ensure!(found, "Payment missing from Bitcoin transaction.");
        Ok(json!({"psbt":res["psbt"],"fee":fee,"address":address.to_string(),"sats":sats}))
    }
}

fn parse_btc_input(text: &str) -> Result<u64> {
    // QBQ's display parser strips grouping commas. In a payment field
    // "0,1" might instead mean a tenth of a bitcoin. Reject ambiguity.
    ensure!(
        !text.contains(','),
        "Use a decimal point and no grouping separators for BTC."
    );
    amount::parse(text)
        .map_err(|_| anyhow::anyhow!("Use a positive BTC amount with up to 8 decimals."))
}

fn btc_sats(v: &Value) -> Result<u64> {
    // Bitcoin Core reports BTC as a JSON decimal. serde_json may emit
    // scientific notation for a single satoshi. Never round sub-sat values.
    let value = v.as_number().context("Missing BTC amount.")?.to_string();
    let (amount, exp) = match value.split_once(['e', 'E']) {
        Some((n, e)) => (n, e.parse::<i32>()?),
        None => (value.as_str(), 0),
    };
    let (whole, fraction) = amount.split_once('.').unwrap_or((amount, ""));
    let digits = format!("{whole}{fraction}").parse::<u128>()?;
    let shift = exp + 8 - i32::try_from(fraction.len())?;
    let factor = 10u128
        .checked_pow(shift.unsigned_abs())
        .context("Invalid BTC amount.")?;
    let sats = if shift >= 0 {
        digits
            .checked_mul(factor)
            .context("BTC amount is too large.")?
    } else {
        ensure!(
            digits.is_multiple_of(factor),
            "BTC amount contains fractional satoshis."
        );
        digits / factor
    };
    ensure!(
        sats <= u128::from(Amount::MAX_MONEY.to_sat()),
        "Invalid BTC amount."
    );
    Ok(u64::try_from(sats)?)
}
async fn run(f: impl FnOnce() -> Result<Value> + Send + 'static) -> Response {
    match tokio::task::spawn_blocking(f).await {
        Ok(Ok(value)) => Json(value).into_response(),
        Ok(Err(e)) => (
            StatusCode::BAD_REQUEST,
            Json(json!({"error":e.to_string()})),
        )
            .into_response(),
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error":"The wallet could not finish the request."})),
        )
            .into_response(),
    }
}
pub async fn bitcoin(
    State(app): State<Arc<App>>,
    Path(op): Path<String>,
    Json(input): Json<Value>,
) -> Response {
    run(move || {
        ensure!(app.active_id().is_some(), "Unlock your wallet first.");
        let core = Core::connect(&app)?;
        match op.as_str() {
            "status" => {
                let b = core.rpc("getbalances", json!([]))?;
                Ok(json!({
                    "network":core.network.to_string(),
                    "sats":btc_sats(&b["mine"]["trusted"])?,
                    "pending":btc_sats(&b["mine"]["untrusted_pending"])?,
                }))
            }
            "receive" => {
                let address = core.receive("QBQ")?;
                Ok(json!({"address":address.to_string(), "network":core.network.to_string()}))
            }
            "psbt" => {
                let sats = parse_btc_input(input["amount"].as_str().unwrap_or(""))?;
                core.psbt(input["address"].as_str().unwrap_or(""), sats)
            }
            _ => bail!("Unknown Bitcoin operation."),
        }
    })
    .await
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct Ticket {
    terms: Terms,
    deposits: Deposits,
    side: String,
}
#[derive(Serialize, Deserialize)]
struct Order {
    ticket: Ticket,
    cancelled: bool,
    selected: bool,
    progress: Progress,
    checked: u64,
    qbq_spend: Option<String>,
    btc_spend: Option<String>,
    settled_at: Option<u64>,
}
fn load(path: &std::path::Path) -> Result<Vec<Order>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(e.into()),
    }
}
pub async fn book(State(app): State<Arc<App>>) -> Response {
    run(move || {
        let id = app.active_id().context("Unlock your wallet first.")?;
        let _lock = app.market_gate.lock();
        let orders = if app.devnet() {
            load(&app.dir.join(format!("echange-{id}.json")))?
        } else {
            vec![]
        };
        Ok(json!({"orders":orders,"enabled":app.devnet(),"time":now()}))
    })
    .await
}

// Keys for test contracts are separate from a Bitcoin Core deposit wallet.
// Never expose the derived key or the preimage to the page.
struct ContractKey(SecretKey);
impl Drop for ContractKey {
    fn drop(&mut self) {
        self.0.non_secure_erase();
    }
}
fn contract_key(wallet: &Wallet, key_id: &str) -> Result<ContractKey> {
    ensure!(
        wallet.network() == qubiqoin_core::Network::Devnet,
        "Devnet only."
    );
    let master = wallet.recovery_phrase()?.master_seed("");
    let bytes = master.derive_secret("QBQ/Echange/regtest/P2WPKH/v1", key_id.as_bytes());
    Ok(ContractKey(SecretKey::from_slice(&*bytes)?))
}
fn pubkey(wallet: &Wallet, key_id: &str) -> Result<String> {
    let key = contract_key(wallet, key_id)?;
    let pk = CompressedPublicKey(key.0.public_key(&Secp256k1::signing_only()));
    Ok(pk.to_string())
}
fn own(wallet: &Wallet, t: &Terms, seller: bool) -> Result<()> {
    let (q, b) = if seller {
        (&t.seller_qbq, &t.seller_btc)
    } else {
        (&t.buyer_qbq, &t.buyer_btc)
    };
    let key = crate::chain::parse_hash(q).context("Invalid QBQ participant key.")?;
    let commitment = qubiqoin_core::policy::Policy::single(key)?.commitment();
    ensure!(
        wallet.is_own_key_address(&commitment) && pubkey(wallet, q)? == *b,
        "These terms do not match your {} key.",
        if seller { "seller" } else { "buyer" }
    );
    Ok(())
}
fn validate_id(v: &str) -> bool {
    v.len() == 64
        && v.bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}
fn remember(app: &App, plan: qubiqoin_wallet_core::Plan, title: &str) -> Result<Value> {
    let address = plan.psqt.tx.outputs[0]
        .commitment()
        .context("Missing payment output.")?;
    let value = plan.psqt.tx.outputs[0].value();
    let mut summary = spend::summary(
        app,
        spend::PlanKind::Payment,
        &plan,
        title.to_owned(),
        json!({
            "address":crate::view::address_of(app.network,address),"amount":value,"total":value+plan.fee,
            "contract":true
        }),
        &[],
    );
    let id = hex::encode(rand::random::<[u8; 16]>());
    summary["id"] = json!(id);
    summary["needs_acknowledgement"] = json!(true);
    let mut slot = app.plan.lock();
    ensure!(
        slot.is_none() && !app.signing.is_active(),
        "Finish or discard your current review first."
    );
    *slot = Some(spend::PendingPlan {
        id,
        kind: spend::PlanKind::Payment,
        plan,
        summary: summary.clone(),
        paid_name: None,
        danger: true,
        job: None,
    });
    Ok(summary)
}

pub async fn order(
    State(app): State<Arc<App>>,
    Path(op): Path<String>,
    Json(input): Json<Value>,
) -> Response {
    run(move || process(&app, &op, input)).await
}
fn process(app: &App, op: &str, input: Value) -> Result<Value> {
    ensure!(
        app.devnet(),
        "Echange is limited to QBQ devnet and Bitcoin regtest."
    );
    let id = app.active_id().context("Unlock your wallet first.")?;
    let _lock = app.market_gate.lock();
    let path = app.dir.join(format!("echange-{id}.json"));
    let mut orders = load(&path)?;
    if op == "keys" {
        let mut guard = app.session.lock();
        let wallet = &mut guard
            .as_mut()
            .filter(|s| s.id == id)
            .context("Unlock the same wallet.")?
            .wallet;
        let qbq = hex::encode(wallet.new_contract_key()?.key_id);
        let btc = pubkey(wallet, &qbq)?;
        let hashlock = hex::encode(wallet.new_hashlock()?);
        wallet.save()?;
        return Ok(json!({"qbq":qbq,"btc":btc,"hashlock":hashlock}));
    }
    if matches!(
        op,
        "preview" | "import" | "fund" | "bitcoin" | "recover-qbq"
    ) {
        let terms: Terms = serde_json::from_value(input["terms"].clone())?;
        let contract = Contract::new(&terms)?;
        let p = contract.preview();
        if op == "preview" {
            return Ok(serde_json::to_value(p)?);
        }
        let seller = input["seller"].as_bool().context("Choose a role.")?;
        let mut guard = app.session.lock();
        let session = guard
            .as_mut()
            .filter(|s| s.id == id)
            .context("Unlock the same wallet.")?;
        let w = &mut session.wallet;
        own(w, &terms, seller)?;
        let commitment = w.import_descriptor(
            &p.qbq_descriptor,
            "Echange",
            if op == "import" { Some(0) } else { None },
        )?;
        w.save()?;
        if op == "import" {
            return Ok(json!({"ok":true}));
        }
        ensure!(
            input["backed_up"] == true,
            "Back up your terms and descriptor first."
        );
        w.confirm_descriptor_backup(&commitment)?;
        w.save()?;
        if op == "recover-qbq" {
            ensure!(
                seller && input["unpaid"] == true && w.median_time_past() >= p.qbq_refund_at,
                "Seller recovery requires the refund deadline and no BTC settlement."
            );
            let point = crate::chain::parse_outpoint(input["qbq_point"].as_str().unwrap_or(""))
                .context("Enter the QBQ txid:index.")?;
            let source = app.source().map_err(anyhow::Error::msg)?;
            ensure!(
                source.mode() == crate::chain::Mode::LocalFullNode,
                "A full DNA is required."
            );
            let plan = contract.plan_qbq_refund(w, point, source.fee_estimate()?.next)?;
            return remember(app, plan, "Recover unfilled QBQ after the refund deadline");
        }
        if op == "fund" {
            ensure!(seller, "The seller funds QBQ.");
            let source = app.source().map_err(anyhow::Error::msg)?;
            ensure!(
                source.mode() == crate::chain::Mode::LocalFullNode,
                "A full DNA is required."
            );
            let plan = contract.plan_qbq_deposit(w, now(), source.fee_estimate()?.next)?;
            return remember(
                app,
                plan,
                "Lock QBQ for Echange · 49 days + 24h refund grace",
            );
        }
        ensure!(!seller, "The buyer funds BTC.");
        drop(guard);
        let core = Core::connect(app)?;
        let point = crate::chain::parse_outpoint(input["qbq_point"].as_str().unwrap_or(""))
            .context("Enter the QBQ txid:index.")?;
        let view = crate::observer::before_btc(app, &core, &terms, point)?;
        contract.bitcoin_deposit(&view, point)?;
        return core.psbt(&p.btc_address, terms.btc_sats);
    }
    let at = now();
    let result = if op == "publish" {
        let ticket: Ticket = serde_json::from_value(input["ticket"].clone())?;
        let t = &ticket.terms;
        let d = &ticket.deposits;
        ensure!(
            orders.len() < 250 && matches!(ticket.side.as_str(), "buy" | "sell"),
            "Check the side and order limit."
        );
        ensure!(
            validate_id(&d.qbq_txid) && validate_id(&d.btc_txid),
            "Invalid funding transaction id."
        );
        ensure!(
            orders.iter().all(|o| {
                let x = &o.ticket.deposits;
                o.ticket.terms.hashlock != t.hashlock
                    && (x.qbq_txid != d.qbq_txid || x.qbq_index != d.qbq_index)
                    && (x.btc_txid != d.btc_txid || x.btc_index != d.btc_index)
            }),
            "Duplicate contract, secret or funding outpoint."
        );
        let contract = Contract::new(t)?;
        let core = Core::connect(app)?;
        let recovery = input["recovery"] == true;
        let spend = |key: &str| -> Result<Option<String>> {
            let Some(v) = input[key].as_str().filter(|v| !v.is_empty()) else {
                return Ok(None);
            };
            ensure!(
                recovery && validate_id(v),
                "Only recovery accepts confirmed spending txids."
            );
            Ok(Some(v.to_owned()))
        };
        let qbq_spend = spend("qbq_spend")?;
        let btc_spend = spend("btc_spend")?;
        let view =
            crate::observer::observe(app, &core, t, d, qbq_spend.as_deref(), btc_spend.as_deref())?;
        let progress = contract.progress(&view, d)?;
        // A saved ticket may be imported after admission to recover either leg.
        // Only future-dated tickets that pass admission appear in the order book.
        if !recovery {
            ensure!(
                progress.qbq == Leg::Locked && progress.btc == Leg::Locked,
                "Wait for six confirmations of both deposits."
            );
            ensure!(
                view.btc_mtp()?.abs_diff(at) <= 7200,
                "Check your Bitcoin chain time."
            );
            contract.admit(&view, d.qbq_point()?)?;
        }
        let guard = app.session.lock();
        let wallet = &guard
            .as_ref()
            .filter(|s| s.id == id)
            .context("Unlock the same wallet.")?
            .wallet;
        ensure!(
            own(wallet, t, true).is_ok() || own(wallet, t, false).is_ok(),
            "Only a named participant may add a bilateral contract."
        );
        let settled_at = if progress.settled {
            view.qbq_spent_at
        } else {
            None
        };
        orders.push(Order {
            ticket,
            cancelled: recovery,
            selected: false,
            progress,
            checked: at,
            qbq_spend,
            btc_spend,
            settled_at,
        });
        json!({"ok":true})
    } else {
        let order = orders
            .iter_mut()
            .find(|o| input["id"] == o.ticket.terms.hashlock)
            .context("Unknown contract.")?;
        if op == "cancel" {
            ensure!(!order.progress.settled, "Already settled.");
            order.cancelled = true;
            json!({"ok":true})
        } else {
            let t = &order.ticket.terms;
            let d = &order.ticket.deposits;
            let core = Core::connect(app)?;
            let c = Contract::new(t)?;
            for (field, dest) in [
                ("qbq_spend", &mut order.qbq_spend),
                ("btc_spend", &mut order.btc_spend),
            ] {
                if let Some(v) = input[field].as_str() {
                    ensure!(
                        v.is_empty() || validate_id(v),
                        "Invalid spending transaction id."
                    );
                    *dest = (!v.is_empty()).then(|| v.to_owned());
                }
            }
            let view = crate::observer::observe(
                app,
                &core,
                t,
                d,
                order.qbq_spend.as_deref(),
                order.btc_spend.as_deref(),
            )?;
            let progress = c.progress(&view, d)?;
            order.progress = progress.clone();
            order.checked = at;
            order.settled_at = if progress.settled {
                view.qbq_spent_at
            } else {
                None
            };
            if op == "take" {
                ensure!(
                    !order.cancelled && !order.selected && progress.can_claim_btc,
                    "Offer is unavailable. Refresh both deposits and check the reveal window."
                );
                order.selected = true;
            } else if matches!(op, "claim-qbq" | "refund-qbq" | "claim-btc" | "refund-btc") {
                let mut guard = app.session.lock();
                let w = &mut guard
                    .as_mut()
                    .filter(|s| s.id == id)
                    .context("Unlock the same wallet.")?
                    .wallet;
                let seller = matches!(op, "refund-qbq" | "claim-btc");
                own(w, t, seller)?;
                if op.ends_with("qbq") {
                    let rate = app
                        .source()
                        .map_err(anyhow::Error::msg)?
                        .fee_estimate()?
                        .next;
                    let plan = if op == "claim-qbq" {
                        ensure!(progress.can_claim_qbq, "QBQ is not claimable.");
                        c.plan_qbq_claim(w, &view, d, rate)?
                    } else {
                        ensure!(progress.can_refund_qbq, "QBQ refund is unavailable.");
                        c.plan_qbq_refund(w, d.qbq_point()?, rate)?
                    };
                    w.save()?;
                    return remember(
                        app,
                        plan,
                        if seller {
                            "Refund locked QBQ"
                        } else {
                            "Claim purchased QBQ"
                        },
                    );
                }
                ensure!(input["confirmed"] == true, "Confirm Bitcoin settlement.");
                let rate = FeeRate::from_sat_per_vb(2).context("Invalid fee.")?;
                let dest = core.receive("Echange settlement")?;
                let sk = contract_key(w, if seller { &t.seller_qbq } else { &t.buyer_qbq })?;
                let tx = if seller {
                    ensure!(
                        order.selected && !order.cancelled,
                        "Select the offer before claiming."
                    );
                    c.claim_btc_to(&view, d, &sk.0, w, rate, &dest)?
                } else {
                    ensure!(progress.can_refund_btc, "Wait for the Bitcoin refund time.");
                    c.refund_btc_to(d.btc_point()?, &sk.0, rate, &dest)?
                };
                drop(sk);
                let txid = tx.compute_txid().to_string();
                ensure!(
                    core.rpc(
                        "sendrawtransaction",
                        json!([btc::consensus::encode::serialize_hex(&tx)])
                    )? == txid,
                    "Bitcoin Core did not confirm submission."
                );
                order.btc_spend = Some(txid);
            } else {
                ensure!(op == "refresh", "Unknown operation.")
            }
            json!(order)
        }
    };
    settings::write_atomic(&path, &serde_json::to_vec_pretty(&orders)?)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bitcoin_payment_input_rejects_ambiguous_separators() {
        assert_eq!(parse_btc_input("0.1").unwrap(), 10_000_000);
        assert_eq!(parse_btc_input("0.00000001").unwrap(), 1);
        for raw in ["0,1", "1,000.00", "1.000,00", "1 000", "0.000000001", "0"] {
            assert!(parse_btc_input(raw).is_err());
        }
    }

    #[test]
    fn bitcoin_amounts_are_integer_sats() {
        for (raw, expected) in [
            ("1e-8", 1),
            ("0.00000002", 2),
            ("0.00003267", 3267),
            ("0.8", 80_000_000),
            ("21000000.0", 2_100_000_000_000_000),
        ] {
            assert_eq!(
                btc_sats(&serde_json::from_str(raw).unwrap()).unwrap(),
                expected
            );
        }
        for raw in [
            "0.000000001",
            "0.123456789",
            "-10",
            "21000001",
            "null",
            "true",
        ] {
            assert!(btc_sats(&serde_json::from_str(raw).unwrap()).is_err());
        }
    }
}
