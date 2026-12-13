//! One-way payment channel experiment. This module is compiled only into
//! tests. It uses a private, in-memory devnet and TEST wallets. There is no
//! live network transport, durable state, automatic settlement or UI.
//!
//! A confirmed deposit can be spent by both keys, or by the payer alone
//! from a refund height. Each update is a replacement candidate spending
//! the same deposit and paying a larger cumulative total to the merchant.
//! The merchant keeps the latest valid payer signature and signs only at
//! settlement. Until a settlement confirms it remains exposed to reorgs,
//! fee changes, loss of the latest state and a competing timeout refund.

use crate::plans::common::{
    COIN, NET, RATE, TestNode, advance, base, confirm, run, synced_with_gap,
};
use anyhow::{Context, Result, ensure};
use qubiqoin_core::{
    Hash32,
    policy::{Branch, Policy},
    sighash::SighashFlag,
    tx::{OutPoint, TxOut},
};
use qubiqoin_wallet_core::{
    ChainSource, Plan, PlanSpec, Psqt, SignOptions, Wallet, descriptor::Descriptor,
    psqt::SignerState, send::InputSpec, state::PendingStatus,
};
use std::time::Instant;

// Illustrative test parameters. The last blocks are reserved for settlement.
const SETTLEMENT_WINDOW: u64 = 4;
const MIN_CONFIRMATIONS: u64 = 2;

#[derive(Clone)]
struct Terms {
    payer: Hash32,
    merchant: Hash32,
    refund_at: u64,
    policy: Policy,
    joint: u8,
    refund: u8,
}

impl Terms {
    fn new(payer: Hash32, merchant: Hash32, refund_at: u64) -> Result<Self> {
        ensure!(
            payer != merchant && payer != [0; 32] && merchant != [0; 32],
            "Independent key IDs required"
        );
        let joint = Branch::threshold(2, &[payer, merchant]);
        let refund = Branch::threshold(1, &[payer]).with_after_height(refund_at);
        let policy = Policy::new(vec![joint.clone(), refund.clone()])?;
        Ok(Self {
            payer,
            merchant,
            refund_at,
            joint: policy
                .branch_index(&joint)
                .context("Missing settlement path")?,
            refund: policy
                .branch_index(&refund)
                .context("Missing refund path")?,
            policy,
        })
    }

    fn import_test_descriptor(&self, w: &mut Wallet) -> Result<()> {
        ensure!(w.network() == NET);
        let descriptor = Descriptor::Raw {
            policy: self.policy.encode(),
        }
        .encode(NET);
        let commitment = w.import_descriptor(&descriptor, "TEST channel", None)?;
        ensure!(commitment == self.policy.commitment());
        w.confirm_descriptor_backup(&commitment)?;
        Ok(())
    }
}

struct Channel {
    terms: Terms,
    point: OutPoint,
    capacity: u64,
    funding_height: u64,
    total: u64,
    latest: Option<Plan>,
}

impl Channel {
    fn open(
        terms: &Terms,
        point: OutPoint,
        capacity: u64,
        w: &Wallet,
        node: &TestNode,
    ) -> Result<Self> {
        let channel = Self {
            terms: terms.clone(),
            point,
            capacity,
            funding_height: node.utxo(&point)?.context("Unconfirmed deposit")?.height,
            total: 0,
            latest: None,
        };
        channel.check_deposit(w, node)?;
        channel.check_window(w)?;
        Ok(channel)
    }

