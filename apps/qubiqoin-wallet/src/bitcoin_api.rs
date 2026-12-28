use crate::{amount, app::App};
use anyhow::{Context, Result, bail, ensure};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use btc::Amount;
use qubiqoin_swap::bitcoin as btc;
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
        let path = std::env::var_os(env).map(std::path::PathBuf::from).or_else(|| {
            let mut roots = Vec::new();
            for key in ["LOCALAPPDATA", "APPDATA"] {
                if let Some(root) = std::env::var_os(key) {
                    roots.push(std::path::PathBuf::from(root).join("Bitcoin"));
                }
            }
            if let Some(home) = std::env::var_os("HOME") {
                let home = std::path::PathBuf::from(home);
                roots.push(home.join(".bitcoin"));
                roots.push(home.join("Library/Application Support/Bitcoin"));
            }
            roots.into_iter().map(|dir| if app.devnet(){dir.join("regtest/.cookie")}else{dir.join(".cookie")})
                .find(|p| p.is_file())
        }).context("Local Bitcoin Core is offline or uses a custom data directory. Start Core with RPC enabled, or select the built-in Bitcoin account on mainnet.")?;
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

pub(crate) fn parse_btc_input(text: &str) -> Result<u64> {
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
pub(crate) async fn run(f: impl FnOnce() -> Result<Value> + Send + 'static) -> Response {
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
        if op.starts_with("account-") {
            return crate::bitcoin::handle(&app, &op, input);
        }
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
