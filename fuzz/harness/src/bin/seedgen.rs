//! Writes the seed corpus `fuzz/seeds/<target>/`.
//!
//! Sources: the test vectors of `docs/spec/vectors` (every hexadecimal
//! string and every address or name in them, sorted to the targets by what
//! decodes them and by the name of their field), and real encodings made
//! with the crates' own encoders and the `testutil` feature of the core
//! (a devnet chain with mined blocks, shares and a signed transaction;
//! signed node records, a signed login message, a signed release manifest).
//!
//!   cargo run --release -p qbq-fuzz-harness --bin qbq-fuzz-seedgen
//!
//! Deterministic except where a signature or a key is random by design
//! (ML-DSA signing, node identities): those seeds differ from run to run
//! and are committed as generated.

use qbq_fuzz_harness::rng::Rng;
use qbq_fuzz_harness::seeds;
use qbq_fuzz_harness::targets::core_block::{fixture_chain, fixture_miner};
use qubiqoin_core::address::Address;
use qubiqoin_core::codec::Writer;
use qubiqoin_core::filter::Filter;
use qubiqoin_core::policy::{Branch, Policy};
use qubiqoin_core::testutil::{MemChain, SpendInput, build_signed_tx, pay, wallet};
use qubiqoin_core::tx::{OutPoint, Transaction, TxOut, Witness};
use qubiqoin_core::types::{Block, BlockHeader, genesis_block};
use qubiqoin_core::{Hash32, Network};
use qubiqoin_crypto::hash::tagged;
use qubiqoin_crypto::pqdual::KeyBundle;
use qubiqoin_light::memory::MemoryNode;
use qubiqoin_light::merkle::{self, Tree};
use qubiqoin_light::source::Source;
use qubiqoin_light::{LightClient, SyncOptions, state};
use qubiqoin_p2p::message::{AddrEntry, Capabilities, Hello, Message, Nodes};
use qubiqoin_p2p::record::{NetworkBinding, NodeIdentity};
use qubiqoin_wallet_core::descriptor::Descriptor;
use qubiqoin_wallet_core::file::{FileKey, RECOVERY_MAGIC, WALLET_MAGIC};
use qubiqoin_wallet_core::message::{LoginMessage, SignedLogin};
use qubiqoin_wallet_core::psqt::{PartialAuth, Psqt, PsqtInput, PsqtOutput};
use qubiqoin_wallet_core::transfer::{ObjectKind, base64_encode, split};
use qubiqoin_wallet_core::wallet::WatchOnlyExport;
use qubiqoin_wallet_core::{KeyPath, Purpose, RecoveryPhrase};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;

struct Out {
    root: PathBuf,
    count: BTreeMap<String, usize>,
    bytes: BTreeMap<String, usize>,
}

impl Out {
    /// Writes one seed. Large seeds are limited per target: at most three
    /// above 8 kB, so that the committed corpus stays small.
    fn put(&mut self, target: &str, name: &str, data: &[u8]) {
        let n = self.count.entry(target.to_string()).or_insert(0);
        let big = self.bytes.entry(format!("{target}/big")).or_insert(0);
        if data.len() > 8192 {
            if *big >= 3 {
                return;
            }
            *big += 1;
        }
        if *n >= 96 {
            return;
        }
        let dir = self.root.join(target);
        std::fs::create_dir_all(&dir).expect("seed directory");
        let clean: String = name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .take(48)
            .collect();
        std::fs::write(dir.join(format!("{:03}-{clean}", *n)), data).expect("write seed");
        *n += 1;
        *self.bytes.entry(target.to_string()).or_insert(0) += data.len();
    }
    fn text(&mut self, target: &str, name: &str, s: &str) {
        self.put(target, name, s.as_bytes());
    }
    /// Seeds for a target whose input is read as structured choices: a few
    /// fixed pseudo-random byte strings.
    fn random(&mut self, target: &str, lens: &[usize]) {
        let mut rng = Rng::from_bytes(target.as_bytes());
        for (i, len) in lens.iter().enumerate() {
            let data = rng.bytes(*len);
            self.put(target, &format!("gen-{i}"), &data);
        }
        self.put(target, "zeros", &[0u8; 48]);
        self.put(target, "ones", &[0xffu8; 48]);
    }
}

fn hex_of(v: &Value) -> Option<Vec<u8>> {
    let s = v.as_str()?;
    if s.is_empty() || s.len() % 2 != 0 {
        return None;
    }
    hex::decode(s).ok()
}

/// Walks a vector file: every string leaf with its field name.
fn walk(v: &Value, key: &str, f: &mut dyn FnMut(&str, &Value)) {
    match v {
        Value::Object(map) => {
            for (k, x) in map {
                walk(x, k, f);
            }
        }
        Value::Array(list) => {
            for x in list {
                walk(x, key, f);
            }
        }
        Value::String(_) => f(key, v),
        _ => {}
    }
}

