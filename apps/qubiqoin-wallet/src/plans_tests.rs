//! Exercise the desktop policy and signature path against the same in-memory
//! devnet chain and public TEST seeds as wallet-core's own contract tests.
use super::common::{COIN, NET, RATE, advance, base, confirm, run, synced_with_gap, wallet};
use super::*;
use crate::proc::testing::FakeLauncher;

fn save(w: &mut Wallet, text: &str) -> Contract {
    let c = Contract::parse(w, text).unwrap();
    let commitment = w.import_descriptor(text, c.kind, None).unwrap();
    w.confirm_descriptor_backup(&commitment).unwrap();
    c
}

fn issue(w: &mut Wallet) -> String {
    hex::encode(w.new_contract_key().unwrap().key_id)
}

fn test_app(dir: &std::path::Path, network: Network) -> Arc<App> {
    App::new(
        crate::app::Options {
            network,
            base_dir: dir.to_owned(),
            port: 0,
            headless: true,
            fixture: false,
            dna_api_port: None,
            dna_p2p_port: None,
        },
        FakeLauncher::obedient(),
    )
    .unwrap()
}

#[test]
fn generated_key_and_stored_descriptor_survive_reopening_without_replacing_receive() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("test-wallet");
    let app = test_app(tmp.path(), NET);
    let mut s = Session {
        id: "fixture".into(),
        wallet: wallet(0),
        reorged: Default::default(),
    };
    let receive = s.wallet.new_address(None)?.encode();
    let password = "TEST-devnet-passphrase";
    s.wallet
        .save_as(&path, password, qubiqoin_crypto::kdf::Argon2Params::TEST)?;
    let issued = process(
        &app,
        &mut s,
        None,
        serde_json::from_value(json!({"key":{}}))?,
    )?;
    let action = serde_json::from_value(json!({"preview":{
        "template":{"kind":"inheritance", "owner":issued["key"], "heir":hex::encode([0x81;32]), "blocks":15}
    }}))?;
    let draft = process(&app, &mut s, None, action)?;
    let descriptor = draft["descriptor"].as_str().unwrap().to_string();
    assert_eq!(draft["members"][0]["own"], true);
    assert!(s.wallet.contracts().is_empty());
    process(
        &app,
        &mut s,
        None,
        Action::Save {
            descriptor: descriptor.clone(),
            backed_up: true,
        },
    )?;
    drop(s);
    let w = Wallet::open(&path, password, None)?;
    assert_eq!(
        crate::view::snapshot(&w, &Default::default())["receive"]["current"],
        receive
    );
    let saved = Contract::parse(&w, &descriptor)?;
    saved.saved(&w)?;
    assert_eq!(saved.details(&w)?["address"], draft["address"]);
    Ok(())
}

#[test]
fn network_and_descriptor_checks_apply_to_import_and_creation() {
    let tmp = tempfile::tempdir().unwrap();
    let mainnet = test_app(tmp.path(), Network::Mainnet);
    let mut s = Session {
        id: "fixture".into(),
        wallet: wallet(0),
        reorged: Default::default(),
    };
    assert!(process(&mainnet, &mut s, None, Action::Key {}).is_err());
    let a = issue(&mut s.wallet);
    let b = issue(&mut s.wallet);
    let peer = hex::encode([0x81; 32]);
    let multi = |a: &str, b: &str| {
        Template::Vault {
            keys: vec![a.to_string(), b.to_string()],
            required: 2,
            height: None,
        }
        .build()
    };
    assert!(multi(&a, &a).is_err());
    assert!(multi(&a, "zz").is_err());
    assert!(Contract::parse(&s.wallet, &multi(&a, &b).unwrap().encode(NET)).is_err());
    assert!(
        Contract::parse(
            &s.wallet,
            &multi(&a, &hex::encode([0; 32])).unwrap().encode(NET)
        )
        .is_err()
    );
    assert!(
        Contract::parse(
            &s.wallet,
            &multi(&a, &peer).unwrap().encode(Network::Mainnet)
        )
        .is_err()
    );
    assert!(
        Contract::parse(
            &s.wallet,
            &multi(&peer, &hex::encode([0x91; 32])).unwrap().encode(NET)
        )
        .is_err()
    );
    assert!(
        Contract::parse(
            &s.wallet,
            &Descriptor::Single {
                key: key(&a).unwrap()
            }
            .encode(NET)
        )
        .is_err()
    );
    assert!(
        Template::Inheritance {
            owner: a.clone(),
            heir: peer.clone(),
            blocks: 0
        }
        .build()
        .is_err()
    );
    let duplicated = Template::Inheritance {
        owner: a.clone(),
        heir: a.clone(),
        blocks: 50,
    }
    .build()
    .unwrap();
    assert!(Contract::parse(&s.wallet, &duplicated.encode(NET)).is_err());
    let text = multi(&a, &peer).unwrap().encode(NET);
    assert_eq!(text, multi(&peer, &a).unwrap().encode(NET));
    assert!(Contract::parse(&s.wallet, &text.replace("multi(2", "multi(1")).is_err());
    let app = test_app(tmp.path(), NET);
    assert!(
        process(
            &app,
            &mut s,
            None,
            Action::Save {
                descriptor: text.clone(),
                backed_up: false
            }
        )
        .is_err()
    );
    assert!(s.wallet.contracts().is_empty());
    let c = Contract::parse(&s.wallet, &text).unwrap();
    assert!(fund(&mut s.wallet, &c, COIN, RATE).is_err());
    s.wallet.import_descriptor(&text, "vault", None).unwrap();
    assert!(fund(&mut s.wallet, &c, COIN, RATE).is_err());
    assert!(
        serde_json::from_value::<Action>(
            json!({"share":{"id":"1","acknowledged":true,"address":"override"}})
        )
        .is_err()
    );
}

