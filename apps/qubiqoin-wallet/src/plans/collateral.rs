//! Owner-only QBQ collateral. A V2 reservation cannot transfer this output.
//! The only return path here is a sweep to the owner's own key after MTP.
//! No function in this module broadcasts, or hands out a VerifiedTx for a
//! refund before its real chain check.

use super::{
    Contract, Lock, NodeSource, OutPoint, Policy, SighashFlag, Wallet, address_of, check_node,
    fund, key, minimum_deposit, payment_key, reservation, witness_len,
};
use anyhow::{Context, Result, ensure};
use qubiqoin_core::{
    Hash32, Network,
    consensus::{TxContext, TxOverlay, check_tx},
    now,
    tx::{OUTPOINT_LEN, TX_VERSION, Transaction, TxOut},
};
use qubiqoin_wallet_core::{
    ChainSource, PlanSpec, Psqt, Purpose, SignOptions, VerifiedTx,
    descriptor::Descriptor,
    locked_quote::{HOLD, Terms},
    psqt::{PsqtInput, PsqtOutput},
    send::{PAY_OUTPUT_BYTES, SINGLE_OWNER_INPUT_BYTES, fee_for, max_sweep_inputs},
};
use serde::Serialize;

const MIN: u64 = 100_000;
const MAX: u64 = 2_100_000_000_000_000;
// The book requires 49 days still remaining at admission. Allow another day
// for confirmations and outages. This is the exact timestamp shown in review.
const LOCK: u64 = HOLD + 86_400;
const CHANGED: &str = "The QBQ lock, wallet or available coins changed. Review again.";
const INVALID: &str = "The QBQ return does not match this wallet and deposit.";

#[derive(Clone, Serialize, PartialEq, Eq)]
pub(crate) struct Review {
    pub descriptor: String,
    pub owner: String,
    pub owner_path: String,
    pub address: String,
    pub destination: String,
    pub unlock: u64,
    pub amount: u64,
    pub fee: u64,
    pub refund_fee: u64,
    pub refund_amount: u64,
    pub rate: u64,
    pub txid: String,
    pub vout: u32,
}

pub(crate) struct Pair {
    pub funding: VerifiedTx,
    pub refund: Transaction,
}

fn refund_size(policy: &Policy) -> usize {
    6 + OUTPOINT_LEN + PAY_OUTPUT_BYTES + witness_len(policy.encoded_len(), 1, false)
}

/// Largest one-transaction deposit, using confirmed, unreserved single-owner
/// coins only. Both the funding and later single-output sweep must fit the
/// configured fee ceiling. The return fee comes out of the locked amount.
pub(crate) fn maximum(w: &Wallet, rate: u64) -> Result<u64> {
    ensure!(rate != 0, "No QBQ fee estimate.");
    let policy = Policy::timelock_time(1, &[[1; 32]], 2_000_000_000)?;
    let fee = fee_for(refund_size(&policy), rate);
    if fee > w.settings().fee_ceiling {
        return Ok(0);
    }
    let mut amounts: Vec<_> = w
        .spendable_coins()
        .iter()
        .map(|o| o.output.value())
        .collect();
    amounts.sort_unstable_by(|a, b| b.cmp(a));
    let mut total = 0_u64;
    let mut best = 0;
    for (i, value) in amounts.iter().take(max_sweep_inputs()).enumerate() {
        let size = 6 + PAY_OUTPUT_BYTES + (i + 1) * SINGLE_OWNER_INPUT_BYTES;
        let fee = fee_for(size, rate);
        if fee > w.settings().fee_ceiling {
            break;
        }
        total = total.checked_add(*value).context("Invalid QBQ balance.")?;
        best = best.max(total.saturating_sub(fee));
    }
    let min = MIN.max(w.dust_threshold(rate).saturating_add(fee));
    Ok(if best >= min { best.min(MAX) } else { 0 })
}