fn from_vectors(out: &mut Out) -> Option<Value> {
    let dir = seeds::repo_dir().join("docs").join("spec").join("vectors");
    let mut core_tx = None;
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    for path in files {
        let file = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let json: Value = serde_json::from_slice(&std::fs::read(&path).expect("read vectors"))
            .expect("vector JSON");
        if file == "core-tx" {
            core_tx = Some(json.clone());
        }
        walk(&json, "", &mut |key, v| {
            let name = format!("{file}-{key}");
            if let Some(bytes) = hex_of(v) {
                // By what decodes it.
                let mut used = false;
                if Transaction::from_bytes(&bytes).is_ok() {
                    out.put("tx_decode", &name, &bytes);
                    used = true;
                }
                if bytes.len() > 300
                    && BlockHeader::from_bytes(&bytes[..300]).is_ok()
                    && bytes.len() != 300
                {
                    out.put("block_decode", &name, &bytes);
                    used = true;
                }
                if bytes.len() == 300 {
                    out.put("header_decode", &name, &bytes);
                    used = true;
                }
                if Policy::decode(&bytes).is_ok() {
                    out.put("policy_decode", &name, &bytes);
                    used = true;
                }
                if KeyBundle::from_bytes(&bytes).is_ok() {
                    out.put("keybundle_decode", &name, &bytes);
                    used = true;
                }
                if TxOut::from_bytes(&bytes).is_ok() {
                    out.put("witness_decode", &name, &bytes);
                    used = true;
                }
                // By the name of its field: the vectors that must be refused.
                if !used {
                    match (file.as_str(), key) {
                        ("ref-tx" | "core-tx", "encoding" | "base") => {
                            out.put("tx_decode", &name, &bytes)
                        }
                        ("ref-policy", "encoding") | (_, "policy") => {
                            out.put("policy_decode", &name, &bytes)
                        }
                        ("ref-keybundle", "encoding") | (_, "key_bundle") => {
                            out.put("keybundle_decode", &name, &bytes)
                        }
                        ("ref-header", "encoding") | (_, "header") => {
                            out.put("header_decode", &name, &bytes)
                        }
                        ("ref-block", "encoding") | (_, "block") => {
                            out.put("block_decode", &name, &bytes)
                        }
                        (_, "spent_output" | "output") => out.put("witness_decode", &name, &bytes),
                        _ => {}
                    }
                }
                if file == "ref-filter" && key == "filter" {
                    out.put("filter_decode", &name, &bytes);
                }
                if file == "ref-names" && key == "name" {
                    out.put("qid_names", &name, &bytes);
                }
            } else if let Some(s) = v.as_str() {
                match (file.as_str(), key) {
                    ("ref-address", "address") => out.text("address_parse", &name, s),
                    ("ref-names", "name_text") => {
                        out.text("qid_names", &name, s);
                        out.text("qid_names", &name, &format!("{s}.q"));
                    }
                    _ => {}
                }
            }
        });
    }
    core_tx
}

fn h32(v: &Value) -> Hash32 {
    hex_of(v)
        .and_then(|b| b.try_into().ok())
        .expect("a 32-byte hex field")
}

/// PSQTs with real signatures, from the signed transactions of
/// `core-tx.json`; and one authorization of them for `sig_verify`.
fn psqt_seeds(out: &mut Out, core_tx: &Value) {
    let domain = h32(&core_tx["domain"]);
    for v in core_tx["vectors"].as_array().expect("vectors") {
        let name = v["name"].as_str().unwrap_or("vector");
        let Some(bytes) = hex_of(&v["encoding"]) else {
            continue;
        };
        let Ok(mut tx) = Transaction::from_bytes(&bytes) else {
            continue;
        };
        let witnesses = std::mem::take(&mut tx.witnesses);
        let mut inputs = Vec::new();
        for (i, (input, w)) in v["inputs"]
            .as_array()
            .expect("inputs")
            .iter()
            .zip(&witnesses)
            .enumerate()
        {
            let spent = TxOut::from_bytes(&hex_of(&input["spent_output"]).expect("spent output"))
                .expect("spent output");
            let mut p = PsqtInput::new(spent, 1, false, w.policy.clone(), w.branch);
            p.preimage = w.preimage;
            for (j, a) in w.auths.iter().enumerate() {
                p.auths.push(PartialAuth {
                    key_index: a.key_index,
                    sighash_flag: a.sighash_flag,
                    key_bundle: a.key_bundle.clone(),
                    ml_sig: Some(a.ml_sig.clone()),
                    slh_sig: Some(a.slh_sig.clone()),
                });
                if i == 0 && j == 0 {
                    // `selector | key bundle | A | ml_sig | slh_sig`.
                    let a_msg = h32(&input["auths"][0]["A"]);
                    let mut s = vec![0u8];
                    s.extend_from_slice(a.key_bundle.as_ref());
                    s.extend_from_slice(&a_msg);
                    s.extend_from_slice(a.ml_sig.as_ref());
                    s.extend_from_slice(a.slh_sig.as_ref());
                    out.put("sig_verify", name, &s);
                }
            }
            inputs.push(p);
        }
        let outputs = vec![PsqtOutput::default(); tx.outputs.len()];
        // Unsigned, one component only, complete.
        let mut unsigned = inputs.clone();
        for p in unsigned.iter_mut() {
            p.auths.clear();
        }
        if let Ok(p) = Psqt::create(domain, tx.clone(), unsigned, outputs.clone()) {
            if name == "single-owner" {
                // QBQ-F-1: one byte after the base transaction.
                let bytes = p.to_bytes();
                let at = 5 + 1 + 32;
                if let Some(len) = bytes
                    .get(at..at + 4)
                    .and_then(|b| <[u8; 4]>::try_from(b).ok())
                {
                    let base_len = u32::from_le_bytes(len) as usize;
                    let end = at + 4 + base_len;
                    let mut forged = bytes[..at].to_vec();
                    forged.extend_from_slice(&((base_len + 1) as u32).to_le_bytes());
                    forged.extend_from_slice(&bytes[at + 4..end]);
                    forged.push(0x01);
                    forged.extend_from_slice(&bytes[end..]);
                    out.put("psqt_decode", "QBQ-F-1-byte-after-the-base", &forged);
                }
                // QBQ-F-2: a base of four bytes that claims 65,535 inputs.
                let mut small = b"psqt\xff\x01".to_vec();
                small.extend_from_slice(&domain);
                small.extend_from_slice(&4u32.to_le_bytes());
                small.extend_from_slice(&[1, 0, 0xff, 0xff]);
                out.put("psqt_decode", "QBQ-F-2-65535-inputs", &small);
            }
            out.put("psqt_decode", &format!("{name}-unsigned"), &p.to_bytes());
            out.text(
                "psqt_decode",
                &format!("{name}-unsigned-base64"),
                &p.to_base64(),
            );
        }
        let mut half = inputs.clone();
        for p in half.iter_mut() {
            for a in p.auths.iter_mut() {
                a.slh_sig = None;
            }
        }
        if let Ok(p) = Psqt::create(domain, tx.clone(), half, outputs.clone()) {
            out.put("psqt_decode", &format!("{name}-ml-only"), &p.to_bytes());
        }
        match Psqt::create(domain, tx.clone(), inputs, outputs) {
            Ok(p) => out.put("psqt_decode", &format!("{name}-signed"), &p.to_bytes()),
            Err(e) => eprintln!("seedgen: no PSQT from vector {name}: {e}"),
        }
    }
}

fn key(i: u8) -> Hash32 {
    [i; 32]
}

