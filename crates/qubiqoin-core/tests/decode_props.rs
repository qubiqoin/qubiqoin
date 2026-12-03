// Derived from Genoryn Krypton (krypton-core/tests/decode_props.rs); see NOTICE.

//! Round trips and strictness of every decoder (specification section 1):
//! `decode(encode(x)) == x`; trailing bytes, truncation, out-of-range counts,
//! reserved bits and unknown enum values are rejected; a decoder never
//! panics, whatever the bytes; and whatever decodes re-encodes to the same
//! bytes (there is exactly one encoding of every object).

use proptest::prelude::*;
use qubiqoin_core::address::Address;
use qubiqoin_core::emission::MAX_SUPPLY;
use qubiqoin_core::filter::Filter;
use qubiqoin_core::params::{MAX_BLOCK_BYTES, MAX_POLICY_BYTES, MAX_TX_BYTES};
use qubiqoin_core::policy::{Branch, Policy};
use qubiqoin_core::testutil::TestRng;
use qubiqoin_core::tx::{
    AUTH_LEN, Auth, NameOp, OutPoint, TX_VERSION, Transaction, TxOut, Witness,
};
use qubiqoin_core::types::{Block, BlockHeader, HEADER_LEN};
use qubiqoin_core::{CoreError, Hash32};

// ---------------------------------------------------------------------------
// Generators
// ---------------------------------------------------------------------------

fn filled<const N: usize>(seed: u64) -> Box<[u8; N]> {
    let mut rng = TestRng(seed);
    let mut v = vec![0u8; N];
    for c in v.chunks_mut(8) {
        let w = rng.next_u64().to_le_bytes();
        c.copy_from_slice(&w[..c.len()]);
    }
    v.into_boxed_slice().try_into().unwrap()
}

/// An authorization with opaque key and signature bytes (they need not
/// verify for an encoding test).
fn synthetic_auth(seed: u64, key_index: u8, sighash_flag: u8) -> Auth {
    let mut key_bundle = filled(seed);
    key_bundle[0] = 0x01;
    Auth {
        key_index,
        sighash_flag,
        key_bundle,
        ml_sig: filled(seed ^ 0x1111),
        slh_sig: filled(seed ^ 0x2222),
    }
}

fn branch() -> impl Strategy<Value = Branch> {
    (
        prop::collection::btree_set(any::<[u8; 32]>(), 1..=16),
        any::<u8>(),
        prop::option::of(any::<[u8; 32]>()),
        prop::option::of(1u64..=u64::MAX),
        prop::option::of(1u64..=u64::MAX),
        prop::option::of(1u32..=u32::MAX),
    )
        .prop_map(|(keys, k, hashlock, after_height, after_time, older)| {
            let keys: Vec<Hash32> = keys.into_iter().collect();
            Branch {
                k: 1 + k % keys.len() as u8,
                keys,
                hashlock,
                after_height,
                after_time,
                older,
            }
        })
}

fn policy() -> impl Strategy<Value = Policy> {
    prop::collection::vec(branch(), 1..=8)
        .prop_filter_map("branches are distinct", |b| Policy::new(b).ok())
}

fn name() -> impl Strategy<Value = Vec<u8>> {
    "[a-z0-9]{1,6}(-[a-z0-9]{1,6}){0,4}"
        .prop_filter("3 to 32 bytes", |s| (3..=32).contains(&s.len()))
        .prop_map(String::into_bytes)
}

fn txout() -> impl Strategy<Value = TxOut> {
    let value = 0u64..=(MAX_SUPPLY / 8);
    let op = prop_oneof![
        any::<[u8; 32]>().prop_map(|salt| NameOp::Register { salt }),
        Just(NameOp::Update),
        Just(NameOp::Renew),
    ];
    prop_oneof![
        (value.clone(), any::<[u8; 32]>())
            .prop_map(|(value, commitment)| TxOut::Pay { value, commitment }),
        prop::collection::vec(any::<u8>(), 0..=80).prop_map(|payload| TxOut::Data { payload }),
        (value.clone(), any::<[u8; 32]>(), any::<[u8; 32]>()).prop_map(
            |(value, commitment, commit_hash)| TxOut::NameCommit {
                value,
                commitment,
                commit_hash
            }
        ),
        (value, any::<[u8; 32]>(), op, name(), any::<[u8; 32]>()).prop_map(
            |(value, commitment, op, name, target)| TxOut::Name {
                value,
                commitment,
                op,
                name,
                target
            }
        ),
    ]
}

fn auth() -> impl Strategy<Value = Auth> {
    (
        any::<u8>(),
        prop::sample::select(vec![0x01u8, 0x02, 0x03, 0x81, 0x82, 0x83]),
        any::<u64>(),
    )
        .prop_map(|(key_index, flag, seed)| synthetic_auth(seed, key_index, flag))
}