    fn check_deposit(&self, w: &Wallet, node: &TestNode) -> Result<()> {
        let tip = node.tip()?;
        ensure!(
            w.network() == NET
                && w.state()
                    .scan
                    .recent
                    .last()
                    .is_some_and(|r| r.height == tip.height && r.hash == tip.hash),
            "Require a synced devnet wallet"
        );
        let coin = node
            .utxo(&self.point)?
            .context("Deposit spent or reorganized")?;
        let commitment = self.terms.policy.commitment();
        ensure!(
            coin.output
                == TxOut::Pay {
                    value: self.capacity,
                    commitment
                }
                && !coin.reward
                && coin.height == self.funding_height
                && w.next_height().saturating_sub(coin.height) >= MIN_CONFIRMATIONS,
            "Wrong or immature deposit"
        );
        ensure!(
            w.contract_outputs(&commitment)
                .iter()
                .any(|o| o.outpoint == self.point
                    && o.output == coin.output
                    && o.height == coin.height
                    && !o.reward),
            "Missing verified deposit"
        );
        ensure!(
            !w.pending()
                .iter()
                .any(|p| p.status == PendingStatus::Broadcast && p.tx.inputs.contains(&self.point)),
            "Spend pending"
        );
        Ok(())
    }

    fn check_window(&self, w: &Wallet) -> Result<()> {
        ensure!(
            w.next_height().saturating_add(SETTLEMENT_WINDOW) < self.terms.refund_at,
            "Stop taking payments and settle before the refund path opens"
        );
        Ok(())
    }

    fn require_role(&self, w: &Wallet, own: Hash32) -> Result<()> {
        let record = w
            .contracts()
            .iter()
            .find(|r| r.commitment == self.terms.policy.commitment())
            .context("Missing descriptor")?;
        ensure!(
            !w.is_locked()
                && !w.is_watch_only()
                && record.own_keys.len() == 1
                && record.own_keys[0].key_id == own
                && record.backup_confirmed,
            "Wrong signing wallet"
        );
        Ok(())
    }

    // No wallet-selected inputs. The two outputs and fee are determined
    // entirely by the confirmed deposit, negotiated rate and cumulative total.
    fn candidate(&self, w: &mut Wallet, node: &TestNode, total: u64) -> Result<Plan> {
        self.check_deposit(w, node)?;
        self.check_window(w)?;
        ensure!(
            total > self.total && total < self.capacity,
            "Invalid cumulative payment"
        );
        let outputs = vec![
            TxOut::Pay {
                value: total,
                commitment: Policy::single(self.terms.merchant)?.commitment(),
            },
            TxOut::Pay {
                value: 0,
                commitment: Policy::single(self.terms.payer)?.commitment(),
            },
        ];
        let input = InputSpec {
            outpoint: self.point,
            spent: TxOut::Pay {
                value: self.capacity,
                commitment: self.terms.policy.commitment(),
            },
            spent_height: self.funding_height,
            reward: false,
            policy: self.terms.policy.encode(),
            branch: self.terms.joint,
            preimage: None,
            sighash: SighashFlag::All,
            hints: Vec::new(),
            auths: Vec::new(),
            assumed_witness_len: 0,
        };
        let mut plan = w.plan(PlanSpec {
            required: vec![input],
            fund_from_wallet: false,
            sweep_into: Some(1),
            ..PlanSpec::pay(outputs, RATE)
        })?;
        for output in &mut plan.psqt.outputs {
            output.hint = None;
        }
        Ok(plan)
    }

    fn pay(&mut self, payer: &mut Wallet, node: &TestNode, total: u64) -> Result<Vec<u8>> {
        self.require_role(payer, self.terms.payer)?;
        let mut plan = self.candidate(payer, node, total)?;
        let report = payer.sign_psqt(
            &mut plan.psqt,
            &SignOptions {
                source: Some(node),
                ..Default::default()
            },
        )?;
        ensure!(report.signed == 1 && report.unverified_inputs.is_empty());
        self.total = total;
        Ok(plan.psqt.to_bytes())
    }

