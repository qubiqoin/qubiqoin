//! Synchronization, relay, partitions, restarts and local-only scoring.

use crate::common::*;
use qubiqoin_core::types::{tx_root, witness_root};
use qubiqoin_core::{Block, CoreError};
use qubiqoin_p2p::session::{self, HandshakeConfig, HandshakeStats, Session};
use qubiqoin_p2p::{Capabilities, Hello, Message, NetworkState, PayloadLimits};
use qubiqoind::chain::{ChainError, Outcome};
use qubiqoind::mining::devminer;
use qubiqoind::node::TxOrigin;
use std::net::SocketAddr;
use std::time::Duration;
use tokio::net::TcpStream;

/// Requirement 1: Blocks mined on one node reach the others: identical tips and
/// identical state digests.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn blocks_mined_on_one_node_reach_the_others() {
    let a = node_with_base().await;
    let b = node().await;
    let c = node().await;
    // A line: c - b - a. What a mines reaches c through b.
    connect(&b, &a);
    connect(&c, &b);
    wait_same("the base chain to reach b and c", &[&a, &b, &c]).await;
    assert_eq!(tip(&c).0, BASE_HEIGHT);

    mine(&a, 0, 3).await;
    wait_same("three new blocks to reach b and c", &[&a, &b, &c]).await;
    assert_eq!(tip(&c).0, BASE_HEIGHT + 3);

    // And the other way: mined at the far end.
    mine(&c, 1, 2).await;
    wait_same("two blocks from c to reach a", &[&a, &b, &c]).await;
    assert_eq!(tip(&a).0, BASE_HEIGHT + 5);
    assert_eq!(digest(&a), digest(&b));
    assert_eq!(digest(&b), digest(&c));
    // The supply invariant holds on every node.
    for n in [&a, &b, &c] {
        let s = n.node.chain.supply().unwrap();
        assert_eq!(s.issued, s.pool + s.unpaid_credits + s.utxo_total);
    }
    for n in [a, b, c] {
        n.stop().await;
    }
}

/// Requirement 2: A transaction submitted to node A is relayed, mined by node B and
/// confirmed on all three; a double spend of it is rejected by the mempool
/// and by block validation.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_transaction_is_relayed_mined_and_confirmed_and_its_double_spend_is_refused() {
    let f = fix();
    let a = node_with_base().await;
    let b = node_with_base().await;
    let c = node_with_base().await;
    connect(&b, &a);
    connect(&c, &b);
    wait_for("the nodes to connect", 30, || {
        peers(&a) >= 1 && peers(&b) >= 2 && peers(&c) >= 1
    })
    .await;

    let txid = f.pay.txid();
    let resp = post(&a, "/v1/tx", &serde_json::json!({"hex": tx_hex(&f.pay)})).await;
    assert_eq!(resp.status, 200, "{}", resp.text());
    assert_eq!(resp.json()["txid"], hex32(&txid));
    // Stem to one peer, then fluff: it reaches b and, through b, c.
    wait_for("the transaction to reach b and c", 30, || {
        b.node.mempool.lock().contains(&txid) && c.node.mempool.lock().contains(&txid)
    })
    .await;

    // b mines it.
    let mined = mine(&b, 1, 1).await;
    assert!(mined[0].txs.iter().any(|t| t.txid() == txid));
    wait_same("the block with the transaction", &[&a, &b, &c]).await;
    for n in [&a, &b, &c] {
        let loc = n.node.chain.tx_location(&txid).unwrap().expect("confirmed");
        assert_eq!(loc.height, BASE_HEIGHT + 1);
        assert!(!n.node.mempool.lock().contains(&txid), "left the mempool");
    }

    // The same output again: refused by the mempool.
    let again = post(
        &a,
        "/v1/tx",
        &serde_json::json!({"hex": tx_hex(&f.pay_rbf)}),
    )
    .await;
    assert_eq!(again.status, 400, "{}", again.text());
    assert_eq!(again.json()["error"]["code"], "missing_inputs");
    let same = post(&a, "/v1/tx", &serde_json::json!({"hex": tx_hex(&f.pay)})).await;
    assert_eq!(same.json()["error"]["code"], "already_confirmed");

    // And by block validation: a block with real proof of work that carries
    // the double spend.
    let before = (tip(&a), digest(&a));
    let mut block: Block = a
        .node
        .chain
        .template(
            w(0).commitment(),
            vec![],
            vec![],
            devminer::next_timestamp(&a.node),
        )
        .unwrap();
    block.txs.push(f.pay_rbf.clone());
    block.header.tx_root = tx_root(&block.txs);
    block.header.witness_root = witness_root(&block.txs);
    devminer::solve(&a.node, &mut block.header, devminer::Target::Block).unwrap();
    match a.node.submit_block(block).await {
        Err(ChainError::Invalid(CoreError::MissingInput)) => {}
        other => panic!("the double spend was not refused as such: {other:?}"),
    }
    assert_eq!((tip(&a), digest(&a)), before, "nothing changed");
    for n in [a, b, c] {
        n.stop().await;
    }
}