fn witness() -> impl Strategy<Value = Witness> {
    (
        prop_oneof![
            policy().prop_map(|p| p.encode()),
            prop::collection::vec(any::<u8>(), 0..=120),
        ],
        any::<u8>(),
        prop::option::of(any::<[u8; 32]>()),
        prop::collection::vec(auth(), 0..=2),
    )
        .prop_map(|(policy, branch, preimage, auths)| Witness {
            policy,
            branch,
            preimage,
            auths,
        })
}

fn transaction() -> impl Strategy<Value = Transaction> {
    (
        prop::collection::btree_set((any::<[u8; 32]>(), any::<u32>()), 1..=3),
        prop::collection::vec(txout(), 1..=4),
    )
        .prop_flat_map(|(ins, outs)| {
            let n = ins.len();
            (
                Just(ins),
                Just(outs),
                prop::collection::vec(witness(), n..=n),
            )
        })
        .prop_map(|(ins, outputs, mut witnesses)| {
            // SINGLE needs an output with the input's index.
            for (i, w) in witnesses.iter_mut().enumerate() {
                if i >= outputs.len() {
                    for a in w.auths.iter_mut() {
                        if a.sighash_flag & 0x7f == 0x03 {
                            a.sighash_flag = (a.sighash_flag & 0x80) | 0x01;
                        }
                    }
                }
            }
            Transaction {
                version: TX_VERSION,
                inputs: ins
                    .into_iter()
                    .map(|(txid, index)| OutPoint { txid, index })
                    .collect(),
                outputs,
                witnesses,
            }
        })
}

fn header() -> impl Strategy<Value = BlockHeader> {
    (
        any::<u16>(),
        any::<u64>(),
        any::<[[u8; 32]; 8]>(),
        any::<u64>(),
        any::<u128>(),
        any::<u64>(),
    )
        .prop_map(
            |(signal, height, h, timestamp, difficulty, nonce)| BlockHeader {
                version: ((signal as u32) << 16) | 1,
                height,
                prev: h[0],
                mmr_root: h[1],
                tx_root: h[2],
                witness_root: h[3],
                share_root: h[4],
                filter_hash: h[5],
                payout_digest: h[6],
                miner: h[7],
                timestamp,
                difficulty,
                nonce,
            },
        )
}

fn block() -> impl Strategy<Value = Block> {
    (
        header(),
        prop::collection::vec(header(), 0..=5),
        prop::collection::vec(transaction(), 0..=2),
    )
        .prop_map(|(header, mut shares, txs)| {
            shares.sort_by_key(|s| s.hash());
            shares.dedup_by_key(|s| s.hash());
            Block {
                header,
                shares,
                txs,
            }
        })
}

/// Positions to mutate or cut: every position near the start (where all
/// the structure is), every position near the end, and random ones between.
fn positions(len: usize, seed: u64, dense: usize, random: usize) -> Vec<usize> {
    let mut rng = TestRng(seed);
    let mut v: Vec<usize> = (0..len.min(dense)).collect();
    v.extend(len.saturating_sub(8)..len);
    if len > 0 {
        v.extend((0..random).map(|_| rng.below(len as u64) as usize));
    }
    v.sort_unstable();
    v.dedup();
    v
}

const FLIPS: [u8; 3] = [0x01, 0x80, 0xff];

