//! Security audit 2026-12-04: differential tests of this crate against the
//! independent Python reference implementation in `tools/refimpl`.
//!
//! Every test here generates inputs deterministically, decides them with the
//! Rust code, hands the same inputs to a small driver that runs `qbqref`, and
//! requires the two answers to be identical. A disagreement is a possible
//! consensus split and fails the test with the offending cases.
//!
//! Three areas:
//!
//! 1. the strict decoders (transaction, output, policy, header, block,
//!    filter, address) on mutated encodings of the published vectors;
//! 2. contextual transaction validation (sections 5.1, 5.2 and 9) without
//!    signature verification, on generated states and transactions;
//! 3. share, reward, payout, difficulty and MMR rules on a devnet chain that
//!    is really mined here, including blocks that must be rejected.
//!
//! The tests need a Python 3.9+ interpreter (`python`, `python3` or `py` on
//! the path, or the one named by `QBQ_AUDIT_PYTHON`). Without one they print
//! `SKIPPED` and pass; set `QBQ_AUDIT_REQUIRE_PYTHON=1` to make that a
//! failure. These are tests of properties that hold: they stay enabled.

use qubiqoin_core::address::Address;
use qubiqoin_core::consensus::{TxContext, TxOverlay, Utxo, check_tx, expected_difficulty};
use qubiqoin_core::emission::{COIN, MAX_SUPPLY};
use qubiqoin_core::filter::Filter;
use qubiqoin_core::names::{NameRecord, name_fee_for_len, registration_commit_hash};
use qubiqoin_core::policy::{Branch, Policy, policy_commitment};
use qubiqoin_core::sighash::{SighashCache, SighashFlag};
use qubiqoin_core::testutil::{MemChain, TestRng};
use qubiqoin_core::tx::{
    AUTH_LEN, Auth, NameOp, OutPoint, TX_VERSION, Transaction, TxOut, Witness,
};
use qubiqoin_core::types::{Block, BlockHeader, tx_root};
use qubiqoin_core::{CoreError, Hash32, Network};
use qubiqoin_crypto::hash::{sha256, shake, tagged};
use qubiqoin_crypto::pqdual::{KEY_BUNDLE_LEN, ML_SIG_LEN, SLH_SIG_LEN};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;

/// The driver: reads one JSON command per line, prints one answer per line.
/// `0` means rejected by the specification rules, `1 ...` accepted with the
/// values to compare, `X ...` an exception that is not a rule of the
/// specification (a crash of the reference implementation).
const DRIVER: &str = r#"
import sys, json, hashlib
sys.path.insert(0, sys.argv[2])
from qbqref.errors import SpecError
from qbqref import tx as T, policy as P, header as H, block as B, filter as F, address as A, merkle as M
from qbqref.validate import validate_tx, UtxoEntry, BlockContext, utxo_total
from qbqref.names import NameRecord
from qbqref.sighash import sighash_message
from qbqref.params import DEVNET
from qbqref.chain import genesis_state, connect_block

def mutate(b, kind, off, val):
    b = bytearray(b)
    if kind == 0: b[off] ^= val
    elif kind == 1: b[off] = val
    elif kind == 2: del b[off:]
    elif kind == 3: b.insert(off, val)
    elif kind == 4: del b[off]
    elif kind == 5: b.append(val)
    return bytes(b)

def bundle(seed, profile):
    tag = b"Qubiqoin/audit/bundle"
    d = hashlib.shake_256(len(tag).to_bytes(2, "little") + tag + seed.to_bytes(4, "little")).digest(2657)
    return bytes([profile]) + d[1:]

ZERO_SIGS = bytes(4627 + 29792)

def dec(kind, data):
    if kind == "tx":
        t = T.decode_tx(data)
        return t.txid().hex() + t.wtxid().hex()
    if kind == "txout":
        return T.decode_txout(data).encode().hex()
    if kind == "policy":
        P.decode_policy(data)
        return P.commitment(data).hex()
    if kind == "header":
        return H.decode_header(data).block_hash().hex()
    if kind == "block":
        b = B.decode_block(data)
        return "%s %d %d %s" % (b.header.block_hash().hex(), len(b.shares), len(b.txs),
                                M.tx_root([t.txid() for t in b.txs]).hex())
    if kind == "filter":
        n, values = F.decode_filter(data)
        return "%d %s" % (n, hashlib.sha3_256(bytes(2) + b"".join(v.to_bytes(8, "little") for v in values)).hexdigest())
    if kind == "addr":
        s = data.decode("ascii")
        err = None
        for net, hrp in (("mainnet", "qbq"), ("testnet", "tqbq"), ("devnet", "dqbq")):
            try:
                return net + " " + A.decode_address(s, hrp).hex()
            except SpecError as e:
                err = e
        raise err
    raise KeyError(kind)

def val(c):
    data = b"".join(bundle(s[1], s[2]) + ZERO_SIGS if isinstance(s, list) else bytes.fromhex(s) for s in c["tx"])
    tx = T.decode_tx(data)
    utxo = {(bytes.fromhex(t), i): UtxoEntry(T.decode_txout(bytes.fromhex(o)), h, bool(r)) for t, i, o, h, r in c["utxo"]}
    names = {bytes.fromhex(n): NameRecord((bytes.fromhex(t), i), e, g) for n, t, i, e, g in c["names"]}
    ctx = BlockContext(height=c["h"], mtp=c["mtp"], params=DEVNET, domain=bytes(32))
    res = validate_tx(tx, utxo, names, ctx, verify_auth=lambda *a: True)
    changed = sorted(n for n in res.names if names.get(n) != res.names[n])
    ch = ",".join("%s:%s:%d:%d:%d" % (n.hex(), res.names[n].outpoint[0].hex(), res.names[n].outpoint[1],
                                      res.names[n].expiry, res.names[n].registered) for n in changed) or "-"
    created = len(res.utxo) - len(utxo) + len(tx.inputs)
    # Section 6.2: M for every input under every flag, with a zero DOMAIN.
    spent = [utxo[i.outpoint].output for i in tx.inputs]
    acc = b""
    for i in range(len(tx.inputs)):
        for flag in (0x01, 0x02, 0x03, 0x81, 0x82, 0x83):
            try:
                acc += sighash_message(bytes(32), tx, spent, i, flag, tx.witnesses[i].branch)
            except SpecError:
                acc += b"x"
    sig = hashlib.sha3_256(bytes(2) + acc).hexdigest()
    return "%d %s %s %d %s %s" % (res.fee, tx.txid().hex(), tx.wtxid().hex(), created, ch, sig)

