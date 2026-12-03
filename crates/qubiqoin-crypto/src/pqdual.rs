// Derived from Genoryn Krypton (krypton-crypto/src/sign.rs); see NOTICE.

//! PQ-DUAL-v1: paired post-quantum authorization
//! (`docs/spec/consensus-v1.md`, section 3).
//!
//! One participant is one [`KeyBundle`]: an ML-DSA-87 public key (FIPS 204,
//! lattice-based) **and** an SLH-DSA-SHAKE-256s public key (FIPS 205,
//! hash-based). An authorization is two signatures over the same 32-byte
//! message, one per component, each under its own context string. It is valid
//! only if **both** verify.
//!
//! There is deliberately no function, feature flag, `cfg` or parameter in this
//! crate that accepts one component alone as an authorization. The only place
//! where the two signatures are checked is the private `verify_pair`, and it
//! always checks both.
//!
//! Three uses are kept apart by their context strings, so a signature made for
//! one can never be replayed as another:
//!
//! | Use | Functions | ML-DSA-87 context | SLH-DSA context |
//! |---|---|---|---|
//! | Spend authorization (consensus) | [`SecretBundle::sign_auth`], [`verify_auth`] | [`CTX_ML`] | [`CTX_SLH`] |
//! | Release signing | [`sign_release`], [`verify_release`] | [`RELEASE_CTX_ML`] | [`RELEASE_CTX_SLH`] |
//! | Peer identity (ML-DSA-87 only) | [`NodeIdentityKey`], [`verify_node_identity`] | [`NODE_ID_CTX`] | - |
//!
//! Signing variants: ML-DSA-87 uses the hedged (randomized) variant of
//! FIPS 204, so signing the same message twice gives two different, equally
//! valid signatures. SLH-DSA-SHAKE-256s uses the deterministic variant of
//! FIPS 205, as upstream. Verification is the same for either variant.

use crate::hash::{self, Hash32};
use crate::{CryptoError, Result, domains};
use fips204::ml_dsa_87;
use fips204::traits::{KeyGen as _, SerDes as _, Signer as _, Verifier as _};
use fips205::slh_dsa_shake_256s;
use fips205::traits::{SerDes as _, Signer as _, Verifier as _};

/// The only key profile: ML-DSA-87 + SLH-DSA-SHAKE-256s.
pub const PROFILE_V1: u8 = 0x01;
/// ML-DSA-87 public key length in bytes.
pub const ML_PK_LEN: usize = 2592;
/// ML-DSA-87 signature length in bytes.
pub const ML_SIG_LEN: usize = 4627;
/// SLH-DSA-SHAKE-256s public key length in bytes.
pub const SLH_PK_LEN: usize = 64;
/// SLH-DSA-SHAKE-256s signature length in bytes.
pub const SLH_SIG_LEN: usize = 29792;
/// `profile || ml_pk || slh_pk`.
pub const KEY_BUNDLE_LEN: usize = 2657;
/// Seed length of [`SecretBundle::from_seed`].
pub const SEED_LEN: usize = 128;
/// `ml_sig || slh_sig`, the length of a release signature.
pub const RELEASE_SIG_LEN: usize = ML_SIG_LEN + SLH_SIG_LEN;

/// ML-DSA-87 context of a participant authorization:
/// `b"Qubiqoin/pqdual-v1/ml-dsa-87"`.
pub const CTX_ML: &[u8] = domains::PQDUAL_CTX_ML_DSA.as_bytes();
/// SLH-DSA-SHAKE-256s context of a participant authorization:
/// `b"Qubiqoin/pqdual-v1/slh-dsa-shake-256s"`.
pub const CTX_SLH: &[u8] = domains::PQDUAL_CTX_SLH_DSA.as_bytes();
/// ML-DSA-87 context of a release signature: `b"Qubiqoin/release/v1/ml-dsa-87"`.
pub const RELEASE_CTX_ML: &[u8] = domains::RELEASE_CTX_ML_DSA.as_bytes();
/// SLH-DSA-SHAKE-256s context of a release signature:
/// `b"Qubiqoin/release/v1/slh-dsa-shake-256s"`.
pub const RELEASE_CTX_SLH: &[u8] = domains::RELEASE_CTX_SLH_DSA.as_bytes();
/// ML-DSA-87 context of a peer identity signature: `b"Qubiqoin/node-id/v1"`.
pub const NODE_ID_CTX: &[u8] = domains::NODE_ID_CTX.as_bytes();

// The numbers above are consensus constants. If the underlying crates ever
// disagree with them, the build must fail.
const _: () = {
    assert!(ml_dsa_87::PK_LEN == ML_PK_LEN);
    assert!(ml_dsa_87::SIG_LEN == ML_SIG_LEN);
    assert!(slh_dsa_shake_256s::PK_LEN == SLH_PK_LEN);
    assert!(slh_dsa_shake_256s::SIG_LEN == SLH_SIG_LEN);
    assert!(KEY_BUNDLE_LEN == 1 + ML_PK_LEN + SLH_PK_LEN);
    assert!(SEED_LEN == 32 + 3 * slh_dsa_shake_256s::N);
    assert!(RELEASE_SIG_LEN == 34419);
};

/// The public keys of one participant (specification section 3.1).
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct KeyBundle {
    ml_pk: Box<[u8; ML_PK_LEN]>,
    slh_pk: [u8; SLH_PK_LEN],
}

