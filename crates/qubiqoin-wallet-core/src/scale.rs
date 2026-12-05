//! A wallet as large as an exchange's: 200,000 addresses.
//!
//! The wallet file used to keep the public key bundle of every derived key
//! (5,563 bytes per key) and stopped opening at about 48,000 keys
//! (`docs/audit/2026-12-04-wallet-stack.md`, QBQ-W-3). This test builds a
//! wallet with 200,000 receiving addresses on the in-memory devnet chain of
//! the integration tests and measures what an exchange does with it: scan,
//! save, open, hand out an address, spend, and feed a watch-only copy.
//!
//! Deriving one key takes about 150 ms of one core (it is measured below),
//! so deriving 200,000 would take hours. The size of the file and the
//! time of every operation here depend on how many keys there are, not on
//! how they were made: the addresses the test pays to and spends from are
//! real keys of the TEST phrase (at the bottom and at the very top of the
//! range), and the keys in between are entries with made-up key ids. That
//! is said in every line the test prints.
//!
//! Run it with `-- --nocapture` to see the measurements.

#[path = "../tests/common/mod.rs"]
mod common;

use crate::keys::{KeyPath, Purpose};
use crate::send::PlanSpec;
use crate::state::{KEY_RECORD_BYTES, KeyEntry, Owner};
use crate::wallet::{SignOptions, Submission, Wallet, WalletOptions};
use common::{COIN, NET, RATE, base, synced, test_phrase};
use qubiqoin_core::policy::Policy;
use qubiqoin_core::tx::TxOut;
use qubiqoin_crypto::hash::shake;
use qubiqoin_crypto::kdf::Argon2Params;
use std::time::Instant;

/// TEST password. Not a secret.
const PW: &str = "TEST-scale-password-not-a-secret";
/// Receiving addresses of the wallet.
const ADDRESSES: u32 = 200_000;
/// Real keys at the top of the range.
const REAL_AT_TOP: u32 = 4;

/// A key id that no key has: for an entry that only takes up its place.
fn made_up_key_id(index: u32) -> [u8; 32] {
    let mut id = [0u8; 32];
    shake(
        "Qubiqoin/test/wallet-core/scale/made-up-key-id/TEST",
        &index.to_le_bytes(),
        &mut id,
    );
    id
}

