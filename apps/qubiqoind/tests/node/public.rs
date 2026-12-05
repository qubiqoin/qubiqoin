//! The parts of the HTTP contract that a public explorer and a wallet
//! depend on beyond the field list of `api::the_api_contract`: answers by
//! height name their block and fail when the chain changed; a block of an
//! abandoned branch says so; the transaction proof is one the light client
//! accepts; a name is answered in every state; cache headers; the public
//! mode; countries on the network map; the age of a block template.

use crate::common::*;
use qubiqoind::node::TxOrigin;
use serde_json::{Value, json};
use std::time::Duration;

fn err_code(r: &Resp) -> String {
    r.json()["error"]["code"].as_str().unwrap_or("").to_string()
}

/// Every answer addressed by height carries the hash
/// of the block it answered for, `expect_hash` turns "another block now"
/// into a distinct error, and a block that left the main chain says so.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn answers_by_height_name_their_block_and_fail_when_the_chain_changed() {
    let f = fix();
    let n = node_with_base().await;
    n.node
        .accept_tx(f.pay.clone(), TxOrigin::Local)
        .await
        .unwrap();
    let old = mine(&n, 0, 1).await.remove(0);
    let h = BASE_HEIGHT + 1;
    let old_hash = hex32(&old.hash());
    let base_tip = hex32(&n.node.chain.main_hash(BASE_HEIGHT).unwrap().unwrap());
    let pay_id = hex32(&f.pay.txid());

    let v = get_json(&n, &format!("/v1/block/{h}")).await;
    assert_eq!(v["hash"], old_hash);
    assert_eq!(v["in_main_chain"], true);
    assert_eq!(v["confirmations"], 1);
    let t = get_json(&n, &format!("/v1/tx/{pay_id}")).await;
    assert_eq!(
        (&t["status"], &t["in_main_chain"]),
        (&json!("confirmed"), &json!(true))
    );
    assert_eq!(t["block"], old_hash);
    // The expected hash is the one there: answered as without it.
    for path in [
        format!("/v1/block/{h}?expect_hash={old_hash}"),
        format!("/v1/header/{h}?expect_hash={old_hash}"),
        format!("/v1/rawblock/{h}?expect_hash={old_hash}"),
        format!("/v1/filter/{h}?expect_hash={old_hash}"),
        format!("/v1/headers?from={h}&count=5&expect_hash={old_hash}&expect_prev={base_tip}"),
        format!("/v1/filters?from={h}&count=5&expect_hash={old_hash}"),
        format!(
            "/v1/mmrproof?height={BASE_HEIGHT}&tip={h}&expect_hash={base_tip}&expect_tip_hash={old_hash}"
        ),
    ] {
        assert_eq!(get(&n, &path).await.status, 200, "{path}");
    }

    // Another branch from the base chain, with more work: a reorganization.
    let c = node_with_base().await;
    let branch = mine(&c, 2, 3).await;
    for b in &branch {
        n.node.submit_block(b.clone()).await.unwrap();
    }
    let new_hash = hex32(&branch[0].hash());
    assert_ne!(new_hash, old_hash);

    // By height the node answers for the block that is there now, and the
    // answer says which one that is.
    let v = get_json(&n, &format!("/v1/block/{h}")).await;
    assert_eq!(v["hash"], new_hash);
    assert_eq!(v["in_main_chain"], true);
    assert_eq!(
        get_json(&n, &format!("/v1/header/{h}")).await["hash"],
        new_hash
    );
    assert_eq!(
        get_json(&n, &format!("/v1/filter/{h}")).await["hash"],
        new_hash
    );
    let raw = get(&n, &format!("/v1/rawblock/{h}")).await;
    assert_eq!(raw.header("x-block-hash"), Some(new_hash.as_str()));
    let hs = get_json(&n, &format!("/v1/headers?from={h}&count=2")).await;
    assert_eq!(hs["first_hash"], new_hash);
    let p = get_json(&n, &format!("/v1/mmrproof?height={h}&tip={}", h + 2)).await;
    assert_eq!(p["block"], new_hash);
    assert_eq!(p["tip_hash"], hex32(&branch[2].hash()));
    assert_eq!(
        get_json(&n, "/v1/flyclient?heights=3").await["tip_hash"],
        hex32(&branch[2].hash())
    );

    // A caller that still means the old block is told that the chain
    // changed, with the hash that is there now: never another block's data.
    for path in [
        format!("/v1/block/{h}?expect_hash={old_hash}"),
        format!("/v1/header/{h}?expect_hash={old_hash}"),
        format!("/v1/rawblock/{h}?expect_hash={old_hash}"),
        format!("/v1/filter/{h}?expect_hash={old_hash}"),
        format!("/v1/headers?from={h}&count=5&expect_hash={old_hash}"),
        format!("/v1/headers?from={}&count=5&expect_prev={old_hash}", h + 1),
        format!("/v1/filters?from={h}&count=5&expect_hash={old_hash}"),
        format!("/v1/filters?from={}&count=5&expect_prev={old_hash}", h + 1),
        format!(
            "/v1/mmrproof?height={h}&tip={}&expect_hash={old_hash}",
            h + 2
        ),
        format!("/v1/mmrproof?height=3&tip={h}&expect_tip_hash={old_hash}"),
    ] {
        let r = get(&n, &path).await;
        assert_eq!(r.status, 409, "{path}: {}", r.text());
        let e = &r.json()["error"];
        assert_eq!(e["code"], "chain_changed", "{path}");
        assert_eq!(e["hash"], new_hash, "{path}");
        assert!(e["height"].is_u64() && e["message"].is_string(), "{path}");
        assert_eq!(r.header("cache-control"), Some("no-store"), "{path}");
    }
    // A height nobody has yet, with an expectation: the same error, no hash.
    let r = get(&n, &format!("/v1/block/{}?expect_hash={old_hash}", h + 50)).await;
    assert_eq!((r.status, err_code(&r).as_str()), (409, "chain_changed"));
    assert!(r.json()["error"]["hash"].is_null());
    // Without an expectation it is simply not there.
    assert_eq!(get(&n, &format!("/v1/block/{}", h + 50)).await.status, 404);
    // An expectation that is not a hash, or that contradicts the path.
    assert_eq!(
        get(&n, &format!("/v1/block/{h}?expect_hash=xyz"))
            .await
            .status,
        400
    );
    let r = get(&n, &format!("/v1/block/{new_hash}?expect_hash={old_hash}")).await;
    assert_eq!(r.status, 400);
    assert_eq!(
        get(&n, &format!("/v1/headers?from=0&expect_prev={old_hash}"))
            .await
            .status,
        400
    );

    // The abandoned block is still served by its hash, and says what it is:
    // not on the main chain, no confirmations, no payouts.
    let v = get_json(&n, &format!("/v1/block/{old_hash}")).await;
    assert_eq!(v["hash"], old_hash);
    assert_eq!(v["in_main_chain"], false);
    assert_eq!(v["confirmations"], 0);
    assert_eq!(v["payouts"], json!([]));
    assert_eq!(v["txs"][0]["txid"], pay_id);
    assert_eq!(
        get_json(&n, &format!("/v1/header/{old_hash}")).await["hash"],
        old_hash
    );
    let rpc_block = rpc(&n, "getblock", json!([old_hash])).await;
    assert_eq!(rpc_block["confirmations"], -1, "as Bitcoin Core marks it");
    // Its transaction went back to the mempool: not confirmed any more.
    let t = get_json(&n, &format!("/v1/tx/{pay_id}")).await;
    assert_eq!(
        (&t["status"], &t["in_main_chain"]),
        (&json!("mempool"), &json!(false))
    );
    assert!(t["block"].is_null() && t["height"].is_null() && t["time"].is_null());
    assert_eq!(get(&n, &format!("/v1/txproof/{pay_id}")).await.status, 404);
    n.stop().await;
    c.stop().await;
}

