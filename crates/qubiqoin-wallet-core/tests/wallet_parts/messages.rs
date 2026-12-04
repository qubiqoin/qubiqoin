//! Signed login messages, and their separation from spend authorizations.

use crate::common::*;
use qubiqoin_core::address::Address;
use qubiqoin_core::tx::{Auth, TxOut};
use qubiqoin_core::{CoreError, Network};
use qubiqoin_wallet_core::WalletError;
use qubiqoin_wallet_core::message::{LoginExpectation, LoginMessage, SignedLogin, verify_login};
use qubiqoin_wallet_core::send::PlanSpec;
use qubiqoin_wallet_core::wallet::SignOptions;

const NOW: u64 = 1_800_000_000;

fn failure(signed: &SignedLogin, expect: &LoginExpectation) -> String {
    match verify_login(signed, expect) {
        Err(WalletError::Message(m)) => m,
        other => panic!("expected a message error: {other:?}"),
    }
}

#[test]
fn a_signed_message_verifies_and_is_never_a_spend_authorization() {
    let node = base().node.fork();
    let mut a = synced(0, &node);
    // The address that signs is the one that holds the wallet's mining
    // rewards, so the same key can also authorize a spend below.
    let address = a.mining_address().unwrap();
    let message = LoginMessage {
        domain: "wallet.example".into(),
        network: NET,
        address: address.commitment,
        nonce: "n0nce4TEST1234".into(),
        issued_at: NOW,
        expires_at: NOW + 600,
        statement: "Sign in to wallet.example. This request moves no coins.".into(),
    };
    let expect = LoginExpectation {
        domain: "wallet.example",
        network: NET,
        nonce: "n0nce4TEST1234",
        now: NOW + 30,
    };

    // A spend by the same key, signed at the same time (two signatures in
    // parallel).
    let coin = a
        .spendable_coins()
        .iter()
        .find(|o| o.output.commitment() == Some(&address.commitment))
        .unwrap()
        .outpoint;
    let mut plan = a
        .plan(PlanSpec {
            coins: Some(vec![coin]),
            ..PlanSpec::pay(
                vec![TxOut::Pay {
                    value: COIN,
                    commitment: [0x44; 32],
                }],
                RATE,
            )
        })
        .unwrap();
    let (signed, report) = rayon::join(
        || a.sign_login(&message).unwrap(),
        || {
            a.sign_psqt(&mut plan.psqt, &SignOptions::default())
                .unwrap()
        },
    );
    assert_eq!(report.signed, 1);
    let spend = a.finalize_psqt(&mut plan.psqt, &node, None).unwrap();

    // ---- The message verifies, also after transport as text ----
    assert_eq!(verify_login(&signed, &expect).unwrap(), address.commitment);
    let text = signed.to_base64();
    let received = SignedLogin::from_base64(&text).unwrap();
    assert_eq!(received, signed);
    assert_eq!(
        verify_login(&received, &expect).unwrap(),
        address.commitment
    );
    assert!(
        message
            .display_text()
            .contains(&Address::new(NET, address.commitment).encode())
    );
    // Until the very second of expiry, and from five minutes before issue.
    assert!(
        verify_login(
            &signed,
            &LoginExpectation {
                now: NOW + 600,
                ..expect
            }
        )
        .is_ok()
    );
    assert!(
        verify_login(
            &signed,
            &LoginExpectation {
                now: NOW - 300,
                ..expect
            }
        )
        .is_ok()
    );

    // ---- It fails for another domain, network, nonce, or when expired ----
    assert!(
        failure(
            &signed,
            &LoginExpectation {
                domain: "evil.example",
                ..expect
            }
        )
        .contains("another domain")
    );
    assert!(
        failure(
            &signed,
            &LoginExpectation {
                network: Network::Testnet,
                ..expect
            }
        )
        .contains("another network")
    );
    assert!(
        failure(
            &signed,
            &LoginExpectation {
                nonce: "n0nce4TEST1235",
                ..expect
            }
        )
        .contains("another nonce")
    );
    assert!(
        failure(
            &signed,
            &LoginExpectation {
                now: NOW + 601,
                ..expect
            }
        )
        .contains("expired")
    );
    assert!(
        failure(
            &signed,
            &LoginExpectation {
                now: NOW - 301,
                ..expect
            }
        )
        .contains("not valid yet")
    );
    // A relabelled message (the attacker rewrites a field so that it meets
    // the verifier's expectations): the signature no longer verifies.
    let relabel = |f: &dyn Fn(&mut LoginMessage)| {
        let mut s = signed.clone();
        f(&mut s.message);
        s
    };
    let other_domain = relabel(&|m| m.domain = "evil.example".into());
    assert!(
        failure(
            &other_domain,
            &LoginExpectation {
                domain: "evil.example",
                ..expect
            }
        )
        .contains("does not verify")
    );
    let other_network = relabel(&|m| m.network = Network::Testnet);
    assert!(
        failure(
            &other_network,
            &LoginExpectation {
                network: Network::Testnet,
                ..expect
            }
        )
        .contains("does not verify")
    );
    let other_nonce = relabel(&|m| m.nonce = "n0nce4TEST1235".into());
    assert!(
        failure(
            &other_nonce,
            &LoginExpectation {
                nonce: "n0nce4TEST1235",
                ..expect
            }
        )
        .contains("does not verify")
    );
    let extended = relabel(&|m| m.expires_at += 86_400);
    assert!(
        failure(
            &extended,
            &LoginExpectation {
                now: NOW + 601,
                ..expect
            }
        )
        .contains("does not verify")
    );
    let other_statement = relabel(&|m| m.statement = "Send all coins.".into());
    assert!(failure(&other_statement, &expect).contains("does not verify"));
    // Another address: the key is not its owner.
    let other_address = relabel(&|m| m.address = [9; 32]);
    assert!(failure(&other_address, &expect).contains("not the owner"));
    // One component damaged, either one.
    let mut s = signed.clone();
    s.ml_sig[9] ^= 1;
    assert!(failure(&s, &expect).contains("does not verify"));
    let mut s = signed.clone();
    s.slh_sig[9] ^= 1;
    assert!(failure(&s, &expect).contains("does not verify"));

    // ---- The wallet signs only for its own addresses on its own network ----
    let foreign = LoginMessage {
        address: [9; 32],
        ..message.clone()
    };
    assert!(matches!(
        a.sign_login(&foreign),
        Err(WalletError::Message(_))
    ));
    let testnet = LoginMessage {
        network: Network::Testnet,
        ..message.clone()
    };
    assert!(matches!(
        a.sign_login(&testnet),
        Err(WalletError::Message(_))
    ));
    let invalid = LoginMessage {
        nonce: "short".into(),
        ..message.clone()
    };
    assert!(matches!(
        a.sign_login(&invalid),
        Err(WalletError::Message(_))
    ));

    // ---- A message signature is not a spend authorization ----
    // The spend itself is valid ...
    let good = spend.tx().clone();
    a.dry_run(&good, &node, None).unwrap();
    assert_eq!(
        *good.witnesses[0].auths[0].key_bundle, *signed.key_bundle,
        "the same key"
    );
    // ... and with the two signatures of the login message in place of its
    // own, consensus rejects it.
    let mut forged = good.clone();
    forged.witnesses[0].auths[0] = Auth {
        ml_sig: signed.ml_sig.clone(),
        slh_sig: signed.slh_sig.clone(),
        ..good.witnesses[0].auths[0].clone()
    };
    let bad_auth = WalletError::Consensus(CoreError::Invalid("invalid authorization"));
    assert_eq!(a.dry_run(&forged, &node, None).unwrap_err(), bad_auth);
    // One component from each use is no better.
    for mix_ml in [true, false] {
        let mut mixed = good.clone();
        if mix_ml {
            mixed.witnesses[0].auths[0].ml_sig = signed.ml_sig.clone();
        } else {
            mixed.witnesses[0].auths[0].slh_sig = signed.slh_sig.clone();
        }
        assert_eq!(a.dry_run(&mixed, &node, None).unwrap_err(), bad_auth);
    }
    assert!(qubiqoin_wallet_core::chain::ChainSource::submit_tx(&node, &forged).is_err());

    // ---- A spend authorization is not a message signature ----
    let auth = &good.witnesses[0].auths[0];
    let as_login = SignedLogin {
        message: message.clone(),
        key_bundle: auth.key_bundle.clone(),
        ml_sig: auth.ml_sig.clone(),
        slh_sig: auth.slh_sig.clone(),
    };
    assert!(failure(&as_login, &expect).contains("does not verify"));
    for mix_ml in [true, false] {
        let mut mixed = signed.clone();
        if mix_ml {
            mixed.ml_sig = auth.ml_sig.clone();
        } else {
            mixed.slh_sig = auth.slh_sig.clone();
        }
        assert!(failure(&mixed, &expect).contains("does not verify"));
    }
    // ---- A transaction the network never confirms can be given up ----
    let before = a.balance();
    let txid = a.broadcast(spend.clone(), &node).unwrap();
    assert_eq!(
        a.balance().available,
        before.available - plan.psqt.inputs[0].spent.value()
    );
    assert!(a.abandon_pending(&[0; 32]).is_err());
    a.abandon_pending(&txid).unwrap();
    assert_eq!(a.balance(), before);
    assert!(a.pending().is_empty());
    assert!(a.abandon_pending(&txid).is_err());

    // The identity address signs as well, without touching a payment key.
    let identity = a.identity_address().unwrap();
    assert_ne!(identity, address);
    assert!(a.is_own_key_address(&identity.commitment));
}
