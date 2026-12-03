// Derived from Genoryn Krypton (krypton-crypto/src/kdf.rs); see NOTICE.

//! Password hashing (Argon2id) and deterministic key derivation.

use crate::{CryptoError, Result, domains};
use zeroize::Zeroizing;

/// Argon2id parameters stored next to every encrypted wallet file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Argon2Params {
    pub m_cost_kib: u32,
    pub t_cost: u32,
    pub p_cost: u32,
}

impl Argon2Params {
    /// 256 MiB, 3 passes: strong for desktop wallets.
    pub const STRONG: Self = Self {
        m_cost_kib: 256 * 1024,
        t_cost: 3,
        p_cost: 4,
    };
    /// Used only by tests.
    pub const TEST: Self = Self {
        m_cost_kib: 1024,
        t_cost: 1,
        p_cost: 1,
    };
}

pub fn argon2id(password: &[u8], salt: &[u8; 32], p: Argon2Params) -> Result<Zeroizing<[u8; 32]>> {
    let params = argon2::Params::new(p.m_cost_kib, p.t_cost, p.p_cost, Some(32))
        .map_err(|_| CryptoError::Failed("argon2 parameters"))?;
    let a = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
    let mut out = Zeroizing::new([0u8; 32]);
    a.hash_password_into(password, salt, out.as_mut())
        .map_err(|_| CryptoError::Failed("argon2"))?;
    Ok(out)
}

/// Derives `N` bytes for `purpose` from a master seed with SHAKE256 under the
/// tag `Qubiqoin/KDF/{purpose}`.
pub fn derive<const N: usize>(seed: &[u8], purpose: &str) -> Zeroizing<[u8; N]> {
    let mut out = Zeroizing::new([0u8; N]);
    let tag = format!("{}{purpose}", domains::KDF_PREFIX);
    crate::hash::shake(&tag, seed, out.as_mut());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // Expected values computed independently with Python's hashlib:
    //   shake_256(struct.pack('<H', len(tag)) + tag + seed) with
    //   tag = b"Qubiqoin/KDF/" + purpose.
    #[test]
    fn derive_known_answers() {
        assert_eq!(
            hex::encode(*derive::<32>(&[9u8; 64], "wallet/spend")),
            "cf2281cdfb104b0f66f58fac93083fc2ae1894b5b67e27fd2f52427d3d87b20d"
        );
        assert_eq!(
            hex::encode(*derive::<64>(b"", "x")),
            "8ad345870d79eeba1fa4ee6ddcd31625ac6fb4f1a8a0979e55b8da3c490de757\
             15a56ef3f4118c255e4f56d8f04e00cf80435f0fbb92768c70a50177300b9ec8"
        );
    }

    #[test]
    fn derive_separates_purposes_and_seeds() {
        assert_ne!(*derive::<32>(b"seed", "a"), *derive::<32>(b"seed", "b"));
        assert_ne!(*derive::<32>(b"seed", "a"), *derive::<32>(b"seee", "a"));
    }

    #[test]
    fn argon2id_is_deterministic_and_salted() {
        let a = argon2id(b"password", &[1; 32], Argon2Params::TEST).unwrap();
        let b = argon2id(b"password", &[1; 32], Argon2Params::TEST).unwrap();
        let c = argon2id(b"password", &[2; 32], Argon2Params::TEST).unwrap();
        let d = argon2id(b"passwore", &[1; 32], Argon2Params::TEST).unwrap();
        assert_eq!(*a, *b);
        assert_ne!(*a, *c);
        assert_ne!(*a, *d);
    }
}
