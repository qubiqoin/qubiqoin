//! Security audit 2026-12-04, PQ-DUAL-v1 (specification section 3).
//!
//! Tests of properties that hold; they stay enabled. They need SLH-DSA
//! signing and tens of thousands of verifications, so they are ignored in
//! builds with debug assertions: run with `cargo test --release`.
//!
//! * No single bit of the ML-DSA-87 signature and no byte of the SLH-DSA
//!   signature can be changed without invalidating the authorization (a third
//!   party cannot produce a second valid witness, so `wtxid` is not
//!   malleable by flipping signature bits).
//! * Verification of arbitrary bytes returns `false` and never panics.
//! * Secret types print nothing of their secrets.

use qubiqoin_crypto::hash::{shake, tagged};
use qubiqoin_crypto::pqdual::{
    AuthSignatures, KEY_BUNDLE_LEN, KeyBundle, ML_SIG_LEN, NodeIdentityKey, SEED_LEN, SLH_SIG_LEN,
    SecretBundle, verify_auth, verify_node_identity, verify_release,
};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

const SEED: [u8; SEED_LEN] = [0x5c; SEED_LEN];

struct Signed {
    bundle: KeyBundle,
    a: [u8; 32],
    auth: AuthSignatures,
}

fn signed() -> &'static Signed {
    static S: OnceLock<Signed> = OnceLock::new();
    S.get_or_init(|| {
        let key = SecretBundle::from_seed(&SEED);
        let a = tagged("Qubiqoin/audit/message", b"2026-12-04");
        let auth = key.sign_auth(&a).unwrap();
        let bundle = key.public();
        assert!(verify_auth(
            &bundle,
            &a,
            auth.ml_sig.as_ref(),
            auth.slh_sig.as_ref()
        ));
        Signed { bundle, a, auth }
    })
}

