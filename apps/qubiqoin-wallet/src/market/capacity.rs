//! Desktop guard for unfunded requests. A relay snapshot cannot prove a
//! balance. Only native wallet observations supply the limit. No reservations
//! here authorize spending, substitute for escrow or affect cancellation.
use super::*;
use qubiqoin_wallet_core::{ChainSource, ChainTip};
use std::collections::BTreeSet;

const CHECK_MAX_AGE: Duration = Duration::from_secs(30);
const SYNC: &str = "Wait for your QBQ wallet and node to sync, then review the request again.";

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

fn qbq_tip(app: &App) -> Result<ChainTip> {
    let source = app.source().ok().context(SYNC)?;
    source.refresh_for_spend().context(SYNC)?;
    let tip = source.tip().context(SYNC)?;
    let chain = app.chain.lock();
    ensure!(
        chain.reachable && chain.stage == crate::app::Stage::Ready,
        SYNC
    );
    Ok(tip)
}

// Never hold the wallet/session mutex during I/O. The first pass can reject a
// locally impossible amount without disclosing a request to the public feed.
fn available(
    app: &App,
    id: &str,
    generation: u64,
    a: &Action,
    tip: Option<ChainTip>,
) -> Result<u64> {
    if paying_bitcoin(a) {
        return current(app, id, Some(generation))?
            .btc_checked
            .filter(|(when, _)| when.elapsed() < CHECK_MAX_AGE)
            .map(|(_, sats)| sats)
            .context("Check your confirmed Bitcoin balance and try again.");
    }
    let session = app.session.lock();
    let wallet = &session
        .as_ref()
        .filter(|s| s.id == id)
        .context(CHANGED)?
        .wallet;
    if let Some(tip) = tip {
        let scanned = wallet.state().scan.recent.last().context(SYNC)?;
        ensure!(
            app.sync_error.lock().is_none()
                && scanned.height == tip.height
                && scanned.hash == tip.hash,
            SYNC
        );
    }
    wallet
        .spendable_coins()
        .into_iter()
        .try_fold(0u64, |sum, coin| {
            sum.checked_add(coin.output.value()).context(CHANGED)
        })
}

fn match_open(rows: &[Value], owner: &str, a: &Action, at: u64) -> Result<()> {
    let row = rows.iter().find(|r| r["id"] == a.id).context(CHANGED)?;
    ensure!(
        row["state"] == "open"
            && row["taker"].is_null()
            && row["maker"] != owner
            && row["side"] == a.side
            && row["btc_sats"] == a.btc_sats
            && row["qbq_qubits"] == a.qbq_qubits
            && row["expires"] == a.expires
            && row["maker_online_until"]
                .as_u64()
                .is_some_and(|t| t > at && t <= at.saturating_add(market::PRESENCE_TTL)),
        "The maker is offline or the request changed. Refresh the order book."
    );
    Ok(())
}

type BitcoinGate<'a> = Option<parking_lot::MutexGuard<'a, ()>>;

fn check<'a>(
    app: &'a App,
    id: &str,
    generation: u64,
    owner: &str,
    a: &Action,
    rows: &[Value],
) -> Result<BitcoinGate<'a>> {
    let (gate, tip) = if paying_bitcoin(a) {
        let guard = app
            .bitcoin_gate
            .try_lock()
            .context("Wait for the Bitcoin balance check and retry.")?;
        (Some(guard), None)
    } else {
        (None, Some(qbq_tip(app)?))
    };
    let balance = available(app, id, generation, a, tip)?;
    let at = now();
    if a.kind == "match" {
        match_open(rows, owner, a, at)?;
    }
    fits(a, outstanding(rows, owner, a, at)?, balance)?;
    drop(current(app, id, Some(generation))?);
    ensure!(
        !app.signing.is_active() && app.locks_in() != Some(0),
        CHANGED
    );
    a.fresh(at).map_err(anyhow::Error::msg)?;
    Ok(gate)
}