    fn accept(&mut self, merchant: &mut Wallet, node: &TestNode, bytes: &[u8]) -> Result<u64> {
        self.require_role(merchant, self.terms.merchant)?;
        ensure!(bytes.len() < 40 * 1024, "Unexpected channel message size");
        let message = Psqt::from_bytes(bytes)?;
        ensure!(message.tx.inputs == [self.point] && message.tx.outputs.len() == 2);
        let total = message.tx.outputs[0].value();
        let mut expected = self.candidate(merchant, node, total)?;
        let entry = &message.inputs[0];
        ensure!(
            entry.auths.len() == 1
                && entry.auths[0].sighash_flag == SighashFlag::All.to_u8()
                && entry.hints.is_empty()
                && message.outputs.iter().all(|o| o.hint.is_none())
        );
        let payer_index = self
            .terms
            .policy
            .branch(self.terms.joint)
            .and_then(|b| b.key_index(&self.terms.payer))
            .context("Missing payer key")?;
        // combine rejects a different domain, transaction, funding metadata,
        // requested sighash, policy or branch. Verify both signature components.
        expected.psqt.combine(&message)?;
        ensure!(
            expected.psqt.signer_states(0)? == [(payer_index, SignerState::Complete)],
            "Bad payer signature"
        );
        let increment = total - self.total;
        self.latest = Some(expected);
        self.total = total;
        Ok(increment)
    }

    fn settle(&self, merchant: &mut Wallet, node: &TestNode) -> Result<Hash32> {
        self.require_role(merchant, self.terms.merchant)?;
        self.check_deposit(merchant, node)?;
        ensure!(merchant.next_height() < self.terms.refund_at, "Refund race");
        let latest = self.latest.clone().context("No signed payment")?;
        Ok(merchant
            .execute(latest, node, &SignOptions::default())?
            .txid())
    }

    fn refund(&self, payer: &mut Wallet, node: &TestNode) -> Result<Hash32> {
        self.require_role(payer, self.terms.payer)?;
        self.check_deposit(payer, node)?;
        let paths = payer.spend_paths(&self.terms.policy.commitment(), Some(&self.point))?;
        ensure!(
            paths
                .iter()
                .any(|p| p.branch == self.terms.refund && p.spendable_now()),
            "Refund is still locked"
        );
        let address = Policy::single(self.terms.payer)?.commitment();
        let plan = payer.plan_contract_spend(&self.point, self.terms.refund, address, RATE)?;
        Ok(payer.execute(plan, node, &SignOptions::default())?.txid())
    }
}

