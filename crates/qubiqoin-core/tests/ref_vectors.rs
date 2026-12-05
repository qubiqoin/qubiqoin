//! Reference vectors: `docs/spec/vectors/ref-*.json`.
//!
//! These files are produced by an independent Python implementation written
//! from the specification alone (`tools/refimpl`). For every file present,
//! this crate must produce identical bytes, hashes and accept/reject
//! decisions. A file that is not present is reported and skipped; a file
//! that is present but has no test here fails
//! `every_reference_file_has_a_test`.

use qubiqoin_core::address::Address;
use qubiqoin_core::consensus::{StateView, TxContext, TxOverlay, Utxo, check_tx, median_time_past};
use qubiqoin_core::difficulty::{self, checked_next_difficulty, next_difficulty};
use qubiqoin_core::emission;
use qubiqoin_core::filter::{self, Filter};
use qubiqoin_core::mmr::{self, MemMmr, MmrNode, MmrProof};
use qubiqoin_core::names::{self, NameRecord};
use qubiqoin_core::params::{LaunchAnchor, Network};
use qubiqoin_core::policy::{Branch, Policy, policy_commitment};
use qubiqoin_core::reward::{self, Account, Payout, RewardView};
use qubiqoin_core::sighash::{self, SighashCache, SighashFlag};
use qubiqoin_core::testutil::MemChain;
use qubiqoin_core::tx::{Auth, NameOp, OutPoint, TX_VERSION, Transaction, TxOut, Witness};
use qubiqoin_core::types::{
    Block, BlockHeader, genesis_block, tx_root, tx_root_from_ids, witness_root,
    witness_root_from_ids,
};
use qubiqoin_core::{CoreError, Hash32};
use qubiqoin_crypto::hash::{sha256, tagged, tagged_parts};
use qubiqoin_crypto::pqdual::KeyBundle;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;

// ---------------------------------------------------------------------------
// Loading
// ---------------------------------------------------------------------------

const KNOWN: &[&str] = &[
    "ref-address.json",
    "ref-block.json",
    "ref-chain.json",
    "ref-difficulty.json",
    "ref-filter.json",
    "ref-genesis.json",
    "ref-hashes.json",
    "ref-header.json",
    "ref-keybundle.json",
    "ref-merkle.json",
    "ref-mmr.json",
    "ref-names.json",
    "ref-policy.json",
    "ref-rewards.json",
    "ref-sighash.json",
    "ref-tx.json",
];

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/spec/vectors")
}

/// The vectors of one file, or `None` (with a note on stderr) if the file
/// does not exist.
fn load(name: &str) -> Option<Vec<Value>> {
    assert!(KNOWN.contains(&name));
    let path = dir().join(name);
    if !path.exists() {
        eprintln!("SKIPPED: {name} is not present");
        return None;
    }
    let text = std::fs::read_to_string(&path).unwrap();
    let v: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
    assert_eq!(v["spec"], "consensus-v1", "{name}");
    let vectors = v["vectors"]
        .as_array()
        .unwrap_or_else(|| panic!("{name}: no vectors"))
        .clone();
    assert!(!vectors.is_empty(), "{name}: empty");
    eprintln!("checking {name}: {} vectors", vectors.len());
    Some(vectors)
}

fn s(v: &Value) -> &str {
    v.as_str()
        .unwrap_or_else(|| panic!("expected a string, got {v}"))
}
fn hx(v: &Value) -> Vec<u8> {
    hex::decode(s(v)).unwrap_or_else(|e| panic!("bad hex {v}: {e}"))
}
fn h32(v: &Value) -> Hash32 {
    hx(v)
        .try_into()
        .unwrap_or_else(|_| panic!("expected 32 bytes: {v}"))
}
fn d64(v: &Value) -> u64 {
    s(v).parse().unwrap_or_else(|e| panic!("bad u64 {v}: {e}"))
}
fn d128(v: &Value) -> u128 {
    s(v).parse().unwrap_or_else(|e| panic!("bad u128 {v}: {e}"))
}
fn num(v: &Value) -> u64 {
    v.as_u64()
        .unwrap_or_else(|| panic!("expected a number, got {v}"))
}
fn arr(v: &Value) -> &Vec<Value> {
    v.as_array()
        .unwrap_or_else(|| panic!("expected an array, got {v}"))
}
fn opt<T>(v: &Value, f: impl Fn(&Value) -> T) -> Option<T> {
    if v.is_null() { None } else { Some(f(v)) }
}
fn label(v: &Value) -> String {
    for k in ["name", "note", "label", "description", "type"] {
        if let Some(t) = v[k].as_str() {
            return t.to_string();
        }
    }
    v.to_string().chars().take(80).collect()
}

#[test]
fn every_reference_file_has_a_test() {
    let mut present = Vec::new();
    for e in std::fs::read_dir(dir()).unwrap() {
        let name = e.unwrap().file_name().to_string_lossy().to_string();
        if name.starts_with("ref-") && name.ends_with(".json") {
            assert!(
                KNOWN.contains(&name.as_str()),
                "{name} is a reference vector file without a test in ref_vectors.rs"
            );
            present.push(name);
        }
    }
    present.sort();
    eprintln!("reference vector files present: {present:?}");
    let missing: Vec<&&str> = KNOWN
        .iter()
        .filter(|k| !present.iter().any(|p| p == **k))
        .collect();
    eprintln!("reference vector files not present: {missing:?}");
}

// ---------------------------------------------------------------------------
// Sections 1.1 and 3.1
// ---------------------------------------------------------------------------

#[test]
fn ref_hashes() {
    let Some(vs) = load("ref-hashes.json") else {
        return;
    };
    for v in &vs {
        let want = h32(&v["digest"]);
        match s(&v["function"]) {
            "H" => assert_eq!(tagged(s(&v["tag"]), &hx(&v["data"])), want, "{}", label(v)),
            "HP" => {
                let parts: Vec<Vec<u8>> = arr(&v["parts"]).iter().map(hx).collect();
                let refs: Vec<&[u8]> = parts.iter().map(Vec::as_slice).collect();
                assert_eq!(tagged_parts(s(&v["tag"]), &refs), want, "{}", label(v));
            }
            "SHA-256" => assert_eq!(sha256(&hx(&v["data"])), want, "{}", label(v)),
            other => panic!("unknown function {other}"),
        }
    }
}

#[test]
fn ref_keybundle() {
    let Some(vs) = load("ref-keybundle.json") else {
        return;
    };
    for v in &vs {
        let enc = hx(&v["encoding"]);
        if v["valid"].as_bool().unwrap() {
            let kb = KeyBundle::from_bytes(&enc).unwrap_or_else(|e| panic!("{}: {e}", label(v)));
            assert_eq!(kb.to_bytes().as_slice(), enc.as_slice());
            assert_eq!(kb.key_id(), h32(&v["key_id"]), "{}", label(v));
            assert_eq!(tagged("Qubiqoin/keybundle/v1", &enc), h32(&v["key_id"]));
            // Inside a transaction: the authorization's key id is the same.
            let a = auth_with_bundle(&enc);
            assert_eq!(a.key_id(), h32(&v["key_id"]));
            let tx = tx_with_auth(a);
            assert_eq!(Transaction::from_bytes(&tx.to_bytes()).unwrap(), tx);
        } else {
            assert!(KeyBundle::from_bytes(&enc).is_err(), "{}", label(v));
            // A bundle of the right length with another profile is also
            // refused inside a transaction.
            if enc.len() == 2657 {
                let tx = tx_with_auth(auth_with_bundle(&enc));
                assert_eq!(
                    Transaction::from_bytes(&tx.to_bytes()),
                    Err(CoreError::Decode("unknown key profile")),
                    "{}",
                    label(v)
                );
                assert_eq!(
                    tx.check_bounds(),
                    Err(CoreError::Invalid("unknown key profile"))
                );
            }
        }
    }
}

fn auth_with_bundle(bundle: &[u8]) -> Auth {
    Auth {
        key_index: 0,
        sighash_flag: 0x01,
        key_bundle: Box::<[u8]>::from(bundle).try_into().unwrap(),
        ml_sig: vec![0u8; 4627].into_boxed_slice().try_into().unwrap(),
        slh_sig: vec![0u8; 29792].into_boxed_slice().try_into().unwrap(),
    }
}