bases = {}
state = None
out = []
for line in open(sys.argv[1], encoding="ascii"):
    c = json.loads(line)
    k = c["k"]
    try:
        if k == "bases":
            bases = {name: [bytes.fromhex(h) for h in lst] for name, lst in c["v"].items()}
            continue
        if k == "dec":
            r = "1 " + dec(c["t"], mutate(bases[c["t"]][c["i"]], *c["m"]))
        elif k == "val":
            r = "1 " + val(c)
        elif k == "genesis":
            state = genesis_state(DEVNET, c["time"], c["d"])
            r = "1 " + state.tip.block_hash().hex()
        elif k == "blk":
            new_state, fx = connect_block(state, B.decode_block(bytes.fromhex(c["hex"])), check_witnesses=False)
            if c["apply"]:
                state = new_state
            rw = new_state.rewards
            r = "1 %d %d %d %d %d %d %s" % (rw.pool, len(rw.accounts), rw.total_accounts(), len(new_state.utxo),
                                           utxo_total(new_state.utxo), new_state.next_difficulty(), new_state.mmr_root().hex())
        else:
            raise KeyError(k)
    except SpecError:
        r = "0"
    except Exception as e:
        r = "X " + repr(e)
    out.append(r)
sys.stdout.write("\n".join(out) + "\n")
"#;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn python() -> Option<String> {
    let probe = "import sys; sys.exit(0 if sys.version_info >= (3, 9) else 1)";
    std::env::var("QBQ_AUDIT_PYTHON")
        .ok()
        .into_iter()
        .chain(["python", "python3", "py"].map(String::from))
        .find(|c| {
            Command::new(c)
                .args(["-c", probe])
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false)
        })
}

/// Runs the driver over `lines`. `None` when no Python interpreter exists.
fn run_driver(name: &str, lines: &[String]) -> Option<Vec<String>> {
    let Some(py) = python() else {
        assert!(
            std::env::var("QBQ_AUDIT_REQUIRE_PYTHON").is_err(),
            "no Python interpreter found and QBQ_AUDIT_REQUIRE_PYTHON is set"
        );
        eprintln!("SKIPPED {name}: no Python 3.9+ interpreter found (set QBQ_AUDIT_PYTHON)");
        return None;
    };
    let dir = std::env::temp_dir();
    let stem = format!("qbq-audit-{name}-{}", std::process::id());
    let script = dir.join(format!("{stem}.py"));
    let input = dir.join(format!("{stem}.jsonl"));
    std::fs::write(&script, DRIVER).unwrap();
    std::fs::write(&input, lines.join("\n")).unwrap();
    let out = Command::new(py)
        .arg(&script)
        .arg(&input)
        .arg(repo_root().join("tools").join("refimpl"))
        .output()
        .unwrap();
    let _ = std::fs::remove_file(&script);
    let _ = std::fs::remove_file(&input);
    assert!(
        out.status.success(),
        "the reference driver failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Some(
        String::from_utf8(out.stdout)
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect(),
    )
}

