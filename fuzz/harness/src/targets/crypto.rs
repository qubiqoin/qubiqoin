//! `qubiqoin-crypto`: signature verification with garbage keys and
//! signatures returns `false` or an error, never panics; a valid signature
//! stops verifying when anything it covers changes.
//!
//! Input layout: `selector u8 | key bundle [2657] | message [32] | ML-DSA
//! signature [4627] | SLH-DSA signature [29792]`. Short inputs are filled
//! from a generator seeded with the input, so that a fuzzer does not have
//! to supply 37 kB to get past the length checks.

use crate::prop;
use crate::rng::Rng;
use qubiqoin_crypto::aead;
use qubiqoin_crypto::hash::tagged;
use qubiqoin_crypto::kem::{self, CIPHERTEXT_LEN, PUBLIC_KEY_LEN, SecretKey};
use qubiqoin_crypto::pqdual::{
    KEY_BUNDLE_LEN, KeyBundle, ML_PK_LEN, ML_SIG_LEN, RELEASE_SIG_LEN, SLH_SIG_LEN, SecretBundle,
    verify_auth, verify_node_identity, verify_release,
};
use std::sync::OnceLock;

/// A real key pair (the publicly known seed of all-`0x42`), so that garbage
/// signatures are checked against a key the libraries accept.
fn real_key() -> &'static (KeyBundle, SecretKey) {
    static K: OnceLock<(KeyBundle, SecretKey)> = OnceLock::new();
    K.get_or_init(|| {
        (
            SecretBundle::from_seed(&[0x42; 128]).public(),
            SecretKey::from_seed(&[0x24; 96]),
        )
    })
}

fn field(data: &[u8], at: usize, len: usize, rng: &mut Rng) -> Vec<u8> {
    let mut out = data.get(at..).unwrap_or(&[]).to_vec();
    out.truncate(len);
    let have = out.len();
    out.resize(len, 0);
    rng.fill(out.get_mut(have..).unwrap_or(&mut []));
    out
}