fn policies() -> Vec<(&'static str, Policy)> {
    let keys: Vec<Hash32> = (1..=16).map(key).collect();
    vec![
        ("single", Policy::single(key(7)).expect("policy")),
        (
            "multisig",
            Policy::multisig(2, &[key(1), key(2), key(3)]).expect("policy"),
        ),
        (
            "timelock-height",
            Policy::timelock_height(1, &[key(1)], 500).expect("policy"),
        ),
        (
            "timelock-time",
            Policy::timelock_time(2, &[key(1), key(2)], 1_900_000_000).expect("policy"),
        ),
        (
            "inherit",
            Policy::inheritance(key(1), key(2), 1000)
                .expect("policy")
                .policy,
        ),
        (
            "inherit-height",
            Policy::inheritance_at_height(key(1), key(2), 77)
                .expect("policy")
                .policy,
        ),
        (
            "htlc",
            Policy::htlc(key(1), key(2), [0x55; 32], 900)
                .expect("policy")
                .policy,
        ),
        (
            "largest",
            Policy::new(
                (1..=8u8)
                    .map(|i| {
                        Branch::threshold(16, &keys)
                            .with_hashlock([i; 32])
                            .with_after_height(1)
                            .with_after_time(1)
                            .with_older(1)
                    })
                    .collect(),
            )
            .expect("policy"),
        ),
    ]
}

fn core_seeds(out: &mut Out) {
    // Policies and descriptors.
    for (name, p) in policies() {
        out.put("policy_decode", name, &p.encode());
        let d = Descriptor::from_policy(&p);
        for n in Network::ALL {
            let text = d.encode(n);
            out.text("descriptor_parse", &format!("{name}-{}", n.as_str()), &text);
        }
        out.text(
            "descriptor_parse",
            &format!("{name}-no-checksum"),
            d.encode(Network::Devnet).split('#').next().unwrap_or(""),
        );
    }
    // Small transactions without authorizations (they decode; validation
    // refuses them later), outputs, outpoints, witnesses.
    let outputs = vec![
        pay(5, key(1)),
        TxOut::Data {
            payload: b"hello".to_vec(),
        },
        TxOut::NameCommit {
            value: 1,
            commitment: key(2),
            commit_hash: key(3),
        },
        TxOut::Name {
            value: 1,
            commitment: key(4),
            op: qubiqoin_core::tx::NameOp::Register { salt: key(5) },
            name: b"alice".to_vec(),
            target: key(6),
        },
        TxOut::Name {
            value: 1,
            commitment: key(4),
            op: qubiqoin_core::tx::NameOp::Renew,
            name: b"a-b-c".to_vec(),
            target: key(6),
        },
    ];
    for (i, o) in outputs.iter().enumerate() {
        out.put("witness_decode", &format!("txout-{i}"), &o.to_bytes());
    }
    let outpoint = OutPoint {
        txid: key(9),
        index: 3,
    };
    out.put("witness_decode", "outpoint", &outpoint.to_bytes());
    let single = Policy::single(key(7)).expect("policy");
    let witness = Witness {
        policy: single.encode(),
        branch: 0,
        preimage: Some(key(8)),
        auths: vec![],
    };
    let mut w = Writer::default();
    witness.encode(&mut w);
    out.put("witness_decode", "witness-no-auth", &w.0);
    for n in 1..=3usize {
        let tx = Transaction {
            version: 1,
            inputs: (0..n)
                .map(|i| OutPoint {
                    txid: key(i as u8 + 1),
                    index: i as u32,
                })
                .collect(),
            outputs: outputs.iter().take(n + 1).cloned().collect(),
            witnesses: vec![witness.clone(); n],
        };
        tx.check_bounds().expect("seed transaction");
        out.put("tx_decode", &format!("small-{n}-in"), &tx.to_bytes());
    }

    // Blocks and headers: the genesis blocks, the fixture chain, a block
    // with shares, a block with a signed transaction.
    for n in Network::ALL {
        let g = genesis_block(&n.params());
        out.put(
            "block_decode",
            &format!("genesis-{}", n.as_str()),
            &g.to_bytes(),
        );
        out.put(
            "header_decode",
            &format!("genesis-{}", n.as_str()),
            &g.header.to_bytes(),
        );
    }
    let mut chain: MemChain = fixture_chain();
    let miner = fixture_miner();
    out.put("header_decode", "fixture-tip", &chain.tip().to_bytes());
    out.text(
        "header_decode",
        "fixture-tip-json",
        &serde_json::to_string(chain.tip()).expect("json"),
    );
    // The valid next blocks of the fixture chain (what `chain_submit` accepts).
    let empty = chain.mine_block(miner, vec![], vec![]);
    out.put("chain_submit", "next-empty", &empty.to_bytes());
    out.put("block_decode", "fixture-next-empty", &empty.to_bytes());
    let shares = vec![chain.share(miner, 1), chain.share(key(0x33), 2)];
    let with_shares = chain.mine_block(miner, shares, vec![]);
    out.put("chain_submit", "next-with-shares", &with_shares.to_bytes());
    out.put(
        "block_decode",
        "fixture-next-with-shares",
        &with_shares.to_bytes(),
    );
    let mut share_bytes = Vec::new();
    for s in &with_shares.shares {
        out.put("header_decode", "share", &s.to_bytes());
        share_bytes.extend_from_slice(&s.to_bytes());
    }
    out.put("share_payout", "two-shares", &share_bytes);
    // A signed transaction spending a matured reward of the miner.
    let w1 = wallet(1);
    let policy = w1.policy();
    if let Some((outpoint, utxo)) = chain.spendable_of(&miner).into_iter().next() {
        let value = utxo.output.value();
        let tx = build_signed_tx(
            &chain.tx_context().domain,
            &[SpendInput::simple(
                outpoint,
                utxo.output.clone(),
                &policy,
                &[w1],
            )],
            vec![
                pay(value - 10_000, key(0x44)),
                TxOut::Data {
                    payload: b"fuzz seed".to_vec(),
                },
            ],
        );
        let with_tx = chain.mine_block(miner, vec![], vec![tx.clone()]);
        if with_tx.txs.len() == 1 {
            out.put("chain_submit", "next-with-tx", &with_tx.to_bytes());
            out.put("block_decode", "fixture-next-with-tx", &with_tx.to_bytes());
            out.put("tx_decode", "fixture-signed", &tx.to_bytes());
        } else {
            eprintln!("seedgen: the signed transaction was not includable");
        }
    } else {
        eprintln!("seedgen: the fixture miner has no spendable output yet");
    }
    // A block of an earlier height and a later one (refused by the chain).
    chain.accept(&empty).expect("next block");
    let later = chain.mine_block(miner, vec![], vec![]);
    out.put("chain_submit", "too-far", &later.to_bytes());

    // Addresses, names, filters.
    for n in Network::ALL {
        out.text(
            "address_parse",
            &format!("made-{}", n.as_str()),
            &Address::new(n, key(0x21)).encode(),
        );
    }
    for name in [
        "abc",
        "alice.q",
        "a-b",
        "-ab",
        "ab-",
        "a--b",
        "ABC",
        "0123456789012345678901234567890123",
    ] {
        out.text("qid_names", name, name);
    }
    let elements: Vec<Hash32> = (0..20u8).map(key).collect();
    let filter = qubiqoin_core::filter::build_filter(&key(1), 9, &elements);
    assert!(Filter::decode(&filter).is_ok());
    out.put("filter_decode", "built-20", &filter);
    out.put(
        "filter_decode",
        "built-0",
        &qubiqoin_core::filter::build_filter(&key(1), 9, &[]),
    );

    for t in [
        "tx_structured",
        "block_structured",
        "policy_structured",
        "mmr_proof",
        "share_payout",
        "difficulty",
        "p2p_message_structured",
        "psqt_structured",
        "p2p_frame",
        "wallet_transfer",
        "wallet_file",
        "update_manifest",
        "store_open",
        "node_headers",
        "filter_decode",
        "address_parse",
        "merkle_proof",
    ] {
        out.random(t, &[16, 64, 128, 256, 400]);
    }
}

