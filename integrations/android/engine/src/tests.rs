//! Disposable wallets only. Public chain reads require explicit opt-in.

use super::*;
use qubiqoin_client::amount::parse_qbq;
use qubiqoin_core::{Network, address::Address};
use qubiqoin_wallet_core::{RecoveryPhrase, Wallet};
use tempfile::tempdir;

const TEST_PASSWORD: &str = "TEST-Jeep#7-Linen-Puddle+9";

fn request(engine: &Engine, path: &Path, op: &str, args: Value) -> Result<Value> {
    engine.request(path, op, Zeroizing::new(serde_json::to_vec(&args).unwrap()))
}

#[test]
fn round_trip_lock_authentication_and_mainnet_backup() {
    let dir = tempdir().unwrap();
    let engine = Engine::default();
    let app = |op, args| request(&engine, dir.path(), op, args);
    assert_eq!(app("status", json!({})).unwrap()["exists"], false);
    assert!(app("create", json!({"password":"weak"})).is_err());
    assert!(app("restore", json!({"password":TEST_PASSWORD, "phrase":"bad"})).is_err());
    let password = || json!({"password": TEST_PASSWORD});
    let first = app(
        "create",
        json!({"password":TEST_PASSWORD,"network":"mainnet"}),
    )
    .unwrap();
    let words = first["phrase"].as_str().unwrap();
    assert!(RecoveryPhrase::parse(words).is_ok());
    let address = first["address"].as_str().unwrap();
    assert!(Address::decode_for(Network::Mainnet, address).is_ok());
    assert_eq!(first["backupConfirmed"], false);
    assert_eq!(first["btcAddress"], "");
    let path = dir.path().join("mobile.wallet");
    let raw = std::fs::read(&path).unwrap();
    for secret in [words, TEST_PASSWORD, address] {
        assert!(!raw.windows(secret.len()).any(|v| v == secret.as_bytes()));
    }
    assert!(app("create", password()).is_err());
    assert!(app("restore", json!({"password":TEST_PASSWORD,"phrase":words})).is_err());
    assert!(std::fs::read(&path).unwrap() == raw);
    for op in ["review", "send"] {
        assert!(app(op, json!({})).unwrap_err().contains("backup"));
    }
    let backed_up = app("confirmBackup", json!({})).unwrap();
    assert!(
        backed_up["btcAddress"]
            .as_str()
            .unwrap()
            .starts_with("bc1q")
    );
    assert!(app("review", json!({})).unwrap_err().contains("recipients"));
    assert!(
        app("sync", json!({"node":"http://localhost"}))
            .unwrap_err()
            .contains("HTTPS")
    );
    assert!(app("sync", json!({"node":"https://user@example.com"})).is_err());
    assert!(app("send", password()).unwrap_err().contains("expired"));
    engine.lock();
    assert_eq!(
        app("status", json!({})).unwrap(),
        json!({"exists":true,"unlocked":false})
    );
    assert!(app("reveal", password()).is_err());
    assert!(app("unlock", json!({"password":"invalid"})).is_err());
    let reopened = app("unlock", password()).unwrap();
    assert_eq!(reopened["address"], first["address"]);
    assert_eq!(reopened["btcAddress"], backed_up["btcAddress"]);
    assert!(reopened.get("phrase").is_none());
    assert!(
        app("authenticate", password())
            .unwrap()
            .get("phrase")
            .is_none()
    );
    assert!(app("authenticate", json!({"password":"invalid"})).is_err());
    assert!(app("reveal", json!({"password":"invalid"})).is_err());
    assert!(app("reveal", password()).unwrap()["phrase"] == first["phrase"]);
    let restored_dir = tempdir().unwrap();
    let restored = request(
        &engine,
        restored_dir.path(),
        "restore",
        json!({"password":TEST_PASSWORD,"network":"mainnet", "phrase":words}),
    )
    .unwrap();
    assert_eq!(restored["address"], first["address"]);
    assert_eq!(restored["btcAddress"], backed_up["btcAddress"]);
    assert_eq!(restored["backupConfirmed"], true);
    assert!(restored.get("phrase").is_none());
    assert!(
        Wallet::open(&path, TEST_PASSWORD, None)
            .unwrap()
            .warnings()
            .is_empty()
    );
}

