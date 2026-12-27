//! Desktop guard for unfunded requests. A relay snapshot cannot prove a
//! balance. Only native wallet observations supply the limit. No reservations
//! here authorize spending, substitute for escrow or affect cancellation.
use super::*;
use std::collections::BTreeSet;

const CHECK_MAX_AGE: Duration = Duration::from_secs(30);

pub(crate) fn record_btc(
    app: &App,
    id: &str,
    generation: u64,
    confirmed: Option<u64>,
) -> Result<()> {
    current(app, id, Some(generation))?.btc_checked = confirmed.map(|sats| (Instant::now(), sats));
    Ok(())
}

fn paying_bitcoin(a: &Action) -> bool {
    (a.side == "buy") == (a.kind == "publish")
}

fn outstanding(rows: &[Value], owner: &str, action: &Action, at: u64) -> Result<u64> {
    let bitcoin = paying_bitcoin(action);
    let mut seen = BTreeSet::new();
    let mut total = 0u64;
    for row in rows {
        let maker = row["maker"] == owner;
        if !maker && row["taker"] != owner {
            continue;
        }
        ensure!(
            matches!(row["state"].as_str(), Some("open" | "matched")),
            OFFLINE
        );
        if row["expires"].as_u64().context(OFFLINE)? <= at {
            continue;
        }
        let id = row["id"]
            .as_str()
            .filter(|s| market::is_hex(s, 64))
            .context(OFFLINE)?;
        ensure!(
            seen.insert(id) && matches!(row["side"].as_str(), Some("buy" | "sell")),
            OFFLINE
        );
        if (maker == (row["side"] == "buy")) == bitcoin {
            let key = if bitcoin { "btc_sats" } else { "qbq_qubits" };
            total = total
                .checked_add(row[key].as_u64().filter(|n| *n > 0).context(OFFLINE)?)
                .context(OFFLINE)?;
        }
    }
    Ok(total)
}

fn fits(action: &Action, used: u64, available: u64) -> Result<()> {
    let bitcoin = paying_bitcoin(action);
    let next = if bitcoin {
        action.btc_sats
    } else {
        action.qbq_qubits
    };
    ensure!(
        next > 0 && next <= available.saturating_sub(used),
        "Existing requests and this amount exceed the available {} balance.",
        if bitcoin { "Bitcoin" } else { "QBQ" }
    );
    Ok(())
}

pub(super) fn send_checked(app: &App, id: &str, generation: u64, event: &Signed) -> Result<Value> {
    let a = &event.action;
    if a.kind == "cancel" {
        return send(event);
    }
    let owner = event.owner().map_err(anyhow::Error::msg)?;
    let data = feed()?;
    let rows = data["requests"].as_array().context(OFFLINE)?;
    let request = if a.kind == "publish" {
        event.id()
    } else {
        a.id.clone()
    };
    if let Some(row) = rows.iter().find(|r| r["id"] == request) {
        if (a.kind == "publish" && row["maker"] == owner)
            || (a.kind == "match" && row["taker"] == owner)
        {
            // Lost receipt. Verify the recorded proof locally. Never count an acknowledged event twice.
            let proof: Proof = serde_json::from_value(remote(&request, None, 256 * 1024)?)?;
            let _ = inspect(&request, &proof, now())?;
            let recorded = if a.kind == "publish" {
                &proof.publish
            } else {
                proof.matching.as_ref().context(CHANGED)?
            };
            ensure!(
                proof.cancel.is_none() && recorded.id() == event.id(),
                CHANGED
            );
            drop(current(app, id, Some(generation))?);
            return Ok(json!({"ok":true,"id":event.id(),"request_id":request}));
        }
        ensure!(
            a.kind == "match"
                && row["state"] == "open"
                && row["maker_online_until"].as_u64().is_none_or(|t| t > now()),
            CHANGED
        );
    } else {
        ensure!(a.kind == "publish", CHANGED);
    }
    let used = outstanding(rows, &owner, a, now())?;
    let _bitcoin = if paying_bitcoin(a) {
        Some(
            app.bitcoin_gate
                .try_lock()
                .context("Wait for the Bitcoin balance check and retry.")?,
        )
    } else {
        None
    };
    let available = if paying_bitcoin(a) {
        current(app, id, Some(generation))?
            .btc_checked
            .filter(|(when, _)| when.elapsed() < CHECK_MAX_AGE)
            .context("Check your confirmed Bitcoin balance and try again.")?
            .1
    } else {
        let session = app.session.lock();
        let wallet = &session
            .as_ref()
            .filter(|s| s.id == id)
            .context(CHANGED)?
            .wallet;
        wallet
            .spendable_coins()
            .into_iter()
            .try_fold(0u64, |sum, coin| {
                sum.checked_add(coin.output.value()).context(CHANGED)
            })?
    };
    fits(a, used, available)?;
    drop(current(app, id, Some(generation))?);
    ensure!(
        !app.signing.is_active() && app.locks_in() != Some(0),
        CHANGED
    );
    a.fresh(now()).map_err(anyhow::Error::msg)?;
    if a.kind == "publish" {
        // Wake the verifier on restart even if the receipt is lost. The
        // deadline alone can never authorize a check-in.
        resume::remember(app, id, a.expires);
        let mut state = current(app, id, Some(generation))?;
        state.resume_done = false;
        state.last_lookup = None;
    }
    send(event)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn maker_and_taker_exposure_is_per_asset_and_released_at_expiry() {
        let account = "a".repeat(64);
        let rows = [
            json!({"id":"1".repeat(64),"state":"open","maker":account,"side":"buy","btc_sats":3000,"expires":31}),
            json!({"id":"2".repeat(64),"state":"matched","maker":"other","taker":account,"side":"sell","btc_sats":4000,"expires":31}),
            json!({"id":"3".repeat(64),"state":"matched","maker":"other","taker":account,"side":"buy","qbq_qubits":200000,"expires":32}),
            json!({"id":"4".repeat(64),"state":"open","maker":account,"side":"sell","qbq_qubits":100000,"expires":32}),
        ];
        let mut a = Action {
            kind: "publish".into(),
            side: "buy".into(),
            id: String::new(),
            qbq_qubits: 120000,
            btc_sats: 3000,
            created: 10,
            expires: 900,
            nonce: String::new(),
        };
        assert_eq!(outstanding(&rows, &account, &a, 30).unwrap(), 7000);
        assert_eq!(outstanding(&rows, &account, &a, 31).unwrap(), 0);
        assert!(fits(&a, 7000, 9999).is_err());
        assert!(fits(&a, 7000, 10000).is_ok());
        assert!(fits(&a, u64::MAX, 10000).is_err());
        a.kind = "match".into();
        assert_eq!(outstanding(&rows, &account, &a, 30).unwrap(), 300000);
        assert!(fits(&a, 300000, 419999).is_err());
        assert!(fits(&a, 300000, 420000).is_ok());
        assert!(outstanding(&[rows[1].clone(), rows[1].clone()], &account, &a, 30).is_err());
        a.side = "sell".into();
        assert_eq!(outstanding(&rows, &account, &a, 30).unwrap(), 7000);
    }
}
