// Derived from Genoryn Krypton (krypton-crypto/src/kem.rs); see NOTICE.

//! Hybrid key encapsulation: X25519 + ML-KEM-1024 (FIPS 203, NIST level 5).
//!
//! The shared secret is a SHA3 combination of both component secrets and the full
//! transcript, so it stays secret as long as *either* X25519 (classical) or
//! ML-KEM-1024 (post-quantum) is unbroken.
//!
//! QUBIQOIN payments are transparent and do not use this module; it is kept
//! for sealed mailboxes (messages encrypted to a published key).
//!
//! # Secret material in memory
//!
//! What this module does (audit finding QBQ-C-7):
//!
//! * A [`SecretKey`] keeps its two halves on the heap, in the types of the
//!   libraries that use them (`x25519_dalek::StaticSecret`,
//!   `fips203::ml_kem_1024::DecapsKey`). Both wipe themselves when dropped,
//!   moving a `SecretKey` copies two pointers and no key byte, and
//!   decapsulation uses the keys in place: nothing is serialized and parsed
//!   again per call.
//! * Every secret this module names in a local variable (the parts of a
//!   seed, an ephemeral scalar, a shared secret) is held in `Zeroizing` or
//!   in a library type that wipes itself, and is read through a reference
//!   where the library offers one.
//!
//! What it cannot do, in safe Rust or otherwise:
//!
//! * The libraries take keys and seeds **by value**
//!   (`StaticSecret::from([u8; 32])`, `keygen_from_seed(d, z)`) and return
//!   keys and secrets by value. Passing or returning an array is a copy
//!   whose source this code cannot reach afterwards, and a moved-from value
//!   is not dropped, so it is not wiped. Whether such a copy exists in the
//!   compiled program is the optimizer's choice, not the language's.
//! * The same holds for temporaries the compiler makes on its own, for
//!   registers and for spilled registers, and for everything the libraries
//!   do inside (the working state of ML-KEM key generation and
//!   decapsulation is larger than the key).
//! * Nothing here prevents the operating system from writing memory to
//!   swap or to a crash dump.
//!
//! So the guarantee is: no copy of secret key material outlives the call
//! that made it **in a place this module controls**. It is not: no residue
//! on the stack.

use crate::{CryptoError, Result, domains, hash};
use fips203::ml_kem_1024;
use fips203::traits::{Decaps, Encaps, KeyGen, SerDes};
use rand_core::{CryptoRngCore, OsRng, RngCore};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

pub const MLKEM_EK_LEN: usize = ml_kem_1024::EK_LEN;
pub const MLKEM_CT_LEN: usize = ml_kem_1024::CT_LEN;
pub const PUBLIC_KEY_LEN: usize = 32 + MLKEM_EK_LEN;
pub const CIPHERTEXT_LEN: usize = 32 + MLKEM_CT_LEN;

#[derive(Clone, PartialEq, Eq)]
pub struct PublicKey {
    pub x25519: [u8; 32],
    pub mlkem: Box<[u8; MLKEM_EK_LEN]>,
}

/// The secret key. Both halves live on the heap in self-wiping types; see
/// the module documentation for what that does and does not guarantee.
#[derive(Zeroize, ZeroizeOnDrop)]
pub struct SecretKey {
    x25519: Box<x25519_dalek::StaticSecret>,
    mlkem: Box<ml_kem_1024::DecapsKey>,
    #[zeroize(skip)]
    public: PublicKey,
}

impl core::fmt::Debug for PublicKey {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "HybridKemPublicKey({})",
            hex::encode(&hash::tagged(domains::HYBRID_KEM_FINGERPRINT, &self.to_bytes())[..8])
        )
    }
}

impl PublicKey {
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut v = Vec::with_capacity(PUBLIC_KEY_LEN);
        v.extend_from_slice(&self.x25519);
        v.extend_from_slice(self.mlkem.as_ref());
        v
    }
    pub fn from_bytes(b: &[u8]) -> Result<Self> {
        if b.len() != PUBLIC_KEY_LEN {
            return Err(CryptoError::Encoding("hybrid KEM public key length"));
        }
        let mut mlkem = Box::new([0u8; MLKEM_EK_LEN]);
        mlkem.copy_from_slice(&b[32..]);
        ml_kem_1024::EncapsKey::try_from_bytes(*mlkem)
            .map_err(|_| CryptoError::Encoding("ML-KEM encapsulation key"))?;
        Ok(Self {
            x25519: b[..32].try_into().expect("32"),
            mlkem,
        })
    }
}