/// Construct an unsigned review without consuming an address, writing a
/// descriptor or marking it backed up. Repeated previews use the same next
/// cached keys until an actual operation issues one. Signing rechecks both.
pub(crate) fn prepare(w: &mut Wallet, amount: u64, rate: u64, time: u64) -> Result<Review> {
    ensure!(
        !w.is_locked() && !w.is_watch_only(),
        "Unlock a signing wallet first."
    );
    let unlock = time.checked_add(LOCK).context(CHANGED)?;
    ensure!(time >= 500_000_000 && unlock <= 4_102_444_800, CHANGED);
    ensure!((MIN..=MAX).contains(&amount), "Invalid QBQ quote amount.");
    ensure!(
        amount <= maximum(w, rate)?,
        "Insufficient confirmed QBQ after fees."
    );
    let next_key = |purpose| {
        w.state()
            .keys
            .iter()
            .filter(|k| k.path.purpose == purpose && !k.issued && !k.used)
            .min_by_key(|k| k.path.index)
    };
    let owner = next_key(Purpose::Receive)
        .context("No fresh contract key. Check the receive address gap.")?;
    let change = next_key(Purpose::Change)
        .or_else(|| {
            // Same fallback as Wallet::change_key when the gap is exhausted.
            w.state()
                .keys
                .iter()
                .filter(|k| k.path.purpose == Purpose::Change)
                .max_by_key(|k| k.path.index)
        })
        .context("No QBQ change key.")?
        .commitment;
    let descriptor = Descriptor::Timelock {
        lock: Lock::Time(unlock),
        k: 1,
        keys: vec![owner.key_id],
    }
    .encode(w.network());
    let owner_path = owner.path.to_string();
    let destination = address_of(w.network(), &owner.commitment);
    let contract = Contract::parse(w, &descriptor)?;
    contract.check_funding(w)?;
    let min = minimum_deposit(w, &contract, rate)?;
    ensure!(amount >= min, "Deposit too small for the return fee.");
    let refund_fee = min - w.dust_threshold(rate);
    let plan = w.plan(PlanSpec {
        change_to: Some(change),
        ..PlanSpec::pay(
            vec![TxOut::Pay {
                value: amount,
                commitment: contract.commitment,
            }],
            rate,
        )
    })?;
    Ok(Review {
        descriptor,
        owner: hex::encode(contract.own),
        owner_path,
        address: address_of(w.network(), &contract.commitment),
        destination,
        unlock,
        amount,
        fee: plan.fee,
        refund_fee,
        refund_amount: amount - refund_fee,
        rate,
        txid: hex::encode(plan.psqt.txid()),
        vout: 0,
    })
}

/// Rebuild the unique unsigned refund from the expected outpoint and amount.
/// Its input is not yet on chain. The parent is a non-reward, witness-free
/// txid, and neither signatures nor this absolute lock depend on its height.
fn refund_psqt(
    w: &Wallet,
    point: OutPoint,
    owner: Hash32,
    unlock: u64,
    amount: u64,
    payout: u64,
) -> Result<Psqt> {
    let policy = Policy::timelock_time(1, &[owner], unlock)?;
    let spent = TxOut::Pay {
        value: amount,
        commitment: policy.commitment(),
    };
    let output = TxOut::Pay {
        value: payout,
        commitment: payment_key(owner)?,
    };
    Ok(Psqt::create(
        w.domain(),
        Transaction {
            version: TX_VERSION,
            inputs: vec![point],
            outputs: vec![output],
            witnesses: vec![],
        },
        vec![PsqtInput::new(
            spent,
            w.next_height(),
            false,
            policy.encode(),
            0,
        )],
        vec![PsqtOutput::default()],
    )?)
}

/// Verify a saved return against the original signed terms, the wallet and
/// the exact synthetic parent. This is independent of the relay's book.
/// The caller must still check the live UTXO and Wallet::dry_run before use.
pub(crate) fn validate_refund(w: &Wallet, t: &Terms, refund: &Transaction) -> Result<()> {
    let policy = Policy::timelock_time(1, &[key(&t.owner)?], t.unlock)?;
    let descriptor = w.export_descriptor(&policy.commitment())?;
    checked_return(w, &descriptor, t, refund)?.saved(w)
}

/// Import an authenticated return kit after restoring the seed and syncing
/// its receive chain. Check the entire signed return *before* changing the
/// wallet. An imported deposit might predate the current scan tip.
pub(crate) fn restore(
    w: &mut Wallet,
    descriptor: &str,
    t: &Terms,
    refund: &Transaction,
) -> Result<()> {
    ensure!(
        !w.is_locked() && !w.is_watch_only(),
        "Unlock a signing wallet first."
    );
    let contract = checked_return(w, descriptor, t, refund)?;
    let destination = address_of(w.network(), &payment_key(contract.own)?);
    let commitment = w.import_descriptor(descriptor, "", Some(0))?;
    ensure!(commitment == contract.commitment, INVALID);
    if !super::reserved(w, &destination) {
        w.set_label(&reservation(&destination), "reserved");
    }
    w.confirm_descriptor_backup(&commitment)?;
    contract.saved(w)?;
    w.save()?;
    Ok(())
}