fn tx_proof_of(v: &Value) -> qubiqoin_light::TxProof {
    qubiqoin_light::TxProof {
        height: v["height"].as_u64().unwrap(),
        tx: hex::decode(v["tx"].as_str().unwrap()).unwrap(),
        proof: serde_json::from_value(v["proof"].clone()).unwrap(),
        witness: serde_json::from_value(v["witness"].clone()).unwrap(),
    }
}

/// The light client accepts the node's proof for every transaction
/// of a block and rejects each way of tampering with it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_light_client_accepts_the_nodes_transaction_proof_and_no_tampered_one() {
    use qubiqoin_light::verify::verify_tx_inclusion;
    let f = fix();
    let n = node_with_base().await;
    for tx in [&f.pay, &f.commit, &f.spare] {
        n.node.accept_tx(tx.clone(), TxOrigin::Local).await.unwrap();
    }
    let block = mine(&n, 0, 1).await.remove(0);
    assert_eq!(block.txs.len(), 3);
    mine(&n, 0, 2).await;
    let header = block.header.clone();

    let mut proofs = Vec::new();
    for (i, tx) in block.txs.iter().enumerate() {
        let txid = tx.txid();
        let v = get_json(&n, &format!("/v1/txproof/{}", hex32(&txid))).await;
        assert_eq!(v["height"], header.height);
        assert_eq!(v["block"], hex32(&block.hash()));
        assert_eq!(v["index"], i);
        assert_eq!(v["confirmations"], 3);
        assert_eq!(v["tx_root"], hex32(&header.tx_root));
        assert_eq!(v["witness_root"], hex32(&header.witness_root));
        let proof = tx_proof_of(&v);
        // The light client's own check, against the header it verified.
        let inc = verify_tx_inclusion(&header, &proof, Some(&txid)).expect("the proof verifies");
        assert_eq!(inc.txid, txid);
        assert_eq!(inc.index, i as u64);
        assert_eq!(inc.tx, *tx);
        assert!(inc.witness_proven, "the witnesses are proven too");
        proofs.push((txid, proof));
    }

    // Tampering. Each of these must be refused.
    let (txid, good) = proofs[0].clone();
    let (other_id, other) = proofs[1].clone();
    let mut cases: Vec<(&str, qubiqoin_light::TxProof)> = Vec::new();
    let mut p = good.clone();
    p.proof.siblings[0][0] ^= 1;
    cases.push(("a sibling of the transaction path changed", p));
    let mut p = good.clone();
    p.proof.index ^= 1;
    cases.push(("another index", p));
    let mut p = good.clone();
    p.proof.leaf_count += 1;
    cases.push(("another leaf count", p));
    let mut p = good.clone();
    p.proof.siblings.pop();
    cases.push(("a shorter path", p));
    let mut p = good.clone();
    p.height += 1;
    cases.push(("another height", p));
    let mut p = good.clone();
    p.tx = other.tx.clone();
    cases.push(("another transaction under this path", p));
    let mut p = good.clone();
    p.witness = other.witness.clone();
    cases.push(("the witness path of another transaction", p));
    let mut p = good.clone();
    if let Some(w) = p.witness.as_mut() {
        w.siblings[0][31] ^= 0x80;
    }
    cases.push(("a sibling of the witness path changed", p));
    for (what, p) in &cases {
        assert!(
            verify_tx_inclusion(&header, p, Some(&txid)).is_err(),
            "accepted: {what}"
        );
    }
    // A valid proof of one transaction is not a proof of another, and not
    // a proof against another header.
    assert!(verify_tx_inclusion(&header, &good, Some(&other_id)).is_err());
    let next = n.node.chain.header_at(header.height + 1).unwrap().unwrap();
    assert!(verify_tx_inclusion(&next, &good, Some(&txid)).is_err());
    // Without the witness path the transaction is proven and its witnesses
    // are not, and the light client says so.
    let mut bare = good.clone();
    bare.witness = None;
    let inc = verify_tx_inclusion(&header, &bare, Some(&txid)).unwrap();
    assert!(!inc.witness_proven);

    // What the route refuses.
    assert_eq!(
        get(&n, &format!("/v1/txproof/{}", "11".repeat(32)))
            .await
            .status,
        404
    );
    assert_eq!(get(&n, "/v1/txproof/abc").await.status, 400);
    n.stop().await;
}