/// Requirement 3: Partition: split 2 + 1, different lengths on each side, reconnect:
/// all converge on the heavier chain with identical state digests;
/// transactions only in the losing branch return to the mempool, or are
/// dropped if they are now invalid.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_partition_heals_to_the_heavier_chain() {
    let f = fix();
    let a = node_with_base().await;
    let b = node_with_base().await;
    let c = node_with_base().await;
    connect(&b, &a);
    wait_for("a and b to connect", 30, || {
        peers(&a) >= 1 && peers(&b) >= 1
    })
    .await;

    // The side of a and b: three blocks, with `pay` and `commit` in them.
    for tx in [&f.pay, &f.commit] {
        a.node
            .accept_tx(tx.clone(), TxOrigin::Local)
            .await
            .expect("accepted");
    }
    let short = mine(&a, 0, 3).await;
    assert_eq!(short[0].txs.len(), 2);
    wait_same("a and b on the short branch", &[&a, &b]).await;

    // The side of c: five blocks, with a transaction that spends the same
    // output as `pay`.
    c.node
        .accept_tx(f.pay_rbf.clone(), TxOrigin::Local)
        .await
        .expect("accepted");
    let long = mine(&c, 2, 5).await;
    assert_eq!(long[0].txs.len(), 1);
    assert_eq!(tip(&a).0, BASE_HEIGHT + 3);
    assert_eq!(tip(&c).0, BASE_HEIGHT + 5);
    assert_ne!(digest(&a), digest(&c));

    // The parts meet again.
    connect(&c, &a);
    wait_same("all three on the heavier chain", &[&c, &a, &b]).await;
    assert_eq!(tip(&a), tip(&c));
    assert_eq!(tip(&a).0, BASE_HEIGHT + 5);
    assert_eq!(tip(&a).1, long[4].hash());

    for n in [&a, &b] {
        let chain = &n.node.chain;
        // The winning branch's transaction is confirmed.
        assert!(chain.tx_location(&f.pay_rbf.txid()).unwrap().is_some());
        // `pay` was only in the losing branch and now conflicts: dropped.
        assert!(chain.tx_location(&f.pay.txid()).unwrap().is_none());
        // `commit` was only in the losing branch and is still valid: back
        // in the mempool.
        assert!(chain.tx_location(&f.commit.txid()).unwrap().is_none());
        wait_for("the returned transaction in the mempool", 10, || {
            n.node.mempool.lock().contains(&f.commit.txid())
        })
        .await;
        assert!(!n.node.mempool.lock().contains(&f.pay.txid()));
        let reorgs = n.node.reorgs.lock();
        assert!(reorgs.iter().any(|r| r.depth == 3), "a reorganization of 3");
    }
    // The returned transaction is mined on the new chain.
    let next = mine(&a, 0, 1).await;
    assert!(next[0].txs.iter().any(|t| t.txid() == f.commit.txid()));
    wait_same("the block after the reorganization", &[&a, &b, &c]).await;
    for n in [a, b, c] {
        n.stop().await;
    }
}

