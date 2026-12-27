//! Resume signed maker check-ins without persisting wallet keys or passwords.
//! The local deadline is a wake-up hint only. Every new session requires
//! independent validation of the signed maker proof against the active wallet.
use super::*;

fn hint_path(app: &App, id: &str) -> std::path::PathBuf {
    let key = hex::encode(qubiqoin_crypto::hash::blake3(id.as_bytes()));
    app.dir.join(format!("market-activity-{key}.time"))
}

pub(super) fn remember(app: &App, id: &str, expires: u64) {
    let previous = hint(app, id).unwrap_or(0);
    if previous < expires {
        // A failed write must not hide a successful relay submission.
        // Opening Exchanger can also rediscover a live publication.
        let _ =
            qubiqoin_wallet_core::file::write_atomic(&hint_path(app, id), &expires.to_le_bytes());
    }
}

fn hint(app: &App, id: &str) -> Option<u64> {
    use std::io::Read;
    let mut data = [0u8; 8];
    std::fs::File::open(hint_path(app, id))
        .ok()?
        .read_exact(&mut data)
        .ok()?;
    let until = u64::from_le_bytes(data);
    let t = now();
    (until > t && until <= t + market::LIFETIME + market::SKEW).then_some(until)
}

pub(super) fn eligible(
    app: &App,
    id: &str,
    generation: u64,
    data: &Value,
    obtain: impl FnOnce(&str) -> Result<Proof>,
) -> Result<bool> {
    let epoch = {
        let state = current(app, id, Some(generation))?;
        ensure!(
            !state.sharing_enabled() && !app.signing.is_active() && !app.market_gate.is_locked(),
            CHANGED
        );
        state.sharing_epoch
    };
    ensure!(app.locks_in() != Some(0), CHANGED);
    let rows = data["requests"].as_array().context(OFFLINE)?;
    if rows.is_empty() {
        return Ok(false);
    }
    let maker = id_for(app, id)?;
    let clock = now();
    let Some(row) = rows
        .iter()
        .filter(|r| {
            r["maker"] == maker
                && matches!(r["state"].as_str(), Some("open" | "matched"))
                && r["expires"].as_u64().is_some_and(|t| t > clock)
        })
        .max_by_key(|r| r["expires"].as_u64())
    else {
        return Ok(false);
    };
    let request = row["id"]
        .as_str()
        .filter(|r| market::is_hex(r, 64))
        .context(OFFLINE)?;
    let proof = obtain(request)?;
    let verified = inspect(request, &proof, now())?;
    ensure!(
        verified["state"] == row["state"]
            && verified["taker"] == row["taker"]
            && verified["maker"] == maker
            && proof.publish.action.created <= now() + market::SKEW
            && ["expires", "side", "qbq_qubits", "btc_sats"]
                .iter()
                .all(|key| row[*key] == verified[*key]),
        CHANGED
    );
    ensure!(app.locks_in() != Some(0), CHANGED);
    let mut state = current(app, id, Some(generation))?;
    ensure!(
        state.sharing_epoch == epoch && !state.sharing_enabled(),
        CHANGED
    );
    let expires = proof.publish.action.expires;
    state.share(maker, expires);
    drop(state);
    remember(app, id, expires);
    Ok(true)
}

