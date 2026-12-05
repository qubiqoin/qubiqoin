//! Requirement 7: The mining endpoints: template and submit, shares and blocks, stale
//! jobs.

use crate::common::*;
use qubiqoin_core::BlockHeader;
use qubiqoin_core::reward::share_difficulty;
use qubiqoind::service::Running;
use serde_json::{Value, json};

async fn template(r: &Running, wallet: u32) -> (Value, BlockHeader) {
    let resp = post(
        r,
        "/v1/mining/template",
        &json!({"address": address(wallet)}),
    )
    .await;
    assert_eq!(resp.status, 200, "{}", resp.text());
    let t = resp.json();
    let header = BlockHeader::from_bytes(&hex::decode(t["header"].as_str().unwrap()).unwrap())
        .expect("the template header decodes");
    (t, header)
}

/// A nonce for `header` that is a block (`want_block`), or a share that is
/// not a block.
fn find_nonce(r: &Running, header: &BlockHeader, want_block: bool, from: u64) -> u64 {
    let pow = r.node.chain.pow();
    let ph = header.pow_hash();
    let share_d = share_difficulty(header.difficulty);
    let mut nonce = from;
    loop {
        nonce += 1;
        let v = pow.pow_hash(header.height, &ph, nonce);
        let block = qubiqoin_pow::meets_difficulty(&v, header.difficulty);
        let share = qubiqoin_pow::meets_difficulty(&v, share_d);
        if (want_block && block) || (!want_block && share && !block) {
            return nonce;
        }
    }
}

/// A nonce that meets neither target.
fn find_dud(r: &Running, header: &BlockHeader) -> u64 {
    let pow = r.node.chain.pow();
    let ph = header.pow_hash();
    let share_d = share_difficulty(header.difficulty);
    let mut nonce = 1u64 << 40;
    loop {
        nonce += 1;
        let v = pow.pow_hash(header.height, &ph, nonce);
        if !qubiqoin_pow::meets_difficulty(&v, share_d) {
            return nonce;
        }
    }
}