/// Requirement 4: Restart: a node stopped gracefully catches up after a restart, and
/// reconnects from its peer book alone (no seeds, no `--peer`).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_restarted_node_catches_up_from_its_peer_book_alone() {
    let dir = tempfile::tempdir().unwrap();
    // Both nodes keep their chain in a database here, whatever backend the
    // rest of the run uses: a restart needs one, and state digests are
    // compared between like stores.
    let y_dir = tempfile::tempdir().unwrap();
    let mut cy = config();
    cy.data_dir = Some(y_dir.path().to_path_buf());
    let y = start(cy).await;
    load_base(&y).await;
    let mut cfg = config();
    cfg.data_dir = Some(dir.path().to_path_buf());
    cfg.peers = vec![p2p(&y)];
    let x = start(cfg).await;
    wait_same("x to sync the base chain", &[&y, &x]).await;
    x.stop().await;

    let book = dir.path().join("peers.dat");
    assert!(book.exists(), "the peer book is saved by a graceful stop");
    assert!(std::fs::metadata(&book).unwrap().len() > 0);
    assert!(dir.path().join("node-identity.key").exists());
    assert!(dir.path().join("chain.redb").exists(), "the chain database");

    mine(&y, 0, 20).await;
    assert_eq!(tip(&y).0, BASE_HEIGHT + 20);

    // No seeds and no peer named: only the book knows y.
    let mut cfg = config();
    cfg.data_dir = Some(dir.path().to_path_buf());
    assert!(cfg.peers.is_empty() && cfg.no_seeds);
    let x = start(cfg).await;
    assert_eq!(tip(&x).0, BASE_HEIGHT, "the chain survived the restart");
    wait_same("x to catch up after the restart", &[&y, &x]).await;
    assert_eq!(tip(&x).0, BASE_HEIGHT + 20);
    assert!(peers(&x) >= 1);
    x.stop().await;
    y.stop().await;
}

/// Requirement 5: Seed loss: b and c know only a at the start; after discovery a is
/// stopped; b and c keep exchanging blocks, and a new node d given only
/// c's address syncs fully.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_network_outlives_the_node_everyone_started_from() {
    let a = node_with_base().await;
    let mut cb = config();
    cb.peers = vec![p2p(&a)];
    let b = start(cb).await;
    let mut cc = config();
    cc.peers = vec![p2p(&a)];
    let c = start(cc).await;
    wait_same("b and c to sync from a", &[&a, &b, &c]).await;
    // b and c find each other through a.
    wait_for("b and c to connect to each other", 60, || {
        peers(&b) >= 2 && peers(&c) >= 2
    })
    .await;

    a.stop().await;
    // Each of the two is left with the other one and nobody else. The peers
    // are told apart by where they listen, not counted: two nodes that dial
    // each other at the same moment keep both connections
    // (`peer-discovery-and-reconnection.md` section 11), and b and c learn
    // of each other from a at the same moment.
    let (port_b, port_c) = (b.p2p_addr.unwrap().port(), c.p2p_addr.unwrap().port());
    wait_for("a to be gone", 30, || {
        peer_ports(&b) == [port_c].into() && peer_ports(&c) == [port_b].into()
    })
    .await;

    mine(&b, 0, 2).await;
    wait_same("blocks from b to reach c without a", &[&b, &c]).await;
    mine(&c, 1, 1).await;
    wait_same("a block from c to reach b without a", &[&c, &b]).await;

    let mut cd = config();
    cd.peers = vec![p2p(&c)];
    let d = start(cd).await;
    wait_same("d to sync fully from c", &[&c, &b, &d]).await;
    assert_eq!(tip(&d).0, BASE_HEIGHT + 3);
    for n in [b, c, d] {
        n.stop().await;
    }
}

/// A protocol client driven by the test: it can send what a real node
/// never would.
pub(crate) struct RawClient {
    pub(crate) session: Session,
    pub(crate) limits: PayloadLimits,
}

