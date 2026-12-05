//! Independent audit of the wallet engine, 2026-12-04
//! (`docs/audit/2026-12-04-wallet-stack.md`).
//!
//! Tests marked `#[ignore = "QBQ-W-n: ..."]` demonstrate a defect: they FAIL
//! on the audited commit and are written to PASS once the defect is fixed.
//! Run them with `-- --ignored`. The other tests confirm a property that was
//! checked and found to hold.
//!
//! Wallets use TEST phrases from a fixed public seed and an obviously fake
//! password. Nothing here prints a phrase.

mod common;

use common::{RATE, base, synced, test_phrase, wallet};
use qubiqoin_core::Network;
use qubiqoin_crypto::kdf::Argon2Params;
use qubiqoin_crypto::pqdual::{KEY_BUNDLE_LEN, ML_SIG_LEN, SLH_SIG_LEN};
use qubiqoin_wallet_core::WalletError;
use qubiqoin_wallet_core::file::{self, WALLET_MAGIC};
use qubiqoin_wallet_core::keys::{KeyPath, Purpose, RecoveryPhrase};
use qubiqoin_wallet_core::psqt::{PartialAuth, Psqt};
use qubiqoin_wallet_core::send::{
    RELAY_DUST_THRESHOLD, SINGLE_OWNER_INPUT_BYTES, dust_threshold, fee_for,
};
use qubiqoin_wallet_core::wallet::{SignOptions, Wallet};
use std::collections::HashSet;

/// TEST password. Not a secret.
const PW: &str = "TEST-audit-password-not-a-secret";

/// A small deterministic generator for mutation tests (not for keys).
struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 11
    }
}

// ---------------------------------------------------------------------------
// QBQ-W-3: a wallet file can be written that can never be opened again.
// ---------------------------------------------------------------------------

/// `file::read_file` and `FileKey::open_with` refuse a container above
/// `MAX_FILE_BYTES` (256 MiB). Nothing on the writing side has that limit,
/// so a wallet whose state grew past it is saved without complaint and is
/// then refused by every later `Wallet::open`.
///
/// The state is inflated here through labels because that is fast. The way
/// a real wallet gets there is the key cache: see
/// `the_key_cache_costs_about_5_5_kb_per_key_in_the_wallet_file`.
#[test]
fn a_wallet_file_that_was_saved_can_be_opened_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("big.qbq");
    let mut w = wallet(210);
    let filler = "x".repeat(1 << 20);
    for i in 0..258u32 {
        w.set_label(&format!("audit-label-{i}"), &filler);
    }
    match w.save_as(&path, PW, Argon2Params::TEST) {
        // Fixed behaviour, variant 1: the wallet refuses to write a file it
        // could not read back.
        Err(e) => println!("save refused: {e}"),
        // Fixed behaviour, variant 2: what was written opens.
        Ok(()) => {
            let len = std::fs::metadata(&path).unwrap().len();
            let opened = Wallet::open(&path, PW, None);
            assert!(
                opened.is_ok(),
                "the wallet wrote a file of {len} bytes and now refuses to open it: {:?}",
                opened.err()
            );
        }
    }
}

/// Evidence for the size of the problem of QBQ-W-3: what one derived key
/// costs in the wallet file, and so how many keys fit below the 256 MiB
/// that `Wallet::open` accepts. It prints the two numbers (5,563 bytes and
/// 48,253 keys on the audited commit) and asserts only that a wallet with
/// more keys still saves and opens, so it keeps passing when the cache is
/// made smaller.
#[test]
fn what_a_cached_key_costs_in_the_wallet_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("w.qbq");
    let mut w = wallet(211);
    w.save_as(&path, PW, Argon2Params::TEST).unwrap();
    let (keys_before, len_before) = (
        w.state().keys.len() as u64,
        std::fs::metadata(&path).unwrap().len(),
    );
    w.key(KeyPath::new(0, Purpose::Receive, 26)).unwrap();
    w.save().unwrap();
    let (keys_after, len_after) = (
        w.state().keys.len() as u64,
        std::fs::metadata(&path).unwrap().len(),
    );
    let added = keys_after - keys_before;
    assert!(added >= 20, "keys added: {added}");
    let per_key = (len_after.saturating_sub(len_before) / added).max(1);
    let fit = file::MAX_FILE_BYTES / per_key;
    println!(
        "AUDIT-EVIDENCE: {per_key} bytes per cached key; {fit} keys fill the {} bytes Wallet::open accepts",
        file::MAX_FILE_BYTES
    );
    let again = Wallet::open(&path, PW, None).unwrap();
    assert_eq!(again.state().keys.len() as u64, keys_after);
}

