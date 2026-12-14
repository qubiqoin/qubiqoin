//! Address balances and payment inputs come from the wallet's own verified
//! outputs. No address query, address list or source selector goes to a node.

use crate::{Result, wallet::INVOICE_LABEL};
use qubiqoin_client::amount::format_qbq;
use qubiqoin_core::{Hash32, Network, OutPoint, TxOut, address::Address};
use qubiqoin_wallet_core::{
    Plan, PlanSpec, Purpose, Wallet, WalletError,
    send::{PAY_OUTPUT_BYTES, SINGLE_OWNER_INPUT_BYTES, fee_for, max_pay_outputs},
    state::Owner,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const UNKNOWN: &str = "Select a receiving or change address from this wallet.";
const CHANGED: &str = "The payment inputs changed. Sync and review again.";

#[derive(Default)]
pub(super) struct Balances {
    pub confirmed: u64,
    pub change: u64,
    pub rows: Vec<Value>,
}

pub(super) fn balances(wallet: &Wallet, fresh: bool) -> Balances {
    let mut result = Balances::default();
    let mut spendable = BTreeMap::<Hash32, (u64, u64)>::new();
    for coin in wallet.spendable_coins() {
        let value = coin.output.value();
        result.confirmed = result.confirmed.saturating_add(value);
        if let Some(key) = coin.output.commitment() {
            let (confirmed, _) = spendable.entry(*key).or_default();
            *confirmed = confirmed.saturating_add(value);
        }
    }
    if fresh {
        for entry in wallet.spendable_unconfirmed_change() {
            let value = entry.coin.output.value();
            result.change = result.change.saturating_add(value);
            if let Some(key) = entry.coin.output.commitment() {
                let (_, change) = spendable.entry(*key).or_default();
                *change = change.saturating_add(value);
            }
        }
    }
    // This includes own pending outputs even while unverified or reserved.
    // External incoming hints are deliberately separate from these balances.
    let totals = wallet.address_balances();
    for key in &wallet.state().keys {
        if !matches!(key.path.purpose, Purpose::Receive | Purpose::Change)
            || (!key.issued && !key.used && !totals.contains_key(&key.commitment))
        {
            continue;
        }
        let address = Address::new(wallet.network(), key.commitment).encode();
        let invoice = wallet
            .state()
            .labels
            .get(&address)
            .is_some_and(|s| s == INVOICE_LABEL);
        let (confirmed, change) = spendable.get(&key.commitment).copied().unwrap_or_default();
        let pending = totals.get(&key.commitment).map_or(0, |t| t.unconfirmed);
        result.rows.push(json!({
            "address":address, "index":key.path.index, "change":key.path.purpose == Purpose::Change,
            "used":key.used, "invoice":invoice, "pending":format_qbq(pending),
            "confirmedAvailable":format_qbq(confirmed), "spendableChange":format_qbq(change),
            "available":format_qbq(confirmed.saturating_add(change)),
        }));
    }
    result
}

/// Only an empty string means automatic selection. A stale, invalid or
/// foreign address must never fall back to spending the whole wallet.
pub(super) fn selected(wallet: &Wallet, raw: &str) -> Result<Option<Hash32>> {
    if raw.is_empty() {
        return Ok(None);
    }
    let key = Address::decode_for(wallet.network(), raw)
        .map_err(|_| UNKNOWN)?
        .commitment;
    if !matches!(wallet.owner_of(&key), Some(Owner::Key(path))
        if matches!(path.purpose, Purpose::Receive | Purpose::Change))
    {
        return Err(UNKNOWN.into());
    }
    Ok(Some(key))
}

/// Find the shortest largest-first prefix that can cover a regular PAY
/// transaction. Core computes the actual fee, change and final size. The
/// no-change size is the minimum a candidate with this many inputs can cost.
fn choose(
    coins: &mut [(u64, OutPoint)],
    outputs: usize,
    amount: u64,
    rate: u64,
) -> Option<Vec<OutPoint>> {
    coins.sort_unstable_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut value = 0u64;
    for (index, (v, _)) in coins.iter().enumerate() {
        let n = index + 1;
        if outputs > max_pay_outputs(n) {
            break;
        }
        value = value.checked_add(*v)?;
        let size = 6 + n * SINGLE_OWNER_INPUT_BYTES + outputs * PAY_OUTPUT_BYTES;
        if value >= amount.checked_add(fee_for(size, rate))? {
            return Some(coins[..n].iter().map(|(_, point)| *point).collect());
        }
    }
    None
}

pub(super) fn plan(
    wallet: &mut Wallet,
    selected: Option<Hash32>,
    recipients: &[(Hash32, u64)],
    amount: u64,
    rate: u64,
) -> qubiqoin_wallet_core::Result<Plan> {
    let Some(key) = selected else {
        return wallet.plan_payment(recipients, rate);
    };
    // PlanSpec is a low-level interface. Do not bypass plan_payment's
    // descriptor checks if a wallet containing contracts is ever opened.
    if recipients.iter().any(|(destination, _)| {
        matches!(wallet.owner_of(destination), Some(Owner::Contract { .. }))
    }) {
        return Err(WalletError::Refused(
            "Select Auto for a contract payment.".into(),
        ));
    }
    let mut coins: Vec<_> = wallet
        .spendable_coins()
        .into_iter()
        .filter(|c| c.output.commitment() == Some(&key))
        .map(|c| (c.output.value(), c.outpoint))
        .collect();
    // Prefer confirmed inputs alone. Never augment a selected address with
    // a coin from any other address, even when only the fee is missing.
    let inputs = choose(&mut coins, recipients.len(), amount, rate).or_else(|| {
        coins.extend(
            wallet
                .spendable_unconfirmed_change()
                .into_iter()
                .filter(|c| c.coin.output.commitment() == Some(&key))
                .map(|c| (c.coin.output.value(), c.coin.outpoint)),
        );
        choose(&mut coins, recipients.len(), amount, rate)
    });
    let Some(inputs) = inputs else {
        let available = coins
            .iter()
            .fold(0u64, |sum, (v, _)| sum.saturating_add(*v));
        return Err(WalletError::InsufficientFunds {
            needed: amount,
            available,
        });
    };
    let outputs = recipients
        .iter()
        .map(|&(commitment, value)| TxOut::Pay { value, commitment })
        .collect();
    let mut spec = PlanSpec::pay(outputs, rate);
    spec.coins = Some(inputs);
    spec.fund_from_wallet = false;
    wallet.plan(spec)
}

/// Bind the source shown in review and the owner of each exact input.
/// At signature and relay time an unconfirmed parent may have confirmed,
/// but the input and the address controlling it must still be identical.
#[derive(PartialEq, Eq)]
pub(super) struct Funding {
    selected: Option<Hash32>,
    inputs: Vec<(OutPoint, Hash32)>,
}

impl Funding {
    pub fn bind(wallet: &Wallet, selected: Option<Hash32>, inputs: &[OutPoint]) -> Result<Self> {
        wallet
            .check_change_inputs(inputs)
            .map_err(|_| "A payment input is no longer available. Sync and review again.")?;
        let mut bound = Vec::with_capacity(inputs.len());
        for input in inputs {
            let output = wallet
                .state()
                .outputs
                .get(input)
                .map(|c| &c.output)
                .or_else(|| {
                    wallet
                        .pending()
                        .iter()
                        .find(|tx| tx.txid == input.txid)
                        .and_then(|tx| tx.tx.outputs.get(input.index as usize))
                });
            let key = *output.and_then(TxOut::commitment).ok_or(CHANGED)?;
            if !wallet.is_own_key_address(&key) || selected.is_some_and(|address| address != key) {
                return Err(CHANGED.into());
            }
            bound.push((*input, key));
        }
        Ok(Self {
            selected,
            inputs: bound,
        })
    }

    pub fn check(&self, wallet: &Wallet, inputs: &[OutPoint]) -> Result<()> {
        if Self::bind(wallet, self.selected, inputs)? != *self {
            return Err(CHANGED.into());
        }
        Ok(())
    }

    pub fn source(&self, network: Network) -> String {
        self.selected
            .map(|c| Address::new(network, c).encode())
            .unwrap_or_default()
    }

    pub fn sources(&self, network: Network) -> Vec<String> {
        let mut seen = BTreeSet::new();
        self.inputs
            .iter()
            .filter(|(_, key)| seen.insert(*key))
            .map(|(_, key)| Address::new(network, *key).encode())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_chain::{self, NET, RATE, TestNode};

    #[test]
    fn address_filter_applies_to_all_inputs_and_excludes_reserved_coins() {
        let mut wallet = test_chain::wallet(143);
        let a = wallet.new_address(None).unwrap();
        let b = wallet.new_address(None).unwrap();
        let node = TestNode::new();
        node.mine_n(a.commitment, 14);
        node.mine_n(b.commitment, 14);
        wallet.sync(&node).unwrap();
        let coins = wallet.spendable_coins();
        let at_a: Vec<_> = coins
            .iter()
            .filter(|coin| coin.output.commitment() == Some(&a.commitment))
            .map(|coin| coin.output.value())
            .collect();
        let at_b = coins
            .iter()
            .find(|coin| coin.output.commitment() == Some(&b.commitment))
            .unwrap()
            .outpoint;
        assert!(at_a.len() >= 2);
        let funds_a = at_a.iter().sum::<u64>();
        let source = selected(&wallet, &a.encode()).unwrap();
        let amount = *at_a.iter().max().unwrap();
        let payment = plan(&mut wallet, source, &[([123; 32], amount)], amount, RATE).unwrap();
        let inputs = &payment.psqt.tx.inputs;
        assert_eq!(inputs.len(), 2);
        let funding = Funding::bind(&wallet, source, inputs).unwrap();
        assert_eq!(funding.source(NET), a.encode());
        assert_eq!(funding.sources(NET), [a.encode()]);
        assert!(funding.check(&wallet, inputs).is_ok());
        assert!(funding.check(&wallet, &inputs[..1]).is_err());
        let mixed = [inputs[0], at_b];
        assert!(funding.check(&wallet, &mixed).is_err());
        assert!(Funding::bind(&wallet, source, &mixed).is_err());
        let auto = Funding::bind(&wallet, None, &mixed).unwrap();
        assert_eq!(auto.source(NET), "");
        assert_eq!(auto.sources(NET), [a.encode(), b.encode()]);
        assert!(auto.check(&wallet, &[at_b, inputs[0]]).is_err());

        let initial = balances(&wallet, true);
        assert_eq!(initial.rows[0]["available"], format_qbq(funds_a));
        let locked = inputs
            .iter()
            .map(|input| wallet.state().outputs[input].output.value())
            .sum::<u64>();
        wallet.store_psqt(&payment.psqt, "reservation");
        let reserved = balances(&wallet, true);
        assert_eq!(reserved.rows[0]["available"], format_qbq(funds_a - locked));
        assert_eq!(reserved.rows[1], initial.rows[1]);
        assert_eq!(reserved.confirmed + locked, initial.confirmed);
        assert!(funding.check(&wallet, inputs).is_err());
        assert!(plan(&mut wallet, source, &[([123; 32], amount)], amount, RATE).is_err());
        wallet.drop_psqt(&payment.psqt.txid());
        assert!(funding.check(&wallet, inputs).is_ok());
    }

    #[test]
    fn invalid_addresses_do_not_mean_automatic_selection() {
        let mut wallet = test_chain::wallet_with_gap(144, 1);
        let a = wallet.new_address(None).unwrap();
        assert!(selected(&wallet, "").unwrap().is_none());
        for foreign in [
            " ".to_owned(),
            "@qid".to_owned(),
            Address::new(NET, [81; 32]).encode(),
            Address::new(Network::Mainnet, a.commitment).encode(),
            wallet.mining_address().unwrap().encode(),
        ] {
            assert!(selected(&wallet, &foreign).is_err());
        }
    }
}