impl RawClient {
    pub(crate) async fn ready(addr: SocketAddr, listen_port: u16) -> Self {
        let genesis = qubiqoin_core::Network::Devnet.params().genesis_hash();
        Self::ready_at(addr, listen_port, 0, genesis).await
    }

    /// Connects and says hello with the given tip.
    pub(crate) async fn ready_at(
        addr: SocketAddr,
        listen_port: u16,
        height: u64,
        best: qubiqoin_core::Hash32,
    ) -> Self {
        let params = qubiqoin_core::Network::Devnet.params();
        let stream = TcpStream::connect(addr).await.expect("connect");
        let session = session::initiate(
            stream,
            &HandshakeConfig::new(params.magic),
            &HandshakeStats::default(),
        )
        .await
        .expect("transport handshake");
        let mut c = Self {
            session,
            limits: PayloadLimits::default(),
        };
        c.send(&Message::Hello(Hello {
            version: qubiqoin_p2p::message::HELLO_VERSION,
            chain_id: params.chain_id.into(),
            genesis: params.genesis_hash(),
            height,
            best,
            user_agent: "raw-client/0.0.1".into(),
            listen_port,
            nonce: rand_nonce(),
            capabilities: Capabilities::FULL,
        }))
        .await;
        loop {
            match c.recv().await {
                Some(Message::Hello(_)) => break,
                Some(_) => continue,
                None => panic!("the node closed before its hello"),
            }
        }
        c
    }

    pub(crate) async fn send(&mut self, m: &Message) {
        let _ = self.session.send.send(&m.encode()).await;
    }

    pub(crate) async fn recv(&mut self) -> Option<Message> {
        loop {
            let frame = tokio::time::timeout(Duration::from_secs(20), self.session.recv.recv())
                .await
                .expect("the node neither sent nor closed");
            match frame {
                Ok(bytes) => match Message::decode(&bytes, &self.limits) {
                    Ok(Some(m)) => return Some(m),
                    Ok(None) => continue,
                    Err(e) => panic!("the node sent a malformed message: {e}"),
                },
                Err(_) => return None,
            }
        }
    }

    pub(crate) async fn closed_within(&mut self, limit: Duration) -> bool {
        tokio::time::timeout(limit, async {
            while self.session.recv.recv().await.is_ok() {}
        })
        .await
        .is_ok()
    }
}

fn rand_nonce() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(7)
        | 1
}

/// The complete set of messages a node can be sent. If a message is ever
/// added, this stops compiling until someone decides what it is, and none
/// of these carries a ban, a score, a blacklist or a command.
fn names_a_message(m: &Message) -> &'static str {
    match m {
        Message::Hello(_) => "hello",
        Message::Ping(_) => "ping",
        Message::Pong(_) => "pong",
        Message::GetHashes { .. } => "get-hashes",
        Message::Hashes(_) => "hashes",
        Message::GetBlocks(_) => "get-blocks",
        Message::Block(_) => "block",
        Message::Inv { .. } => "inv",
        Message::GetTxs(_) => "get-txs",
        Message::Tx(_) => "tx",
        Message::GetAddr => "get-addr",
        Message::Addr(_) => "addr",
        Message::Shares(_) => "shares",
        Message::FindNode { .. } => "find-node",
        Message::Nodes(_) => "nodes",
        Message::NameMarket { .. } => "name-market",
        // A question for headers and its answer: data a node verifies
        // itself, like hashes and blocks.
        Message::GetHeaders { .. } => "get-headers",
        Message::Headers(_) => "headers",
    }
}

