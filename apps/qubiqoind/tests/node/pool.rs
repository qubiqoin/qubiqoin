//! Requirement 8: Mempool policy, replacement by fee, name conflicts, and the mempool
//! across a reorganization.

use crate::common::*;
use qubiqoin_core::{Hash32, Transaction};
use qubiqoin_p2p::Message;
use qubiqoind::mempool::{DUST_THRESHOLD, MAX_CHAIN_DEPTH, TxReject};
use qubiqoind::node::TxOrigin;
use qubiqoind::service::Running;
use std::net::SocketAddr;
use std::time::Duration;

async fn accept(r: &Running, tx: &Transaction) -> Result<Hash32, TxReject> {
    r.node.accept_tx(tx.clone(), TxOrigin::Local).await
}

fn rule(r: Result<Hash32, TxReject>) -> &'static str {
    match r {
        Ok(_) => "accepted",
        Err(e) => e.rule_name(),
    }
}

fn pool_ids(r: &Running) -> Vec<Hash32> {
    let mp = r.node.mempool.lock();
    let mut v: Vec<Hash32> = mp.by_rate().iter().map(|e| e.txid).collect();
    v.sort();
    v
}

fn sorted(mut v: Vec<Hash32>) -> Vec<Hash32> {
    v.sort();
    v
}