impl KeyBundle {
    /// Decodes `profile || ml_pk || slh_pk`.
    ///
    /// Rejects a wrong length, any profile byte other than [`PROFILE_V1`], and
    /// public keys that the ML-DSA or SLH-DSA implementation refuses to parse.
    pub fn from_bytes(b: &[u8]) -> Result<Self> {
        if b.len() != KEY_BUNDLE_LEN {
            return Err(CryptoError::Encoding("key bundle length"));
        }
        if b[0] != PROFILE_V1 {
            return Err(CryptoError::Encoding("key bundle profile"));
        }
        let mut ml_pk = Box::new([0u8; ML_PK_LEN]);
        ml_pk.copy_from_slice(&b[1..1 + ML_PK_LEN]);
        let slh_pk: [u8; SLH_PK_LEN] = b[1 + ML_PK_LEN..].try_into().expect("len");
        ml_dsa_87::PublicKey::try_from_bytes(*ml_pk)
            .map_err(|_| CryptoError::Encoding("ML-DSA-87 public key"))?;
        slh_dsa_shake_256s::PublicKey::try_from_bytes(&slh_pk)
            .map_err(|_| CryptoError::Encoding("SLH-DSA-SHAKE-256s public key"))?;
        Ok(Self { ml_pk, slh_pk })
    }

    /// `profile || ml_pk || slh_pk`, the one canonical encoding.
    pub fn to_bytes(&self) -> [u8; KEY_BUNDLE_LEN] {
        let mut out = [0u8; KEY_BUNDLE_LEN];
        out[0] = PROFILE_V1;
        out[1..1 + ML_PK_LEN].copy_from_slice(self.ml_pk.as_ref());
        out[1 + ML_PK_LEN..].copy_from_slice(&self.slh_pk);
        out
    }

    /// `H("Qubiqoin/keybundle/v1", KeyBundle)`.
    pub fn key_id(&self) -> Hash32 {
        hash::tagged(domains::KEY_BUNDLE, &self.to_bytes())
    }

    /// The ML-DSA-87 public key bytes.
    pub fn ml_pk(&self) -> &[u8; ML_PK_LEN] {
        &self.ml_pk
    }

    /// The SLH-DSA-SHAKE-256s public key bytes.
    pub fn slh_pk(&self) -> &[u8; SLH_PK_LEN] {
        &self.slh_pk
    }
}

impl core::fmt::Debug for KeyBundle {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "KeyBundle({})", hex::encode(self.key_id()))
    }
}

/// The two signatures of one participant authorization (section 3.2).
#[derive(Clone, PartialEq, Eq)]
pub struct AuthSignatures {
    /// ML-DSA-87 signature over `A` under [`CTX_ML`].
    pub ml_sig: Box<[u8; ML_SIG_LEN]>,
    /// SLH-DSA-SHAKE-256s signature over `A` under [`CTX_SLH`].
    pub slh_sig: Box<[u8; SLH_SIG_LEN]>,
}

impl core::fmt::Debug for AuthSignatures {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "AuthSignatures(ml_sig {} bytes, slh_sig {} bytes)",
            self.ml_sig.len(),
            self.slh_sig.len()
        )
    }
}

/// `(ml_sig, slh_sig)` as produced by the private signing routine.
type SignaturePair = (Box<[u8; ML_SIG_LEN]>, Box<[u8; SLH_SIG_LEN]>);

/// The secret keys of one participant.
///
/// Both private key types of the underlying crates wipe their memory when
/// dropped, so dropping a `SecretBundle` wipes both secret keys. The type is
/// intentionally neither `Clone` nor `Debug`-printable beyond its key id. The
/// seed passed to [`SecretBundle::from_seed`] belongs to the caller, who is
/// responsible for wiping it; temporary copies made inside the underlying
/// key generation routines are outside this crate's control.
pub struct SecretBundle {
    ml_sk: ml_dsa_87::PrivateKey,
    slh_sk: slh_dsa_shake_256s::PrivateKey,
    public: KeyBundle,
}

impl SecretBundle {
    /// Deterministic key generation from 128 bytes of seed material, exactly
    /// as upstream `HybridKey::from_seed`:
    ///
    /// * `seed[0..32]`: the ML-DSA-87 key generation seed (FIPS 204 `xi`);
    /// * `seed[32..64]`, `seed[64..96]`, `seed[96..128]`: the SLH-DSA
    ///   `SK.seed`, `SK.prf` and `PK.seed` (FIPS 205).
    pub fn from_seed(seed: &[u8; SEED_LEN]) -> Self {
        const N: usize = slh_dsa_shake_256s::N;
        let xi: &[u8; 32] = seed[..32].try_into().expect("32");
        let a: &[u8; N] = seed[32..32 + N].try_into().expect("n");
        let b: &[u8; N] = seed[64..64 + N].try_into().expect("n");
        let c: &[u8; N] = seed[96..96 + N].try_into().expect("n");
        let (ml_pk, ml_sk) = ml_dsa_87::KG::keygen_from_seed(xi);
        let (slh_pk, slh_sk) =
            <slh_dsa_shake_256s::KG as fips205::traits::KeyGen>::keygen_with_seeds(a, b, c);
        let public = KeyBundle {
            ml_pk: Box::new(ml_pk.into_bytes()),
            slh_pk: slh_pk.into_bytes(),
        };
        Self {
            ml_sk,
            slh_sk,
            public,
        }
    }

    /// The public key bundle of this participant.
    pub fn public(&self) -> KeyBundle {
        self.public.clone()
    }

    /// Signs the 32-byte component message `A` (section 6.3) with both
    /// components, each under its own context string.
    pub fn sign_auth(&self, a: &Hash32) -> Result<AuthSignatures> {
        let (ml_sig, slh_sig) = self.sign_pair(a, CTX_ML, CTX_SLH)?;
        Ok(AuthSignatures { ml_sig, slh_sig })
    }

    /// Signs `msg` with both components. Private: the public entry points fix
    /// the pair of context strings.
    fn sign_pair(&self, msg: &[u8], ctx_ml: &[u8], ctx_slh: &[u8]) -> Result<SignaturePair> {
        // Hedged ML-DSA: 32 fresh random bytes from the operating system.
        let ml_sig = self
            .ml_sk
            .try_sign(msg, ctx_ml)
            .map_err(|_| CryptoError::Failed("ML-DSA-87 sign"))?;
        // Deterministic SLH-DSA (hedged = false), as upstream.
        let slh_sig = self
            .slh_sk
            .try_sign(msg, ctx_slh, false)
            .map_err(|_| CryptoError::Failed("SLH-DSA-SHAKE-256s sign"))?;
        Ok((Box::new(ml_sig), Box::new(slh_sig)))
    }
}