/// Requirement 6: A peer sending an invalid block is penalised locally only: the node
/// that received it bans it, other nodes are unaffected, and no message
/// exists by which it could be banned network-wide.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_invalid_block_is_penalised_locally_only() {
    let a = node_with_base().await;
    let b = node_with_base().await;
    connect(&b, &a);
    wait_for("a and b to connect", 30, || {
        peers(&a) >= 1 && peers(&b) >= 1
    })
    .await;
    assert_eq!(names_a_message(&Message::GetAddr), "get-addr");

    // A block with real proof of work whose payouts are wrong: it passes
    // every cheap check and fails full validation.
    let mut bad: Block = a
        .node
        .chain
        .template(
            w(3).commitment(),
            vec![],
            vec![],
            devminer::next_timestamp(&a.node),
        )
        .unwrap();
    bad.header.payout_digest = [0xee; 32];
    devminer::solve(&a.node, &mut bad.header, devminer::Target::Block).unwrap();

    // The misbehaving peer claims to listen on a port of its own, so its
    // identity on the loopback address is (address, that port).
    let evil_port = 45_991u16;
    let evil: SocketAddr = format!("127.0.0.1:{evil_port}").parse().unwrap();
    let before = (tip(&a), digest(&a));
    let mut client = RawClient::ready(a.p2p_addr.unwrap(), evil_port).await;
    wait_for("the raw peer to be ready on a", 30, || peers(&a) >= 2).await;
    client.send(&Message::Block(bad.to_bytes())).await;

    // a: closes the connection and bans the peer, locally.
    assert!(
        client.closed_within(Duration::from_secs(20)).await,
        "a closed the connection"
    );
    wait_for("the local ban on a", 20, || a.node.net.is_banned(evil)).await;
    assert_eq!(
        (tip(&a), digest(&a)),
        before,
        "the invalid block changed nothing"
    );
    assert_eq!(a.node.net.status().bans, 1);

    // b: knows nothing about it. No ban, the peer is welcome, and b is
    // still connected to a.
    assert!(!b.node.net.is_banned(evil));
    assert_eq!(b.node.net.status().bans, 0);
    let mut second = RawClient::ready(b.p2p_addr.unwrap(), evil_port).await;
    wait_for("the same peer to be ready on b", 30, || peers(&b) >= 2).await;
    assert!(
        holds_for(Duration::from_secs(2), || peers(&b) >= 2).await,
        "b keeps the peer a banned"
    );
    assert!(!b.node.net.is_banned(evil));
    // The valid network goes on: a block from a reaches b, and the peer on
    // b hears of it.
    mine(&a, 0, 1).await;
    wait_same("a block from a to reach b", &[&a, &b]).await;
    let mut announced = false;
    for _ in 0..20 {
        match second.recv().await {
            Some(Message::Inv { blocks, .. }) if blocks.contains(&tip(&a).1) => {
                announced = true;
                break;
            }
            Some(_) => continue,
            None => break,
        }
    }
    assert!(announced, "b announced the new block to the peer a banned");

    // The same block a second time, from another connection: refused
    // without being validated again, and that peer is penalised too.
    let third_port = 45_992u16;
    let mut third = RawClient::ready(a.p2p_addr.unwrap(), third_port).await;
    third.send(&Message::Block(bad.to_bytes())).await;
    assert!(third.closed_within(Duration::from_secs(20)).await);
    wait_for("the second local ban on a", 20, || {
        a.node
            .net
            .is_banned(format!("127.0.0.1:{third_port}").parse().unwrap())
    })
    .await;
    a.stop().await;
    b.stop().await;
}