/// PQ-DUAL-v1 verification, release signatures, node identity signatures,
/// hybrid KEM decapsulation and AEAD opening on hostile input.
pub fn sig_verify(data: &[u8]) {
    let (real_bundle, kem_secret) = real_key();
    let selector = data.first().copied().unwrap_or(0);
    let body = data.get(1..).unwrap_or(&[]);
    let mut rng = Rng::from_bytes(data);
    let bundle_bytes = field(body, 0, KEY_BUNDLE_LEN, &mut rng);
    let message: [u8; 32] = field(body, KEY_BUNDLE_LEN, 32, &mut rng)
        .try_into()
        .unwrap_or([0; 32]);
    let ml_sig = field(body, KEY_BUNDLE_LEN + 32, ML_SIG_LEN, &mut rng);
    let slh_sig = field(
        body,
        KEY_BUNDLE_LEN + 32 + ML_SIG_LEN,
        SLH_SIG_LEN,
        &mut rng,
    );

    // The key bundle from the input if it parses, else the real key.
    let parsed = KeyBundle::from_bytes(&bundle_bytes);
    let bundle = match (&parsed, selector & 1) {
        (Ok(b), 0) => b,
        _ => real_bundle,
    };

    // A spend authorization.
    let ok = verify_auth(bundle, &message, &ml_sig, &slh_sig);
    if ok {
        // Both components are required, over exactly this message, for
        // exactly this key.
        let mut other = message;
        other[0] ^= 1;
        prop!(
            !verify_auth(bundle, &other, &ml_sig, &slh_sig),
            "a signature verifies for another message"
        );
        let mut bad_ml = ml_sig.clone();
        bad_ml[100] ^= 1;
        prop!(
            !verify_auth(bundle, &message, &bad_ml, &slh_sig),
            "the ML-DSA component is not checked"
        );
        let mut bad_slh = slh_sig.clone();
        bad_slh[100] ^= 1;
        prop!(
            !verify_auth(bundle, &message, &ml_sig, &bad_slh),
            "the SLH-DSA component is not checked"
        );
        if bundle != real_bundle {
            prop!(
                !verify_auth(real_bundle, &message, &ml_sig, &slh_sig),
                "a signature verifies for another key"
            );
        }
        // A spend authorization is never a release signature.
        let mut release = ml_sig.clone();
        release.extend_from_slice(&slh_sig);
        prop!(
            !verify_release(bundle, &message, &release),
            "a spend authorization verifies as a release signature"
        );
    }
    // Wrong lengths are refused, never read out of bounds.
    let cut = usize::from(selector) % 64 + 1;
    prop!(
        !verify_auth(
            bundle,
            &message,
            ml_sig.get(..ML_SIG_LEN - cut).unwrap_or(&[]),
            &slh_sig
        ),
        "an ML-DSA signature of the wrong length verified"
    );
    prop!(
        !verify_auth(
            bundle,
            &message,
            &ml_sig,
            slh_sig.get(..SLH_SIG_LEN - cut).unwrap_or(&[])
        ),
        "an SLH-DSA signature of the wrong length verified"
    );
    prop!(
        !verify_auth(bundle, &message, &[], &[]),
        "empty signatures verified"
    );

    // A release signature over a message of any length.
    let mut release = ml_sig.clone();
    release.extend_from_slice(&slh_sig);
    prop!(release.len() == RELEASE_SIG_LEN, "release signature length");
    let long_message = body.get(..body.len().min(4096)).unwrap_or(&[]);
    if selector & 2 == 0 {
        let ok = verify_release(bundle, long_message, &release);
        if ok {
            prop!(
                !verify_auth(bundle, &message, &ml_sig, &slh_sig) || long_message != message,
                "a release signature verifies as a spend authorization"
            );
        }
        prop!(
            !verify_release(
                bundle,
                long_message,
                release.get(..RELEASE_SIG_LEN - cut).unwrap_or(&[])
            ),
            "a release signature of the wrong length verified"
        );
    }

    // A node identity signature: ML-DSA-87 alone, key and signature from
    // the input.
    let pk = bundle_bytes.get(1..1 + ML_PK_LEN).unwrap_or(&[]);
    let ok = verify_node_identity(pk, &message, &ml_sig);
    if ok {
        let mut other = message;
        other[31] ^= 1;
        prop!(
            !verify_node_identity(pk, &other, &ml_sig),
            "a node signature verifies for another message"
        );
    }
    prop!(
        !verify_node_identity(pk.get(..ML_PK_LEN - cut).unwrap_or(&[]), &message, &ml_sig),
        "a short node key verified"
    );
    prop!(
        !verify_node_identity(pk, &message, ml_sig.get(..ML_SIG_LEN - cut).unwrap_or(&[])),
        "a short node signature verified"
    );
    if selector & 4 == 0 {
        prop!(
            !verify_node_identity(real_bundle.ml_pk(), &message, &ml_sig) || ok,
            "garbage verified as a node signature of the real key"
        );
    }

    // The hybrid KEM: a ciphertext from the input decapsulates to some
    // secret or is refused, and a public key from the input is used or
    // refused.
    let ct = field(body, 0, CIPHERTEXT_LEN, &mut rng);
    let first = kem_secret.decapsulate(&ct);
    let second = kem_secret.decapsulate(&ct);
    prop!(
        first.as_ref().ok().map(|s| **s) == second.as_ref().ok().map(|s| **s),
        "decapsulation is not deterministic"
    );
    prop!(
        kem_secret
            .decapsulate(ct.get(..CIPHERTEXT_LEN - cut).unwrap_or(&[]))
            .is_err(),
        "a short ciphertext decapsulated"
    );
    let pk_bytes = field(body, 0, PUBLIC_KEY_LEN, &mut rng);
    if let Ok(pk) = kem::PublicKey::from_bytes(&pk_bytes)
        && selector & 8 == 0
    {
        match kem::encapsulate(&pk) {
            Ok((ct, _)) => prop!(ct.len() == CIPHERTEXT_LEN, "ciphertext length"),
            Err(_) => {}
        }
    }
    if let Ok((ct, shared)) = kem::encapsulate(kem_secret.public())
        && selector & 16 == 0
    {
        match kem_secret.decapsulate(&ct) {
            Ok(s) => prop!(*s == *shared, "both sides of the KEM disagree"),
            Err(e) => panic!("PROPERTY VIOLATED: an honest ciphertext does not decapsulate: {e}"),
        }
    }

    // The AEAD: nothing from the input opens under a key it was not sealed
    // with; what was sealed opens, and not after a change.
    let key: [u8; 32] = tagged("fuzz/aead-key", &[selector]);
    let nonce = [selector; 24];
    let aad = body.get(..body.len().min(64)).unwrap_or(&[]);
    let cipher = body.get(..body.len().min(2048)).unwrap_or(&[]);
    prop!(
        aead::open(&key, &nonce, aad, cipher).is_err(),
        "bytes from the input opened as a sealed box"
    );
    let sealed = aead::seal(&key, &nonce, aad, cipher);
    prop!(
        sealed.len() == cipher.len() + aead::TAG_LEN,
        "sealed length"
    );
    prop!(
        aead::open(&key, &nonce, aad, &sealed).ok().as_deref() == Some(cipher),
        "a sealed box does not open"
    );
    let mut changed = sealed.clone();
    let at = usize::from(selector) % changed.len();
    changed[at] ^= 0x40;
    prop!(
        aead::open(&key, &nonce, aad, &changed).is_err(),
        "a changed sealed box opens"
    );
}