fn amount_and_json_seeds(out: &mut Out) {
    for (i, s) in [
        "0",
        "1",
        "1.5",
        ".5",
        "0.00000001",
        "21000000",
        "21000000.00000000",
        "21000000.00000001",
        "000.10000000",
        "1e3",
        "-1",
        "1.",
        ".",
        "1.123456789",
        "\"1.5\"",
        " 1 ",
        "+1",
        "1,5",
        "0x10",
        "18446744073709551616",
    ]
    .iter()
    .enumerate()
    {
        out.text("amount_parse", &format!("amount-{i}"), s);
    }
    out.text(
        "amount_parse",
        "outpoint",
        &format!("{}:7", hex::encode(key(3))),
    );

    // JSON-RPC requests for the node: every method it lists, with the kinds
    // of parameters it takes.
    let tip = hex::encode(fixture_chain().tip().hash());
    for (i, (method, _)) in qubiqoind::rpc::METHODS.iter().enumerate() {
        let params = match i % 5 {
            0 => "[]".to_string(),
            1 => "[1]".to_string(),
            2 => format!("[\"{tip}\"]"),
            3 => format!("[\"{tip}\", 2]"),
            _ => "[\"alice\", true]".to_string(),
        };
        out.text(
            "node_rpc",
            method,
            &format!(
                "{{\"jsonrpc\":\"2.0\",\"id\":{i},\"method\":\"{method}\",\"params\":{params}}}"
            ),
        );
    }
    out.text(
        "node_rpc",
        "legacy",
        "{\"id\":\"x\",\"method\":\"getblockcount\"}",
    );
    out.text(
        "node_rpc",
        "batch",
        "[{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"getblockcount\",\"params\":[]},{\"id\":null,\"method\":\"getblockhash\",\"params\":[3]},{\"method\":1}]",
    );
    out.text(
        "node_rpc",
        "sendraw",
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"sendrawtransaction\",\"params\":[\"0100\"]}",
    );
    out.text("node_rpc", "not-json", "{\"method\":");
    out.text("node_rpc", "number", "42");

    // REST: `selector | tail`. The selector is `8 * index` for a GET.
    let gets: &[(&str, &str)] = &[
        ("/v1/info", ""),
        ("/v1/supply", ""),
        ("/v1/header/", "3"),
        ("/v1/headers?", "from=1&count=4"),
        ("/v1/block/", "2"),
        ("/v1/rawblock/", "2"),
        ("/v1/blocks?", "limit=3"),
        (
            "/v1/tx/",
            "1111111111111111111111111111111111111111111111111111111111111111",
        ),
        (
            "/v1/rawtx/",
            "1111111111111111111111111111111111111111111111111111111111111111",
        ),
        (
            "/v1/utxo/",
            "1111111111111111111111111111111111111111111111111111111111111111/0",
        ),
        ("/v1/mempool", ""),
        ("/v1/fee", ""),
        ("/v1/filter/", "3"),
        ("/v1/filters?", "from=0&count=5"),
        ("/v1/mmrproof?", "height=1&tip=5"),
        ("/v1/flyclient?", "heights=0,1,2"),
        ("/v1/address/", "ADDRESS"),
        ("/v1/validate/", "ADDRESS"),
        ("/v1/richlist?", "limit=5"),
        ("/v1/distribution", ""),
        ("/v1/name/", "alice.q"),
        ("/v1/names?", "limit=5"),
        ("/v1/names/market?", "name=alice"),
        ("/v1/names/sales?", "limit=5"),
        ("/v1/miner/", "ADDRESS"),
        ("/v1/shares", ""),
        ("/v1/peers", ""),
        ("/v1/netmap", ""),
        ("/v1/stats?", "window=10"),
        ("/v1/health", ""),
        ("/v1/node/self", ""),
        ("/v1/reach?", "port=40333"),
        ("/v1/swap/", "offers"),
        ("/", "v1/nothing"),
    ];
    let address = Address::new(Network::Devnet, fixture_miner()).encode();
    for (i, (base, tail)) in gets.iter().enumerate() {
        let mut seed = vec![(i * 8) as u8];
        seed.extend_from_slice(tail.replace("ADDRESS", &address).as_bytes());
        out.put("node_rest", base, &seed);
    }
    let mut more = vec![(2 * 8) as u8];
    more.extend_from_slice(tip.as_bytes());
    out.put("node_rest", "header-by-hash", &more);
    let mut more = vec![(16 * 8) as u8];
    more.extend_from_slice(format!("{address}/utxos?limit=5").as_bytes());
    out.put("node_rest", "address-utxos", &more);
    let posts: &[&str] = &[
        "{\"tx\":\"0100\"}",
        "{\"listing\":\"00\"}",
        "{\"address\":\"ADDRESS\"}",
        "{\"job\":1,\"nonce\":\"1\"}",
        "{}",
    ];
    for (i, body) in posts.iter().enumerate() {
        let mut seed = vec![(7 + i * 8) as u8];
        seed.extend_from_slice(body.replace("ADDRESS", &address).as_bytes());
        out.put("node_rest", &format!("post-{i}"), &seed);
    }

    // The wallet daemon.
    for (i, s) in [
        "{\"jsonrpc\":\"1.0\",\"id\":\"1\",\"method\":\"getbalance\",\"params\":[]}",
        "{\"id\":7,\"method\":\"sendtoaddress\",\"params\":[\"dqbq1...\",1.50000000,\"comment\",null,true]}",
        "{\"id\":7,\"method\":\"sendtoaddress\",\"params\":[\"x\",\"0.1\"]}",
        "[{\"method\":\"getnewaddress\",\"params\":[\"label\"]},{\"method\":\"listunspent\",\"params\":[1,9999999,[\"a\",\"b\"]]}]",
        "{\"method\":\"gettransaction\",\"params\":[\"1111111111111111111111111111111111111111111111111111111111111111\"]}",
        "{\"method\":\"sendmany\",\"params\":[\"\",{\"a\":1,\"b\":2.5,\"a\":3}]}",
        "1111111111111111111111111111111111111111111111111111111111111111",
        "127.0.0.1:42336",
        "localhost",
        "[::1]:1",
    ]
    .iter()
    .enumerate()
    {
        out.text("walletd_request", &format!("request-{i}"), s);
    }
    out.text(
        "walletd_request",
        "basic-auth",
        &format!(
            "Basic {}",
            base64_encode(b"exchange:correct horse battery staple")
        ),
    );
    out.text(
        "walletd_request",
        "basic-wrong",
        &format!("Basic {}", base64_encode(b"exchange:wrong")),
    );
}

