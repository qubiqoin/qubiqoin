//! `qubiqoin-core`: transactions, witnesses, outputs (specification
//! section 5) and what validation does with a decoded transaction.

use super::common::{EmptyView, Gen, MatchingView, devnet};
use crate::alloc::{self, Bound};
use crate::rng::Rng;
use crate::{prop, prop_eq};
use qubiqoin_core::codec::{Reader, Writer};
use qubiqoin_core::consensus::{TxContext, TxOverlay, check_tx};
use qubiqoin_core::emission::MAX_SUPPLY;
use qubiqoin_core::names::{is_valid_name, name_fee};
use qubiqoin_core::params::{MAX_POLICY_BYTES, MAX_TX_BYTES};
use qubiqoin_core::policy::Policy;
use qubiqoin_core::sighash::{SighashCache, SighashFlag};
use qubiqoin_core::tx::{
    AUTH_LEN, Auth, MIN_TX_LEN, NameOp, OUTPOINT_LEN, OutPoint, Transaction, TxOut, Witness,
};
use qubiqoin_core::{CoreError, Hash32};
use qubiqoin_crypto::domains;
use qubiqoin_crypto::hash::tagged;
use qubiqoin_crypto::pqdual::{KEY_BUNDLE_LEN, ML_SIG_LEN, SLH_SIG_LEN};

/// A decoded transaction holds, per wire byte, at most: an output of 2 wire
/// bytes as a `TxOut` value (the largest factor), a witness of 5 wire bytes
/// as a `Witness` value, an authorization as three boxes. 96 bytes per wire
/// byte covers the largest of these on a 64-bit target; the fixed part
/// covers the vectors themselves.
pub const TX_ALLOC: Bound = Bound::new(96, 16 * 1024);

