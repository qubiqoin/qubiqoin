//! What the page is given about an open wallet: plain JSON built from the
//! wallet's own verified state. Nothing here holds a key or a phrase.
//!
//! Amounts are integers in qubit. Text that names something from the chain
//! (a Q-ID name, an address) is data; the page renders it as text.

use crate::amount;
use qubiqoin_core::address::Address;
use qubiqoin_core::tx::TxOut;
use qubiqoin_core::{Hash32, Network};
use qubiqoin_wallet_core::guard::{Severity, Warning};
use qubiqoin_wallet_core::keys::Purpose;
use qubiqoin_wallet_core::qid::NameState;
use qubiqoin_wallet_core::state::{HistoryEntry, HistoryKind, Owner, PendingStatus, PendingTx};
use qubiqoin_wallet_core::{Balance, Wallet};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub fn address_of(network: Network, commitment: &Hash32) -> String {
    Address::new(network, *commitment).encode()
}

pub fn balance_json(b: &Balance, spendable: u64) -> Value {
    json!({
        "available": b.available,
        "immature": b.immature,
        "unconfirmed": b.unconfirmed,
        "unconfirmed_untrusted": b.unconfirmed_untrusted,
        "spendable": spendable,
        "eligible_change": spendable.saturating_sub(b.available),
        "names": b.names,
        "contracts": b.locked_in_contracts,
        "watched": b.watched,
        "total": b.total(),
    })
}

fn severity_word(s: Severity) -> &'static str {
    match s {
        Severity::Info => "info",
        Severity::Caution => "caution",
        Severity::Danger => "danger",
    }
}

/// A warning of the Transaction Guard as the page shows it: a code, how
/// serious it is, a short title and one or two plain sentences.
pub fn warning_json(w: &Warning) -> Value {
    let (code, title, text): (&str, &str, String) = match w {
        Warning::NetworkMismatch { expected, found } => (
            "network_mismatch",
            "Address of another network",
            format!(
                "This is an address of {}, but this wallet is on {}. Coins sent to it here would not reach who you mean.",
                found.as_str(),
                expected.as_str()
            ),
        ),
        Warning::OwnAddress => (
            "own_address",
            "This is your own address",
            "The recipient is an address of this wallet. You would pay a fee to move coins to yourself.".into(),
        ),
        Warning::NeverSeenBefore => (
            "new_recipient",
            "New recipient",
            "This wallet has never paid this address and it is not in your address book. Compare the whole address with what the recipient gave you.".into(),
        ),
        Warning::AddressPoisoning {
            resembles,
            common_prefix,
            common_suffix,
        } => (
            "look_alike",
            "Looks like an address you know, but is not it",
            format!(
                "The first {common_prefix} and last {common_suffix} characters match {resembles}, an address you paid or saved before, but the middle differs. This is how address-poisoning scams work. Do not send unless you are certain."
            ),
        ),
        Warning::WholeBalance => (
            "whole_balance",
            "This uses your whole balance",
            "The payment and its fee take everything this wallet can spend now.".into(),
        ),
        Warning::HighFee {
            fee,
            amount: sent,
            share_ppm,
        } => (
            "high_fee",
            "The fee is large for this amount",
            format!(
                "The fee of {} is {} of the {} you send.",
                amount::with_unit(*fee),
                percent(*share_ppm),
                amount::with_unit(*sent)
            ),
        ),
        Warning::NameNotActive => (
            "name_not_active",
            "The name is not registered",
            "This name has no live record, so it resolves to no address.".into(),
        ),
        Warning::NameInGrace { expiry } => (
            "name_in_grace",
            "The name has expired",
            format!(
                "The name expired at height {expiry} and is in its grace period: only its last owner can renew it. Ask the recipient for an address."
            ),
        ),
        Warning::NameExpiringSoon { expiry, blocks_left } => (
            "name_expiring",
            "The name expires soon",
            format!("The name expires at height {expiry}, in {blocks_left} blocks."),
        ),
        Warning::NameOwnerChangedRecently { height } => (
            "name_owner_changed",
            "The name changed owner recently",
            format!(
                "The name went to a new owner at height {height}. If you expected the old owner, do not send."
            ),
        ),
        Warning::NameTargetChangedRecently { height } => (
            "name_target_changed",
            "The name points to a new address",
            format!("The address this name resolves to was changed at height {height}."),
        ),
        Warning::NameConfusable { with } => (
            "name_confusable",
            "Easily confused with a name you paid before",
            format!(
                "This name looks like {with}.q, which this wallet paid before, but it is a different name. Check every character."
            ),
        ),
        Warning::NameHistoryUnknown => (
            "name_history_unknown",
            "Recent changes of the name could not be checked",
            "The node the wallet reads from keeps no name history (that needs an archive DNA), so a recent change of owner or address would not be noticed here.".into(),
        ),
    };
    json!({
        "code": code,
        "severity": severity_word(w.severity()),
        "title": title,
        "text": text,
    })
}