// ---------------------------------------------------------------------------
// Properties
// ---------------------------------------------------------------------------

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn policy_roundtrip_and_strictness(p in policy()) {
        let bytes = p.encode();
        prop_assert!(bytes.len() <= MAX_POLICY_BYTES);
        prop_assert_eq!(bytes.len(), p.encoded_len());
        let d = Policy::decode(&bytes).unwrap();
        prop_assert_eq!(&d, &p);
        prop_assert_eq!(d.commitment(), p.commitment());
        // The constructor is idempotent: the branches are already canonical.
        prop_assert_eq!(&Policy::new(p.branches().to_vec()).unwrap(), &p);
        // Trailing bytes.
        let mut long = bytes.clone();
        long.push(0);
        prop_assert_eq!(Policy::decode(&long), Err(CoreError::Decode("trailing bytes")));
        // Truncation at every length.
        for cut in 0..bytes.len() {
            prop_assert!(Policy::decode(&bytes[..cut]).is_err(), "cut at {}", cut);
        }
        // Flipping any byte never panics; what still decodes is another
        // policy with exactly these bytes.
        for at in 0..bytes.len() {
            for flip in FLIPS {
                let mut m = bytes.clone();
                m[at] ^= flip;
                if let Ok(q) = Policy::decode(&m) {
                    prop_assert_eq!(q.encode(), m);
                    prop_assert_ne!(&q, &p);
                    prop_assert_ne!(q.commitment(), p.commitment());
                }
            }
        }
    }

    #[test]
    fn header_roundtrip_and_strictness(h in header()) {
        let bytes = h.to_bytes();
        prop_assert_eq!(bytes.len(), HEADER_LEN);
        prop_assert_eq!(&BlockHeader::from_bytes(&bytes).unwrap(), &h);
        let mut long = bytes.clone();
        long.push(0);
        prop_assert!(BlockHeader::from_bytes(&long).is_err());
        for cut in 0..bytes.len() {
            prop_assert!(BlockHeader::from_bytes(&bytes[..cut]).is_err());
        }
        for at in 0..bytes.len() {
            for flip in FLIPS {
                let mut m = bytes.clone();
                m[at] ^= flip;
                match BlockHeader::from_bytes(&m) {
                    Ok(q) => {
                        prop_assert!(q.version_is_valid());
                        prop_assert_eq!(q.to_bytes(), m);
                        prop_assert_ne!(q.hash(), h.hash());
                    }
                    // Only the low 16 bits of the version can make a
                    // 300-byte string undecodable.
                    Err(e) => {
                        prop_assert!(at < 2, "byte {} rejected: {}", at, e);
                        prop_assert_eq!(e, CoreError::Decode("unsupported header version"));
                    }
                }
            }
        }
    }

    #[test]
    fn txout_roundtrip_and_strictness(o in txout()) {
        let bytes = o.to_bytes();
        prop_assert_eq!(bytes.len(), o.encoded_len());
        prop_assert_eq!(&TxOut::from_bytes(&bytes).unwrap(), &o);
        let mut long = bytes.clone();
        long.push(0);
        prop_assert!(TxOut::from_bytes(&long).is_err());
        for cut in 0..bytes.len() {
            prop_assert!(TxOut::from_bytes(&bytes[..cut]).is_err());
        }
        for at in 0..bytes.len() {
            for flip in FLIPS {
                let mut m = bytes.clone();
                m[at] ^= flip;
                if let Ok(q) = TxOut::from_bytes(&m) {
                    prop_assert_eq!(q.to_bytes(), m);
                    prop_assert_ne!(&q, &o);
                }
            }
        }
    }

    #[test]
    fn decoders_never_panic_on_arbitrary_bytes(b in prop::collection::vec(any::<u8>(), 0..2048)) {
        if let Ok(p) = Policy::decode(&b) {
            prop_assert_eq!(p.encode(), b.clone());
        }
        if let Ok(h) = BlockHeader::from_bytes(&b) {
            prop_assert_eq!(h.to_bytes(), b.clone());
        }
        if let Ok(o) = TxOut::from_bytes(&b) {
            prop_assert_eq!(o.to_bytes(), b.clone());
        }
        if let Ok(t) = Transaction::from_bytes(&b) {
            prop_assert_eq!(t.to_bytes(), b.clone());
        }
        if let Ok(k) = Block::from_bytes(&b) {
            prop_assert_eq!(k.to_bytes(), b.clone());
        }
        let _ = Filter::decode(&b);
        let _ = OutPoint::from_bytes(&b);
    }

    #[test]
    fn address_decoder_never_panics(s in "\\PC{0,120}") {
        if let Ok(a) = Address::decode(&s) {
            prop_assert_eq!(a.encode(), s.to_ascii_lowercase());
        }
        let _ = qubiqoin_core::address::qid_parse(&s);
        let _ = qubiqoin_core::address::bech32m_decode(&s);
    }

    /// Random bytes behind a valid prefix reach deeper into the decoders
    /// than purely random input does.
    #[test]
    fn decoders_never_panic_behind_a_valid_prefix(
        tx in transaction(),
        cut in any::<prop::sample::Index>(),
        tail in prop::collection::vec(any::<u8>(), 0..300),
    ) {
        let bytes = tx.to_bytes();
        let mut m = bytes[..cut.index(bytes.len())].to_vec();
        m.extend_from_slice(&tail);
        if let Ok(t) = Transaction::from_bytes(&m) {
            prop_assert_eq!(t.to_bytes(), m.clone());
        }
        // The same bytes framed as the only transaction of a block.
        let mut b = vec![0u8; HEADER_LEN];
        b[0] = 1;
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&(m.len() as u32).to_le_bytes());
        b.extend_from_slice(&m);
        if let Ok(k) = Block::from_bytes(&b) {
            prop_assert_eq!(k.to_bytes(), b);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(40))]

    #[test]
    fn transaction_roundtrip_and_strictness(tx in transaction(), seed in any::<u64>()) {
        let bytes = tx.to_bytes();
        prop_assert!(tx.check_bounds().is_ok());
        prop_assert_eq!(bytes.len(), tx.encoded_len());
        let d = Transaction::from_bytes(&bytes).unwrap();
        prop_assert_eq!(&d, &tx);
        // Identifiers.
        let ids = tx.ids();
        prop_assert_eq!(ids.size, bytes.len());
        prop_assert_eq!(ids.txid, tx.txid());
        prop_assert_eq!(ids.wtxid, tx.wtxid());
        prop_assert_eq!(&bytes[..tx.base_len()], &tx.base_bytes()[..]);
        prop_assert_ne!(ids.txid, ids.wtxid);
        // Trailing bytes.
        let mut long = bytes.clone();
        long.push(0);
        prop_assert!(Transaction::from_bytes(&long).is_err());
        // Truncation.
        for cut in positions(bytes.len(), seed, 256, 96) {
            prop_assert!(Transaction::from_bytes(&bytes[..cut]).is_err(), "cut at {}", cut);
        }
        // Flipped bytes: never a panic; what decodes is a different
        // transaction with exactly these bytes that passes the bounds check.
        let mut m = bytes.clone();
        for at in positions(bytes.len(), seed ^ 0x55, 320, 160) {
            for flip in FLIPS {
                m[at] ^= flip;
                if let Ok(t) = Transaction::from_bytes(&m) {
                    prop_assert_eq!(&t.to_bytes(), &m);
                    prop_assert_ne!(&t, &tx);
                    prop_assert!(t.check_bounds().is_ok());
                    prop_assert_ne!(t.wtxid(), ids.wtxid);
                    // The txid changes exactly when the Base changed.
                    prop_assert_eq!(t.txid() != ids.txid, at < tx.base_len());
                }
                m[at] ^= flip;
            }
        }
        prop_assert_eq!(m, bytes);
    }

    #[test]
    fn block_roundtrip_and_strictness(b in block(), seed in any::<u64>()) {
        let bytes = b.to_bytes();
        prop_assert_eq!(bytes.len(), b.encoded_len());
        prop_assert!(bytes.len() <= MAX_BLOCK_BYTES);
        let d = Block::from_bytes(&bytes).unwrap();
        prop_assert_eq!(&d, &b);
        prop_assert_eq!(d.hash(), b.header.hash());
        let mut long = bytes.clone();
        long.push(0);
        prop_assert!(Block::from_bytes(&long).is_err());
        for cut in positions(bytes.len(), seed, 320, 64) {
            prop_assert!(Block::from_bytes(&bytes[..cut]).is_err(), "cut at {}", cut);
        }
        // Dense over the block header, the share count and the first share;
        // then the counts and the first bytes behind the share list; then
        // random positions.
        let after_shares = HEADER_LEN + 4 + b.shares.len() * HEADER_LEN;
        let mut at_list = positions(bytes.len(), seed ^ 0x77, 2 * HEADER_LEN + 4, 96);
        at_list.extend(after_shares..(after_shares + 64).min(bytes.len()));
        let mut m = bytes.clone();
        for at in at_list {
            for flip in FLIPS {
                m[at] ^= flip;
                if let Ok(k) = Block::from_bytes(&m) {
                    prop_assert_eq!(&k.to_bytes(), &m);
                    prop_assert_ne!(&k, &b);
                    // Whatever decodes has strictly ascending shares.
                    let hashes: Vec<Hash32> = k.shares.iter().map(|s| s.hash()).collect();
                    prop_assert!(hashes.windows(2).all(|w| w[0] < w[1]));
                }
                m[at] ^= flip;
            }
        }
        prop_assert_eq!(m, bytes);
    }
}

