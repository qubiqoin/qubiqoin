//! `docs/spec/vectors/core-tx.json`: fully signed transactions produced by
//! this implementation, with every byte a third implementation needs to
//! verify them (the Python reference cannot sign).
//!
//! ML-DSA signing is hedged, so the signature bytes differ on every run.
//! The file is therefore written once and from then on only verified: the
//! test decodes the stored bytes, recomputes every hash and verifies every
//! signature from the file alone. It is regenerated when it is missing,
//! when the devnet `DOMAIN` has changed (the specification is still a
//! draft), or when `QBQ_REGENERATE_CORE_VECTORS` is set.

use crate::common::*;
use qubiqoin_core::policy::Policy;
use qubiqoin_core::sighash::{SighashCache, SighashFlag, auth_message};
use qubiqoin_core::testutil::{TestWallet, wallet};
use qubiqoin_core::tx::{Transaction, TxOut};
use qubiqoin_core::{Hash32, Network};
use qubiqoin_crypto::pqdual::{KeyBundle, verify_auth};
use serde_json::{Value, json};
use std::path::PathBuf;

fn path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/spec/vectors/core-tx.json")
}

fn h32(v: &Value) -> Hash32 {
    hex::decode(v.as_str().unwrap())
        .unwrap()
        .try_into()
        .unwrap()
}

fn hx(v: &Value) -> Vec<u8> {
    hex::decode(v.as_str().unwrap()).unwrap()
}

/// One vector: the transaction, the outputs it spends, and for every
/// authorization the values a verifier computes on the way.
fn vector(
    name: &str,
    note: &str,
    valid: bool,
    invalid_because: Option<&str>,
    domain: &Hash32,
    tx: &Transaction,
    spent: &[TxOut],
) -> Value {
    let cache = SighashCache::new(*domain, tx, spent).unwrap();
    let inputs: Vec<Value> = tx
        .inputs
        .iter()
        .zip(&tx.witnesses)
        .zip(spent)
        .enumerate()
        .map(|(i, ((input, w), out))| {
            let policy = Policy::decode(&w.policy).unwrap();
            let branch = policy.branch(w.branch).unwrap();
            let auths: Vec<Value> = w
                .auths
                .iter()
                .map(|a| {
                    let flag = SighashFlag::from_u8(a.sighash_flag).unwrap();
                    let m = cache.message(i, flag, w.branch).unwrap();
                    let key_id = a.key_id();
                    json!({
                        "key_index": a.key_index,
                        "sighash_flag": a.sighash_flag,
                        "key_bundle": hex::encode(&a.key_bundle[..]),
                        "key_id": hex::encode(key_id),
                        "key_id_in_policy": hex::encode(branch.keys[a.key_index as usize]),
                        "M": hex::encode(m),
                        "A": hex::encode(auth_message(&m, &key_id)),
                        "ml_sig": hex::encode(&a.ml_sig[..]),
                        "slh_sig": hex::encode(&a.slh_sig[..]),
                    })
                })
                .collect();
            json!({
                "prev_txid": hex::encode(input.txid),
                "prev_index": input.index,
                "spent_output": hex::encode(out.to_bytes()),
                "spent_commitment": hex::encode(out.commitment().unwrap()),
                "policy": hex::encode(&w.policy),
                "branch": w.branch,
                "threshold_k": branch.k,
                "preimage": w.preimage.map(hex::encode),
                "auths": auths,
            })
        })
        .collect();
    let ids = tx.ids();
    json!({
        "name": name,
        "note": note,
        "valid": valid,
        "invalid_because": invalid_because,
        "size": ids.size,
        "txid": hex::encode(ids.txid),
        "wtxid": hex::encode(ids.wtxid),
        "base": hex::encode(tx.base_bytes()),
        "encoding": hex::encode(tx.to_bytes()),
        "inputs": inputs,
    })
}

fn wallet_entry(label: &str, index: u32, w: &TestWallet) -> Value {
    json!({
        "label": label,
        "note": "TEST KEY: the seed is public. seed[0..32] is the ML-DSA-87 key generation seed; \
                 seed[32..64], seed[64..96], seed[96..128] are the SLH-DSA SK.seed, SK.prf and PK.seed",
        "wallet_index": index,
        "seed": hex::encode(TestWallet::seed_for_index(index)),
        "key_bundle": hex::encode(w.bundle.to_bytes()),
        "key_id": hex::encode(w.key_id),
        "single_owner_policy": hex::encode(w.policy().encode()),
        "single_owner_commitment": hex::encode(w.commitment()),
    })
}

