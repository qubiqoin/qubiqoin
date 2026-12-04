//! Wallet creation, addresses, the wallet file, watch-only wallets, and the
//! rule that no secret is ever printed.

use crate::common::*;
use qubiqoin_core::Network;
use qubiqoin_core::address::Address;
use qubiqoin_core::tx::TxOut;
use qubiqoin_crypto::kdf::Argon2Params;
use qubiqoin_wallet_core::keys::{KeyPath, Purpose};
use qubiqoin_wallet_core::send::PlanSpec;
use qubiqoin_wallet_core::transfer::{ChunkAssembler, ObjectKind, split_text};
use qubiqoin_wallet_core::wallet::{
    SignOptions, Wallet, WalletOptions, WalletWarning, WatchOnlyExport,
};
use qubiqoin_wallet_core::{Psqt, WalletError};

const PASSWORD: &str = "TEST password: zebra lantern fjord 77";
const PASSPHRASE: &str = "TEST passphrase: extra words";

#[test]
fn a_network_without_a_genesis_is_refused() {
    let err = Wallet::create(
        Network::Mainnet,
        &test_phrase(30),
        "",
        WalletOptions::default(),
    )
    .unwrap_err();
    assert!(matches!(err, WalletError::Refused(_)), "{err}");
    assert_eq!(WalletOptions::default().gap_limit, 20);
}