/// Parts per million as a percentage in words.
fn percent(ppm: u64) -> String {
    if ppm == u64::MAX {
        return "more than the whole amount".into();
    }
    let whole = ppm / 10_000;
    let frac = (ppm % 10_000) / 100;
    if whole >= 100 {
        format!("{whole} %")
    } else {
        format!("{whole}.{frac:02} %")
    }
}

/// The most serious level among warnings, as a word (`none` when empty).
pub fn worst_word(warnings: &[Warning]) -> &'static str {
    warnings
        .iter()
        .map(Warning::severity)
        .max()
        .map_or("none", severity_word)
}

/// A confirmed transaction that a reorganisation took out of the chain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReorgNote {
    pub height: u64,
    pub kind: HistoryKind,
    pub amount: u64,
}

fn kind_word(k: HistoryKind) -> &'static str {
    match k {
        HistoryKind::Received => "received",
        HistoryKind::Sent => "sent",
        HistoryKind::Internal => "internal",
        HistoryKind::Mined => "mined",
        HistoryKind::Name => "name",
        HistoryKind::Contract => "contract",
    }
}

/// What the history needs from the wallet.
pub struct HistoryInput<'a> {
    pub network: Network,
    pub history: &'a [HistoryEntry],
    pub pending: &'a [PendingTx],
    /// Height of the block the next transaction would be in.
    pub next_height: u64,
    pub maturity: u64,
    pub reorged: &'a BTreeMap<String, ReorgNote>,
    pub own: &'a dyn Fn(&Hash32) -> bool,
}