async fn submit(r: &Running, job: &Value, nonce: u64) -> Value {
    let resp = post(
        r,
        "/v1/mining/submit",
        &json!({"job_id": job["job_id"], "nonce": nonce}),
    )
    .await;
    assert_eq!(resp.status, 200, "{}", resp.text());
    resp.json()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn template_and_submit_produce_a_share_and_a_block() {
    let a = node_with_base().await;
    let b = node_with_base().await;
    connect(&b, &a);
    wait_for("a and b to connect", 30, || {
        peers(&a) >= 1 && peers(&b) >= 1
    })
    .await;

    // A payout address of another network, or no address at all: refused.
    let bad = post(&a, "/v1/mining/template", &json!({"address": "nonsense"})).await;
    assert_eq!(bad.status, 400);
    assert_eq!(bad.json()["error"]["code"], "bad_request");
    let testnet =
        qubiqoin_core::address::Address::new(qubiqoin_core::Network::Testnet, w(4).commitment())
            .encode();
    let bad = post(&a, "/v1/mining/template", &json!({"address": testnet})).await;
    assert_eq!(bad.status, 400);

    // The template: exactly the documented fields.
    let (t, header) = template(&a, 4).await;
    let mut keys: Vec<&str> = t.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort();
    let mut want = vec![
        "job_id",
        "header",
        "height",
        "difficulty",
        "share_difficulty",
        "epoch",
        "seed",
        // What the template builds on and carries, and how old it is.
        "prev",
        "txs",
        "age_ms",
        "max_age_ms",
    ];
    want.sort();
    assert_eq!(keys, want);
    assert!(t["job_id"].is_u64());
    assert_eq!(
        t["header"].as_str().unwrap().len(),
        600,
        "300 bytes of header"
    );
    assert_eq!(t["height"], BASE_HEIGHT + 1);
    assert_eq!(t["difficulty"], header.difficulty.to_string());
    assert_eq!(
        t["share_difficulty"],
        share_difficulty(header.difficulty).to_string()
    );
    assert_eq!(t["epoch"], 0);
    assert_eq!(
        t["seed"],
        hex::encode(qubiqoin_pow::epoch_seed(&a.node.chain.genesis_hash(), 0))
    );
    // The header pays the address that asked, on the current tip, nonce 0.
    assert_eq!(header.miner, w(4).commitment());
    assert_eq!(header.prev, tip(&a).1);
    assert_eq!(header.height, BASE_HEIGHT + 1);
    assert_eq!(header.nonce, 0);
    // Asking again while nothing changed gives the same job.
    let (again, _) = template(&a, 4).await;
    assert_eq!(again["job_id"], t["job_id"]);
    // Another address gets another job.
    let (other, other_header) = template(&a, 5).await;
    assert_ne!(other["job_id"], t["job_id"]);
    assert_eq!(other_header.miner, w(5).commitment());

    // A solution that meets nothing.
    let dud = submit(&a, &t, find_dud(&a, &header)).await;
    assert_eq!(dud["accepted"], false);
    assert!(dud["reason"].as_str().unwrap().contains("share target"));

    // A share: meets the share target, not the block target.
    let share_nonce = find_nonce(&a, &header, false, 0);
    let s = submit(&a, &t, share_nonce).await;
    assert_eq!(s["accepted"], true, "{s}");
    assert_eq!(s["kind"], "share");
    let mut share = header.clone();
    share.nonce = share_nonce;
    assert_eq!(s["hash"], hex32(&share.hash()));
    assert_eq!(get_json(&a, "/v1/shares").await["pending"], 1);
    // The share is relayed to b's pool.
    wait_for("the share to reach b", 30, || {
        b.node.shares.lock().shares.contains_key(&share.hash())
    })
    .await;

    // A block.
    let block_nonce = find_nonce(&a, &header, true, 0);
    let s = submit(&a, &t, block_nonce).await;
    assert_eq!(s["accepted"], true, "{s}");
    assert_eq!(s["kind"], "block");
    let mut solved = header.clone();
    solved.nonce = block_nonce;
    assert_eq!(s["hash"], hex32(&solved.hash()));
    assert_eq!(tip(&a), (BASE_HEIGHT + 1, solved.hash()));
    wait_same("the mined block to reach b", &[&a, &b]).await;

    // The next block credits the share found before.
    let (t2, h2) = template(&a, 4).await;
    assert_ne!(t2["job_id"], t["job_id"]);
    assert_eq!(h2.height, BASE_HEIGHT + 2);
    let s2 = submit(&a, &t2, find_nonce(&a, &h2, true, 0)).await;
    assert_eq!(s2["kind"], "block");
    let block = get_json(&a, &format!("/v1/block/{}", BASE_HEIGHT + 2)).await;
    assert_eq!(block["shares"], 1, "the pending share was credited");
    assert_eq!(block["share_miners"], 1);
    assert_eq!(get_json(&a, "/v1/shares").await["pending"], 0);
    assert!(a.node.chain.share_height(&share.hash()).unwrap().is_some());

    // A second solution of the block job: the block lost the race (the
    // chain moved on), and it is not creditable as a share either, because
    // it is the main-chain block's sibling at a height the window still
    // covers: accepted as a share.
    let late = find_nonce(&a, &header, true, block_nonce);
    let s3 = submit(&a, &t, late).await;
    assert_eq!(s3["accepted"], true, "{s3}");
    assert_eq!(
        s3["kind"], "share",
        "a block that lost the race earns as a share"
    );

    // An unknown job.
    let unknown = post(
        &a,
        "/v1/mining/submit",
        &json!({"job_id": 12345, "nonce": 1}),
    )
    .await;
    assert_eq!(unknown.status, 404);
    assert_eq!(unknown.json()["error"]["code"], "not_found");
    wait_same("both nodes level", &[&a, &b]).await;
    a.stop().await;
    b.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_solution_for_a_stale_job_is_rejected_with_a_reason() {
    let a = node_with_base().await;
    let (t, header) = template(&a, 4).await;
    let nonce = find_nonce(&a, &header, false, 0);

    // The chain moves 32 blocks on: the job's height left the share window.
    mine(&a, 0, qubiqoin_core::params::SHARE_WINDOW).await;
    let s = submit(&a, &t, nonce).await;
    assert_eq!(s["accepted"], false, "{s}");
    let reason = s["reason"].as_str().unwrap();
    assert!(reason.contains("stale job"), "{reason}");
    assert!(reason.contains("share window"), "{reason}");
    assert!(s.get("kind").is_none() && s.get("hash").is_none());

    // A job whose parent was reorganized away.
    let (t, header) = template(&a, 4).await;
    let nonce = find_nonce(&a, &header, false, 0);
    let c = node_with_base().await;
    // c builds a heavier chain from the base; a follows it.
    let branch = mine(&c, 1, qubiqoin_core::params::SHARE_WINDOW + 2).await;
    for b in &branch {
        a.node.submit_block(b.clone()).await.unwrap();
    }
    assert_eq!(tip(&a), tip(&c));
    let s = submit(&a, &t, nonce).await;
    assert_eq!(s["accepted"], false, "{s}");
    assert!(
        s["reason"].as_str().unwrap().contains("stale job"),
        "{}",
        s["reason"]
    );
    a.stop().await;
    c.stop().await;
}