fn p2p_seeds(out: &mut Out) {
    let binding = NetworkBinding {
        magic: *b"QBD1",
        genesis: [1; 32],
    };
    let now = 1_800_000_000u64;
    let record = |eps: &[&str], seq: u64| {
        let id = NodeIdentity::generate();
        let eps: Vec<std::net::SocketAddr> =
            eps.iter().map(|e| e.parse().expect("endpoint")).collect();
        id.sign_record(&binding, &eps, Capabilities::FULL, seq, now + 3600)
            .expect("record")
    };
    let r1 = record(&["8.8.4.4:40333"], 3);
    let r2 = record(&[], 1);
    let r3 = record(&["[2a01:4f8::1]:40333", "1.2.3.4:5000"], 9);
    out.put("p2p_record", "one-endpoint", &r1.to_bytes());
    out.put("p2p_record", "no-endpoint", &r2.to_bytes());
    out.put("p2p_record", "two-endpoints", &r3.to_bytes());
    let header = genesis_block(&Network::Devnet.params()).header.to_bytes();
    let samples = vec![
        Message::Hello(Hello {
            version: qubiqoin_p2p::message::HELLO_VERSION,
            chain_id: "qubiqoin-devnet-1".into(),
            genesis: [1; 32],
            height: 9,
            best: [2; 32],
            user_agent: "qubiqoind/0.1.0".into(),
            listen_port: 42333,
            nonce: 7,
            capabilities: Capabilities::FULL | Capabilities::RELAY,
        }),
        Message::Ping(1),
        Message::Pong(u64::MAX),
        Message::GetHashes {
            locator: vec![[3; 32], [4; 32]],
            max: 10,
        },
        Message::Hashes(vec![[5; 32]]),
        Message::Hashes(vec![]),
        Message::GetBlocks(vec![[6; 32]; 3]),
        Message::Block(genesis_block(&Network::Devnet.params()).to_bytes()),
        Message::Inv {
            blocks: vec![[4; 32]],
            txs: vec![[9; 32], [8; 32]],
        },
        Message::GetTxs(vec![[7; 32]]),
        Message::Tx(vec![9; 100]),
        Message::GetAddr,
        Message::Addr(vec![
            AddrEntry {
                endpoint: "8.8.4.4:40333".parse().expect("endpoint"),
                capabilities: Capabilities::FULL,
                last_seen: 1_800_000_000,
            },
            AddrEntry {
                endpoint: "[2a01:4f8::1]:40333".parse().expect("endpoint"),
                capabilities: Capabilities::LIGHT,
                last_seen: 0,
            },
        ]),
        Message::Shares(vec![header.clone(), vec![]]),
        Message::FindNode { target: [0xab; 32] },
        Message::Nodes(Box::default()),
        Message::Nodes(Box::new(Nodes {
            observed: Some("8.8.8.8".parse().expect("ip")),
            responder: Some(r1.clone()),
            nodes: vec![r2.clone()],
        })),
        Message::NameMarket {
            expiry: 1_800_000_000,
            payload: vec![1; 64],
        },
        Message::GetHeaders {
            locator: vec![[3; 32], [4; 32]],
            max: 2000,
        },
        Message::Headers(vec![header.clone(), header.clone()]),
        Message::Headers(vec![]),
    ];
    for (i, m) in samples.iter().enumerate() {
        out.put(
            "p2p_message",
            &format!("type-{:02}-{i}", m.kind()),
            &m.encode(),
        );
    }
    out.put("p2p_message", "reserved-type", &[0x40, 1, 2, 3]);
    out.put("p2p_message", "unknown-type", &[18, 0, 0, 0, 0]);

    // The peer book: a body (the target appends the checksum) and a file.
    use qubiqoin_p2p::backoff::BackoffPolicy;
    use qubiqoin_p2p::book::{Advert, BookLimits, PeerBook, Source as BookSource};
    use qubiqoin_p2p::netaddr::AddrPolicy;
    let mut book = PeerBook::new(
        AddrPolicy {
            allow_private: false,
        },
        BookLimits::default(),
        BackoffPolicy::default(),
    );
    for (i, ep) in [
        "8.8.4.4:40333",
        "1.2.3.4:5000",
        "[2a01:4f8::1]:40333",
        "9.9.9.9:40333",
    ]
    .iter()
    .enumerate()
    {
        book.add_advertised(
            Advert {
                endpoint: ep.parse().expect("endpoint"),
                source: BookSource::ALL[i % BookSource::ALL.len()],
                origin: None,
                capabilities: Capabilities::FULL,
                last_seen: now - 7200,
            },
            now,
        );
    }
    book.add_fixed("node.example.org:40333", BookSource::Manual, now);
    let file = book.encode(b"QBD1", now);
    out.put("p2p_peerbook", "file", &file);
    out.put("p2p_peerbook", "body", &file[..file.len() - 32]);
    let empty = PeerBook::new(
        AddrPolicy {
            allow_private: false,
        },
        BookLimits::default(),
        BackoffPolicy::default(),
    )
    .encode(b"QBD1", now);
    out.put("p2p_peerbook", "empty-body", &empty[..empty.len() - 32]);

    // The handshake: a well-formed initiator hello and a reply of the
    // right shape (prefix, X25519 key, ML-KEM key or ciphertext).
    use fips203::ml_kem_768;
    use fips203::traits::{KeyGen, SerDes};
    let (ek, _dk) = ml_kem_768::KG::try_keygen().expect("ML-KEM key");
    let mut hello = b"QBD1".to_vec();
    hello.extend_from_slice(&2u16.to_le_bytes());
    hello.extend_from_slice(&[9u8; 32]);
    hello.extend_from_slice(&ek.into_bytes());
    out.put("p2p_handshake", "initiator-hello", &hello);
    let mut reply = b"QBD1".to_vec();
    reply.extend_from_slice(&2u16.to_le_bytes());
    reply.extend_from_slice(&[9u8; 32]);
    reply.extend_from_slice(&Rng::new(5).bytes(ml_kem_768::CT_LEN));
    out.put("p2p_handshake", "responder-reply-shape", &reply);
    out.put("p2p_handshake", "wrong-magic", b"QBQ1\x02\x00rest");
    out.put("p2p_handshake", "wrong-version", b"QBD1\x01\x00rest");
    out.put("p2p_handshake", "short", b"QBD1\x02");
}

