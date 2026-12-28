//! The relay suggests outpoints and times, never an address, amount, key
//! or spending script. Match each against Full DNA and an existing local key.
//! Restoring tracking does not make a transaction or start an automatic spend.
use super::super::funding::{backup_recovered_descriptor, selected, tracks_qbq_return};
use super::{App, CHANGED, MAX_AGE, Wallet, request};
use anyhow::{Context, Result, ensure};
use qubiqoin_core::{Network, TxOut, consensus::Utxo, now, policy::Policy, tx::OutPoint};
use qubiqoin_wallet_core::{
    ChainSource, Purpose,
    descriptor::{Descriptor, Lock},
    market::is_hex,
    state::PendingStatus,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashSet;

const MISSING: &str =
    "Could not verify that QBQ lock for this wallet. Sync Full DNA and check the original wallet.";
const UNAVAILABLE: &str =
    "Could not retrieve the QBQ lock history. Your saved returns are unchanged.";

#[derive(Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Hint {
    txid: String,
    vout: u32,
    unlock: u64,
}
impl Hint {
    fn point(&self) -> Result<OutPoint> {
        ensure!(
            is_hex(&self.txid, 64)
                && self.vout != u32::MAX
                && (500_000_000..=4_102_444_800).contains(&self.unlock),
            UNAVAILABLE
        );
        Ok(OutPoint {
            txid: crate::chain::parse_hash(&self.txid).context(UNAVAILABLE)?,
            index: self.vout,
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct History {
    network: String,
    version: u8,
    time: u64,
    outputs: Vec<Hint>,
}
impl History {
    fn parse(bytes: &[u8], time: u64) -> Result<Vec<Hint>> {
        let data: Self = serde_json::from_slice(bytes).context(UNAVAILABLE)?;
        ensure!(
            data.network == "mainnet"
                && data.version == 2
                && data.time.abs_diff(time) < MAX_AGE
                && data.outputs.len() <= 128,
            UNAVAILABLE
        );
        let mut seen = HashSet::new();
        for h in &data.outputs {
            ensure!(seen.insert(h.point()?), UNAVAILABLE);
        }
        Ok(data.outputs)
    }
}

#[derive(PartialEq, Eq)]
struct Match {
    amount: u64,
    height: u64,
    descriptor: String,
    path: String,
    known: bool,
}

fn identify(w: &Wallet, tip: u64, h: &Hint, coin: &Utxo) -> Result<Option<Match>> {
    ensure!(
        w.network() == Network::Mainnet && !w.is_locked() && !w.is_watch_only(),
        CHANGED
    );
    let point = h.point()?;
    let TxOut::Pay { value, commitment } = &coin.output else {
        return Ok(None);
    };
    if coin.reward
        || coin.height == 0
        || tip.saturating_sub(coin.height) < 5
        || !(100_000..=2_100_000_000_000_000).contains(value)
        || w.pending()
            .iter()
            .any(|p| p.status == PendingStatus::Broadcast && p.tx.inputs.contains(&point))
    {
        return Ok(None);
    }
    for key in w
        .state()
        .keys
        .iter()
        .filter(|k| k.path.purpose == Purpose::Receive)
    {
        if Policy::timelock_time(1, &[key.key_id], h.unlock)?.commitment() != *commitment {
            continue;
        }
        let d = Descriptor::Timelock {
            lock: Lock::Time(h.unlock),
            k: 1,
            keys: vec![key.key_id],
        };
        ensure!(d.policy()?.commitment() == *commitment, MISSING);
        let known = w
            .contract_outputs(commitment)
            .iter()
            .any(|c| c.outpoint == point)
            && w.contracts().iter().any(|r| {
                r.commitment == *commitment
                    && r.backup_confirmed
                    && r.own_keys.len() == 1
                    && r.own_keys[0].key_id == key.key_id
            });
        return Ok(Some(Match {
            amount: *value,
            height: coin.height,
            descriptor: d.encode(Network::Mainnet),
            path: key.path.to_string(),
            known,
        }));
    }
    Ok(None)
}

pub(super) fn handle(app: &App, id: &str, epoch: u64, input: Value) -> Result<Value> {
    let find = input["op"] == "find_vault";
    ensure!(
        input
            .as_object()
            .is_some_and(|o| o.len() == if find { 2 } else { 6 }),
        CHANGED
    );
    let hints = History::parse(&request(None, 32768, "/locked/recovery")?, now())?;
    let source = app.source().map_err(anyhow::Error::msg)?;
    let src = selected(app, id, epoch, |s| {
        Ok(crate::plans::prepare(s, Some(&source))?.0)
    })?;
    let mut results = Vec::new();
    for h in hints {
        if !find
            && (input["txid"] != h.txid || input["vout"] != h.vout || input["unlock"] != h.unlock)
        {
            continue;
        }
        let point = h.point()?;
        let Some(coin) = src.utxo(&point)? else {
            continue;
        };
        let check = |w: &Wallet, output: &Utxo| -> Result<Option<Match>> {
            let candidate = identify(w, w.height().context(MISSING)?, &h, output)?;
            if candidate.is_some() && tracks_qbq_return(app, w, &point)? {
                return Ok(None);
            }
            Ok(candidate)
        };
        let Some(record) = selected(app, id, epoch, |s| check(&s.wallet, &coin))? else {
            continue;
        };
        if find {
            results.push(json!({"txid":h.txid,"vout":h.vout,"unlock":h.unlock,"amount":record.amount,"known":record.known}));
            continue;
        }
        ensure!(input["amount"].as_u64() == Some(record.amount), CHANGED);
        if !record.known {
            backup_recovered_descriptor(app, id, &h.txid, &record.descriptor, &record.path)?;
            selected(app, id, epoch, |s| {
                let (src, _) = crate::plans::prepare(s, Some(&source))?;
                let w = &mut s.wallet;
                let fresh = src.utxo(&point)?.context(MISSING)?;
                ensure!(check(w, &fresh)?.as_ref() == Some(&record), MISSING);
                let commitment = w.import_descriptor(
                    &record.descriptor,
                    "Exchanger deposit",
                    Some(record.height),
                )?;
                if record.height < w.next_height() {
                    // An existing descriptor can have a birthday after this payment.
                    w.rescan_from(record.height);
                }
                w.confirm_descriptor_backup(&commitment)?;
                w.save()?;
                Ok(())
            })?;
        }
        return Ok(json!({"ok":true}));
    }
    ensure!(find, MISSING);
    drop(super::current(app, id, Some(epoch))?);
    Ok(json!({"ok":true,"outputs":results}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_key_and_chain_are_both_required() -> Result<()> {
        use qubiqoin_wallet_core::{KeyPath, RecoveryPhrase, WalletOptions};
        let phrase = RecoveryPhrase::from_entropy(&[118; 48]);
        let mut w = Wallet::create(
            Network::Mainnet,
            &phrase,
            "",
            WalletOptions {
                gap_limit: 2,
                ..Default::default()
            },
        )?;
        let own = w.key(KeyPath::new(0, Purpose::Receive, 0))?.key_id;
        let change = w.key(KeyPath::new(0, Purpose::Change, 0))?.key_id;
        let mut hint = Hint {
            txid: "11".repeat(32),
            vout: 0,
            unlock: 1900000000,
        };
        let deposit = |k| -> Result<Utxo> {
            Ok(Utxo {
                height: 100,
                reward: false,
                output: TxOut::Pay {
                    value: 250000000,
                    commitment: Policy::timelock_time(1, &[k], 1900000000)?.commitment(),
                },
            })
        };
        let mut coin = deposit(own)?;
        assert!(identify(&w, 104, &hint, &coin)?.is_none());
        assert!(identify(&w, 105, &hint, &deposit(change)?)?.is_none());
        assert!(identify(&w, 105, &hint, &deposit([77; 32])?)?.is_none());
        coin.reward = true;
        assert!(identify(&w, 105, &hint, &coin)?.is_none());
        coin.reward = false;
        hint.unlock += 1;
        assert!(identify(&w, 105, &hint, &coin)?.is_none());
        hint.unlock -= 1;
        let matched = identify(&w, 105, &hint, &coin)?.unwrap();
        assert!(!matched.known);
        assert_eq!(matched.amount, 250000000);
        assert!(w.contracts().is_empty());
        let commitment = w.import_descriptor(
            &matched.descriptor,
            "Exchanger deposit",
            Some(matched.height),
        )?;
        assert_eq!(commitment, coin.output.commitment().copied().unwrap());
        assert_eq!(w.contracts()[0].own_keys[0].key_id, own);
        assert!(w.pending().is_empty());
        Ok(())
    }

    #[test]
    fn history_is_strict_and_never_supplies_keys_or_amounts() {
        let t = 1700000000;
        let row = json!({"txid":"11".repeat(32),"vout":0,"unlock":1800000000});
        let mut data = json!({"time":t,"network":"mainnet","version":2,"outputs":[row]});
        let read = |v: &Value, t| History::parse(v.to_string().as_bytes(), t);
        assert_eq!(read(&data, t).unwrap().len(), 1);
        assert!(read(&data, t + MAX_AGE).is_err());
        data["outputs"] = json!([row, row]);
        assert!(read(&data, t).is_err());
        data["outputs"] = json!([row]);
        data["outputs"][0]["owner"] = json!("22".repeat(32));
        assert!(read(&data, t).is_err());
        data["outputs"] = json!([row]);
        data["network"] = json!("devnet");
        assert!(read(&data, t).is_err());
    }
}
