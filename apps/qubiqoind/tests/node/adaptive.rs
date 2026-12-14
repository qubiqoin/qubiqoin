//! Relay fees are local policy. Exercise the public quote, admission and
//! mining paths using real signed Devnet payments and loopback peers.

use crate::common::*;
use qubiqoin_core::testutil::{SpendInput, build_signed_tx};
use qubiqoin_core::{Network, Transaction, TxOut};
use qubiqoind::node::Node;
use qubiqoind::service::Running;
use rayon::prelude::*;
use serde_json::json;
use std::sync::OnceLock;
use std::time::Duration;

const FRAMED: usize = 37_244 + 4;

fn signed(index: usize, outputs: usize, fee: u64) -> Transaction {
    let (reward, value) = fix().rewards[index];
    let policy = w(0).policy();
    let pay = |value, owner| TxOut::Pay {
        value,
        commitment: w(owner).commitment(),
    };
    let mut recipients = vec![pay(40_000, 1); outputs - 1];
    recipients.push(pay(value - 40_000 * (outputs as u64 - 1) - fee, 0));
    build_signed_tx(
        &Network::Devnet.params().domain(),
        &[SpendInput::simple(reward, pay(value, 0), &policy, &[w(0)])],
        recipients,
    )
}

/// Two Economy payments, three Standard and one at the 1.2.8 rate.
fn payments() -> &'static [Transaction] {
    static TXS: OnceLock<Vec<Transaction>> = OnceLock::new();
    TXS.get_or_init(|| {
        // The shared base fixtures also use Rayon. Finish their OnceLock
        // before starting workers which read its reward outputs.
        let _ = fix();
        [38, 38, 373, 373, 373, 37_244]
            .into_par_iter()
            .enumerate()
            .map(|(i, fee)| signed(i, 2, fee))
            .collect()
    })
}

async fn adaptive(max_bytes: Option<usize>) -> TestNode {
    let mut cfg = config();
    cfg.options.policy.adaptive = true;
    if let Some(max) = max_bytes {
        cfg.options.policy.max_pool_bytes = max;
    }
    let node = start(cfg).await;
    load_base(&node).await;
    node
}

async fn submit(n: &Running, tx: &Transaction, error: Option<&str>) {
    let response = post(n, "/v1/tx", &json!({"hex":tx_hex(tx)})).await;
    if let Some(code) = error {
        assert_eq!(response.status, 400, "{}", response.text());
        assert_eq!(
            response.json()["error"]["code"],
            code,
            "{}",
            response.text()
        );
        assert!(!n.node.mempool.lock().contains(&tx.txid()));
    } else {
        assert_eq!(response.status, 200, "{}", response.text());
        assert_eq!(response.json()["txid"], hex32(&tx.txid()));
    }
}

