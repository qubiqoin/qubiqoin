//! One-way payment channel experiment. This module is compiled only into
//! tests. It uses a private, in-memory devnet and TEST wallets. There is no
//! live transport, permanent state, automatic settlement or UI. The voucher
//! tests use loopback pairs and temporary encrypted files.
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
use qubiqoin_crypto::{aead, hash::sha256, kdf::Argon2Params};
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
    path::{Path, PathBuf},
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
    schedule: Schedule,
    pending: Option<Hash32>,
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
        Ok(Self {
            outgoing,
            held,
            schedule,
            pending: None,
        })
    }

    // Re-reading before acknowledgement returns the same bytes.
    fn next(&self, payer: &Wallet, node: &TestNode) -> Result<&[u8]> {
        self.outgoing.check_window(payer)?;
        self.outgoing
            .require_role(payer, self.outgoing.terms.payer)?;
        self.outgoing.check_deposit(payer, node)?;
        Ok(self.held.front().context("No vouchers left")?.as_slice())
    }

    fn begin(&mut self, payer: &Wallet, node: &TestNode, number: u64) -> Result<&[u8]> {
        let next = self.schedule.count - self.held.len() as u64 + 1;
        ensure!(number == next, "Resolve the current voucher first");
        let digest = sha256(self.next(payer, node)?);
        ensure!(self.pending.is_none_or(|id| id == digest));
        self.pending = Some(digest);
        Ok(self.held.front().context("Missing voucher")?.as_slice())
    }

    fn acknowledge(&mut self, digest: Hash32) -> Result<()> {
        ensure!(
            self.pending == Some(digest),
            "No matching payment in flight"
        );
        self.held.pop_front().context("No vouchers left")?;
        self.pending = None;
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
        // If a response was lost, repeat the durable write and ACK only for
        // the exact last verified state. Never credit or deliver it twice.
        let amount = if staged.channel.latest.is_some() && staged.checkpoint()? == wire {
            staged.channel.check_window(merchant)?;
            staged
                .channel
                .require_role(merchant, staged.channel.terms.merchant)?;
            staged.channel.check_deposit(merchant, node)?;
            0
        } else {
            staged.accept(merchant, node, wire)?
        };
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

// Use a fresh random session secret for this pair of test sockets only.
// The harness hands it to both ends. There is no identity exchange here.
struct TestLink {
    client: TcpStream,
    server: TcpStream,
    secret: Zeroizing<[u8; 32]>,
}

#[derive(Clone, Copy)]
enum Ack {
    Deliver,
    Drop,
    Corrupt,
    WrongRequest,
}

const PAYMENT: &[u8] = b"QUBIQOIN/TEST/private-voucher/payment/v1";
const RESPONSE: &[u8] = b"QUBIQOIN/TEST/private-voucher/response/v1";

fn write_frame(
    socket: &mut TcpStream,
    key: &[u8; 32],
    context: &[u8],
    plain: &[u8],
    corrupt: bool,
) -> Result<Hash32> {
    let nonce = rand::random::<[u8; aead::NONCE_LEN]>();
    let mut packet = nonce.to_vec();
    packet.extend_from_slice(&aead::seal(key, &nonce, context, plain));
    ensure!(packet.len() < MAX_WIRE);
    if corrupt {
        *packet.last_mut().unwrap() ^= 1;
    }
    socket.write_all(&(packet.len() as u32).to_be_bytes())?;
    socket.write_all(&packet)?;
    Ok(sha256(&packet))
}

fn read_frame(
    socket: &mut TcpStream,
    key: &[u8; 32],
    context: &[u8],
) -> Result<(Zeroizing<Vec<u8>>, Hash32)> {
    let frame = receive_wire(socket)?;
    ensure!(frame.len() >= aead::NONCE_LEN + aead::TAG_LEN);
    let (nonce, sealed) = frame.split_at(aead::NONCE_LEN);
    let bytes = aead::open(key, nonce.try_into()?, context, sealed)
        .map_err(|_| anyhow::anyhow!("Invalid test frame"))?;
    Ok((Zeroizing::new(bytes), sha256(&frame)))
}

impl TestLink {
    fn new() -> Result<Self> {
        let (client, server) = loopback_pair()?;
        Ok(Self {
            client,
            server,
            secret: Zeroizing::new(rand::random()),
        })
    }

    fn exchange<T>(
        &mut self,
        wire: &[u8],
        ack: Ack,
        record: impl FnOnce(&[u8]) -> Result<T>,
    ) -> Result<(T, Hash32)> {
        let Self {
            client,
            server,
            secret,
        } = self;
        let key: &[u8; 32] = secret;
        if matches!(ack, Ack::Drop) {
            client.set_read_timeout(Some(Duration::from_millis(150)))?;
        }
        std::thread::scope(|scope| -> Result<_> {
            let sender = scope.spawn(|| -> Result<Hash32> {
                let request = write_frame(client, key, PAYMENT, wire, false)?;
                let (receipt, _) = read_frame(client, key, RESPONSE)?;
                // The digest includes the fresh nonce, so an earlier ACK for
                // the same voucher cannot acknowledge this attempt.
                ensure!(receipt.as_slice() == request, "Wrong request acknowledged");
                Ok(sha256(wire))
            });
            let (received, mut digest) = read_frame(server, key, PAYMENT)?;
            let result = record(&received)?;
            if !matches!(ack, Ack::Drop) {
                if matches!(ack, Ack::WrongRequest) {
                    digest[0] ^= 1;
                }
                write_frame(server, key, RESPONSE, &digest, matches!(ack, Ack::Corrupt))?;
            }
            Ok((result, sender.join().expect("checkout sender")?))
        })
    }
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
    let mut link = TestLink::new()?;
    link.client.write_all(&(MAX_WIRE as u32).to_be_bytes())?;
    assert!(receive_wire(&mut link.server).is_err());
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
        let wire = batch.begin(&payer, &node, number)?;
        let ((accepted, verified), digest) = link.exchange(wire, Ack::Deliver, |received| {
            desk.persist(&mut merchant, &node, received, &key, &path)
        })?;
        let end_to_end = start.elapsed();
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
        batch.acknowledge(digest)?;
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
    drop((link, key));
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

// This test pays C from B's separately funded channel. It neither spends
// the unconfirmed A→B output nor makes the two sales atomic.
const ROUTE_CAPACITY: u64 = COIN / 10;
const ROUTE_SCHEDULE: Schedule = Schedule {
    price: COIN / 100,
    count: 6,
};

struct Deposit {
    terms: Terms,
    point: OutPoint,
    opening_fee: u64,
}

impl Deposit {
    fn fund(from: &mut Wallet, to: &mut Wallet, node: &TestNode, refund: u64) -> Result<Self> {
        let terms = Terms::new(
            from.new_contract_key()?.key_id,
            to.new_contract_key()?.key_id,
            refund,
        )?;
        terms.import_test_descriptor(from)?;
        terms.import_test_descriptor(to)?;
        let plan = from.fund_contract(&terms.policy.commitment(), ROUTE_CAPACITY, RATE)?;
        let opening_fee = plan.fee;
        let point = OutPoint {
            txid: run(from, plan, node).txid(),
            index: 0,
        };
        Ok(Self {
            terms,
            point,
            opening_fee,
        })
    }

    fn channel(&self, w: &Wallet, node: &TestNode) -> Result<Channel> {
        Channel::open(&self.terms, self.point, ROUTE_CAPACITY, w, node)
    }
}

struct Hop {
    batch: PrivateVouchers,
    desk: Checkout,
    link: TestLink,
    key: FileKey,
    path: PathBuf,
}

impl Hop {
    fn prepare(
        deposit: &Deposit,
        payer: &mut Wallet,
        merchant: &Wallet,
        node: &TestNode,
        path: PathBuf,
        password: &str,
    ) -> Result<Self> {
        let outgoing = deposit.channel(payer, node)?;
        Ok(Self {
            batch: PrivateVouchers::prepare(outgoing, ROUTE_SCHEDULE, payer, node)?,
            desk: Checkout::start(deposit.channel(merchant, node)?, ROUTE_SCHEDULE)?,
            link: TestLink::new()?,
            key: FileKey::from_password(password, Argon2Params::STRONG)?,
            path,
        })
    }

    fn send(
        &mut self,
        payer: &Wallet,
        merchant: &mut Wallet,
        node: &TestNode,
        number: u64,
        fault: Ack,
    ) -> Result<u64> {
        let wire = self.batch.begin(payer, node, number)?;
        let ((amount, _), digest) = self.link.exchange(wire, fault, |received| {
            self.desk
                .persist(merchant, node, received, &self.key, &self.path)
        })?;
        self.batch.acknowledge(digest)?;
        Ok(amount)
    }

    // B permits at most one corresponding onward payment per accepted A→B
    // state. Losing the C acknowledgement cannot free that reservation.
    fn forward(
        &mut self,
        inbound: &Checkout,
        b: &Wallet,
        c: &mut Wallet,
        node: &TestNode,
        number: u64,
    ) -> Result<u64> {
        inbound
            .channel
            .require_role(b, inbound.channel.terms.merchant)?;
        inbound.channel.check_deposit(b, node)?;
        inbound.channel.check_window(b)?;
        ensure!(inbound.channel.point != self.batch.outgoing.point);
        ensure!(
            self.batch.schedule.cumulative(number)? <= inbound.channel.total,
            "Insufficient verified inbound value"
        );
        self.send(b, c, node, number, Ack::Deliver)
    }
}

fn claim_and_repay(
    desk: &Checkout,
    beneficiary: &mut Wallet,
    node: &TestNode,
    expected: u64,
) -> Result<(u64, u64)> {
    let channel = &desk.channel;
    assert_eq!(channel.total, expected);
    let fee = channel.latest.as_ref().context("Missing final state")?.fee;
    let close = channel.settle(beneficiary, node)?;
    assert_eq!(node.mempool().len(), 1);
    assert_eq!(node.mempool()[0].inputs, [channel.point]);
    confirm(node, &mut [beneficiary]);
    assert!(node.utxo(&channel.point)?.is_none());
    let output = OutPoint {
        txid: close,
        index: 0,
    };
    assert_eq!(
        node.utxo(&output)?
            .context("Missing merchant output")?
            .output,
        TxOut::Pay {
            value: expected,
            commitment: Policy::single(channel.terms.merchant)?.commitment()
        }
    );
    let change = OutPoint {
        txid: close,
        index: 1,
    };
    assert_eq!(
        node.utxo(&change)?.context("Missing payer change")?.output,
        TxOut::Pay {
            value: channel.capacity - expected - fee,
            commitment: Policy::single(channel.terms.payer)?.commitment()
        }
    );

    // Coin control prevents any unrelated balance of B funding this test.
    let mut spec = PlanSpec::pay(
        vec![TxOut::Pay {
            value: 0,
            commitment: base().miners[2],
        }],
        RATE,
    );
    spec.coins = Some(vec![output]);
    spec.sweep_into = Some(0);
    let plan = beneficiary.plan(spec)?;
    assert_eq!(plan.psqt.tx.inputs, [output]);
    let spend_fee = plan.fee;
    let spent = OutPoint {
        txid: run(beneficiary, plan, node).txid(),
        index: 0,
    };
    confirm(node, &mut [beneficiary]);
    assert!(node.utxo(&output)?.is_none());
    assert_eq!(
        node.utxo(&spent)?.context("Missing onward payment")?.output,
        TxOut::Pay {
            value: expected - spend_fee,
            commitment: base().miners[2]
        }
    );
    Ok((fee, spend_fee))
}

#[test]
fn forward_before_settlement_and_retry_after_lost_ack() -> Result<()> {
    let node = base().node.fork();
    let mut a = synced_with_gap(0, 5, &node);
    let mut b = synced_with_gap(1, 5, &node);
    let mut c = synced_with_gap(3, 5, &node);
    let first = Deposit::fund(&mut a, &mut b, &node, node.height() + 20)?;
    let second = Deposit::fund(&mut b, &mut c, &node, node.height() + 14)?;
    assert_ne!(first.point, second.point);
    assert_eq!(node.mempool().len(), 2);
    confirm(&node, &mut [&mut a, &mut b, &mut c]);
    advance(&node, 1, &mut [&mut a, &mut b, &mut c]);

    let dir = tempfile::tempdir()?;
    let b_path = dir.path().join("b.test");
    let b_password = Zeroizing::new(hex::encode(rand::random::<[u8; 32]>()));
    let c_password = Zeroizing::new(hex::encode(rand::random::<[u8; 32]>()));
    let start = Instant::now();
    let mut ab = Hop::prepare(&first, &mut a, &b, &node, b_path.clone(), &b_password)?;
    let mut bc = Hop::prepare(
        &second,
        &mut b,
        &c,
        &node,
        dir.path().join("c.test"),
        &c_password,
    )?;
    println!(
        "TEST two hops: prepare 2 x {} incl file unlock {:.3} ms",
        ROUTE_SCHEDULE.count,
        start.elapsed().as_secs_f64() * 1000.
    );
    let height = node.height();
    let price = ROUTE_SCHEDULE.price;
    assert!(bc.forward(&ab.desk, &b, &mut c, &node, 1).is_err());
    assert!(bc.batch.pending.is_none());

    // A times out even though B durably recorded the first sale.
    let start = Instant::now();
    let error = ab.send(&a, &mut b, &node, 1, Ack::Drop).unwrap_err();
    assert!(matches!(
        error
            .downcast_ref::<std::io::Error>()
            .map(std::io::Error::kind),
        Some(std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock)
    ));
    let timed_out = start.elapsed();
    let pending = ab.batch.pending.context("Missing reservation")?;
    assert_eq!(ab.desk.channel.total, price);
    assert!(ab.batch.begin(&a, &node, 2).is_err());
    assert!(ab.batch.acknowledge([0; 32]).is_err());

    // Recreate receiver state from disk before a reconnect. The test ledger
    // independently remembers the accepted order number.
    let (key, saved) =
        FileKey::open_with_password(RECEIPT_MAGIC, &read_file(&b_path)?, &b_password)?;
    ab.key = key;
    ab.desk = Checkout::start(first.channel(&b, &node)?, ROUTE_SCHEDULE)?
        .recover(&mut b, &node, 1, &saved)?;
    for fault in [Ack::Corrupt, Ack::WrongRequest] {
        ab.link = TestLink::new()?;
        assert!(ab.send(&a, &mut b, &node, 1, fault).is_err());
        assert_eq!(ab.batch.pending, Some(pending));
        assert_eq!(ab.desk.channel.total, price);
    }
    ab.link = TestLink::new()?;
    let retry = Instant::now();
    assert_eq!(ab.send(&a, &mut b, &node, 1, Ack::Deliver)?, 0);
    println!(
        "TEST two hops: timeout {:.3} ms; retry after recovery {:.3} ms",
        timed_out.as_secs_f64() * 1000.,
        retry.elapsed().as_secs_f64() * 1000.
    );
    assert!(ab.batch.pending.is_none());
    assert!(ab.batch.acknowledge(pending).is_err());
    assert_eq!(bc.forward(&ab.desk, &b, &mut c, &node, 1)?, price);
    assert!(bc.forward(&ab.desk, &b, &mut c, &node, 1).is_err());
    assert!(bc.forward(&ab.desk, &b, &mut c, &node, 2).is_err());

    let mut routes = vec![];
    let mut hops = vec![];
    let sales = ROUTE_SCHEDULE.count;
    for number in 2..=sales {
        let start = Instant::now();
        assert_eq!(ab.send(&a, &mut b, &node, number, Ack::Deliver)?, price);
        let middle = start.elapsed();
        assert_eq!(bc.forward(&ab.desk, &b, &mut c, &node, number)?, price);
        let end = start.elapsed();
        routes.push(end.as_secs_f64() * 1000.);
        hops.push((
            middle.as_secs_f64() * 1000.,
            (end - middle).as_secs_f64() * 1000.,
        ));
        assert_eq!(ab.desk.channel.total, price * number);
        assert_eq!(bc.desk.channel.total, price * number);
        assert_eq!(c.spendable_balance(), 0);
        assert!(node.mempool().is_empty());
        assert_eq!(height, node.height());
    }
    println!("TEST two hops: (A→B, B→C) ms {hops:.3?}, combined ms {routes:.3?}");
    routes.sort_by(f64::total_cmp);
    println!(
        "TEST two hops: combined median {:.3} ms, worst {:.3} ms",
        routes[routes.len() / 2],
        routes.last().unwrap()
    );

    // Remove A, B and all prepared future signatures. C alone can close and
    // spend its confirmed output, without touching the first channel.
    drop((a, ab, b, bc.batch));
    let earned = price * sales;
    let (bc_close, c_spend) = claim_and_repay(&bc.desk, &mut c, &node, earned)?;
    assert!(node.utxo(&first.point)?.is_some());
    assert_eq!(c.spendable_balance(), 0);
    drop(c);

    // B independently recovers its own receipt with A still absent.
    let mut b = synced_with_gap(1, 5, &node);
    first.terms.import_test_descriptor(&mut b)?;
    b.rescan_from(0);
    b.sync(&node)?;
    let (_, stored) =
        FileKey::open_with_password(RECEIPT_MAGIC, &read_file(&b_path)?, &b_password)?;
    let inbound = Checkout::start(first.channel(&b, &node)?, ROUTE_SCHEDULE)?
        .recover(&mut b, &node, sales, &stored)?;
    let (ab_close, b_spend) = claim_and_repay(&inbound, &mut b, &node, earned)?;
    let fee = first.opening_fee + ab_close + second.opening_fee + bc_close;
    println!(
        "TEST two hops qubit: funding {} + {}, settlement {} + {}, total {}, per payment {:.3}, subsequent spends {} + {}",
        first.opening_fee,
        second.opening_fee,
        ab_close,
        bc_close,
        fee,
        fee as f64 / sales as f64,
        b_spend,
        c_spend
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
