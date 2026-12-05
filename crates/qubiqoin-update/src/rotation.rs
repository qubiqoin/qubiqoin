//! The key record: the root key's statement about the release key.
//!
//! Two keys exist (`docs/spec/releases-and-upgrades.md`, "Keys"):
//!
//! * the **release key** signs manifests. It is used for every release and
//!   every re-issue, so it is the key most likely to be stolen;
//! * the **root key** signs nothing but key records. It stays offline.
//!
//! A key record says "from epoch N on, the release key is K" (replace) or
//! "from epoch N on, there is no release key" (revoke). It is signed by the
//! root key with both PQ-DUAL components, over exactly the bytes below. An
//! updater that verifies a record whose epoch is higher than the epoch it is
//! at stores it and from then on verifies manifests with the key of that
//! record only; the key it trusted before is dead for that installation. A
//! record with an epoch that is not higher is ignored, so an old record can
//! never bring an old key back.
//!
//! Records do not chain: each one is a complete statement by the root key, so
//! an installation that missed several follows the newest one directly.
//!
//! ```text
//! magic            8 bytes   "QBQROTAT"
//! format_version   u16       1
//! project_id       u8 n, n bytes            "qubiqoin"
//! epoch            u64       >= 1; the release key compiled into the first
//!                            builds is epoch 0
//! created          u64       Unix time in seconds, UTC (informational)
//! action           u8        1 replace, 2 revoke
//! release_key      2657 bytes               only when action is 1: the
//!                                           PQ-DUAL key bundle of the
//!                                           release key of this epoch
//! ```
//!
//! Integers are little-endian. A replace record is exactly 2693 bytes, a
//! revoke record exactly 36. The first eight bytes are the domain-separation
//! tag: a manifest starts with `QBQMANIF`, so neither can be read as the
//! other, although both are signed under the release context strings of
//! `qubiqoin_crypto::pqdual`. The two keys must differ.

use crate::manifest::{PROJECT_ID, ROTATION_MAGIC};
use qubiqoin_crypto::pqdual::{KEY_BUNDLE_LEN, KeyBundle};

/// First eight bytes of every key record.
pub const MAGIC: [u8; 8] = ROTATION_MAGIC;
/// The only key record format this code reads and writes.
pub const FORMAT_VERSION: u16 = 1;
/// Length of a key record without a key: a revocation.
pub const REVOKE_LEN: usize = 8 + 2 + 1 + PROJECT_ID.len() + 8 + 8 + 1;
/// Length of a key record that names a release key.
pub const REPLACE_LEN: usize = REVOKE_LEN + KEY_BUNDLE_LEN;
/// Largest key record. Anything longer is refused before any other work.
pub const MAX_KEY_RECORD_LEN: usize = REPLACE_LEN;

const ACTION_REPLACE: u8 = 1;
const ACTION_REVOKE: u8 = 2;

/// What a key record says about the release key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyAction {
    /// From this epoch on the release key is this one, and only this one.
    Replace(KeyBundle),
    /// From this epoch on there is no release key: nothing is accepted until
    /// a record with a higher epoch names one.
    Revoke,
}

/// A statement of the root key about the release key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyRecord {
    /// Strictly increasing over the life of the root key. The release key
    /// compiled into the first builds has epoch 0, so the first record is 1.
    pub epoch: u64,
    /// Creation time, Unix seconds (UTC). Not used in any decision.
    pub created: u64,
    pub action: KeyAction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum KeyRecordError {
    #[error("key record is longer than {MAX_KEY_RECORD_LEN} bytes")]
    TooLarge,
    #[error("key record ends in the middle of a field")]
    Truncated,
    #[error("not a QUBIQOIN key record")]
    BadMagic,
    #[error("key record format {0} is not supported (this build reads format {FORMAT_VERSION})")]
    UnsupportedFormat(u16),
    #[error("key record is for another project")]
    WrongProject,
    #[error("the epoch of a key record must be at least 1")]
    Epoch,
    #[error("the action of a key record must be 1 (replace) or 2 (revoke), not {0}")]
    Action(u8),
    #[error("the release key in the key record is not a key bundle")]
    Key,
    #[error("key record has bytes after its last field")]
    TrailingBytes,
}