#[test]
fn cumulative_payments_settlement_and_timeout_refund() -> Result<()> {
    let node = base().node.fork();
    let mut payer = synced_with_gap(0, 4, &node);
    let mut merchant = synced_with_gap(1, 4, &node);
    let a = payer.new_contract_key()?.key_id;
    let b = merchant.new_contract_key()?.key_id;
    let expiry = node.height() + 12;
    assert!(Terms::new(a, a, expiry).is_err());
    let terms = Terms::new(a, b, expiry)?;
    for w in [&mut payer, &mut merchant] {
        terms.import_test_descriptor(w)?;
    }
    let deposit = payer.fund_contract(&terms.policy.commitment(), COIN, RATE)?;
    let point = OutPoint {
        txid: run(&mut payer, deposit, &node).txid(),
        index: 0,
    };
    assert!(Channel::open(&terms, point, COIN, &payer, &node).is_err());
    confirm(&node, &mut [&mut payer, &mut merchant]);
    assert!(Channel::open(&terms, point, COIN, &merchant, &node).is_err());
    advance(&node, 1, &mut [&mut payer, &mut merchant]);
    assert!(Channel::open(&terms, point, COIN + 1, &merchant, &node).is_err());
    let mut outgoing = Channel::open(&terms, point, COIN, &payer, &node)?;
    let mut incoming = Channel::open(&terms, point, COIN, &merchant, &node)?;
    assert!(outgoing.refund(&mut payer, &node).is_err());
    assert!(outgoing.pay(&mut merchant, &node, COIN / 10).is_err());
    assert!(outgoing.pay(&mut payer, &node, COIN - 1).is_err());
    let mut previous = Vec::new();
    for total in [COIN / 10, COIN / 5, COIN / 5 + 1] {
        let before = incoming.total;
        let start = Instant::now();
        let bytes = outgoing.pay(&mut payer, &node, total)?;
        let signed = start.elapsed();
        let mut changed = Psqt::from_bytes(&bytes)?;
        changed.inputs[0].auths[0].slh_sig.as_mut().unwrap()[0] ^= 1;
        assert!(
            incoming
                .accept(&mut merchant, &node, &changed.to_bytes())
                .is_err()
        );
        let mut diverted = Psqt::from_bytes(&bytes)?;
        diverted.tx.outputs[0] = TxOut::Pay {
            value: total,
            commitment: [0xaa; 32],
        };
        assert!(
            incoming
                .accept(&mut merchant, &node, &diverted.to_bytes())
                .is_err()
        );
        assert_eq!(incoming.total, before);
        let start = Instant::now();
        let delta = incoming.accept(&mut merchant, &node, &bytes)?;
        let checked = start.elapsed();
        println!(
            "TEST channel · {} qubit cumulative · {} bytes · sign {:.3} ms · verify {:.3} ms · local total {:.3} ms",
            total,
            bytes.len(),
            signed.as_secs_f64() * 1000.,
            checked.as_secs_f64() * 1000.,
            (signed + checked).as_secs_f64() * 1000.
        );
        assert_eq!(delta, total - before);
        assert!(outgoing.pay(&mut payer, &node, total).is_err());
        assert!(incoming.accept(&mut merchant, &node, &bytes).is_err());
        if !previous.is_empty() {
            assert!(incoming.accept(&mut merchant, &node, &previous).is_err());
        }
        assert!(
            node.mempool().is_empty(),
            "Off-chain updates never broadcast"
        );
        previous = bytes;
    }
    let timeout = node.fork();
    let mut refund_wallet = synced_with_gap(0, 4, &timeout);
    terms.import_test_descriptor(&mut refund_wallet)?;
    refund_wallet.rescan_from(0);
    refund_wallet.sync(&timeout)?;
    advance(&node, 5, &mut [&mut payer, &mut merchant]);
    assert_eq!(payer.next_height() + SETTLEMENT_WINDOW, expiry);
    assert!(outgoing.pay(&mut payer, &node, COIN / 2).is_err());
    let settled = incoming.settle(&mut merchant, &node)?;
    assert_eq!(node.mempool().len(), 1);
    assert_eq!(
        node.mempool()[0].outputs[0],
        TxOut::Pay {
            value: COIN / 5 + 1,
            commitment: Policy::single(b)?.commitment(),
        }
    );
    assert!(incoming.settle(&mut merchant, &node).is_err());
    confirm(&node, &mut [&mut payer, &mut merchant]);
    assert!(node.utxo(&point)?.is_none());
    assert_eq!(
        node.utxo(&OutPoint {
            txid: settled,
            index: 0
        })?
        .unwrap()
        .output
        .value(),
        incoming.total
    );
    assert!(outgoing.refund(&mut payer, &node).is_err());

    // Alternate history where the merchant never settles.
    advance(&timeout, 8, &mut [&mut refund_wallet]);
    assert_eq!(refund_wallet.next_height(), expiry - 1);
    assert!(outgoing.refund(&mut refund_wallet, &timeout).is_err());
    advance(&timeout, 1, &mut [&mut refund_wallet]);
    let refund = outgoing.refund(&mut refund_wallet, &timeout)?;
    confirm(&timeout, &mut [&mut refund_wallet]);
    assert!(timeout.utxo(&point)?.is_none());
    assert_eq!(
        timeout
            .utxo(&OutPoint {
                txid: refund,
                index: 0
            })?
            .unwrap()
            .output
            .commitment(),
        Some(&Policy::single(a)?.commitment())
    );
    Ok(())
}