/// The rows of the History tab, newest first: transactions that are not in
/// a block yet (pending, replaced, conflicted, taken out by a
/// reorganisation), then confirmed ones and mining payouts.
pub fn history_rows(i: &HistoryInput) -> Vec<Value> {
    let mut rows = Vec::new();
    let mut shown: Vec<String> = Vec::new();
    for p in i.pending.iter().rev() {
        let id = hex::encode(p.txid);
        let (state, note) = match p.status {
            PendingStatus::Confirmed { .. } => continue,
            PendingStatus::Broadcast => match i.reorged.get(&id) {
                Some(n) => (
                    "reorged",
                    format!(
                        "It was in block {}, which a reorganisation of the chain replaced. It is waiting to be confirmed again.",
                        n.height
                    ),
                ),
                None => (
                    "pending",
                    "Handed to the network; not in a block yet.".to_string(),
                ),
            },
            PendingStatus::Replaced { by } => (
                "replaced",
                format!(
                    "Replaced by a transaction of this wallet that pays a higher fee ({}).",
                    hex::encode(by)
                ),
            ),
            PendingStatus::Conflicted { height } => (
                "conflicted",
                format!(
                    "A different transaction that spends the same coins was confirmed in block {height}. This one can never confirm."
                ),
            ),
        };
        let mut to_others = 0u64;
        let mut recipients = Vec::new();
        let mut name_tx = false;
        for out in &p.tx.outputs {
            name_tx |= matches!(out, TxOut::Name { .. } | TxOut::NameCommit { .. });
            if let Some(c) = out.commitment()
                && !(i.own)(c)
            {
                to_others = to_others.saturating_add(out.value());
                recipients.push(address_of(i.network, c));
            }
        }
        let kind = if name_tx {
            "name"
        } else if to_others == 0 {
            "internal"
        } else {
            "sent"
        };
        shown.push(id.clone());
        rows.push(json!({
            "id": id,
            "state": state,
            "note": note,
            "kind": kind,
            "amount": to_others,
            "direction": "out",
            "fee": p.fee,
            "height": Value::Null,
            "time": Value::Null,
            "confirmations": 0,
            "recipients": recipients,
            "size": p.tx.size(),
            "inputs": p.tx.inputs.len(),
            "outputs": p.tx.outputs.len(),
        }));
    }
    // What a reorganisation removed and no pending transaction brings back.
    for (id, n) in i.reorged {
        if shown.contains(id) || i.history.iter().any(|e| &hex::encode(e.txid) == id) {
            continue;
        }
        rows.push(json!({
            "id": id,
            "state": "reorged",
            "note": format!(
                "It was in block {}, which a reorganisation of the chain replaced. It is not in the chain now.",
                n.height
            ),
            "kind": kind_word(n.kind),
            "amount": n.amount,
            "direction": if matches!(n.kind, HistoryKind::Received | HistoryKind::Mined) { "in" } else { "out" },
            "fee": Value::Null,
            "height": Value::Null,
            "time": Value::Null,
            "confirmations": 0,
            "recipients": [],
        }));
    }
    let mut confirmed: Vec<&HistoryEntry> = i.history.iter().collect();
    confirmed.sort_by(|a, b| b.height.cmp(&a.height).then(b.txid.cmp(&a.txid)));
    for e in confirmed {
        let confirmations = i.next_height.saturating_sub(e.height);
        let fee = e.fee.unwrap_or(0);
        let (direction, value) = match e.kind {
            HistoryKind::Received | HistoryKind::Mined => ("in", e.received),
            HistoryKind::Internal => ("out", 0),
            _ if e.spent >= e.received => (
                "out",
                e.spent.saturating_sub(e.received).saturating_sub(fee),
            ),
            _ => ("in", e.received - e.spent),
        };
        let spendable_at = e.height.saturating_add(i.maturity);
        let (state, note) = if e.kind == HistoryKind::Mined {
            if i.next_height >= spendable_at {
                (
                    "spendable",
                    format!(
                        "Mining payout of block {}. Mature: it can be spent.",
                        e.height
                    ),
                )
            } else {
                (
                    "immature",
                    format!(
                        "Mining payout of block {}. Immature: it can be spent from height {spendable_at} ({} more blocks).",
                        e.height,
                        spendable_at - i.next_height
                    ),
                )
            }
        } else {
            (
                "confirmed",
                format!("In block {} ({confirmations} confirmations).", e.height),
            )
        };
        rows.push(json!({
            "id": hex::encode(e.txid),
            "state": state,
            "note": note,
            "kind": kind_word(e.kind),
            "amount": value,
            "direction": direction,
            "fee": e.fee,
            "height": e.height,
            "time": e.time,
            "confirmations": confirmations,
            "recipients": e.recipients,
            "spendable_at": if e.kind == HistoryKind::Mined { json!(spendable_at) } else { Value::Null },
        }));
    }
    rows
}

fn name_state_word(s: NameState) -> &'static str {
    match s {
        NameState::Active => "active",
        NameState::Grace => "grace",
        NameState::Expired => "expired",
        NameState::Unknown => "unknown",
    }
}

