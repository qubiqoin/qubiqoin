//! Where an installation stands in the rollout of a release.
//!
//! Every installation has a random identifier of 32 bytes, made on its first
//! use and kept next to its update record
//! ([`crate::SequenceStore::installation_id`]). It never leaves the computer:
//! no request carries it and nothing derived from it. From it and the release
//! the installation computes its **bucket**, a number in `0..10000`; it may
//! install the release once the signed rollout
//! ([`crate::manifest::Rollout`]) has reached a share above its bucket.
//!
//! ```text
//! h      = SHA3-256("QBQ-ROLLOUT-BUCKET-1" || installation_id (32 bytes)
//!                   || network (1 byte) || len(version) (1 byte) || version)
//! x      = h[0..8] as u64, little-endian
//! bucket = floor(x * 10000 / 2^64)
//! ```
//!
//! The version is part of the input, so that the installations that take a
//! release first are a different random tenth for every release, not always
//! the same machines. Buckets are uniform: a share of `s` per ten thousand
//! admits a fraction `s / 10000` of the installations, up to rounding of
//! at most one in 2^50.

use crate::manifest::{Network, ROLLOUT_ALL};
use crate::version::Version;

/// Domain separation of the bucket hash.
pub const BUCKET_DOMAIN: &[u8; 20] = b"QBQ-ROLLOUT-BUCKET-1";

/// The bucket of an installation for one release, `0..10000`.
pub fn bucket(installation_id: &[u8; 32], network: Network, version: &Version) -> u16 {
    let text = version.to_string();
    let mut input = Vec::with_capacity(BUCKET_DOMAIN.len() + 32 + 2 + text.len());
    input.extend_from_slice(BUCKET_DOMAIN);
    input.extend_from_slice(installation_id);
    input.push(network.id());
    // A canonical version is at most 64 bytes.
    input.push(text.len().min(u8::MAX as usize) as u8);
    input.extend_from_slice(text.as_bytes());
    let h = crate::digest::sha3_256(&input);
    let x = u64::from_le_bytes(h[..8].try_into().expect("8 bytes"));
    ((u128::from(x) * u128::from(ROLLOUT_ALL)) >> 64) as u16
}

/// A fresh installation identifier from the operating system's random
/// source.
pub fn new_installation_id() -> [u8; 32] {
    use rand_core::{OsRng, RngCore as _};
    let mut id = [0u8; 32];
    OsRng.fill_bytes(&mut id);
    id
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bucket_is_the_documented_hash() {
        let id = [0x42; 32];
        let v = Version::parse("1.2.3").unwrap();
        let mut input = b"QBQ-ROLLOUT-BUCKET-1".to_vec();
        input.extend_from_slice(&[0x42; 32]);
        input.push(1);
        input.push(5);
        input.extend_from_slice(b"1.2.3");
        let h = crate::digest::sha3_256(&input);
        let x = u64::from_le_bytes(h[..8].try_into().unwrap());
        let want = ((u128::from(x) * 10_000) >> 64) as u16;
        assert_eq!(bucket(&id, Network::Mainnet, &v), want);
        // The vector of the specification (section 20).
        assert_eq!(hex::encode(&h[..8]), BUCKET_VECTOR_PREFIX);
        assert_eq!(want, BUCKET_VECTOR);
    }

    /// The first eight bytes of the hash of the specification's example and
    /// the bucket they give: installation id 32 bytes of 0x42, mainnet,
    /// version 1.2.3.
    const BUCKET_VECTOR_PREFIX: &str = "79cbbe263808f44a";
    const BUCKET_VECTOR: u16 = 2927;

    #[test]
    fn buckets_are_uniform_and_change_with_the_release() {
        let v1 = Version::parse("1.0.0").unwrap();
        let v2 = Version::parse("1.0.1").unwrap();
        let mut counts = [0u32; 10];
        let mut moved = 0;
        let n = 20_000u32;
        for i in 0..n {
            let mut id = [0u8; 32];
            id[..4].copy_from_slice(&i.to_le_bytes());
            let a = bucket(&id, Network::Mainnet, &v1);
            assert!(a < ROLLOUT_ALL);
            counts[usize::from(a / 1000)] += 1;
            if a != bucket(&id, Network::Mainnet, &v2) {
                moved += 1;
            }
            assert_eq!(a, bucket(&id, Network::Mainnet, &v1), "deterministic");
        }
        for c in counts {
            // 2000 expected per tenth; five standard deviations is about 212.
            assert!((1788..=2212).contains(&c), "{counts:?}");
        }
        assert!(moved > n * 99 / 100, "{moved}");
        assert_ne!(new_installation_id(), new_installation_id());
    }
}