/// A name is answered in every state, with the height its record
/// was written at.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_name_is_answered_in_every_state() {
    let f = fix();
    let n = node_with_base().await;
    let never = get_json(&n, "/v1/name/alice").await;
    assert_eq!(
        (&never["state"], &never["registrable"]),
        (&json!("available"), &json!(true))
    );
    assert!(never["outpoint"].is_null() && never["updated_height"].is_null());

    n.node
        .accept_tx(f.commit.clone(), TxOrigin::Local)
        .await
        .unwrap();
    mine(&n, 0, 2).await;
    n.node
        .accept_tx(f.register.clone(), TxOrigin::Local)
        .await
        .unwrap();
    mine(&n, 0, 1).await;
    let registered = BASE_HEIGHT + 3;
    let (expiry, grace_end) = (registered + 60, registered + 80);
    let reg_out = format!("{}:0", hex32(&f.register.txid()));

    let v = get_json(&n, "/v1/name/alice").await;
    assert_eq!(
        (&v["state"], &v["registrable"]),
        (&json!("active"), &json!(false))
    );
    assert_eq!(v["registered"], registered);
    assert_eq!(v["updated_height"], registered);
    assert_eq!(v["expiry"], expiry);
    assert_eq!(v["grace_end"], grace_end);
    assert_eq!(v["owner"], address(0));

    // The last block of the term, then the first block of the grace period.
    mine(&n, 0, expiry - 1 - registered).await;
    assert_eq!(tip(&n).0, expiry - 1);
    assert_eq!(get_json(&n, "/v1/name/alice").await["state"], "active");
    mine(&n, 0, 1).await;
    let v = get_json(&n, "/v1/name/alice").await;
    assert_eq!(
        (&v["state"], &v["registrable"]),
        (&json!("grace"), &json!(false))
    );
    assert_eq!(v["outpoint"], reg_out);
    assert_eq!(v["owner"], address(0), "the owner can still renew");
    assert_eq!(
        rpc_err(&n, "name_resolve", json!(["alice"])).await["code"],
        -5
    );

    // After the grace period the record is still answered, as expired: the
    // name can be registered again by anyone.
    mine(&n, 0, grace_end - expiry - 1).await;
    assert_eq!(get_json(&n, "/v1/name/alice").await["state"], "grace");
    mine(&n, 0, 1).await;
    let v = get_json(&n, "/v1/name/alice").await;
    assert_eq!(
        (&v["state"], &v["registrable"]),
        (&json!("expired"), &json!(true))
    );
    assert_eq!(v["outpoint"], reg_out, "the last record");
    assert_eq!(v["registered"], registered);
    assert_eq!(v["updated_height"], registered);
    assert_eq!(v["expiry"], expiry);
    assert_eq!(v["grace_end"], grace_end);
    assert_eq!(v["fee_to_register"], 100_000_000);
    let info = rpc(&n, "name_info", json!(["alice"])).await;
    assert_eq!(info["state"], "expired");
    assert_eq!(info["updated_height"], registered);
    n.stop().await;
}

