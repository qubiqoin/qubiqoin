//! Desktop payment requests. The wallet's verified scan is the only source
//! of confirmations. A bounded look at the public pool supplies early hints.
use crate::app::{App, Session};
use crate::{amount, chain::parse_hash, view::address_of};
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use qubiqoin_core::address::Address;
use qubiqoin_core::tx::OutPoint;
use qubiqoin_core::{Hash32, Transaction, TxOut, emission::MAX_SUPPLY, now, params::MAX_TX_BYTES};
use qubiqoin_wallet_core::Wallet;
use qubiqoin_wallet_core::keys::Purpose;
use qubiqoin_wallet_core::state::Owner;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

// Keep the request with the encrypted wallet, separate from the editable
// address label. The reserved key cannot be a Bech32m address.
const PREFIX: &str = "qpay:v1:";
const LIFETIMES: [u64; 4] = [900, 3600, 86400, 604800];

pub(crate) fn reserved(w: &Wallet, address: &str) -> bool {
    w.state().labels.contains_key(&format!("{PREFIX}{address}"))
        || crate::plans::reserved(w, address)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    wallet: String,
    amount: String,
    label: String,
    lifetime: u64,
}

#[derive(Serialize, Deserialize)]
struct Invoice {
    id: String,
    address: String,
    amount: u64,
    label: String,
    created: u64,
    expires: u64,
}