impl KeyRecord {
    /// The key this record installs, if it installs one.
    pub fn release_key(&self) -> Option<&KeyBundle> {
        match &self.action {
            KeyAction::Replace(key) => Some(key),
            KeyAction::Revoke => None,
        }
    }

    /// The canonical bytes: what the root key signs.
    pub fn encode(&self) -> Result<Vec<u8>, KeyRecordError> {
        if self.epoch == 0 {
            return Err(KeyRecordError::Epoch);
        }
        let mut out = Vec::with_capacity(REPLACE_LEN);
        out.extend_from_slice(&MAGIC);
        out.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
        out.push(PROJECT_ID.len() as u8);
        out.extend_from_slice(PROJECT_ID.as_bytes());
        out.extend_from_slice(&self.epoch.to_le_bytes());
        out.extend_from_slice(&self.created.to_le_bytes());
        match &self.action {
            KeyAction::Replace(key) => {
                out.push(ACTION_REPLACE);
                out.extend_from_slice(&key.to_bytes());
            }
            KeyAction::Revoke => out.push(ACTION_REVOKE),
        }
        Ok(out)
    }

    /// Parses canonical key record bytes. The order of the checks is part of
    /// the contract: length, magic, format version, project identifier, and
    /// only then the remaining fields.
    ///
    /// This function does not verify a signature. The updater calls it only
    /// on bytes whose root signature it has already verified.
    pub fn parse(bytes: &[u8]) -> Result<Self, KeyRecordError> {
        if bytes.len() > MAX_KEY_RECORD_LEN {
            return Err(KeyRecordError::TooLarge);
        }
        let mut rest = bytes;
        let mut take = |n: usize| -> Result<&[u8], KeyRecordError> {
            if rest.len() < n {
                return Err(KeyRecordError::Truncated);
            }
            let (head, tail) = rest.split_at(n);
            rest = tail;
            Ok(head)
        };
        if take(MAGIC.len()).map_err(|_| KeyRecordError::BadMagic)? != MAGIC {
            return Err(KeyRecordError::BadMagic);
        }
        let format = u16::from_le_bytes(take(2)?.try_into().expect("2"));
        if format != FORMAT_VERSION {
            return Err(KeyRecordError::UnsupportedFormat(format));
        }
        let project_len = take(1)?[0] as usize;
        if take(project_len)? != PROJECT_ID.as_bytes() {
            return Err(KeyRecordError::WrongProject);
        }
        let epoch = u64::from_le_bytes(take(8)?.try_into().expect("8"));
        let created = u64::from_le_bytes(take(8)?.try_into().expect("8"));
        let action = match take(1)?[0] {
            ACTION_REPLACE => KeyAction::Replace(
                KeyBundle::from_bytes(take(KEY_BUNDLE_LEN)?).map_err(|_| KeyRecordError::Key)?,
            ),
            ACTION_REVOKE => KeyAction::Revoke,
            other => return Err(KeyRecordError::Action(other)),
        };
        if !rest.is_empty() {
            return Err(KeyRecordError::TrailingBytes);
        }
        if epoch == 0 {
            return Err(KeyRecordError::Epoch);
        }
        Ok(Self {
            epoch,
            created,
            action,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{MAGIC as MANIFEST_MAGIC, Manifest, ManifestError};
    use crate::testkit;

    fn replace(epoch: u64) -> KeyRecord {
        KeyRecord {
            epoch,
            created: 1_800_000_000,
            action: KeyAction::Replace(testkit::test_only_other_public_key()),
        }
    }

    fn revoke(epoch: u64) -> KeyRecord {
        KeyRecord {
            epoch,
            created: 1_800_000_000,
            action: KeyAction::Revoke,
        }
    }

    #[test]
    fn encoding_is_exactly_the_documented_bytes() {
        assert_eq!(REVOKE_LEN, 36);
        assert_eq!(REPLACE_LEN, 2693);
        let mut want = Vec::new();
        want.extend_from_slice(b"QBQROTAT");
        want.extend_from_slice(&[0x01, 0x00]);
        want.push(8);
        want.extend_from_slice(b"qubiqoin");
        want.extend_from_slice(&[3, 0, 0, 0, 0, 0, 0, 0]);
        want.extend_from_slice(&[0x00, 0xd2, 0x49, 0x6b, 0, 0, 0, 0]);
        want.push(2);
        assert_eq!(revoke(3).encode().unwrap(), want);
        assert_eq!(KeyRecord::parse(&want).unwrap(), revoke(3));

        let key = testkit::test_only_other_public_key();
        let last = want.len() - 1;
        want[last] = 1;
        want.extend_from_slice(&key.to_bytes());
        assert_eq!(want.len(), REPLACE_LEN);
        assert_eq!(replace(3).encode().unwrap(), want);
        let parsed = KeyRecord::parse(&want).unwrap();
        assert_eq!(parsed, replace(3));
        assert_eq!(parsed.release_key(), Some(&key));
        assert_eq!(revoke(3).release_key(), None);
    }

    #[test]
    fn every_truncation_extension_and_single_byte_change_is_refused_or_canonical() {
        for record in [replace(1), revoke(u64::MAX)] {
            let bytes = record.encode().unwrap();
            for len in 0..bytes.len() {
                assert!(KeyRecord::parse(&bytes[..len]).is_err(), "{len}");
            }
            let mut long = bytes.clone();
            long.push(0);
            assert!(KeyRecord::parse(&long).is_err());
            // The header: whatever one byte becomes, the result does not
            // parse or is its own encoding.
            for at in 0..REVOKE_LEN {
                for value in 0..=255u8 {
                    let mut changed = bytes.clone();
                    if changed[at] == value {
                        continue;
                    }
                    changed[at] = value;
                    if let Ok(parsed) = KeyRecord::parse(&changed) {
                        assert_ne!(parsed, record);
                        assert_eq!(parsed.encode().unwrap(), changed, "byte {at}");
                    }
                }
            }
        }
        assert_eq!(
            KeyRecord::parse(&vec![0; MAX_KEY_RECORD_LEN + 1]),
            Err(KeyRecordError::TooLarge)
        );
    }

    #[test]
    fn field_rules() {
        let bytes = replace(5).encode().unwrap();
        let change = |at: usize, value: u8| {
            let mut b = bytes.clone();
            b[at] = value;
            KeyRecord::parse(&b)
        };
        assert_eq!(change(0, b'X'), Err(KeyRecordError::BadMagic));
        assert_eq!(change(8, 2), Err(KeyRecordError::UnsupportedFormat(2)));
        assert_eq!(change(11, b'Q'), Err(KeyRecordError::WrongProject));
        assert_eq!(change(35, 0), Err(KeyRecordError::Action(0)));
        assert_eq!(change(35, 3), Err(KeyRecordError::Action(3)));
        // A revoke action followed by a key, and a replace action without one.
        assert_eq!(change(35, 2), Err(KeyRecordError::TrailingBytes));
        let mut short = revoke(5).encode().unwrap();
        short[35] = 1;
        assert_eq!(KeyRecord::parse(&short), Err(KeyRecordError::Truncated));
        // Key profile byte.
        assert_eq!(change(36, 2), Err(KeyRecordError::Key));
        // Epoch 0 is the compiled-in key and never a record.
        assert_eq!(revoke(0).encode(), Err(KeyRecordError::Epoch));
        let mut zero = revoke(1).encode().unwrap();
        zero[19] = 0;
        assert_eq!(KeyRecord::parse(&zero), Err(KeyRecordError::Epoch));
    }

    /// Domain separation: the two things that are signed under the release
    /// context strings can never be read as each other.
    #[test]
    fn a_key_record_is_not_a_manifest_and_a_manifest_is_not_a_key_record() {
        assert_ne!(MAGIC, MANIFEST_MAGIC);
        for record in [replace(1), revoke(1)] {
            let bytes = record.encode().unwrap();
            assert_eq!(Manifest::parse(&bytes), Err(ManifestError::BadMagic));
            let mut as_manifest = bytes.clone();
            as_manifest[..8].copy_from_slice(&MANIFEST_MAGIC);
            assert!(Manifest::parse(&as_manifest).is_err());
        }
        let manifest = crate::testkit::test_only_sample_manifest()
            .encode()
            .unwrap();
        assert_eq!(KeyRecord::parse(&manifest), Err(KeyRecordError::BadMagic));
        let mut as_record = manifest.clone();
        as_record[..8].copy_from_slice(&MAGIC);
        assert!(KeyRecord::parse(&as_record).is_err());
    }
}