// ---------------------------------------------------------------------------
// QBQ-W-5: a backup destroys a neighbouring file and can overwrite.
// ---------------------------------------------------------------------------

/// `file::write_new(destination)` is what `export_backup` and the daemon's
/// `backupwallet` end in. It writes through `<destination>.tmp`, opened
/// with truncation, and renames that over the destination: a file that
/// happens to have that name is destroyed.
#[test]
fn a_backup_leaves_every_existing_file_alone() {
    let dir = tempfile::tempdir().unwrap();
    let destination = dir.path().join("backup.qbq");
    let bystander = dir.path().join("backup.qbq.tmp");
    std::fs::write(&bystander, b"somebody else's file").unwrap();
    let w = wallet(212);
    let result = w.export_backup(&destination, Some((PW, Argon2Params::TEST)));
    let after = std::fs::read(&bystander).ok();
    assert_eq!(
        after.as_deref(),
        Some(&b"somebody else's file"[..]),
        "export_backup returned {result:?} and the neighbouring file is now {:?}",
        after.as_ref().map(Vec::len)
    );
}

/// `write_new` looks whether the destination exists and only then writes a
/// temporary file and renames it over the destination. A file created at
/// the destination in between is replaced: "a backup is never written over
/// an existing file" (wallet-keys.md section 5) does not hold.
#[test]
fn a_backup_never_replaces_a_file_that_appeared_meanwhile() {
    let dir = tempfile::tempdir().unwrap();
    let destination = dir.path().join("backup.qbq");
    let tmp = dir.path().join("backup.qbq.tmp");
    // Large enough that writing and flushing it takes a moment.
    let bytes = vec![0x5au8; 48 * 1024 * 1024];
    let (d, t) = (destination.clone(), tmp.clone());
    let (ready, started) = std::sync::mpsc::channel::<()>();
    let racer = std::thread::spawn(move || {
        use std::io::Write as _;
        let _ = ready.send(());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        // The backup has started once its temporary file, or (in an
        // implementation that creates the destination directly) the
        // destination, is there.
        while !t.exists() && !d.exists() {
            if std::time::Instant::now() > deadline {
                return None;
            }
            std::hint::spin_loop();
        }
        // Another program now creates a new file at the destination.
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&d)
        {
            Ok(mut f) => Some(f.write_all(b"precious").is_ok()),
            Err(_) => Some(false),
        }
    });
    started.recv().unwrap();
    let result = file::write_new(&destination, &bytes);
    let created = racer.join().unwrap();
    let now = std::fs::read(&destination).unwrap();
    match created {
        // The other program's file was there first: it must survive and
        // the backup must fail.
        Some(true) => assert!(
            result.is_err() && now == b"precious",
            "write_new returned {result:?}; the file that appeared at the destination is now {} bytes",
            now.len()
        ),
        // The backup owned the name first: the other program was refused
        // and the backup is whole.
        Some(false) => assert!(result.is_ok() && now == bytes, "write_new: {result:?}"),
        None => panic!("the backup never started (write_new: {result:?})"),
    }
}

// ---------------------------------------------------------------------------
// QBQ-W-7: a forged signature entry silences the honest signer.
// ---------------------------------------------------------------------------