#[test]
fn offline_mainnet_descriptors_are_network_bound_and_remote_signing_is_refused() -> Result<()> {
    // No host is contacted. The URL is a loopback placeholder for a remote
    // client that must fail the mode check before any attempted connection.
    let tmp = tempfile::tempdir()?;
    let app = test_app(tmp.path(), Network::Mainnet);
    let mut s = Session {
        id: "offline".into(),
        wallet: Wallet::create(
            Network::Mainnet,
            &common::test_phrase(0),
            "",
            common::options(3),
        )?,
        reorged: Default::default(),
    };
    let own = issue(&mut s.wallet);
    let peer = hex::encode([0x41; 32]);
    let templates = [
        Template::Vault {
            keys: vec![own.clone(), peer.clone()],
            required: 2,
            height: None,
        },
        Template::Inheritance {
            owner: own.clone(),
            heir: peer.clone(),
            blocks: 25,
        },
        Template::Escrow {
            buyer: own,
            seller: peer,
            arbiter: hex::encode([0xaf; 32]),
        },
    ];
    let remote = NodeSource::remote("http://127.0.0.1:1", Network::Mainnet)?;
    for template in templates {
        let preview = process(&app, &mut s, None, Action::Preview { template })?;
        let desc = preview["descriptor"].as_str().unwrap();
        let (net, policy) = descriptor::parse(desc)?;
        assert_eq!(net, Network::Mainnet);
        assert!(Contract::parse(&s.wallet, &policy.encode(NET)).is_err());
        let addr = preview["address"].as_str().unwrap();
        assert_eq!(
            Address::decode_for(net, addr)?.commitment,
            policy.policy()?.commitment()
        );
        assert!(Address::decode_for(NET, addr).is_err());
        save(&mut s.wallet, desc);
        let err = process(
            &app,
            &mut s,
            Some(&remote),
            Action::Fund {
                descriptor: desc.into(),
                amount: "1".into(),
            },
        )
        .unwrap_err();
        assert!(err.to_string().contains("Full DNA"));
        assert!(app.plan.lock().is_none());
    }
    Ok(())
}

#[test]
fn mainnet_requires_connected_recent_verified_tip() {
    let hash = [0x33; 32];
    let good = json!({"network":"mainnet", "synced":true, "height":90, "tip":hex::encode(hash), "peers":1});
    let now = 1_900_000_000;
    assert!(mainnet_ready(&good, 90, &hash, now - 60, now));
    for (field, value) in [
        ("synced", json!(false)),
        ("network", json!("devnet")),
        ("peers", json!(0)),
        ("tip", json!(hex::encode([0x44; 32]))),
        ("height", json!(91)),
    ] {
        let mut bad = good.clone();
        bad[field] = value;
        assert!(!mainnet_ready(&bad, 90, &hash, now, now));
    }
    assert!(!mainnet_ready(
        &good,
        90,
        &hash,
        now - 31 * qubiqoin_core::difficulty::TARGET_SPACING,
        now
    ));
    assert!(!mainnet_ready(
        &good,
        90,
        &hash,
        now + qubiqoin_core::params::MAX_FUTURE_DRIFT + 1,
        now
    ));
}

