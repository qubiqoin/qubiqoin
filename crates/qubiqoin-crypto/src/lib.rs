// Derived from Genoryn Krypton (krypton-crypto/src/lib.rs); see NOTICE.

//! Post-quantum cryptographic primitives used by QUBIQOIN.
//!
//! Every primitive here is either hash-based or a NIST post-quantum standard:
//!
//! * [`hash`]: domain-separated SHA3-256 / SHAKE256 / BLAKE3, plus SHA-256 for
//!   hash locks.
//! * [`domains`]: the registry of every project domain tag.
//! * [`pqdual`]: PQ-DUAL-v1, the paired ML-DSA-87 (FIPS 204) **and**
//!   SLH-DSA-SHAKE-256s (FIPS 205) authorization. Both components are always
//!   required.
//! * [`kem`]: hybrid X25519 + ML-KEM-1024 (FIPS 203) key encapsulation.
//! * [`aead`]: XChaCha20-Poly1305 authenticated encryption.
//! * [`kdf`]: Argon2id password hashing and SHAKE256 key derivation.
//!
//! The normative description is `docs/spec/consensus-v1.md`.

#![forbid(unsafe_code)]

pub mod aead;
pub mod domains;
pub mod hash;
pub mod kdf;
pub mod kem;
pub mod pqdual;

pub use hash::Hash32;

#[derive(Debug, thiserror::Error)]
pub enum CryptoError {
    #[error("invalid encoding: {0}")]
    Encoding(&'static str),
    #[error("cryptographic operation failed: {0}")]
    Failed(&'static str),
    #[error("authentication failed")]
    Auth,
}

pub type Result<T> = core::result::Result<T, CryptoError>;
