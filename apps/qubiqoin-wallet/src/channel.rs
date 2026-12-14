//! One-way payment channel experiment. This module is compiled only into
//! tests. It uses a private, in-memory devnet and TEST wallets. There is no
//! live transport, permanent state, automatic settlement or UI. The voucher
//! test connects a single loopback pair and writes a temporary encrypted file.
//!
//! A confirmed deposit can be spent by both keys, or by the payer alone
//! from a refund height. Each update is a replacement candidate spending
//! the same deposit and paying a larger cumulative total to the merchant.
//! The merchant keeps the latest valid payer signature and signs only at
//! settlement. Until a settlement confirms it remains exposed to reorgs,
//! fee changes, loss of the latest state and a competing timeout refund.
//! The fixed-price variant below pre-signs privately held cumulative PSQTs.
//! See docs/spec/fast-vouchers.md for the checkout and restart assumptions.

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
use qubiqoin_crypto::{hash::sha256, kdf::Argon2Params};
use qubiqoin_wallet_core::{
    ChainSource, Plan, PlanSpec, Psqt, SignOptions, Wallet,
    descriptor::Descriptor,
    file::{FileKey, read_file},
    psqt::SignerState,
    send::InputSpec,
    state::PendingStatus,
};
use std::{
    collections::VecDeque,
    io::{Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::Path,
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

// Illustrative test parameters. The last blocks are reserved for settlement.
const SETTLEMENT_WINDOW: u64 = 4;
const MIN_CONFIRMATIONS: u64 = 2;
const MAX_WIRE: usize = 40 * 1024;
const RECEIPT_MAGIC: &[u8] = b"TEST-qubiqoin-voucher-v1";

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

#[derive(Clone)]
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
        let channel = Self::observe(terms, point, capacity, w, node)?;
        channel.check_window(w)?;
        Ok(channel)
    }

    // A merchant may need to recover its last receipt during the reserved
    // settlement window. It must still refuse any additional payments then.
    fn observe(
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
        ensure!(w.next_height() < terms.refund_at, "Refund race");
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
            !node
                .mempool()
                .iter()
                .any(|tx| tx.inputs.contains(&self.point))
                && !w
                    .pending()
                    .iter()
                    .any(|p| p.status == PendingStatus::Broadcast
                        && p.tx.inputs.contains(&self.point)),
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
        self.check_window(payer)?;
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
        self.check_window(merchant)?;
        self.verify_and_install(merchant, node, bytes, None)
    }

    fn verify_and_install(
        &mut self,
        merchant: &mut Wallet,
        node: &TestNode,
        bytes: &[u8],
        expected_total: Option<u64>,
    ) -> Result<u64> {
        self.require_role(merchant, self.terms.merchant)?;
        ensure!(bytes.len() < MAX_WIRE, "Unexpected channel message size");
        let message = Psqt::from_bytes(bytes)?;
        ensure!(
            message.tx.inputs == [self.point]
                && message.inputs.len() == 1
                && message.tx.outputs.len() == 2
                && message.outputs.len() == 2
        );
        let total = message.tx.outputs[0].value();
        ensure!(
            expected_total.is_none_or(|expected| total == expected),
            "Unexpected cumulative voucher"
        );
        let mut expected = self.candidate(merchant, node, total)?;
        let entry = &message.inputs[0];
        ensure!(
            entry.auths.len() == 1
                && entry.auths[0].sighash_flag == SighashFlag::All.to_u8()
                && entry.preimage.is_none()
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

// Every state is a mutually exclusive settlement of one deposit. A voucher
// is a complete payer-signed PSQT, never a private key or a bearer coin.
#[derive(Clone, Copy)]
struct Schedule {
    price: u64,
    count: u64,
}

impl Schedule {
    fn check(self, capacity: u64) -> Result<()> {
        ensure!((1..=16).contains(&self.count) && self.price > 0);
        ensure!(
            self.price
                .checked_mul(self.count)
                .is_some_and(|max| max < capacity),
            "Invalid voucher schedule"
        );
        Ok(())
    }

    fn cumulative(self, number: u64) -> Result<u64> {
        ensure!((1..=self.count).contains(&number), "No such voucher");
        self.price.checked_mul(number).context("Amount overflow")
    }
}

// A test fixture in private payer memory. Each state is independently
// spendable WITH the merchant signature. Exposing the batch is unsafe.
struct PrivateVouchers {
    outgoing: Channel,
    held: VecDeque<Zeroizing<Vec<u8>>>,
}

impl PrivateVouchers {
    fn prepare(
        mut outgoing: Channel,
        schedule: Schedule,
        payer: &mut Wallet,
        node: &TestNode,
    ) -> Result<Self> {
        schedule.check(outgoing.capacity)?;
        ensure!(outgoing.total == 0);
        let mut held = VecDeque::new();
        for number in 1..=schedule.count {
            let total = schedule.cumulative(number)?;
            let signed = outgoing.pay(payer, node, total)?;
            held.push_back(Zeroizing::new(signed));
        }
        Ok(Self { outgoing, held })
    }

    // Re-reading before acknowledgement returns the same bytes. The test
    // harness plays the part of a trusted, synchronous acknowledgement.
    fn next(&self, payer: &Wallet, node: &TestNode) -> Result<&[u8]> {
        self.outgoing.check_window(payer)?;
        self.outgoing
            .require_role(payer, self.outgoing.terms.payer)?;
        self.outgoing.check_deposit(payer, node)?;
        Ok(self.held.front().context("No vouchers left")?.as_slice())
    }

    fn acknowledge(&mut self) -> Result<()> {
        self.held.pop_front().context("No vouchers left")?;
        Ok(())
    }
}

#[derive(Clone)]
struct Checkout {
    channel: Channel,
    schedule: Schedule,
}

impl Checkout {
    fn start(channel: Channel, schedule: Schedule) -> Result<Self> {
        schedule.check(channel.capacity)?;
        ensure!(channel.total == 0);
        Ok(Self { channel, schedule })
    }

    fn accept(&mut self, merchant: &mut Wallet, node: &TestNode, wire: &[u8]) -> Result<u64> {
        self.channel.check_window(merchant)?;
        let number = self.channel.total / self.schedule.price + 1;
        let expected = self.schedule.cumulative(number)?;
        self.channel
            .verify_and_install(merchant, node, wire, Some(expected))
    }

    fn checkpoint(&self) -> Result<Vec<u8>> {
        let latest = self
            .channel
            .latest
            .as_ref()
            .context("No voucher accepted")?;
        Ok(latest.psqt.to_bytes())
    }

    // Stage a verified state so a failed encrypted write grants no credit.
    fn persist(
        &mut self,
        merchant: &mut Wallet,
        node: &TestNode,
        wire: &[u8],
        key: &FileKey,
        path: &Path,
    ) -> Result<(u64, Duration)> {
        let start = Instant::now();
        let mut staged = self.clone();
        let amount = staged.accept(merchant, node, wire)?;
        let verified = start.elapsed();
        key.save(RECEIPT_MAGIC, path, &staged.checkpoint()?)?;
        *self = staged;
        Ok((amount, verified))
    }

    // Replay a stored PSQT from scratch against the original funding terms
    // and an independently trusted order number. Never issue goods on restore.
    fn recover(
        mut self,
        merchant: &mut Wallet,
        node: &TestNode,
        trusted_number: u64,
        stored: &[u8],
    ) -> Result<Self> {
        ensure!(self.channel.total == 0);
        ensure!(merchant.next_height() < self.channel.terms.refund_at);
        let expected = self.schedule.cumulative(trusted_number)?;
        self.channel
            .verify_and_install(merchant, node, stored, Some(expected))?;
        Ok(self)
    }
}

// Only our exact pair may exchange test data. Close the ephemeral listener
// before handing either socket to the harness. Fail closed on any other peer.
fn loopback_pair() -> Result<(TcpStream, TcpStream)> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let address = listener.local_addr()?;
    let client = TcpStream::connect_timeout(&address, Duration::from_secs(5))?;
    let (server, peer) = listener.accept()?;
    drop(listener);
    ensure!(peer.ip().is_loopback() && peer == client.local_addr()?);
    ensure!(client.peer_addr()? == address && server.local_addr()? == address);
    for socket in [&client, &server] {
        socket.set_read_timeout(Some(Duration::from_secs(5)))?;
        socket.set_write_timeout(Some(Duration::from_secs(5)))?;
        socket.set_nodelay(true)?;
    }
    Ok((client, server))
}

fn receive_wire(server: &mut TcpStream) -> Result<Zeroizing<Vec<u8>>> {
    let mut prefix = [0u8; 4];
    server.read_exact(&mut prefix)?;
    let len = u32::from_be_bytes(prefix) as usize;
    ensure!((1..MAX_WIRE).contains(&len), "Invalid frame size");
    let mut bytes = Zeroizing::new(vec![0u8; len]);
    server.read_exact(&mut bytes)?;
    Ok(bytes)
}

#[test]
fn fast_vouchers_checkout_recovery_and_respend() -> Result<()> {
    let node = base().node.fork();
    let mut payer = synced_with_gap(0, 4, &node);
    // Wallet 3 has no coins from mining. Its only input later is the receipt.
    let mut merchant = synced_with_gap(3, 4, &node);
    assert_eq!(merchant.spendable_balance(), 0);
    let payer_id = payer.new_contract_key()?.key_id;
    let merchant_id = merchant.new_contract_key()?.key_id;
    let expiry = node.height() + 14;
    let terms = Terms::new(payer_id, merchant_id, expiry)?;
    for w in [&mut payer, &mut merchant] {
        terms.import_test_descriptor(w)?;
    }
    let deposit = payer.fund_contract(&terms.policy.commitment(), COIN, RATE)?;
    let point = OutPoint {
        txid: run(&mut payer, deposit, &node).txid(),
        index: 0,
    };
    confirm(&node, &mut [&mut payer, &mut merchant]);
    assert!(Channel::open(&terms, point, COIN, &merchant, &node).is_err());
    advance(&node, 1, &mut [&mut payer, &mut merchant]);

    let schedule = Schedule {
        price: COIN / 20,
        count: 8,
    };
    assert!(
        Schedule {
            price: u64::MAX,
            count: 2
        }
        .check(COIN)
        .is_err()
    );
    assert!(
        Schedule {
            price: 1,
            count: 17
        }
        .check(COIN)
        .is_err()
    );
    assert!(schedule.cumulative(0).is_err());
    assert!(schedule.cumulative(9).is_err());
    let outgoing = Channel::open(&terms, point, COIN, &payer, &node)?;
    let incoming = Channel::open(&terms, point, COIN, &merchant, &node)?;
    let mut desk = Checkout::start(incoming, schedule)?;
    let prepare = Instant::now();
    let mut batch = PrivateVouchers::prepare(outgoing, schedule, &mut payer, &node)?;
    let elapsed = prepare.elapsed();
    let wire_len = batch.next(&payer, &node)?.len();
    println!(
        "TEST vouchers: {} prepared in {:.3} ms, {} bytes each, {} total bytes",
        schedule.count,
        elapsed.as_secs_f64() * 1000.,
        wire_len,
        batch.held.iter().map(|v| v.len()).sum::<usize>()
    );
    assert_eq!(batch.held.len(), schedule.count as usize);
    assert!(node.mempool().is_empty());

    // An adversarial sender can send valid signatures in the wrong order.
    // Reject skipped states even when they would pay MORE than this invoice.
    assert!(desk.accept(&mut merchant, &node, &batch.held[1]).is_err());
    let first = batch.next(&payer, &node)?;
    assert!(desk.accept(&mut merchant, &node, &first[..64]).is_err());
    assert!(
        desk.accept(&mut merchant, &node, &vec![0; 40 * 1024])
            .is_err()
    );
    let mut damaged = Psqt::from_bytes(first)?;
    damaged.inputs[0].auths[0].ml_sig.as_mut().unwrap()[0] ^= 1;
    assert!(
        desk.accept(&mut merchant, &node, &damaged.to_bytes())
            .is_err()
    );
    assert_eq!(desk.channel.total, 0);
    assert!(desk.checkpoint().is_err());

    let without_funding = node.fork();
    without_funding.undo(2);
    let mut reorged = synced_with_gap(3, 4, &without_funding);
    terms.import_test_descriptor(&mut reorged)?;
    assert!(desk.accept(&mut reorged, &without_funding, first).is_err());
    assert_eq!(desk.channel.total, 0);
    advance(&node, 1, &mut []);
    assert!(desk.accept(&mut merchant, &node, first).is_err());
    assert!(batch.next(&payer, &node).is_err());
    payer.sync(&node)?;
    merchant.sync(&node)?;

    let temp = tempfile::tempdir()?;
    let path = temp.path().join("checkout.test");
    let password = Zeroizing::new(hex::encode(rand::random::<[u8; 32]>()));
    let mut key = FileKey::from_password(&password, Argon2Params::STRONG)?;
    let failed = temp.path().join("missing").join("receipt.test");
    assert!(
        desk.persist(&mut merchant, &node, first, &key, &failed)
            .is_err()
    );
    assert_eq!(desk.channel.total, 0);
    assert!(!failed.exists());
    let (mut client, mut server) = loopback_pair()?;
    client.write_all(&(MAX_WIRE as u32).to_be_bytes())?;
    assert!(receive_wire(&mut server).is_err());
    let restore = |merchant: &mut Wallet, number, wire: &[u8]| -> Result<Checkout> {
        let observed = Channel::observe(&terms, point, COIN, merchant, &node)?;
        Checkout::start(observed, schedule)?.recover(merchant, &node, number, wire)
    };
    let mut previous = Vec::new();
    let mut checks = Vec::new();
    let mut checkouts = Vec::new();
    // Leave two future states unused. No payer signature is made in this loop.
    let sales = 6;
    for number in 1..=sales {
        let start = Instant::now();
        let wire = batch.next(&payer, &node)?;
        let (accepted, verified, end_to_end) = std::thread::scope(|scope| -> Result<_> {
            let sender = scope.spawn(|| -> Result<Duration> {
                client.write_all(&(wire.len() as u32).to_be_bytes())?;
                client.write_all(wire)?;
                let mut ack = [0u8; 32];
                client.read_exact(&mut ack)?;
                ensure!(ack == sha256(wire), "Mismatched receipt");
                Ok(start.elapsed())
            });
            let received = receive_wire(&mut server)?;
            let (amount, checked) = desk.persist(&mut merchant, &node, &received, &key, &path)?;
            // Echo the exact frame digest only after encrypted atomic save.
            // This is correlation on a pinned test socket, not a signed ACK.
            server.write_all(&sha256(&received))?;
            let elapsed = sender.join().expect("checkout sender")?;
            Ok((amount, checked, elapsed))
        })?;
        checks.push(verified.as_secs_f64() * 1000.);
        checkouts.push(end_to_end.as_secs_f64() * 1000.);
        assert_eq!(accepted, schedule.price);
        assert_eq!(desk.channel.total, schedule.cumulative(number)?);
        assert_eq!(wire.len(), wire_len);
        assert_eq!(merchant.spendable_balance(), 0);
        assert!(node.mempool().is_empty());
        let durable = desk.checkpoint()?;
        assert!(desk.accept(&mut merchant, &node, wire).is_err());
        if number > 1 {
            assert!(desk.accept(&mut merchant, &node, &previous).is_err());
        }
        assert_eq!(desk.checkpoint()?, durable);
        if number == 3 {
            drop(desk);
            drop(merchant);
            drop(key);
            merchant = synced_with_gap(3, 4, &node);
            terms.import_test_descriptor(&mut merchant)?;
            merchant.rescan_from(0);
            merchant.sync(&node)?;
            assert!(restore(&mut merchant, number, &previous).is_err());
            assert!(restore(&mut merchant, number, &durable[..128]).is_err());
            let mut encrypted = read_file(&path)?;
            let (unlocked, stored) =
                FileKey::open_with_password(RECEIPT_MAGIC, &encrypted, &password)?;
            key = unlocked;
            assert_eq!(stored.as_slice(), durable);
            *encrypted.last_mut().unwrap() ^= 1;
            assert!(FileKey::open_with_password(RECEIPT_MAGIC, &encrypted, &password).is_err());
            desk = restore(&mut merchant, number, &stored)?;
            assert_eq!(desk.channel.total, schedule.cumulative(number)?);
            assert!(desk.accept(&mut merchant, &node, wire).is_err());
        }
        previous = durable;
        batch.acknowledge()?;
    }
    println!("TEST vouchers: receive incl decode+check (ms) {checks:.3?}");
    println!(
        "TEST vouchers: loopback checkout through encrypted save and ACK (ms) {checkouts:.3?}"
    );
    checkouts.sort_by(f64::total_cmp);
    let middle = checkouts.len() / 2;
    let median = (checkouts[middle - 1] + checkouts[middle]) / 2.;
    println!(
        "TEST vouchers: median {median:.3} ms, worst {:.3} ms",
        checkouts.last().unwrap()
    );
    drop((client, server, key));
    assert_eq!(batch.held.len(), 2);
    let before_cutoff = batch.next(&payer, &node)?;
    let remaining = expiry - SETTLEMENT_WINDOW - merchant.next_height();
    advance(&node, remaining, &mut [&mut merchant, &mut payer]);
    assert_eq!(merchant.next_height() + SETTLEMENT_WINDOW, expiry);
    assert!(batch.next(&payer, &node).is_err());
    assert!(desk.accept(&mut merchant, &node, before_cutoff).is_err());
    assert_eq!(desk.checkpoint()?, previous);
    drop(batch);
    drop(payer);
    drop(desk);

    // The settlement reserve still permits recovery but no further checkout.
    let (_, stored) = FileKey::open_with_password(RECEIPT_MAGIC, &read_file(&path)?, &password)?;
    assert_eq!(stored.as_slice(), previous);
    let desk = restore(&mut merchant, sales, &stored)?;
    let refund_race = node.fork();
    let mut late = synced_with_gap(3, 4, &refund_race);
    terms.import_test_descriptor(&mut late)?;
    late.rescan_from(0);
    late.sync(&refund_race)?;
    advance(&refund_race, SETTLEMENT_WINDOW, &mut [&mut late]);
    assert_eq!(late.next_height(), expiry);
    assert!(desk.channel.settle(&mut late, &refund_race).is_err());
    assert!(refund_race.mempool().is_empty());

    let start = Instant::now();
    let closed = desk.channel.settle(&mut merchant, &node)?;
    println!(
        "TEST vouchers: merchant signing + local relay {:.3} ms",
        start.elapsed().as_secs_f64() * 1000.
    );
    let earned = schedule.cumulative(sales)?;
    assert_eq!(node.mempool().len(), 1);
    assert_eq!(node.mempool()[0].inputs, [point]);
    assert_eq!(
        node.mempool()[0].outputs[0],
        TxOut::Pay {
            value: earned,
            commitment: Policy::single(merchant_id)?.commitment(),
        }
    );
    confirm(&node, &mut [&mut merchant]);
    assert!(node.utxo(&point)?.is_none());
    assert_eq!(merchant.spendable_balance(), earned);
    let receipt = OutPoint {
        txid: closed,
        index: 0,
    };
    assert_eq!(
        node.utxo(&receipt)?
            .context("Settlement missing")?
            .output
            .value(),
        earned
    );

    let mut spend = PlanSpec::pay(
        vec![TxOut::Pay {
            value: 0,
            commitment: base().miners[2],
        }],
        RATE,
    );
    spend.coins = Some(vec![receipt]);
    spend.sweep_into = Some(0);
    let onward = merchant.plan(spend)?;
    assert_eq!(onward.psqt.tx.inputs, [receipt]);
    let proceeds = earned - onward.fee;
    let spent = run(&mut merchant, onward, &node).txid();
    confirm(&node, &mut [&mut merchant]);
    assert!(node.utxo(&receipt)?.is_none());
    assert_eq!(merchant.spendable_balance(), 0);
    let final_coin = node
        .utxo(&OutPoint {
            txid: spent,
            index: 0,
        })?
        .context("Onward payment missing")?;
    assert_eq!(
        final_coin.output,
        TxOut::Pay {
            value: proceeds,
            commitment: base().miners[2]
        }
    );
    assert!(node.mempool().is_empty());
    Ok(())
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