fn tx_with_auth(a: Auth) -> Transaction {
    let policy = Policy::single(a.key_id()).unwrap();
    Transaction {
        version: TX_VERSION,
        inputs: vec![OutPoint {
            txid: [1; 32],
            index: 0,
        }],
        outputs: vec![TxOut::Data { payload: vec![] }],
        witnesses: vec![Witness {
            policy: policy.encode(),
            branch: 0,
            preimage: None,
            auths: vec![a],
        }],
    }
}

// ---------------------------------------------------------------------------
// Section 4
// ---------------------------------------------------------------------------

fn branch_from(v: &Value) -> Branch {
    Branch {
        k: num(&v["k"]) as u8,
        keys: arr(&v["key_ids"]).iter().map(h32).collect(),
        hashlock: opt(&v["hashlock"], h32),
        after_height: opt(&v["after_height"], d64),
        after_time: opt(&v["after_time"], d64),
        older: opt(&v["older"], |x| num(x) as u32),
    }
}

#[test]
fn ref_policy() {
    let Some(vs) = load("ref-policy.json") else {
        return;
    };
    let (mut valid, mut invalid) = (0, 0);
    for v in &vs {
        let enc = hx(&v["encoding"]);
        if v["valid"].as_bool().unwrap() {
            valid += 1;
            let p = Policy::decode(&enc).unwrap_or_else(|e| panic!("{}: {e}", label(v)));
            assert_eq!(p.encode(), enc, "{}", label(v));
            assert_eq!(p.commitment(), h32(&v["commitment"]), "{}", label(v));
            assert_eq!(policy_commitment(&enc), h32(&v["commitment"]));
            assert_eq!(num(&v["size"]) as usize, enc.len());
            assert_eq!(num(&v["version"]), 1);
            // Field by field.
            let branches: Vec<Branch> = arr(&v["branches"]).iter().map(branch_from).collect();
            assert_eq!(p.branches(), branches.as_slice(), "{}", label(v));
            for (b, j) in p.branches().iter().zip(arr(&v["branches"])) {
                assert_eq!(b.flags() as u64, num(&j["flags"]));
                assert_eq!(b.keys.len() as u64, num(&j["n"]));
            }
            // Built from the fields in any order, it is the same policy.
            let mut reversed = branches.clone();
            reversed.reverse();
            assert_eq!(Policy::new(reversed).unwrap(), p, "{}", label(v));
            // The named templates, built with the helper constructors.
            let keys = |i: usize| branches[i].keys.clone();
            let built = match s(&v["template"]) {
                "Single owner" => Some(Policy::single(keys(0)[0]).unwrap()),
                "Multisig" => Some(Policy::multisig(branches[0].k, &keys(0)).unwrap()),
                "Escrow" => {
                    let k = keys(0);
                    Some(Policy::escrow(k[2], k[0], k[1]).unwrap())
                }
                "Timelocked savings" => {
                    Some(match (branches[0].after_height, branches[0].after_time) {
                        (Some(h), None) => {
                            Policy::timelock_height(branches[0].k, &keys(0), h).unwrap()
                        }
                        (None, Some(t)) => {
                            Policy::timelock_time(branches[0].k, &keys(0), t).unwrap()
                        }
                        other => panic!("{}: {other:?}", label(v)),
                    })
                }
                "Inheritance" => {
                    let (owner, heir) =
                        if branches[0].older.is_none() && branches[0].after_height.is_none() {
                            (&branches[0], &branches[1])
                        } else {
                            (&branches[1], &branches[0])
                        };
                    let inh = match (heir.older, heir.after_height) {
                        (Some(o), None) => {
                            Policy::inheritance(owner.keys[0], heir.keys[0], o).unwrap()
                        }
                        (None, Some(h)) => {
                            Policy::inheritance_at_height(owner.keys[0], heir.keys[0], h).unwrap()
                        }
                        other => panic!("{}: {other:?}", label(v)),
                    };
                    assert_eq!(inh.policy.branch(inh.owner_branch), Some(owner));
                    assert_eq!(inh.policy.branch(inh.heir_branch), Some(heir));
                    Some(inh.policy)
                }
                "HTLC" => {
                    let (claim, refund) = if branches[0].hashlock.is_some() {
                        (&branches[0], &branches[1])
                    } else {
                        (&branches[1], &branches[0])
                    };
                    let h = Policy::htlc(
                        claim.keys[0],
                        refund.keys[0],
                        claim.hashlock.unwrap(),
                        refund.after_height.unwrap(),
                    )
                    .unwrap();
                    assert_eq!(h.policy.branch(h.claim_branch), Some(claim));
                    assert_eq!(h.policy.branch(h.refund_branch), Some(refund));
                    Some(h.policy)
                }
                _ => None,
            };
            if let Some(b) = built {
                assert_eq!(b.encode(), enc, "{} via its template constructor", label(v));
            }
        } else {
            invalid += 1;
            match Policy::decode(&enc) {
                Err(CoreError::Decode(_)) => {}
                other => panic!(
                    "{} ({}): expected a decode error, got {other:?}",
                    label(v),
                    s(&v["reason"])
                ),
            }
        }
    }
    assert!(
        valid >= 10 && invalid >= 20,
        "{valid} valid, {invalid} invalid"
    );
}

// ---------------------------------------------------------------------------
// Section 5
// ---------------------------------------------------------------------------

fn output_from(v: &Value) -> TxOut {
    let out = match num(&v["kind"]) {
        0 => TxOut::Pay {
            value: d64(&v["value"]),
            commitment: h32(&v["commitment"]),
        },
        1 => TxOut::Data {
            payload: hx(&v["payload"]),
        },
        2 => TxOut::NameCommit {
            value: d64(&v["value"]),
            commitment: h32(&v["commitment"]),
            commit_hash: h32(&v["commit_hash"]),
        },
        3 => TxOut::Name {
            value: d64(&v["value"]),
            commitment: h32(&v["commitment"]),
            op: match num(&v["op"]) {
                0 => NameOp::Register {
                    salt: h32(&v["salt"]),
                },
                1 => NameOp::Update,
                2 => NameOp::Renew,
                other => panic!("op {other}"),
            },
            name: hx(&v["name"]),
            target: h32(&v["target"]),
        },
        other => panic!("kind {other}"),
    };
    // The vector's own encoding of the output.
    assert_eq!(out.to_bytes(), hx(&v["encoding"]), "output {v}");
    assert_eq!(TxOut::from_bytes(&hx(&v["encoding"])).unwrap(), out);
    out
}

fn inputs_from(v: &Value) -> Vec<OutPoint> {
    arr(v)
        .iter()
        .map(|i| OutPoint {
            txid: h32(&i["prev_txid"]),
            index: num(&i["prev_index"]) as u32,
        })
        .collect()
}

/// Decodes a transaction Base (no witnesses) with the public pieces of the
/// codec: `version || n_in || TxIn[n_in] || n_out || TxOut[n_out]`.
fn parse_base(base: &[u8]) -> qubiqoin_core::Result<Transaction> {
    let mut r = qubiqoin_core::codec::Reader::new(base);
    let version = r.u16()?;
    let n_in = r.u16()?;
    let mut inputs = Vec::new();
    for _ in 0..n_in {
        inputs.push(OutPoint::decode(&mut r)?);
    }
    let n_out = r.u16()?;
    let mut outputs = Vec::new();
    for _ in 0..n_out {
        outputs.push(TxOut::decode(&mut r)?);
    }
    r.finish()?;
    Ok(Transaction {
        version,
        inputs,
        outputs,
        witnesses: vec![],
    })
}