fn generate() -> Value {
    let f = fixture();
    let single_spent = vec![f.out("a_pay").1.clone()];
    let multi_spent = vec![f.out("multisig").1.clone()];
    let multi = f.multi_by("alice", "bob");
    let mut ml_flipped = f.s.single.clone();
    ml_flipped.witnesses[0].auths[0].ml_sig[1000] ^= 0x01;
    let mut slh_flipped = f.s.single.clone();
    slh_flipped.witnesses[0].auths[0].slh_sig[20_000] ^= 0x01;
    let mut mixed_auth = f.multi_auth("alice");
    mixed_auth.slh_sig = f.s.multi_carol_for_alice.slh_sig.clone();
    let mut mixed = vec![mixed_auth, f.multi_auth("bob")];
    mixed.sort_by_key(|a| a.key_index);
    let mixed = f.multi(mixed);
    let vectors = vec![
        vector(
            "single-owner",
            "alice spends a 10 QBQ PAY output: 6 QBQ to carol, 3.9 QBQ back to alice, fee 0.1 QBQ; flag ALL",
            true,
            None,
            &f.domain,
            &f.s.single,
            &single_spent,
        ),
        vector(
            "multisig-2-of-3",
            "alice and bob spend a 5 QBQ output of the 2-of-3 policy {alice, bob, carol} to dave; flag ALL",
            true,
            None,
            &f.domain,
            &multi,
            &multi_spent,
        ),
        vector(
            "single-owner-ml-dsa-signature-altered",
            "the single-owner transaction with byte 1000 of ml_sig flipped; the SLH-DSA signature is still valid",
            false,
            Some("the ML-DSA-87 signature does not verify"),
            &f.domain,
            &ml_flipped,
            &single_spent,
        ),
        vector(
            "single-owner-slh-dsa-signature-altered",
            "the single-owner transaction with byte 20000 of slh_sig flipped; the ML-DSA signature is still valid",
            false,
            Some("the SLH-DSA-SHAKE-256s signature does not verify"),
            &f.domain,
            &slh_flipped,
            &single_spent,
        ),
        vector(
            "single-owner-signed-for-testnet",
            "the single-owner transaction signed under the testnet DOMAIN: both signatures are valid signatures, for another network. M and A below are the devnet values a devnet verifier computes",
            false,
            Some("the signatures bind another DOMAIN"),
            &f.domain,
            &f.s.single_testnet,
            &single_spent,
        ),
        vector(
            "multisig-ml-dsa-of-alice-slh-dsa-of-carol",
            "the 2-of-3 spend where the authorization at alice's index carries alice's valid ML-DSA signature and carol's valid SLH-DSA signature over the same message A",
            false,
            Some("the SLH-DSA signature at alice's index is not by alice's key"),
            &f.domain,
            &mixed,
            &multi_spent,
        ),
    ];
    json!({
        "spec": "consensus-v1",
        "generator": "crates/qubiqoin-core/tests/chain_parts/vectors.rs",
        "description": "Fully signed transactions (PQ-DUAL-v1: ML-DSA-87 and SLH-DSA-SHAKE-256s over the component message A of section 6.3). To verify one: decode 'encoding' (section 5); for every input i take spent[i] = 'spent_output'; check H('Qubiqoin/policy/v1', policy) == the spent output's commitment; for every authorization compute M (section 6.2) with DOMAIN = 'domain' and A = HP('Qubiqoin/auth/v1', M, key_id), check key_id == the policy's key at key_index, and verify ml_sig with ML-DSA-87 (context 'Qubiqoin/pqdual-v1/ml-dsa-87') and slh_sig with SLH-DSA-SHAKE-256s (context 'Qubiqoin/pqdual-v1/slh-dsa-shake-256s'), both over the 32 bytes of A. A vector is valid when every authorization verifies with BOTH signatures. ML-DSA signing is hedged, so regenerating this file gives other ml_sig bytes (and other wtxids) that verify equally. Byte strings are lower-case hex. The keys are test keys with public seeds.",
        "network": "devnet",
        "chain_id": f.chain.params.chain_id,
        "genesis_hash": hex::encode(f.chain.headers[0].hash()),
        "domain": hex::encode(f.domain),
        "testnet_domain": hex::encode(Network::Testnet.params().domain()),
        "ctx_ml_dsa": "Qubiqoin/pqdual-v1/ml-dsa-87",
        "ctx_slh_dsa": "Qubiqoin/pqdual-v1/slh-dsa-shake-256s",
        "wallets": [
            wallet_entry("alice", 1, alice()),
            wallet_entry("bob", 2, bob()),
            wallet_entry("carol", 3, carol()),
            wallet_entry("dave", 4, dave()),
        ],
        "vectors": vectors,
    })
}