impl SecretKey {
    /// Deterministic key generation from 96 bytes of seed material.
    pub fn from_seed(seed: &[u8; 96]) -> Self {
        // The three parts of the seed, each in a buffer that is wiped when
        // this function returns. The libraries take them by value: the
        // copies made by those calls are theirs.
        let part = |from: usize| {
            let mut b = Zeroizing::new([0u8; 32]);
            b.copy_from_slice(&seed[from..from + 32]);
            b
        };
        let (x, d, z) = (part(0), part(32), part(64));
        let x25519 = Box::new(x25519_dalek::StaticSecret::from(*x));
        let (ek, mut dk) = ml_kem_1024::KG::keygen_from_seed(*d, *z);
        let public = PublicKey {
            x25519: x25519_dalek::PublicKey::from(x25519.as_ref()).to_bytes(),
            mlkem: Box::new(ek.into_bytes()),
        };
        // The decapsulation key goes to the heap as a clone, and the value
        // on this stack frame is wiped here: a plain move would leave its
        // bytes behind, because a moved-from value is not dropped.
        let mlkem = Box::new(dk.clone());
        dk.zeroize();
        Self {
            x25519,
            mlkem,
            public,
        }
    }
    pub fn generate() -> Self {
        let mut seed = Zeroizing::new([0u8; 96]);
        OsRng.fill_bytes(seed.as_mut());
        Self::from_seed(&seed)
    }
    pub fn public(&self) -> &PublicKey {
        &self.public
    }

    pub fn decapsulate(&self, ct: &[u8]) -> Result<Zeroizing<[u8; 32]>> {
        if ct.len() != CIPHERTEXT_LEN {
            return Err(CryptoError::Encoding("hybrid KEM ciphertext length"));
        }
        let eph: [u8; 32] = ct[..32].try_into().expect("32");
        // Both keys are used where they are. The X25519 shared secret wipes
        // itself when dropped and is read through a reference.
        let ss_x = self
            .x25519
            .diffie_hellman(&x25519_dalek::PublicKey::from(eph));
        let ct_m = ml_kem_1024::CipherText::try_from_bytes(ct[32..].try_into().expect("len"))
            .map_err(|_| CryptoError::Encoding("ML-KEM ciphertext"))?;
        let ss_m = Zeroizing::new(
            self.mlkem
                .try_decaps(&ct_m)
                .map_err(|_| CryptoError::Failed("decaps"))?
                .into_bytes(),
        );
        Ok(combine(ss_x.as_bytes(), &ss_m, ct, &self.public))
    }
}

/// Encapsulates to `pk`, returning (ciphertext, shared secret).
pub fn encapsulate(pk: &PublicKey) -> Result<(Vec<u8>, Zeroizing<[u8; 32]>)> {
    encapsulate_with_rng(pk, &mut OsRng)
}

pub fn encapsulate_with_rng(
    pk: &PublicKey,
    rng: &mut impl CryptoRngCore,
) -> Result<(Vec<u8>, Zeroizing<[u8; 32]>)> {
    let mut e = Zeroizing::new([0u8; 32]);
    rng.fill_bytes(e.as_mut());
    let eph = x25519_dalek::StaticSecret::from(*e);
    let eph_pub = x25519_dalek::PublicKey::from(&eph).to_bytes();
    // Wipes itself when dropped; read through a reference below.
    let ss_x = eph.diffie_hellman(&x25519_dalek::PublicKey::from(pk.x25519));
    let ek = ml_kem_1024::EncapsKey::try_from_bytes(*pk.mlkem)
        .map_err(|_| CryptoError::Encoding("ML-KEM encapsulation key"))?;
    let (ss_m, ct_m) = ek
        .try_encaps_with_rng(rng)
        .map_err(|_| CryptoError::Failed("encaps"))?;
    let ss_m = Zeroizing::new(ss_m.into_bytes());
    let mut ct = Vec::with_capacity(CIPHERTEXT_LEN);
    ct.extend_from_slice(&eph_pub);
    ct.extend_from_slice(&ct_m.into_bytes());
    let ss = combine(ss_x.as_bytes(), &ss_m, &ct, pk);
    Ok((ct, ss))
}