#[test]
#[ignore = "set QBQ_MAINNET_READ=1 to read public headers and filters from the genesis block"]
fn public_mainnet_read_only() {
    if std::env::var("QBQ_MAINNET_READ").as_deref() != Ok("1") {
        return;
    }
    let dir = tempdir().unwrap();
    let engine = Engine::default();
    let app = |op, args| request(&engine, dir.path(), op, args);
    let auth = || json!({"password":TEST_PASSWORD});
    let first = app("create", auth()).unwrap();
    assert_eq!(first["network"], "mainnet");
    app("confirmBackup", json!({})).unwrap();
    let snapshot = app("sync", json!({})).unwrap();
    let height = snapshot["verifiedTip"].as_u64().unwrap();
    assert_eq!(snapshot["lightNode"], "https://api.qubiqoin.com");
    assert!(height > 0);
    assert_eq!(snapshot["height"], height);
    assert_eq!(
        parse_qbq(snapshot["available"].as_str().unwrap()).unwrap(),
        0
    );
    assert!(snapshot["history"].as_array().unwrap().is_empty());
    eprintln!("Verified the public mainnet tip at height {height}.");
    engine.lock();
    let reopened = app("unlock", auth()).unwrap();
    assert_eq!(reopened["height"], height);
    let review = app(
        "review",
        json!({
            "node":"", "recipients":[{"address": first["address"], "amount":"1"}]
        }),
    )
    .unwrap_err();
    assert!(review.contains("Insufficient"), "{review}");
}

#[test]
fn invoice_addresses_are_dedicated_persisted_and_never_reissued() {
    let dir = tempdir().unwrap();
    let engine = Engine::default();
    let app = |op, args| request(&engine, dir.path(), op, args);
    let auth = || json!({"password": TEST_PASSWORD, "network":"devnet"});
    let first = app("create", auth()).unwrap();
    app("confirmBackup", json!({})).unwrap();
    let invoice = app("invoiceAddress", json!({})).unwrap();
    assert_ne!(invoice["invoiceAddress"], first["address"]);
    assert_eq!(invoice["address"], first["address"]);
    engine.lock();
    let unlocked = app("unlock", auth()).unwrap();
    assert_eq!(unlocked["address"], first["address"]);
    let next = app("invoiceAddress", json!({})).unwrap();
    assert_ne!(next["invoiceAddress"], invoice["invoiceAddress"]);
    assert_eq!(next["address"], first["address"]);
    let ordinary = app("newAddress", json!({})).unwrap();
    assert_ne!(ordinary["address"], next["invoiceAddress"]);
    assert_ne!(ordinary["address"], first["address"]);
    let err = app("review", json!({"invoiceExpires": 1})).unwrap_err();
    assert!(err.contains("invoice has expired"));
}

#[test]
fn mainnet_bitcoin_matches_the_desktop_recovery_vector() {
    let dir = tempdir().unwrap();
    let phrase = RecoveryPhrase::from_entropy(&[45; 48]).to_text();
    let response = request(
        &Engine::default(),
        dir.path(),
        "restore",
        json!({"password":TEST_PASSWORD,"network":"mainnet","phrase":phrase.as_str()}),
    )
    .unwrap();
    assert_eq!(
        response["btcAddress"],
        "bc1qyxkhn8seh8uysztxcmm8w5ja3etkjgws50kkhc"
    );
}