/// Every answer says whether and how long it may be cached.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn answers_carry_cache_headers_and_tags() {
    let f = fix();
    let n = node_with_base().await;
    n.node
        .accept_tx(f.pay.clone(), TxOrigin::Local)
        .await
        .unwrap();
    mine(&n, 0, 1).await;
    n.node
        .accept_tx(f.child.clone(), TxOrigin::Local)
        .await
        .unwrap();
    let tip_hash = hex32(&tip(&n).1);
    let pay_id = hex32(&f.pay.txid());
    let child_id = hex32(&f.child.txid());
    let cc = |r: &Resp| r.header("cache-control").unwrap_or("").to_string();

    // Tips: a few seconds.
    for path in [
        "/v1/info".to_string(),
        "/v1/supply".to_string(),
        "/v1/blocks".to_string(),
        "/v1/fee".to_string(),
        "/v1/shares".to_string(),
        "/v1/peers".to_string(),
        "/v1/stats".to_string(),
        "/v1/name/alice".to_string(),
        format!("/v1/block/{}", BASE_HEIGHT + 1),
        // By hash, but with `confirmations` in it: not immutable.
        format!("/v1/block/{tip_hash}"),
        format!("/v1/header/{}", BASE_HEIGHT + 1),
        format!("/v1/rawblock/{}", BASE_HEIGHT + 1),
        format!("/v1/tx/{pay_id}"),
        format!("/v1/rawtx/{pay_id}"),
        format!("/v1/txproof/{pay_id}"),
        "/v1/headers?from=1&count=2".to_string(),
    ] {
        let r = get(&n, &path).await;
        assert_eq!(
            (r.status, cc(&r).as_str()),
            (200, "public, max-age=5"),
            "{path}"
        );
    }
    // Addressed by hash and independent of the chain: for ever.
    for path in [
        format!("/v1/header/{tip_hash}"),
        format!("/v1/rawblock/{tip_hash}"),
        format!("/v1/filter/{tip_hash}"),
    ] {
        let r = get(&n, &path).await;
        assert_eq!(
            (r.status, cc(&r).as_str()),
            (200, "public, max-age=31536000, immutable"),
            "{path}"
        );
    }
    // Never: the mempool, health, unspent outputs, errors, writes.
    for path in [
        "/v1/mempool".to_string(),
        "/v1/health".to_string(),
        format!("/v1/utxo/{pay_id}/0"),
        format!("/v1/tx/{child_id}"),
        format!("/v1/rawtx/{child_id}"),
        "/v1/node/self".to_string(),
        "/v1/block/999999".to_string(),
        "/v1/nothing".to_string(),
        "/v1/richlist".to_string(),
        "/v1/swap/offers".to_string(),
    ] {
        let r = get(&n, &path).await;
        assert_eq!(cc(&r), "no-store", "{path} ({})", r.status);
        assert_eq!(r.header("etag"), None, "{path}");
    }
    let r = post(&n, "/v1/tx", &json!({"hex": "00"})).await;
    assert_eq!((r.status, cc(&r).as_str()), (400, "no-store"));
    let r = post(
        &n,
        "/rpc",
        &json!({"jsonrpc": "2.0", "id": 1, "method": "getblockcount"}),
    )
    .await;
    assert_eq!((r.status, cc(&r).as_str()), (200, "no-store"));
    // Rebuilt at most twice a minute, and decided by the input alone.
    assert_eq!(cc(&get(&n, "/v1/netmap").await), "public, max-age=30");
    assert_eq!(
        cc(&get(&n, &format!("/v1/validate/{}", address(0))).await),
        "public, max-age=3600"
    );

    // A tag, and a conditional request that costs no body.
    let r = get(&n, "/v1/supply").await;
    let tag = r.header("etag").expect("a tag").to_string();
    assert!(tag.starts_with('"') && tag.len() == 34, "{tag}");
    let again = http(
        n.api_addr,
        "GET",
        "/v1/supply",
        None,
        &[("If-None-Match", &tag)],
    )
    .await;
    assert_eq!(again.status, 304);
    assert!(again.body.is_empty());
    assert_eq!(again.header("etag"), Some(tag.as_str()));
    assert_eq!(cc(&again), "public, max-age=5");
    let other = http(
        n.api_addr,
        "GET",
        "/v1/supply",
        None,
        &[("If-None-Match", "\"x\"")],
    )
    .await;
    assert_eq!(other.status, 200);
    // The tag changes with the answer.
    mine(&n, 0, 1).await;
    let changed = http(
        n.api_addr,
        "GET",
        "/v1/supply",
        None,
        &[("If-None-Match", &tag)],
    )
    .await;
    assert_eq!(changed.status, 200);
    assert_ne!(changed.header("etag"), Some(tag.as_str()));
    // A raw block's tag is its hash.
    let r = get(&n, &format!("/v1/rawblock/{tip_hash}")).await;
    let quoted = format!("\"{tip_hash}\"");
    assert_eq!(r.header("etag"), Some(quoted.as_str()));
    assert_eq!(r.header("x-block-hash"), Some(tip_hash.as_str()));
    let again = http(
        n.api_addr,
        "GET",
        &format!("/v1/rawblock/{tip_hash}"),
        None,
        &[("If-None-Match", &quoted)],
    )
    .await;
    assert_eq!(again.status, 304);

    // Buried under a hundred blocks: a minute. Still not for ever.
    mine(&n, 0, 100).await;
    for path in [
        "/v1/block/1".to_string(),
        "/v1/header/1".to_string(),
        "/v1/rawblock/1".to_string(),
        "/v1/filter/1".to_string(),
        format!("/v1/tx/{pay_id}"),
    ] {
        assert_eq!(cc(&get(&n, &path).await), "public, max-age=60", "{path}");
    }
    n.stop().await;
}