// ---------------------------------------------------------------------------
// Bounds, reserved values and unknown enum values, one at a time
// ---------------------------------------------------------------------------

fn single_owner_policy_bytes() -> Vec<u8> {
    Policy::single([0x44; 32]).unwrap().encode()
}

/// One input, one PAY output, a single-owner witness with one authorization.
fn baseline() -> Transaction {
    Transaction {
        version: TX_VERSION,
        inputs: vec![OutPoint {
            txid: [0x11; 32],
            index: 7,
        }],
        outputs: vec![TxOut::Pay {
            value: 1_000,
            commitment: [0x22; 32],
        }],
        witnesses: vec![Witness {
            policy: single_owner_policy_bytes(),
            branch: 0,
            preimage: None,
            auths: vec![synthetic_auth(1, 0, 0x01)],
        }],
    }
}

// Offsets inside the baseline encoding.
const OFF_VERSION: usize = 0;
const OFF_OUT_KIND: usize = 2 + 2 + 36 + 2;
const OFF_WITNESS: usize = OFF_OUT_KIND + 41;
const OFF_HAS_PREIMAGE: usize = OFF_WITNESS + 2 + 37 + 1;
const OFF_N_AUTH: usize = OFF_HAS_PREIMAGE + 1;
const OFF_FLAG: usize = OFF_N_AUTH + 1 + 1;
const OFF_PROFILE: usize = OFF_FLAG + 1;

