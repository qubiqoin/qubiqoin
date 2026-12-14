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

fn address_row<'a>(snapshot: &'a Value, address: &Value) -> &'a Value {
    snapshot["addresses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["address"] == *address)
        .unwrap()
}

#[test]
fn duplicate_restore_checks_legacy_and_siblings_before_writing() {
    let home = tempdir().unwrap();
    let profile = |n: u32| {
        let root = home.path().join("wallets").join(format!("{n:032x}"));
        std::fs::create_dir_all(&root).unwrap();
        root
    };
    let a = profile(1);
    let b = profile(2);
    let engine = Engine::default();
    let phrase = RecoveryPhrase::from_entropy(&[109; 48]).to_text();
    let restore = |root: &Path, network: &str| {
        request(
            &engine,
            root,
            "restore",
            json!({
                "password":TEST_PASSWORD,"network":network,"phrase":phrase.as_str()
            }),
        )
    };
    let duplicate = |root: &Path, network: &str| {
        let error = restore(root, network).unwrap_err();
        assert!(error.contains("already on this device"));
        assert_eq!(std::fs::read_dir(root).unwrap().count(), 0);
    };
    let original = restore(home.path(), "devnet").unwrap();
    let original_bytes = std::fs::read(home.path().join("mobile.wallet")).unwrap();
    engine.lock();
    duplicate(&a, "devnet");
    assert!(std::fs::read(home.path().join("mobile.wallet")).unwrap() == original_bytes);
    let other_network = restore(&a, "mainnet").unwrap();
    assert_ne!(original["address"], other_network["address"]);
    engine.lock();
    duplicate(&b, "mainnet");
    duplicate(&b, "devnet");
    // A lost wallet file can be recovered to a new profile even if its old
    // backup marker remains in the original, disposable directory.
    std::fs::remove_file(a.join("mobile.wallet")).unwrap();
    let recovered = restore(&b, "mainnet").unwrap();
    assert_eq!(recovered["address"], other_network["address"]);
}

#[test]
fn duplicate_restore_before_backup_is_blocked_without_marking_it_confirmed() {
    let home = tempdir().unwrap();
    let next = home.path().join("wallets").join("a".repeat(32));
    std::fs::create_dir_all(&next).unwrap();
    let engine = Engine::default();
    let auth = || json!({"password":TEST_PASSWORD, "network":"devnet"});
    let created = request(&engine, home.path(), "create", auth()).unwrap();
    assert_eq!(created["backupConfirmed"], false);
    engine.lock();
    let mut restore = auth();
    restore["phrase"] = created["phrase"].clone();
    let error = request(&engine, &next, "restore", restore).unwrap_err();
    assert!(error.contains("already on this device"));
    assert_eq!(std::fs::read_dir(&next).unwrap().count(), 0);
    let reopened = request(&engine, home.path(), "unlock", auth()).unwrap();
    assert_eq!(reopened["backupConfirmed"], false);
    assert_eq!(reopened["address"], created["address"]);
}