#[test]
fn a_wallet_with_200_000_addresses_saves_opens_scans_and_spends() {
    let node = base().node.fork();
    let mut payer = synced(0, &node);
    let mut w = Wallet::create(
        NET,
        &test_phrase(70),
        "",
        WalletOptions {
            account: 0,
            birthday: 0,
            gap_limit: 20,
        },
    )
    .unwrap();
    let master = w.master().unwrap().clone();

    // What one real key costs.
    let started = Instant::now();
    let top: Vec<KeyEntry> = (ADDRESSES - REAL_AT_TOP..ADDRESSES)
        .map(|i| {
            crate::wallet::derive_entry(&master, NET, KeyPath::new(0, Purpose::Receive, i)).unwrap()
        })
        .collect();
    let per_key = started.elapsed().as_secs_f64() / f64::from(REAL_AT_TOP);
    println!(
        "SCALE: deriving one key takes {:.0} ms of one core; {ADDRESSES} keys would take {:.1} hours of one core",
        per_key * 1000.0,
        per_key * f64::from(ADDRESSES) / 3600.0
    );

    // 200,000 receiving addresses, all handed out.
    let have = w.count(Purpose::Receive);
    assert_eq!(have, 20);
    let started = Instant::now();
    let mut entries: Vec<KeyEntry> = (have..ADDRESSES - REAL_AT_TOP)
        .map(|index| {
            let key_id = made_up_key_id(index);
            KeyEntry {
                path: KeyPath::new(0, Purpose::Receive, index),
                key_id,
                commitment: Policy::single(key_id).unwrap().commitment(),
                bundle: Vec::new(),
                used: false,
                issued: true,
            }
        })
        .collect();
    entries.extend(top.iter().cloned().map(|k| KeyEntry { issued: true, ..k }));
    w.cache_keys(entries);
    for k in w.state.keys.iter_mut() {
        if k.path.purpose == Purpose::Receive {
            k.issued = true;
        }
    }
    assert_eq!(w.count(Purpose::Receive), ADDRESSES);
    println!(
        "SCALE: {} keys in the cache ({} receiving addresses, {} of them real keys of the phrase, the rest entries with made-up key ids); indexing them took {:.2} s",
        w.state.keys.len(),
        ADDRESSES,
        20 + REAL_AT_TOP,
        started.elapsed().as_secs_f64()
    );

    // Payments: to the 6th address, to the last but one, and to an address
    // in the middle (a made-up key: the wallet sees the coin).
    let low = w
        .key_entry(&KeyPath::new(0, Purpose::Receive, 5))
        .unwrap()
        .commitment;
    let high_path = KeyPath::new(0, Purpose::Receive, ADDRESSES - 2);
    let high = w.key_entry(&high_path).unwrap().commitment;
    let middle_path = KeyPath::new(0, Purpose::Receive, ADDRESSES / 2);
    let middle = w.key_entry(&middle_path).unwrap().commitment;
    let plan = payer
        .plan_payment(&[(low, 2 * COIN), (high, 3 * COIN), (middle, COIN)], RATE)
        .unwrap();
    payer.execute(plan, &node, &SignOptions::default()).unwrap();
    node.mine(base().miners[1]);
    payer.sync(&node).unwrap();
    // Blocks with a transaction in them, so that every filter is asked for
    // all 200,000 commitments (an empty block's filter is not).
    let other = synced(1, &node).new_address(None).unwrap().commitment;
    for _ in 0..12 {
        let plan = payer.plan_payment(&[(other, COIN / 100)], RATE).unwrap();
        payer.execute(plan, &node, &SignOptions::default()).unwrap();
        node.mine(base().miners[1]);
        payer.sync(&node).unwrap();
    }
    node.mine_n([0xee; 32], 200);

    // ---- Scan ----
    let blocks = node.height() + 1;
    let started = Instant::now();
    let report = w.sync(&node).unwrap();
    let scan = started.elapsed().as_secs_f64();
    let keys_after_scan = w.state.keys.len();
    assert_eq!(report.outputs_found, 3);
    let b = w.balance();
    assert_eq!(b.available, 6 * COIN);
    assert!(
        w.key_entry(&high_path).unwrap().used && w.key_entry(&middle_path).unwrap().used,
        "the payments at the top and in the middle of the range were seen"
    );
    println!(
        "SCALE: scan of {blocks} blocks ({} with transactions) with {} watched commitments: {scan:.2} s, {:.0} blocks per second; {} blocks fetched, {} of them false positives",
        report.blocks_fetched.max(13),
        w.watched.len(),
        blocks as f64 / scan,
        report.blocks_fetched,
        report.false_positives
    );
    // The payment near the top extended the look-ahead: real keys beyond
    // the 200,000th were derived by the scan.
    assert!(w.count(Purpose::Receive) > ADDRESSES);

    // ---- Save ----
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("exchange.qbq");
    let started = Instant::now();
    w.save_as(&path, PW, Argon2Params::TEST).unwrap();
    let first_save = started.elapsed().as_secs_f64();
    let started = Instant::now();
    w.save().unwrap();
    let save = started.elapsed().as_secs_f64();
    let size = std::fs::metadata(&path).unwrap().len();
    let per_key_bytes = size as f64 / keys_after_scan as f64;
    println!(
        "SCALE: wallet file of {keys_after_scan} keys: {size} bytes ({:.1} MiB, {per_key_bytes:.1} bytes per key; the key table is {KEY_RECORD_BYTES} bytes per key). First save with password hashing {first_save:.2} s, every later save {save:.2} s",
        size as f64 / (1024.0 * 1024.0)
    );
    assert!(
        size < u64::from(ADDRESSES) * 64 + (1 << 20),
        "the file holds no more than 64 bytes per key: {size}"
    );
    assert!(size < crate::file::MAX_FILE_BYTES / 16);
    assert!(save < 10.0, "a save takes {save:.2} s");

    // ---- Open ----
    let started = Instant::now();
    let mut again = Wallet::open(&path, PW, None).unwrap();
    let open = started.elapsed().as_secs_f64();
    println!("SCALE: opening the file (test password hashing): {open:.2} s");
    assert!(open < 10.0, "opening takes {open:.2} s");
    assert_eq!(again.state.keys, w.state.keys);
    assert_eq!(again.balance(), b);
    assert_eq!(again.state.outputs, w.state.outputs);
    drop(w);

    // ---- A further scan step, as after every new block ----
    node.mine_n([0xee; 32], 20);
    let started = Instant::now();
    again.sync(&node).unwrap();
    println!(
        "SCALE: scanning 20 new blocks: {:.3} s",
        started.elapsed().as_secs_f64()
    );

    // ---- A new address ----
    let started = Instant::now();
    let fresh = again.new_address(Some("TEST-customer")).unwrap();
    again.save().unwrap();
    println!(
        "SCALE: handing out one more address and saving: {:.2} s",
        started.elapsed().as_secs_f64()
    );
    assert!(again.is_own_key_address(&fresh.commitment));

    // ---- Spend the coin at the top of the range ----
    let coin = again
        .spendable_coins()
        .iter()
        .find(|o| o.owner == Owner::Key(high_path))
        .expect("the coin at the top of the range")
        .outpoint;
    let started = Instant::now();
    let mut plan = again
        .plan(PlanSpec {
            coins: Some(vec![coin]),
            ..PlanSpec::pay(
                vec![TxOut::Pay {
                    value: COIN,
                    commitment: other,
                }],
                RATE,
            )
        })
        .unwrap();
    let planning = started.elapsed().as_secs_f64();
    let started = Instant::now();
    again
        .sign_psqt(&mut plan.psqt, &SignOptions::default())
        .unwrap();
    let signing = started.elapsed().as_secs_f64();
    let started = Instant::now();
    let verified = again
        .finalize_psqt(&mut plan.psqt, &node, Some(plan.fee_ceiling))
        .unwrap();
    let sent = again.broadcast_tracked(verified, &node).unwrap();
    let checking = started.elapsed().as_secs_f64();
    assert_eq!(sent.submission, Submission::Accepted);
    println!(
        "SCALE: spending one coin: planning {planning:.3} s, signing {signing:.2} s, consensus check and broadcast {checking:.3} s"
    );
    assert!(planning < 5.0);
    node.mine(base().miners[1]);
    again.sync(&node).unwrap();
    assert_eq!(again.balance().unconfirmed, 0);
    assert_eq!(again.balance().available, 6 * COIN - COIN - plan.fee);
    again.save().unwrap();

    // ---- The watch-only copy a daemon scans with ----
    let started = Instant::now();
    let receive = again.count(Purpose::Receive);
    let change = again.count(Purpose::Change);
    let export = again.export_watch_only(receive, change).unwrap();
    let mut watch = Wallet::create_watch_only(
        &export,
        WalletOptions {
            account: 0,
            birthday: 0,
            gap_limit: 20,
        },
    )
    .unwrap();
    let made = started.elapsed().as_secs_f64();
    let started = Instant::now();
    assert_eq!(watch.extend_watch_only(&export).unwrap(), 0);
    let extended = started.elapsed().as_secs_f64();
    let watch_path = dir.path().join("watch.qbq");
    watch.save_as(&watch_path, PW, Argon2Params::TEST).unwrap();
    let started = Instant::now();
    watch.sync(&node).unwrap();
    let watch_scan = started.elapsed().as_secs_f64();
    assert_eq!(watch.balance().available, again.balance().available);
    println!(
        "SCALE: watch-only copy of {} keys: list of {} bytes, made in {made:.2} s, the same list applied again in {extended:.3} s, file {} bytes, scan from the first block {watch_scan:.2} s",
        export.keys.len(),
        export.to_bytes().len(),
        std::fs::metadata(&watch_path).unwrap().len()
    );
    assert!(extended < 5.0, "applying a key list takes {extended:.2} s");
}