// Called from the blocking background task. The UI already gets the public
// book while the user views Exchanger. Other wallets need no background
// network requests unless this device saw a publication for that wallet.
pub(super) fn check(app: &App, observed: Option<&Value>) -> Result<()> {
    let Some(id) = app.active_id() else {
        return Ok(());
    };
    let generation = {
        let mut state = current(app, &id, None)?;
        if state.sharing_enabled()
            || app.market_gate.is_locked()
            || app.signing.is_active()
            || state
                .last_lookup
                .is_some_and(|t| t.elapsed() < Duration::from_secs(12))
        {
            return Ok(());
        }
        if observed.is_none() {
            if state.resume_done {
                return Ok(());
            }
            if hint(app, &id).is_none() {
                state.resume_done = true;
                return Ok(());
            }
        }
        state.last_lookup = Some(Instant::now());
        state.generation
    };
    ensure!(app.locks_in() != Some(0), CHANGED);
    let owned;
    let data = if let Some(data) = observed {
        data
    } else {
        owned = feed()?;
        &owned
    };
    eligible(app, &id, generation, data, |request| {
        serde_json::from_value(remote(request, None, 256 * 1024)?).context(CHANGED)
    })?;
    let mut state = current(app, &id, Some(generation))?;
    state.resume_done = true;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::tests::options, proc::testing::FakeLauncher};
    #[test]
    fn restored_presence_requires_an_active_owned_exact_signed_publication() {
        let dir = tempfile::tempdir().unwrap();
        let app = App::new(
            options(dir.path(), Network::Mainnet),
            FakeLauncher::obedient(),
        )
        .unwrap();
        let words = RecoveryPhrase::generate().unwrap();
        let pw = "disposable-resume-test-123";
        let (entry, wallet) = app
            .vault
            .lock()
            .add(Network::Mainnet, "test", &words, pw, 0, true)
            .unwrap();
        app.open_wallet(&entry.id, wallet).unwrap();
        let id = &entry.id;
        let me = market::identity(&words);
        let at = now();
        let signed = market::sign(
            &words,
            Action {
                kind: "publish".into(),
                id: String::new(),
                side: "sell".into(),
                qbq_qubits: 1_000_000,
                btc_sats: 3000,
                created: at,
                expires: at + 3600,
                nonce: "01".repeat(16),
            },
        )
        .unwrap();
        let record = || Proof {
            publish: signed.clone(),
            matching: None,
            cancel: None,
        };
        let generation = current(&app, id, None).unwrap().generation;
        let row = inspect(&signed.id(), &record(), at).unwrap();
        let mut data = json!({"requests":[row]});
        assert!(hint(&app, id).is_none());
        data["requests"][0]["maker"] = json!("00".repeat(32));
        assert!(!eligible(&app, id, generation, &data, |_| panic!()).unwrap());
        data["requests"][0]["maker"] = json!(me);
        data["requests"][0]["btc_sats"] = json!(3001);
        assert!(eligible(&app, id, generation, &data, |_| Ok(record())).is_err());
        data["requests"][0]["btc_sats"] = json!(3000);
        let mut bad = record();
        bad.publish.slh.clear();
        assert!(eligible(&app, id, generation, &data, |_| Ok(bad)).is_err());
        assert!(!app.market_session.lock().sharing_enabled());
        assert!(eligible(&app, id, generation, &data, |_| Ok(record())).unwrap());
        assert_eq!(hint(&app, id), Some(at + 3600));
        assert!(app.lock_wallet("test"));
        assert!(!app.market_session.lock().sharing_enabled());
        let file = app.vault.lock().path_of(id).unwrap();
        app.open_wallet(id, Wallet::open(&file, pw, None).unwrap())
            .unwrap();
        assert!(eligible(&app, id, generation, &data, |_| panic!()).is_err());
        let next = current(&app, id, None).unwrap().generation;
        let mut matched = record();
        let mut accept = signed.action.clone();
        accept.kind = "match".into();
        accept.id = signed.id();
        accept.nonce = "02".repeat(16);
        matched.matching =
            Some(market::sign(&RecoveryPhrase::generate().unwrap(), accept).unwrap());
        data["requests"][0] = inspect(&signed.id(), &matched, now()).unwrap();
        assert_eq!(data["requests"][0]["state"], "matched");
        {
            let _busy = app.market_gate.lock();
            assert!(eligible(&app, id, next, &data, |_| panic!()).is_err());
        }
        assert!(eligible(&app, id, next, &data, |_| Ok(matched)).unwrap());
        assert!(app.market_session.lock().sharing_enabled());
        assert!(app.lock_wallet("test"));
    }
}