/// Verifies the file from its own contents: nothing of the fixture is used.
/// Returns (valid vectors, invalid vectors).
fn verify_file(v: &Value) -> (usize, usize) {
    assert_eq!(v["spec"], "consensus-v1");
    let domain = h32(&v["domain"]);
    assert_eq!(
        domain,
        qubiqoin_core::sighash::domain(v["chain_id"].as_str().unwrap(), &h32(&v["genesis_hash"]))
    );
    // The wallets: seeds regenerate the bundles.
    for w in v["wallets"].as_array().unwrap() {
        let seed: [u8; 128] = hx(&w["seed"]).try_into().unwrap();
        let made = TestWallet::from_seed(&seed);
        assert_eq!(made.bundle.to_bytes().to_vec(), hx(&w["key_bundle"]));
        assert_eq!(made.key_id, h32(&w["key_id"]));
        assert_eq!(made.commitment(), h32(&w["single_owner_commitment"]));
        assert_eq!(
            wallet(w["wallet_index"].as_u64().unwrap() as u32).key_id,
            made.key_id
        );
    }
    let (mut valid, mut invalid) = (0, 0);
    for entry in v["vectors"].as_array().unwrap() {
        let name = entry["name"].as_str().unwrap();
        let bytes = hx(&entry["encoding"]);
        let tx = Transaction::from_bytes(&bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(tx.to_bytes(), bytes, "{name}");
        assert_eq!(tx.txid(), h32(&entry["txid"]), "{name}");
        assert_eq!(tx.wtxid(), h32(&entry["wtxid"]), "{name}");
        assert_eq!(tx.base_bytes(), hx(&entry["base"]), "{name}");
        assert_eq!(bytes.len() as u64, entry["size"].as_u64().unwrap());
        let inputs = entry["inputs"].as_array().unwrap();
        assert_eq!(inputs.len(), tx.inputs.len());
        let spent: Vec<TxOut> = inputs
            .iter()
            .map(|i| TxOut::from_bytes(&hx(&i["spent_output"])).unwrap())
            .collect();
        let cache = SighashCache::new(domain, &tx, &spent).unwrap();
        let mut all_verify = true;
        for (i, ((w, j), out)) in tx.witnesses.iter().zip(inputs).zip(&spent).enumerate() {
            assert_eq!(tx.inputs[i].txid, h32(&j["prev_txid"]));
            assert_eq!(tx.inputs[i].index as u64, j["prev_index"].as_u64().unwrap());
            let policy = Policy::decode(&w.policy).unwrap();
            assert_eq!(policy.commitment(), *out.commitment().unwrap(), "{name}");
            let branch = policy.branch(w.branch).unwrap();
            assert_eq!(w.auths.len(), branch.k as usize, "{name}");
            let auths = j["auths"].as_array().unwrap();
            assert_eq!(auths.len(), w.auths.len());
            for (a, ja) in w.auths.iter().zip(auths) {
                let flag = SighashFlag::from_u8(a.sighash_flag).unwrap();
                let m = cache.message(i, flag, w.branch).unwrap();
                assert_eq!(m, h32(&ja["M"]), "{name}: M");
                let key_id = a.key_id();
                assert_eq!(key_id, branch.keys[a.key_index as usize], "{name}");
                let msg = auth_message(&m, &key_id);
                assert_eq!(msg, h32(&ja["A"]), "{name}: A");
                assert_eq!(&a.ml_sig[..], hx(&ja["ml_sig"]).as_slice());
                assert_eq!(&a.slh_sig[..], hx(&ja["slh_sig"]).as_slice());
                let bundle = KeyBundle::from_bytes(&a.key_bundle[..]).unwrap();
                if !verify_auth(&bundle, &msg, &a.ml_sig[..], &a.slh_sig[..]) {
                    all_verify = false;
                }
            }
        }
        assert_eq!(
            all_verify,
            entry["valid"].as_bool().unwrap(),
            "{name}: signature verification"
        );
        if all_verify {
            valid += 1;
        } else {
            invalid += 1;
            assert!(entry["invalid_because"].is_string());
        }
    }
    (valid, invalid)
}

#[test]
fn i_core_tx_vectors_are_written_and_verify() {
    let f = fixture();
    let p = path();
    let stored: Option<Value> = std::fs::read_to_string(&p)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok());
    let stale = match &stored {
        None => true,
        Some(v) => v["domain"] != hex::encode(f.domain),
    };
    if stale || std::env::var_os("QBQ_REGENERATE_CORE_VECTORS").is_some() {
        let v = generate();
        // Verify before writing, and what was written after.
        assert_eq!(verify_file(&v), (2, 4));
        let mut text = serde_json::to_string_pretty(&v).unwrap();
        text.push('\n');
        std::fs::write(&p, text).unwrap_or_else(|e| panic!("writing {}: {e}", p.display()));
        eprintln!("wrote {}", p.display());
    } else {
        eprintln!("verifying the existing {}", p.display());
    }
    let text = std::fs::read_to_string(&p).unwrap();
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["domain"], hex::encode(f.domain));
    assert_eq!(verify_file(&v), (2, 4), "valid and invalid vectors");
    // The two valid ones are, in addition, accepted in a real block here.
    for name in ["single-owner", "multisig-2-of-3"] {
        let entry = v["vectors"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["name"] == name)
            .unwrap();
        let tx = Transaction::from_bytes(&hx(&entry["encoding"])).unwrap();
        accept(&mut f.chain.clone(), vec![tx]);
    }
    for entry in v["vectors"].as_array().unwrap() {
        if !entry["valid"].as_bool().unwrap() {
            let tx = Transaction::from_bytes(&hx(&entry["encoding"])).unwrap();
            reject(
                &f.chain,
                vec![tx],
                qubiqoin_core::CoreError::Invalid("invalid authorization"),
            );
        }
    }
}