fn combine(ss_x: &[u8; 32], ss_m: &[u8; 32], ct: &[u8], pk: &PublicKey) -> Zeroizing<[u8; 32]> {
    Zeroizing::new(hash::tagged_parts(
        domains::HYBRID_KEM,
        &[ss_m, ss_x, ct, &pk.x25519, pk.mlkem.as_ref()],
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hybrid_kem_roundtrip() {
        let sk = SecretKey::from_seed(&[3u8; 96]);
        let (ct, ss) = encapsulate(sk.public()).unwrap();
        assert_eq!(ct.len(), CIPHERTEXT_LEN);
        assert_eq!(*sk.decapsulate(&ct).unwrap(), *ss);
        let other = SecretKey::from_seed(&[4u8; 96]);
        // ML-KEM uses implicit rejection: a wrong key yields an unrelated secret.
        assert_ne!(*other.decapsulate(&ct).unwrap(), *ss);
        let pk2 = PublicKey::from_bytes(&sk.public().to_bytes()).unwrap();
        assert_eq!(&pk2, sk.public());
    }

    /// A deterministic generator, for known answers only.
    struct Counter(u64);

    impl RngCore for Counter {
        fn next_u32(&mut self) -> u32 {
            self.next_u64() as u32
        }
        fn next_u64(&mut self) -> u64 {
            let mut b = [0u8; 8];
            self.fill_bytes(&mut b);
            u64::from_le_bytes(b)
        }
        fn fill_bytes(&mut self, dest: &mut [u8]) {
            for chunk in dest.chunks_mut(32) {
                let block = hash::tagged("test/kem/counter", &self.0.to_le_bytes());
                chunk.copy_from_slice(&block[..chunk.len()]);
                self.0 += 1;
            }
        }
        fn try_fill_bytes(
            &mut self,
            dest: &mut [u8],
        ) -> core::result::Result<(), rand_core::Error> {
            self.fill_bytes(dest);
            Ok(())
        }
    }

    impl rand_core::CryptoRng for Counter {}

    /// Known answers, computed before the secret key was changed to hold its
    /// two halves in the libraries' own self-wiping types (audit finding
    /// QBQ-C-7): the keys derived from a seed, the ciphertext and the shared
    /// secret are bit for bit what they were.
    #[test]
    fn key_generation_and_encapsulation_known_answers() {
        let mut seed = [0u8; 96];
        for (i, b) in seed.iter_mut().enumerate() {
            *b = i as u8;
        }
        let sk = SecretKey::from_seed(&seed);
        let fp = |b: &[u8]| hex::encode(hash::tagged("test/kem/fingerprint", b));
        let (ct, ss) = encapsulate_with_rng(sk.public(), &mut Counter(1)).unwrap();
        assert_eq!(
            fp(&sk.public().to_bytes()),
            "6a38f8516a0b130eaa2d7ca7c5b3bd3791ce17abd94741f7ed9b8790467fc2bf"
        );
        assert_eq!(
            fp(&ct),
            "67a7fff9336c73ef9d0e977b4388d69f024fd4a1325181cb73d85e40d3a91b72"
        );
        assert_eq!(
            hex::encode(*ss),
            "61940bea03a05160498bcaf28e34086b88571784ade7ee3e4bc4d093698354f0"
        );
        assert_eq!(*sk.decapsulate(&ct).unwrap(), *ss);
        // A key that was moved (its two halves stay where they are on the
        // heap) and a second key from the same seed give the same answers.
        let moved = Box::new(sk);
        assert_eq!(*moved.decapsulate(&ct).unwrap(), *ss);
        let again = SecretKey::from_seed(&seed);
        assert_eq!(again.public(), moved.public());
        assert_eq!(*again.decapsulate(&ct).unwrap(), *ss);
    }

    /// Wiping a key by hand clears both halves: it no longer decapsulates
    /// to the shared secret. (That the memory is cleared when a key is
    /// dropped cannot be observed from safe code; the two key types derive
    /// `ZeroizeOnDrop` in their crates.)
    #[test]
    fn a_wiped_key_no_longer_decapsulates() {
        let mut sk = SecretKey::from_seed(&[6u8; 96]);
        let (ct, ss) = encapsulate(sk.public()).unwrap();
        assert_eq!(*sk.decapsulate(&ct).unwrap(), *ss);
        sk.zeroize();
        assert_eq!(sk.x25519.as_bytes(), &[0u8; 32]);
        match sk.decapsulate(&ct) {
            Ok(other) => assert_ne!(*other, *ss),
            Err(e) => assert!(matches!(e, CryptoError::Failed(_))),
        }
    }

    #[test]
    fn wrong_lengths_are_rejected() {
        let sk = SecretKey::from_seed(&[3u8; 96]);
        let pk = sk.public().to_bytes();
        assert_eq!(pk.len(), PUBLIC_KEY_LEN);
        assert!(PublicKey::from_bytes(&pk[..pk.len() - 1]).is_err());
        let mut long = pk.clone();
        long.push(0);
        assert!(PublicKey::from_bytes(&long).is_err());
        let (ct, _) = encapsulate(sk.public()).unwrap();
        assert!(sk.decapsulate(&ct[..ct.len() - 1]).is_err());
    }

    #[test]
    fn tampered_ciphertext_changes_the_secret() {
        let sk = SecretKey::from_seed(&[5u8; 96]);
        let (mut ct, ss) = encapsulate(sk.public()).unwrap();
        // Flip a bit in the X25519 part, then in the ML-KEM part.
        ct[0] ^= 1;
        assert_ne!(*sk.decapsulate(&ct).unwrap(), *ss);
        ct[0] ^= 1;
        ct[40] ^= 1;
        assert_ne!(*sk.decapsulate(&ct).unwrap(), *ss);
        ct[40] ^= 1;
        assert_eq!(*sk.decapsulate(&ct).unwrap(), *ss);
    }
}