fn checked_return(
    w: &Wallet,
    descriptor: &str,
    t: &Terms,
    refund: &Transaction,
) -> Result<Contract> {
    t.validate().map_err(anyhow::Error::msg)?;
    ensure!(t.side == "sell" && t.vout == 0, INVALID);
    let owner = key(&t.owner)?;
    let policy = Policy::timelock_time(1, &[owner], t.unlock)?;
    let contract = Contract::parse(w, descriptor)?;
    ensure!(
        contract.own == owner && contract.commitment == policy.commitment(),
        INVALID
    );
    let point = OutPoint {
        txid: key(&t.txid)?,
        index: t.vout,
    };
    let amount = refund.outputs.first().context(INVALID)?.value();
    let fee = t.qbq_qubits.checked_sub(amount).context(INVALID)?;
    ensure!(
        amount > 0 && fee > 0 && fee <= w.settings().fee_ceiling,
        INVALID
    );
    let expected = refund_psqt(w, point, owner, t.unlock, t.qbq_qubits, amount)?;
    ensure!(
        refund.inputs == expected.tx.inputs
            && refund.outputs == expected.tx.outputs
            && refund.version == TX_VERSION
            && refund.witnesses.len() == 1
            && refund.witnesses[0].auths.len() == 1
            && refund.witnesses[0].auths[0].sighash_flag == SighashFlag::All.to_u8(),
        INVALID
    );
    let ctx = TxContext::new(w.params(), w.next_height().saturating_add(1), t.unlock);
    let checked = check_tx(&ctx, &expected.self_view(), &TxOverlay::new(), refund)?
        .verify_signatures(refund)?;
    ensure!(
        checked.fee == fee && checked.size == refund_size(&policy),
        INVALID
    );
    Ok(contract)
}

/// Build a signed return first, then a normal funding transaction verified
/// against the synced chain. The caller is responsible for durable storage
/// of the recovery data *before* committing or broadcasting the parent.
pub(crate) fn sign(
    w: &mut Wallet,
    source: &NodeSource,
    review: &Review,
    backed_up: bool,
) -> Result<Pair> {
    ensure!(
        w.network() == Network::Mainnet && source.mode() == super::Mode::LocalFullNode,
        "Use a Mainnet Full DNA wallet for a QBQ deposit."
    );
    build(w, source, review, backed_up, |wallet| {
        source.refresh_for_spend()?;
        wallet.sync(source)?;
        check_node(wallet, source)?;
        let rates = source.fee_estimate()?;
        ensure!(
            rates.min_relay > 0 && rates.min_relay <= review.rate && rates.next == review.rate,
            "The QBQ fee estimate changed. Review again."
        );
        Ok(now())
    })
}