/// Everything that must hold for a transaction the strict decoder returned
/// for `bytes`.
pub fn check_decoded_tx(tx: &Transaction, bytes: &[u8]) {
    let enc = tx.to_bytes();
    prop_eq!(
        enc.as_slice(),
        bytes,
        "Transaction::from_bytes accepted a non-canonical encoding (consensus split)"
    );
    prop!(
        tx.encoded_len() == bytes.len() && tx.size() == bytes.len(),
        "Transaction::encoded_len {} != {} bytes decoded",
        tx.encoded_len(),
        bytes.len()
    );
    prop!(
        bytes.len() >= MIN_TX_LEN,
        "a transaction shorter than MIN_TX_LEN decoded"
    );
    prop!(
        bytes.len() <= MAX_TX_BYTES,
        "a transaction above MAX_TX_BYTES decoded"
    );
    prop!(
        tx.check_bounds().is_ok(),
        "from_bytes returned a transaction that check_bounds rejects: {:?}",
        tx.check_bounds()
    );
    // Identifiers: three code paths.
    let ids = tx.ids();
    prop_eq!(ids.txid, tx.txid(), "ids().txid != txid()");
    prop_eq!(ids.wtxid, tx.wtxid(), "ids().wtxid != wtxid()");
    prop!(
        ids.size == bytes.len(),
        "ids().size is not the encoded size"
    );
    let base_len = tx.base_len();
    prop!(base_len <= bytes.len(), "base_len beyond the encoding");
    prop_eq!(
        tagged(domains::TXID, bytes.get(..base_len).unwrap_or(&[])),
        ids.txid,
        "txid is not the hash of the base bytes of the input"
    );
    prop_eq!(
        tagged(domains::WTXID, bytes),
        ids.wtxid,
        "wtxid is not the hash of the input"
    );
    prop_eq!(
        tx.base_bytes().as_slice(),
        bytes.get(..base_len).unwrap_or(&[]),
        "base_bytes"
    );
    let again = Transaction::from_bytes(&enc);
    prop!(
        again.as_ref() == Ok(tx),
        "decode(encode(decode(x))) is not the same transaction"
    );
    // Every part round-trips on its own.
    for o in &tx.outputs {
        let ob = o.to_bytes();
        prop!(ob.len() == o.encoded_len(), "TxOut::encoded_len");
        prop!(
            TxOut::from_bytes(&ob).as_ref() == Ok(o),
            "TxOut does not round-trip"
        );
        prop!(
            o.value() <= MAX_SUPPLY,
            "an output above the supply decoded"
        );
        if let TxOut::Name { name, .. } = o {
            prop!(is_valid_name(name), "a malformed name decoded");
        }
    }
    for i in &tx.inputs {
        prop!(
            OutPoint::from_bytes(&i.to_bytes()) == Ok(*i),
            "OutPoint does not round-trip"
        );
    }
    prop!(tx.witnesses.len() == tx.inputs.len(), "witness count");
    for w in &tx.witnesses {
        prop!(
            w.policy.len() <= MAX_POLICY_BYTES,
            "policy above the limit decoded"
        );
        let mut ww = Writer::default();
        w.encode(&mut ww);
        prop!(ww.0.len() == w.encoded_len(), "Witness::encoded_len");
        // The policy is opaque to the decoder; if it is a policy it has one
        // encoding.
        if let Ok(p) = Policy::decode(&w.policy) {
            prop_eq!(
                p.encode(),
                w.policy,
                "Policy::decode accepted a non-canonical policy"
            );
        }
        for a in &w.auths {
            prop!(a.flag().is_some(), "undefined sighash flag decoded");
            let _ = a.key_id();
            let _ = format!("{a:?}");
        }
    }
    let _ = name_fee(tx);
    let _ = tx.output_value();
    let _ = format!("{:?}", tx.outputs);

    // The signature hash never panics and binds the flag.
    let p = devnet();
    let view = MatchingView::for_tx(tx, MAX_SUPPLY / 2, 1);
    let spent = view.spent();
    if let Ok(cache) = SighashCache::new(p.domain(), tx, &spent) {
        for i in 0..tx.inputs.len().min(3) {
            let mut seen: Vec<Hash32> = Vec::new();
            for flag in SighashFlag::EVERY {
                if let Ok(m) = cache.message(i, flag, 0) {
                    prop!(
                        !seen.contains(&m),
                        "two sighash flags give the same message"
                    );
                    seen.push(m);
                    let pre = cache.preimage(i, flag, 0);
                    prop!(pre.is_ok(), "message() succeeded but preimage() failed");
                }
            }
        }
    } else {
        panic!("PROPERTY VIOLATED: SighashCache::new refused one spent output per input");
    }
    prop!(
        SighashCache::new(p.domain(), tx, &[]).is_err(),
        "SighashCache::new accepted no spent outputs"
    );

    // Validation against an empty state: an input cannot exist.
    let ctx = TxContext::new(p, 100, 1_900_000_000);
    let overlay = TxOverlay::new();
    prop!(
        check_tx(&ctx, &EmptyView, &overlay, tx).is_err(),
        "check_tx accepted a transaction whose inputs do not exist"
    );
    // Validation against a state made to match: goes as deep as the
    // transaction allows. It must not panic, and a transaction it accepts
    // has valid signatures or is refused by `verify_signatures`.
    if let Ok(pending) = check_tx(&ctx, &view, &overlay, tx)
        && pending.signature_count() <= 2
    {
        let _ = pending.verify_signatures(tx);
    }
}

/// `Transaction::from_bytes` on raw bytes.
pub fn tx_decode(data: &[u8]) {
    let (res, used) = alloc::measured(|| Transaction::from_bytes(data));
    alloc::check("Transaction::from_bytes", data.len(), used, TX_ALLOC);
    match res {
        Ok(tx) => check_decoded_tx(&tx, data),
        Err(CoreError::Decode(_)) => {}
        Err(e) => panic!("PROPERTY VIOLATED: from_bytes failed with a non-decode error: {e}"),
    }
}

// ---- Structured transactions ----

fn gen_value(g: &mut Gen) -> u64 {
    match g.range(0, 9) {
        0 => 0,
        1 => MAX_SUPPLY,
        2 => MAX_SUPPLY + 1,
        3 => u64::MAX,
        _ => g.u64() % (MAX_SUPPLY / 8),
    }
}

