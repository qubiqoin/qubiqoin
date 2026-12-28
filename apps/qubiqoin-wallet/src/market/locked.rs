//! Read-only historical deposit hints. Each result is checked against Full DNA.
mod recovery;
use super::{App, CHANGED, current};
use anyhow::{Context, Result, bail, ensure};
use axum::{Json, extract::State, response::Response};
use qubiqoin_core::Network;
use qubiqoin_wallet_core::Wallet;
use serde_json::Value;
use std::{io::Read, sync::Arc, time::Duration};

const URL: &str = "https://api.qubiqoin.com/v1/recovery";
const OFFLINE: &str = "Deposit history unavailable. Check your connection and retry.";
const MAX_AGE: u64 = 90;

pub(super) fn observers() -> Result<()> {
    ensure!(super::funding::new_deposits_allowed(), "Recovery only.");
    Ok(())
}

fn request(limit: usize) -> Result<Vec<u8>> {
    let client = reqwest::blocking::Client::builder()
        .https_only(true)
        .no_proxy()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(25))
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let req = client
        .get(URL)
        .header("Cache-Control", "no-cache, no-store");
    let err = OFFLINE;
    let res = req.send().map_err(|_| anyhow::anyhow!(err))?;
    match res.status().as_u16() {
        200 => {}
        429 => bail!("Too many requests. Wait a minute and refresh."),
        _ => bail!(err),
    }
    let mut bytes = Vec::new();
    res.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .context(err)?;
    ensure!(bytes.len() <= limit, err);
    Ok(bytes)
}

fn handle(app: &App, input: Value) -> Result<Value> {
    ensure!(
        matches!(input["op"].as_str(), Some("find_vault" | "recover_vault")),
        CHANGED
    );
    let id = input["wallet"].as_str().context(CHANGED)?.to_owned();
    ensure!(
        app.network == Network::Mainnet && !app.opts.fixture,
        CHANGED
    );
    let epoch = current(app, &id, None)?.generation;
    let _gate = app
        .market_gate
        .try_lock()
        .context("Wait for the previous recovery check.")?;
    recovery::handle(app, &id, epoch, input)
}

pub(crate) async fn submit(State(app): State<Arc<App>>, Json(input): Json<Value>) -> Response {
    crate::bitcoin_api::run(move || handle(&app, input)).await
}