async fn quote(n: &Running, used: usize, limit: usize, tier: &str, rate: u64) {
    let resp = get(n, "/v1/fee").await;
    assert_eq!(resp.status, 200);
    assert_eq!(resp.header("cache-control"), Some("no-store"));
    let v = resp.json();
    assert_eq!(v["dust_threshold"], 37_156);
    assert_eq!(v["min_relay"], 1_000);
    let a = &v["adaptive"];
    assert_eq!(a["version"], 1);
    assert_eq!(a["economy"], 1);
    assert_eq!(a["standard"], 10);
    assert_eq!(a["legacy"], 1_000);
    assert_eq!(a["incremental"], 1_000);
    assert_eq!(a["frame_bytes"], 4);
    assert_eq!(a["used_bytes"], used);
    assert_eq!(a["economy_limit_bytes"], limit / 2);
    assert_eq!(a["standard_limit_bytes"], limit);
    assert_eq!(a["tier"], tier);
    assert_eq!(a["min_relay"], rate);
    for target in ["next", "six", "day"] {
        assert!(v["estimates"][target].as_u64().unwrap() >= 1_000);
        assert!(a["estimates"][target].as_u64().unwrap() >= rate);
    }
    let info = rpc(n, "getmempoolinfo", json!([])).await;
    assert_eq!(info["adaptive"], *a);
    assert_eq!(info["minrelaytxfee"], 0.00001000);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn projected_size_selects_the_floor_and_mining_reopens_economy() {
    // Clip the policy's thresholds to four framed payments. This exercises
    // the exact half/full boundaries without hundreds of signatures.
    const LIMIT: usize = 4 * FRAMED;
    let tx = payments();
    let n = adaptive(Some(LIMIT)).await;
    quote(&n, 0, LIMIT, "economy", 1).await;
    submit(&n, &signed(0, 2, 37), Some("fee_too_low")).await;
    submit(&n, &tx[0], None).await;
    quote(&n, FRAMED, LIMIT, "economy", 1).await;
    // This larger payment still costs only 38 qubits at Economy. One
    // additional output would cross the boundary, so Standard applies.
    submit(&n, &signed(1, 3, 38), Some("fee_too_low")).await;
    submit(&n, &tx[1], None).await;
    quote(&n, 2 * FRAMED, LIMIT, "standard", 10).await;
    submit(&n, &signed(2, 2, 372), Some("fee_too_low")).await;
    submit(&n, &tx[2], None).await;
    submit(&n, &tx[3], None).await;
    quote(&n, LIMIT, LIMIT, "legacy", 1_000).await;
    submit(&n, &tx[4], Some("fee_too_low")).await;
    submit(&n, &tx[5], None).await;
    // Space is bounded. A higher rate can displace a cheap transaction.
    assert_eq!(n.node.mempool.lock().len(), 4);
    let block = mine(&n, 2, 1).await.remove(0);
    assert_eq!(block.txs.len(), 4);
    assert_eq!(block.txs[0].txid(), tx[5].txid());
    quote(&n, 0, LIMIT, "economy", 1).await;
    submit(&n, &tx[4], None).await;
    n.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn economy_retains_dust_replacement_and_fanout_guards() {
    let n = adaptive(None).await;
    let f = fix();
    submit(&n, &f.dust, Some("dust")).await;
    submit(&n, &f.pay, None).await;
    submit(&n, &f.pay_small_bump, Some("replacement_fee")).await;
    submit(&n, &f.pay_rbf, None).await;
    // One thousand recipients plus change qualifies. An extra output
    // at the same rounded fee must use the full relay rate instead.
    let split = signed(2, 1_001, 79);
    let over = signed(3, 1_002, 79);
    assert_eq!(split.size().div_ceil(1_000), 79);
    assert_eq!(over.size().div_ceil(1_000), 79);
    submit(&n, &split, None).await;
    submit(&n, &over, Some("fee_too_low")).await;
    submit(&n, &signed(3, 1_002, over.size() as u64), None).await;
    assert_eq!(n.node.mempool.lock().len(), 3);
    n.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn mixed_peers_relay_compatible_payments_and_agree_on_mined_economy() {
    let tx = payments();
    let sender = adaptive(None).await;
    let miner = adaptive(None).await;
    let stock = node_with_base().await;
    quote(&sender, 0, Node::template_tx_room(), "economy", 1).await;
    let original = get_json(&stock, "/v1/fee").await;
    assert_eq!(original["min_relay"], 1_000);
    assert!(original.get("adaptive").is_none());
    assert!(
        rpc(&stock, "getmempoolinfo", json!([]))
            .await
            .get("adaptive")
            .is_none()
    );

    connect(&sender, &miner);
    connect(&stock, &miner);
    wait_for("the mixed peers to connect", 30, || {
        peers(&sender) > 0 && peers(&miner) >= 2 && peers(&stock) > 0
    })
    .await;
    let connections = stock.node.net.ready_peers();
    for payment in &tx[..4] {
        submit(&sender, payment, None).await;
    }
    wait_for("adaptive relay of both rates", 30, || {
        miner.node.mempool.lock().len() == 4
    })
    .await;
    assert!(
        holds_for(Duration::from_secs(2), || stock
            .node
            .mempool
            .lock()
            .is_empty())
        .await
    );
    submit(&stock, &tx[0], Some("fee_too_low")).await;
    // An older wallet ignores the new object. Its ordinary payment,
    // calculated from the unchanged top-level rate, reaches both peers.
    let old_quote = get_json(&sender, "/v1/fee").await;
    let old_fee = (tx[5].size() as u64 * old_quote["min_relay"].as_u64().unwrap()).div_ceil(1_000);
    assert_eq!(old_fee, 37_244);
    submit(&sender, &tx[5], None).await;
    let id = tx[5].txid();
    wait_for("forwarding to a legacy peer", 30, || {
        stock.node.mempool.lock().contains(&id) && miner.node.mempool.lock().contains(&id)
    })
    .await;
    assert_eq!(stock.node.mempool.lock().get(&id).unwrap().fee, old_fee);
    assert_eq!(stock.node.mempool.lock().len(), 1);
    let block = mine(&miner, 2, 1).await.remove(0);
    assert_eq!(block.txs.len(), 5);
    wait_same("both policies accept the block", &[&miner, &stock, &sender]).await;
    let details = stock
        .node
        .net
        .detailed_peers(std::net::Ipv4Addr::LOCALHOST.into())
        .unwrap();
    for peer in connections {
        assert!(
            details
                .iter()
                .any(|p| p.peer == peer && p.ready && p.misbehaviour == 0)
        );
    }
    for node in [sender, miner, stock] {
        assert!(node.node.mempool.lock().is_empty());
        node.stop().await;
    }
}