/// `sign_psqt` (and `review_psqt`) count every entry that carries both
/// components as a complete authorization without verifying it. A PSQT that
/// comes back from a co-signer or a coordinator with a made-up pair in the
/// slot of this wallet's key is therefore "already signed": the wallet adds
/// nothing and reports success, and the PSQT can never be finalized.
#[test]
fn a_forged_signature_entry_does_not_stop_the_wallet_from_signing() {
    let node = base().node.fork();
    let mut w = synced(0, &node);
    let to = wallet(213).new_address(None).unwrap().commitment;
    let plan = w.plan_payment(&[(to, 1_000_000)], RATE).unwrap();
    let mut psqt = plan.psqt;
    for input in psqt.inputs.iter_mut() {
        let path = input.hints.first().expect("a hint for the own key").path;
        let bundle: [u8; KEY_BUNDLE_LEN] = w
            .public_bundle(&path)
            .expect("the key is cached")
            .try_into()
            .expect("bundle length");
        input.auths.push(PartialAuth {
            key_index: 0,
            sighash_flag: 0x01,
            key_bundle: Box::new(bundle),
            ml_sig: Some(Box::new([0x11; ML_SIG_LEN])),
            slh_sig: Some(Box::new([0x22; SLH_SIG_LEN])),
        });
    }
    // The poisoned PSQT is well formed: it decodes and passes `check`.
    let mut psqt = Psqt::from_bytes(&psqt.to_bytes()).expect("the poisoned PSQT decodes");
    match w.sign_psqt(&mut psqt, &SignOptions::default()) {
        // Fixed behaviour, variant 1: the wallet refuses, naming the entry.
        Err(e) => println!("sign_psqt refused: {e}"),
        // Fixed behaviour, variant 2: the forged pair is replaced.
        Ok(report) => {
            let complete = psqt.inspect().unwrap().complete;
            assert!(
                complete,
                "sign_psqt returned Ok with {} signature(s) added and the PSQT is not complete",
                report.signed
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Properties checked and found to hold.
// ---------------------------------------------------------------------------

/// The header of the wallet file is authenticated: no field can be changed
/// (in particular no key derivation parameter lowered) and still open, with
/// the right password. Truncation never panics. Two saves never share a
/// nonce.
#[test]
fn the_wallet_file_header_is_authenticated_and_nonces_are_fresh() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("w.qbq");
    let mut w = wallet(214);
    let address = w.new_address(Some("TEST-label-audit")).unwrap().encode();
    w.save_as(&path, PW, Argon2Params::TEST).unwrap();
    let bytes = std::fs::read(&path).unwrap();

    // What an attacker with the file and without the password sees: the
    // magic and the parameters. Not the phrase, not an address, not a label.
    let entropy = *w.recovery_phrase().unwrap().entropy();
    let contains = |needle: &[u8]| bytes.windows(needle.len()).any(|x| x == needle);
    assert!(contains(WALLET_MAGIC));
    assert!(!contains(&entropy[..16]));
    assert!(!contains(address.as_bytes()));
    assert!(!contains(b"TEST-label-audit"));
    assert!(!contains(b"\"keys\""));

    let m = WALLET_MAGIC.len();
    let (at_m_cost, at_t_cost, at_p_cost, at_salt, at_nonce, at_len) =
        (m + 5, m + 9, m + 13, m + 17, m + 49, m + 73);
    // Parameters moved to other values inside the accepted bounds.
    let mut cases: Vec<(String, Vec<u8>)> = Vec::new();
    for (name, at, value) in [
        ("m_cost 1024 -> 2048", at_m_cost, 2048u32),
        ("t_cost 1 -> 2", at_t_cost, 2),
        ("p_cost 1 -> 2", at_p_cost, 2),
    ] {
        let mut d = bytes.clone();
        d[at..at + 4].copy_from_slice(&value.to_le_bytes());
        cases.push((name.to_string(), d));
    }
    for (name, at) in [
        ("salt", at_salt),
        ("nonce", at_nonce),
        ("last byte", bytes.len() - 1),
    ] {
        let mut d = bytes.clone();
        d[at] ^= 0x40;
        cases.push((name.to_string(), d));
    }
    for (name, d) in &cases {
        let p = dir.path().join("tampered.qbq");
        std::fs::write(&p, d).unwrap();
        assert_eq!(
            Wallet::open(&p, PW, None).unwrap_err(),
            WalletError::Unlock,
            "{name}"
        );
    }
    // A changed length field, and truncations all over the file (every one
    // inside the header, then every 1009th): an error, no panic.
    let mut d = bytes.clone();
    d[at_len] ^= 1;
    let p = dir.path().join("tampered.qbq");
    std::fs::write(&p, &d).unwrap();
    assert!(Wallet::open(&p, PW, None).is_err());
    let cuts = (0..m + 81).chain((m + 81..bytes.len()).step_by(1009));
    for cut in cuts {
        std::fs::write(&p, &bytes[..cut]).unwrap();
        let r = std::panic::catch_unwind(|| Wallet::open(&p, PW, None).is_err());
        assert_eq!(r.ok(), Some(true), "cut at {cut}");
    }
    // Six saves: six nonces, and the salt (the key) stays.
    let mut nonces = HashSet::new();
    nonces.insert(bytes[at_nonce..at_nonce + 24].to_vec());
    for _ in 0..5 {
        w.save().unwrap();
        let again = std::fs::read(&path).unwrap();
        assert_eq!(again[at_salt..at_salt + 32], bytes[at_salt..at_salt + 32]);
        assert!(nonces.insert(again[at_nonce..at_nonce + 24].to_vec()));
    }
    // The wrong password and no temporary file left behind.
    assert_eq!(
        Wallet::open(&path, "TEST-audit-password-not-a-secreT", None).unwrap_err(),
        WalletError::Unlock
    );
    assert!(!dir.path().join("w.qbq.tmp").exists());
}

/// Two different paths never get the same derivation tag, and none is a
/// prefix of a wallet-id tag or of another key tag.
#[test]
fn derivation_tags_of_different_paths_differ() {
    let mut tags = HashSet::new();
    let mut n = 0;
    for network in Network::ALL {
        for account in [0u32, 1, 10, 11, 100, 101, u32::MAX] {
            for purpose in Purpose::ALL {
                for index in [0u32, 1, 10, 11, 100, 101, 110, 111, u32::MAX] {
                    n += 1;
                    assert!(tags.insert(KeyPath::new(account, purpose, index).tag(network)));
                }
            }
        }
    }
    assert_eq!(tags.len(), n);
    // `1/receive/11` and `11/receive/1` and their like: the separators keep
    // the fields apart, and no tag continues another.
    for a in &tags {
        assert!(a.starts_with("Qubiqoin/key/v1/"));
        assert_eq!(a.matches('/').count(), 6, "{a}");
        for b in &tags {
            assert!(a == b || !b.starts_with(&format!("{a}/")), "{a} {b}");
        }
    }
    // The same path gives other keys under another passphrase or network.
    let p = test_phrase(215);
    let path = KeyPath::new(0, Purpose::Receive, 0);
    let seeds: HashSet<Vec<u8>> = [
        p.master_seed("").key_seed(Network::Devnet, &path).to_vec(),
        p.master_seed(" ").key_seed(Network::Devnet, &path).to_vec(),
        p.master_seed("").key_seed(Network::Testnet, &path).to_vec(),
        p.master_seed("")
            .key_seed(Network::Devnet, &KeyPath::new(0, Purpose::Change, 0))
            .to_vec(),
    ]
    .into_iter()
    .collect();
    assert_eq!(seeds.len(), 4);
}

/// The phrase parser returns an error for anything that is not a phrase:
/// no panic, and no part of the input in the error.
#[test]
fn the_phrase_parser_does_not_panic_and_does_not_echo() {
    let good = test_phrase(216).to_text().to_string();
    let mut rng = Lcg(0x5eed_0001);
    let mut inputs: Vec<String> = vec![
        String::new(),
        "\u{0}".repeat(1000),
        "abandon-00 ".repeat(100_000),
        "1. ".repeat(50_000),
        "25.abandon-00".into(),
        "0.abandon-00".into(),
        format!("{good} "),
        good.replace('-', "\u{2212}"),
        good.replace(' ', "\u{feff}"),
        "a".repeat(10_000_000),
    ];
    let pieces = [
        "abandon",
        "zoo",
        "-",
        "00",
        "63",
        "64",
        ".",
        "1.",
        "24.",
        " ",
        "\n",
        "\t",
        "\u{e9}",
        "\u{1f600}",
        "A",
        "-0",
        "007",
        "--",
        "..",
    ];
    for _ in 0..3_000 {
        let n = (rng.next() % 60) as usize;
        let mut s = String::new();
        for _ in 0..n {
            s.push_str(pieces[(rng.next() % pieces.len() as u64) as usize]);
        }
        inputs.push(s);
    }
    // One character of a good phrase changed, at every position.
    for at in 0..good.len() {
        let mut b = good.clone().into_bytes();
        b[at] = if b[at] == b'q' { b'z' } else { b'q' };
        if let Ok(s) = String::from_utf8(b) {
            inputs.push(s);
        }
    }
    let mut accepted = 0;
    for text in &inputs {
        let r = std::panic::catch_unwind(|| RecoveryPhrase::parse(text));
        let Ok(r) = r else {
            panic!("the parser panicked on an input of {} bytes", text.len());
        };
        match r {
            Ok(_) => accepted += 1,
            Err(e) => {
                let shown = format!("{e} {e:?}");
                assert!(shown.len() < 200);
                assert!(!shown.contains("abandon") && !shown.contains("zoo"));
            }
        }
    }
    // Only the good phrase with a trailing space is a phrase.
    assert_eq!(accepted, 1);
}

/// A PSQT made by the wallet survives its own encoding, a decoder never
/// panics on damaged input, and whatever a decoder accepts is canonical
/// (encodes back to the same bytes). A PSQT that states another amount for
/// one of the wallet's coins is not signed.
#[test]
fn psqt_decoding_is_strict_and_a_lying_psqt_is_not_signed() {
    let node = base().node.fork();
    let mut w = synced(1, &node);
    let to = wallet(217).new_address(None).unwrap().commitment;
    let plan = w.plan_payment(&[(to, 2_000_000)], RATE).unwrap();
    let bytes = plan.psqt.to_bytes();
    assert_eq!(Psqt::from_bytes(&bytes).unwrap(), plan.psqt);
    assert_eq!(
        Psqt::from_base64(&plan.psqt.to_base64()).unwrap(),
        plan.psqt
    );

    let mut rng = Lcg(0x5eed_0002);
    let mut accepted_other = 0usize;
    for round in 0..6_000u32 {
        let mut d = bytes.clone();
        match round % 4 {
            0 => {
                let at = (rng.next() as usize) % d.len();
                d[at] ^= 1 << (rng.next() % 8);
            }
            1 => d.truncate((rng.next() as usize) % d.len()),
            2 => {
                let at = (rng.next() as usize) % d.len();
                d[at] = rng.next() as u8;
            }
            _ => d.extend(std::iter::repeat_n(
                rng.next() as u8,
                (rng.next() % 9) as usize + 1,
            )),
        }
        let r = std::panic::catch_unwind(|| Psqt::from_bytes(&d));
        let Ok(r) = r else {
            panic!("the PSQT decoder panicked in round {round}");
        };
        if let Ok(p) = r {
            assert_eq!(p.to_bytes(), d, "a non-canonical encoding was accepted");
            if d != bytes {
                accepted_other += 1;
                // A changed PSQT that still decodes still passes `check`,
                // and the wallet does not sign it if it changed what is
                // spent (other changes are other outputs: another txid).
                let mut p = p;
                if p.inputs != plan.psqt.inputs && p.tx.inputs == plan.psqt.tx.inputs {
                    let spent_changed = p.inputs.iter().zip(&plan.psqt.inputs).any(|(a, b)| {
                        a.spent != b.spent
                            || a.spent_height != b.spent_height
                            || a.reward != b.reward
                    });
                    if spent_changed {
                        assert!(w.sign_psqt(&mut p, &SignOptions::default()).is_err());
                    }
                }
            }
        }
    }
    println!("AUDIT-EVIDENCE: {accepted_other} of 6000 mutated PSQTs still decoded");

    // The amount of the first input raised by one qubit.
    let mut lying = plan.psqt.clone();
    if let Some(input) = lying.inputs.first_mut()
        && let qubiqoin_core::tx::TxOut::Pay { value, .. } = &mut input.spent
    {
        *value += 1;
    }
    let err = w
        .sign_psqt(&mut lying, &SignOptions::default())
        .unwrap_err();
    assert!(matches!(err, WalletError::Psqt(_)), "{err}");
    // A flag other than ALL is refused unless the caller opts in.
    let mut flagged = plan.psqt.clone();
    for input in flagged.inputs.iter_mut() {
        input.sighash = 0x82;
    }
    let err = w
        .sign_psqt(&mut flagged, &SignOptions::default())
        .unwrap_err();
    assert!(matches!(err, WalletError::Refused(_)), "{err}");
}

/// The fee of a plan is the size times the rate, plus at most the surplus
/// that is too small for a change output, and never above the ceiling:
/// a fee rate that would exceed it fails instead of paying.
#[test]
fn the_fee_of_a_plan_is_bounded() {
    let node = base().node.fork();
    let mut w = synced(2, &node);
    let to = wallet(218).new_address(None).unwrap().commitment;
    let ceiling = w.settings().fee_ceiling;
    for rate in [1u64, 1_000, 10_000, 100_000, 1_000_000] {
        for amount in [100_000_000u64, 123_456_789, 250_000_000] {
            match w.plan_payment(&[(to, amount)], rate) {
                Ok(plan) => {
                    let by_size = fee_for(plan.size, rate);
                    assert!(plan.fee >= by_size);
                    assert!(plan.fee <= ceiling, "rate {rate}: fee {}", plan.fee);
                    // Never more than the size fee plus a dust-sized
                    // surplus and the fee of the change output it saved.
                    let slack = dust_threshold(rate) + fee_for(41, rate);
                    assert!(
                        plan.fee - by_size <= slack,
                        "rate {rate} amount {amount}: fee {} for {} bytes",
                        plan.fee,
                        plan.size
                    );
                    if plan.change.is_none() {
                        assert!(
                            dust_threshold(rate)
                                == fee_for(SINGLE_OWNER_INPUT_BYTES, rate)
                                    .max(RELAY_DUST_THRESHOLD)
                        );
                    }
                }
                Err(WalletError::FeeAboveCeiling { fee, ceiling: c }) => {
                    assert!(fee > c && c == ceiling);
                }
                Err(WalletError::InsufficientFunds { .. }) => {}
                Err(e) => panic!("rate {rate} amount {amount}: {e}"),
            }
        }
    }
    // A rate at which one input alone costs more than the ceiling: refused
    // (as dust, as too expensive or as unaffordable), never planned.
    let err = w
        .plan_payment(&[(to, 100_000_000)], 100_000_000)
        .unwrap_err();
    assert!(
        matches!(
            err,
            WalletError::FeeAboveCeiling { .. }
                | WalletError::InsufficientFunds { .. }
                | WalletError::Invalid(_)
        ),
        "{err}"
    );
}