#[test]
fn recheck_refuses_wallet_change_and_lock_opening_during_funding() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let app = test_app(tmp.path(), NET);
    let node = base().node.fork();
    let mut s = Session {
        id: "owner".into(),
        wallet: synced_with_gap(0, 4, &node),
        reorged: Default::default(),
    };
    let text = Template::Vault {
        keys: vec![issue(&mut s.wallet)],
        required: 1,
        height: Some((node.height() + 2) as u32),
    }
    .build()?
    .encode(NET);
    let c = save(&mut s.wallet, &text);
    let plan = fund(&mut s.wallet, &c, COIN, RATE)?;
    review(&app, &s, &node, &c, plan, "Deposit", None)?;
    let pending = app.plan.lock().take().unwrap();
    check_review(&s, &node, &pending)?;
    s.id = "different".into();
    assert!(check_review(&s, &node, &pending).is_err());
    s.id = "owner".into();
    advance(&node, 1, &mut [&mut s.wallet]);
    assert!(check_review(&s, &node, &pending).is_err());
    assert!(node.mempool().is_empty());
    Ok(())
}

#[test]
fn phrase_plus_descriptor_recovers_confirmed_deposit_and_signs_with_surviving_quorum() -> Result<()>
{
    let tmp = tempfile::tempdir()?;
    let app = test_app(tmp.path(), NET);
    let node = base().node.fork();
    let mut a = synced_with_gap(0, 4, &node);
    let mut b = synced_with_gap(1, 4, &node);
    let mut other = synced_with_gap(2, 4, &node);
    let desc = Template::Vault {
        keys: vec![issue(&mut a), issue(&mut b), issue(&mut other)],
        required: 2,
        height: None,
    }
    .build()?
    .encode(NET);
    let ca = save(&mut a, &desc);
    let cb = save(&mut b, &desc);
    let deposit = fund(&mut a, &ca, COIN, RATE)?;
    let tx = run(&mut a, deposit, &node);
    confirm(&node, &mut [&mut a, &mut b]);
    let point = OutPoint {
        txid: tx.txid(),
        index: 0,
    };
    drop(a);
    drop(other);
    // Start from the same test phrase without a copy of the wallet file.
    let mut recovery = Session {
        id: "restored".into(),
        wallet: synced_with_gap(0, 4, &node),
        reorged: Default::default(),
    };
    assert!(recovery.wallet.contracts().is_empty());
    assert!(recovery.wallet.contract_outputs(&ca.commitment).is_empty());
    recovery.wallet.save_as(
        &tmp.path().join("restored"),
        "TEST-only",
        qubiqoin_crypto::kdf::Argon2Params::TEST,
    )?;
    process(
        &app,
        &mut recovery,
        None,
        Action::Save {
            descriptor: desc.clone(),
            backed_up: true,
        },
    )?;
    recovery.wallet.sync(&node)?;
    let ac = Contract::parse(&recovery.wallet, &desc)?;
    assert_eq!(ac.own, ca.own);
    let coins = recovery.wallet.contract_outputs(&ac.commitment);
    assert_eq!(coins.len(), 1);
    assert_eq!(coins[0].outpoint, point);
    let rates = node.fee_estimate()?;
    let dest = address_of(NET, &base().miners[1]);
    let (p, _, _) = withdrawal(&mut b, &node, &cb, point, &dest, None, rates)?;
    let first = sign_partial(&b, &node, &cb, p)?;
    let mut wrong = Psqt::from_base64(&first)?;
    wrong.domain = Network::Mainnet.params().domain();
    assert!(
        withdrawal(
            &mut recovery.wallet,
            &node,
            &ac,
            point,
            &dest,
            Some(&wrong.to_base64()),
            rates
        )
        .is_err()
    );
    let (last, title, required) = withdrawal(
        &mut recovery.wallet,
        &node,
        &ac,
        point,
        &dest,
        Some(&first),
        rates,
    )?;
    review(&app, &recovery, &node, &ac, last, title, Some(required))?;
    let pending = app.plan.lock().take().unwrap();
    check_review(&recovery, &node, &pending)?;
    let payout = run(&mut recovery.wallet, pending.plan.clone(), &node);
    confirm(&node, &mut [&mut recovery.wallet, &mut b]);
    let paid = node
        .utxo(&OutPoint {
            txid: payout.txid(),
            index: 0,
        })?
        .unwrap();
    assert_eq!(paid.output.commitment(), Some(&base().miners[1]));
    assert_eq!(paid.output.value(), COIN - payout.fee());
    assert!(check_review(&recovery, &node, &pending).is_err());
    Ok(())
}

