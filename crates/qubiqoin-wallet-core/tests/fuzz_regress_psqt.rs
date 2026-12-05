//! Regression tests for findings of the fuzzing of 2026-12-04
//! (`docs/audit/2026-12-04-fuzzing.md`, harness in `fuzz/`).
//!
//! A test marked `#[ignore = "QBQ-F-n: ..."]` fails today: it states what
//! must hold once the finding is fixed. Remove the attribute with the fix.
//! Run the ignored ones with
//! `cargo test -p qubiqoin-wallet-core --test fuzz_regress_psqt -- --ignored`.

use qubiqoin_core::policy::Policy;
use qubiqoin_core::tx::{OutPoint, Transaction, TxOut};
use qubiqoin_wallet_core::psqt::{PSQT_MAGIC, Psqt, PsqtInput, PsqtOutput};

/// Offset of the `u32` length of the base transaction: magic, version,
/// domain.
const BASE_LEN_AT: usize = PSQT_MAGIC.len() + 1 + 32;

/// A small well-formed PSQT: one input under a single-owner policy, one
/// PAY output, nothing signed.
fn sample() -> Psqt {
    let policy = Policy::single([7; 32]).unwrap();
    let spent = TxOut::Pay {
        value: 1_000,
        commitment: policy.commitment(),
    };
    let tx = Transaction {
        version: 1,
        inputs: vec![OutPoint {
            txid: [1; 32],
            index: 0,
        }],
        outputs: vec![TxOut::Pay {
            value: 900,
            commitment: [2; 32],
        }],
        witnesses: vec![],
    };
    Psqt::create(
        [9; 32],
        tx,
        vec![PsqtInput::new(spent, 1, false, policy.encode(), 0)],
        vec![PsqtOutput::default()],
    )
    .unwrap()
}

/// The encoding of `psqt` with `extra` appended to its base transaction
/// (and the base length adjusted).
fn with_bytes_after_the_base(psqt: &Psqt, extra: &[u8]) -> Vec<u8> {
    let canonical = psqt.to_bytes();
    let base_len =
        u32::from_le_bytes(canonical[BASE_LEN_AT..BASE_LEN_AT + 4].try_into().unwrap()) as usize;
    let base_end = BASE_LEN_AT + 4 + base_len;
    let mut out = canonical[..BASE_LEN_AT].to_vec();
    out.extend_from_slice(&((base_len + extra.len()) as u32).to_le_bytes());
    out.extend_from_slice(&canonical[BASE_LEN_AT + 4..base_end]);
    out.extend_from_slice(extra);
    out.extend_from_slice(&canonical[base_end..]);
    out
}

/// The canonical encoding round-trips (holds today; the baseline of the
/// tests below).
#[test]
fn the_canonical_encoding_round_trips() {
    let psqt = sample();
    let bytes = psqt.to_bytes();
    let decoded = Psqt::from_bytes(&bytes).unwrap();
    assert_eq!(decoded, psqt);
    assert_eq!(decoded.to_bytes(), bytes);
}

/// QBQ-F-1. `Psqt::from_bytes` decodes the base transaction by appending
/// five zero bytes per input to it (an empty witness each) and calling
/// `Transaction::from_bytes`. Bytes after the last output of the base are
/// then read as the start of the first witness: one byte `0x01` followed by
/// the five zeros is a witness with a one-byte policy. The decoder accepts
/// it and drops the witness, so the PSQT that comes back re-encodes without
/// the extra byte: two different byte strings decode to the same PSQT,
/// against "Exactly one byte string decodes to a given PSQT"
/// (`Psqt::from_bytes`, docs/spec/psqt.md).
#[test]
#[ignore = "QBQ-F-1: Psqt::from_bytes accepts bytes after the base transaction (non-canonical encoding)"]
fn fuzz_regress_qbq_f_1_bytes_after_the_base_are_refused() {
    let psqt = sample();
    let canonical = psqt.to_bytes();
    // One byte: read as `policy_len = 1` with the appended zeros.
    for extra in [&[0x01u8][..], &[0x02, 0x00, 0xaa, 0xbb][..]] {
        let forged = with_bytes_after_the_base(&psqt, extra);
        assert_ne!(forged, canonical);
        if let Ok(decoded) = Psqt::from_bytes(&forged) {
            panic!(
                "a PSQT with {} bytes after its base transaction decoded (to the same PSQT: {}); its encoding is {} bytes, the input was {}",
                extra.len(),
                decoded == psqt,
                decoded.to_bytes().len(),
                forged.len()
            );
        }
    }
}

/// QBQ-F-2 (the input; the allocation itself is measured by the fuzzing
/// harness, see below). A PSQT whose base claims 65,535 inputs in a base of
/// four bytes is refused, as it must be. Before refusing it the decoder
/// reserves and zero-fills `base_len + 5 * 65,535` bytes (about 328 kB for
/// this input of 46 bytes). Nothing observable through the API changes with
/// the fix, so this test passes before and after it; the bound is asserted
/// with a counting allocator by
/// `QBQ_FUZZ_STRICT=1 cargo test --release -p qbq-fuzz-stable -- psqt_decode`
/// in `fuzz/` (this crate's tests have no counting allocator, and writing
/// one needs `unsafe`).
#[test]
fn fuzz_regress_qbq_f_2_a_base_that_claims_65535_inputs_is_refused() {
    let mut bytes = PSQT_MAGIC.to_vec();
    bytes.push(1); // version
    bytes.extend_from_slice(&[9; 32]); // domain
    bytes.extend_from_slice(&4u32.to_le_bytes()); // base length
    bytes.extend_from_slice(&1u16.to_le_bytes()); // transaction version
    bytes.extend_from_slice(&u16::MAX.to_le_bytes()); // n_in
    assert_eq!(bytes.len(), 46);
    assert!(Psqt::from_bytes(&bytes).is_err());
}
