//! The wallet against a real (in-memory, mined) devnet chain.
//!
//! Signing takes about two seconds per authorization, so these tests are
//! meant for `cargo test --release -p qubiqoin-wallet-core`. Each file
//! under `wallet_parts` tells one story on its own fork of the base chain.

mod common;

#[path = "wallet_parts/basics.rs"]
mod basics;
#[path = "wallet_parts/contracts.rs"]
mod contracts;
#[path = "wallet_parts/messages.rs"]
mod messages;
#[path = "wallet_parts/qid.rs"]
mod qid;
#[path = "wallet_parts/restore.rs"]
mod restore;
#[path = "wallet_parts/scanning.rs"]
mod scanning;
#[path = "wallet_parts/sending.rs"]
mod sending;
#[path = "wallet_parts/unconfirmed.rs"]
mod unconfirmed;

use qubiqoin_core::Hash32;
use qubiqoin_core::sighash::SighashCache;
use qubiqoin_core::tx::{Transaction, TxOut};
use qubiqoin_crypto::pqdual::{KeyBundle, verify_auth};

/// Verifies every authorization of `tx` directly with `qubiqoin-crypto`:
/// the pair must verify, and with one byte of either component changed it
/// must not. `spent[i]` is the output input `i` spends.
pub fn assert_both_components_verify(tx: &Transaction, spent: &[TxOut], domain: Hash32) {
    let cache = SighashCache::new(domain, tx, spent).unwrap();
    assert_eq!(tx.witnesses.len(), tx.inputs.len());
    for (i, w) in tx.witnesses.iter().enumerate() {
        assert!(!w.auths.is_empty());
        for a in &w.auths {
            let bundle = KeyBundle::from_bytes(a.key_bundle.as_ref()).unwrap();
            let message = cache
                .auth_message(i, a.flag().unwrap(), w.branch, &bundle.key_id())
                .unwrap();
            assert!(verify_auth(
                &bundle,
                &message,
                &a.ml_sig[..],
                &a.slh_sig[..]
            ));
            let mut ml = a.ml_sig.clone();
            ml[40] ^= 1;
            assert!(!verify_auth(&bundle, &message, &ml[..], &a.slh_sig[..]));
            let mut slh = a.slh_sig.clone();
            slh[40] ^= 1;
            assert!(!verify_auth(&bundle, &message, &a.ml_sig[..], &slh[..]));
        }
    }
}