#[test]
fn escrow_release_uses_two_devices_and_a_tampered_or_redirected_psqt_fails() {
    let node = base().node.fork();
    let rates = node.fee_estimate().unwrap();
    let mut a = synced_with_gap(0, 4, &node);
    let mut b = synced_with_gap(1, 4, &node);
    let mut judge = synced_with_gap(2, 4, &node);
    let buyer = issue(&mut a);
    let seller = issue(&mut b);
    let arbiter = issue(&mut judge);
    let text = Template::Escrow {
        buyer: buyer.clone(),
        seller: seller.clone(),
        arbiter: arbiter.clone(),
    }
    .build()
    .unwrap()
    .encode(NET);
    let ca = save(&mut a, &text);
    let cb = save(&mut b, &text);
    let cj = save(&mut judge, &text);
    assert_eq!(ca.commitment, cb.commitment);
    let swapped = Template::Escrow {
        buyer: seller.clone(),
        seller: buyer.clone(),
        arbiter,
    }
    .build()
    .unwrap()
    .encode(NET);
    assert!(Contract::parse(&a, &swapped).is_err());
    assert!(fund(&mut judge, &cj, COIN, RATE).is_err());
    assert!(fund(&mut b, &cb, COIN, RATE).is_err());
    assert!(fund(&mut a, &ca, 80_000, RATE).is_err());
    assert!(ca.destination(&a, &address_of(NET, &[0xaa; 32])).is_err());
    let payment = fund(&mut a, &ca, COIN, RATE).unwrap();
    let spend = run(&mut a, payment, &node);
    confirm(&node, &mut [&mut a, &mut b, &mut judge]);
    let point = OutPoint {
        txid: spend.txid(),
        index: 0,
    };
    let (first, title, required) =
        withdrawal(&mut a, &node, &ca, point, "release", None, rates).unwrap();
    assert_eq!(required, 2);
    let tmp = tempfile::tempdir().unwrap();
    let app = test_app(tmp.path(), NET);
    let mut s = Session {
        id: "buyer".into(),
        wallet: a,
        reorged: Default::default(),
    };
    let summary = review(&app, &s, &node, &ca, first, title, Some(required)).unwrap();
    assert_eq!(summary["partial"], true);
    assert!(app.plan.lock().is_none());
    let id = summary["id"].as_str().unwrap().to_string();
    assert!(
        process(
            &app,
            &mut s,
            None,
            Action::Share {
                id: id.clone(),
                acknowledged: false
            }
        )
        .is_err()
    );
    assert!(
        process(
            &app,
            &mut s,
            None,
            Action::Share {
                id: "wrong".into(),
                acknowledged: true
            }
        )
        .is_err()
    );
    let mut saved = app.plan_signature.lock().take().unwrap();
    assert_eq!(saved.id, id);
    assert!(saved.valid());
    saved.created -= Duration::from_secs(301);
    assert!(!saved.valid());
    let signed = sign_partial(&s.wallet, &node, &ca, saved.plan).unwrap();
    assert!(node.mempool().is_empty());
    let mut bad = Psqt::from_base64(&signed).unwrap();
    assert!(bad.inputs[0].hints.is_empty());
    assert!(bad.outputs[0].hint.is_none());
    assert!(
        withdrawal(
            &mut s.wallet,
            &node,
            &ca,
            point,
            "release",
            Some(&signed),
            rates
        )
        .is_err()
    );
    assert!(withdrawal(&mut b, &node, &cb, point, "refund", Some(&signed), rates).is_err());
    bad.inputs[0].auths[0].ml_sig.as_mut().unwrap()[0] ^= 1;
    assert!(
        withdrawal(
            &mut b,
            &node,
            &cb,
            point,
            "release",
            Some(&bad.to_base64()),
            rates
        )
        .is_err()
    );
    let mut forged = Psqt::from_base64(&signed).unwrap();
    forged.inputs[0].spent_height += 1;
    assert!(
        withdrawal(
            &mut b,
            &node,
            &cb,
            point,
            "release",
            Some(&forged.to_base64()),
            rates
        )
        .is_err()
    );
    let (last, _, _) =
        withdrawal(&mut b, &node, &cb, point, "release", Some(&signed), rates).unwrap();
    assert_eq!(
        last.psqt.tx.outputs[0].commitment(),
        Some(&payment_key(key(&seller).unwrap()).unwrap())
    );
    assert!(sign_partial(&b, &node, &cb, last.clone()).is_err());
    run(&mut b, last, &node);
    assert!(withdrawal(&mut b, &node, &cb, point, "release", Some(&signed), rates).is_err());
    confirm(&node, &mut [&mut s.wallet, &mut b, &mut judge]);
    assert!(s.wallet.contract_outputs(&ca.commitment).is_empty());
    assert!(withdrawal(&mut judge, &node, &cj, point, "refund", None, rates).is_err());
}