fn wallet_seeds(out: &mut Out) {
    // The recovery phrase.
    let phrase = RecoveryPhrase::from_entropy(&[0x42; 48]);
    out.text("recovery_phrase", "plain", &phrase.to_text());
    out.text("recovery_phrase", "numbered", &phrase.to_numbered_text());
    out.text(
        "recovery_phrase",
        "upper",
        &phrase.to_text().to_ascii_uppercase(),
    );
    let attached: Vec<String> = phrase
        .tokens()
        .iter()
        .enumerate()
        .map(|(i, t)| format!("{}.{}", i + 1, t.as_str()))
        .collect();
    out.text("recovery_phrase", "attached", &attached.join(" "));
    out.text("recovery_phrase", "bip39-like", "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about");
    let master = phrase.master_seed("");

    // Containers and the watch-only list.
    if let Ok(k) = FileKey::from_seed(&master) {
        out.put(
            "wallet_file",
            "recovery-bundle",
            &k.seal(RECOVERY_MAGIC, b"recovery bundle plaintext")
                .expect("seal"),
        );
    }
    let test_kdf = qubiqoin_crypto::kdf::Argon2Params {
        m_cost_kib: 1024,
        t_cost: 1,
        p_cost: 1,
    };
    if let Ok(k) = FileKey::from_password("correct horse", test_kdf) {
        out.put(
            "wallet_file",
            "wallet-file",
            &k.seal(WALLET_MAGIC, b"{\"wallet\":true}").expect("seal"),
        );
    }
    let export = WatchOnlyExport {
        network: Network::Devnet,
        account: 0,
        wallet_id: key(1),
        keys: (0..4)
            .map(|i| (KeyPath::new(0, Purpose::Receive, i), key(i as u8 + 10)))
            .collect(),
    };
    out.put("wallet_file", "watch-only", &export.to_bytes());

    // Base64 and chunks.
    out.text(
        "wallet_transfer",
        "base64",
        &base64_encode(b"any carnal pleasure"),
    );
    let object: Vec<u8> = (0..200u8).collect();
    for (i, chunk) in split(ObjectKind::Psqt, &object, 64)
        .expect("split")
        .iter()
        .enumerate()
    {
        out.put("wallet_transfer", &format!("chunk-{i}"), chunk);
        out.put(
            "wallet_transfer",
            &format!("chunk-{i}-body"),
            &chunk[..chunk.len() - 4],
        );
        out.text(
            "wallet_transfer",
            &format!("chunk-{i}-base64"),
            &base64_encode(chunk),
        );
    }

    // QBQ-F-3: one chunk that announces 65,535 chunks, and one that
    // announces a 16 MiB object (bodies: the target appends the checksum).
    for (name, count, total) in [
        ("QBQ-F-3-count", u16::MAX, 16u32 << 20),
        ("QBQ-F-3-total", 1, 16u32 << 20),
    ] {
        let mut c = b"qbqc\x01\x01".to_vec();
        c.extend_from_slice(&[0x5a; 16]);
        c.extend_from_slice(&0u16.to_le_bytes());
        c.extend_from_slice(&count.to_le_bytes());
        c.extend_from_slice(&total.to_le_bytes());
        c.extend_from_slice(&1u16.to_le_bytes());
        c.push(0xaa);
        out.put("wallet_transfer", name, &c);
    }

    // A signed login message (two signatures: this takes a few seconds).
    let w1 = wallet(1);
    let message = LoginMessage {
        domain: "example.com".into(),
        network: Network::Devnet,
        address: w1.commitment(),
        nonce: "a1b2c3d4e5f6".into(),
        issued_at: 1_800_000_000,
        expires_at: 1_800_000_600,
        statement: "Sign in to example.com".into(),
    };
    let digest = message.digest(&w1.key_id);
    let sigs = w1.secret.sign_auth(&digest).expect("signing");
    let signed = SignedLogin {
        message,
        key_bundle: Box::new(w1.bundle.to_bytes()),
        ml_sig: sigs.ml_sig,
        slh_sig: sigs.slh_sig,
    };
    out.put("signed_message", "valid", &signed.to_bytes());
    // The head of it alone (the fields before the key and the signatures).
    let bytes = signed.to_bytes();
    out.put("signed_message", "head", &bytes[..bytes.len().min(200)]);
}