/// Compares answers; panics with the first disagreements.
fn compare(what: &str, labels: &[String], rust: &[String], python: &[String]) {
    assert_eq!(rust.len(), python.len(), "{what}: answer count");
    let crashed = python.iter().filter(|p| p.starts_with('X')).count();
    eprintln!(
        "{what}: compared {} answers with the Python reference ({} accepted by it, {} exceptions in it)",
        rust.len(),
        python.iter().filter(|p| p.starts_with('1')).count(),
        crashed
    );
    let diffs: Vec<String> = (0..rust.len())
        .filter(|i| rust[*i] != python[*i])
        .map(|i| {
            format!(
                "  case {i} ({}):\n    rust   {}\n    python {}",
                labels[i], rust[i], python[i]
            )
        })
        .collect();
    assert!(
        diffs.is_empty(),
        "{what}: {} of {} cases differ between Rust and the Python reference:\n{}",
        diffs.len(),
        rust.len(),
        diffs
            .iter()
            .take(12)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

fn pick<T: Copy>(r: &mut TestRng, xs: &[T]) -> T {
    xs[r.below(xs.len() as u64) as usize]
}

fn shuffle<T>(r: &mut TestRng, xs: &mut [T]) {
    for i in (1..xs.len()).rev() {
        xs.swap(i, r.below(i as u64 + 1) as usize);
    }
}

// ---------------------------------------------------------------------------
// 1. Decoders
// ---------------------------------------------------------------------------

fn vector_hex(file: &str, field: &str) -> Vec<Vec<u8>> {
    let path = repo_root()
        .join("docs")
        .join("spec")
        .join("vectors")
        .join(file);
    let v: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    v["vectors"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|x| x[field].as_str())
        .filter_map(|s| hex::decode(s).ok())
        .collect()
}

fn mutate(b: &[u8], kind: u64, off: usize, val: u8) -> Vec<u8> {
    let mut b = b.to_vec();
    match kind {
        0 => b[off] ^= val,
        1 => b[off] = val,
        2 => b.truncate(off),
        3 => b.insert(off, val),
        4 => {
            b.remove(off);
        }
        5 => b.push(val),
        _ => {}
    }
    b
}

fn decide(kind: &str, data: &[u8]) -> String {
    let r: Result<String, CoreError> = match kind {
        "tx" => Transaction::from_bytes(data).map(|t| {
            assert_eq!(
                t.to_bytes(),
                data,
                "a decoded transaction re-encodes differently"
            );
            hex::encode(t.txid()) + &hex::encode(t.wtxid())
        }),
        "txout" => TxOut::from_bytes(data).map(|o| hex::encode(o.to_bytes())),
        "policy" => Policy::decode(data).map(|p| {
            assert_eq!(p.encode(), data, "a decoded policy re-encodes differently");
            hex::encode(policy_commitment(data))
        }),
        "header" => BlockHeader::from_bytes(data).map(|h| hex::encode(h.hash())),
        "block" => Block::from_bytes(data).map(|b| {
            assert_eq!(b.to_bytes(), data, "a decoded block re-encodes differently");
            format!(
                "{} {} {} {}",
                hex::encode(b.hash()),
                b.shares.len(),
                b.txs.len(),
                hex::encode(tx_root(&b.txs))
            )
        }),
        "filter" => Filter::decode(data).map(|f| {
            let mut bytes = Vec::new();
            for v in f.values() {
                bytes.extend_from_slice(&v.to_le_bytes());
            }
            format!("{} {}", f.len(), hex::encode(tagged("", &bytes)))
        }),
        "addr" => std::str::from_utf8(data)
            .map_err(|_| CoreError::Decode("not text"))
            .and_then(Address::decode)
            .map(|a| format!("{} {}", a.network.as_str(), hex::encode(a.commitment))),
        _ => unreachable!(),
    };
    match r {
        Ok(s) => format!("1 {s}"),
        Err(_) => "0".into(),
    }
}

/// Offsets worth mutating: for a transaction everything but the bulk of the
/// key bundles and signatures (which no decoder looks at).
fn offsets(kind: &str, b: &[u8], r: &mut TestRng) -> Vec<usize> {
    let mut v: Vec<usize> = (0..b.len().min(700)).collect();
    if kind == "tx"
        && let Ok(tx) = Transaction::from_bytes(b)
    {
        let mut pos = tx.base_len();
        v.extend(0..pos.min(6000));
        for w in &tx.witnesses {
            let head = 2 + w.policy.len() + 2 + if w.preimage.is_some() { 32 } else { 0 } + 1;
            v.extend(pos..pos + head);
            for a in 0..w.auths.len() {
                let s = pos + head + a * AUTH_LEN;
                v.extend(s..s + 3);
            }
            pos += w.encoded_len();
        }
    }
    for _ in 0..48 {
        if !b.is_empty() {
            v.push(r.below(b.len() as u64) as usize);
        }
    }
    v.extend(b.len().saturating_sub(8)..b.len());
    v.sort_unstable();
    v.dedup();
    v
}

#[test]
fn decoders_agree_with_the_python_reference_on_mutated_encodings() {
    let mut bases: BTreeMap<&str, Vec<Vec<u8>>> = BTreeMap::new();
    let mut tx = vector_hex("ref-tx.json", "encoding");
    tx.extend(vector_hex("core-tx.json", "encoding"));
    let mut outs: Vec<Vec<u8>> = tx
        .iter()
        .filter_map(|b| Transaction::from_bytes(b).ok())
        .flat_map(|t| t.outputs.iter().map(TxOut::to_bytes).collect::<Vec<_>>())
        .collect();
    outs.sort();
    outs.dedup();
    bases.insert("tx", tx);
    bases.insert("txout", outs);
    bases.insert("policy", vector_hex("ref-policy.json", "encoding"));
    bases.insert("header", vector_hex("ref-header.json", "encoding"));
    let mut block = vector_hex("ref-block.json", "encoding");
    block.extend(vector_hex("ref-chain.json", "block"));
    bases.insert("block", block);
    bases.insert("filter", vector_hex("ref-filter.json", "filter"));
    let addr_path = repo_root().join("docs/spec/vectors/ref-address.json");
    let addr: Value = serde_json::from_str(&std::fs::read_to_string(addr_path).unwrap()).unwrap();
    bases.insert(
        "addr",
        addr["vectors"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|x| x["address"].as_str())
            .filter(|s| s.is_ascii() && !s.is_empty())
            .map(|s| s.as_bytes().to_vec())
            .collect(),
    );
    for (k, v) in &bases {
        assert!(!v.is_empty(), "no base encodings for {k}");
    }

    let per_base: BTreeMap<&str, u64> = [
        ("tx", 160),
        ("txout", 250),
        ("policy", 350),
        ("header", 250),
        ("block", 200),
        ("filter", 400),
        ("addr", 150),
    ]
    .into_iter()
    .collect();
    let interesting = [
        0u8, 1, 2, 3, 4, 5, 8, 16, 17, 32, 33, 80, 81, 0x7f, 0x80, 0x81, 0x82, 0x83, 0x84, 0xfe,
        0xff,
    ];
    let mut r = TestRng(0x00D1_FF00_2026_1204);
    let hexed: BTreeMap<&str, Vec<String>> = bases
        .iter()
        .map(|(k, v)| (*k, v.iter().map(hex::encode).collect()))
        .collect();
    let mut lines = vec![json!({"k": "bases", "v": hexed}).to_string()];
    let mut labels = Vec::new();
    let mut rust = Vec::new();
    let mut accepted: BTreeMap<&str, (u64, u64)> = BTreeMap::new();
    for (kind, list) in &bases {
        for (i, base) in list.iter().enumerate() {
            let offs = offsets(kind, base, &mut r);
            // The base itself, then mutations of it.
            let mut cases = vec![(6u64, 0usize, 0u8)];
            for _ in 0..per_base[*kind] {
                let mut m = r.below(6);
                if base.is_empty() && matches!(m, 0 | 1 | 4) {
                    m = 5;
                }
                let off = if offs.is_empty() {
                    0
                } else {
                    pick(&mut r, &offs)
                };
                let val = if *kind == "addr" {
                    // Printable ASCII, space and DEL.
                    match m {
                        0 => 1u8 << r.below(6),
                        _ => 0x20 + r.below(0x60) as u8,
                    }
                } else {
                    match m {
                        0 => 1u8 << r.below(8),
                        _ if r.below(2) == 0 => pick(&mut r, &interesting),
                        _ => r.below(256) as u8,
                    }
                };
                cases.push((m, off, val));
            }
            for (m, off, val) in cases {
                let data = mutate(base, m, off, val);
                if *kind == "addr" && !data.is_ascii() {
                    continue;
                }
                let verdict = decide(kind, &data);
                let e = accepted.entry(*kind).or_default();
                e.0 += 1;
                e.1 += u64::from(verdict != "0");
                lines.push(json!({"k": "dec", "t": kind, "i": i, "m": [m, off, val]}).to_string());
                labels.push(format!("{kind} base {i} mutation ({m}, {off}, {val})"));
                rust.push(verdict);
            }
        }
    }
    eprintln!("decoder cases (total, accepted by Rust) per kind: {accepted:?}");
    for (k, (n, ok)) in &accepted {
        assert!(
            *ok > 0 && ok < n,
            "{k}: the corpus must hold accepted and rejected cases"
        );
    }
    let Some(python) = run_driver("decode", &lines) else {
        return;
    };
    compare("decoders", &labels, &rust, &python);
}

// ---------------------------------------------------------------------------
// 2. Transaction validation without signatures
// ---------------------------------------------------------------------------

const N_KEYS: u32 = 7;

fn bundle(seed: u32, profile: u8) -> Box<[u8; KEY_BUNDLE_LEN]> {
    let mut b = vec![0u8; KEY_BUNDLE_LEN];
    shake("Qubiqoin/audit/bundle", &seed.to_le_bytes(), &mut b);
    b[0] = profile;
    b.into_boxed_slice().try_into().unwrap()
}

fn key_id(seed: u32) -> Hash32 {
    tagged("Qubiqoin/keybundle/v1", bundle(seed, 1).as_ref())
}

fn preimage(i: u8) -> [u8; 32] {
    [0xc0 + i; 32]
}

#[derive(Clone)]
struct BranchSpec {
    k: u8,
    /// Key seeds in the order of the branch's key ids.
    seeds: Vec<u32>,
    preimage: Option<[u8; 32]>,
}

#[derive(Clone)]
struct PolicySpec {
    bytes: Vec<u8>,
    branches: Vec<BranchSpec>,
}

fn gen_policy(r: &mut TestRng, ids: &[Hash32], h: u64, mtp: u64) -> PolicySpec {
    let nb = 1 + r.below(3) as usize;
    let mut branches = Vec::new();
    for _ in 0..nb {
        let n = 1 + r.below(3) as usize;
        let mut seeds: Vec<u32> = (0..N_KEYS).collect();
        shuffle(r, &mut seeds);
        seeds.truncate(n);
        let k = 1 + r.below(n as u64) as u8;
        let keys: Vec<Hash32> = seeds.iter().map(|s| ids[*s as usize]).collect();
        let mut b = Branch::threshold(k, &keys);
        if r.below(5) == 0 {
            b = b.with_hashlock(sha256(&preimage(r.below(3) as u8)));
        }
        if r.below(5) == 0 {
            b = b.with_after_height(pick(r, &[1, h - 1, h, h, h + 1, u64::MAX]));
        }
        if r.below(5) == 0 {
            b = b.with_after_time(pick(r, &[1, mtp - 1, mtp, mtp, mtp + 1, u64::MAX]));
        }
        if r.below(5) == 0 {
            b = b.with_older(pick(r, &[1, 1, 2, 3, 6, u32::MAX]));
        }
        branches.push(b);
    }
    let policy = Policy::new(branches.clone())
        .unwrap_or_else(|_| Policy::new(vec![branches[0].clone()]).unwrap());
    let mut spec = PolicySpec {
        bytes: policy.encode(),
        branches: policy
            .branches()
            .iter()
            .map(|b| BranchSpec {
                k: b.k,
                seeds: b
                    .keys
                    .iter()
                    .map(|id| ids.iter().position(|x| x == id).unwrap() as u32)
                    .collect(),
                preimage: b
                    .hashlock
                    .map(|l| (0..3).map(preimage).find(|p| sha256(p) == l).unwrap()),
            })
            .collect(),
    };
    // Sometimes the output commits to a non-canonical encoding: the same
    // two branches in the wrong order. Nothing can spend it.
    if policy.branches().len() == 2 && r.below(20) == 0 {
        let mut bytes = vec![1u8, 2];
        bytes.extend(policy.branches()[1].to_bytes());
        bytes.extend(policy.branches()[0].to_bytes());
        spec.bytes = bytes;
        spec.branches.swap(0, 1);
    }
    spec
}

fn zero_auth(key_index: u8, flag: u8, seed: u32, profile: u8) -> Auth {
    Auth {
        key_index,
        sighash_flag: flag,
        key_bundle: bundle(seed, profile),
        ml_sig: vec![0u8; ML_SIG_LEN].into_boxed_slice().try_into().unwrap(),
        slh_sig: vec![0u8; SLH_SIG_LEN]
            .into_boxed_slice()
            .try_into()
            .unwrap(),
    }
}

fn gen_witness(r: &mut TestRng, spec: &PolicySpec, others: &[PolicySpec]) -> Witness {
    let nb = spec.branches.len();
    let branch = if r.below(30) == 0 {
        nb as u8 + r.below(2) as u8
    } else {
        r.below(nb as u64) as u8
    };
    let b = spec
        .branches
        .get(branch as usize)
        .unwrap_or(&spec.branches[0]);
    let mut pre = b.preimage;
    if r.below(25) == 0 {
        pre = match (pre, r.below(2)) {
            (Some(_), 0) => None,
            (Some(_), _) => Some(preimage(7)),
            (None, _) => Some(preimage(0)),
        };
    }
    let n = b.seeds.len();
    let mut idx: Vec<u8> = (0..n as u8).collect();
    shuffle(r, &mut idx);
    idx.truncate(b.k as usize);
    idx.sort_unstable();
    match r.below(40) {
        0 => {
            idx.pop();
        }
        1 => idx.push(r.below(4) as u8),
        2 => idx.reverse(),
        3 => idx.push(n as u8),
        _ => {}
    }
    let auths = idx
        .iter()
        .map(|i| {
            let mut seed = b.seeds.get(*i as usize).copied().unwrap_or(0);
            if r.below(40) == 0 {
                seed = (seed + 1) % N_KEYS;
            }
            let profile = if r.below(60) == 0 { 2 } else { 1 };
            let flag = if r.below(40) == 0 {
                pick(r, &[0x00u8, 0x04, 0x80, 0x84, 0x41, 0xff])
            } else {
                pick(r, &[1u8, 1, 1, 2, 3, 0x81, 0x82, 0x83])
            };
            zero_auth(*i, flag, seed, profile)
        })
        .collect();
    let mut policy = spec.bytes.clone();
    match r.below(50) {
        // The policy of another output (the commitment does not match).
        0 => policy = others[r.below(others.len() as u64) as usize].bytes.clone(),
        1 => {
            policy.pop();
        }
        _ => {}
    }
    Witness {
        policy,
        branch,
        preimage: pre,
        auths,
    }
}

struct Scenario {
    h: u64,
    mtp: u64,
    utxo: Vec<(OutPoint, Utxo)>,
    names: Vec<(Vec<u8>, NameRecord)>,
    tx: Transaction,
}

fn gen_scenario(r: &mut TestRng, ids: &[Hash32]) -> Scenario {
    let h = match r.below(3) {
        0 => 30 + r.below(10),
        1 => 100 + r.below(100),
        _ => 5000 + r.below(500),
    };
    let mtp = 1000 + r.below(1000);
    let policies: Vec<PolicySpec> = (0..1 + r.below(3))
        .map(|_| gen_policy(r, ids, h, mtp))
        .collect();
    let commitment = |i: usize| policy_commitment(&policies[i].bytes);
    let any = |r: &mut TestRng| r.below(policies.len() as u64) as usize;
    let fresh = |r: &mut TestRng| OutPoint {
        txid: r.bytes32(),
        index: r.below(3) as u32,
    };

    // (outpoint, policy index) of what the transaction spends, and the state.
    let mut spends: Vec<(OutPoint, usize)> = Vec::new();
    let mut utxo: Vec<(OutPoint, Utxo)> = Vec::new();
    let mut names: Vec<(Vec<u8>, NameRecord)> = Vec::new();
    let mut outputs: Vec<TxOut> = Vec::new();

    let name_mode = r.below(5) < 3;
    for _ in 0..(if name_mode {
        r.below(2)
    } else {
        1 + r.below(3)
    }) {
        let p = any(r);
        let o = fresh(r);
        let reward = r.below(5) == 0;
        utxo.push((
            o,
            Utxo {
                output: TxOut::Pay {
                    value: pick(
                        r,
                        &[
                            0,
                            1,
                            1000,
                            COIN,
                            2 * COIN,
                            51 * COIN,
                            MAX_SUPPLY / 2,
                            MAX_SUPPLY,
                        ],
                    ),
                    commitment: commitment(p),
                },
                height: h - pick(r, &[0, 1, 1, 2, 2, 3, 5, 6, 7]),
                reward,
            },
        ));
        spends.push((o, p));
    }

    if name_mode {
        let name: Vec<u8> = pick(
            r,
            &[&b"abc"[..], b"abcd", b"alice", b"x-1y0", b"qbq-audit-name"],
        )
        .to_vec();
        let owner = commitment(any(r));
        let salt = [7u8; 32];
        let target = r.bytes32();
        let name_value = r.below(2);
        // A NAME output of the name held at `o` under policy `p`.
        let held = |r: &mut TestRng, name: &[u8], p: usize| Utxo {
            output: TxOut::Name {
                value: pick(r, &[0, 1, COIN, 51 * COIN]),
                commitment: commitment(p),
                op: NameOp::Update,
                name: name.to_vec(),
                target: [0x33; 32],
            },
            height: h - pick(r, &[1, 2, 20]),
            reward: false,
        };
        let registering = r.below(3) == 0;
        if registering {
            // The state of the name before.
            let expiry = match r.below(5) {
                0 | 1 => None,
                2 => Some(h - 21 - r.below(3)),
                3 => Some(h - 1 - r.below(20)),
                _ => Some(h + r.below(60)),
            };
            if let Some(expiry) = expiry {
                let o = fresh(r);
                if r.below(2) == 0 {
                    let p = any(r);
                    utxo.push((o, held(r, &name, p)));
                    if r.below(2) == 0 {
                        spends.push((o, p));
                    }
                }
                names.push((
                    name.clone(),
                    NameRecord {
                        outpoint: o,
                        expiry,
                        registered: 6,
                    },
                ));
            }
            // The pre-commitment.
            if r.below(10) != 0 {
                let mut cname = name.clone();
                let mut csalt = salt;
                let mut cowner = owner;
                // The pre-commitment also binds the target and the
                // commitment of the NAME_COMMIT output (QBQ-C-1).
                let mut ctarget = target;
                let mut other_committer = false;
                match r.below(20) {
                    0 => cname[0] ^= 1,
                    1 => csalt[5] ^= 1,
                    2 => cowner[9] ^= 1,
                    3 => ctarget[11] ^= 1,
                    4 => other_committer = true,
                    _ => {}
                }
                let age = if h > 4400 {
                    pick(r, &[0u64, 1, 2, 3, 10, 4319, 4320, 4320, 4321])
                } else {
                    pick(r, &[0u64, 1, 2, 2, 3, 10])
                };
                let p = any(r);
                let o = fresh(r);
                let mut ccommitter = commitment(p);
                if other_committer {
                    ccommitter[13] ^= 1;
                }
                utxo.push((
                    o,
                    Utxo {
                        output: TxOut::NameCommit {
                            value: pick(r, &[COIN, 2 * COIN, 11 * COIN, 51 * COIN]),
                            commitment: commitment(p),
                            commit_hash: registration_commit_hash(
                                &cname,
                                &csalt,
                                &cowner,
                                &ctarget,
                                &ccommitter,
                            ),
                        },
                        height: h - age,
                        reward: false,
                    },
                ));
                spends.push((o, p));
            }
            outputs.push(TxOut::Name {
                value: name_value,
                commitment: owner,
                op: NameOp::Register { salt },
                name: name.clone(),
                target,
            });
        } else {
            let expiry = pick(
                r,
                &[
                    h,
                    h,
                    h + 1,
                    h + 59,
                    h + 60,
                    h + 61,
                    h + 120,
                    h - 1,
                    h - 20,
                    h - 21,
                ],
            );
            let p = any(r);
            let o = fresh(r);
            let mut record_at = o;
            match r.below(8) {
                // A stale NAME output of the name: not the record's outpoint.
                0 => record_at = fresh(r),
                // The record is not spent at all.
                1 => {}
                _ => {}
            }
            let spend_it = r.below(10) != 0;
            utxo.push((o, held(r, &name, p)));
            if spend_it {
                spends.push((o, p));
            }
            names.push((
                name.clone(),
                NameRecord {
                    outpoint: record_at,
                    expiry,
                    registered: 6,
                },
            ));
            // A second record that the transaction may spend as well.
            if r.below(12) == 0 {
                let p2 = any(r);
                let o2 = fresh(r);
                utxo.push((o2, held(r, b"other", p2)));
                spends.push((o2, p2));
                names.push((
                    b"other".to_vec(),
                    NameRecord {
                        outpoint: o2,
                        expiry: h + 5,
                        registered: 6,
                    },
                ));
            }
            let out_name = if r.below(12) == 0 {
                b"other".to_vec()
            } else {
                name.clone()
            };
            match r.below(12) {
                0 => {}
                1 => outputs.push(TxOut::Name {
                    value: name_value,
                    commitment: owner,
                    op: NameOp::Register { salt },
                    name: out_name,
                    target,
                }),
                x => outputs.push(TxOut::Name {
                    value: name_value,
                    commitment: owner,
                    op: if x.is_multiple_of(2) {
                        NameOp::Update
                    } else {
                        NameOp::Renew
                    },
                    name: out_name,
                    target,
                }),
            }
        }
        if r.below(25) == 0
            && let Some(o) = outputs.first().cloned()
        {
            outputs.push(o);
        }
    }

    if spends.is_empty() {
        let p = any(r);
        let o = fresh(r);
        utxo.push((
            o,
            Utxo {
                output: TxOut::Pay {
                    value: 60 * COIN,
                    commitment: commitment(p),
                },
                height: h - 3,
                reward: false,
            },
        ));
        spends.push((o, p));
    }
    shuffle(r, &mut spends);
    match r.below(40) {
        0 => {
            let p = any(r);
            spends.push((fresh(r), p));
        }
        1 => spends.push(spends[0]),
        _ => {}
    }

    // Values: fee relative to the name fee.
    let total_in: u128 = spends
        .iter()
        .filter_map(|(o, _)| utxo.iter().find(|(u, _)| u == o))
        .map(|(_, u)| u.output.value() as u128)
        .sum();
    let required: u64 = outputs
        .iter()
        .filter_map(|o| match o {
            TxOut::Name { op, name, .. } if !matches!(op, NameOp::Update) => {
                Some(name_fee_for_len(name.len()))
            }
            _ => None,
        })
        .max()
        .unwrap_or(0);
    let fee = pick(
        r,
        &[
            0,
            required.saturating_sub(1),
            required,
            required,
            required,
            required + 1,
            required + 12_345,
        ],
    ) as u128;
    let committed: u128 = outputs.iter().map(|o| o.value() as u128).sum();
    let mut rest = total_in.saturating_sub(fee).saturating_sub(committed);
    if r.below(25) == 0 {
        rest += 1 + fee;
    }
    for i in 0..1 + r.below(3) {
        let value = if i == 0 {
            rest.min(u64::MAX as u128) as u64
        } else {
            0
        };
        outputs.push(TxOut::Pay {
            value,
            commitment: r.bytes32(),
        });
    }
    if r.below(6) == 0 {
        outputs.push(TxOut::Data {
            payload: vec![0x5a; pick(r, &[0usize, 1, 79, 80, 80, 81])],
        });
    }
    shuffle(r, &mut outputs);

    let witnesses = spends
        .iter()
        .map(|(_, p)| gen_witness(r, &policies[*p], &policies))
        .collect();
    Scenario {
        h,
        mtp,
        utxo,
        names,
        tx: Transaction {
            version: if r.below(60) == 0 { 2 } else { TX_VERSION },
            inputs: spends.iter().map(|(o, _)| *o).collect(),
            outputs,
            witnesses,
        },
    }
}

/// The transaction bytes as the driver rebuilds them: hex pieces, with every
/// key bundle and its (all-zero) signatures replaced by `["b", seed, profile]`.
fn segments(tx: &Transaction, bytes: &[u8]) -> Value {
    let mut out: Vec<Value> = Vec::new();
    let mut cursor = 0usize;
    let mut pos = tx.base_len();
    for w in &tx.witnesses {
        let head = 2 + w.policy.len() + 2 + if w.preimage.is_some() { 32 } else { 0 } + 1;
        for (i, a) in w.auths.iter().enumerate() {
            let start = pos + head + i * AUTH_LEN;
            out.push(json!(hex::encode(&bytes[cursor..start + 2])));
            let seed = (0..N_KEYS)
                .find(|s| {
                    let b = bundle(*s, a.key_bundle[0]);
                    b == a.key_bundle
                })
                .expect("a generated bundle");
            out.push(json!(["b", seed, a.key_bundle[0]]));
            cursor = start + AUTH_LEN;
        }
        pos += w.encoded_len();
    }
    out.push(json!(hex::encode(&bytes[cursor..])));
    Value::Array(out)
}

#[test]
fn transaction_validation_agrees_with_the_python_reference() {
    const CASES: usize = 4000;
    let ids: Vec<Hash32> = (0..N_KEYS).map(key_id).collect();
    let mut r = TestRng(0x7A11_DA7E_2026_1204);
    let mut chain = MemChain::new(Network::Devnet);
    let params = chain.params.clone();
    let mut lines = Vec::new();
    let mut labels = Vec::new();
    let mut rust = Vec::new();
    let mut reasons: BTreeMap<String, usize> = BTreeMap::new();
    for case in 0..CASES {
        let s = gen_scenario(&mut r, &ids);
        let bytes = s.tx.to_bytes();
        chain.utxos = s.utxo.iter().cloned().collect();
        chain.names = s.names.iter().cloned().collect();
        let ctx = TxContext {
            params: &params,
            domain: [0; 32],
            height: s.h,
            mtp: s.mtp,
        };
        let verdict = match Transaction::from_bytes(&bytes) {
            Err(e) => {
                *reasons.entry(format!("decode: {e}")).or_default() += 1;
                "0".to_string()
            }
            Ok(tx) => match check_tx(&ctx, &chain, &TxOverlay::new(), &tx) {
                Ok(p) => {
                    *reasons.entry("accepted".into()).or_default() += 1;
                    let fx = p.effects_unverified();
                    let change = match &fx.name_change {
                        Some(c) => format!(
                            "{}:{}:{}:{}:{}",
                            hex::encode(&c.name),
                            hex::encode(c.new.outpoint.txid),
                            c.new.outpoint.index,
                            c.new.expiry,
                            c.new.registered
                        ),
                        None => "-".into(),
                    };
                    // Section 6.2: M for every input under every flag.
                    let spent: Vec<TxOut> =
                        fx.spent.iter().map(|(_, u)| u.output.clone()).collect();
                    let cache = SighashCache::new([0; 32], &tx, &spent).unwrap();
                    let mut acc = Vec::new();
                    for (i, w) in tx.witnesses.iter().enumerate() {
                        for flag in SighashFlag::EVERY {
                            match cache.message(i, flag, w.branch) {
                                Ok(m) => acc.extend_from_slice(&m),
                                Err(_) => acc.push(b'x'),
                            }
                        }
                    }
                    format!(
                        "1 {} {} {} {} {} {}",
                        fx.fee,
                        hex::encode(fx.txid),
                        hex::encode(fx.wtxid),
                        fx.created.len(),
                        change,
                        hex::encode(tagged("", &acc))
                    )
                }
                Err(CoreError::Storage(e)) => panic!("storage error: {e}"),
                Err(e) => {
                    *reasons.entry(e.to_string()).or_default() += 1;
                    "0".to_string()
                }
            },
        };
        lines.push(
            json!({
                "k": "val",
                "h": s.h,
                "mtp": s.mtp,
                "utxo": s.utxo.iter().map(|(o, u)| json!([
                    hex::encode(o.txid), o.index, hex::encode(u.output.to_bytes()), u.height, u.reward
                ])).collect::<Vec<_>>(),
                "names": s.names.iter().map(|(n, rec)| json!([
                    hex::encode(n), hex::encode(rec.outpoint.txid), rec.outpoint.index, rec.expiry, rec.registered
                ])).collect::<Vec<_>>(),
                "tx": segments(&s.tx, &bytes),
            })
            .to_string(),
        );
        labels.push(format!("scenario {case} at height {}", s.h));
        rust.push(verdict);
    }
    eprintln!("validation outcomes in Rust over {CASES} scenarios:");
    for (reason, n) in &reasons {
        eprintln!("  {n:5}  {reason}");
    }
    let accepted = reasons.get("accepted").copied().unwrap_or(0);
    assert!(
        accepted * 8 >= CASES && reasons.len() >= 25,
        "the generator must reach many rules: {accepted} accepted, {} distinct outcomes",
        reasons.len()
    );
    let Some(python) = run_driver("validate", &lines) else {
        return;
    };
    compare("transaction validation", &labels, &rust, &python);
}

// ---------------------------------------------------------------------------
// 3. Shares, rewards, payouts, difficulty and MMR on a mined chain
// ---------------------------------------------------------------------------

fn state_line(c: &MemChain) -> String {
    let ctx = c.context();
    format!(
        "1 {} {} {} {} {} {} {}",
        c.pool,
        c.accounts.len(),
        c.account_value(),
        c.utxos.len(),
        c.utxo_value(),
        expected_difficulty(&c.params, &ctx.history),
        hex::encode(ctx.mmr_root)
    )
}

#[test]
fn share_and_reward_rules_agree_with_the_python_reference_on_a_mined_chain() {
    const ROUNDS: u64 = 90;
    let mut chain = MemChain::new(Network::Devnet);
    let mut r = TestRng(0x5AA2_E500_2026_1204);
    let miners: Vec<Hash32> = (1..=6u8).map(|i| [i; 32]).collect();
    let mut lines =
        vec![json!({"k": "genesis", "time": chain.params.genesis_time, "d": 200}).to_string()];
    let mut labels = vec!["genesis".to_string()];
    let mut rust = vec![format!("1 {}", hex::encode(chain.tip().hash()))];
    let mut pending: Vec<BlockHeader> = Vec::new();
    let mut credited: Vec<BlockHeader> = Vec::new();
    let mut expired: Vec<BlockHeader> = Vec::new();
    let mut salt = 0u64;
    let mut rejected: BTreeMap<String, usize> = BTreeMap::new();
    let mut shares_credited = 0usize;
    let mut payouts = 0usize;
    let mut difficulties = std::collections::BTreeSet::new();

    for round in 0..ROUNDS {
        let h = chain.height() + 1;
        // Below 64 the share target is 1 and every header is a share: the
        // share miner of the test utilities would never return.
        assert!(
            expected_difficulty(&chain.params, &chain.history()) >= 64,
            "difficulty fell too low for this test"
        );
        for _ in 0..r.below(6) {
            salt += 1;
            let m = pick(&mut r, &miners);
            pending.push(chain.share(m, salt));
        }
        // Shares that can no longer be credited by the next block.
        let (old, live): (Vec<_>, Vec<_>) = pending.drain(..).partition(|s| s.height + 4 <= h);
        expired.extend(old);
        pending = live;
        let ts = {
            let step = pick(&mut r, &[1u64, 5, 20, 45, 60, 60, 60, 90, 130, 140]);
            let t = chain.tip().timestamp + step;
            if r.below(6) == 0 { chain.mtp() + 1 } else { t }
        };
        let m = pick(&mut r, &miners);

        // A block that must be rejected, offered to both and applied by neither.
        if round >= 6 && r.below(2) == 0 {
            let mut shares: Vec<BlockHeader> = Vec::new();
            let mut bad_ts = ts;
            let mut flip: Option<u8> = None;
            let kind = r.below(8);
            match kind {
                0 if !expired.is_empty() => shares.push(pick_ref(&mut r, &expired).clone()),
                1 if credited.iter().any(|s| s.height + 4 > h) => {
                    let recent: Vec<&BlockHeader> =
                        credited.iter().filter(|s| s.height + 4 > h).collect();
                    shares.push((*pick_ref(&mut r, &recent)).clone());
                }
                2 => shares.push(chain.headers[(h - 1 - r.below(3)) as usize].clone()),
                3 if !pending.is_empty() => {
                    // The right parent and height, another difficulty.
                    let mut s = pick_ref(&mut r, &pending).clone();
                    s.difficulty += 1;
                    chain.mine_share(&mut s);
                    shares.push(s);
                }
                4 if !pending.is_empty() => {
                    // A share that builds on something else.
                    let mut s = pick_ref(&mut r, &pending).clone();
                    s.prev[0] ^= 1;
                    chain.mine_share(&mut s);
                    shares.push(s);
                }
                5 => bad_ts = chain.mtp(),
                6 => flip = Some(0),
                7 => flip = Some(1),
                _ => {}
            }
            if !shares.is_empty() || bad_ts != ts || flip.is_some() {
                let mut b = chain.template_unchecked(m, shares, vec![], bad_ts);
                match flip {
                    Some(0) => b.header.payout_digest[3] ^= 1,
                    Some(_) => b.header.filter_hash[3] ^= 1,
                    None => {}
                }
                chain.mine(&mut b.header);
                let err = chain
                    .check(&b)
                    .expect_err("a block built to be invalid was accepted");
                *rejected.entry(err.to_string()).or_default() += 1;
                lines.push(
                    json!({"k": "blk", "apply": false, "hex": hex::encode(b.to_bytes())})
                        .to_string(),
                );
                labels.push(format!("invalid block at height {h}: {err}"));
                rust.push("0".into());
            }
        }

        // The valid block of this round.
        let include: Vec<BlockHeader> = pending
            .iter()
            .filter(|_| r.below(10) < 7)
            .cloned()
            .collect();
        let mut b = chain.template(m, include, vec![], ts).unwrap();
        chain.mine(&mut b.header);
        let fx = chain.accept(&b).unwrap();
        chain.check_supply().unwrap();
        shares_credited += fx.shares.len();
        payouts += fx.reward.payouts.len();
        difficulties.insert(b.header.difficulty);
        pending.retain(|s| !b.shares.contains(s));
        credited.extend(b.shares.iter().cloned());
        lines
            .push(json!({"k": "blk", "apply": true, "hex": hex::encode(b.to_bytes())}).to_string());
        labels.push(format!("block {h} with {} shares", b.shares.len()));
        rust.push(state_line(&chain));
    }
    eprintln!(
        "mined {ROUNDS} blocks: {shares_credited} shares credited, {payouts} payouts, {} distinct difficulties, rejected blocks: {rejected:?}",
        difficulties.len()
    );
    assert!(shares_credited > 100 && payouts > 50 && difficulties.len() > 20);
    assert!(
        rejected.len() >= 6,
        "the invalid blocks must reach several rules: {rejected:?}"
    );
    let Some(python) = run_driver("chain", &lines) else {
        return;
    };
    compare("chain", &labels, &rust, &python);
}

fn pick_ref<'a, T>(r: &mut TestRng, xs: &'a [T]) -> &'a T {
    &xs[r.below(xs.len() as u64) as usize]
}