#[test]
fn lock_invalidates_in_flight_work_without_waiting_for_the_worker() {
    let engine = Engine::default();
    let _worker = engine.requests.lock().unwrap();
    let lease = Lease {
        engine: &engine,
        epoch: 0,
    };
    engine.lock();
    assert_eq!(lease.check().unwrap_err(), LOCKED);
    assert!(engine.slot(lease).is_err());
}

// The signing fixture and Bitcoin Core RPC helper compile only in host tests.
// There is intentionally no BTC spending operation in the Android ABI.
#[test]
#[ignore = "set QBQ_REGTEST_BIN to a disposable Bitcoin Core test installation"]
fn recovered_mobile_bitcoin_key_spends_only_on_isolated_regtest() {
    use btc::{
        Address as BitcoinAddress, Amount, CompressedPublicKey, Network as BitcoinNetwork,
        Sequence, Transaction, TxIn, TxOut, Witness,
        absolute::LockTime,
        ecdsa,
        secp256k1::{Message, Secp256k1, SecretKey},
        sighash::{EcdsaSighashType, SighashCache},
        transaction::Version,
    };
    use qubiqoin_swap::bitcoin as btc;
    let node = regtest::Regtest::start(qubiqoin_core::now());
    let work = tempdir().unwrap();
    let words = RecoveryPhrase::generate().unwrap();
    let restored = request(
        &Engine::default(),
        work.path(),
        "restore",
        json!({
            "network":"mainnet", "password":TEST_PASSWORD, "phrase":words.to_text().as_str()
        }),
    )
    .unwrap();
    let displayed = restored["btcAddress"]
        .as_str()
        .unwrap()
        .parse::<BitcoinAddress<_>>()
        .unwrap()
        .require_network(BitcoinNetwork::Bitcoin)
        .unwrap();
    let secp = Secp256k1::new();
    let material = words
        .master_seed("")
        .derive_secret("QBQ/Bitcoin/main/P2WPKH/v1", b"account/0/receive/0");
    let mut key = SecretKey::from_slice(&*material).unwrap();
    let public = key.public_key(&secp);
    let source = BitcoinAddress::p2wpkh(&CompressedPublicKey(public), BitcoinNetwork::Regtest);
    assert_eq!(source.script_pubkey(), displayed.script_pubkey());
    // Only the regtest address is sent to the disposable, peerless daemon.
    let prev = node.fund(&source.to_string(), 100_000);
    let (index, coin) = prev
        .output
        .iter()
        .enumerate()
        .find(|(_, out)| out.script_pubkey == source.script_pubkey())
        .unwrap();
    assert_eq!(coin.value.to_sat(), 100_000);
    let dest = node.payout();
    let mut tx = Transaction {
        version: Version::TWO,
        lock_time: LockTime::ZERO,
        input: vec![TxIn {
            previous_output: btc::OutPoint::new(prev.compute_txid(), index as u32),
            sequence: Sequence::ENABLE_RBF_NO_LOCKTIME,
            ..Default::default()
        }],
        output: vec![
            TxOut {
                value: Amount::from_sat(60_000),
                script_pubkey: dest.script_pubkey(),
            },
            TxOut {
                value: Amount::from_sat(39_700),
                script_pubkey: source.script_pubkey(),
            },
        ],
    };
    let reviewed = tx.compute_txid();
    let fee = coin.value.to_sat() - tx.output.iter().map(|out| out.value.to_sat()).sum::<u64>();
    assert_eq!(fee, 300);
    let mode = EcdsaSighashType::All;
    let hash = SighashCache::new(&tx)
        .p2wpkh_signature_hash(0, &coin.script_pubkey, coin.value, mode)
        .unwrap();
    let message = Message::from(hash);
    let signature = secp.sign_ecdsa(&message, &key);
    key.non_secure_erase();
    secp.verify_ecdsa(&message, &signature, &public).unwrap();
    tx.input[0].witness = Witness::p2wpkh(
        &ecdsa::Signature {
            signature,
            sighash_type: mode,
        },
        &public,
    );
    assert_eq!(reviewed, tx.compute_txid());
    let mut changed = tx.clone();
    changed.output[0].value = Amount::from_sat(59_999);
    assert_eq!(node.acceptance(&changed)["allowed"], false);
    assert_eq!(node.acceptance(&tx)["allowed"], true);
    assert_eq!(node.submit_and_mine(&tx).compute_txid(), reviewed);
}