fn light_and_update_seeds(out: &mut Out) {
    // The same honest chain as the light targets build.
    let miner = fixture_miner();
    let mut node = MemoryNode::new(Network::Devnet);
    node.mine_empty(miner, 3);
    node.mine_with_shares(miner, 2);
    node.mine_empty(miner, 6);
    let now = node.chain.tip().timestamp + 30;
    let source = node.source("honest");
    let params = Network::Devnet.params();
    let heights = qubiqoin_light::flyclient::request_heights(&params, node.height(), 7);
    if let Ok(proof) = source.flyclient(&heights) {
        out.text(
            "light_proofs",
            "flyproof-json",
            &serde_json::to_string(&proof).expect("json"),
        );
    }
    if let Ok(p) = source.mmr_proof(2, node.height()) {
        out.text(
            "mmr_proof",
            "proof-json",
            &serde_json::to_string(&p).expect("json"),
        );
        out.text(
            "light_proofs",
            "mmrproof-json",
            &serde_json::to_string(&p).expect("json"),
        );
    }
    for h in [0u64, 4, 9] {
        if let Ok(f) = source.filters(h, 1) {
            if let Some(f) = f.first() {
                out.put("light_proofs", &format!("filter-{h}"), f);
                out.put("filter_decode", &format!("chain-filter-{h}"), f);
            }
        }
        if let Ok(b) = source.block(h) {
            out.put("light_proofs", &format!("block-{h}"), &b);
        }
        if let Ok(p) = source.payouts(h) {
            out.text(
                "light_proofs",
                &format!("payouts-{h}"),
                &serde_json::to_string(&p).expect("json"),
            );
            out.text(
                "share_payout",
                &format!("payouts-json-{h}"),
                &serde_json::to_string(&p).expect("json"),
            );
        }
    }
    let mut client = LightClient::new(params).expect("light client");
    client.add_source(Box::new(source));
    client.sync_with(SyncOptions::at(now).with_seed(1));
    let st = state::encode(client.chain());
    out.put("light_proofs", "state-file", &st);
    out.put("light_proofs", "state-body", &st[..st.len() - 32]);
    // light_sync: a script byte of 119 makes the lying server honest at
    // every step (see `targets::light::Liar`); the first bytes are choices.
    for (i, head) in [[1u8, 1, 9, 1], [0, 0, 5, 1], [1, 0, 9, 0], [0, 1, 0, 1]]
        .iter()
        .enumerate()
    {
        let mut seed = head.to_vec();
        seed.extend_from_slice(&7u64.to_le_bytes());
        seed.extend_from_slice(&[119u8; 64]);
        out.put("light_sync", &format!("honest-script-{i}"), &seed);
        let mut seed2 = head.to_vec();
        seed2.extend_from_slice(&7u64.to_le_bytes());
        seed2.extend_from_slice(&Rng::new(i as u64 + 1).bytes(64));
        out.put("light_sync", &format!("lying-script-{i}"), &seed2);
    }

    // Merkle proofs.
    let leaves: Vec<Hash32> = (0..7u8).map(key).collect();
    for i in [0usize, 3, 6] {
        if let Some(p) = merkle::prove(Tree::Transactions, &leaves, i) {
            out.put("merkle_proof", &format!("proof-{i}"), &p.to_bytes());
            out.text(
                "merkle_proof",
                &format!("proof-{i}-json"),
                &serde_json::to_string(&p).expect("json"),
            );
        }
    }

    // The update manifest, signed with the public TEST key (a few seconds).
    use qubiqoin_update::testkit::sign_with_test_only_key;
    use qubiqoin_update::{Asset, Manifest, Network as UNet, Platform, Version};
    let version = Version::new(0, 2, 0);
    let nets: Vec<UNet> = (0..=u8::MAX).filter_map(UNet::from_id).collect();
    let plats: Vec<Platform> = (0..=u8::MAX).filter_map(Platform::from_id).collect();
    let devnet = nets
        .iter()
        .copied()
        .find(|n| n.as_str() == "devnet")
        .unwrap_or(nets[nets.len() - 1]);
    let manifest = Manifest {
        network: devnet,
        version: version.clone(),
        min_supported: Version::new(0, 1, 0),
        sequence: 5,
        created: 1_800_000_000,
        lifetime: qubiqoin_update::manifest::DEFAULT_LIFETIME,
        mandatory: false,
        notes_url: "https://qubiqoin.com/releases/0.2.0".into(),
        assets: plats
            .iter()
            .enumerate()
            .map(|(i, p)| Asset {
                platform: *p,
                name: format!("qubiqoin-{version}-{}.bin", p.as_str()),
                length: 1000 + i as u64,
                sha256: key(i as u8),
                sha3_256: key(i as u8 + 100),
            })
            .collect(),
    };
    let bytes = manifest.encode().expect("manifest");
    out.put("update_manifest", "manifest", &bytes);
    for (i, s) in [
        "0.2.0",
        "1.2.3-rc.1",
        "v1.2.3",
        "1.2",
        "01.2.3",
        "1.2.3+build",
        "https://qubiqoin.com/a/b?x=1",
        "https://host:443/",
        "http://x/",
        "qubiqoin-0.2.0-setup.exe",
        "NUL.txt",
        "0.2.0 0.2.0-rc.1",
    ]
    .iter()
    .enumerate()
    {
        out.text("update_manifest", &format!("text-{i}"), s);
    }
    let signature = sign_with_test_only_key(&bytes);
    let list = format!(
        "[{{\"tag_name\":\"v{version}\",\"draft\":false,\"prerelease\":false,\"assets\":[{{\"name\":\"qubiqoin-devnet.manifest\"}},{{\"name\":\"qubiqoin-devnet.manifest.sig\"}}]}}]"
    );
    let mut seed = Vec::new();
    seed.extend_from_slice(&(bytes.len() as u16).to_le_bytes());
    seed.extend_from_slice(&bytes);
    seed.extend_from_slice(&(list.len() as u16).to_le_bytes());
    seed.extend_from_slice(list.as_bytes());
    let unsigned_len = seed.len();
    seed.extend_from_slice(&signature);
    out.put("update_check", "signed", &seed);
    out.put("update_check", "unsigned", &seed[..unsigned_len]);

    // What a node answers, for the client: `request kind | status | body`.
    let bodies: &[(u8, &str)] = &[
        (
            0,
            "{\"network\":\"devnet\",\"chain_id\":\"qubiqoin-devnet-1\",\"version\":\"0.1.0\",\"capabilities\":[\"full\"],\"height\":3,\"tip\":\"1111111111111111111111111111111111111111111111111111111111111111\",\"genesis\":\"1111111111111111111111111111111111111111111111111111111111111111\",\"median_time\":1,\"difficulty\":\"200\",\"hashrate\":1.5,\"block_time_avg\":60.0,\"peers\":0,\"mempool\":{\"count\":0,\"bytes\":0},\"pool\":0,\"issued\":0,\"subsidy\":0,\"qid_open_height\":5,\"synced\":true,\"best_peer_height\":0}",
        ),
        (1, "{\"headers\":[]}"),
        (4, "{\"filters\":[]}"),
        (14, "{\"rate\":1,\"min\":1}"),
        (15, "{\"count\":0,\"bytes\":0,\"txs\":[]}"),
        (18, "{\"name\":\"alice\",\"status\":\"available\"}"),
        (
            22,
            "{\"txid\":\"1111111111111111111111111111111111111111111111111111111111111111\"}",
        ),
        (
            2,
            "{\"error\":{\"code\":\"not_found\",\"message\":\"no such block\"}}",
        ),
    ];
    for (i, (kind, body)) in bodies.iter().enumerate() {
        let mut seed = vec![*kind, 15];
        seed.extend_from_slice(body.as_bytes());
        out.put("client_json", &format!("answer-{i}"), &seed);
    }
    let tip_header = node.chain.tip().clone();
    let mut seed = vec![2u8, 15];
    seed.extend_from_slice(
        format!(
            "{{\"hash\":\"{}\",\"work\":\"1000\",\"header\":{}}}",
            hex::encode(tip_header.hash()),
            serde_json::to_string(&tip_header).expect("json")
        )
        .as_bytes(),
    );
    out.put("client_json", "header-record", &seed);
    let mut seed = vec![1u8, 15];
    seed.extend_from_slice(
        format!(
            "{{\"headers\":[\"{}\"]}}",
            hex::encode(tip_header.to_bytes())
        )
        .as_bytes(),
    );
    out.put("client_json", "headers", &seed);
    let _ = tagged("seedgen", b"");
    let _: Option<Block> = None;
}