#[test]
fn vault_and_heir_paths_obey_block_boundaries_and_owner_can_restart_delay() {
    let node = base().node.fork();
    let rates = node.fee_estimate().unwrap();
    let mut a = synced_with_gap(0, 5, &node);
    let mut b = synced_with_gap(1, 5, &node);
    let mut c = synced_with_gap(2, 5, &node);
    let height = node.height() + 4;
    let vault = Template::Vault {
        keys: vec![issue(&mut b), issue(&mut a), issue(&mut c)],
        required: 3,
        height: Some(height as u32),
    }
    .build()
    .unwrap()
    .encode(NET);
    let va = save(&mut a, &vault);
    let vb = save(&mut b, &vault);
    let vc = save(&mut c, &vault);
    let inheritance = Template::Inheritance {
        owner: issue(&mut a),
        heir: issue(&mut b),
        blocks: 5,
    }
    .build()
    .unwrap()
    .encode(NET);
    let owner = save(&mut a, &inheritance);
    let heir = save(&mut b, &inheritance);
    assert!(fund(&mut b, &heir, COIN, RATE).is_err());
    let payment = a
        .plan_payment(&[(va.commitment, COIN), (owner.commitment, COIN)], RATE)
        .unwrap();
    let sent = run(&mut a, payment, &node);
    confirm(&node, &mut [&mut a, &mut b, &mut c]);
    let vault_point = OutPoint {
        txid: sent.txid(),
        index: 0,
    };
    let heir_point = OutPoint {
        txid: sent.txid(),
        index: 1,
    };
    let dest = address_of(NET, &base().miners[1]);
    assert!(withdrawal(&mut b, &node, &heir, heir_point, "claim", None, rates).is_err());
    assert!(withdrawal(&mut a, &node, &va, vault_point, &dest, None, rates).is_err());
    assert!(withdrawal(&mut b, &node, &heir, vault_point, "claim", None, rates).is_err());
    assert!(heir.destination(&b, "renew").is_err());
    let (renew, _, _) =
        withdrawal(&mut a, &node, &owner, heir_point, "renew", None, rates).unwrap();
    assert_eq!(
        renew.psqt.tx.outputs[0].commitment(),
        Some(&owner.commitment)
    );
    let renewed = run(&mut a, renew, &node);
    let new_point = OutPoint {
        txid: renewed.txid(),
        index: 0,
    };
    confirm(&node, &mut [&mut a, &mut b, &mut c]);
    advance(&node, 1, &mut [&mut a, &mut b, &mut c]);
    assert_eq!(a.next_height(), height);
    assert!(fund(&mut a, &va, COIN, RATE).is_err());
    let (p, _, _) = withdrawal(&mut a, &node, &va, vault_point, &dest, None, rates).unwrap();
    let p1 = sign_partial(&a, &node, &va, p).unwrap();
    let (p, _, _) = withdrawal(&mut b, &node, &vb, vault_point, &dest, Some(&p1), rates).unwrap();
    let p2 = sign_partial(&b, &node, &vb, p).unwrap();
    assert!(p2.len() > 64 * 1024);
    let (p, _, _) = withdrawal(&mut c, &node, &vc, vault_point, &dest, Some(&p2), rates).unwrap();
    run(&mut c, p, &node);
    confirm(&node, &mut [&mut a, &mut b, &mut c]);
    advance(&node, 1, &mut [&mut a, &mut b]);
    assert!(withdrawal(&mut b, &node, &heir, new_point, "claim", None, rates).is_err());
    advance(&node, 1, &mut [&mut a, &mut b]);
    let (claim, _, _) = withdrawal(&mut b, &node, &heir, new_point, "claim", None, rates).unwrap();
    run(&mut b, claim, &node);
    confirm(&node, &mut [&mut a, &mut b]);
    assert!(a.contract_outputs(&owner.commitment).is_empty());
    assert!(a.contract_outputs(&va.commitment).is_empty());
}