/// `--public-api`: what a public explorer must not expose is turned off for
/// every caller, this computer included, and nothing else changes.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_public_mode_takes_routes_away_and_adds_none() {
    let mut cfg = config();
    cfg.public_api = true;
    cfg.reach = true;
    let n = start(cfg).await;
    load_base(&n).await;
    let p = node().await;
    connect(&p, &n);
    wait_for("a peer", 30, || peers(&n) >= 1).await;

    let off = |r: &Resp| (r.status, err_code(r));
    let disabled = (403, "disabled_in_public_mode".to_string());
    let r = post(&n, "/v1/mining/template", &json!({"address": address(1)})).await;
    assert_eq!(off(&r), disabled);
    let r = post(&n, "/v1/mining/submit", &json!({"job_id": 1, "nonce": "1"})).await;
    assert_eq!(off(&r), disabled);
    assert_eq!(off(&get(&n, "/v1/node/self").await), disabled);
    assert_eq!(off(&get(&n, "/v1/reach").await), disabled);
    // Through a proxy it is the same.
    let r = http(
        n.api_addr,
        "POST",
        "/v1/mining/template",
        Some(&json!({"address": address(1)}).to_string()),
        &[("X-Real-IP", "203.0.113.7")],
    )
    .await;
    assert_eq!(off(&r), disabled);

    // Peers: how many, and nothing about any of them.
    let v = get_json(&n, "/v1/peers").await;
    assert_eq!(v["count"], 1);
    assert_eq!(v["inbound"], 1);
    assert_eq!(v["peers"], json!([]));
    let e = rpc_err(&n, "getpeerinfo", json!([])).await;
    assert_eq!(e["code"], -1);
    assert_eq!(rpc(&n, "getconnectioncount", json!([])).await, json!(1));
    let info = get_json(&n, "/v1/info").await;
    assert_eq!(info["public_api"], true);
    assert_eq!(info["peers"], 1);

    // Everything an explorer reads is there as before, and a transaction
    // can still be handed in (and is validated).
    for path in [
        "/v1/supply",
        "/v1/blocks",
        "/v1/block/1",
        "/v1/mempool",
        "/v1/health",
        "/v1/netmap",
        "/v1/stats",
        "/v1/shares",
        "/v1/name/alice",
        "/v1/fee",
    ] {
        assert_eq!(get(&n, path).await.status, 200, "{path}");
    }
    let r = post(&n, "/v1/tx", &json!({"hex": "00"})).await;
    assert_eq!((r.status, err_code(&r).as_str()), (400, "decode"));
    assert_eq!(
        get(&n, &format!("/v1/miner/{}", address(0))).await.status,
        200,
        "a miner's account is chain data"
    );
    n.stop().await;
    p.stop().await;
}