/// A wallet file of the first layout (every key with its public key bundle
/// inside the JSON) still opens, and is written in the new layout from
/// then on.
#[test]
fn a_file_of_the_first_layout_opens_and_is_converted() {
    use crate::file::{FileKey, WALLET_MAGIC};
    let mut w = common::wallet(71);
    let address = w.new_address(Some("TEST-old-layout")).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("old.qbq");
    w.save_as(&path, PW, Argon2Params::TEST).unwrap();
    let new_size = std::fs::metadata(&path).unwrap().len();

    // The plaintext as the first version wrote it: layout 1, and the keys
    // (with their bundles as hexadecimal text) inside the JSON.
    let master = w.master().unwrap().clone();
    let mut json: serde_json::Value = serde_json::to_value(&w.state).unwrap();
    let keys: Vec<serde_json::Value> = w
        .state
        .keys
        .iter()
        .map(|k| {
            let full = crate::wallet::derive_entry(&master, NET, k.path).unwrap();
            assert_eq!(full.bundle.len(), 2657);
            serde_json::to_value(KeyEntry {
                used: k.used,
                issued: k.issued,
                ..full
            })
            .unwrap()
        })
        .collect();
    json["keys"] = serde_json::Value::Array(keys);
    let json = serde_json::to_vec(&json).unwrap();
    let mut old = vec![1u8, 1u8];
    old.extend_from_slice(w.secrets.entropy.as_ref().unwrap().as_ref());
    old.extend_from_slice(&0u32.to_le_bytes());
    old.extend_from_slice(&(json.len() as u32).to_le_bytes());
    old.extend_from_slice(&json);
    let key = FileKey::from_password(PW, Argon2Params::TEST).unwrap();
    key.save(WALLET_MAGIC, &path, &old).unwrap();
    let old_size = std::fs::metadata(&path).unwrap().len();
    let n = w.state.keys.len() as u64;
    assert!(
        (old_size - new_size) / n > 5_000,
        "the first layout costs more than 5,000 bytes per key more: {old_size} against {new_size} for {n} keys"
    );

    let mut opened = Wallet::open(&path, PW, None).unwrap();
    assert_eq!(opened.state.keys, w.state.keys);
    assert_eq!(opened.wallet_id(), w.wallet_id());
    assert!(opened.is_own_key_address(&address.commitment));
    assert_eq!(
        opened
            .state
            .labels
            .get(&address.encode())
            .map(String::as_str),
        Some("TEST-old-layout")
    );
    // It still derives and signs with its keys.
    assert_eq!(
        opened
            .public_bundle(&KeyPath::new(0, Purpose::Receive, 0))
            .unwrap()
            .len(),
        2657
    );
    assert_eq!(
        opened.new_address(None).unwrap(),
        w.new_address(None).unwrap()
    );
    // The next save writes the small layout.
    opened.save().unwrap();
    let converted = std::fs::metadata(&path).unwrap().len();
    assert!(converted < old_size / 10, "{converted} against {old_size}");
    let again = Wallet::open(&path, PW, None).unwrap();
    assert_eq!(again.state.keys, opened.state.keys);

    // A file of the new layout with a damaged key table does not open.
    let (_, plain) =
        FileKey::open_with_password(WALLET_MAGIC, &std::fs::read(&path).unwrap(), PW).unwrap();
    for cut in [1usize, KEY_RECORD_BYTES, KEY_RECORD_BYTES + 1] {
        let short = &plain[..plain.len() - cut];
        assert!(crate::state::decode_plaintext(short).is_err(), "cut {cut}");
    }
    let mut flags = plain.to_vec();
    let last = flags.len() - 1;
    flags[last] |= 0x80;
    assert!(crate::state::decode_plaintext(&flags).is_err());
    let mut swapped = plain.to_vec();
    let n = swapped.len();
    let (a, b) = (n - 2 * KEY_RECORD_BYTES, n - KEY_RECORD_BYTES);
    let first: Vec<u8> = swapped[a..b].to_vec();
    let second: Vec<u8> = swapped[b..].to_vec();
    swapped[a..a + KEY_RECORD_BYTES].copy_from_slice(&second);
    swapped[b..].copy_from_slice(&first);
    assert!(
        crate::state::decode_plaintext(&swapped).is_err(),
        "keys out of order"
    );
}