#[test]
fn addresses_are_bounded_by_the_gap_limit_and_separated_by_chain() {
    let mut w = wallet(31);
    let a: Vec<Address> = (0..3).map(|_| w.new_address(None).unwrap()).collect();
    assert_ne!(a[0], a[1]);
    assert_ne!(a[1], a[2]);
    assert!(a.iter().all(|x| x.network == NET));
    assert!(a[0].encode().starts_with("dqbq1q"));
    // The fourth unused address in a row is refused: a restored wallet
    // would not look that far.
    let err = w.new_address(None).unwrap_err();
    assert!(
        matches!(&err, WalletError::Refused(m) if m.contains("gap limit")),
        "{err}"
    );
    // The mining address is on its own chain and stays the same until it
    // is rotated.
    let m0 = w.mining_address().unwrap();
    assert_eq!(w.mining_address().unwrap(), m0);
    assert!(!a.contains(&m0));
    let m1 = w.rotate_mining_address().unwrap();
    assert_ne!(m1, m0);
    assert_eq!(w.mining_address().unwrap(), m1);
    let infos = w.addresses();
    let of = |p: Purpose, i: u32| {
        infos
            .iter()
            .find(|x| x.path == KeyPath::new(0, p, i))
            .unwrap()
            .address
            .clone()
    };
    assert_eq!(of(Purpose::Receive, 0), a[0].encode());
    assert_eq!(of(Purpose::Receive, 2), a[2].encode());
    assert_eq!(of(Purpose::Mining, 0), m0.encode());
    assert_eq!(of(Purpose::Mining, 1), m1.encode());
    // Every cached key has its own address, and the same phrase gives the
    // same addresses again.
    let mut all: Vec<&str> = infos.iter().map(|x| x.address.as_str()).collect();
    all.sort_unstable();
    let n = all.len();
    all.dedup();
    assert_eq!(all.len(), n);
    let mut again = wallet(31);
    assert_eq!(again.new_address(None).unwrap(), a[0]);
    assert_eq!(again.wallet_id(), w.wallet_id());
    // Another phrase, passphrase or account: other keys.
    let other = wallet(32).new_address(None).unwrap();
    assert_ne!(other, a[0]);
    let mut with_pass = Wallet::create(NET, &test_phrase(31), PASSPHRASE, options(3)).unwrap();
    assert_ne!(with_pass.new_address(None).unwrap(), a[0]);
    assert_ne!(with_pass.wallet_id(), w.wallet_id());
    let mut account1 = Wallet::create(
        NET,
        &test_phrase(31),
        "",
        WalletOptions {
            account: 1,
            ..options(3)
        },
    )
    .unwrap();
    assert_ne!(account1.new_address(None).unwrap(), a[0]);
    // The public half of any path can be asked for.
    let swap = w.key(KeyPath::new(0, Purpose::Swap, 4)).unwrap();
    assert_eq!(swap.bundle.len(), 2657);
    assert_eq!(
        again.key(KeyPath::new(0, Purpose::Swap, 4)).unwrap().key_id,
        swap.key_id
    );
    assert!(w.key(KeyPath::new(1, Purpose::Swap, 0)).is_err());
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

#[test]
fn the_wallet_file_round_trips_and_needs_password_and_passphrase() {
    let node = base().node.fork();
    let phrase = test_phrase(0);
    let mut w = Wallet::create(NET, &phrase, PASSPHRASE, options(3)).unwrap();
    // Phrase 0 with a passphrase is another wallet than the base miner.
    let labelled = w.new_address(Some("rent")).unwrap();
    w.sync(&node).unwrap();
    assert_eq!(w.balance().total(), 0);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.wallet");
    assert!(matches!(w.save(), Err(WalletError::File(_))), "no file yet");
    w.save_as(&path, PASSWORD, Argon2Params::TEST).unwrap();
    w.save().unwrap();

    // Nothing secret or readable is in the file.
    let raw = std::fs::read(&path).unwrap();
    assert!(raw.starts_with(b"qubiqoin-wallet"));
    assert!(!contains(&raw, phrase.entropy()));
    assert!(!contains(&raw, &phrase.entropy()[..8]));
    for t in phrase.tokens() {
        assert!(!contains(&raw, t.as_bytes()));
    }
    assert!(!contains(&raw, b"rent"));
    assert!(!contains(&raw, labelled.encode().as_bytes()));
    assert!(!contains(&raw, PASSPHRASE.as_bytes()));
    assert!(!contains(&raw, PASSWORD.as_bytes()));

    // Labels and the address book are saved with the wallet.
    let friend = wallet(39).new_address(None).unwrap().encode();
    w.add_contact(qubiqoin_wallet_core::state::Contact {
        label: "a friend".into(),
        address: friend.to_uppercase(),
        name: None,
        note: "TEST contact".into(),
    })
    .unwrap();
    assert_eq!(w.contacts()[0].address, friend, "stored in canonical form");
    assert!(
        w.add_contact(qubiqoin_wallet_core::state::Contact {
            label: "wrong network".into(),
            address: Address::new(Network::Testnet, [1; 32]).encode(),
            name: None,
            note: String::new(),
        })
        .is_err()
    );
    w.set_label(&friend, "friend's address");
    w.save().unwrap();
    let raw = std::fs::read(&path).unwrap();
    assert!(!contains(&raw, b"a friend"));

    let opened = Wallet::open(&path, PASSWORD, Some(PASSPHRASE)).unwrap();
    assert_eq!(opened.contacts(), w.contacts());
    assert_eq!(opened.state(), w.state());
    assert_eq!(opened.wallet_id(), w.wallet_id());
    assert_eq!(
        opened.recovery_phrase().unwrap().entropy(),
        phrase.entropy()
    );
    assert_eq!(
        opened
            .state()
            .labels
            .get(&labelled.encode())
            .map(String::as_str),
        Some("rent")
    );
    assert!(
        opened
            .warnings()
            .contains(&WalletWarning::WeakFileProtection)
    );
    // The opened wallet goes on where the saved one was.
    let mut opened = opened;
    assert_eq!(opened.sync(&node).unwrap().blocks_fetched, 0);
    assert_ne!(opened.new_address(None).unwrap(), labelled);

    // Wrong password: the same error as a damaged file.
    assert_eq!(
        Wallet::open(
            &path,
            "TEST password: zebra lantern fjord 78",
            Some(PASSPHRASE)
        )
        .unwrap_err(),
        WalletError::Unlock
    );
    let mut damaged = raw.clone();
    let last = damaged.len() - 1;
    damaged[last] ^= 1;
    let damaged_path = dir.path().join("damaged.wallet");
    std::fs::write(&damaged_path, &damaged).unwrap();
    assert_eq!(
        Wallet::open(&damaged_path, PASSWORD, Some(PASSPHRASE)).unwrap_err(),
        WalletError::Unlock
    );
    // The passphrase is not in the file: without it, or with another one,
    // the wallet does not open.
    for wrong in [None, Some(""), Some("TEST passphrase: other words")] {
        assert_eq!(
            Wallet::open(&path, PASSWORD, wrong).unwrap_err(),
            WalletError::WrongPassphrase
        );
    }
    // A wallet without a passphrase refuses one.
    let mut plain = wallet(33);
    let plain_path = dir.path().join("plain.wallet");
    plain
        .save_as(&plain_path, PASSWORD, Argon2Params::TEST)
        .unwrap();
    Wallet::open(&plain_path, PASSWORD, None).unwrap();
    assert_eq!(
        Wallet::open(&plain_path, PASSWORD, Some(PASSPHRASE)).unwrap_err(),
        WalletError::WrongPassphrase
    );
    // Parameters outside the bounds are refused when the file is made.
    let weak = Argon2Params {
        m_cost_kib: 8,
        t_cost: 1,
        p_cost: 1,
    };
    assert!(matches!(
        plain.save_as(&dir.path().join("weak.wallet"), PASSWORD, weak),
        Err(WalletError::File(_))
    ));

    // Backups: with the wallet's password, or with their own.
    let b1 = dir.path().join("backup-1.wallet");
    w.export_backup(&b1, None).unwrap();
    assert_ne!(std::fs::read(&b1).unwrap(), raw, "a fresh nonce");
    assert_eq!(
        Wallet::open(&b1, PASSWORD, Some(PASSPHRASE))
            .unwrap()
            .state(),
        w.state()
    );
    let b2 = dir.path().join("backup-2.wallet");
    let other_pw = "TEST password: for the backup only 5";
    w.export_backup(&b2, Some((other_pw, Argon2Params::TEST)))
        .unwrap();
    assert_eq!(
        Wallet::open(&b2, PASSWORD, Some(PASSPHRASE)).unwrap_err(),
        WalletError::Unlock
    );
    assert_eq!(
        Wallet::open(&b2, other_pw, Some(PASSPHRASE))
            .unwrap()
            .state(),
        w.state()
    );
    // A backup never replaces an existing file.
    assert!(matches!(
        w.export_backup(&b1, None),
        Err(WalletError::File(_))
    ));
    assert!(matches!(
        w.export_backup(&path, None),
        Err(WalletError::File(_))
    ));
    // A wallet that was never saved needs a password for its backup.
    assert!(matches!(
        wallet(34).export_backup(&dir.path().join("b3"), None),
        Err(WalletError::File(_))
    ));
}

#[test]
fn no_secret_appears_in_debug_display_or_serialized_state() {
    let node = base().node.fork();
    let phrase = test_phrase(0);
    let mut w = synced(0, &node);
    let master = phrase.master_seed("");
    let key_seed = master.key_seed(NET, &KeyPath::new(0, Purpose::Receive, 0));
    let dest = wallet(35).new_address(None).unwrap().commitment;
    let plan = w.plan_payment(&[(dest, COIN)], RATE).unwrap();
    let hashlock = w.new_hashlock().unwrap();
    let preimage = w.preimage(&hashlock).unwrap();
    let commit = w.plan_name_commit("secret-test", RATE).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s.wallet");
    w.save_as(&path, PASSWORD, Argon2Params::TEST).unwrap();
    let with_pass = Wallet::create(NET, &phrase, PASSPHRASE, options(3)).unwrap();

    let mut rendered: Vec<String> = vec![
        format!("{w:?}"),
        format!("{with_pass:?}"),
        format!("{:?}", w.state()),
        serde_json::to_string(w.state()).unwrap(),
        format!("{phrase:?}"),
        format!("{master:?}"),
        format!("{plan:?}"),
        format!("{:?}", plan.psqt),
        format!("{:?}", plan.psqt.inspect().unwrap()),
        format!("{commit:?}"),
        format!("{:?}", w.balance()),
        format!("{:?}", w.warnings()),
        format!("{:?}", w.addresses()),
        format!("{:?}", w.names()),
        format!("{:?}", w.open_commits()),
        format!("{:?}", w.settings()),
        format!("{:?}", w.export_watch_only(3, 3).unwrap()),
        plan.psqt.to_base64(),
    ];
    // Every error a wallet can return, with the inputs that caused it.
    let errors: Vec<WalletError> = vec![
        Wallet::open(&path, "wrong TEST password", None).unwrap_err(),
        Wallet::open(&path, PASSWORD, Some(PASSPHRASE)).unwrap_err(),
        qubiqoin_wallet_core::RecoveryPhrase::parse(&phrase.to_text().replace('-', ""))
            .unwrap_err()
            .into(),
        qubiqoin_wallet_core::RecoveryPhrase::parse(&format!(
            "{} zoo-00",
            phrase.to_text().as_str()
        ))
        .unwrap_err()
        .into(),
        w.import_recovery_bundle(b"not a bundle", Some(PASSWORD))
            .unwrap_err(),
        w.plan_payment(&[(dest, 1_000_000 * COIN)], RATE)
            .unwrap_err(),
        w.import_descriptor(&phrase.to_text(), "x", None)
            .unwrap_err(),
        Psqt::from_base64(&phrase.to_text()).unwrap_err(),
        w.plan_name_commit(&phrase.to_text(), RATE).unwrap_err(),
        w.check_payment(&phrase.to_text(), 1, 1, &node).unwrap_err(),
    ];
    for e in &errors {
        rendered.push(format!("{e}"));
        rendered.push(format!("{e:?}"));
    }
    let tokens = phrase.tokens();
    let salt_id = w.state().name_commits[0].commit_hash;
    let secrets_hex: Vec<String> = vec![
        hex::encode(&phrase.entropy()[..8]),
        hex::encode(&key_seed[..8]),
        hex::encode(&key_seed[32..40]),
        hex::encode(&preimage[..8]),
    ];
    for text in &rendered {
        let lower = text.to_lowercase();
        for t in &tokens {
            assert!(!lower.contains(t.as_str()), "a phrase token was printed");
        }
        for s in &secrets_hex {
            assert!(!lower.contains(s), "secret bytes were printed");
        }
        assert!(!text.contains(PASSWORD));
        assert!(!text.contains(PASSPHRASE));
        assert!(!text.contains("wrong TEST password"));
    }
    // The public identifiers of the stored secrets may appear; the secrets
    // themselves are only in the encrypted part of the file.
    assert!(rendered[3].contains(&hex::encode(salt_id)));
    let raw = std::fs::read(&path).unwrap();
    assert!(!contains(&raw, &preimage[..]));
    assert!(!contains(&raw, phrase.entropy()));
    // The Debug output of the wallet says that secrets exist, not what
    // they are.
    assert!(rendered[0].contains("redacted"));
}

#[test]
fn a_watch_only_wallet_sees_everything_and_signs_nothing() {
    let node = base().node.fork();
    let mut a = synced(0, &node);
    let export = a.export_watch_only(3, 3).unwrap();
    // The list travels as chunks of text.
    let bytes = export.to_bytes();
    let chunks = split_text(ObjectKind::WatchOnlyExport, &bytes, 200).unwrap();
    assert!(chunks.len() > 1);
    let mut asm = ChunkAssembler::new();
    for c in chunks.iter().rev() {
        asm.add_text(c).unwrap();
    }
    let (kind, received) = asm.finish().unwrap();
    assert_eq!(kind, ObjectKind::WatchOnlyExport);
    let export2 = WatchOnlyExport::from_bytes(&received).unwrap();
    assert_eq!(export2, export);
    assert!(WatchOnlyExport::from_bytes(&bytes[..bytes.len() - 1]).is_err());
    let mut long = bytes.clone();
    long.push(0);
    assert!(WatchOnlyExport::from_bytes(&long).is_err());
    // Key ids only: 41 bytes per key, no public key bundle, no secret.
    assert!(bytes.len() < 46 + 41 * export.keys.len() + 1);

    let mut w = Wallet::create_watch_only(&export2, WalletOptions::default()).unwrap();
    assert!(w.is_watch_only());
    assert_eq!(w.wallet_id(), a.wallet_id());
    w.sync(&node).unwrap();
    assert_eq!(w.balance(), a.balance());
    assert!(w.balance().available > 0);
    assert_eq!(w.state().outputs, a.state().outputs);
    assert_eq!(w.recovery_phrase().unwrap_err(), WalletError::WatchOnly);
    assert!(
        w.public_bundle(&KeyPath::new(0, Purpose::Receive, 0))
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        w.key(KeyPath::new(0, Purpose::Receive, 9)).unwrap_err(),
        WalletError::WatchOnly
    );
    // The same addresses as the signing wallet.
    assert_eq!(w.new_address(None).unwrap(), a.new_address(None).unwrap());
    // With the default gap limit of 20 a range of three keys is nearly
    // used up: the wallet says so before it runs out.
    let warnings = w.warnings();
    assert!(warnings.contains(&WalletWarning::WatchRangeLow {
        purpose: Purpose::Receive,
        remaining: 2
    }));
    assert!(warnings.iter().any(|x| matches!(
        x,
        WalletWarning::WatchRangeLow {
            purpose: Purpose::Change,
            ..
        }
    )));
    w.new_address(None).unwrap();
    w.new_address(None).unwrap();
    let err = w.new_address(None).unwrap_err();
    assert!(
        matches!(&err, WalletError::Refused(m) if m.contains("imported range")),
        "{err}"
    );
    // A larger list from the signing wallet extends the range.
    let more = a.export_watch_only(6, 6).unwrap();
    assert_eq!(w.extend_watch_only(&more).unwrap(), 6);
    assert_eq!(w.extend_watch_only(&more).unwrap(), 0);
    w.new_address(None).unwrap();
    // A list of another wallet is refused.
    let foreign = wallet(36).export_watch_only(1, 1).unwrap();
    assert!(w.extend_watch_only(&foreign).is_err());
    assert!(a.extend_watch_only(&more).is_err());

    // The watch-only wallet plans a payment; it cannot sign it.
    let dest = wallet(37).new_address(None).unwrap().commitment;
    let mut plan = w.plan_payment(&[(dest, COIN)], RATE).unwrap();
    assert_eq!(
        w.sign_psqt(&mut plan.psqt, &SignOptions::default())
            .unwrap_err(),
        WalletError::WatchOnly
    );
    assert!(w.finalize_psqt(&mut plan.psqt, &node, None).is_err());
    // The signing wallet (which may be offline) signs the PSQT it is
    // given; the watch-only wallet verifies, dry-runs and broadcasts.
    let mut at_signer = Psqt::from_base64(&plan.psqt.to_base64()).unwrap();
    let summary = at_signer.inspect().unwrap();
    assert_eq!(summary.network, Some(NET));
    assert_eq!(summary.fee, Some(plan.fee));
    assert_eq!(summary.outputs[0].value, COIN);
    assert_eq!(
        summary.outputs[0].address.as_deref(),
        Some(Address::new(NET, dest).encode().as_str())
    );
    // The change output carries a hint that the signer can check: it is
    // one of its own change keys.
    let (change_index, change_value) = plan.change.unwrap();
    let hint = summary.outputs[change_index].hint.unwrap();
    assert_eq!(hint.purpose, Purpose::Change);
    let change_key = a.key(hint).unwrap();
    assert!(matches!(
        &at_signer.tx.outputs[change_index],
        TxOut::Pay { value, commitment } if *value == change_value && *commitment == change_key.commitment
    ));
    // Text or bytes: the same PSQT.
    assert_eq!(
        Wallet::decode_psqt(plan.psqt.to_base64().as_bytes()).unwrap(),
        at_signer
    );
    assert_eq!(
        Wallet::decode_psqt(&plan.psqt.to_bytes()).unwrap(),
        at_signer
    );
    assert!(Wallet::decode_psqt(b"neither").is_err());
    // What the signer's wallet makes of the request: every input is its
    // own, the change comes back, and the payment and the fee leave.
    let review = a.review_psqt(&at_signer).unwrap();
    let all_inputs: Vec<usize> = (0..at_signer.tx.inputs.len()).collect();
    assert_eq!(review.own_inputs, all_inputs);
    assert_eq!(review.signable_inputs, all_inputs);
    assert!(review.mismatched_inputs.is_empty());
    assert_eq!(review.own_outputs, vec![change_index]);
    assert_eq!(review.paid_to_wallet, change_value);
    assert_eq!(review.net_cost(), COIN + plan.fee);
    // The watch-only wallet would sign nothing; an unrelated wallet has no
    // part in the transaction at all.
    assert!(
        w.review_psqt(&at_signer)
            .unwrap()
            .signable_inputs
            .is_empty()
    );
    let stranger = wallet(38).review_psqt(&at_signer).unwrap();
    assert!(stranger.own_inputs.is_empty() && stranger.own_outputs.is_empty());
    assert_eq!(stranger.net_cost(), 0);
    let report = a
        .sign_psqt(&mut at_signer, &SignOptions::default())
        .unwrap();
    assert_eq!(report.signed, plan.own_signatures);
    assert!(report.unverified_inputs.is_empty());
    assert!(
        a.review_psqt(&at_signer)
            .unwrap()
            .signable_inputs
            .is_empty()
    );
    let mut back = Psqt::from_base64(&at_signer.to_base64()).unwrap();
    let tx = w
        .finalize_psqt(&mut back, &node, Some(plan.fee_ceiling))
        .unwrap();
    assert_eq!((tx.size(), tx.fee()), (plan.size, plan.fee));
    w.broadcast(tx, &node).unwrap();
    assert_eq!(w.balance().unconfirmed, change_value);
    confirm(&node, &mut [&mut w, &mut a]);
    assert_eq!(w.balance(), a.balance());
    assert_eq!(w.balance().unconfirmed, 0);
    // A plan made from explicit coins of the watched wallet works as well.
    let coin = w.spendable_coins()[0].outpoint;
    let p = w
        .plan(PlanSpec {
            coins: Some(vec![coin]),
            ..PlanSpec::pay(
                vec![TxOut::Pay {
                    value: COIN / 10,
                    commitment: dest,
                }],
                RATE,
            )
        })
        .unwrap();
    assert_eq!(p.psqt.tx.inputs, vec![coin]);
}