#[test]
fn ref_tx() {
    let Some(vs) = load("ref-tx.json") else {
        return;
    };
    let (mut valid, mut invalid) = (0, 0);
    for v in &vs {
        let enc = hx(&v["encoding"]);
        assert_eq!(num(&v["size"]) as usize, enc.len());
        if v["valid"].as_bool().unwrap() {
            valid += 1;
            let tx = Transaction::from_bytes(&enc).unwrap_or_else(|e| panic!("{}: {e}", label(v)));
            assert_eq!(tx.to_bytes(), enc, "{}", label(v));
            tx.check_bounds().unwrap();
            assert_eq!(tx.txid(), h32(&v["txid"]), "{}", label(v));
            assert_eq!(tx.wtxid(), h32(&v["wtxid"]), "{}", label(v));
            assert_eq!(tx.base_bytes(), hx(&v["base"]), "{}", label(v));
            let ids = tx.ids();
            assert_eq!(
                (ids.txid, ids.wtxid, ids.size),
                (tx.txid(), tx.wtxid(), enc.len())
            );
            // Field by field.
            assert_eq!(tx.version as u64, num(&v["version"]));
            assert_eq!(tx.inputs, inputs_from(&v["inputs"]));
            let outputs: Vec<TxOut> = arr(&v["outputs"]).iter().map(output_from).collect();
            assert_eq!(tx.outputs, outputs, "{}", label(v));
            assert_eq!(tx.witnesses.len(), arr(&v["witnesses"]).len());
            for (w, j) in tx.witnesses.iter().zip(arr(&v["witnesses"])) {
                assert_eq!(w.policy, hx(&j["policy"]));
                assert_eq!(w.branch as u64, num(&j["branch"]));
                assert_eq!(w.preimage, opt(&j["preimage"], h32));
                assert_eq!(w.auths.len() as u64, num(&j["n_auth"]));
                for (a, ja) in w.auths.iter().zip(arr(&j["auths"])) {
                    assert_eq!(a.key_index as u64, num(&ja["key_index"]));
                    assert_eq!(a.sighash_flag as u64, num(&ja["sighash_flag"]));
                    assert_eq!(a.key_id(), h32(&ja["key_id"]));
                }
            }
            // The Base alone parses to the same inputs and outputs.
            let base = parse_base(&hx(&v["base"])).unwrap();
            assert_eq!(
                (base.inputs, base.outputs),
                (tx.inputs.clone(), tx.outputs.clone())
            );
            // A trailing byte or a missing byte is never accepted.
            let mut long = enc.clone();
            long.push(0);
            assert!(Transaction::from_bytes(&long).is_err());
            assert!(Transaction::from_bytes(&enc[..enc.len() - 1]).is_err());
        } else {
            invalid += 1;
            match Transaction::from_bytes(&enc) {
                Err(CoreError::Decode(_)) => {}
                other => panic!(
                    "{} ({}): expected a decode error, got {:?}",
                    label(v),
                    s(&v["reason"]),
                    other.map(|t| t.txid())
                ),
            }
        }
    }
    assert!(
        valid >= 8 && invalid >= 30,
        "{valid} valid, {invalid} invalid"
    );
}

// ---------------------------------------------------------------------------
// Section 6
// ---------------------------------------------------------------------------

#[test]
fn ref_sighash() {
    let Some(vs) = load("ref-sighash.json") else {
        return;
    };
    let mut cases = 0;
    for v in &vs {
        let domain = sighash::domain(s(&v["chain_id"]), &h32(&v["genesis_hash"]));
        assert_eq!(domain, h32(&v["domain"]), "{}", label(v));
        let tx = Transaction {
            version: num(&v["version"]) as u16,
            inputs: inputs_from(&v["inputs"]),
            outputs: arr(&v["outputs"]).iter().map(output_from).collect(),
            witnesses: vec![],
        };
        assert_eq!(tx.base_bytes(), hx(&v["base"]), "{}", label(v));
        assert_eq!(tx.txid(), h32(&v["txid"]), "{}", label(v));
        let spent: Vec<TxOut> = arr(&v["spent"]).iter().map(output_from).collect();
        let cache = SighashCache::new(domain, &tx, &spent).unwrap();
        for c in arr(&v["cases"]) {
            cases += 1;
            let i = num(&c["input_index"]) as usize;
            let flag = SighashFlag::from_u8(num(&c["sighash_flag"]) as u8)
                .unwrap_or_else(|| panic!("flag {}", c["sighash_flag"]));
            let branch = num(&c["branch"]) as u8;
            let key_id = h32(&c["key_id"]);
            let what = format!("{} input {i} flag {}", label(v), s(&c["flag_name"]));
            if c["valid"].as_bool().unwrap() {
                assert_eq!(
                    cache.preimage(i, flag, branch).unwrap(),
                    hx(&c["P"]),
                    "{what}"
                );
                let m = cache.message(i, flag, branch).unwrap();
                assert_eq!(m, h32(&c["M"]), "{what}");
                assert_eq!(
                    cache.auth_message(i, flag, branch, &key_id).unwrap(),
                    h32(&c["A"]),
                    "{what}"
                );
                assert_eq!(sighash::auth_message(&m, &key_id), h32(&c["A"]));
            } else {
                assert!(cache.message(i, flag, branch).is_err(), "{what}");
                assert!(
                    cache.auth_message(i, flag, branch, &key_id).is_err(),
                    "{what}"
                );
            }
        }
    }
    assert!(cases >= 30, "{cases} cases");
}

// ---------------------------------------------------------------------------
// Section 7
// ---------------------------------------------------------------------------

fn network_of_hrp(hrp: &str) -> Network {
    Network::ALL
        .into_iter()
        .find(|n| n.params().address_hrp == hrp)
        .unwrap_or_else(|| panic!("hrp {hrp}"))
}