/// With a table of countries from the operator the network map counts the
/// observed nodes per country (with the centre of the country), ties no
/// count to a node and never shows an address; the peer list carries a
/// rounded latency.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_network_map_places_nodes_by_country_only() {
    let dir = tempfile::tempdir().unwrap();
    let table = dir.path().join("ranges.csv");
    std::fs::write(
        &table,
        "# test data\n127.0.0.0,127.255.255.255,DE\n::1,::1,JP\n",
    )
    .unwrap();
    let mut cfg = config();
    cfg.geo_db = Some(table);
    cfg.geo_attribution = Some("test table".into());
    let a = start(cfg).await;
    let b = node().await;
    connect(&b, &a);
    wait_for("the nodes to know each other", 30, || {
        a.node.net.network_map().len() == 1 && b.node.net.network_map().len() == 1
    })
    .await;

    let r = get(&a, "/v1/netmap").await;
    let v = r.json();
    assert_eq!(v["geography"], "country");
    assert_eq!(v["geography_attribution"], "test table");
    // A count per country, with the centre of the country in whole degrees.
    assert_eq!(
        v["countries"],
        json!([{"country": "DE", "lat": 51, "lon": 10, "nodes": 1}])
    );
    // The node's own entry says nothing about a place.
    let node = &v["nodes"][0];
    assert!(node["country"].is_null() && node["lat"].is_null() && node["lon"].is_null());
    // Nothing of the address, in any form.
    let text = r.text();
    for part in ["127.", "::1", "localhost"] {
        assert!(!text.contains(part), "the map contains {part:?}: {text}");
    }
    // The node without a table says nothing about places.
    let v = get_json(&b, "/v1/netmap").await;
    assert_eq!(v["geography"], "none");
    assert_eq!(v["countries"], json!([]));
    assert!(v["nodes"][0]["country"].is_null() && v["nodes"][0]["lat"].is_null());

    // Latency: measured from this node's pings, rounded up to 10 ms.
    wait_for("a pong", 60, || {
        a.node
            .net
            .public_peers()
            .first()
            .is_some_and(|p| p.latency_ms.is_some())
    })
    .await;
    let v = get_json(&a, "/v1/peers").await;
    let ms = v["peers"][0]["latency_ms"].as_u64().expect("a latency");
    assert!(ms >= 10 && ms % 10 == 0, "{ms}");
    let info = rpc(&a, "getpeerinfo", json!([])).await;
    assert_eq!(info[0]["pingtime_ms"], ms);

    // A table that does not parse stops the node at start, with the line.
    let bad = dir.path().join("bad.csv");
    std::fs::write(&bad, "1.0.0.0,1.0.0.255,AU\n1.0.1.0,nonsense,CN\n").unwrap();
    let mut cfg = config();
    cfg.geo_db = Some(bad);
    let e = match qubiqoind::service::start(cfg).await {
        Ok(_) => panic!("started with a broken table"),
        Err(e) => e.to_string(),
    };
    assert!(e.contains("line 2"), "{e}");
    a.stop().await;
    b.stop().await;
}

