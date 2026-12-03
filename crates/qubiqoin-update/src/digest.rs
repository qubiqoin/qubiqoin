//! The two hashes every release asset is bound by: SHA-256 and SHA3-256.
//!
//! A file is accepted only if its length and both hashes equal the signed
//! values, so a weakness in one hash family alone does not let a different
//! file through.

use sha2::Sha256;
use sha3::{Digest as _, Sha3_256};
use std::io::Read;
use std::path::Path;

/// Length and both hashes of a byte stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Digests {
    pub length: u64,
    pub sha256: [u8; 32],
    pub sha3_256: [u8; 32],
}

/// Feeds the same bytes to SHA-256 and SHA3-256.
#[derive(Default)]
pub struct DualHasher {
    length: u64,
    sha256: Sha256,
    sha3_256: Sha3_256,
}

impl DualHasher {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn update(&mut self, data: &[u8]) {
        self.length += data.len() as u64;
        self.sha256.update(data);
        self.sha3_256.update(data);
    }

    pub fn finish(self) -> Digests {
        Digests {
            length: self.length,
            sha256: self.sha256.finalize().into(),
            sha3_256: self.sha3_256.finalize().into(),
        }
    }
}

/// Hashes everything `reader` yields.
pub fn of_reader(reader: &mut impl Read) -> std::io::Result<Digests> {
    let mut hasher = DualHasher::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finish())
}

/// Hashes a file from disk.
pub fn of_file(path: &Path) -> std::io::Result<Digests> {
    of_reader(&mut std::fs::File::open(path)?)
}

/// Hashes a byte slice.
pub fn of_bytes(data: &[u8]) -> Digests {
    let mut hasher = DualHasher::new();
    hasher.update(data);
    hasher.finish()
}

/// Plain SHA3-256.
pub fn sha3_256(data: &[u8]) -> [u8; 32] {
    Sha3_256::digest(data).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_answers() {
        // FIPS 180-4 and FIPS 202 example values for "abc" and the empty input.
        let d = of_bytes(b"abc");
        assert_eq!(d.length, 3);
        assert_eq!(
            hex::encode(d.sha256),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            hex::encode(d.sha3_256),
            "3a985da74fe225b2045c172d6bd390bd855f086e3e9d525b46bfe24511431532"
        );
        let e = of_bytes(b"");
        assert_eq!(
            hex::encode(e.sha256),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hex::encode(e.sha3_256),
            "a7ffc6f8bf1ed76651c14756a061d662f580ff4de43b49fa82d80a4b80f8434a"
        );
        assert_eq!(sha3_256(b"abc"), d.sha3_256);
    }

    #[test]
    fn streaming_equals_one_shot() {
        let data: Vec<u8> = (0..200_000u32).map(|i| (i * 31 % 251) as u8).collect();
        let mut hasher = DualHasher::new();
        for chunk in data.chunks(777) {
            hasher.update(chunk);
        }
        assert_eq!(hasher.finish(), of_bytes(&data));
        assert_eq!(of_reader(&mut data.as_slice()).unwrap(), of_bytes(&data));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f");
        std::fs::write(&path, &data).unwrap();
        assert_eq!(of_file(&path).unwrap(), of_bytes(&data));
    }
}