/// Isolate the relay rate from dust and consensus. Each pair starts from
/// the same Devnet rewards and receives the same signed payment bytes.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn lower_relay_rates_change_admission_but_not_block_validity() {
    use qubiqoin_core::testutil::{SpendInput, build_signed_tx};
    use qubiqoin_core::{Network, OutPoint, TxOut};
    use qubiqoind::chain::Outcome;

    const PAYMENT: u64 = 40_000; // 0.00040000 QBQ to one recipient.
    const SIZE: usize = 37_244;
    let (reward, value) = fix().rewards[0];
    let policy = w(0).policy();
    let pay = |value, owner| TxOut::Pay {
        value,
        commitment: w(owner).commitment(),
    };
    let sign = |fee| {
        build_signed_tx(
            &Network::Devnet.params().domain(),
            &[SpendInput::simple(reward, pay(value, 0), &policy, &[w(0)])],
            vec![pay(PAYMENT, 1), pay(value - PAYMENT - fee, 0)],
        )
    };

    // The first pair is a control. Only the second node's relay rate
    // varies in the remaining pairs. No P2P listener, seeds or peers.
    for (rate, fee) in [(1_000, 37_244), (100, 3_725), (10, 373), (1, 38)] {
        let mut cfg = config();
        cfg.listen = None;
        let stock = start(cfg).await;
        let mut cfg = config();
        cfg.listen = None;
        cfg.options.policy.min_relay_fee_per_kb = rate;
        let miner = start(cfg).await;
        for (node, expected) in [(&stock, 1_000), (&miner, rate)] {
            load_base(node).await;
            let quote = get_json(node, "/v1/fee").await;
            assert_eq!(quote["min_relay"], expected);
            assert_eq!(quote["estimates"]["next"], expected);
            assert_eq!(quote["dust_threshold"], 37_156);
        }
        assert_eq!(digest(&stock), digest(&miner));

        // Round fractional qubits up. One qubit less must fail even on
        // the experimental node, without reserving the funding input.
        let short = sign(fee - 1);
        assert_eq!(short.size(), SIZE);
        assert_eq!(rule(accept(&miner, &short).await), "fee_too_low");
        let tx = sign(fee);
        assert_eq!(tx.size(), SIZE);
        let txid = tx.txid();
        let body = serde_json::json!({"hex": tx_hex(&tx)});
        let response = post(&stock, "/v1/tx", &body).await;
        if rate == 1_000 {
            assert_eq!(response.status, 200, "{}", response.text());
            assert_eq!(response.json()["txid"], hex32(&txid));
        } else {
            assert_eq!(response.status, 400, "{}", response.text());
            assert_eq!(response.json()["error"]["code"], "fee_too_low");
            assert!(stock.node.mempool.lock().is_empty());
        }
        let accepted = post(&miner, "/v1/tx", &body).await;
        assert_eq!(accepted.status, 200, "{}", accepted.text());
        assert_eq!(accepted.json()["txid"], hex32(&txid));
        assert_eq!(miner.node.mempool.lock().get(&txid).unwrap().fee, fee);

        let block = mine(&miner, 2, 1).await.remove(0);
        assert_eq!(block.txs.len(), 1);
        assert_eq!(block.txs[0].to_bytes(), tx.to_bytes());
        let outcome = stock.node.submit_block(block).await.unwrap();
        assert!(matches!(outcome, Outcome::Connected { .. }));
        assert_eq!(tip(&stock), tip(&miner));
        assert_eq!(digest(&stock), digest(&miner));
        let change = value - PAYMENT - fee;
        assert!(change >= DUST_THRESHOLD);
        for node in [&stock, &miner] {
            assert!(node.node.mempool.lock().is_empty());
            let chain = &node.node.chain;
            assert!(chain.utxo(&reward).unwrap().is_none());
            for (index, expected) in [(0, pay(PAYMENT, 1)), (1, pay(change, 0))] {
                let coin = chain.utxo(&OutPoint { txid, index }).unwrap().unwrap();
                assert_eq!(coin.output, expected);
                assert_eq!(coin.height, BASE_HEIGHT + 1);
            }
        }
        eprintln!(
            "Devnet: {SIZE} bytes, payment {PAYMENT}, rate {rate}, fee {fee}, stock HTTP {}, both nodes validated the block",
            response.status
        );
        stock.stop().await;
        miner.stop().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn relay_policy_is_enforced() {
    let f = fix();
    let a = node_with_base().await;

    // Dust: a payment output below the threshold.
    const { assert!(30_000 < DUST_THRESHOLD && DUST_THRESHOLD < 100_000) };
    assert_eq!(rule(accept(&a, &f.dust).await), "dust");
    // A fee below one qubit per byte.
    assert_eq!(rule(accept(&a, &f.low_fee).await), "fee_too_low");
    // One flipped signature bit: everything else about it is fine.
    match accept(&a, &f.bad_sig).await {
        Err(TxReject::InvalidSignature(_)) => {}
        other => panic!("expected an invalid signature, got {other:?}"),
    }
    assert!(a.node.mempool.lock().is_empty());

    // A valid payment, once.
    assert_eq!(accept(&a, &f.pay).await.unwrap(), f.pay.txid());
    assert_eq!(rule(accept(&a, &f.pay).await), "already_known");
    {
        let mp = a.node.mempool.lock();
        let e = mp.get(&f.pay.txid()).unwrap();
        assert_eq!(e.fee, FEE);
        assert_eq!(e.size, f.pay.size());
        assert!(e.fee >= mp.policy().min_fee(e.size));
        assert_eq!(e.depth, 1);
        assert_eq!(mp.bytes(), e.size);
        // What it spends is tracked.
        assert_eq!(mp.spender(&f.pay.inputs[0]), Some(f.pay.txid()));
    }

    // A chain of unconfirmed transactions: eight deep, not nine.
    assert_eq!(MAX_CHAIN_DEPTH, 8);
    for (i, tx) in f.chain.iter().enumerate() {
        let r = accept(&a, tx).await;
        if i < MAX_CHAIN_DEPTH {
            assert_eq!(r.unwrap(), tx.txid(), "link {i}");
            assert_eq!(a.node.mempool.lock().get(&tx.txid()).unwrap().depth, i + 1);
        } else {
            assert_eq!(rule(r), "chain_too_deep", "link {i}");
        }
    }
    assert_eq!(a.node.mempool.lock().len(), 1 + MAX_CHAIN_DEPTH);

    // A template takes the highest fee rate first and never a child before
    // its parent. The chain links pay the same fee for fewer bytes than
    // `pay`, so they come first, in order.
    let picked = a.node.mempool.lock().select(4 << 20);
    assert_eq!(picked.len(), 1 + MAX_CHAIN_DEPTH);
    let ids: Vec<Hash32> = picked.iter().map(|t| t.txid()).collect();
    for (i, id) in ids.iter().enumerate().take(MAX_CHAIN_DEPTH) {
        assert_eq!(*id, f.chain[i].txid(), "position {i}");
    }
    assert_eq!(ids[MAX_CHAIN_DEPTH], f.pay.txid());
    // With room for three transactions only, the best three are taken.
    let room = 3 * (f.pay.size() + 4);
    assert_eq!(a.node.mempool.lock().select(room).len(), 3);

    // A mined block takes all of them, in a valid order.
    let block = mine(&a, 1, 1).await.remove(0);
    assert_eq!(block.txs.len(), 1 + MAX_CHAIN_DEPTH);
    assert!(a.node.mempool.lock().is_empty());
    // Now the ninth link is the first unconfirmed one.
    assert_eq!(
        accept(&a, &f.chain[MAX_CHAIN_DEPTH]).await.unwrap(),
        f.chain[MAX_CHAIN_DEPTH].txid()
    );

    // Expiry: everything older than the limit goes.
    let now = a.node.now();
    let expiry = a.node.mempool.lock().policy().expiry_secs;
    assert!(a.node.mempool.lock().expire(now + expiry - 10).is_empty());
    assert_eq!(a.node.mempool.lock().expire(now + expiry + 10).len(), 1);
    assert!(a.node.mempool.lock().is_empty());
    assert_eq!(a.node.mempool.lock().bytes(), 0);
    a.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_replacement_pays_a_higher_rate_and_for_what_it_evicts() {
    let f = fix();
    let a = node_with_base().await;
    accept(&a, &f.pay).await.unwrap();

    // A lower fee rate: refused.
    assert_eq!(
        rule(accept(&a, &f.pay_lower_rate).await),
        "replacement_fee_rate"
    );
    // A higher rate, but less than the old fee plus the relay fee for its
    // own size: refused.
    assert_eq!(rule(accept(&a, &f.pay_small_bump).await), "replacement_fee");
    assert_eq!(pool_ids(&a), vec![f.pay.txid()]);

    // With a child in the pool the replacement would evict both, and does
    // not pay for both.
    accept(&a, &f.child).await.unwrap();
    assert_eq!(a.node.mempool.lock().get(&f.child.txid()).unwrap().depth, 2);
    assert_eq!(rule(accept(&a, &f.pay_rbf).await), "replacement_fee");
    assert_eq!(pool_ids(&a), sorted(vec![f.pay.txid(), f.child.txid()]));
    a.stop().await;

    // Without the child it pays enough: the old transaction leaves.
    let b = node_with_base().await;
    accept(&b, &f.pay).await.unwrap();
    assert_eq!(accept(&b, &f.pay_rbf).await.unwrap(), f.pay_rbf.txid());
    assert_eq!(pool_ids(&b), vec![f.pay_rbf.txid()]);
    {
        let mp = b.node.mempool.lock();
        assert_eq!(mp.spender(&f.pay.inputs[0]), Some(f.pay_rbf.txid()));
        assert_eq!(mp.bytes(), f.pay_rbf.size());
    }
    // What built on the replaced transaction has nothing to spend now.
    assert_eq!(rule(accept(&b, &f.child).await), "missing_inputs");
    // The replaced transaction cannot come back with its lower fee.
    assert_eq!(rule(accept(&b, &f.pay).await), "replacement_fee_rate");
    b.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_pool_is_bounded_and_evicts_the_lowest_fee_rate() {
    let f = fix();
    let mut cfg = config();
    // Room for two single-input transactions.
    cfg.options.policy.max_pool_bytes = 2 * f.pay.size() + 100;
    let a = start(cfg).await;
    load_base(&a).await;

    accept(&a, &f.spare).await.unwrap();
    accept(&a, &f.pay).await.unwrap();
    // A third with a higher rate (the same fee for fewer bytes): the lowest
    // rate leaves. `spare` and `pay` pay the same rate; the later one goes.
    accept(&a, &f.chain[0]).await.unwrap();
    assert_eq!(
        pool_ids(&a),
        sorted(vec![f.spare.txid(), f.chain[0].txid()])
    );
    assert!(a.node.mempool.lock().bytes() <= 2 * f.pay.size() + 100);
    // One that would itself be the lowest is refused.
    assert_eq!(rule(accept(&a, &f.pay).await), "mempool_full");
    assert_eq!(a.node.mempool.lock().len(), 2);
    a.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_registrations_of_one_name_keep_the_higher_fee_rate() {
    let f = fix();
    let a = node_with_base().await;
    let b = node_with_base().await;
    for n in [&a, &b] {
        accept(n, &f.commit).await.unwrap();
        accept(n, &f.commit2).await.unwrap();
        // Too early: the commitment is not in a block yet.
        assert_eq!(rule(accept(n, &f.register).await), "consensus");
        // Both commitments confirmed and two blocks old.
        mine(n, 2, 2).await;
        assert!(n.node.mempool.lock().is_empty());
    }

    // a: the cheaper registration first; the dearer one replaces it.
    accept(&a, &f.register).await.unwrap();
    assert_eq!(accept(&a, &f.register2).await.unwrap(), f.register2.txid());
    assert_eq!(pool_ids(&a), vec![f.register2.txid()]);

    // b: the dearer one first; the cheaper one is refused.
    accept(&b, &f.register2).await.unwrap();
    assert_eq!(rule(accept(&b, &f.register).await), "replacement_fee_rate");
    assert_eq!(pool_ids(&b), vec![f.register2.txid()]);

    // Mined: the name belongs to wallet 1, and the other registration can
    // never be valid again.
    mine(&a, 2, 1).await;
    let rec = a.node.chain.name(NAME).unwrap().expect("registered");
    assert_eq!(rec.outpoint.txid, f.register2.txid());
    assert_eq!(rule(accept(&a, &f.register).await), "consensus");
    a.stop().await;
    b.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_mempool_survives_a_reorganization() {
    let f = fix();
    let a = node_with_base().await;
    let c = node_with_base().await;

    // a: a block with four transactions, then one more waiting.
    for tx in [&f.pay, &f.child, &f.spare, &f.commit] {
        accept(&a, tx).await.unwrap();
    }
    let block = mine(&a, 0, 1).await.remove(0);
    assert_eq!(block.txs.len(), 4);
    accept(&a, &f.chain[0]).await.unwrap();
    assert_eq!(pool_ids(&a), vec![f.chain[0].txid()]);

    // c: a longer branch whose first block spends what `pay` spent.
    accept(&c, &f.pay_rbf).await.unwrap();
    let branch = mine(&c, 2, 2).await;
    for b in &branch {
        a.node.submit_block(b.clone()).await.unwrap();
    }
    assert_eq!(tip(&a), tip(&c));
    assert_eq!(digest(&a), digest(&c));

    // `pay` conflicts with the new chain and `child` built on it: both are
    // gone. `spare` and `commit` are back, and what was waiting still waits.
    assert_eq!(
        pool_ids(&a),
        sorted(vec![f.spare.txid(), f.commit.txid(), f.chain[0].txid()])
    );
    {
        let mp = a.node.mempool.lock();
        let bytes: usize = [&f.spare, &f.commit, &f.chain[0]]
            .iter()
            .map(|t| t.size())
            .sum();
        assert_eq!(mp.bytes(), bytes, "the byte count was rebuilt exactly");
        assert_eq!(mp.spender(&f.pay.inputs[0]), None);
    }
    assert_eq!(rule(accept(&a, &f.pay).await), "missing_inputs");

    // The next block takes all three, and the state still adds up.
    let next = mine(&a, 0, 1).await.remove(0);
    assert_eq!(next.txs.len(), 3);
    assert!(a.node.mempool.lock().is_empty());
    let s = a.node.chain.supply().unwrap();
    assert_eq!(s.issued, s.pool + s.unpaid_credits + s.utxo_total);
    a.stop().await;
    c.stop().await;
}

/// Invalid signatures from a peer: each costs this node a verification, so
/// they are counted per connection and the peer is banned on this node
/// after a few. The transaction never enters the pool and is not relayed.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn repeated_invalid_signatures_get_a_peer_banned_locally() {
    use qubiqoin_p2p::session::{self, HandshakeConfig, HandshakeStats};
    use qubiqoin_p2p::{Capabilities, Hello};
    let f = fix();
    let a = node_with_base().await;
    let b = node_with_base().await;
    connect(&b, &a);
    wait_for("a and b to connect", 30, || {
        peers(&a) >= 1 && peers(&b) >= 1
    })
    .await;

    let params = qubiqoin_core::Network::Devnet.params();
    let port = 45_994u16;
    let stream = tokio::net::TcpStream::connect(a.p2p_addr.unwrap())
        .await
        .unwrap();
    let mut s = session::initiate(
        stream,
        &HandshakeConfig::new(params.magic),
        &HandshakeStats::default(),
    )
    .await
    .unwrap();
    let hello = Message::Hello(Hello {
        version: 1,
        chain_id: params.chain_id.into(),
        genesis: params.genesis_hash(),
        height: 0,
        best: params.genesis_hash(),
        user_agent: "raw-client/0.0.1".into(),
        listen_port: port,
        nonce: 0x1234_5678_9abc_def1,
        capabilities: Capabilities::FULL,
    });
    s.send.send(&hello.encode()).await.unwrap();
    wait_for("the raw peer to be ready", 30, || peers(&a) >= 2).await;

    let evil: SocketAddr = format!("127.0.0.1:{port}").parse().unwrap();
    let raw = Message::Tx(f.bad_sig.to_bytes()).encode();
    for i in 0..qubiqoind::node::INVALID_SIGNATURE_BAN_AFTER {
        assert!(!a.node.net.is_banned(evil), "not banned after {i}");
        let _ = s.send.send(&raw).await;
        tokio::time::sleep(Duration::from_millis(400)).await;
    }
    wait_for("the local ban", 20, || a.node.net.is_banned(evil)).await;
    assert!(a.node.mempool.lock().is_empty());
    assert!(b.node.mempool.lock().is_empty(), "never relayed");
    assert!(!b.node.net.is_banned(evil), "b knows nothing of it");
    assert_eq!(peers(&b), 1, "a and b are still connected");
    a.stop().await;
    b.stop().await;
}