fn decode_err(bytes: &[u8]) -> CoreError {
    match Transaction::from_bytes(bytes) {
        Err(e) => e,
        Ok(_) => panic!("decoded"),
    }
}

/// A transaction built in memory must be refused by the bounds check for the
/// same reason the decoder refuses its encoding.
fn refused(tx: &Transaction, why: &'static str) {
    assert_eq!(tx.check_bounds(), Err(CoreError::Invalid(why)));
    assert_eq!(decode_err(&tx.to_bytes()), CoreError::Decode(why));
}

#[test]
fn baseline_layout() {
    let tx = baseline();
    let b = tx.to_bytes();
    assert_eq!(b.len(), OFF_WITNESS + 2 + 37 + 3 + AUTH_LEN);
    assert_eq!(AUTH_LEN, 37_078);
    assert_eq!(b[OFF_VERSION..2], [1, 0]);
    assert_eq!(b[OFF_OUT_KIND], 0);
    assert_eq!(b[OFF_WITNESS..OFF_WITNESS + 2], [37, 0]);
    assert_eq!(b[OFF_HAS_PREIMAGE], 0);
    assert_eq!(b[OFF_N_AUTH], 1);
    assert_eq!(b[OFF_FLAG], 0x01);
    assert_eq!(b[OFF_PROFILE], 0x01);
    assert_eq!(Transaction::from_bytes(&b).unwrap(), tx);
    tx.check_bounds().unwrap();
}

#[test]
fn transaction_versions_and_counts() {
    for v in [0u16, 2, 3, 0x0100, 0x0101, u16::MAX] {
        let mut tx = baseline();
        tx.version = v;
        refused(&tx, "unsupported transaction version");
    }
    let mut tx = baseline();
    tx.inputs.clear();
    tx.witnesses.clear();
    refused(&tx, "transaction must have 1 to 65535 inputs");
    let mut tx = baseline();
    tx.outputs.clear();
    refused(&tx, "transaction must have 1 to 65535 outputs");
    // Witness count other than the input count: not expressible in bytes
    // (the decoder reads exactly n_in witnesses), refused in memory.
    let mut tx = baseline();
    tx.witnesses.clear();
    assert_eq!(
        tx.check_bounds(),
        Err(CoreError::Invalid(
            "transaction must have one witness per input"
        ))
    );
    assert_eq!(
        decode_err(&tx.to_bytes()),
        CoreError::Decode("unexpected end of input")
    );
    let mut tx = baseline();
    let w = tx.witnesses[0].clone();
    tx.witnesses.push(w);
    assert_eq!(
        tx.check_bounds(),
        Err(CoreError::Invalid(
            "transaction must have one witness per input"
        ))
    );
    assert_eq!(
        decode_err(&tx.to_bytes()),
        CoreError::Decode("trailing bytes")
    );
    // Duplicate inputs.
    let mut tx = baseline();
    let (i, w) = (tx.inputs[0], tx.witnesses[0].clone());
    tx.inputs.push(i);
    tx.witnesses.push(w);
    tx.outputs.push(TxOut::Data { payload: vec![] });
    refused(&tx, "duplicate input");
    // Same txid, another index: two different outpoints.
    tx.inputs[1].index += 1;
    tx.check_bounds().unwrap();
    assert_eq!(Transaction::from_bytes(&tx.to_bytes()).unwrap(), tx);
    // An input count larger than the data.
    let mut b = baseline().to_bytes();
    b[2..4].copy_from_slice(&u16::MAX.to_le_bytes());
    assert_eq!(decode_err(&b), CoreError::Decode("unexpected end of input"));
    let mut b = baseline().to_bytes();
    b[40..42].copy_from_slice(&u16::MAX.to_le_bytes());
    assert_eq!(decode_err(&b), CoreError::Decode("unexpected end of input"));
}

#[test]
fn every_unknown_output_kind_is_rejected() {
    let good = baseline().to_bytes();
    for kind in 0u8..=255 {
        let mut b = good.clone();
        b[OFF_OUT_KIND] = kind;
        let r = Transaction::from_bytes(&b);
        if kind >= 4 {
            assert_eq!(
                r,
                Err(CoreError::Decode("unknown output kind")),
                "kind {kind}"
            );
        } else if kind == 0 {
            assert!(r.is_ok());
        } else {
            // Another known kind over the bytes of a PAY output: the body
            // no longer parses to the same transaction.
            assert!(r.is_err() || r.unwrap() != baseline(), "kind {kind}");
        }
    }
}

fn with_output(o: TxOut) -> Transaction {
    let mut tx = baseline();
    tx.outputs = vec![o];
    tx
}