fn build(
    w: &mut Wallet,
    source: &dyn ChainSource,
    r: &Review,
    backed_up: bool,
    refresh: impl Fn(&mut Wallet) -> Result<u64>,
) -> Result<Pair> {
    ensure!(backed_up, super::BACKUP);
    let time = r.unlock.checked_sub(LOCK).context(CHANGED)?;
    let current = refresh(w)?;
    ensure!(
        current >= time && current - time < 300,
        "This review expired. Review again."
    );
    ensure!(&prepare(w, r.amount, r.rate, time)? == r, CHANGED);
    let contract = Contract::parse(w, &r.descriptor)?;
    let commitment = w.import_descriptor(&r.descriptor, "Exchanger deposit", None)?;
    ensure!(commitment == contract.commitment, CHANGED);
    w.set_label(&reservation(&r.destination), "reserved");
    w.set_label(&r.destination, "Exchanger return");
    w.confirm_descriptor_backup(&commitment)?;
    let mut funding = fund(w, &contract, r.amount, r.rate)?;
    ensure!(
        hex::encode(funding.psqt.txid()) == r.txid && funding.fee == r.fee,
        CHANGED
    );
    let point = OutPoint {
        txid: funding.psqt.txid(),
        index: 0,
    };
    let mut refund = refund_psqt(w, point, contract.own, r.unlock, r.amount, r.refund_amount)?;
    ensure!(
        funding.psqt.tx.outputs.first() == Some(&refund.inputs[0].spent),
        CHANGED
    );
    // Make descriptor and change key durable. A failed write aborts signing.
    w.save()?;

    // Only this one exact output of the reviewed, locally built transaction
    // is permitted to be absent from the chain while pre-signing.
    let report = w.sign_psqt(&mut refund, &SignOptions::default())?;
    ensure!(
        report.signed == 1 && report.unverified_inputs == [0],
        CHANGED
    );
    let ctx = TxContext::new(w.params(), w.next_height().saturating_add(1), r.unlock);
    let view = refund.clone();
    let effects = refund.finalize(&ctx, &view.self_view())?;
    ensure!(
        effects.fee == r.refund_fee && effects.size == refund_size(&contract.descriptor.policy()?),
        CHANGED
    );
    let refund = refund.extract()?;

    let report = w.sign_psqt(
        &mut funding.psqt,
        &SignOptions {
            source: Some(source),
            batch: Some(crate::spend::parallelism()),
            ..SignOptions::default()
        },
    )?;
    ensure!(
        report.unverified_inputs.is_empty() && report.signed == funding.psqt.tx.inputs.len(),
        CHANGED
    );
    let current = refresh(w)?;
    ensure!(
        current >= time && current < r.unlock.saturating_sub(HOLD),
        CHANGED
    );
    contract.saved(w)?;
    contract.check_funding(w)?;
    let coins = w.spendable_coins();
    for (input, meta) in funding.psqt.tx.inputs.iter().zip(&funding.psqt.inputs) {
        let coin = source.utxo(input)?.context(CHANGED)?;
        ensure!(
            coin.output == meta.spent
                && coin.reward == meta.reward
                && coin.height == meta.spent_height
                && coins.iter().any(|c| c.outpoint == *input),
            CHANGED
        );
    }
    let verified = w.finalize_psqt(&mut funding.psqt, source, None)?;
    ensure!(
        verified.txid() == point.txid && verified.fee() == r.fee && verified.size() == funding.size,
        CHANGED
    );
    Ok(Pair {
        funding: verified,
        refund,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plans::common::{COIN, RATE, base, confirm, synced, wallet};
    use qubiqoin_core::consensus::check_tx_full;
    use qubiqoin_crypto::kdf::Argon2Params;

    const AT: u64 = 2_000_000_000;

    #[test]
    fn previews_consume_no_keys_and_max_accounts_for_both_fees() -> Result<()> {
        let node = base().node.fork();
        let mut w = synced(1, &node);
        let keys = w.state().keys.clone();
        let balance = w.balance();
        let max = maximum(&w, RATE)?;
        assert!(max > MIN && max < balance.available);
        let first = prepare(&mut w, max, RATE, AT)?;
        assert_eq!(max + first.fee, balance.available);
        assert_eq!(first.refund_amount + first.refund_fee, max);
        assert!(first.refund_fee > 0);
        assert_eq!(first.unlock, AT + HOLD + 86_400);
        assert_eq!(first.vout, 0);
        for _ in 0..12 {
            assert!(prepare(&mut w, max, RATE, AT)? == first);
        }
        assert!(prepare(&mut w, max + 1, RATE, AT).is_err());
        assert!(prepare(&mut w, MIN - 1, RATE, AT).is_err());
        assert!(prepare(&mut w, COIN, RATE, u64::MAX).is_err());
        assert!(maximum(&w, 0).is_err());
        assert!(w.contracts().is_empty());
        assert!(w.state().keys == keys);
        assert_eq!(w.balance(), balance);
        w.settings_mut().fee_ceiling = first.refund_fee - 1;
        assert_eq!(maximum(&w, RATE)?, 0);
        assert!(prepare(&mut w, COIN, RATE, AT).is_err());
        Ok(())
    }

    #[test]
    fn backup_and_fresh_exact_review_required_before_persistence() -> Result<()> {
        let node = base().node.fork();
        let mut w = synced(2, &node);
        let r = prepare(&mut w, COIN, RATE, AT)?;
        assert!(build(&mut w, &node, &r, false, |_| Ok(AT)).is_err());
        assert!(build(&mut w, &node, &r, true, |_| Ok(AT + 300)).is_err());
        let mut altered = r.clone();
        altered.refund_amount -= 1;
        assert!(build(&mut w, &node, &altered, true, |_| Ok(AT)).is_err());
        let mut altered = r.clone();
        altered.unlock -= 86400;
        assert!(build(&mut w, &node, &altered, true, |_| Ok(AT)).is_err());
        w.new_address(None)?;
        assert!(build(&mut w, &node, &r, true, |_| Ok(AT)).is_err());
        assert!(w.contracts().is_empty());
        assert!(node.mempool().is_empty());
        Ok(())
    }

    #[test]
    fn parent_is_spendable_only_by_owner_at_median_time_after_restart() -> Result<()> {
        let node = base().node.fork();
        let mut w = synced(0, &node);
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("test-wallet");
        let password = "TEST-only-fixture";
        w.save_as(&file, password, Argon2Params::TEST)?;
        let before = w.balance().available;
        let r = prepare(&mut w, COIN, RATE, AT)?;
        let Pair { funding, refund } = build(&mut w, &node, &r, true, |_| Ok(AT))?;
        assert!(node.mempool().is_empty());
        assert_eq!(funding.txid(), refund.inputs[0].txid);
        assert_eq!(funding.tx().outputs[0].value(), COIN);
        assert_eq!(funding.fee(), r.fee);
        assert_eq!(refund.outputs[0].value(), r.refund_amount);

        let terms = Terms {
            side: "sell".into(),
            owner: r.owner.clone(),
            txid: r.txid.clone(),
            vout: r.vout,
            qbq_qubits: r.amount,
            btc_sats: 2_000,
            created: AT + 601,
            expires: AT + 1201,
            unlock: r.unlock,
        };
        validate_refund(&w, &terms, &refund)?;
        // A different wallet or altered recovery file does not authorize a payment.
        assert!(validate_refund(&wallet(3), &terms, &refund).is_err());
        let mut bad = terms.clone();
        bad.qbq_qubits += 1;
        assert!(validate_refund(&w, &bad, &refund).is_err());
        let mut bad = refund.clone();
        bad.witnesses[0].auths[0].ml_sig[0] ^= 1;
        assert!(validate_refund(&w, &terms, &bad).is_err());
        let mut bad = refund.clone();
        bad.outputs[0] = TxOut::Pay {
            commitment: [1; 32],
            value: r.refund_amount,
        };
        assert!(validate_refund(&w, &terms, &bad).is_err());
        let mut bad = refund.clone();
        bad.inputs[0].index += 1;
        assert!(validate_refund(&w, &terms, &bad).is_err());

        let restored_file = dir.path().join("restored");
        let mut restored = wallet(0);
        restored.save_as(&restored_file, password, Argon2Params::TEST)?;
        assert!(restore(&mut restored, &r.descriptor, &terms, &bad).is_err());
        assert!(restore(&mut restored, "bad", &terms, &refund).is_err());
        assert!(restored.contracts().is_empty());
        for _ in 0..2 {
            restore(&mut restored, &r.descriptor, &terms, &refund)?;
        }
        drop(restored);
        let mut restored = Wallet::open(&restored_file, password, None)?;
        assert_eq!(restored.contracts().len(), 1);
        validate_refund(&restored, &terms, &refund)?;

        // Only the in-memory TEST fixture sees the signed parent.
        let tx = funding.tx().clone();
        w.commit(funding);
        w.save()?;
        assert!(maximum(&w, RATE)? < before - COIN);
        node.submit_tx(&tx)?;
        confirm(&node, &mut [&mut w]);
        restored.sync(&node)?;
        assert_eq!(restored.balance().locked_in_contracts, COIN);
        w.save()?;
        drop(w);
        let w = Wallet::open(&file, password, None)?;
        assert_eq!(w.balance().locked_in_contracts, COIN);
        let contract = Contract::parse(&w, &r.descriptor)?;
        contract.saved(&w)?;
        assert!(super::super::reserved(&w, &r.destination));
        validate_refund(&w, &terms, &refund)?;
        assert!(w.dry_run(&refund, &node, None).is_err());
        let chain = node.chain();
        let before = TxContext::new(w.params(), w.next_height(), r.unlock - 1);
        let mature = TxContext::new(w.params(), w.next_height(), r.unlock);
        assert!(check_tx_full(&before, &chain, &TxOverlay::new(), &refund).is_err());
        let effects = check_tx_full(&mature, &chain, &TxOverlay::new(), &refund)?;
        assert_eq!(effects.fee, r.refund_fee);
        let mut overlay = TxOverlay::new();
        overlay.apply(&effects)?;
        assert!(check_tx_full(&mature, &chain, &overlay, &refund).is_err());
        Ok(())
    }
}