pub(super) fn before_sign<'a>(
    app: &'a App,
    id: &str,
    generation: u64,
    review: &Review,
) -> Result<BitcoinGate<'a>> {
    let a = &review.action;
    if a.kind == "cancel" {
        return Ok(None);
    }
    fits(a, 0, available(app, id, generation, a, None)?)?;
    let data = feed()?;
    let rows = data["requests"].as_array().context(OFFLINE)?;
    check(app, id, generation, &review.identity, a, rows)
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
        ensure!(a.kind == "match", CHANGED);
    }
    let _bitcoin = check(app, id, generation, &owner, a, rows)?;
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
    use super::super::tests::{TEST_BOARD, board};
    use super::*;
    use crate::{app::tests::options, proc::testing::FakeLauncher};

    #[test]
    fn a_match_requires_the_exact_open_request_and_a_live_maker() {
        let at = now();
        let a = Action {
            kind: "match".into(),
            side: "sell".into(),
            id: "1".repeat(64),
            qbq_qubits: 120000,
            btc_sats: 3000,
            created: at,
            expires: at + 600,
            nonce: "1".repeat(32),
        };
        let owner = "a".repeat(64);
        let mut row = json!({"id":a.id,"maker":"b".repeat(64),"state":"open","taker":null,
            "side":a.side,"qbq_qubits":a.qbq_qubits,"btc_sats":a.btc_sats,"expires":a.expires});
        let accepts = |r: &Value| match_open(std::slice::from_ref(r), &owner, &a, at).is_ok();
        assert!(!accepts(&row));
        for deadline in [Value::Null, json!(at), json!(at + market::PRESENCE_TTL + 1)] {
            row["maker_online_until"] = deadline;
            assert!(!accepts(&row));
        }
        row["maker_online_until"] = json!(at + market::PRESENCE_TTL);
        assert!(accepts(&row));
        for (key, value) in [
            ("side", json!("buy")),
            ("btc_sats", json!(a.btc_sats + 1)),
            ("qbq_qubits", json!(a.qbq_qubits - 1)),
            ("maker", json!(owner)),
            ("expires", json!(a.expires + 1)),
            ("taker", json!("c".repeat(64))),
            ("state", json!("matched")),
        ] {
            let mut changed = row.clone();
            changed[key] = value;
            assert!(!accepts(&changed));
        }
    }

    #[test]
    fn native_checks_fail_closed_on_stale_busy_or_empty_accounts_but_allow_cancellation() {
        let dir = tempfile::tempdir().unwrap();
        let app = App::new(
            options(dir.path(), Network::Mainnet),
            FakeLauncher::obedient(),
        )
        .unwrap();
        let words = RecoveryPhrase::generate().unwrap();
        let (entry, wallet) = app
            .vault
            .lock()
            .add(Network::Mainnet, "A", &words, "test-market-12345", 0, true)
            .unwrap();
        let id = &entry.id;
        app.open_wallet(id, wallet).unwrap();
        let generation = btc_generation(&app, id).unwrap();
        let mut r = Review {
            token: "sample".into(),
            identity: market::identity(&words),
            at: Instant::now(),
            action: Action {
                kind: "publish".into(),
                side: "buy".into(),
                id: String::new(),
                qbq_qubits: 120000,
                btc_sats: 3000,
                created: now(),
                expires: now() + 700,
                nonce: "1".repeat(32),
            },
        };
        board(json!([]));
        current(&app, id, Some(generation)).unwrap().btc_checked =
            Some((Instant::now() - CHECK_MAX_AGE, 3000));
        assert!(before_sign(&app, id, generation, &r).is_err());
        assert!(TEST_BOARD.take().is_some());
        record_btc(&app, id, generation, Some(3000)).unwrap();
        assert!(before_sign(&app, id, generation, &r).is_err());
        {
            let _busy = app.bitcoin_gate.lock();
            board(json!([]));
            assert!(before_sign(&app, id, generation, &r).is_err());
        }
        board(json!([]));
        let permit = before_sign(&app, id, generation, &r).unwrap();
        assert!(app.bitcoin_gate.try_lock().is_none());
        drop(permit);
        // The second check must see a payment or poll that invalidated a
        // balance after signing. No network call is made by this test.
        app.market_session.lock().invalidate_btc();
        assert!(check(&app, id, generation, &r.identity, &r.action, &[]).is_err());
        r.action.side = "sell".into();
        board(json!([]));
        assert!(before_sign(&app, id, generation, &r).is_err());
        r.action.kind = "cancel".into();
        r.action.id = "1".repeat(64);
        assert!(before_sign(&app, id, generation, &r).unwrap().is_none());
        assert!(TEST_BOARD.take().is_some());
    }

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