fn name_output(op: NameOp, name: &[u8]) -> TxOut {
    TxOut::Name {
        value: 5,
        commitment: [0x33; 32],
        op,
        name: name.to_vec(),
        target: [0x55; 32],
    }
}

#[test]
fn output_bounds() {
    // DATA: 0..=80 bytes.
    for len in [0usize, 1, 79, 80] {
        let tx = with_output(TxOut::Data {
            payload: vec![0xab; len],
        });
        assert_eq!(Transaction::from_bytes(&tx.to_bytes()).unwrap(), tx);
    }
    for len in 81usize..=255 {
        let tx = with_output(TxOut::Data {
            payload: vec![0xab; len],
        });
        refused(&tx, "DATA payload too long");
    }
    // Name operations 0..=2; every other op byte is rejected.
    let reg = with_output(name_output(NameOp::Register { salt: [9; 32] }, b"alice"));
    let b = reg.to_bytes();
    let off_op = OFF_OUT_KIND + 1 + 8 + 32;
    assert_eq!(b[off_op], 0);
    assert_eq!(Transaction::from_bytes(&b).unwrap(), reg);
    for op in 3u8..=255 {
        let mut m = b.clone();
        m[off_op] = op;
        assert_eq!(
            decode_err(&m),
            CoreError::Decode("unknown name operation"),
            "op {op}"
        );
    }
    for op in [NameOp::Update, NameOp::Renew] {
        let tx = with_output(name_output(op, b"alice"));
        assert_eq!(Transaction::from_bytes(&tx.to_bytes()).unwrap(), tx);
        // The salt exists only for op = 0.
        assert_eq!(
            tx.outputs[0].encoded_len() + 32,
            reg.outputs[0].encoded_len()
        );
    }
    // Name length 3..=32.
    for len in 0usize..=255 {
        let tx = with_output(name_output(NameOp::Update, &vec![b'a'; len]));
        if (3..=32).contains(&len) {
            assert_eq!(Transaction::from_bytes(&tx.to_bytes()).unwrap(), tx);
        } else {
            refused(&tx, "name length out of range");
        }
    }
    // Malformed names (section 9.1) of an acceptable length.
    for bad in [
        &b"Alice"[..],
        b"ALICE",
        b"-alice",
        b"alice-",
        b"al--ice",
        b"al.ice",
        b"al ice",
        b"alice\0",
        &[0xc3, 0xa9, b'a', b'b'],
        &[0xd0, 0xb0, 0xd0, 0xb1],
    ] {
        for op in [
            NameOp::Register { salt: [0; 32] },
            NameOp::Update,
            NameOp::Renew,
        ] {
            refused(&with_output(name_output(op, bad)), "malformed name");
        }
    }
}

#[test]
fn value_bounds() {
    let pay = |value| TxOut::Pay {
        value,
        commitment: [1; 32],
    };
    for kind in 0..3 {
        let out = |value: u64| match kind {
            0 => pay(value),
            1 => TxOut::NameCommit {
                value,
                commitment: [1; 32],
                commit_hash: [2; 32],
            },
            _ => TxOut::Name {
                value,
                commitment: [1; 32],
                op: NameOp::Update,
                name: b"abc".to_vec(),
                target: [3; 32],
            },
        };
        for ok in [0, 1, MAX_SUPPLY - 1, MAX_SUPPLY] {
            let tx = with_output(out(ok));
            assert_eq!(Transaction::from_bytes(&tx.to_bytes()).unwrap(), tx);
        }
        for bad in [MAX_SUPPLY + 1, u64::MAX / 2, u64::MAX - 1, u64::MAX] {
            refused(
                &with_output(out(bad)),
                "output value above the maximum supply",
            );
        }
    }
    // The sum: exactly MAX_SUPPLY is fine, one more is not, and a sum that
    // would wrap around u64 is not.
    let mut tx = baseline();
    tx.outputs = vec![pay(MAX_SUPPLY - 5), pay(5)];
    assert_eq!(Transaction::from_bytes(&tx.to_bytes()).unwrap(), tx);
    tx.outputs = vec![pay(MAX_SUPPLY - 5), pay(6)];
    refused(&tx, "output values above the maximum supply");
    tx.outputs = vec![pay(MAX_SUPPLY), pay(MAX_SUPPLY)];
    refused(&tx, "output values above the maximum supply");
    tx.outputs = vec![pay(MAX_SUPPLY); 9_000];
    assert!(MAX_SUPPLY.checked_mul(9_000).is_none());
    refused(&tx, "output values above the maximum supply");
    // DATA outputs carry no value.
    tx.outputs = vec![
        pay(MAX_SUPPLY),
        TxOut::Data {
            payload: vec![0xff; 80],
        },
    ];
    assert_eq!(Transaction::from_bytes(&tx.to_bytes()).unwrap(), tx);
    assert_eq!(tx.output_value(), Some(MAX_SUPPLY));
}