pub fn gen_name(g: &mut Gen) -> Vec<u8> {
    let len = g.range(0, 34);
    if g.chance(1, 8) {
        return g.bytes(len.max(1));
    }
    const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789--";
    (0..len)
        .map(|_| {
            ALPHABET
                .get(g.range(0, ALPHABET.len() - 1))
                .copied()
                .unwrap_or(b'a')
        })
        .collect()
}

pub fn gen_txout(g: &mut Gen) -> TxOut {
    match g.range(0, 9) {
        0..=4 => TxOut::Pay {
            value: gen_value(g),
            commitment: g.hash(),
        },
        5 => {
            let max = if g.chance(1, 8) { 90 } else { 80 };
            TxOut::Data {
                payload: g.bytes(max),
            }
        }
        6 => TxOut::NameCommit {
            value: gen_value(g),
            commitment: g.hash(),
            commit_hash: g.hash(),
        },
        _ => TxOut::Name {
            value: gen_value(g),
            commitment: g.hash(),
            op: match g.range(0, 2) {
                0 => NameOp::Register { salt: g.hash() },
                1 => NameOp::Update,
                _ => NameOp::Renew,
            },
            name: gen_name(g),
            target: g.hash(),
        },
    }
}

pub fn gen_auth(g: &mut Gen, rng: &mut Rng) -> Auth {
    const FLAGS: [u8; 6] = [0x01, 0x02, 0x03, 0x81, 0x82, 0x83];
    let sighash_flag = if g.chance(7, 8) {
        FLAGS.get(g.range(0, 5)).copied().unwrap_or(1)
    } else {
        g.u8()
    };
    let mut key_bundle = Box::new([0u8; KEY_BUNDLE_LEN]);
    rng.fill(key_bundle.as_mut());
    if let Some(profile) = key_bundle.first_mut() {
        *profile = if g.chance(7, 8) { 1 } else { g.u8() };
    }
    let mut ml_sig = Box::new([0u8; ML_SIG_LEN]);
    rng.fill(ml_sig.as_mut());
    let mut slh_sig = Box::new([0u8; SLH_SIG_LEN]);
    rng.fill(slh_sig.as_mut());
    Auth {
        key_index: g.u8(),
        sighash_flag,
        key_bundle,
        ml_sig,
        slh_sig,
    }
}

pub fn gen_witness(g: &mut Gen, rng: &mut Rng) -> Witness {
    let policy = match g.range(0, 15) {
        0 => rng.bytes(MAX_POLICY_BYTES + 1),
        1 => rng.bytes(MAX_POLICY_BYTES),
        2..=8 => super::core_policy::gen_policy_bytes(g),
        _ => g.bytes(80),
    };
    let preimage = if g.bool() { Some(g.hash()) } else { None };
    let n_auth = g.range(0, 2);
    Witness {
        policy,
        branch: g.u8() % 9,
        preimage,
        auths: (0..n_auth).map(|_| gen_auth(g, rng)).collect(),
    }
}

pub fn gen_tx(g: &mut Gen) -> Transaction {
    let mut rng = g.rng();
    let version = if g.chance(15, 16) { 1 } else { g.u16() };
    let n_in = if g.chance(1, 16) { 0 } else { g.range(1, 4) };
    let mut inputs: Vec<OutPoint> = (0..n_in)
        .map(|_| OutPoint {
            txid: g.hash(),
            index: g.u32(),
        })
        .collect();
    if n_in >= 2 && g.chance(1, 8) {
        // A duplicate input.
        if let Some(first) = inputs.first().copied()
            && let Some(last) = inputs.last_mut()
        {
            *last = first;
        }
    }
    let n_out = if g.chance(1, 16) { 0 } else { g.range(1, 5) };
    let outputs: Vec<TxOut> = (0..n_out).map(|_| gen_txout(g)).collect();
    let n_wit = match g.range(0, 15) {
        0 => n_in.saturating_sub(1),
        1 => n_in + 1,
        _ => n_in,
    };
    let witnesses = (0..n_wit).map(|_| gen_witness(g, &mut rng)).collect();
    Transaction {
        version,
        inputs,
        outputs,
        witnesses,
    }
}