/// A template is handed out again for a while although the
/// mempool changed; its age is in the answer; a new tip ends it at once.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_template_says_its_age_and_ends_with_the_tip() {
    let f = fix();
    let n = node_with_base().await;
    let ask = |r: &TestNode| {
        let addr = r.api_addr;
        async move {
            http(
                addr,
                "POST",
                "/v1/mining/template",
                Some(&json!({"address": address(1)}).to_string()),
                &[],
            )
            .await
            .json()
        }
    };
    let t1 = ask(&n).await;
    assert_eq!(t1["txs"], 0);
    assert_eq!(t1["max_age_ms"], 10_000);
    assert_eq!(t1["prev"], hex32(&tip(&n).1));
    tokio::time::sleep(Duration::from_millis(30)).await;
    // The mempool changes: within the reuse time the same template comes
    // back, older.
    n.node
        .accept_tx(f.pay.clone(), TxOrigin::Local)
        .await
        .unwrap();
    let t2 = ask(&n).await;
    assert_eq!(t2["job_id"], t1["job_id"]);
    assert_eq!(t2["txs"], 0);
    assert!(t2["age_ms"].as_u64() >= Some(t1["age_ms"].as_u64().unwrap() + 30));
    assert!(t2["age_ms"].as_u64() < t2["max_age_ms"].as_u64());
    // A new tip: a new template at once, on the new tip.
    mine(&n, 0, 1).await;
    let t3 = ask(&n).await;
    assert_ne!(t3["job_id"], t1["job_id"]);
    assert_eq!(t3["prev"], hex32(&tip(&n).1));
    assert_eq!(t3["height"], BASE_HEIGHT + 2);
    assert!(t3["age_ms"].as_u64() < Some(5_000));
    n.stop().await;

    // The reuse time is what holds a new transaction back, and nothing else.
    let mut cfg = config();
    cfg.options.template_reuse = Duration::ZERO;
    let m = start(cfg).await;
    load_base(&m).await;
    let t1 = ask(&m).await;
    m.node
        .accept_tx(f.pay.clone(), TxOrigin::Local)
        .await
        .unwrap();
    let t2 = ask(&m).await;
    assert_ne!(t2["job_id"], t1["job_id"]);
    assert_eq!(t2["txs"], 1);
    // Nothing changed: the same template, however short the reuse time.
    assert_eq!(ask(&m).await["job_id"], t2["job_id"]);
    m.stop().await;
}