/// A pre-commitment recorded by a wallet before the rule bound the target
/// and the committing output (consensus section 9.3, decision 0003) has a
/// hash no registration can match: the wallet says so instead of building a
/// transaction that consensus refuses.
#[test]
fn a_pre_commitment_made_under_the_old_rule_is_refused() {
    use crate::error::WalletError;
    let node = base().node.fork();
    let mut w = synced(0, &node);
    let plan = w.plan_name_commit("old-rule-test", RATE).unwrap();
    w.execute(plan, &node, &SignOptions::default()).unwrap();
    node.mine(base().miners[1]);
    node.mine_n([0xee; 32], 2);
    w.sync(&node).unwrap();
    // The record as an earlier version left it: its hash is not the hash
    // of (name, salt, owner, target, committer).
    let old = w.state.name_commits[0].commit_hash;
    let stale = [0x5c; 32];
    let salt = w.secrets.items.remove(&old).unwrap();
    w.secrets.items.insert(stale, salt);
    w.state.name_commits[0].commit_hash = stale;
    let e = w
        .plan_name_register("old-rule-test", None, RATE, &node)
        .unwrap_err();
    assert!(
        matches!(&e, WalletError::Name(m) if m.contains("earlier rule") && m.contains("commit the name again")),
        "{e}"
    );
    // Put back, the same pre-commitment registers.
    let salt = w.secrets.items.remove(&stale).unwrap();
    w.secrets.items.insert(old, salt);
    w.state.name_commits[0].commit_hash = old;
    assert!(
        w.plan_name_register("old-rule-test", None, RATE, &node)
            .is_ok()
    );
}