#[test]
fn witness_bounds_and_enums() {
    let good = baseline().to_bytes();
    // has_preimage: 0 or 1.
    for v in 2u8..=255 {
        let mut b = good.clone();
        b[OFF_HAS_PREIMAGE] = v;
        assert_eq!(
            decode_err(&b),
            CoreError::Decode("has_preimage must be 0 or 1"),
            "{v}"
        );
    }
    let mut tx = baseline();
    tx.witnesses[0].preimage = Some([7; 32]);
    let b = tx.to_bytes();
    assert_eq!(b[OFF_HAS_PREIMAGE], 1);
    assert_eq!(b.len(), good.len() + 32);
    assert_eq!(Transaction::from_bytes(&b).unwrap(), tx);
    // has_preimage = 1 without the 32 bytes shifts everything: not a transaction.
    let mut b = good.clone();
    b[OFF_HAS_PREIMAGE] = 1;
    assert!(Transaction::from_bytes(&b).is_err());

    // Sighash flag: exactly six values.
    for flag in 0u8..=255 {
        let mut b = good.clone();
        b[OFF_FLAG] = flag;
        let defined = matches!(flag, 0x01 | 0x02 | 0x03 | 0x81 | 0x82 | 0x83);
        match Transaction::from_bytes(&b) {
            Ok(t) => {
                assert!(defined, "flag {flag:#04x} decoded");
                assert_eq!(t.witnesses[0].auths[0].sighash_flag, flag);
            }
            Err(e) => {
                assert!(!defined, "flag {flag:#04x} rejected");
                assert_eq!(e, CoreError::Decode("undefined sighash flag"));
            }
        }
        let mut tx = baseline();
        tx.witnesses[0].auths[0].sighash_flag = flag;
        assert_eq!(tx.check_bounds().is_ok(), defined);
    }

    // Key profile: exactly 0x01.
    for profile in 0u8..=255 {
        let mut b = good.clone();
        b[OFF_PROFILE] = profile;
        let r = Transaction::from_bytes(&b);
        if profile == 0x01 {
            assert!(r.is_ok());
        } else {
            assert_eq!(
                r,
                Err(CoreError::Decode("unknown key profile")),
                "{profile:#04x}"
            );
            let mut tx = baseline();
            tx.witnesses[0].auths[0].key_bundle[0] = profile;
            assert_eq!(
                tx.check_bounds(),
                Err(CoreError::Invalid("unknown key profile"))
            );
        }
    }

    // SINGLE needs an output with the input's index.
    let mut tx = baseline();
    tx.inputs.push(OutPoint {
        txid: [0x12; 32],
        index: 0,
    });
    tx.witnesses.push(tx.witnesses[0].clone());
    for flag in [0x03u8, 0x83] {
        // Input 0 has output 0.
        tx.witnesses[0].auths[0].sighash_flag = flag;
        tx.witnesses[1].auths[0].sighash_flag = 0x01;
        assert_eq!(Transaction::from_bytes(&tx.to_bytes()).unwrap(), tx);
        // Input 1 has no output 1.
        tx.witnesses[1].auths[0].sighash_flag = flag;
        refused(&tx, "SINGLE without a matching output");
        // With a second output it does.
        let mut two = tx.clone();
        two.outputs.push(TxOut::Data { payload: vec![] });
        assert_eq!(Transaction::from_bytes(&two.to_bytes()).unwrap(), two);
    }

    // policy_len: at most 4538.
    let mut tx = baseline();
    tx.witnesses[0].policy = vec![0; MAX_POLICY_BYTES];
    assert_eq!(Transaction::from_bytes(&tx.to_bytes()).unwrap(), tx);
    tx.witnesses[0].policy = vec![0; MAX_POLICY_BYTES + 1];
    refused(&tx, "policy too large");
    // The policy is opaque to the decoder: empty or garbage decodes here and
    // fails input validation.
    let mut tx = baseline();
    tx.witnesses[0].policy = vec![];
    assert_eq!(Transaction::from_bytes(&tx.to_bytes()).unwrap(), tx);
    tx.witnesses[0].policy = vec![0xff; 50];
    assert_eq!(Transaction::from_bytes(&tx.to_bytes()).unwrap(), tx);

    // n_auth has no bound in the format: zero decodes (and fails input
    // validation, which requires exactly k >= 1).
    let mut tx = baseline();
    tx.witnesses[0].auths.clear();
    let b = tx.to_bytes();
    assert_eq!(b.len(), OFF_N_AUTH + 1);
    assert_eq!(b[OFF_N_AUTH], 0);
    assert_eq!(Transaction::from_bytes(&b).unwrap(), tx);
    // A count larger than the data.
    let mut b = good.clone();
    b[OFF_N_AUTH] = 2;
    assert_eq!(decode_err(&b), CoreError::Decode("unexpected end of input"));
    b[OFF_N_AUTH] = 255;
    assert_eq!(decode_err(&b), CoreError::Decode("unexpected end of input"));
}