#[test]
#[ignore = "set QUBIQOIN_BIN_DIR to the release directory containing qubiqoind and qubiqoin-miner"]
fn loopback_devnet_review_sign_and_confirm() {
    use devnet::{Miner, Node, port};
    let work = tempdir().unwrap();
    let dir = tempdir().unwrap();
    let engine = Engine::default();
    let app = |op, args| request(&engine, dir.path(), op, args);
    let mut node = Node::start(
        work.path(),
        "mobile",
        port(43611, 43611),
        port(43611, 43612),
        &[],
    );
    let config = || json!({"node": node.url()});
    let phrase = RecoveryPhrase::from_entropy(&[81; 48]).to_text();
    let first = app(
        "restore",
        json!({"password":TEST_PASSWORD,"network":"devnet","phrase":phrase.as_str()}),
    )
    .unwrap();
    let mining = first["address"].as_str().unwrap();
    let mut miner = Miner::start(work.path(), "payout", &node.url(), mining, 2);
    miner.mine_to(&node, 8);
    let synced = app("sync", config()).unwrap();
    assert!(parse_qbq(synced["available"].as_str().unwrap()).unwrap() > 0);
    assert_eq!(synced["history"][0]["kind"], "mined");
    assert_eq!(synced["history"][0]["outputs"], json!([]));
    let second = app("newAddress", json!({})).unwrap();
    assert_ne!(second["address"], first["address"]);
    let recipient = Address::new(Network::Devnet, [10; 32]).encode();
    let plan = app("review", json!({"node":node.url(),"recipients":[
        {"address":recipient,"amount":"0.01"},{"address":second["address"],"amount":"0.00400001"}
    ]})).unwrap();
    assert_eq!(plan["sent"], "0.01400001");
    let fee = parse_qbq(plan["fee"].as_str().unwrap()).unwrap();
    assert_eq!(
        parse_qbq(plan["debit"].as_str().unwrap()).unwrap(),
        1_400_001 + fee
    );
    let send = || {
        app(
            "send",
            json!({"reviewId":plan["reviewId"], "password": TEST_PASSWORD}),
        )
    };
    assert!(
        app(
            "send",
            json!({"reviewId":plan["reviewId"],"password":"bad"})
        )
        .is_err()
    );
    assert_eq!(node.client().mempool().unwrap().count, 0);
    let sent = send().unwrap();
    assert_eq!(sent["submission"], "accepted");
    assert_eq!(sent["history"][0]["status"], "pending");
    assert!(send().is_err());
    engine.lock();
    let reopened = app("unlock", json!({"password":TEST_PASSWORD})).unwrap();
    assert_eq!(reopened["address"], second["address"]);
    assert_eq!(reopened["history"][0]["txid"], sent["txid"]);
    // The miner may already be working on a template from before submission.
    for _ in 0..5 {
        miner.mine(&node, 1);
        if node.client().mempool().unwrap().count == 0 {
            break;
        }
    }
    let synced = app("sync", config()).unwrap();
    let payment = synced["history"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["txid"] == sent["txid"])
        .unwrap();
    assert_eq!(payment["status"], "confirmed");
    assert_eq!(payment["outputs"][0]["index"], 1);
    assert_eq!(payment["outputs"][0]["address"], second["address"]);
    assert_eq!(payment["outputs"][0]["amount"], "0.00400001");
    assert_eq!(miner.stop(), Some(0));
    assert_eq!(node.stop(), Some(0));
}
