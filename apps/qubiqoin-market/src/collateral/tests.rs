//! Synthetic ownership signatures, observations and a temporary journal.
//! These tests never create deposits, start a chain observer or use a wallet.
use super::{Evidence, Journal, Locked, Observations, Proof, Terms, authenticate, now};
use ::bitcoin::secp256k1::{Message, Secp256k1, SecretKey};
use qubiqoin_crypto::pqdual::{SEED_LEN, SecretBundle};
use qubiqoin_wallet_core::{
    locked_quote::{HOLD, Intent},
    market::{LIFETIME, SKEW},
};
use std::{
    fs,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

const T: u64 = 1_800_000_000;

fn order(side: &str, owner: String, at: u64) -> Terms {
    Terms {
        side: side.into(),
        owner,
        txid: if side == "sell" { "34" } else { "ab" }.repeat(32),
        vout: 2,
        qbq_qubits: 10_000_000,
        btc_sats: 52_000,
        created: at,
        expires: at + 3600,
        unlock: at + if side == "sell" { HOLD + 300 } else { 3601 },
    }
}
fn intent(terms: Terms, kind: &str, at: u64, counter: String) -> Intent {
    Intent {
        version: 2,
        terms,
        kind: kind.into(),
        at,
        counter,
    }
}
fn ask_proof(kind: &str, at: u64) -> Proof {
    let secret = SecretBundle::from_seed(&[19; SEED_LEN]);
    let owner = hex::encode(secret.public().key_id());
    let intent = intent(order("sell", owner, T), kind, at, String::new());
    let signature = secret.sign_auth(&intent.digest()).unwrap();
    Proof {
        key: hex::encode(secret.public().to_bytes()),
        signature: format!(
            "{}{}",
            hex::encode(&signature.ml_sig[..]),
            hex::encode(&signature.slh_sig[..])
        ),
        intent,
    }
}
fn ask() -> Proof {
    static ASK: OnceLock<Proof> = OnceLock::new();
    ASK.get_or_init(|| ask_proof("list", T)).clone()
}
fn bid_proof(intent: Intent) -> Proof {
    let secret = SecretKey::from_slice(&[23; 32]).unwrap();
    let secp = Secp256k1::new();
    let signature = secp.sign_ecdsa(&Message::from_digest(intent.digest()), &secret);
    Proof {
        key: secret.public_key(&secp).to_string(),
        signature: hex::encode(signature.serialize_compact()),
        intent,
    }
}
fn bid(at: u64) -> Proof {
    let owner = SecretKey::from_slice(&[23; 32])
        .unwrap()
        .public_key(&Secp256k1::new());
    bid_proof(intent(
        order("buy", owner.to_string(), at),
        "list",
        at,
        String::new(),
    ))
}
fn follow(listed: &Proof, kind: &str, at: u64, counter: String) -> Proof {
    bid_proof(intent(listed.intent.terms.clone(), kind, at, counter))
}
type Seen = (Terms, Instant, u64, Evidence);
fn seen(p: &Proof, t: u64) -> Seen {
    let o = p.intent.terms.clone();
    let ev = Evidence {
        tip: "ac".repeat(32),
        height: 100,
        confirmations: 6,
        mtp: t - 60,
    };
    (o, Instant::now(), t, ev)
}
fn list(j: &mut Journal, p: &Proof) {
    let t = p.intent.at;
    authenticate(p).unwrap();
    j.commit(p.clone(), t, &[seen(p, t)]).unwrap();
}

#[test]
fn signatures_bind_actions_owners_amounts_and_outpoints() {
    for signed in [ask(), bid(T)] {
        authenticate(&signed).unwrap();
        for case in 0..11 {
            let mut p = signed.clone();
            let o = &mut p.intent.terms;
            match case {
                0 => o.qbq_qubits += 1,
                1 => o.btc_sats += 1,
                2 => o.owner = "24".repeat(o.owner.len() / 2),
                3 => o.side = if o.side == "sell" { "buy" } else { "sell" }.into(),
                4 => o.txid = "bc".repeat(32),
                5 => o.vout += 1,
                6 => o.expires -= 1,
                7 => o.unlock += 1,
                8 => p.key = "00".repeat(p.key.len() / 2),
                9 => p.intent.kind = "cancel".into(),
                _ => p.signature = "00".repeat(p.signature.len() / 2),
            }
            assert!(authenticate(&p).is_err(), "mutation {case}");
        }
    }
    // A valid signature cannot authorize another compressed public key.
    let mut p = bid(T);
    let different = SecretKey::from_slice(&[24; 32])
        .unwrap()
        .public_key(&Secp256k1::new());
    p.intent.terms.owner = different.to_string();
    let mut wrong = bid_proof(p.intent);
    wrong.key = different.to_string();
    assert!(authenticate(&wrong).is_err());
    let counter = ask().intent.terms.id();
    let mut reserve = follow(&bid(T), "reserve", T, counter);
    authenticate(&reserve).unwrap();
    reserve.intent.counter = "cd".repeat(32);
    assert!(authenticate(&reserve).is_err());
}

#[test]
fn locked_until_after_expiry_and_full_holding_period_at_admission() {
    let mut sale = ask().intent;
    sale.terms.unlock = T + HOLD;
    sale.validate(T).unwrap();
    assert!(sale.validate(T + 1).is_err());
    sale.terms.unlock -= 1;
    assert!(sale.terms.validate().is_err());
    let mut b = bid(T).intent;
    b.terms.unlock = b.terms.expires;
    assert!(b.validate(T).is_err());
    b.terms.expires = T + LIFETIME;
    b.terms.unlock = b.terms.expires + 2;
    b.validate(T + SKEW).unwrap();
    assert!(b.validate(T + SKEW + 1).is_err());
    b.terms.expires += 1;
    assert!(b.validate(T).is_err());
    let p = bid(T);
    let end = p.intent.terms.expires;
    let mut f = follow(&p, "cancel", end - 1, String::new());
    f.intent.validate(end - 1).unwrap();
    assert!(f.intent.validate(end).is_err());
    f.intent.at = end;
    assert!(f.intent.validate(end - 1).is_err());
}

#[test]
fn commit_requires_current_evidence_for_each_exact_output() {
    let root = tempfile::tempdir().unwrap();
    let mut j = Journal::open(root.path()).unwrap();
    let p = bid(T);
    let path = root.path().join("locked-v2/orders");
    let initial = fs::read(&path).unwrap();
    assert!(j.preflight(&p, T - 1).is_err());
    assert!(j.commit(p.clone(), T, &[]).is_err());
    for case in 0..9 {
        let mut check = seen(&p, T);
        match case {
            0 => check.3.confirmations = 5,
            1 => check.3.height = 5,
            2 => check.3.tip = "00".repeat(32),
            3 => check.3.mtp = T - 7201,
            4 => check.3.mtp = p.intent.terms.expires,
            5 => check.2 = T + 1,
            6 => check.2 = T - 21,
            7 => check.1 -= Duration::from_secs(21),
            _ => check.0.vout += 1,
        }
        assert!(j.commit(p.clone(), T, &[check]).is_err(), "evidence {case}");
    }
    assert!(j.active(T).is_empty());
    assert_eq!(fs::read(path).unwrap(), initial);
    list(&mut j, &p);
    assert!(j.active(T - 1).is_empty());
    assert_eq!(j.active(p.intent.terms.expires - 1).len(), 1);
    assert!(j.active(p.intent.terms.expires).is_empty());
    assert!(j.preflight(&p, T).is_err());
    let mut changed = p.intent.clone();
    changed.terms.qbq_qubits += 1;
    let repriced = bid_proof(changed);
    authenticate(&repriced).unwrap();
    assert!(j.preflight(&repriced, T).is_err());
    let missing = follow(&p, "reserve", T, "09".repeat(32));
    assert!(j.preflight(&missing, T).is_err());
    assert!(
        j.preflight(&follow(&repriced, "cancel", T, String::new()), T)
            .is_err()
    );
}

#[test]
fn recovery_only_exposes_qbq_outpoints_until_one_day_after_maturity() {
    let root = tempfile::tempdir().unwrap();
    let mut j = Journal::open(root.path()).unwrap();
    let a = ask();
    let o = &a.intent.terms;
    let expected = |at: u64, visible: bool| {
        let mut outputs = vec![];
        if visible {
            outputs.push(serde_json::json!({"txid":o.txid,"vout":o.vout,"unlock":o.unlock}));
        }
        Some(serde_json::json!({"network":"mainnet","version":2,"time":at,"outputs":outputs}))
    };
    list(&mut j, &bid(T));
    assert_eq!(j.recovery(T), expected(T, false));
    list(&mut j, &a);
    assert_eq!(j.recovery(T - 1), expected(T - 1, false));
    assert_eq!(j.recovery(T), expected(T, true));
    assert_eq!(j.recovery(o.expires), expected(o.expires, true));
    let cancel = ask_proof("cancel", T + 1);
    authenticate(&cancel).unwrap();
    j.commit(cancel, T + 1, &[]).unwrap();
    drop(j);
    let j = Journal::open(root.path()).unwrap();
    let path = root.path().join("locked-v2/orders");
    let before = fs::read(&path).unwrap();
    assert!(j.status(&o.id(), o.expires + 86_400).is_none());
    for at in [T + 2, o.expires + 86_400, o.unlock, o.unlock + 86_400] {
        assert_eq!(j.recovery(at), expected(at, true));
    }
    let after = o.unlock + 86_401;
    assert_eq!(j.recovery(after), expected(after, false));
    assert_eq!(before, fs::read(path).unwrap());
}

#[tokio::test]
async fn recovery_uses_the_status_read_limits_without_observers() {
    use crate::{Book, HeaderMap, Limits, Relay, Semaphore, State, StatusCode, locked_recovery};
    use std::sync::Arc;
    let root = tempfile::tempdir().unwrap();
    let relay = Arc::new(Relay {
        fx: None,
        book: Mutex::new(Book::load(root.path(), now()).unwrap()),
        locked: Arc::new(Locked {
            source: None,
            journal: Mutex::new(Journal::open(root.path()).unwrap()),
            seen: Mutex::new(Observations::default()),
            writer: Mutex::new(()),
        }),
        limits: Mutex::new(Limits::new()),
        verify: Arc::new(Semaphore::new(1)),
        reads: Arc::new(Semaphore::new(1)),
    });
    let get = || locked_recovery(State(relay.clone()), HeaderMap::new());
    let first = get().await;
    assert_eq!(first.status(), StatusCode::OK);
    assert_eq!(relay.limits.lock().unwrap().total, 2);
    let raw = axum::body::to_bytes(first.into_body(), 512).await.unwrap();
    let body: serde_json::Value = serde_json::from_slice(&raw).unwrap();
    assert_eq!(body["outputs"], serde_json::json!([]));
    let permit = relay.reads.try_acquire().unwrap();
    assert_eq!(get().await.status(), StatusCode::TOO_MANY_REQUESTS);
    drop(permit);
    relay.limits.lock().unwrap().total = 16_000;
    assert_eq!(get().await.status(), StatusCode::TOO_MANY_REQUESTS);
}

#[test]
fn reservation_is_exclusive_atomic_and_verified_after_restart() {
    let root = tempfile::tempdir().unwrap();
    let mut j = Journal::open(root.path()).unwrap();
    std::thread::scope(|s| {
        s.spawn(|| assert!(Journal::open(root.path()).is_err()))
            .join()
            .unwrap()
    });
    let a = ask();
    let b = bid(T);
    list(&mut j, &a);
    list(&mut j, &b);
    let mut wrong = b.intent.clone();
    wrong.terms.vout += 1;
    wrong.terms.btc_sats += 1;
    let different = bid_proof(wrong);
    list(&mut j, &different);
    let ask_id = a.intent.terms.id();
    let bad = follow(&different, "reserve", T, ask_id.clone());
    authenticate(&bad).unwrap();
    assert!(j.preflight(&bad, T).is_err());
    let reserve = follow(&b, "reserve", T + 1, ask_id);
    authenticate(&reserve).unwrap();
    let (own, counter) = j.preflight(&reserve, T + 1).unwrap();
    assert_eq!(own, b.intent.terms);
    assert_eq!(counter.as_ref(), Some(&a.intent.terms));
    for observations in [
        vec![],
        vec![seen(&b, T)],
        vec![seen(&b, T), seen(&b, T)],
        vec![seen(&a, T), seen(&b, T)],
    ] {
        assert!(j.commit(reserve.clone(), T + 1, &observations).is_err());
        assert_eq!(j.active(T + 1).len(), 3);
    }
    j.commit(reserve.clone(), T + 1, &[seen(&b, T), seen(&a, T)])
        .unwrap();
    assert!(j.contains(&reserve));
    assert_eq!(j.active(T + 1), vec![different.intent.terms.clone()]);
    drop(j);
    let j = Journal::open(root.path()).unwrap();
    assert!(j.contains(&reserve));
    assert_eq!(j.active(T + 1), vec![different.intent.terms]);
    let o = &a.intent.terms;
    assert_eq!(
        j.recovery(T + 1).unwrap()["outputs"],
        serde_json::json!([{"txid":o.txid,"vout":o.vout,"unlock":o.unlock}])
    );
    for p in [&a, &b, &reserve] {
        assert!(j.preflight(p, T + 1).is_err());
    }
    assert!(
        j.preflight(&follow(&b, "cancel", T + 1, String::new()), T + 1)
            .is_err()
    );
}

#[test]
fn index_drops_quotes_on_unknown_or_stale_chain_observations() {
    let root = tempfile::tempdir().unwrap();
    let t = now();
    let p = bid(t);
    let mut j = Journal::open(root.path()).unwrap();
    list(&mut j, &p);
    let relay = Locked {
        source: None,
        journal: Mutex::new(j),
        seen: Mutex::new(Observations::default()),
        writer: Mutex::new(()),
    };
    let id = p.intent.terms.id();
    let stamp = Instant::now();
    let stale = stamp - Duration::from_secs(super::MAX_AGE + 1);
    {
        let mut s = relay.seen.lock().unwrap();
        s.health = Some((stamp, t, true, true));
        s.rows.insert(id.clone(), (stamp, t, seen(&p, t).3));
    }
    let live = relay.index();
    assert_eq!(live["quotes"][0]["id"], id);
    assert_eq!(live["quotes"][0]["confirmations"], 6);
    assert_eq!(live["settlement"], false);
    for case in 0..7 {
        {
            let mut s = relay.seen.lock().unwrap();
            s.health = Some((stamp, t, true, true));
            s.rows.insert(id.clone(), (stamp, t, seen(&p, t).3));
            match case {
                0 => s.health = None,
                1 => s.health = Some((stamp, t, true, false)),
                2 => s.health = Some((stamp, t, false, true)),
                3 => s.health = Some((stale, t, true, true)),
                4 => s.rows.get_mut(&id).unwrap().0 = stale,
                5 => s.rows.get_mut(&id).unwrap().2.confirmations = 5,
                _ => s.rows.clear(),
            }
        }
        assert_eq!(
            relay.index()["quotes"],
            serde_json::json!([]),
            "case {case}"
        );
    }
}

#[test]
fn offline_cancellation_survives_restart_and_rejects_forgery() {
    let root = tempfile::tempdir().unwrap();
    let t = now();
    let p = bid(t);
    let mut j = Journal::open(root.path()).unwrap();
    list(&mut j, &p);
    // Build a relay without an observer even if the caller has market
    // environment variables. No network call may authorize a cancellation.
    let relay = Locked {
        source: None,
        journal: Mutex::new(j),
        seen: Mutex::new(Observations::default()),
        writer: Mutex::new(()),
    };
    let cancel = follow(&p, "cancel", t, String::new());
    let mut forged = cancel.clone();
    forged.signature = p.signature.clone();
    assert!(relay.submit(forged).is_err());
    assert_eq!(relay.journal.lock().unwrap().active(t).len(), 1);
    assert_eq!(relay.index()["quotes"], serde_json::json!([]));
    {
        let mut s = relay.seen.lock().unwrap();
        s.health = Some((Instant::now(), t, true, true));
    }
    assert_eq!(relay.index()["quotes"], serde_json::json!([]));
    let receipt = relay.submit(cancel.clone()).unwrap();
    assert_eq!(receipt["settlement"], false);
    assert_eq!(receipt, relay.submit(cancel.clone()).unwrap());
    drop(relay);
    let j = Journal::open(root.path()).unwrap();
    assert!(j.active(t).is_empty());
    assert!(j.contains(&cancel));
    assert!(j.preflight(&p, t).is_err());
}

#[test]
fn external_disk_change_is_fatal_and_a_checksum_is_not_an_owner_signature() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("locked-v2/orders");
    let mut j = Journal::open(root.path()).unwrap();
    let p = bid(T);
    list(&mut j, &p);
    let bytes = fs::read(&path).unwrap();
    fs::write(&path, &bytes[..bytes.len() - 1]).unwrap();
    let cancel = follow(&p, "cancel", T, String::new());
    assert!(j.commit(cancel.clone(), T, &[]).is_err());
    assert!(j.active(T).is_empty());
    assert!(j.recovery(T).is_none());
    assert!(!j.contains(&cancel));
    drop(j);
    assert!(Journal::open(root.path()).is_err());
    let mut forged: serde_json::Value = serde_json::from_slice(&bytes[32..]).unwrap();
    forged[0]["listing"]["intent"]["terms"]["btc_sats"] = serde_json::json!(56789);
    let payload = serde_json::to_vec(&forged).unwrap();
    let mut data =
        qubiqoin_crypto::hash::tagged_parts("Qubiqoin/locked-quote/v2/journal", &[&payload])
            .to_vec();
    data.extend(payload);
    fs::write(&path, data).unwrap();
    assert!(Journal::open(root.path()).is_err());
}