/// A block that is only early is not held against its sender, and is
/// accepted once the clock allows it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_early_block_is_not_held_against_the_peer() {
    use std::sync::atomic::{AtomicU64, Ordering};
    // A node whose clock the test moves.
    let offset = std::sync::Arc::new(AtomicU64::new(0));
    let base = clock();
    let o = offset.clone();
    let mut cfg = config();
    cfg.options.clock =
        std::sync::Arc::new(move || base().saturating_sub(o.load(Ordering::SeqCst)));
    let a = start(cfg).await;
    load_base(&a).await;

    // A valid next block, mined elsewhere.
    let other = node_with_base().await;
    let block = mine(&other, 0, 1).await.remove(0);

    // a's clock goes back to before the block's time: the block is early.
    let now = (a.node.options.clock)();
    let back = now - (block.header.timestamp - 301);
    offset.store(back, Ordering::SeqCst);
    assert!(block.header.timestamp > (a.node.options.clock)() + 300);

    let port = 45_993u16;
    let mut client = RawClient::ready(a.p2p_addr.unwrap(), port).await;
    client.send(&Message::Block(block.to_bytes())).await;
    assert!(
        !client.closed_within(Duration::from_secs(2)).await,
        "the connection stays open"
    );
    assert!(
        !a.node
            .net
            .is_banned(format!("127.0.0.1:{port}").parse().unwrap())
    );
    assert_eq!(tip(&a).0, BASE_HEIGHT, "not connected yet");
    match a.node.submit_block(block.clone()).await {
        Err(ChainError::Invalid(CoreError::Future)) => {}
        other => panic!("expected too early, got {other:?}"),
    }

    // The clock catches up: the same block is accepted, not remembered as
    // invalid.
    offset.store(0, Ordering::SeqCst);
    let out = a.node.submit_block(block).await.unwrap();
    assert!(matches!(out, Outcome::Connected { .. }), "{out:?}");
    assert_eq!(tip(&a).0, BASE_HEIGHT + 1);
    a.stop().await;
    other.stop().await;
}

/// QBQ-A2-3: a block that is valid but dated too far ahead of this node's
/// clock is kept and connected as soon as the clock admits it, although the
/// peer that sent it never sends it again.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_early_block_is_kept_and_connected_when_it_is_due() {
    use std::sync::atomic::{AtomicU64, Ordering};
    let offset = std::sync::Arc::new(AtomicU64::new(0));
    let base = clock();
    let o = offset.clone();
    let mut cfg = config();
    cfg.options.clock =
        std::sync::Arc::new(move || base().saturating_sub(o.load(Ordering::SeqCst)));
    let a = start(cfg).await;
    load_base(&a).await;
    let other = node_with_base().await;
    let block = mine(&other, 0, 1).await.remove(0);
    other.stop().await;

    // a's clock is 10 seconds short of admitting the block.
    let now = (a.node.options.clock)();
    offset.store(now - (block.header.timestamp - 310), Ordering::SeqCst);
    let port = 45_995u16;
    let mut client = RawClient::ready(a.p2p_addr.unwrap(), port).await;
    client.send(&Message::Block(block.to_bytes())).await;
    wait_for("the early block to be kept", 10, || a.node.early_len() == 1).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(tip(&a).0, BASE_HEIGHT, "not before it is due");
    // The clock comes to the block's time; nobody sends it again.
    offset.fetch_sub(10, Ordering::SeqCst);
    wait_for("the kept block to be connected", 10, || {
        tip(&a).0 == BASE_HEIGHT + 1
    })
    .await;
    assert_eq!(tip(&a).1, block.hash());
    assert_eq!(a.node.early_len(), 0);
    assert!(!client.closed_within(Duration::from_millis(200)).await);
    a.stop().await;
}

/// A tip that does not move is reported to the connection manager, which
/// then looks for other peers; a new block clears the suspicion. Nothing is
/// banned or dropped for it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stalled_tip_is_reported_and_a_new_block_clears_it() {
    let mut cfg = config();
    cfg.options.stall_after = Duration::from_secs(2);
    let a = start(cfg).await;
    load_base(&a).await;
    let b = node_with_base().await;
    connect(&a, &b);
    wait_for("a and b to connect", 30, || peers(&a) >= 1).await;

    wait_for("the stall to be reported", 30, || {
        a.node.net.status().state == NetworkState::PartitionSuspected
    })
    .await;
    let st = a.node.net.status();
    assert!(st.partition_reason.is_some() && st.partition_since.is_some());
    assert_eq!(peers(&a), 1, "the peer was kept");
    assert_eq!(st.bans, 0);

    mine(&b, 0, 1).await;
    wait_same("the new block", &[&b, &a]).await;
    wait_for("the suspicion to clear", 30, || {
        a.node.net.status().state != NetworkState::PartitionSuspected
    })
    .await;
    a.stop().await;
    b.stop().await;
}