// Even with percent encoding the resulting URI fits our 600-byte QR limit.
fn valid_label(label: &str) -> bool {
    label.len() <= 120
        && label.encode_utf16().count() <= 40
        && !label.chars().any(|c| {
            c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
}

pub(crate) fn issue(session: &mut Session, r: Request) -> Result<Value, String> {
    if session.id != r.wallet {
        return Err("Your active wallet changed. Check the request again.".into());
    }
    if !LIFETIMES.contains(&r.lifetime) || !valid_label(&r.label) {
        return Err("Choose an expiry and a short, single-line label.".into());
    }
    let w = &mut session.wallet;
    if r.amount.contains(',') {
        return Err("Use a decimal point and no digit separators.".into());
    }
    let amount = amount::parse(&r.amount).map_err(|e| e.to_string())?;
    let minimum = w.dust_threshold(1);
    if amount < minimum {
        return Err(format!(
            "The smallest request is {}.",
            amount::with_unit(minimum)
        ));
    }
    let id = hex::encode(rand::random::<[u8; 16]>());
    let label = r.label.trim().to_owned();
    let title = if label.is_empty() {
        format!("Q-Pay {}", &id[..8])
    } else {
        label.clone()
    };
    let address = w.new_address(Some(&title)).map_err(|e| match e {
        qubiqoin_wallet_core::WalletError::Refused(_) =>
            "Twenty consecutive addresses are unused. Receive a payment before issuing another address.".to_owned(),
        other => other.to_string(),
    })?.encode();
    let created = now();
    let key = format!("{PREFIX}{address}");
    let request = json!(Invoice {
        id,
        address,
        amount,
        label,
        created,
        expires: created + r.lifetime
    });
    w.set_label(&key, &request.to_string());
    w.save().map_err(|e| e.to_string())?;
    Ok(request)
}

pub(crate) fn snapshot(w: &Wallet) -> Value {
    // A restored label is data, never an authority on address ownership.
    let mut invoices = Vec::new();
    for key in &w.state().keys {
        if key.path.purpose != Purpose::Receive || !key.issued {
            continue;
        }
        let address = address_of(w.network(), &key.commitment);
        if let Some(raw) = w.state().labels.get(&format!("{PREFIX}{address}"))
            && let Ok(inv) = serde_json::from_str::<Invoice>(raw)
            && inv.address == address
            && inv.id.len() == 32
            && inv.id.bytes().all(|c| c.is_ascii_hexdigit())
            && (1..=MAX_SUPPLY).contains(&inv.amount)
            && valid_label(&inv.label)
            && LIFETIMES.contains(&inv.expires.saturating_sub(inv.created))
        {
            invoices.push(inv);
        }
    }
    invoices.reverse();
    // Include spent outputs. A later spend does not undo a payment. Join
    // these with current, confirmed, inbound history rows in the client.
    let mut outputs = Vec::new();
    for o in w.state().outputs.values() {
        if !o.reward
            && matches!(o.owner, Owner::Key(path) if path.purpose == Purpose::Receive)
            && let TxOut::Pay { commitment, value } = &o.output
        {
            outputs.push(json!({
                "id":hex::encode(o.outpoint.txid), "index":o.outpoint.index,
                "address":address_of(w.network(), commitment), "value":value,
            }));
        }
    }
    json!({"invoices":invoices,"outputs":outputs})
}

// Cache only public data. Never send receiving addresses to a node. Each
// look forgets dropped transactions and fetches at most eight new bodies.
#[derive(Default)]
pub(crate) struct Pool {
    seen: BTreeMap<Hash32, PoolTx>,
    tried: BTreeSet<Hash32>,
}

struct PoolTx {
    inputs: Vec<OutPoint>,
    outputs: Vec<(usize, Hash32, u64)>,
}

impl PoolTx {
    // A second installation can broadcast a spend without leaving an
    // outgoing history row in this one. Never count its change as a deposit.
    fn spends_ours(&self, owns: impl Fn(&OutPoint) -> bool) -> bool {
        self.inputs.iter().any(owns)
    }
}

impl Pool {
    fn scan(&mut self, pool: &Value, mut raw: impl FnMut(&str) -> Option<Value>) -> bool {
        let Some(txs) = pool["txs"].as_array() else {
            self.seen.clear();
            self.tried.clear();
            return false;
        };
        let mut ids = BTreeMap::new();
        for t in txs.iter().take(500) {
            if let Some(id) = t["txid"].as_str().and_then(parse_hash) {
                ids.insert(id, t["added"].as_u64().unwrap_or_default());
            }
        }
        self.seen.retain(|id, _| ids.contains_key(id));
        self.tried.retain(|id| ids.contains_key(id));
        let mut missing: Vec<_> = ids
            .iter()
            .filter(|(id, _)| !self.seen.contains_key(*id))
            .collect();
        // Failed or oversize responses must not starve other transactions.
        if missing.iter().all(|(id, _)| self.tried.contains(*id)) {
            self.tried.clear();
        }
        missing.sort_unstable_by_key(|(id, time)| {
            (self.tried.contains(*id), std::cmp::Reverse(*time))
        });
        let start = Instant::now();
        for (&id, _) in missing.into_iter().take(8) {
            if start.elapsed() > Duration::from_secs(2) {
                break;
            }
            self.tried.insert(id);
            let Some(v) = raw(&hex::encode(id)) else {
                continue;
            };
            let Some(bytes) = v["hex"]
                .as_str()
                .filter(|s| s.len() <= MAX_TX_BYTES * 2)
                .and_then(|s| hex::decode(s).ok())
            else {
                continue;
            };
            let Ok(tx) = Transaction::from_bytes(&bytes) else {
                continue;
            };
            if tx.txid() != id
                || tx.outputs.len() > qubiqoin_client::express::MAX_RECIPIENTS + 1
                || tx.inputs.len() > 512
            {
                continue;
            }
            let outputs = tx
                .outputs
                .into_iter()
                .enumerate()
                .filter_map(|(index, out)| match out {
                    TxOut::Pay { value, commitment } => Some((index, commitment, value)),
                    _ => None,
                })
                .collect();
            self.seen.insert(
                id,
                PoolTx {
                    inputs: tx.inputs,
                    outputs,
                },
            );
        }
        pool["count"].as_u64() == Some(self.seen.len() as u64) && self.seen.len() == txs.len()
    }
}

fn scan_active(app: &App) -> Result<Json<Value>, StatusCode> {
    let owner = app.active_id().ok_or(StatusCode::LOCKED)?;
    let mut cache = app.incoming.try_lock().ok_or(StatusCode::CONFLICT)?;
    let source = app.source().map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let pool = source
        .get_json("/v1/mempool")
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let complete = cache.scan(&pool, |id| source.get_json(&format!("/v1/rawtx/{id}")).ok());
    // No wallet lock is held over I/O. Re-check the account afterwards.
    let snapshot = app.snapshot.lock();
    let wallet = snapshot
        .as_ref()
        .filter(|w| w["id"] == owner)
        .ok_or(StatusCode::LOCKED)?;
    if cache.seen.is_empty() {
        return Ok(Json(
            json!({"wallet":owner,"outputs":[],"complete":complete}),
        ));
    }
    let addresses: BTreeSet<_> = wallet["receive"]["addresses"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| Address::decode_for(app.network, a["address"].as_str()?).ok())
        .map(|a| a.commitment)
        .collect();
    drop(snapshot);
    let mut outputs = Vec::new();
    let mut candidates = cache
        .seen
        .iter()
        .filter(|(_, tx)| {
            tx.outputs
                .iter()
                .any(|(_, commitment, _)| addresses.contains(commitment))
        })
        .peekable();
    if candidates.peek().is_some() {
        // Consult current ownership only for local matches, after all I/O.
        let guard = app
            .session
            .try_lock_for(Duration::from_millis(250))
            .ok_or(StatusCode::CONFLICT)?;
        let w = &guard
            .as_ref()
            .filter(|s| s.id == owner)
            .ok_or(StatusCode::LOCKED)?
            .wallet;
        for (id, tx) in candidates {
            if tx.spends_ours(|p| w.state().outputs.contains_key(p))
                || w.pending().iter().any(|p| p.txid == *id)
                || w.state().history.iter().any(|e| e.txid == *id)
            {
                continue;
            }
            for (index, commitment, value) in &tx.outputs {
                if addresses.contains(commitment) {
                    outputs.push(json!({
                        "id":hex::encode(id), "index":index, "value":value,
                        "address":address_of(app.network, commitment),
                    }));
                }
            }
        }
    }
    if app.active_id().as_deref() != Some(owner.as_str()) {
        return Err(StatusCode::LOCKED);
    }
    Ok(Json(
        json!({"wallet":owner,"outputs":outputs,"complete":complete}),
    ))
}

pub(crate) async fn pending(State(app): State<Arc<App>>) -> Result<Json<Value>, StatusCode> {
    tokio::task::spawn_blocking(move || scan_active(&app))
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use qubiqoin_core::tx::{TX_VERSION, Witness};

    #[test]
    fn invoice_labels_cannot_break_a_line_or_change_the_direction_of_the_text() {
        assert!(valid_label("A label for <Order 27>"));
        assert!(!valid_label("First\nSecond"));
        assert!(!valid_label("Price\u{202e}01"));
        assert!(!valid_label(&"a".repeat(41)));
    }

    #[test]
    fn pool_checks_identity_deduplicates_outputs_and_forgets_evictions() {
        let tx = Transaction {
            version: TX_VERSION,
            inputs: vec![OutPoint {
                txid: [8; 32],
                index: 0,
            }],
            outputs: vec![
                TxOut::Data { payload: vec![1] },
                TxOut::Pay {
                    commitment: [9; 32],
                    value: 100_000,
                },
            ],
            witnesses: vec![Witness {
                policy: vec![],
                branch: 0,
                preimage: None,
                auths: vec![],
            }],
        };
        let mut cache = Pool::default();
        let raw = json!({"hex":hex::encode(tx.to_bytes())});
        let id = hex::encode(tx.txid());
        let wrong = json!({"count":1,"txs":[{"txid":hex::encode([3;32])}]});
        assert!(!cache.scan(&wrong, |_| Some(raw.clone())));
        assert!(cache.seen.is_empty());
        let pool = json!({"count":1,"txs":[{"txid":id}]});
        assert!(cache.scan(&pool, |_| Some(raw.clone())));
        let entry = &cache.seen[&tx.txid()];
        assert_eq!(entry.outputs, vec![(1, [9; 32], 100_000)]);
        assert!(entry.spends_ours(|p| *p == tx.inputs[0]));
        assert!(!entry.spends_ours(|p| p.txid == [7; 32]));
        assert!(cache.scan(&pool, |_| panic!("a known tx was fetched again")));
        let duplicate = json!({"count":2,"txs":[{"txid":id},{"txid":id}]});
        assert!(!cache.scan(&duplicate, |_| unreachable!()));
        assert_eq!(cache.seen.len(), 1);
        assert!(cache.scan(&json!({"count":0,"txs":[]}), |_| unreachable!()));
        assert!(cache.seen.is_empty());

        // A full-size Q-Split plus change must still be observable, even
        // when our payment is its final output.
        let mut bulk = tx;
        bulk.outputs = vec![
            TxOut::Pay {
                commitment: [9; 32],
                value: 100_000
            };
            qubiqoin_client::express::MAX_RECIPIENTS + 1
        ];
        let pool = json!({"count":1,"txs":[{"txid":hex::encode(bulk.txid())}]});
        assert!(cache.scan(&pool, |_| Some(json!({"hex":hex::encode(bulk.to_bytes())}))));
        assert_eq!(cache.seen[&bulk.txid()].outputs.len(), 1001);
    }

    #[test]
    fn partial_pool_checks_are_bounded_and_malformed_ids_never_become_paths() {
        let mut txs: Vec<_> = (0u8..25)
            .map(|i| json!({"txid":hex::encode([i;32]),"added":i}))
            .collect();
        txs.push(json!({"txid":"../bad","added":26}));
        let mut calls = Vec::new();
        let mut pool = Pool::default();
        let response = json!({"count":26,"txs":txs});
        let complete = pool.scan(&response, |id| {
            calls.push(id.to_owned());
            None
        });
        assert!(!complete);
        assert_eq!(calls.len(), 8);
        assert_eq!(calls[0], hex::encode([24; 32]));
        assert!(!pool.scan(&response, |id| {
            assert!(!calls.iter().any(|first| first == id));
            None
        }));
    }
}