fn main() {
    // `--list`: the targets as tab-separated lines (name, critical,
    // needs_net, timeout, crate), for `fuzz/targets.tsv`.
    if std::env::args().any(|a| a == "--list") {
        for t in qbq_fuzz_harness::targets() {
            print!(
                "{}\t{}\t{}\t{}\t{}\n",
                t.name,
                u8::from(t.critical),
                u8::from(t.needs_net),
                t.timeout_secs,
                t.krate
            );
        }
        return;
    }
    // `--store-damage <input> <dir>`: writes the sound database image and
    // the image after the edits of a `store_open` input, and lists the
    // bytes that differ.
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--store-damage") {
        let input = std::fs::read(&args[i + 1]).expect("input");
        let dir = PathBuf::from(&args[i + 2]);
        std::fs::create_dir_all(&dir).expect("directory");
        let (image, damaged, verify) = qbq_fuzz_harness::targets::store::images_for(&input);
        std::fs::write(dir.join("sound.redb"), &image).expect("write");
        std::fs::write(dir.join("damaged.redb"), &damaged).expect("write");
        println!(
            "engine check: {verify}; lengths {} -> {}",
            image.len(),
            damaged.len()
        );
        let mut shown = 0;
        for (at, (a, b)) in image.iter().zip(&damaged).enumerate() {
            if a != b && shown < 200 {
                println!("{at:#08x}: {a:02x} -> {b:02x}");
                shown += 1;
            }
        }
        return;
    }
    // `--describe`: name, crate, critical, needs_net, entry point and
    // properties of every target (the table of the audit report).
    if std::env::args().any(|a| a == "--describe") {
        for t in qbq_fuzz_harness::targets() {
            print!(
                "{}\t{}\t{}\t{}\t{}\t{}\n",
                t.name,
                t.krate,
                u8::from(t.critical),
                u8::from(t.needs_net),
                t.entry,
                t.properties
            );
        }
        return;
    }
    let root = seeds::fuzz_dir().join("seeds");
    let _ = std::fs::remove_dir_all(&root);
    let mut out = Out {
        root,
        count: BTreeMap::new(),
        bytes: BTreeMap::new(),
    };
    let core_tx = from_vectors(&mut out);
    core_seeds(&mut out);
    if let Some(core_tx) = &core_tx {
        psqt_seeds(&mut out, core_tx);
    }
    // QBQ-F-5: the input libFuzzer found for `store_open` (kept in
    // findings/; the target counts it instead of opening the file while
    // the finding is open).
    if let Ok(input) = std::fs::read(
        seeds::fuzz_dir()
            .join("findings")
            .join("QBQ-F-5")
            .join("input"),
    ) {
        out.put("store_open", "QBQ-F-5-region-tracker-page-number", &input);
    }
    amount_and_json_seeds(&mut out);
    p2p_seeds(&mut out);
    wallet_seeds(&mut out);
    light_and_update_seeds(&mut out);
    let mut total = 0usize;
    for t in qbq_fuzz_harness::targets() {
        let n = out.count.get(t.name).copied().unwrap_or(0);
        let b = out.bytes.get(t.name).copied().unwrap_or(0);
        total += b;
        println!("{:<24} {n:>3} seeds {b:>9} bytes", t.name);
        if n == 0 {
            println!("  WARNING: no seed for {}", t.name);
        }
    }
    println!("total {total} bytes in {}", out.root.display());
}