impl core::fmt::Debug for SecretBundle {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "SecretBundle({})", hex::encode(self.public.key_id()))
    }
}

/// Checks both signatures over `msg`. This is the single verification routine
/// of the crate; it has no path that returns `true` after checking only one
/// component. ML-DSA-87 is checked first (specification section 3.2).
fn verify_pair(
    bundle: &KeyBundle,
    msg: &[u8],
    ml_sig: &[u8],
    slh_sig: &[u8],
    ctx_ml: &[u8],
    ctx_slh: &[u8],
) -> bool {
    let Ok(ml_sig) = <&[u8; ML_SIG_LEN]>::try_from(ml_sig) else {
        return false;
    };
    let Ok(slh_sig) = <&[u8; SLH_SIG_LEN]>::try_from(slh_sig) else {
        return false;
    };
    let Ok(ml_pk) = ml_dsa_87::PublicKey::try_from_bytes(*bundle.ml_pk) else {
        return false;
    };
    if !ml_pk.verify(msg, ml_sig, ctx_ml) {
        return false;
    }
    let Ok(slh_pk) = slh_dsa_shake_256s::PublicKey::try_from_bytes(&bundle.slh_pk) else {
        return false;
    };
    slh_pk.verify(msg, slh_sig, ctx_slh)
}

/// `ValidAuth` of specification section 3.2: `true` only if `ml_sig` is a
/// valid ML-DSA-87 signature over `a` under [`CTX_ML`] **and** `slh_sig` is a
/// valid SLH-DSA-SHAKE-256s signature over `a` under [`CTX_SLH`], both for the
/// keys of `bundle`. Signatures of the wrong length return `false`.
pub fn verify_auth(bundle: &KeyBundle, a: &Hash32, ml_sig: &[u8], slh_sig: &[u8]) -> bool {
    verify_pair(bundle, a, ml_sig, slh_sig, CTX_ML, CTX_SLH)
}

/// Signs a release artifact digest or manifest with both components and
/// returns `ml_sig || slh_sig` ([`RELEASE_SIG_LEN`] bytes).
///
/// Release signatures use their own context strings and can never be used as
/// a spend authorization, nor the reverse.
pub fn try_sign_release(key: &SecretBundle, msg: &[u8]) -> Result<Vec<u8>> {
    let (ml_sig, slh_sig) = key.sign_pair(msg, RELEASE_CTX_ML, RELEASE_CTX_SLH)?;
    let mut out = Vec::with_capacity(RELEASE_SIG_LEN);
    out.extend_from_slice(ml_sig.as_ref());
    out.extend_from_slice(slh_sig.as_ref());
    Ok(out)
}

/// [`try_sign_release`] for callers that treat a signing failure as fatal.
///
/// # Panics
///
/// Panics if the operating system random number generator fails (the only way
/// signing can fail here).
pub fn sign_release(key: &SecretBundle, msg: &[u8]) -> Vec<u8> {
    try_sign_release(key, msg).expect("operating system random number generator failed")
}

/// Verifies a release signature `ml_sig || slh_sig` over `msg`. Both
/// components are required; any other length returns `false`.
pub fn verify_release(bundle: &KeyBundle, msg: &[u8], sig: &[u8]) -> bool {
    if sig.len() != RELEASE_SIG_LEN {
        return false;
    }
    let (ml_sig, slh_sig) = sig.split_at(ML_SIG_LEN);
    verify_pair(
        bundle,
        msg,
        ml_sig,
        slh_sig,
        RELEASE_CTX_ML,
        RELEASE_CTX_SLH,
    )
}

/// A solo ML-DSA-87 key that identifies a network peer.
///
/// This key is for peer identity only. It signs under the fixed context
/// [`NODE_ID_CTX`] and **can never authorize a spend or a release**: those
/// require a full [`KeyBundle`], both signatures, and different context
/// strings, and no function in this crate accepts a `NodeIdentityKey`
/// signature in their place. Consensus never depends on peer identity.
pub struct NodeIdentityKey {
    sk: ml_dsa_87::PrivateKey,
    pk: Box<[u8; ML_PK_LEN]>,
}

impl NodeIdentityKey {
    /// Deterministic key generation from the FIPS 204 seed `xi`.
    pub fn from_seed(xi: &[u8; 32]) -> Self {
        let (pk, sk) = ml_dsa_87::KG::keygen_from_seed(xi);
        Self {
            sk,
            pk: Box::new(pk.into_bytes()),
        }
    }

    /// The ML-DSA-87 public key that names this peer.
    pub fn public_bytes(&self) -> &[u8; ML_PK_LEN] {
        &self.pk
    }

    /// Signs `msg` under [`NODE_ID_CTX`]. The context is not a parameter.
    pub fn sign(&self, msg: &[u8]) -> Result<Vec<u8>> {
        Ok(self
            .sk
            .try_sign(msg, NODE_ID_CTX)
            .map_err(|_| CryptoError::Failed("ML-DSA-87 sign"))?
            .to_vec())
    }
}

impl core::fmt::Debug for NodeIdentityKey {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "NodeIdentityKey({})",
            hex::encode(&hash::tagged(domains::NODE_ID_CTX, self.pk.as_ref())[..8])
        )
    }
}