/// Runs `check(i)` for every `i < n` on all cores; returns the indexes for
/// which it returned `true`.
fn find_all(n: usize, check: impl Fn(usize) -> bool + Sync) -> Vec<usize> {
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, |t| t.get());
    let mut hits: Vec<usize> = std::thread::scope(|sc| {
        let handles: Vec<_> = (0..threads)
            .map(|_| {
                sc.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        if i >= n {
                            return mine;
                        }
                        if check(i) {
                            mine.push(i);
                        }
                    }
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap())
            .collect()
    });
    hits.sort_unstable();
    hits
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow: run with cargo test --release")]
fn every_single_bit_of_the_ml_dsa_signature_matters() {
    let s = signed();
    let still_valid = find_all(ML_SIG_LEN * 8, |bit| {
        let mut sig = s.auth.ml_sig.to_vec();
        sig[bit / 8] ^= 1 << (bit % 8);
        verify_auth(&s.bundle, &s.a, &sig, s.auth.slh_sig.as_ref())
    });
    assert!(
        still_valid.is_empty(),
        "ML-DSA-87 signature bits that can be flipped without invalidating it: {still_valid:?}"
    );
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow: run with cargo test --release")]
fn every_byte_of_the_slh_dsa_signature_matters() {
    let s = signed();
    // One bit in every byte (which bit depends on the position), plus every
    // bit of the randomizer R and of the last 64 bytes.
    let mut flips: Vec<(usize, u8)> = (0..SLH_SIG_LEN)
        .map(|i| (i, 1u8 << ((i * 5 + 3) % 8)))
        .collect();
    for i in (0..32).chain(SLH_SIG_LEN - 64..SLH_SIG_LEN) {
        flips.extend((0..8).map(|b| (i, 1u8 << b)));
    }
    let still_valid = find_all(flips.len(), |k| {
        let (at, mask) = flips[k];
        let mut sig = s.auth.slh_sig.to_vec();
        sig[at] ^= mask;
        verify_auth(&s.bundle, &s.a, s.auth.ml_sig.as_ref(), &sig)
    });
    assert!(
        still_valid.is_empty(),
        "SLH-DSA signature changes that leave it valid: {:?}",
        still_valid.iter().map(|k| flips[*k]).collect::<Vec<_>>()
    );
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow: run with cargo test --release")]
fn garbage_never_verifies_and_never_panics() {
    let s = signed();
    let random = |tag: &str, i: u32, len: usize| {
        let mut v = vec![0u8; len];
        shake(tag, &i.to_le_bytes(), &mut v);
        v
    };
    // Random bundles with random signatures, and with structured fills.
    let accepted = find_all(3000, |i| {
        let i = i as u32;
        let mut b = random("audit/bundle", i, KEY_BUNDLE_LEN);
        b[0] = 1;
        let bundle = KeyBundle::from_bytes(&b).expect("any bytes are a parseable bundle");
        let fill = [0x00u8, 0xff, 0x55, 0x80][(i % 4) as usize];
        let (ml, slh) = match i % 3 {
            0 => (
                random("audit/ml", i, ML_SIG_LEN),
                random("audit/slh", i, SLH_SIG_LEN),
            ),
            1 => (vec![fill; ML_SIG_LEN], vec![fill; SLH_SIG_LEN]),
            // The valid signatures of another key.
            _ => (s.auth.ml_sig.to_vec(), s.auth.slh_sig.to_vec()),
        };
        verify_auth(&bundle, &s.a, &ml, &slh)
            || verify_release(&bundle, &s.a, &[ml.as_slice(), slh.as_slice()].concat())
            || verify_node_identity(&b[1..2593], &s.a, &ml)
    });
    assert!(accepted.is_empty(), "garbage accepted: {accepted:?}");
    // The right key and a valid ML-DSA half with a random or patterned
    // SLH-DSA half (this reaches the SLH-DSA verifier), and the reverse.
    let accepted = find_all(600, |i| {
        let i = i as u32;
        let slh = match i % 3 {
            0 => random("audit/slh2", i, SLH_SIG_LEN),
            1 => vec![(i % 251) as u8; SLH_SIG_LEN],
            _ => {
                // The valid signature with a block of 32 bytes replaced.
                let mut v = s.auth.slh_sig.to_vec();
                let at = (i as usize * 97) % (SLH_SIG_LEN - 32);
                v[at..at + 32].copy_from_slice(&random("audit/blk", i, 32));
                v
            }
        };
        let mut ml = s.auth.ml_sig.to_vec();
        // The hint section of an ML-DSA-87 signature is its last 83 bytes.
        let at = ML_SIG_LEN - 83 + (i as usize % 83);
        ml[at] ^= (i * 7) as u8 | 1;
        verify_auth(&s.bundle, &s.a, s.auth.ml_sig.as_ref(), &slh)
            || verify_auth(&s.bundle, &s.a, &ml, s.auth.slh_sig.as_ref())
    });
    assert!(accepted.is_empty(), "forged halves accepted: {accepted:?}");
    // Wrong lengths of every kind.
    for len in [0usize, 1, ML_SIG_LEN - 1, ML_SIG_LEN + 1, SLH_SIG_LEN] {
        assert!(!verify_auth(
            &s.bundle,
            &s.a,
            &vec![0u8; len],
            s.auth.slh_sig.as_ref()
        ));
    }
}

#[test]
fn secret_types_print_no_secret() {
    let seed: [u8; SEED_LEN] = core::array::from_fn(|i| 0xa0 ^ i as u8);
    let key = SecretBundle::from_seed(&seed);
    let shown = format!("{key:?}");
    assert_eq!(
        shown,
        format!("SecretBundle({})", hex::encode(key.public().key_id()))
    );
    let node = NodeIdentityKey::from_seed(seed[..32].try_into().unwrap());
    let shown_node = format!("{node:?}");
    assert!(shown_node.starts_with("NodeIdentityKey(") && shown_node.len() == 16 + 16 + 1);
    // No window of the seed appears in either.
    let seed_hex = hex::encode(seed);
    for w in 0..seed_hex.len() - 8 {
        assert!(!shown.contains(&seed_hex[w..w + 8]));
        assert!(!shown_node.contains(&seed_hex[w..w + 8]));
    }
}