/// A transaction built in memory: `check_bounds` and the decoder must agree.
pub fn tx_structured(data: &[u8]) {
    let mut g = Gen::new(data);
    let tx = gen_tx(&mut g);
    let bytes = tx.to_bytes();
    match tx.check_bounds() {
        Ok(()) => {
            prop!(
                bytes.len() == tx.encoded_len(),
                "encoded_len of an in-memory transaction"
            );
            let (res, used) = alloc::measured(|| Transaction::from_bytes(&bytes));
            alloc::check("Transaction::from_bytes", bytes.len(), used, TX_ALLOC);
            match res {
                Ok(d) => {
                    prop_eq!(
                        d,
                        tx,
                        "decode(encode(x)) != x for a transaction within bounds"
                    );
                    check_decoded_tx(&d, &bytes);
                }
                Err(e) => panic!(
                    "PROPERTY VIOLATED: check_bounds accepts a transaction that from_bytes refuses: {e}"
                ),
            }
        }
        Err(CoreError::Invalid(_)) => {
            // "Exactly the transactions that pass are the ones from_bytes
            // can return."
            if let Ok(d) = Transaction::from_bytes(&bytes) {
                prop!(
                    d != tx,
                    "from_bytes returned a transaction that check_bounds rejects"
                );
                check_decoded_tx(&d, &d.to_bytes());
            }
        }
        Err(e) => panic!("PROPERTY VIOLATED: check_bounds failed with {e}"),
    }
}

/// Witness, authorization, output and outpoint decoders on the same bytes.
pub fn witness_decode(data: &[u8]) {
    // Witness.
    let (res, used) = alloc::measured(|| {
        let mut r = Reader::new(data);
        Witness::decode(&mut r).map(|w| (w, r.position()))
    });
    alloc::check("Witness::decode", data.len(), used, Bound::new(4, 4096));
    if let Ok((w, consumed)) = res {
        let mut out = Writer::default();
        w.encode(&mut out);
        prop_eq!(
            out.0.as_slice(),
            data.get(..consumed).unwrap_or(&[]),
            "Witness::decode accepted a non-canonical encoding"
        );
        prop!(w.encoded_len() == consumed, "Witness::encoded_len");
        prop!(
            w.auths.len() * AUTH_LEN <= data.len(),
            "more authorizations than the input holds"
        );
        let mut r = Reader::new(&out.0);
        prop!(
            Witness::decode(&mut r).as_ref() == Ok(&w),
            "Witness does not round-trip"
        );
        prop!(r.finish().is_ok(), "Witness re-decoding left bytes");
    }
    // One authorization.
    let mut r = Reader::new(data);
    if let Ok(a) = Auth::decode(&mut r) {
        let mut out = Writer::default();
        a.encode(&mut out);
        prop_eq!(
            out.0.as_slice(),
            data.get(..AUTH_LEN).unwrap_or(&[]),
            "Auth::decode accepted a non-canonical encoding"
        );
        prop!(a.flag().is_some() && a.profile() == 1, "Auth rules");
    }
    // One output.
    let (res, used) = alloc::measured(|| TxOut::from_bytes(data));
    alloc::check("TxOut::from_bytes", data.len(), used, Bound::new(2, 256));
    if let Ok(o) = res {
        prop_eq!(
            o.to_bytes().as_slice(),
            data,
            "TxOut::from_bytes accepted a non-canonical encoding"
        );
        prop!(o.encoded_len() == data.len(), "TxOut::encoded_len");
        prop!(o.value() <= MAX_SUPPLY, "output above the supply");
        prop!(
            o.is_spendable() == o.commitment().is_some(),
            "spendable without a commitment"
        );
        let _ = o.kind();
    }
    // One outpoint.
    if let Ok(o) = OutPoint::from_bytes(data) {
        prop!(
            data.len() == OUTPOINT_LEN,
            "an outpoint of another length decoded"
        );
        prop_eq!(o.to_bytes().as_slice(), data, "OutPoint is not canonical");
    }
}