#[test]
fn ref_address() {
    let Some(vs) = load("ref-address.json") else {
        return;
    };
    for v in &vs {
        let addr = s(&v["address"]);
        if v["valid"].as_bool().unwrap() {
            let net = Network::parse(s(&v["network"])).unwrap();
            assert_eq!(net.params().address_hrp, s(&v["hrp"]));
            let a = Address::decode(addr).unwrap_or_else(|e| panic!("{addr}: {e}"));
            assert_eq!(a.network, net, "{addr}");
            assert_eq!(a.commitment, h32(&v["commitment"]), "{addr}");
            assert_eq!(Address::decode_for(net, addr).unwrap(), a);
            let encoded = Address::new(net, h32(&v["commitment"])).encode();
            if v["canonical"].as_bool().unwrap() {
                assert_eq!(encoded, addr);
            } else {
                assert_ne!(encoded, addr);
                assert_eq!(encoded, addr.to_ascii_lowercase());
            }
        } else {
            let net = network_of_hrp(s(&v["expected_hrp"]));
            assert!(
                Address::decode_for(net, addr).is_err(),
                "{addr:?} ({}) must be rejected",
                s(&v["reason"])
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Section 8
// ---------------------------------------------------------------------------

fn header_fields(v: &Value) -> BlockHeader {
    BlockHeader {
        version: num(&v["version"]) as u32,
        height: d64(&v["height"]),
        prev: h32(&v["prev"]),
        mmr_root: h32(&v["mmr_root"]),
        tx_root: h32(&v["tx_root"]),
        witness_root: h32(&v["witness_root"]),
        share_root: h32(&v["share_root"]),
        filter_hash: h32(&v["filter_hash"]),
        payout_digest: h32(&v["payout_digest"]),
        miner: h32(&v["miner"]),
        timestamp: d64(&v["timestamp"]),
        difficulty: d128(&v["difficulty"]),
        nonce: d64(&v["nonce"]),
    }
}

#[test]
fn ref_header() {
    let Some(vs) = load("ref-header.json") else {
        return;
    };
    for v in &vs {
        let enc = hx(&v["encoding"]);
        if v["valid"].as_bool().unwrap() {
            let h = BlockHeader::from_bytes(&enc).unwrap_or_else(|e| panic!("{}: {e}", label(v)));
            assert_eq!(enc.len(), 300);
            assert_eq!(h.to_bytes(), enc, "{}", label(v));
            assert_eq!(h, header_fields(v), "{}", label(v));
            assert!(h.version_is_valid());
            assert_eq!(h.pow_hash(), h32(&v["pow_hash"]), "{}", label(v));
            assert_eq!(h.hash(), h32(&v["block_hash"]), "{}", label(v));
        } else {
            match BlockHeader::from_bytes(&enc) {
                Err(CoreError::Decode(_)) => {}
                other => panic!("{} ({}): {other:?}", label(v), s(&v["reason"])),
            }
        }
    }
}

#[test]
fn ref_block() {
    let Some(vs) = load("ref-block.json") else {
        return;
    };
    for v in &vs {
        let enc = hx(&v["encoding"]);
        assert_eq!(num(&v["size"]) as usize, enc.len());
        if v["valid"].as_bool().unwrap() {
            let b = Block::from_bytes(&enc).unwrap_or_else(|e| panic!("{}: {e}", label(v)));
            assert_eq!(b.to_bytes(), enc, "{}", label(v));
            assert_eq!(b.encoded_len(), enc.len());
            assert_eq!(b.header.to_bytes(), hx(&v["header"]));
            assert_eq!(b.hash(), h32(&v["block_hash"]), "{}", label(v));
            assert_eq!(b.shares.len() as u64, num(&v["n_shares"]));
            let share_hashes: Vec<Hash32> = b.shares.iter().map(|x| x.hash()).collect();
            let want: Vec<Hash32> = arr(&v["share_block_hashes"]).iter().map(h32).collect();
            assert_eq!(share_hashes, want, "{}", label(v));
            assert_eq!(b.txs.len() as u64, num(&v["n_txs"]));
            let txids: Vec<Hash32> = b.txs.iter().map(|t| t.txid()).collect();
            let wtxids: Vec<Hash32> = b.txs.iter().map(|t| t.wtxid()).collect();
            let sizes: Vec<u64> = b.txs.iter().map(|t| t.size() as u64).collect();
            assert_eq!(txids, arr(&v["txids"]).iter().map(h32).collect::<Vec<_>>());
            assert_eq!(
                wtxids,
                arr(&v["wtxids"]).iter().map(h32).collect::<Vec<_>>()
            );
            assert_eq!(
                sizes,
                arr(&v["tx_sizes"]).iter().map(num).collect::<Vec<_>>()
            );
            assert_eq!(tx_root(&b.txs), h32(&v["tx_root"]), "{}", label(v));
            assert_eq!(
                witness_root(&b.txs),
                h32(&v["witness_root"]),
                "{}",
                label(v)
            );
            assert_eq!(
                reward::share_root(&b.shares),
                h32(&v["share_root"]),
                "{}",
                label(v)
            );
            // The header commits to this body.
            assert_eq!(
                (b.header.tx_root, b.header.witness_root, b.header.share_root),
                (
                    h32(&v["tx_root"]),
                    h32(&v["witness_root"]),
                    h32(&v["share_root"])
                )
            );
            qubiqoin_core::consensus::check_body_commitments(&b).unwrap();
        } else {
            match Block::from_bytes(&enc) {
                Err(CoreError::Decode(_)) => {}
                other => panic!(
                    "{} ({}): expected a decode error, got {:?}",
                    label(v),
                    s(&v["reason"]),
                    other.map(|b| b.hash())
                ),
            }
        }
    }
}

#[test]
fn ref_merkle() {
    let Some(vs) = load("ref-merkle.json") else {
        return;
    };
    for v in &vs {
        match s(&v["type"]) {
            "tx_root" => {
                let leaves: Vec<Hash32> = arr(&v["leaves"]).iter().map(h32).collect();
                assert_eq!(leaves.len() as u64, num(&v["leaf_count"]));
                assert_eq!(s(&v["tag"]), "Qubiqoin/txroot");
                assert_eq!(
                    tx_root_from_ids(&leaves),
                    h32(&v["root"]),
                    "{} leaves",
                    leaves.len()
                );
            }
            "witness_root" => {
                let leaves: Vec<Hash32> = arr(&v["leaves"]).iter().map(h32).collect();
                assert_eq!(s(&v["tag"]), "Qubiqoin/witnessroot");
                assert_eq!(
                    witness_root_from_ids(&leaves),
                    h32(&v["root"]),
                    "{} leaves",
                    leaves.len()
                );
            }
            "share_root" => {
                let headers: Vec<BlockHeader> = arr(&v["share_headers"])
                    .iter()
                    .map(|h| BlockHeader::from_bytes(&hx(h)).unwrap())
                    .collect();
                assert_eq!(headers.len() as u64, num(&v["n_shares"]));
                let hashes: Vec<Hash32> = headers.iter().map(|h| h.hash()).collect();
                assert_eq!(
                    hashes,
                    arr(&v["share_block_hashes"])
                        .iter()
                        .map(h32)
                        .collect::<Vec<_>>()
                );
                assert_eq!(reward::share_root(&headers), h32(&v["root"]));
            }
            "payout_digest" => {
                let payouts = payouts_from(&v["payouts"]);
                assert_eq!(payouts.len() as u64, num(&v["n"]));
                assert_eq!(reward::payout_digest(&payouts), h32(&v["digest"]));
            }
            "filter_hash" => {
                assert_eq!(filter::filter_hash(&hx(&v["filter"])), h32(&v["hash"]));
            }
            other => panic!("unknown merkle vector type {other}"),
        }
    }
}

fn payouts_from(v: &Value) -> Vec<Payout> {
    arr(v)
        .iter()
        .map(|p| Payout {
            owner: h32(&p["owner"]),
            value: d64(&p["value"]),
        })
        .collect()
}

#[test]
fn ref_mmr() {
    let Some(vs) = load("ref-mmr.json") else {
        return;
    };
    // The longest block list, to build proofs from.
    let mut longest: Vec<(Hash32, u128)> = Vec::new();
    for v in vs.iter().filter(|v| v["type"] == "root") {
        let blocks: Vec<(Hash32, u128)> = arr(&v["blocks"])
            .iter()
            .map(|b| (h32(&b["block_hash"]), d128(&b["difficulty"])))
            .collect();
        assert_eq!(blocks.len() as u64, num(&v["leaves"]));
        let mut m = MemMmr::default();
        let mut total: u128 = 0;
        for (h, d) in &blocks {
            m.push(MmrNode::leaf(h, *d));
            total = total.saturating_add(*d);
        }
        assert_eq!(
            m.root(),
            h32(&v["root"]),
            "{} leaves ({})",
            blocks.len(),
            label(v)
        );
        assert_eq!(total, d128(&v["total_work"]));
        let peaks: Vec<Vec<u8>> = mmr::peaks(m.leaves)
            .iter()
            .map(|(pos, _, _)| m.nodes[*pos as usize].to_bytes().to_vec())
            .collect();
        assert_eq!(peaks, arr(&v["peaks"]).iter().map(hx).collect::<Vec<_>>());
        let peak_nodes: Vec<MmrNode> = peaks
            .iter()
            .map(|p| MmrNode::from_bytes(p).unwrap())
            .collect();
        assert_eq!(mmr::root_from_peaks(&peak_nodes, m.leaves), h32(&v["root"]));
        if v["note"].is_null() && blocks.len() > longest.len() {
            longest = blocks;
        }
    }
    let mut proofs = 0;
    for v in vs.iter().filter(|v| v["type"] == "proof") {
        proofs += 1;
        let node = |x: &Value| MmrNode::from_bytes(&hx(x)).unwrap();
        let leaf = MmrNode::leaf(&h32(&v["block_hash"]), d128(&v["difficulty"]));
        assert_eq!(leaf.to_bytes().to_vec(), hx(&v["leaf_node"]));
        let proof = MmrProof {
            leaves: num(&v["leaves"]),
            leaf_index: num(&v["leaf_index"]),
            siblings: arr(&v["siblings"]).iter().map(node).collect(),
            peaks: arr(&v["peaks"]).iter().map(node).collect(),
            peak_index: num(&v["peak_index"]) as u32,
        };
        let root = h32(&v["root"]);
        assert!(
            mmr::verify(&root, &leaf, &proof),
            "{} of {}",
            proof.leaf_index,
            proof.leaves
        );
        // The same proof, produced here from the blocks of the root vectors.
        if proof.leaves as usize <= longest.len()
            && longest[proof.leaf_index as usize].0 == h32(&v["block_hash"])
        {
            let mut m = MemMmr::default();
            for (h, d) in &longest[..proof.leaves as usize] {
                m.push(MmrNode::leaf(h, *d));
            }
            assert_eq!(m.root(), root);
            assert_eq!(mmr::prove(&m, m.leaves, proof.leaf_index).unwrap(), proof);
        }
        // Any change breaks it.
        let mut wrong = leaf;
        wrong.work += 1;
        assert!(!mmr::verify(&root, &wrong, &proof));
        let mut bad = proof.clone();
        bad.leaf_index ^= 1;
        assert!(!mmr::verify(&root, &leaf, &bad) || proof.leaves == 1);
    }
    assert!(proofs >= 3, "{proofs} proofs");
}

#[test]
fn ref_difficulty() {
    let Some(vs) = load("ref-difficulty.json") else {
        return;
    };
    let (mut next, mut chains, mut stamps, mut research) = (0, 0, 0, 0);
    for v in &vs {
        let what = label(v);
        research += usize::from(what.starts_with("research: "));
        match v["kind"].as_str().unwrap() {
            "next" => {
                next += 1;
                let history: Vec<(u64, u128)> = arr(&v["history"])
                    .iter()
                    .map(|e| (d64(&e[0]), d128(&e[1])))
                    .collect();
                assert_eq!(history.len() as u64, num(&v["history_len"]));
                let initial = d128(&v["initial"]);
                assert_eq!(difficulty::floor(initial), d128(&v["floor"]), "{what}");
                if v["next"] == "invalid" {
                    assert_eq!(checked_next_difficulty(&history, initial), None, "{what}");
                    assert!(next_difficulty(&history, initial) >= 1, "{what}");
                } else {
                    let want = d128(&v["next"]);
                    assert_eq!(next_difficulty(&history, initial), want, "{what}");
                    assert_eq!(
                        checked_next_difficulty(&history, initial),
                        Some(want),
                        "{what}"
                    );
                }
            }
            "chain" => {
                chains += 1;
                let initial = d128(&v["initial"]);
                let mut history = vec![(d64(&v["genesis_timestamp"]), initial)];
                for (t, d) in arr(&v["timestamps"]).iter().zip(arr(&v["difficulties"])) {
                    let got = checked_next_difficulty(&history, initial);
                    assert_eq!(got, Some(d128(d)), "{what}: block {}", history.len());
                    history.push((d64(t), d128(d)));
                }
                assert_eq!(arr(&v["timestamps"]).len(), arr(&v["difficulties"]).len());
                assert_eq!(
                    checked_next_difficulty(&history, initial),
                    Some(d128(&v["next"])),
                    "{what}: next"
                );
            }
            "timestamp" => {
                stamps += 1;
                let history: Vec<(u64, u128)> =
                    arr(&v["timestamps"]).iter().map(|t| (d64(t), 1)).collect();
                let mtp = median_time_past(&history);
                let parent = history.last().unwrap().0;
                let lowest = mtp.checked_add(1).unwrap().max(parent);
                assert_eq!(lowest, d64(&v["min_valid"]), "{what}");
                for c in arr(&v["checks"]) {
                    let t = d64(&c["timestamp"]);
                    // Rules 2 and 2a of section 8.2.
                    let valid = t > mtp && t >= parent;
                    assert_eq!(valid, c["valid"].as_bool().unwrap(), "{what}: {t}");
                }
            }
            k => panic!("unknown kind {k}"),
        }
    }
    // The proposal-A vectors of docs/research/difficulty-adjustment-vectors.json:
    // 89 histories, 4 chains, 9 timestamp cases.
    assert_eq!(research, 102);
    assert!(next >= 120 && chains >= 4 && stamps >= 9);
}

// ---------------------------------------------------------------------------
// Section 13
// ---------------------------------------------------------------------------

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

#[test]
fn ref_genesis() {
    let Some(vs) = load("ref-genesis.json") else {
        return;
    };
    for v in &vs {
        let net = Network::parse(s(&v["network"])).unwrap();
        let mut p = net.params();
        // The parameters of specification section 2 are this crate's own.
        assert_eq!(p.chain_id, s(&v["chain_id"]), "{}", label(v));
        assert_eq!(net.id() as u64, num(&v["network_id"]));
        assert_eq!(p.pow_name, s(&v["pow_parameters"]));
        let jp = &v["params"];
        assert_eq!(p.reward_maturity, d64(&jp["maturity"]));
        assert_eq!(p.payout_interval, d64(&jp["payout_interval"]));
        assert_eq!(p.qid_open_height, d64(&jp["qid_open_height"]));
        assert_eq!(p.qid_commit_min, d64(&jp["commit_min"]));
        assert_eq!(p.qid_commit_max, d64(&jp["commit_max"]));
        assert_eq!(p.qid_period, d64(&jp["period"]));
        assert_eq!(p.qid_grace, d64(&jp["grace"]));
        // The message is this crate's own too.
        let message = String::from_utf8(hx(&v["message"])).unwrap();
        assert_eq!(message, s(&v["message_text"]));
        assert_eq!(p.genesis_message, message, "{}", label(v));
        // What is not frozen comes from the vector: anchor, time, difficulty.
        let builtin = (p.genesis_time, p.initial_difficulty, p.launch_anchor);
        p.genesis_time = d64(&v["genesis_time"]);
        p.initial_difficulty = d128(&v["initial_difficulty"]);
        p.launch_anchor =
            opt(&v["anchor_bitcoin_height"], d64).map(|bitcoin_height| LaunchAnchor {
                bitcoin_height,
                bitcoin_hash: leak(s(&v["anchor_bitcoin_block_hash_hex"]).to_string()),
            });
        assert_eq!(p.anchor_bytes(), hx(&v["anchor"]), "{}", label(v));
        let parts: Vec<Vec<u8>> = arr(&v["parts"]).iter().map(hx).collect();
        assert_eq!(parts.len(), 38);
        for (i, (mine, theirs)) in p.genesis_parts().iter().zip(&parts).enumerate() {
            assert_eq!(
                mine,
                theirs,
                "{}: part {i} ({})",
                label(v),
                v["part_labels"][i]
            );
        }
        assert_eq!(p.genesis_parts().len(), parts.len());
        assert_eq!(p.genesis_prev(), h32(&v["genesis_prev"]), "{}", label(v));
        let g = genesis_block(&p);
        assert_eq!(
            g.header,
            header_fields(&v["genesis_header_fields"]),
            "{}",
            label(v)
        );
        assert_eq!(
            g.header.to_bytes(),
            hx(&v["genesis_header"]),
            "{}",
            label(v)
        );
        assert_eq!(g.hash(), h32(&v["genesis_block_hash"]), "{}", label(v));
        assert_eq!(p.genesis_hash(), h32(&v["chain_seed"]));
        assert_eq!(p.domain(), h32(&v["domain"]), "{}", label(v));
        assert!(g.shares.is_empty() && g.txs.is_empty());
        // Where the vector uses the values this crate ships, the built-in
        // network must be exactly this genesis.
        if builtin == (p.genesis_time, p.initial_difficulty, p.launch_anchor) {
            eprintln!("  {}: built-in parameters give this genesis", label(v));
            assert_eq!(net.params().genesis_hash(), h32(&v["genesis_block_hash"]));
            assert_eq!(net.params().domain(), h32(&v["domain"]));
        } else {
            eprintln!("  {}: placeholder time, difficulty or anchor", label(v));
            assert!(v["placeholder"].as_bool().unwrap_or(false) || net == Network::Mainnet);
        }
    }
}

// ---------------------------------------------------------------------------
// Section 9
// ---------------------------------------------------------------------------

/// Label, policy bytes and bundle bytes of every synthetic key bundle of
/// `ref-keybundle.json`, by the commitment of its single-owner policy.
/// (label, single-owner policy bytes, key bundle bytes).
type SyntheticOwner = (String, Vec<u8>, Vec<u8>);

fn synthetic_owners() -> Option<BTreeMap<Hash32, SyntheticOwner>> {
    let vs = load("ref-keybundle.json")?;
    let mut m = BTreeMap::new();
    for v in vs.iter().filter(|v| v["valid"].as_bool().unwrap()) {
        let policy = Policy::single(h32(&v["key_id"])).unwrap();
        m.insert(
            policy.commitment(),
            (
                s(&v["label"]).to_string(),
                policy.encode(),
                hx(&v["encoding"]),
            ),
        );
    }
    Some(m)
}

fn utxo_from(v: &Value) -> (OutPoint, Utxo) {
    (
        OutPoint {
            txid: h32(&v["txid"]),
            index: num(&v["index"]) as u32,
        },
        Utxo {
            output: TxOut::from_bytes(&hx(&v["output"])).unwrap(),
            height: d64(&v["created_height"]),
            reward: v["is_reward"].as_bool().unwrap_or(false),
        },
    )
}

/// The errors of this crate that correspond to a rejection code of the
/// reference implementation.
fn allowed_errors(reason: &str) -> Vec<CoreError> {
    let inv = |m| CoreError::Invalid(m);
    match reason {
        "register-before-open-height" => vec![inv("name registration is not open yet")],
        "register-no-matching-commit" => {
            vec![inv("registration without a matching name commitment")]
        }
        "register-name-live" => vec![inv("name is already registered")],
        "register-commit-too-young" => vec![inv("name commitment is too young")],
        "register-commit-too-old" => vec![inv("name commitment is too old")],
        "fee-below-name-fee" => vec![inv("fee below the name fee")],
        "name-record-spent-without-name-output" => {
            vec![inv("live name record spent without a NAME output for it")]
        }
        "name-multiple-outputs" => vec![inv("more than one NAME output")],
        "name-op-without-record" => vec![
            inv("name update without spending the name's record"),
            inv("name renewal without spending the name's record"),
        ],
        // After the grace period the record is no longer live; this crate
        // then reports that the operation has no record to act on.
        "update-record-not-active" => vec![
            inv("name update after expiry"),
            inv("name update without spending the name's record"),
        ],
        "renew-record-not-live" => vec![inv("name renewal without spending the name's record")],
        "renew-exceeds-cap" => vec![inv("name renewal beyond the cap")],
        "input-missing" => vec![CoreError::MissingInput],
        other => panic!("rejection code {other} has no mapping in this test"),
    }
}

#[test]
fn ref_names() {
    let Some(vs) = load("ref-names.json") else {
        return;
    };
    let mut scenarios = 0;
    for v in &vs {
        match s(&v["type"]) {
            "syntax" => {
                let name = hx(&v["name"]);
                assert_eq!(name.len() as u64, num(&v["length"]));
                assert_eq!(
                    names::is_valid_name(&name),
                    v["valid"].as_bool().unwrap(),
                    "{:?} ({})",
                    v["name_text"],
                    v["reason"]
                );
                // A NAME output with this name decodes exactly when the name is valid.
                if name.len() <= 255 {
                    let out = TxOut::Name {
                        value: 1,
                        commitment: [0; 32],
                        op: NameOp::Update,
                        name: name.clone(),
                        target: [0; 32],
                    };
                    assert_eq!(
                        TxOut::from_bytes(&out.to_bytes()).is_ok(),
                        v["valid"].as_bool().unwrap(),
                        "{:?}",
                        v["name_text"]
                    );
                }
                assert_eq!(
                    qubiqoin_core::address::qid_display(&name).is_ok(),
                    v["valid"].as_bool().unwrap()
                );
            }
            "commit_hash" => {
                assert_eq!(
                    names::registration_commit_hash(
                        &hx(&v["name"]),
                        &h32(&v["salt"]),
                        &h32(&v["owner"]),
                        &h32(&v["target"]),
                        &h32(&v["committer"])
                    ),
                    h32(&v["commit_hash"]),
                    "{}",
                    v["name_text"]
                );
            }
            "filter_name_element" => {
                assert_eq!(filter::name_element(&hx(&v["name"])), h32(&v["element"]));
            }
            "fee" => {
                let len = num(&v["name_length"]) as usize;
                let op = match num(&v["op"]) {
                    0 => NameOp::Register { salt: [0; 32] },
                    1 => NameOp::Update,
                    2 => NameOp::Renew,
                    other => panic!("op {other}"),
                };
                let tx = Transaction {
                    version: TX_VERSION,
                    inputs: vec![],
                    outputs: vec![
                        TxOut::Pay {
                            value: 1,
                            commitment: [0; 32],
                        },
                        TxOut::Name {
                            value: 1,
                            commitment: [0; 32],
                            op,
                            name: vec![b'a'; len],
                            target: [0; 32],
                        },
                    ],
                    witnesses: vec![],
                };
                assert_eq!(
                    names::name_fee(&tx),
                    d64(&v["name_fee"]),
                    "length {len} op {}",
                    v["op"]
                );
                if !matches!(op, NameOp::Update) {
                    assert_eq!(names::name_fee_for_len(len), d64(&v["name_fee"]));
                }
            }
            "scenario" => {
                scenarios += 1;
                name_scenario(v);
            }
            other => panic!("unknown names vector type {other}"),
        }
    }
    assert_eq!(scenarios, 1);
}

/// Replays the scripted Q-ID sequence through `check_tx` (every check but
/// signature verification): each input gets the single-owner witness of the
/// synthetic owner of the output it spends, with opaque signature bytes.
fn name_scenario(v: &Value) {
    let Some(owners) = synthetic_owners() else {
        eprintln!("SKIPPED: the name scenario needs ref-keybundle.json");
        return;
    };
    let mut chain = MemChain::new(Network::parse(s(&v["network"])).unwrap());
    let jp = &v["params"];
    assert_eq!(chain.params.qid_open_height, d64(&jp["qid_open_height"]));
    assert_eq!(chain.params.qid_commit_min, d64(&jp["commit_min"]));
    assert_eq!(chain.params.qid_commit_max, d64(&jp["commit_max"]));
    assert_eq!(chain.params.qid_period, d64(&jp["period"]));
    assert_eq!(chain.params.qid_grace, d64(&jp["grace"]));
    for u in arr(&v["initial_utxo"]) {
        let (o, utxo) = utxo_from(u);
        chain.utxos.insert(o, utxo);
    }
    let fallback = owners.values().next().unwrap().clone();
    let witness_for = |commitment: Option<Hash32>| {
        let (_, policy, bundle) = commitment
            .and_then(|c| owners.get(&c).cloned())
            .unwrap_or_else(|| fallback.clone());
        Witness {
            policy,
            branch: 0,
            preimage: None,
            auths: vec![auth_with_bundle(&bundle)],
        }
    };
    let (mut accepted, mut rejected) = (0, 0);
    for step in arr(&v["steps"]) {
        let what = format!("step {} ({})", step["step"], s(&step["description"]));
        let height = d64(&step["height"]);
        let expect_accept = match s(&step["expect"]) {
            "accept" => true,
            "reject" => false,
            other => panic!("{what}: expect {other}"),
        };
        let base = hx(&step["base"]);
        assert_eq!(
            tagged("Qubiqoin/txid/v1", &base),
            h32(&step["txid"]),
            "{what}"
        );
        let mut tx = match parse_base(&base) {
            Ok(tx) => tx,
            Err(e) => {
                assert!(!expect_accept, "{what}: Base does not decode: {e}");
                rejected += 1;
                continue;
            }
        };
        // The outputs each input refers to, as the vector lists them.
        for (input, sp) in tx.inputs.iter().zip(arr(&step["spends"])) {
            assert_eq!(input.txid, h32(&sp["txid"]), "{what}");
            assert_eq!(input.index as u64, num(&sp["index"]), "{what}");
            let have = chain.utxos.get(input);
            match opt(&sp["output"], hx) {
                Some(bytes) => {
                    let u = have.unwrap_or_else(|| panic!("{what}: input not in the state"));
                    assert_eq!(u.output.to_bytes(), bytes, "{what}");
                    assert_eq!(u.height, d64(&sp["created_height"]), "{what}");
                }
                None => assert!(have.is_none(), "{what}: input should not exist"),
            }
        }
        tx.witnesses = tx
            .inputs
            .iter()
            .map(|i| {
                witness_for(
                    chain
                        .utxos
                        .get(i)
                        .and_then(|u| u.output.commitment().copied()),
                )
            })
            .collect();
        assert_eq!(tx.txid(), h32(&step["txid"]), "{what}");
        let ctx = TxContext {
            params: &chain.params,
            domain: chain.domain,
            height,
            mtp: 0,
        };
        match check_tx(&ctx, &chain, &TxOverlay::new(), &tx) {
            Ok(pending) => {
                assert!(
                    expect_accept,
                    "{what}: accepted, expected {}",
                    step["reason"]
                );
                accepted += 1;
                let fx = pending.effects_unverified().clone();
                assert_eq!(fx.fee, d64(&step["fee"]), "{what}");
                assert_eq!(fx.txid, h32(&step["txid"]));
                for (o, _) in &fx.spent {
                    chain.utxos.remove(o).unwrap();
                }
                for (o, u) in &fx.created {
                    assert!(chain.utxos.insert(*o, u.clone()).is_none());
                }
                if let Some(ch) = &fx.name_change {
                    assert_eq!(chain.names.get(&ch.name).copied(), ch.old, "{what}");
                    chain.names.insert(ch.name.clone(), ch.new);
                }
            }
            Err(e) => {
                assert!(!expect_accept, "{what}: rejected with {e}");
                rejected += 1;
                let allowed = allowed_errors(s(&step["reason"]));
                assert!(
                    allowed.contains(&e),
                    "{what}: rejected with {e:?}, the reference says {}",
                    step["reason"]
                );
            }
        }
        // The live records after the step.
        let mut want: BTreeMap<Vec<u8>, NameRecord> = BTreeMap::new();
        for r in arr(&step["records_after"]) {
            if r["live"].as_bool().unwrap() {
                want.insert(
                    hx(&r["name"]),
                    NameRecord {
                        outpoint: OutPoint {
                            txid: h32(&r["outpoint_txid"]),
                            index: num(&r["outpoint_index"]) as u32,
                        },
                        expiry: d64(&r["expiry"]),
                        registered: d64(&r["registered"]),
                    },
                );
                let rec = want[&hx(&r["name"])];
                assert_eq!(
                    rec.is_active(height),
                    r["active"].as_bool().unwrap(),
                    "{what}"
                );
            }
        }
        let have: BTreeMap<Vec<u8>, NameRecord> = chain
            .names
            .iter()
            .filter(|(_, r)| r.is_live(height, chain.params.qid_grace))
            .map(|(n, r)| (n.clone(), *r))
            .collect();
        assert_eq!(have, want, "{what}: live records");
        // The state view answers the same.
        for (n, r) in &want {
            assert_eq!(chain.name(n).unwrap(), Some(*r));
        }
    }
    eprintln!("  name scenario: {accepted} accepted, {rejected} rejected");
    assert!(accepted >= 10 && rejected >= 10);
}

// ---------------------------------------------------------------------------
// Section 10
// ---------------------------------------------------------------------------

#[derive(Default)]
struct Mem {
    pool: u64,
    accounts: BTreeMap<Hash32, Account>,
}

impl RewardView for Mem {
    fn pool(&self) -> u64 {
        self.pool
    }
    fn account(&self, o: &Hash32) -> Option<Account> {
        self.accounts.get(o).copied()
    }
    fn due_accounts(&self, max_since: u64, limit: usize) -> Vec<(Hash32, Account)> {
        let mut v: Vec<_> = self
            .accounts
            .iter()
            .filter(|(_, a)| a.since <= max_since)
            .map(|(o, a)| (*o, *a))
            .collect();
        v.sort_by_key(|(o, a)| (a.since, *o));
        v.truncate(limit);
        v
    }
}

fn accounts_from(v: &Value) -> BTreeMap<Hash32, Account> {
    arr(v)
        .iter()
        .map(|a| {
            (
                h32(&a["owner"]),
                Account {
                    amount: d64(&a["amount"]),
                    since: d64(&a["since"]),
                },
            )
        })
        .collect()
}

#[test]
fn ref_rewards() {
    let Some(vs) = load("ref-rewards.json") else {
        return;
    };
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for v in &vs {
        *counts.entry(s(&v["type"]).to_string()).or_default() += 1;
        match s(&v["type"]) {
            "subsidy" => {
                assert_eq!(
                    emission::subsidy(d64(&v["height"])),
                    d64(&v["subsidy"]),
                    "{}",
                    v["height"]
                );
            }
            "issued_through" => {
                assert_eq!(
                    emission::issued_through(d64(&v["height"])),
                    d64(&v["issued"]),
                    "{}",
                    v["height"]
                );
            }
            "mul_div" => {
                assert_eq!(
                    reward::mul_div(d64(&v["a"]), d128(&v["b"]), d128(&v["c"])),
                    d128(&v["result"]),
                    "{}",
                    label(v)
                );
            }
            "apply" => {
                let what = label(v);
                let mut m = Mem {
                    pool: d64(&v["pool_in"]),
                    accounts: accounts_from(&v["accounts_in"]),
                };
                let shares: Vec<(Hash32, u128)> = arr(&v["shares"])
                    .iter()
                    .map(|x| (h32(&x["owner"]), d128(&x["weight"])))
                    .collect();
                let fx = reward::apply(
                    &m,
                    d64(&v["height"]),
                    d128(&v["difficulty"]),
                    d64(&v["inflow"]),
                    &shares,
                    d64(&v["payout_interval"]),
                )
                .unwrap_or_else(|e| panic!("{what}: {e}"));
                let e = &v["expected"];
                assert_eq!(fx.pool, d64(&e["pool"]), "{what}: pool");
                assert_eq!(fx.credited, d64(&e["credited"]), "{what}: credited");
                assert_eq!(fx.payouts, payouts_from(&e["payouts"]), "{what}: payouts");
                assert_eq!(
                    reward::payout_digest(&fx.payouts),
                    h32(&e["payout_digest"]),
                    "{what}"
                );
                let touched: Vec<(Hash32, Option<Account>)> = arr(&e["touched_accounts"])
                    .iter()
                    .map(|a| {
                        let state = if a["removed"].as_bool().unwrap() {
                            None
                        } else {
                            Some(Account {
                                amount: d64(&a["amount"]),
                                since: d64(&a["since"]),
                            })
                        };
                        (h32(&a["owner"]), state)
                    })
                    .collect();
                assert_eq!(fx.accounts, touched, "{what}: touched accounts");
                m.pool = fx.pool;
                for (o, a) in &fx.accounts {
                    match a {
                        Some(a) => m.accounts.insert(*o, *a),
                        None => m.accounts.remove(o),
                    };
                }
                assert_eq!(m.accounts, accounts_from(&e["accounts_after"]), "{what}");
            }
            "payout_outpoints" => {
                let parent = h32(&v["parent_hash"]);
                let height = d64(&v["height"]);
                let payouts = payouts_from(&v["payouts"]);
                assert_eq!(reward::payout_digest(&payouts), h32(&v["payout_digest"]));
                assert_eq!(arr(&v["outputs"]).len(), payouts.len());
                for (j, (p, o)) in payouts.iter().zip(arr(&v["outputs"])).enumerate() {
                    let outpoint = reward::payout_outpoint(&parent, height, j as u32);
                    assert_eq!(outpoint.txid, h32(&v["payout_txid"]));
                    assert_eq!(outpoint.txid, h32(&o["outpoint_txid"]));
                    assert_eq!(outpoint.index as u64, num(&o["outpoint_index"]));
                    let output = TxOut::Pay {
                        value: p.value,
                        commitment: p.owner,
                    };
                    assert_eq!(output.to_bytes(), hx(&o["output"]));
                    assert!(o["is_reward"].as_bool().unwrap());
                    assert_eq!(d64(&o["created_height"]), height);
                }
            }
            other => panic!("unknown rewards vector type {other}"),
        }
    }
    eprintln!("  rewards: {counts:?}");
    for t in [
        "subsidy",
        "issued_through",
        "mul_div",
        "apply",
        "payout_outpoints",
    ] {
        assert!(counts.get(t).copied().unwrap_or(0) > 0, "no {t} vectors");
    }
}

// ---------------------------------------------------------------------------
// Section 11
// ---------------------------------------------------------------------------

#[test]
fn ref_filter() {
    let Some(vs) = load("ref-filter.json") else {
        return;
    };
    for v in &vs {
        let prev = h32(&v["prev"]);
        let height = d64(&v["height"]);
        let key = filter::filter_key(&prev, height);
        assert_eq!(key.to_vec(), hx(&v["key"]));
        let want = hx(&v["filter"]);
        assert_eq!(filter::filter_hash(&want), h32(&v["filter_hash"]));
        match s(&v["type"]) {
            "filter" => {
                let elements: Vec<Hash32> = arr(&v["elements"]).iter().map(h32).collect();
                let what = format!("{} elements ({})", elements.len(), label(v));
                assert_eq!(
                    filter::build_filter(&prev, height, &elements),
                    want,
                    "{what}"
                );
                let f = Filter::decode(&want).unwrap();
                assert_eq!(f.len() as u64, num(&v["n"]), "{what}");
                let values: Vec<u64> = arr(&v["sorted_values"]).iter().map(d64).collect();
                assert_eq!(f.values(), values.as_slice(), "{what}");
                assert_eq!(f.len() as u64 * filter::FILTER_M, d64(&v["f"]));
                for e in &elements {
                    assert!(f.matches(&prev, height, e), "{what}");
                }
                for q in arr(&v["queries"]) {
                    assert_eq!(
                        f.matches(&prev, height, &h32(&q["element"])),
                        q["match"].as_bool().unwrap(),
                        "{what}: query {}",
                        q["element"]
                    );
                    assert_eq!(
                        filter::filter_matches(&want, &prev, height, &h32(&q["element"])).unwrap(),
                        q["match"].as_bool().unwrap()
                    );
                }
            }
            "block_elements" => {
                let outs = |x: &Value| -> Vec<TxOut> {
                    arr(x)
                        .iter()
                        .map(|o| TxOut::from_bytes(&hx(o)).unwrap())
                        .collect()
                };
                let spent = outs(&v["spent_outputs"]);
                let created = outs(&v["created_outputs"]);
                let owners: Vec<Hash32> = arr(&v["payout_owners"]).iter().map(h32).collect();
                let mut elements = filter::block_elements(&spent, &created, &owners);
                elements.sort_unstable();
                elements.dedup();
                let mut theirs: Vec<Hash32> = arr(&v["elements"]).iter().map(h32).collect();
                theirs.sort_unstable();
                assert_eq!(elements, theirs, "block elements");
                assert_eq!(elements.len() as u64, num(&v["n"]));
                assert_eq!(filter::build_filter(&prev, height, &elements), want);
                // With duplicates and in block order it is the same filter.
                let raw = filter::block_elements(&spent, &created, &owners);
                assert_eq!(filter::build_filter(&prev, height, &raw), want);
            }
            other => panic!("unknown filter vector type {other}"),
        }
    }
}

// ---------------------------------------------------------------------------
// A whole chain
// ---------------------------------------------------------------------------

#[test]
fn ref_chain() {
    let Some(vs) = load("ref-chain.json") else {
        return;
    };
    let g = &vs[0];
    assert_eq!(g["type"], "genesis");
    let net = Network::parse(s(&g["network"])).unwrap();
    let mut chain = MemChain::new(net);
    // The reference chain uses the genesis this crate ships for the network.
    assert_eq!(chain.params.chain_id, s(&g["chain_id"]));
    assert_eq!(chain.params.genesis_time, d64(&g["genesis_time"]));
    assert_eq!(
        chain.params.initial_difficulty,
        d128(&g["initial_difficulty"])
    );
    assert_eq!(chain.params.reward_maturity, d64(&g["maturity"]));
    assert_eq!(chain.params.payout_interval, d64(&g["payout_interval"]));
    assert_eq!(chain.tip().to_bytes(), hx(&g["header"]), "genesis header");
    assert_eq!(genesis_block(&chain.params).to_bytes(), hx(&g["block"]));
    assert_eq!(chain.tip().hash(), h32(&g["block_hash"]), "genesis hash");
    assert_eq!(chain.domain, h32(&g["domain"]), "DOMAIN");
    assert_eq!(chain.mmr.root(), h32(&g["next_mmr_root"]));
    chain.check_supply().unwrap();

    let mut blocks = 0;
    for v in &vs[1..] {
        assert_eq!(v["type"], "block");
        blocks += 1;
        let height = d64(&v["height"]);
        let what = format!("block {height}");
        assert_eq!(height, chain.height() + 1);
        // Rule inputs of section 8.2 and 8.4.
        assert_eq!(
            chain.mtp(),
            d64(&v["parent_mtp"]),
            "{what}: median time past"
        );
        assert_eq!(chain.history().len() as u64, num(&v["history_len"]).min(91));
        let ctx = chain.context();
        assert_eq!(
            checked_next_difficulty(&ctx.history, chain.params.initial_difficulty),
            Some(d128(&v["difficulty"])),
            "{what}: difficulty"
        );
        // The block this crate builds for the same miner and timestamp is,
        // byte for byte, the reference block (nonce 0: not mined).
        let miner = h32(&v["miner"]);
        let template = chain
            .template(miner, vec![], vec![], d64(&v["timestamp"]))
            .unwrap();
        assert_eq!(
            template.header,
            header_fields(&v["header_fields"]),
            "{what}: header fields"
        );
        assert_eq!(
            template.header.to_bytes(),
            hx(&v["header"]),
            "{what}: header"
        );
        assert_eq!(template.to_bytes(), hx(&v["block"]), "{what}: block");
        let block = Block::from_bytes(&hx(&v["block"])).unwrap();
        assert_eq!(block, template);
        assert_eq!(block.header.pow_hash(), h32(&v["pow_hash"]), "{what}");
        assert_eq!(block.hash(), h32(&v["block_hash"]), "{what}");
        // It has no proof of work: full validation must say so, and nothing
        // else. (Nonce 0 meets the devnet target with probability 1/200; if
        // it ever does for a reference block, the block is simply valid.)
        match chain.check(&block) {
            Err(CoreError::Invalid("insufficient proof of work")) => {}
            Ok(_) => eprintln!("  {what}: nonce 0 happens to meet the devnet target"),
            Err(e) => panic!("{what}: {e}"),
        }
        // Everything else validates; apply it.
        let pool_before = chain.pool;
        let fx = chain
            .accept_unmined(&block)
            .unwrap_or_else(|e| panic!("{what}: {e}"));
        assert_eq!(fx.subsidy, d64(&v["subsidy"]), "{what}");
        assert_eq!(fx.fees, d64(&v["fees"]), "{what}");
        assert_eq!(
            pool_before + fx.subsidy + fx.fees,
            d64(&v["pool_before_credits"])
        );
        assert_eq!(fx.reward.credited, d64(&v["credited"]), "{what}: credited");
        assert!(fx.shares.is_empty() && fx.spent.is_empty() && fx.name_changes.is_empty());
        let credits = arr(&v["credits"]);
        assert_eq!(credits.len(), 1);
        assert_eq!(h32(&credits[0]["owner"]), miner);
        assert_eq!(d128(&credits[0]["weight"]), block.header.difficulty);
        // Payouts and their reward outputs.
        assert_eq!(
            fx.reward.payouts,
            payouts_from(&v["payouts"]),
            "{what}: payouts"
        );
        assert_eq!(
            reward::payout_digest(&fx.reward.payouts),
            h32(&v["payout_digest"])
        );
        assert_eq!(fx.created.len(), arr(&v["payouts"]).len());
        for ((o, u), j) in fx.created.iter().zip(arr(&v["payouts"])) {
            assert_eq!(o.txid, h32(&j["outpoint_txid"]), "{what}");
            assert_eq!(o.index as u64, num(&j["outpoint_index"]));
            assert_eq!(o.index as u64, num(&j["index"]));
            assert_eq!(u.output.to_bytes(), hx(&j["output"]), "{what}");
            assert!(u.reward && j["is_reward"].as_bool().unwrap());
            assert_eq!(u.height, d64(&j["created_height"]));
            assert_eq!(
                u.height + chain.params.reward_maturity,
                d64(&j["spendable_from_height"])
            );
        }
        // Filter.
        assert_eq!(
            filter::filter_key(&block.header.prev, height).to_vec(),
            hx(&v["filter_key"])
        );
        assert_eq!(fx.filter, hx(&v["filter"]), "{what}: filter");
        assert_eq!(filter::filter_hash(&fx.filter), h32(&v["filter_hash"]));
        let f = Filter::decode(&fx.filter).unwrap();
        assert_eq!(f.len() as usize, arr(&v["filter_elements"]).len());
        for e in arr(&v["filter_elements"]) {
            assert!(f.matches(&block.header.prev, height, &h32(e)));
        }
        // State after the block.
        assert_eq!(
            chain.mmr.root(),
            h32(&v["next_mmr_root"]),
            "{what}: MMR root"
        );
        assert_eq!(chain.pool, d64(&v["pool_after"]), "{what}: pool");
        assert_eq!(
            chain.accounts,
            accounts_from(&v["accounts_after"]),
            "{what}: accounts"
        );
        let utxos: BTreeMap<OutPoint, Utxo> = arr(&v["utxo_after"]).iter().map(utxo_from).collect();
        assert_eq!(chain.utxos, utxos, "{what}: unspent outputs");
        assert_eq!(chain.utxo_value(), d128(&v["utxo_total"]), "{what}");
        assert_eq!(
            emission::issued_through(height),
            d64(&v["issued"]),
            "{what}"
        );
        chain
            .check_supply()
            .unwrap_or_else(|e| panic!("{what}: {e}"));
        // A reward output is not spendable before its maturity.
        for (o, u) in &utxos {
            let spendable = chain.spendable_of(u.output.commitment().unwrap());
            assert_eq!(
                spendable.iter().any(|(x, _)| x == o),
                height + 1 >= u.height + chain.params.reward_maturity
            );
        }
    }
    assert!(blocks >= 10, "{blocks} blocks");
    // And all of it undoes exactly.
    while chain.undo().is_some() {}
    assert_eq!(chain.state_digest(), MemChain::new(net).state_digest());
}