/// Everything the page shows about the open wallet.
pub fn snapshot(w: &Wallet, reorged: &BTreeMap<String, ReorgNote>) -> Value {
    let network = w.network();
    let params = w.params().clone();
    let next = w.next_height();
    let state = w.state();
    let own = |c: &Hash32| w.owner_of(c).is_some();
    let rows = history_rows(&HistoryInput {
        network,
        history: &state.history,
        pending: w.pending(),
        next_height: next,
        maturity: params.reward_maturity,
        reorged,
        own: &own,
    });
    let addresses = w.addresses();
    let held = w.address_balances();
    let held_at = |address: &str| {
        Address::decode_for(network, address)
            .ok()
            .and_then(|a| held.get(&a.commitment).copied())
            .unwrap_or_default()
    };
    let receive: Vec<Value> = addresses
        .iter()
        .filter(|a| a.path.purpose == Purpose::Receive && a.issued)
        .map(|a| {
            let b = held_at(&a.address);
            json!({
                "address": a.address,
                "label": a.label,
                "used": a.used,
                "index": a.path.index,
                "confirmed": b.confirmed,
                "pending": b.unconfirmed,
            })
        })
        .collect();
    let address_info = |c: &Hash32| {
        let address = address_of(network, c);
        let info = addresses.iter().find(|a| a.address == address);
        let kind = match info.map(|a| a.path.purpose) {
            Some(Purpose::Receive) => "receive",
            Some(Purpose::Change) => "change",
            Some(Purpose::Mining) => "mining",
            _ => "other",
        };
        (
            address,
            info.and_then(|a| a.label.clone()),
            kind,
            info.map(|a| a.path.index),
        )
    };
    let current = addresses
        .iter()
        .filter(|a| {
            a.path.purpose == Purpose::Receive
                && a.issued
                && !a.used
                && !crate::incoming::reserved(w, &a.address)
        })
        .max_by_key(|a| a.path.index)
        .map(|a| a.address.clone());
    let mining_address = addresses
        .iter()
        .filter(|a| a.path.purpose == Purpose::Mining && a.issued)
        .max_by_key(|a| a.path.index)
        .map(|a| a.address.clone());

    // Mining rewards by stage, from the wallet's own outputs.
    let mut immature = Vec::new();
    let mut immature_total = 0u64;
    let mut mined_spendable = 0u64;
    for o in w.unspent_outputs() {
        if !o.reward || !matches!(o.owner, Owner::Key(_)) {
            continue;
        }
        let at = o.height.saturating_add(params.reward_maturity);
        if next >= at {
            mined_spendable = mined_spendable.saturating_add(o.output.value());
        } else {
            immature_total = immature_total.saturating_add(o.output.value());
            immature.push(json!({
                "height": o.height,
                "value": o.output.value(),
                "spendable_at": at,
            }));
        }
    }
    immature.sort_by_key(|v| v["spendable_at"].as_u64());
    let mined_total: u64 = state
        .history
        .iter()
        .filter(|e| e.kind == HistoryKind::Mined)
        .map(|e| e.received)
        .sum();
    let payouts = state
        .history
        .iter()
        .filter(|e| e.kind == HistoryKind::Mined)
        .count();

    let names: Vec<Value> = w
        .names()
        .iter()
        .map(|n| {
            json!({
                "name": n.name,
                "state": name_state_word(n.state),
                "owner": address_of(network, &n.owner),
                "target": address_of(network, &n.target),
                "points_to_this_wallet": own(&n.target),
                "registered": n.registered,
                "expiry": n.expiry,
                "grace_until": n.expiry.map(|e| e.saturating_add(params.qid_grace)),
                "blocks_left": n.expiry.map(|e| e.saturating_sub(next)),
                "verified": n.verified,
                "value": n.value,
            })
        })
        .collect();
    let commits: Vec<Value> = w
        .open_commits()
        .iter()
        .map(|c| {
            json!({
                "name": c.name,
                "confirmed_height": c.confirmed_height,
                "register_from": c.register_from,
                "register_until": c.register_until,
            })
        })
        .collect();
    // Coins a payment can spend: confirmed ones, then the change of the
    // wallet's own unconfirmed transactions (spendable unless the chain of
    // them is as long as the nodes relay).
    let spendable_change: Vec<_> = w
        .spendable_unconfirmed_change()
        .iter()
        .map(|c| c.coin.outpoint)
        .collect();
    let coin_json =
        |o: &qubiqoin_wallet_core::state::OwnedOutput, confirmed: bool, depth: usize| {
            let (address, label, kind, index) = o
                .output
                .commitment()
                .map(address_info)
                .unwrap_or_else(|| (String::new(), None, "other", None));
            json!({
                "outpoint": crate::chain::format_outpoint(&o.outpoint),
                "value": o.output.value(),
                "height": if confirmed { Some(o.height) } else { None },
                "reward": o.reward,
                "address": address,
                "label": label,
                "kind": kind,
                "index": index,
                "confirmed": confirmed,
                "depth": depth,
                "spendable": confirmed || spendable_change.contains(&o.outpoint),
            })
        };
    let mut coins: Vec<Value> = w
        .spendable_coins()
        .iter()
        .map(|o| coin_json(o, true, 0))
        .collect();
    coins.sort_by(|a, b| b["value"].as_u64().cmp(&a["value"].as_u64()));
    let mut change: Vec<Value> = w
        .unconfirmed_change()
        .iter()
        .map(|c| coin_json(&c.coin, false, c.depth))
        .collect();
    change.sort_by(|a, b| b["value"].as_u64().cmp(&a["value"].as_u64()));
    coins.extend(change);
    let warnings: Vec<&str> = w
        .warnings()
        .iter()
        .map(|x| match x {
            qubiqoin_wallet_core::wallet::WalletWarning::WatchRangeLow { .. } => "watch_range_low",
            qubiqoin_wallet_core::wallet::WalletWarning::WeakFileProtection => {
                "weak_file_protection"
            }
            qubiqoin_wallet_core::wallet::WalletWarning::ContractNotBackedUp { .. } => {
                "contract_not_backed_up"
            }
        })
        .collect();
    json!({
        "height": w.height(),
        "next_height": next,
        "birthday": state.birthday,
        "balance": ({
            let mut totals = balance_json(&w.balance(), w.spendable_balance());
            let confirmed = w.spendable_coins().into_iter().map(|c| c.output.value()).sum::<u64>();
            totals["confirmed_spendable"] = json!(confirmed);
            totals
        }),
        "history": rows,
        "payments": crate::incoming::snapshot(w),
        "receive": {"current": current, "addresses": receive},
        "mining": {
            "address": mining_address,
            "immature": immature,
            "immature_total": immature_total,
            "spendable": mined_spendable,
            "mined_total": mined_total,
            "payouts": payouts,
            "maturity": params.reward_maturity,
            "payout_interval": params.payout_interval,
            // The consensus constant itself, so the page never states a
            // number of its own.
            "share_window": qubiqoin_core::params::SHARE_WINDOW,
        },
        "names": names,
        "commits": commits,
        "coins": coins,
        "fee_ceiling": w.settings().fee_ceiling,
        "warnings": warnings,
        "qid": {
            "open_height": params.qid_open_height,
            "commit_min": params.qid_commit_min,
            "period": params.qid_period,
            "grace": params.qid_grace,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use qubiqoin_core::tx::{OutPoint, TX_VERSION, Transaction};

    const NET: Network = Network::Devnet;

    fn entry(seed: u8, height: u64, kind: HistoryKind, received: u64, spent: u64) -> HistoryEntry {
        HistoryEntry {
            txid: [seed; 32],
            height,
            time: 1_796_342_400 + height * 60,
            kind,
            received,
            spent,
            fee: if spent > 0 { Some(40_000) } else { None },
            recipients: if spent > 0 {
                vec![address_of(NET, &[9; 32])]
            } else {
                vec![]
            },
        }
    }

    fn pending(seed: u8, status: PendingStatus) -> PendingTx {
        PendingTx {
            txid: [seed; 32],
            tx: Transaction {
                version: TX_VERSION,
                inputs: vec![OutPoint {
                    txid: [1; 32],
                    index: 0,
                }],
                outputs: vec![
                    TxOut::Pay {
                        value: 300_000_000,
                        commitment: [9; 32],
                    },
                    TxOut::Pay {
                        value: 150_000_000,
                        commitment: [5; 32],
                    },
                ],
                witnesses: vec![],
            },
            fee: 40_000,
            submitted_height: 10,
            status,
            replaces: None,
        }
    }

    fn rows(
        history: &[HistoryEntry],
        pending: &[PendingTx],
        next: u64,
        reorged: &BTreeMap<String, ReorgNote>,
    ) -> Vec<Value> {
        // Commitment 5 is the wallet's change; 9 is someone else.
        let own = |c: &Hash32| *c == [5; 32];
        history_rows(&HistoryInput {
            network: NET,
            history,
            pending,
            next_height: next,
            maturity: 2,
            reorged,
            own: &own,
        })
    }

    fn find(rows: &[Value], seed: u8) -> &Value {
        let id = hex::encode([seed; 32]);
        rows.iter().find(|r| r["id"] == id.as_str()).unwrap()
    }

    #[test]
    fn every_state_of_a_transaction_is_told_apart() {
        let history = [
            entry(0x10, 8, HistoryKind::Received, 500_000_000, 0),
            entry(0x11, 9, HistoryKind::Sent, 150_000_000, 450_040_000),
            entry(0x12, 11, HistoryKind::Mined, 250_000_000, 0),
            entry(0x13, 5, HistoryKind::Mined, 250_000_000, 0),
        ];
        let pend = [
            pending(0x20, PendingStatus::Broadcast),
            pending(0x21, PendingStatus::Replaced { by: [0x20; 32] }),
            pending(0x22, PendingStatus::Conflicted { height: 9 }),
            pending(0x23, PendingStatus::Confirmed { height: 9 }),
            pending(0x24, PendingStatus::Broadcast),
        ];
        let mut reorged = BTreeMap::new();
        reorged.insert(
            hex::encode([0x24; 32]),
            ReorgNote {
                height: 10,
                kind: HistoryKind::Sent,
                amount: 300_000_000,
            },
        );
        reorged.insert(
            hex::encode([0x30; 32]),
            ReorgNote {
                height: 10,
                kind: HistoryKind::Mined,
                amount: 250_000_000,
            },
        );
        let r = rows(&history, &pend, 12, &reorged);
        assert_eq!(find(&r, 0x20)["state"], "pending");
        assert_eq!(
            find(&r, 0x20)["amount"],
            300_000_000u64,
            "what goes to others"
        );
        assert_eq!(find(&r, 0x20)["fee"], 40_000);
        assert_eq!(find(&r, 0x20)["kind"], "sent");
        assert_eq!(find(&r, 0x21)["state"], "replaced");
        assert_eq!(find(&r, 0x22)["state"], "conflicted");
        assert!(
            find(&r, 0x22)["note"]
                .as_str()
                .unwrap()
                .contains("can never confirm")
        );
        assert_eq!(find(&r, 0x24)["state"], "reorged");
        assert!(
            find(&r, 0x24)["note"]
                .as_str()
                .unwrap()
                .contains("reorganisation")
        );
        // A payout that a reorganisation removed is still told.
        assert_eq!(find(&r, 0x30)["state"], "reorged");
        assert_eq!(find(&r, 0x30)["kind"], "mined");
        // A pending transaction that is confirmed shows once, as confirmed.
        assert!(
            !r.iter()
                .any(|x| x["id"] == hex::encode([0x23; 32]).as_str())
        );
        assert_eq!(find(&r, 0x10)["state"], "confirmed");
        assert_eq!(find(&r, 0x10)["confirmations"], 4);
        assert_eq!(find(&r, 0x10)["direction"], "in");
        let sent = find(&r, 0x11);
        assert_eq!(sent["direction"], "out");
        assert_eq!(
            sent["amount"], 300_000_000u64,
            "spent minus change minus fee"
        );
        // Mining payouts: immature until height + maturity, then spendable.
        assert_eq!(find(&r, 0x12)["state"], "immature");
        assert_eq!(find(&r, 0x12)["spendable_at"], 13);
        assert!(
            find(&r, 0x12)["note"]
                .as_str()
                .unwrap()
                .contains("from height 13")
        );
        assert_eq!(find(&r, 0x13)["state"], "spendable");
        // Not in a block first, then newest block first.
        let states: Vec<&str> = r.iter().map(|x| x["state"].as_str().unwrap()).collect();
        let first_confirmed = states
            .iter()
            .position(|s| ["confirmed", "immature", "spendable"].contains(s))
            .unwrap();
        assert!(
            states[..first_confirmed].iter().all(|s| [
                "pending",
                "replaced",
                "conflicted",
                "reorged"
            ]
            .contains(s))
        );
        let heights: Vec<u64> = r[first_confirmed..]
            .iter()
            .map(|x| x["height"].as_u64().unwrap())
            .collect();
        assert_eq!(heights, [11, 9, 8, 5]);
    }

    #[test]
    fn an_empty_wallet_has_an_empty_history() {
        assert!(rows(&[], &[], 1, &BTreeMap::new()).is_empty());
    }

    #[test]
    fn every_guard_warning_has_a_title_a_sentence_and_a_level() {
        let all = [
            Warning::NetworkMismatch {
                expected: Network::Devnet,
                found: Network::Testnet,
            },
            Warning::OwnAddress,
            Warning::NeverSeenBefore,
            Warning::AddressPoisoning {
                resembles: address_of(NET, &[7; 32]),
                common_prefix: 6,
                common_suffix: 5,
            },
            Warning::WholeBalance,
            Warning::HighFee {
                fee: 40_000,
                amount: 1_000_000,
                share_ppm: 40_000,
            },
            Warning::NameNotActive,
            Warning::NameInGrace { expiry: 70 },
            Warning::NameExpiringSoon {
                expiry: 70,
                blocks_left: 12,
            },
            Warning::NameOwnerChangedRecently { height: 60 },
            Warning::NameTargetChangedRecently { height: 61 },
            Warning::NameConfusable {
                with: "alice".into(),
            },
            Warning::NameHistoryUnknown,
        ];
        let mut codes = Vec::new();
        for w in &all {
            let j = warning_json(w);
            let code = j["code"].as_str().unwrap().to_string();
            assert!(!codes.contains(&code), "{code} twice");
            codes.push(code);
            assert!(!j["title"].as_str().unwrap().is_empty());
            assert!(j["text"].as_str().unwrap().ends_with('.'), "{j}");
            assert!(["info", "caution", "danger"].contains(&j["severity"].as_str().unwrap()));
        }
        // The look-alike warning shows the whole address it resembles.
        let j = warning_json(&all[3]);
        assert!(
            j["text"]
                .as_str()
                .unwrap()
                .contains(&address_of(NET, &[7; 32]))
        );
        assert_eq!(j["severity"], "danger");
        let fee = warning_json(&all[5]);
        assert!(fee["text"].as_str().unwrap().contains("4.00 %"), "{fee}");
        assert_eq!(worst_word(&all), "danger");
        assert_eq!(worst_word(&[Warning::NeverSeenBefore]), "info");
        assert_eq!(worst_word(&[]), "none");
        assert_eq!(percent(u64::MAX), "more than the whole amount");
        assert_eq!(percent(2_500_000), "250 %");
    }

    #[test]
    fn balances_are_integers_of_qubit() {
        let b = Balance {
            available: 1,
            immature: 2,
            unconfirmed: 3,
            unconfirmed_untrusted: 7,
            locked_in_contracts: 4,
            names: 5,
            watched: 6,
        };
        let j = balance_json(&b, 2);
        assert_eq!(j["available"], 1);
        assert_eq!(j["immature"], 2);
        assert_eq!(j["unconfirmed"], 3);
        assert_eq!(j["unconfirmed_untrusted"], 7);
        assert_eq!(j["spendable"], 2);
        assert_eq!(j["eligible_change"], 1);
        assert_eq!(j["names"], 5);
        assert_eq!(j["total"], 22, "watched coins are not the wallet's");
    }
}