#[test]
fn transaction_size_limit() {
    // 28 authorizations fit in 1,048,576 bytes; 29 do not.
    let mut tx = baseline();
    tx.witnesses[0].auths = (0..28).map(|i| synthetic_auth(i, i as u8, 0x01)).collect();
    let b = tx.to_bytes();
    assert!(b.len() <= MAX_TX_BYTES);
    assert_eq!(Transaction::from_bytes(&b).unwrap(), tx);
    tx.witnesses[0].auths.push(synthetic_auth(99, 28, 0x01));
    let b = tx.to_bytes();
    assert!(b.len() > MAX_TX_BYTES);
    assert_eq!(b.len(), tx.encoded_len());
    refused(&tx, "transaction too large");
    // Exactly at the limit: pad with DATA outputs.
    let mut tx = baseline();
    tx.witnesses[0].auths = (0..28).map(|i| synthetic_auth(i, i as u8, 0x01)).collect();
    while tx.encoded_len() + 82 <= MAX_TX_BYTES {
        tx.outputs.push(TxOut::Data {
            payload: vec![0; 80],
        });
    }
    let rest = MAX_TX_BYTES - tx.encoded_len();
    assert!((2..84).contains(&rest), "{rest}");
    tx.outputs.push(TxOut::Data {
        payload: vec![0; rest - 2],
    });
    assert_eq!(tx.encoded_len(), MAX_TX_BYTES);
    assert_eq!(Transaction::from_bytes(&tx.to_bytes()).unwrap(), tx);
    // One byte more.
    if let Some(TxOut::Data { payload }) = tx.outputs.last_mut() {
        payload.push(0);
    }
    assert_eq!(tx.encoded_len(), MAX_TX_BYTES + 1);
    refused(&tx, "transaction too large");
}

#[test]
fn block_framing() {
    let mut header = vec![0u8; HEADER_LEN];
    header[0] = 1;
    let tx = baseline().to_bytes();
    let framed = |len: u32, body: &[u8]| {
        let mut b = header.clone();
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&len.to_le_bytes());
        b.extend_from_slice(body);
        b
    };
    let good = framed(tx.len() as u32, &tx);
    let block = Block::from_bytes(&good).unwrap();
    assert_eq!(block.txs, vec![baseline()]);
    assert_eq!(block.to_bytes(), good);
    // The length prefix is exactly the length of the transaction.
    assert!(Block::from_bytes(&framed(tx.len() as u32 - 1, &tx)).is_err());
    assert!(Block::from_bytes(&framed(tx.len() as u32 + 1, &tx)).is_err());
    let mut padded = tx.clone();
    padded.push(0);
    assert_eq!(
        Block::from_bytes(&framed(padded.len() as u32, &padded)),
        Err(CoreError::Decode("trailing bytes"))
    );
    // A length prefix above the transaction size limit.
    assert_eq!(
        Block::from_bytes(&framed(MAX_TX_BYTES as u32 + 1, &tx)),
        Err(CoreError::Decode("length exceeds limit"))
    );
    assert_eq!(
        Block::from_bytes(&framed(u32::MAX, &tx)),
        Err(CoreError::Decode("length exceeds limit"))
    );
    // A transaction count larger than the data.
    let mut b = header.clone();
    b.extend_from_slice(&0u32.to_le_bytes());
    b.extend_from_slice(&2u32.to_le_bytes());
    b.extend_from_slice(&(tx.len() as u32).to_le_bytes());
    b.extend_from_slice(&tx);
    assert!(Block::from_bytes(&b).is_err());
    // An invalid transaction inside a block makes the block undecodable.
    let mut bad_tx = tx.clone();
    bad_tx[OFF_OUT_KIND] = 9;
    assert_eq!(
        Block::from_bytes(&framed(bad_tx.len() as u32, &bad_tx)),
        Err(CoreError::Decode("unknown output kind"))
    );
    // Every header version that does not satisfy version & 0xFFFF == 1.
    for v in [0u32, 2, 0x0001_0000, 0x0000_0101, 0xffff_fffe, u32::MAX] {
        let mut b = good.clone();
        b[..4].copy_from_slice(&v.to_le_bytes());
        assert_eq!(
            Block::from_bytes(&b),
            Err(CoreError::Decode("unsupported header version")),
            "{v:#010x}"
        );
    }
    for v in [1u32, 0x0001_0001, 0xffff_0001] {
        let mut b = good.clone();
        b[..4].copy_from_slice(&v.to_le_bytes());
        assert_eq!(Block::from_bytes(&b).unwrap().header.version, v);
    }
}
