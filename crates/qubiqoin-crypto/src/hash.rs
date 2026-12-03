// Derived from Genoryn Krypton (krypton-crypto/src/hash.rs); see NOTICE.

//! Domain-separated byte-oriented hash functions.
//!
//! [`tagged`] is `H` and [`tagged_parts`] is `HP` of the consensus
//! specification, section 1.1. Their byte-level definition is unchanged from
//! upstream; only the tags passed to them differ (see [`crate::domains`]).

use sha3::digest::{ExtendableOutput, Update, XofReader};
use sha3::{Digest as _, Sha3_256, Shake256};

pub type Hash32 = [u8; 32];

/// `SHA3-256(len(tag) || tag || data)`: the identifier hash of the protocol.
pub fn tagged(tag: &str, data: &[u8]) -> Hash32 {
    let mut h = Sha3_256::new();
    sha3::Digest::update(&mut h, (tag.len() as u16).to_le_bytes());
    sha3::Digest::update(&mut h, tag.as_bytes());
    sha3::Digest::update(&mut h, data);
    h.finalize().into()
}

/// Tagged hash over several parts, each length-prefixed (no ambiguity).
pub fn tagged_parts(tag: &str, parts: &[&[u8]]) -> Hash32 {
    let mut h = Sha3_256::new();
    sha3::Digest::update(&mut h, (tag.len() as u16).to_le_bytes());
    sha3::Digest::update(&mut h, tag.as_bytes());
    for p in parts {
        sha3::Digest::update(&mut h, (p.len() as u64).to_le_bytes());
        sha3::Digest::update(&mut h, p);
    }
    h.finalize().into()
}

/// SHAKE256 expansion with a domain tag, used for deterministic key derivation.
pub fn shake(tag: &str, data: &[u8], out: &mut [u8]) {
    let mut x = Shake256::default();
    x.update(&(tag.len() as u16).to_le_bytes());
    x.update(tag.as_bytes());
    x.update(data);
    x.finalize_xof().read(out);
}

pub fn blake3(data: &[u8]) -> Hash32 {
    *::blake3::hash(data).as_bytes()
}

/// Plain SHA-256 (FIPS 180-4), untagged.
///
/// Used only for hash locks (specification sections 1.1 and 4), so that a
/// preimage revealed on QUBIQOIN is the same one that unlocks a Bitcoin HTLC.
/// Nothing else in the protocol may use it.
pub fn sha256(data: &[u8]) -> Hash32 {
    use sha2::Digest as _;
    sha2::Sha256::digest(data).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h32(s: &str) -> Hash32 {
        hex::decode(s).unwrap().try_into().unwrap()
    }

    #[test]
    fn tags_separate() {
        assert_ne!(tagged("a", b"x"), tagged("b", b"x"));
        assert_ne!(
            tagged_parts("t", &[b"ab", b"c"]),
            tagged_parts("t", &[b"a", b"bc"])
        );
    }

    // Expected values in the three tests below were computed independently
    // with Python's hashlib:
    //   H(tag, data)  = sha3_256(struct.pack('<H', len(tag)) + tag + data)
    //   HP(tag, p..)  = sha3_256(struct.pack('<H', len(tag)) + tag
    //                            + b''.join(struct.pack('<Q', len(p)) + p))
    //   shake         = shake_256(struct.pack('<H', len(tag)) + tag + data)

    #[test]
    fn tagged_known_answers() {
        assert_eq!(
            tagged("test", b"vector"),
            h32("5b1940d701232344cf40bb3d8f758de6573c4e83e3ecdff4bf87e2e57a6fca59")
        );
        assert_eq!(
            tagged("", b""),
            h32("762ba6a3d9312bf3e6dc71e74f34208e889fc44e6ff400724deecfeda7d5b3ce")
        );
        assert_eq!(
            tagged("Qubiqoin/keybundle/v1", b"abc"),
            h32("ba6f403db5c226810de6d5ad192b562c7b6ba9efcc8b66e9a96a7b21b37ade80")
        );
        assert_eq!(
            tagged("Qubiqoin/block", &[0u8; 300]),
            h32("ab9037281695a045bb06fd0e286846fb82c71ed751ebebfab0565be7bd862384")
        );
    }

    #[test]
    fn tagged_parts_known_answers() {
        assert_eq!(
            tagged_parts("t", &[b"ab", b"c"]),
            h32("84910b3ae08e67d3fe05498087fee76af50e0ec395b386558e74f317789ce42f")
        );
        assert_eq!(
            tagged_parts("t", &[b"a", b"bc"]),
            h32("a8021234bedbfaf3be1145ee0fa7a3584fecaac86c63ec7f090636c645017b11")
        );
        assert_eq!(
            tagged_parts("t", &[]),
            h32("f668a6e980342602aa8ab6e82286f3dcbefc278f0777d9b26023d4cbf08cc3fe")
        );
        assert_eq!(
            tagged_parts("t", &[b""]),
            h32("f3eaf801a78bda6011f0b9b7be67cd2e01f358bc277a80b820c409199729d71e")
        );
        let genesis: Vec<u8> = (0u8..32).collect();
        assert_eq!(
            tagged_parts("Qubiqoin/domain/v1", &[b"qubiqoin-devnet-1", &genesis]),
            h32("2b534b6158c234ad7af429be988b190a417641c9d6993fa96c23b1499e98ba06")
        );
        // The proof-of-work epoch seed keeps its upstream tag.
        assert_eq!(
            tagged_parts(
                "KryptoHash/v1/epoch-seed",
                &[&[1u8; 32], &1u64.to_le_bytes()]
            ),
            h32("36d5e7e38b24bab94696d3b6f616969f7380b12925be1d46590d0816016ebb9e")
        );
    }

    #[test]
    fn shake_known_answer() {
        let mut out = [0u8; 48];
        shake("Qubiqoin/test/shake", b"data", &mut out);
        assert_eq!(
            hex::encode(out),
            "a360c13d4a46bb56c4137785c530edaf1b8a32cf79495de4ad964c6bfdf3d2e1\
             c42064b5dc01bc0727db493b166050f9"
        );
    }

    #[test]
    fn sha256_known_answers() {
        // FIPS 180-4 example ("abc") and the empty string; the third value was
        // computed with Python's hashlib.sha256.
        assert_eq!(
            sha256(b"abc"),
            h32("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
        assert_eq!(
            sha256(b""),
            h32("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")
        );
        assert_eq!(
            sha256(&[0x11; 32]),
            h32("02d449a31fbb267c8f352e9968a79e3e5fc95c1bbeaa502fd6454ebde5a4bedc")
        );
    }

    #[test]
    fn blake3_known_answer() {
        // Official BLAKE3 test vector for the empty input.
        assert_eq!(
            blake3(b""),
            h32("af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262")
        );
    }
}