/// Verifies a peer identity signature made by [`NodeIdentityKey::sign`].
///
/// This proves only that a peer holds a node identity key. It is not, and
/// cannot be turned into, a spend or release authorization.
pub fn verify_node_identity(pk: &[u8], msg: &[u8], sig: &[u8]) -> bool {
    let (Ok(pk), Ok(sig)) = (
        <[u8; ML_PK_LEN]>::try_from(pk),
        <&[u8; ML_SIG_LEN]>::try_from(sig),
    ) else {
        return false;
    };
    match ml_dsa_87::PublicKey::try_from_bytes(pk) {
        Ok(pk) => pk.verify(msg, sig, NODE_ID_CTX),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha3::{Digest as _, Sha3_256};
    use std::sync::OnceLock;

    // Tests that sign with SLH-DSA-SHAKE-256s (seconds per signature) are
    // ignored in builds with debug assertions and run under
    // `cargo test --release`. Everything else runs in every build.

    const VECTORS: &str = include_str!("../../../docs/spec/vectors/pqdual.json");

    fn vectors() -> serde_json::Value {
        serde_json::from_str(VECTORS).expect("pqdual.json parses")
    }

    fn sha3_hex(data: &[u8]) -> String {
        hex::encode(Sha3_256::digest(data))
    }

    const SEED: [u8; SEED_LEN] = [7u8; SEED_LEN];
    const OTHER_SEED: [u8; SEED_LEN] = [8u8; SEED_LEN];

    /// `A` of the test vector: `H("test", "vector")`.
    fn vector_a() -> Hash32 {
        hash::tagged("test", b"vector")
    }

    fn other_a() -> Hash32 {
        hash::tagged("test", b"another message")
    }

    struct Keys {
        key: SecretBundle,
        bundle: KeyBundle,
        other: SecretBundle,
        other_bundle: KeyBundle,
    }

    /// Key generation only (no signing).
    fn keys() -> &'static Keys {
        static KEYS: OnceLock<Keys> = OnceLock::new();
        KEYS.get_or_init(|| {
            let key = SecretBundle::from_seed(&SEED);
            let other = SecretBundle::from_seed(&OTHER_SEED);
            Keys {
                bundle: key.public(),
                other_bundle: other.public(),
                key,
                other,
            }
        })
    }

    struct Signed {
        /// Authorization over `vector_a()`.
        auth: AuthSignatures,
        /// Authorization by the same key over `other_a()`.
        auth_other_msg: AuthSignatures,
        /// Signatures over `vector_a()` made with the two contexts exchanged:
        /// ML-DSA under `CTX_SLH`, SLH-DSA under `CTX_ML`.
        exchanged: AuthSignatures,
        /// Release signature whose message is the 32 bytes of `vector_a()`, so
        /// it differs from `auth` only by the context strings.
        release: Vec<u8>,
    }

    /// Every SLH-DSA signature the tests need, made once (four signatures).
    fn signed() -> &'static Signed {
        static SIGNED: OnceLock<Signed> = OnceLock::new();
        SIGNED.get_or_init(|| {
            let k = &keys().key;
            let (ml_x, slh_x) = k.sign_pair(&vector_a(), CTX_SLH, CTX_ML).unwrap();
            Signed {
                auth: k.sign_auth(&vector_a()).unwrap(),
                auth_other_msg: k.sign_auth(&other_a()).unwrap(),
                exchanged: AuthSignatures {
                    ml_sig: ml_x,
                    slh_sig: slh_x,
                },
                release: sign_release(k, &vector_a()),
            }
        })
    }

    fn flipped(sig: &[u8], at: usize) -> Vec<u8> {
        let mut v = sig.to_vec();
        v[at] ^= 0x01;
        v
    }

    // ---- Constants and encoding (fast) ----

    #[test]
    fn constants_match_the_specification_and_the_crates() {
        assert_eq!(PROFILE_V1, 0x01);
        assert_eq!(ml_dsa_87::PK_LEN, 2592);
        assert_eq!(ml_dsa_87::SIG_LEN, 4627);
        assert_eq!(slh_dsa_shake_256s::PK_LEN, 64);
        assert_eq!(slh_dsa_shake_256s::SIG_LEN, 29792);
        assert_eq!(ML_PK_LEN, ml_dsa_87::PK_LEN);
        assert_eq!(ML_SIG_LEN, ml_dsa_87::SIG_LEN);
        assert_eq!(SLH_PK_LEN, slh_dsa_shake_256s::PK_LEN);
        assert_eq!(SLH_SIG_LEN, slh_dsa_shake_256s::SIG_LEN);
        assert_eq!(KEY_BUNDLE_LEN, 2657);
        // Section 14: one Auth is key_index + sighash_flag + bundle + both signatures.
        assert_eq!(2 + KEY_BUNDLE_LEN + ML_SIG_LEN + SLH_SIG_LEN, 37_078);
        assert_eq!(CTX_ML, b"Qubiqoin/pqdual-v1/ml-dsa-87");
        assert_eq!(CTX_SLH, b"Qubiqoin/pqdual-v1/slh-dsa-shake-256s");
        assert_eq!(RELEASE_CTX_ML, b"Qubiqoin/release/v1/ml-dsa-87");
        assert_eq!(RELEASE_CTX_SLH, b"Qubiqoin/release/v1/slh-dsa-shake-256s");
        assert_eq!(NODE_ID_CTX, b"Qubiqoin/node-id/v1");
        let all = [
            CTX_ML,
            CTX_SLH,
            RELEASE_CTX_ML,
            RELEASE_CTX_SLH,
            NODE_ID_CTX,
        ];
        for (i, a) in all.iter().enumerate() {
            assert!(a.len() <= 255);
            for b in &all[i + 1..] {
                assert_ne!(a, b);
            }
        }
    }

    /// Well-formed bundle bytes without running key generation. Every byte
    /// string of the right length is a parseable ML-DSA-87 / SLH-DSA public
    /// key, so this is a valid encoding (of keys nobody holds).
    fn synthetic_bundle_bytes() -> Vec<u8> {
        let mut b: Vec<u8> = (0..KEY_BUNDLE_LEN).map(|i| (i * 31 + 5) as u8).collect();
        b[0] = PROFILE_V1;
        b
    }

    #[test]
    fn key_bundle_roundtrip() {
        let bytes = synthetic_bundle_bytes();
        let bundle = KeyBundle::from_bytes(&bytes).unwrap();
        assert_eq!(bundle.to_bytes().as_slice(), bytes.as_slice());
        assert_eq!(bundle.ml_pk().as_slice(), &bytes[1..1 + ML_PK_LEN]);
        assert_eq!(bundle.slh_pk().as_slice(), &bytes[1 + ML_PK_LEN..]);
        assert_eq!(
            bundle.key_id(),
            hash::tagged("Qubiqoin/keybundle/v1", &bytes)
        );
        assert_eq!(KeyBundle::from_bytes(&bundle.to_bytes()).unwrap(), bundle);
        // Extreme byte values are still parseable public keys.
        for fill in [0x00u8, 0xff] {
            let mut b = vec![fill; KEY_BUNDLE_LEN];
            b[0] = PROFILE_V1;
            assert_eq!(KeyBundle::from_bytes(&b).unwrap().to_bytes().as_slice(), b);
        }
    }

    #[test]
    fn key_bundle_rejects_unknown_profiles() {
        let good = synthetic_bundle_bytes();
        assert!(KeyBundle::from_bytes(&good).is_ok());
        for profile in [0x00u8, 0x02, 0x03, 0x80, 0xff] {
            let mut b = good.clone();
            b[0] = profile;
            assert!(
                matches!(
                    KeyBundle::from_bytes(&b),
                    Err(CryptoError::Encoding("key bundle profile"))
                ),
                "profile {profile:#04x} must be rejected"
            );
        }
        // Exhaustively: only 0x01 is accepted.
        for profile in 0u8..=255 {
            let mut b = good.clone();
            b[0] = profile;
            assert_eq!(KeyBundle::from_bytes(&b).is_ok(), profile == PROFILE_V1);
        }
    }

    #[test]
    fn key_bundle_rejects_wrong_lengths() {
        let good = synthetic_bundle_bytes();
        for len in [0, 1, ML_PK_LEN, 1 + ML_PK_LEN, KEY_BUNDLE_LEN - 1] {
            assert!(
                matches!(
                    KeyBundle::from_bytes(&good[..len]),
                    Err(CryptoError::Encoding("key bundle length"))
                ),
                "truncated to {len} bytes"
            );
        }
        for extra in [1usize, 2, 64] {
            let mut long = good.clone();
            long.extend(std::iter::repeat_n(0u8, extra));
            assert!(
                matches!(
                    KeyBundle::from_bytes(&long),
                    Err(CryptoError::Encoding("key bundle length"))
                ),
                "{extra} trailing bytes"
            );
        }
    }

    #[test]
    fn verification_rejects_malformed_signatures_for_any_bundle() {
        let bundle = KeyBundle::from_bytes(&synthetic_bundle_bytes()).unwrap();
        let a = vector_a();
        let ml = vec![0u8; ML_SIG_LEN];
        let slh = vec![0u8; SLH_SIG_LEN];
        assert!(!verify_auth(&bundle, &a, &ml, &slh));
        assert!(!verify_auth(&bundle, &a, &[], &[]));
        assert!(!verify_auth(&bundle, &a, &ml, &[]));
        assert!(!verify_auth(&bundle, &a, &[], &slh));
        assert!(!verify_auth(&bundle, &a, &slh, &ml));
        assert!(!verify_auth(&bundle, &a, &ml[1..], &slh));
        assert!(!verify_auth(&bundle, &a, &ml, &slh[1..]));
        assert!(!verify_release(&bundle, &a, &[]));
        assert!(!verify_release(&bundle, &a, &vec![0u8; RELEASE_SIG_LEN]));
        assert!(!verify_release(
            &bundle,
            &a,
            &vec![0u8; RELEASE_SIG_LEN - 1]
        ));
        assert!(!verify_release(
            &bundle,
            &a,
            &vec![0u8; RELEASE_SIG_LEN + 1]
        ));
        assert!(!verify_release(&bundle, &a, &ml));
        assert!(!verify_release(&bundle, &a, &slh));
    }

    // ---- Peer identity key (ML-DSA-87 only, fast) ----

    #[test]
    fn node_identity_sign_verify() {
        let k = NodeIdentityKey::from_seed(&[1u8; 32]);
        let s = k.sign(b"msg").unwrap();
        assert_eq!(s.len(), ML_SIG_LEN);
        assert!(verify_node_identity(k.public_bytes(), b"msg", &s));
        assert!(!verify_node_identity(k.public_bytes(), b"msh", &s));
        assert!(!verify_node_identity(
            k.public_bytes(),
            b"msg",
            &flipped(&s, 9)
        ));
        assert!(!verify_node_identity(k.public_bytes(), b"msg", &s[1..]));
        assert!(!verify_node_identity(&k.public_bytes()[1..], b"msg", &s));
        let other = NodeIdentityKey::from_seed(&[2u8; 32]);
        assert!(!verify_node_identity(other.public_bytes(), b"msg", &s));
        // A signature by the same ML-DSA key under any other context is not
        // an identity signature.
        for ctx in [CTX_ML, CTX_SLH, RELEASE_CTX_ML, b"".as_slice()] {
            let foreign = k.sk.try_sign(b"msg", ctx).unwrap();
            assert!(!verify_node_identity(k.public_bytes(), b"msg", &foreign));
        }
    }

    #[test]
    fn ml_dsa_signing_is_hedged() {
        // Two signatures over the same message differ (FIPS 204 hedged
        // variant, fresh randomness per signature) and both verify.
        let k = NodeIdentityKey::from_seed(&[3u8; 32]);
        let s1 = k.sign(b"same message").unwrap();
        let s2 = k.sign(b"same message").unwrap();
        assert_ne!(s1, s2);
        assert!(verify_node_identity(k.public_bytes(), b"same message", &s1));
        assert!(verify_node_identity(k.public_bytes(), b"same message", &s2));
    }

    // ---- Deterministic key derivation (key generation only) ----

    #[test]
    fn key_derivation_matches_the_vector_file() {
        let v = vectors();
        assert_eq!(v["profile"], 1);
        assert_eq!(v["seed_hex"], hex::encode(SEED));
        let bundle = &keys().bundle;
        assert_eq!(v["ml_pk_sha3_256"], sha3_hex(bundle.ml_pk()));
        assert_eq!(v["slh_pk_hex"], hex::encode(bundle.slh_pk()));
        assert_eq!(v["key_bundle_sha3_256"], sha3_hex(&bundle.to_bytes()));
        assert_eq!(v["key_id_hex"], hex::encode(bundle.key_id()));
        // The key id is fixed for this seed.
        assert_eq!(v["key_id_hex"], KEY_ID_OF_SEED_7);
        assert_eq!(hex::encode(bundle.key_id()), KEY_ID_OF_SEED_7);
        // Derivation is a function of the seed alone.
        assert_eq!(SecretBundle::from_seed(&SEED).public(), *bundle);
        assert_ne!(keys().other_bundle, *bundle);
        assert_ne!(keys().other_bundle.key_id(), bundle.key_id());
        // The encoding round-trips.
        assert_eq!(KeyBundle::from_bytes(&bundle.to_bytes()).unwrap(), *bundle);
    }

    /// `key_id` of `SecretBundle::from_seed(&[7u8; 128])`.
    const KEY_ID_OF_SEED_7: &str =
        "402f9d0c72cfc6dc8ba676422cb4a14531434b8c46f69e0b1ac5ac7561927fbc";

    #[test]
    fn seed_layout_is_upstream_layout() {
        // The first 32 seed bytes alone determine the ML-DSA-87 key, and the
        // remaining 96 alone determine the SLH-DSA key.
        let mut seed = [0u8; SEED_LEN];
        for (i, b) in seed.iter_mut().enumerate() {
            *b = i as u8;
        }
        let base = SecretBundle::from_seed(&seed).public();
        let (ml_pk, _) = ml_dsa_87::KG::keygen_from_seed(seed[..32].try_into().unwrap());
        assert_eq!(base.ml_pk(), &ml_pk.into_bytes());
        let part = |at: usize| -> &[u8; 32] { seed[at..at + 32].try_into().unwrap() };
        let (slh_pk, _) = <slh_dsa_shake_256s::KG as fips205::traits::KeyGen>::keygen_with_seeds(
            part(32),
            part(64),
            part(96),
        );
        assert_eq!(base.slh_pk(), &slh_pk.into_bytes());
        // FIPS 205: the public key starts with PK.seed, the last seed part.
        assert_eq!(&base.slh_pk()[..32], &seed[96..128]);

        let mut ml_changed = seed;
        ml_changed[31] ^= 1;
        let b = SecretBundle::from_seed(&ml_changed).public();
        assert_ne!(b.ml_pk(), base.ml_pk());
        assert_eq!(b.slh_pk(), base.slh_pk());

        let mut slh_changed = seed;
        slh_changed[32] ^= 1;
        let b = SecretBundle::from_seed(&slh_changed).public();
        assert_eq!(b.ml_pk(), base.ml_pk());
        assert_ne!(b.slh_pk(), base.slh_pk());
    }

    // ---- Paired authorization (SLH-DSA signing: slow) ----

    #[test]
    #[cfg_attr(
        debug_assertions,
        ignore = "slow SLH-DSA signing: run with cargo test --release"
    )]
    fn sign_then_verify_succeeds() {
        let (k, s) = (keys(), signed());
        assert!(verify_auth(
            &k.bundle,
            &vector_a(),
            s.auth.ml_sig.as_ref(),
            s.auth.slh_sig.as_ref()
        ));
        assert!(verify_auth(
            &k.bundle,
            &other_a(),
            s.auth_other_msg.ml_sig.as_ref(),
            s.auth_other_msg.slh_sig.as_ref()
        ));
        // The bundle survives its wire encoding.
        let decoded = KeyBundle::from_bytes(&k.bundle.to_bytes()).unwrap();
        assert!(verify_auth(
            &decoded,
            &vector_a(),
            s.auth.ml_sig.as_ref(),
            s.auth.slh_sig.as_ref()
        ));
    }

    #[test]
    #[cfg_attr(
        debug_assertions,
        ignore = "slow SLH-DSA signing: run with cargo test --release"
    )]
    fn flipped_byte_in_ml_sig_fails() {
        let (k, s) = (keys(), signed());
        for at in [0, 1, ML_SIG_LEN / 2, ML_SIG_LEN - 1] {
            assert!(
                !verify_auth(
                    &k.bundle,
                    &vector_a(),
                    &flipped(s.auth.ml_sig.as_ref(), at),
                    s.auth.slh_sig.as_ref()
                ),
                "ml_sig byte {at}"
            );
        }
    }

    #[test]
    #[cfg_attr(
        debug_assertions,
        ignore = "slow SLH-DSA signing: run with cargo test --release"
    )]
    fn flipped_byte_in_slh_sig_fails() {
        let (k, s) = (keys(), signed());
        for at in [0, 31, 32, SLH_SIG_LEN / 2, SLH_SIG_LEN - 1] {
            assert!(
                !verify_auth(
                    &k.bundle,
                    &vector_a(),
                    s.auth.ml_sig.as_ref(),
                    &flipped(s.auth.slh_sig.as_ref(), at)
                ),
                "slh_sig byte {at}"
            );
        }
    }

    #[test]
    #[cfg_attr(
        debug_assertions,
        ignore = "slow SLH-DSA signing: run with cargo test --release"
    )]
    fn one_valid_component_is_never_enough() {
        let (k, s) = (keys(), signed());
        let a = vector_a();
        // Valid ML-DSA signature over `a`, SLH-DSA signature by the same key
        // over a different message.
        assert!(!verify_auth(
            &k.bundle,
            &a,
            s.auth.ml_sig.as_ref(),
            s.auth_other_msg.slh_sig.as_ref()
        ));
        // The mirror image: valid SLH-DSA signature, ML-DSA signature over a
        // different message.
        assert!(!verify_auth(
            &k.bundle,
            &a,
            s.auth_other_msg.ml_sig.as_ref(),
            s.auth.slh_sig.as_ref()
        ));
        // One valid component with an all-zero or missing partner.
        assert!(!verify_auth(
            &k.bundle,
            &a,
            s.auth.ml_sig.as_ref(),
            &vec![0u8; SLH_SIG_LEN]
        ));
        assert!(!verify_auth(
            &k.bundle,
            &a,
            &vec![0u8; ML_SIG_LEN],
            s.auth.slh_sig.as_ref()
        ));
        assert!(!verify_auth(&k.bundle, &a, s.auth.ml_sig.as_ref(), &[]));
        assert!(!verify_auth(&k.bundle, &a, &[], s.auth.slh_sig.as_ref()));
        // The valid ML-DSA signature offered in both positions.
        assert!(!verify_auth(
            &k.bundle,
            &a,
            s.auth.ml_sig.as_ref(),
            s.auth.ml_sig.as_ref()
        ));
    }

    #[test]
    #[cfg_attr(
        debug_assertions,
        ignore = "slow SLH-DSA signing: run with cargo test --release"
    )]
    fn different_message_fails() {
        let (k, s) = (keys(), signed());
        assert!(!verify_auth(
            &k.bundle,
            &other_a(),
            s.auth.ml_sig.as_ref(),
            s.auth.slh_sig.as_ref()
        ));
        let mut a = vector_a();
        a[31] ^= 0x80;
        assert!(!verify_auth(
            &k.bundle,
            &a,
            s.auth.ml_sig.as_ref(),
            s.auth.slh_sig.as_ref()
        ));
    }

    #[test]
    #[cfg_attr(
        debug_assertions,
        ignore = "slow SLH-DSA signing: run with cargo test --release"
    )]
    fn different_bundle_fails() {
        let (k, s) = (keys(), signed());
        let a = vector_a();
        assert!(!verify_auth(
            &k.other_bundle,
            &a,
            s.auth.ml_sig.as_ref(),
            s.auth.slh_sig.as_ref()
        ));
        // Bundles that share exactly one component key with the signer: one
        // signature is valid for them, the other is not.
        let ours = k.bundle.to_bytes();
        let theirs = k.other_bundle.to_bytes();
        let mut our_ml_their_slh = ours;
        our_ml_their_slh[1 + ML_PK_LEN..].copy_from_slice(&theirs[1 + ML_PK_LEN..]);
        let mut their_ml_our_slh = theirs;
        their_ml_our_slh[1 + ML_PK_LEN..].copy_from_slice(&ours[1 + ML_PK_LEN..]);
        for mixed in [our_ml_their_slh, their_ml_our_slh] {
            let bundle = KeyBundle::from_bytes(&mixed).unwrap();
            assert_ne!(bundle, k.bundle);
            assert!(!verify_auth(
                &bundle,
                &a,
                s.auth.ml_sig.as_ref(),
                s.auth.slh_sig.as_ref()
            ));
        }
        // The other key's ML-DSA signature next to our SLH-DSA signature: one
        // component is valid for each bundle, so it must fail under both.
        let other_ml = k.other.ml_sk.try_sign(&a, CTX_ML).unwrap();
        assert!(!verify_auth(
            &k.other_bundle,
            &a,
            &other_ml,
            s.auth.slh_sig.as_ref()
        ));
        assert!(!verify_auth(
            &k.bundle,
            &a,
            &other_ml,
            s.auth.slh_sig.as_ref()
        ));
    }

    #[test]
    #[cfg_attr(
        debug_assertions,
        ignore = "slow SLH-DSA signing: run with cargo test --release"
    )]
    fn swapped_positions_and_wrong_lengths_fail() {
        let (k, s) = (keys(), signed());
        let a = vector_a();
        let (ml, slh) = (s.auth.ml_sig.as_slice(), s.auth.slh_sig.as_slice());
        assert!(!verify_auth(&k.bundle, &a, slh, ml));
        assert!(!verify_auth(&k.bundle, &a, &ml[..ML_SIG_LEN - 1], slh));
        assert!(!verify_auth(&k.bundle, &a, ml, &slh[..SLH_SIG_LEN - 1]));
        let mut ml_long = ml.to_vec();
        ml_long.push(0);
        let mut slh_long = slh.to_vec();
        slh_long.push(0);
        assert!(!verify_auth(&k.bundle, &a, &ml_long, slh));
        assert!(!verify_auth(&k.bundle, &a, ml, &slh_long));
        // Both signatures concatenated into either position.
        let both = [ml, slh].concat();
        assert!(!verify_auth(&k.bundle, &a, &both, slh));
        assert!(!verify_auth(&k.bundle, &a, ml, &both));
        assert!(!verify_auth(&k.bundle, &a, &both, &[]));
    }

    #[test]
    #[cfg_attr(
        debug_assertions,
        ignore = "slow SLH-DSA signing: run with cargo test --release"
    )]
    fn exchanged_contexts_fail() {
        let (k, s) = (keys(), signed());
        let a = vector_a();
        let (ml_x, slh_x) = (
            s.exchanged.ml_sig.as_slice(),
            s.exchanged.slh_sig.as_slice(),
        );
        // Both exchanged signatures are otherwise valid: they verify when the
        // verifier exchanges the contexts too.
        assert!(verify_pair(&k.bundle, &a, ml_x, slh_x, CTX_SLH, CTX_ML));
        // PQ-DUAL-v1 fixes which context belongs to which component.
        assert!(!verify_auth(&k.bundle, &a, ml_x, slh_x));
        // Exchanging one component only is rejected as well.
        assert!(!verify_auth(&k.bundle, &a, s.auth.ml_sig.as_ref(), slh_x));
        assert!(!verify_auth(&k.bundle, &a, ml_x, s.auth.slh_sig.as_ref()));
        assert!(!verify_release(&k.bundle, &a, &[ml_x, slh_x].concat()));
    }

    #[test]
    #[cfg_attr(
        debug_assertions,
        ignore = "slow SLH-DSA signing: run with cargo test --release"
    )]
    fn release_sign_verify() {
        let (k, s) = (keys(), signed());
        let msg = vector_a();
        assert_eq!(s.release.len(), RELEASE_SIG_LEN);
        assert!(verify_release(&k.bundle, &msg, &s.release));
        assert!(!verify_release(&k.bundle, b"another release", &s.release));
        assert!(!verify_release(&k.other_bundle, &msg, &s.release));
        for at in [0, ML_SIG_LEN - 1, ML_SIG_LEN, RELEASE_SIG_LEN - 1] {
            assert!(
                !verify_release(&k.bundle, &msg, &flipped(&s.release, at)),
                "release signature byte {at}"
            );
        }
        assert!(!verify_release(
            &k.bundle,
            &msg,
            &s.release[..RELEASE_SIG_LEN - 1]
        ));
        let mut long = s.release.clone();
        long.push(0);
        assert!(!verify_release(&k.bundle, &msg, &long));
        // Components in the wrong order.
        let (ml, slh) = s.release.split_at(ML_SIG_LEN);
        assert!(!verify_release(&k.bundle, &msg, &[slh, ml].concat()));
    }

    #[test]
    #[cfg_attr(
        debug_assertions,
        ignore = "slow SLH-DSA signing: run with cargo test --release"
    )]
    fn auth_and_release_signatures_do_not_cross() {
        let (k, s) = (keys(), signed());
        // Both were made by the same key over the same 32 bytes; only the
        // context strings differ.
        let a = vector_a();
        let (rel_ml, rel_slh) = s.release.split_at(ML_SIG_LEN);
        let auth_as_release = [s.auth.ml_sig.as_slice(), s.auth.slh_sig.as_slice()].concat();
        assert!(verify_release(&k.bundle, &a, &s.release));
        assert!(verify_auth(
            &k.bundle,
            &a,
            s.auth.ml_sig.as_ref(),
            s.auth.slh_sig.as_ref()
        ));
        // An authorization presented as a release signature.
        assert!(!verify_release(&k.bundle, &a, &auth_as_release));
        // A release signature presented as an authorization.
        assert!(!verify_auth(&k.bundle, &a, rel_ml, rel_slh));
        // Hybrids with one component from each use.
        assert!(!verify_auth(&k.bundle, &a, s.auth.ml_sig.as_ref(), rel_slh));
        assert!(!verify_auth(&k.bundle, &a, rel_ml, s.auth.slh_sig.as_ref()));
        assert!(!verify_release(
            &k.bundle,
            &a,
            &[s.auth.ml_sig.as_slice(), rel_slh].concat()
        ));
        assert!(!verify_release(
            &k.bundle,
            &a,
            &[rel_ml, s.auth.slh_sig.as_slice()].concat()
        ));
    }

    #[test]
    #[cfg_attr(
        debug_assertions,
        ignore = "slow SLH-DSA signing: run with cargo test --release"
    )]
    fn node_identity_signature_cannot_authorize() {
        let (k, s) = (keys(), signed());
        let a = vector_a();
        // A node identity key that holds the very same ML-DSA-87 key as the
        // bundle (same seed) ...
        let node = NodeIdentityKey::from_seed(SEED[..32].try_into().unwrap());
        assert_eq!(node.public_bytes(), k.bundle.ml_pk());
        let node_sig = node.sign(&a).unwrap();
        assert!(verify_node_identity(node.public_bytes(), &a, &node_sig));
        // ... still cannot stand in for the ML-DSA half of an authorization
        // or of a release signature, even next to a valid SLH-DSA half.
        assert!(!verify_auth(
            &k.bundle,
            &a,
            &node_sig,
            s.auth.slh_sig.as_ref()
        ));
        let (_, rel_slh) = s.release.split_at(ML_SIG_LEN);
        assert!(!verify_release(
            &k.bundle,
            &a,
            &[node_sig.as_slice(), rel_slh].concat()
        ));
        // And an authorization's ML-DSA half is not an identity signature.
        assert!(!verify_node_identity(
            node.public_bytes(),
            &a,
            s.auth.ml_sig.as_ref()
        ));
    }

    #[test]
    #[cfg_attr(
        debug_assertions,
        ignore = "slow SLH-DSA signing: run with cargo test --release"
    )]
    fn authorization_matches_the_vector_file() {
        let (k, s) = (keys(), signed());
        let v = vectors();
        let auth = &v["authorization"];
        let a = vector_a();
        assert_eq!(auth["a_hex"], hex::encode(a));
        assert_eq!(auth["ctx_ml"], domains::PQDUAL_CTX_ML_DSA);
        assert_eq!(auth["ctx_slh"], domains::PQDUAL_CTX_SLH_DSA);

        // SLH-DSA signing is deterministic: a fresh signature has the
        // recorded hash.
        assert_eq!(auth["slh_sig_sha3_256"], sha3_hex(s.auth.slh_sig.as_ref()));

        // ML-DSA signing is hedged, so a fresh signature differs from the
        // recorded sample. The sample itself must hash to the recorded value
        // and complete a valid authorization with the fresh SLH-DSA signature.
        let sample = hex::decode(auth["ml_sig_sample_hex"].as_str().unwrap()).unwrap();
        assert_eq!(sample.len(), ML_SIG_LEN);
        assert_eq!(auth["ml_sig_sample_sha3_256"], sha3_hex(&sample));
        assert_ne!(sample.as_slice(), s.auth.ml_sig.as_slice());
        assert!(verify_auth(&k.bundle, &a, &sample, s.auth.slh_sig.as_ref()));

        // The FIPS 204 deterministic variant (rnd = 32 zero bytes) is
        // reproducible by any implementation; its hash is recorded as well.
        let deterministic = k
            .key
            .ml_sk
            .try_sign_with_seed(&[0u8; 32], &a, CTX_ML)
            .unwrap();
        assert_eq!(
            auth["ml_sig_deterministic_sha3_256"],
            sha3_hex(&deterministic)
        );
        assert!(verify_auth(
            &k.bundle,
            &a,
            &deterministic,
            s.auth.slh_sig.as_ref()
        ));
    }
}