#[test]
fn duplicate_restore_refuses_ambiguous_storage_layouts() {
    let home = tempdir().unwrap();
    let profiles = home.path().join("wallets");
    let next = profiles.join("b".repeat(32));
    std::fs::create_dir_all(&next).unwrap();
    std::fs::write(profiles.join("c".repeat(32)), b"unexpected file").unwrap();
    let phrase = RecoveryPhrase::from_entropy(&[111; 48]).to_text();
    let error = request(
        &Engine::default(),
        &next,
        "restore",
        json!({
            "password":TEST_PASSWORD,"network":"devnet","phrase":phrase.as_str()
        }),
    )
    .unwrap_err();
    assert!(error.contains("check the other wallets"));
    assert_eq!(std::fs::read_dir(&next).unwrap().count(), 0);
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
    assert_eq!(first["incoming"], json!([]));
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
    assert_eq!(backed_up["backupConfirmed"], true);
    assert!(app("review", json!({})).unwrap_err().contains("recipients"));
    assert!(
        app("sync", json!({"node":"http://localhost"}))
            .unwrap_err()
            .contains("HTTPS")
    );
    assert!(app("sync", json!({"node":"https://user@example.com"})).is_err());
    assert!(app("watch", json!({"node":"http://localhost"})).is_err());
    assert_eq!(app("status", json!({})).unwrap()["poolComplete"], false);
    assert!(app("send", password()).unwrap_err().contains("expired"));
    engine.lock();
    assert_eq!(
        app("status", json!({})).unwrap(),
        json!({"exists":true,"unlocked":false})
    );
    assert!(app("reveal", password()).is_err());
    assert!(app("watch", json!({})).is_err());
    assert!(app("unlock", json!({"password":"invalid"})).is_err());
    let reopened = app("unlock", password()).unwrap();
    assert_eq!(reopened["address"], first["address"]);
    assert_eq!(reopened["backupConfirmed"], true);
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
    let initial = app("watch", json!({})).unwrap();
    assert_eq!(initial["needsSync"], true);
    assert_eq!(initial["height"], -1);
    assert!(initial.get("phrase").is_none());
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
    let pending = app("watch", json!({"node":""})).unwrap();
    assert_eq!(pending["height"], height);
    assert_eq!(pending["incoming"], json!([]));
    assert_eq!(pending["available"], snapshot["available"]);
    assert_eq!(pending["lightNode"], snapshot["lightNode"]);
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
    assert_eq!(first["addresses"].as_array().unwrap().len(), 1);
    assert_eq!(first["addresses"][0]["address"], first["address"]);
    assert_eq!(first["addresses"][0]["change"], false);
    assert_eq!(first["addresses"][0]["index"], 0);
    let invoice = app("invoiceAddress", json!({})).unwrap();
    assert_ne!(invoice["invoiceAddress"], first["address"]);
    assert_eq!(invoice["address"], first["address"]);
    let row = address_row(&invoice, &invoice["invoiceAddress"]);
    assert_eq!(row["index"], 1);
    assert_eq!(row["invoice"], true);
    assert_eq!(row["available"], "0.00000000");
    engine.lock();
    let unlocked = app("unlock", auth()).unwrap();
    assert_eq!(unlocked["address"], first["address"]);
    assert_eq!(unlocked["addresses"], invoice["addresses"]);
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
    assert_eq!(
        address_row(&synced, &first["address"])["available"],
        synced["available"]
    );
    assert_eq!(synced["history"][0]["kind"], "mined");
    assert_eq!(synced["history"][0]["outputs"], json!([]));
    let second = app("newAddress", json!({})).unwrap();
    assert_ne!(second["address"], first["address"]);
    let receiving = Engine::default();
    let other_dir = tempdir().unwrap();
    let payee = |op, args| request(&receiving, other_dir.path(), op, args);
    payee(
        "create",
        json!({"password":TEST_PASSWORD,"network":"devnet"}),
    )
    .unwrap();
    payee("confirmBackup", json!({})).unwrap();
    let recipient = payee("invoiceAddress", json!({})).unwrap()["invoiceAddress"].clone();
    let empty = payee("sync", config()).unwrap();
    assert_eq!(empty["available"], "0.00000000");
    let before = payee("watch", config()).unwrap();
    assert_eq!(before["poolComplete"], true);
    assert_eq!(before["needsSync"], false);
    assert_eq!(before["incoming"], json!([]));
    // Fail locally on a foreign address, and never silently use another
    // address when the selected receiving key has no money.
    for (from, reason) in [
        (&recipient, "this wallet"),
        (&second["address"], "selected address"),
    ] {
        let error = app(
            "review",
            json!({
                "node":node.url(),"sourceAddress":from,
                "recipients":[{"address":recipient,"amount":"1"}]
            }),
        )
        .unwrap_err();
        assert!(error.contains(reason), "{error}");
    }
    let plan = app(
        "review",
        json!({"node":node.url(),"recipients":[
            {"address":recipient,"amount":"2"},{"address":second["address"],"amount":"0.00400001"}
        ]}),
    )
    .unwrap();
    assert_eq!(plan["sent"], "2.00400001");
    assert_eq!(plan["sourceAddress"], "");
    assert_eq!(plan["sourceAddresses"], json!([first["address"]]));
    assert_eq!(plan["express"], false);
    assert_eq!(plan["reviewSeconds"], 120);
    assert_eq!(plan["usesPendingChange"], false);
    let fee = parse_qbq(plan["fee"].as_str().unwrap()).unwrap();
    assert_eq!(
        parse_qbq(plan["debit"].as_str().unwrap()).unwrap(),
        200_400_001 + fee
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
    // A foreground check must not invalidate a reviewed payment.
    assert_eq!(app("watch", config()).unwrap()["incoming"], json!([]));
    let sent = send().unwrap();
    assert_eq!(sent["submission"], "accepted");
    assert_eq!(sent["history"][0]["status"], "pending");
    assert_eq!(sent["spendableChange"], sent["pendingChange"]);
    assert_ne!(sent["spendableChange"], "0.00000000");
    let own = address_row(&sent, &second["address"]);
    assert_eq!(own["pending"], "0.00400001");
    assert_eq!(own["available"], "0.00400001");
    assert_eq!(own["confirmedAvailable"], "0.00000000");
    assert!(send().is_err());
    // The sender also owns an explicit receiving output in this exact
    // transaction. That output must not produce an incoming notification.
    assert_eq!(app("watch", config()).unwrap()["incoming"], json!([]));
    let parked = payee("watch", config()).unwrap();
    assert_eq!(parked["poolComplete"], true);
    assert_eq!(parked["incomingTotal"], "2.00000000");
    assert_eq!(address_row(&parked, &recipient)["available"], "0.00000000");
    assert_eq!(parked["incoming"][0]["txid"], sent["txid"]);
    assert_eq!(parked["incoming"][0]["status"], "pending");
    assert_eq!(parked["incoming"][0]["outputs"][0]["address"], recipient);
    assert_eq!(parked["incoming"][0]["outputs"][0]["index"], 0);
    for field in ["available", "total", "pending", "history", "height"] {
        assert_eq!(parked[field], empty[field]);
    }
    assert_eq!(
        payee("watch", config()).unwrap()["incoming"],
        parked["incoming"]
    );
    assert_eq!(
        payee("status", json!({})).unwrap()["incoming"],
        parked["incoming"]
    );
    engine.lock();
    let reopened = app("unlock", json!({"password":TEST_PASSWORD})).unwrap();
    assert_eq!(reopened["address"], second["address"]);
    assert_eq!(reopened["history"][0]["txid"], sent["txid"]);
    assert_eq!(reopened["pendingChange"], sent["pendingChange"]);
    assert_eq!(reopened["spendableChange"], "0.00000000");
    let own = address_row(&reopened, &second["address"]);
    assert_eq!(own["pending"], "0.00400001");
    assert_eq!(own["available"], "0.00000000");
    assert_eq!(
        app("watch", config()).unwrap()["spendableChange"],
        sent["pendingChange"]
    );
    // The miner may already be working on a template from before submission.
    for _ in 0..5 {
        miner.mine(&node, 1);
        if node.client().mempool().unwrap().count == 0 {
            break;
        }
    }
    let confirmed = payee("sync", config()).unwrap();
    assert_eq!(confirmed["incoming"], json!([]));
    assert_eq!(confirmed["incomingTotal"], "0.00000000");
    assert_eq!(confirmed["history"][0]["txid"], sent["txid"]);
    assert_eq!(confirmed["history"][0]["kind"], "received");
    assert_eq!(confirmed["history"][0]["status"], "confirmed");
    assert_eq!(confirmed["available"], "2.00000000");
    let cleared = payee("watch", config()).unwrap();
    assert_eq!(cleared["incoming"], json!([]));
    assert_eq!(cleared["needsSync"], false);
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
    // This address now has enough to cover the recipient but not the fee.
    // The wallet has ample funds elsewhere. Never top up the selected input.
    let insufficient = app(
        "review",
        json!({
            "node":node.url(), "sourceAddress":second["address"],
            "recipients":[{"address":recipient,"amount":"0.00400001"}]
        }),
    )
    .unwrap_err();
    assert!(insufficient.contains("selected address"));

    // Spend part of a single coin. Only change from this wallet's own
    // transaction can possibly fund the next two sends before mining.
    let approve = |plan: &Value| {
        payee(
            "send",
            json!({"reviewId":plan["reviewId"], "password":TEST_PASSWORD}),
        )
        .unwrap()
    };
    let small = || {
        json!({"node":node.url(), "recipients":[
            {"address":first["address"],"amount":"0.01"}
        ]})
    };
    let mut from_invoice = small();
    from_invoice["sourceAddress"] = recipient.clone();
    let earlier = payee("review", from_invoice.clone()).unwrap();
    let empty_profile = tempdir().unwrap();
    let parked = request(&receiving, empty_profile.path(), "switch", json!({})).unwrap();
    assert_eq!(parked, json!({"exists":false,"unlocked":false}));
    let resumed = payee("switch", json!({})).unwrap();
    assert_eq!(resumed["address"], confirmed["address"]);
    assert!(
        payee(
            "send",
            json!({"reviewId":earlier["reviewId"],"password":TEST_PASSWORD})
        )
        .is_err()
    );
    let parent_plan = payee("review", from_invoice).unwrap();
    assert_eq!(parent_plan["sourceAddress"], recipient);
    assert_eq!(parent_plan["sourceAddresses"], json!([recipient]));
    assert!(
        payee(
            "send",
            json!({
                "reviewId":parent_plan["reviewId"],"password":TEST_PASSWORD,
                "sourceAddress":resumed["address"]
            })
        )
        .is_err()
    );
    assert_eq!(node.client().mempool().unwrap().count, 0);
    let parent = approve(&parent_plan);
    assert_eq!(parent["submission"], "accepted");
    assert_eq!(parent["confirmedAvailable"], "0.00000000");
    assert_eq!(parent["available"], parent["spendableChange"]);
    assert_eq!(parent["total"], parent["available"]);
    assert_ne!(parent["available"], "0.00000000");
    let change = parent["addresses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["change"] == true && row["available"] == parent["available"])
        .unwrap();
    assert_eq!(change["pending"], change["available"]);
    assert_eq!(change["spendableChange"], change["pending"]);
    assert_eq!(address_row(&parent, &recipient)["available"], "0.00000000");
    // A failed check must discard the last successful snapshot.
    assert!(payee("watch", json!({"node":""})).is_err());
    assert_eq!(
        payee("status", json!({})).unwrap()["available"],
        "0.00000000"
    );
    assert_eq!(
        payee("sync", config()).unwrap()["available"],
        parent["available"]
    );
    let mut rows: Vec<_> = (1u32..1_000)
        .map(|i| {
            let hash = qubiqoin_crypto::hash::tagged("QBQ/devnet/batch", &i.to_le_bytes());
            json!({"address":Address::new(Network::Devnet, hash).encode(), "amount":"0.0012"})
        })
        .collect();
    rows.push(json!({"address":second["address"], "amount":"0.0012"}));
    let batch = json!({"node":node.url(),"express":true,"recipients":rows,
        "sourceAddress":change["address"]});
    let length = serde_json::to_vec(&batch).unwrap().len();
    assert!(length > request_limit("send") as usize && length < request_limit("review") as usize);
    let start = std::time::Instant::now();
    let quote = payee("review", batch).unwrap();
    eprintln!(
        "1,000-recipient private devnet review in {:?}, {} bytes at {} qubits/kB.",
        start.elapsed(),
        quote["bytes"],
        quote["feeRate"]
    );
    assert_eq!(quote["reviewSeconds"], 1_200);
    assert_eq!(quote["recipients"].as_array().unwrap().len(), 1_000);
    assert_eq!(quote["express"], true);
    assert_eq!(quote["usesPendingChange"], true);
    assert_eq!(quote["sourceAddress"], change["address"]);
    assert_eq!(quote["sourceAddresses"], json!([change["address"]]));
    let rate = quote["feeRate"].as_u64().unwrap();
    assert!((1_250..=2_000).contains(&rate));
    assert_eq!(
        parse_qbq(quote["fee"].as_str().unwrap()).unwrap(),
        qubiqoin_wallet_core::send::fee_for(quote["bytes"].as_u64().unwrap() as usize, rate)
    );
    let child = approve(&quote);
    assert_eq!(child["submission"], "accepted");
    for (result, source) in [(&parent, &recipient), (&child, &change["address"])] {
        let id: [u8; 32] = hex::decode(result["txid"].as_str().unwrap())
            .unwrap()
            .try_into()
            .unwrap();
        let tx = node.client().tx(&id).unwrap().unwrap();
        assert!(!tx.inputs.is_empty());
        assert!(
            tx.inputs
                .iter()
                .all(|input| input.address.as_deref() == source.as_str())
        );
    }
    assert_eq!(
        address_row(&child, &change["address"])["pending"],
        "0.00000000"
    );
    assert_eq!(child["available"], child["spendableChange"]);
    assert_eq!(child["total"], child["available"]);
    assert_ne!(child["available"], "0.00000000");
    let pending = app("watch", config()).unwrap();
    assert_eq!(pending["poolComplete"], true);
    assert_eq!(pending["incomingTotal"], "0.01120000");
    assert!(
        pending["incoming"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["txid"] == child["txid"] && row["outputs"][0]["index"] == 999)
    );
    let grandchild = approve(&payee("review", small()).unwrap());
    assert_eq!(grandchild["submission"], "accepted");
    assert_eq!(node.client().mempool().unwrap().count, 3);
    for _ in 0..5 {
        miner.mine(&node, 1);
        if node.client().mempool().unwrap().count == 0 {
            break;
        }
    }
    assert_eq!(node.client().mempool().unwrap().count, 0);
    let final_balance = payee("sync", config()).unwrap();
    assert_eq!(final_balance["pendingChange"], "0.00000000");
    assert_eq!(final_balance["confirmedAvailable"], grandchild["available"]);
    assert_eq!(final_balance["total"], grandchild["total"]);
    let incoming = app("sync", config()).unwrap();
    assert_eq!(incoming["incoming"], json!([]));
    assert!(
        incoming["history"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["txid"] == child["txid"] && row["outputs"][0]["index"] == 999)
    );
    assert_eq!(miner.stop(), Some(0));
    assert_eq!(node.stop(), Some(0));
}
