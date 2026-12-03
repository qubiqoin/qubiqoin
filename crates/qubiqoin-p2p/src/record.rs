//! Node identity and signed node records.
//!
//! Every node has a persistent identity key: a solo ML-DSA-87 key
//! (`qubiqoin_crypto::pqdual::NodeIdentityKey`) that signs under the fixed
//! context `Qubiqoin/node-id/v1`. The key is created from fresh operating
//! system randomness by this module and by nothing else. It is never derived
//! from a wallet seed, it is unrelated to any payout address, and no spend
//! rule accepts its signatures.
//!
//! `node_id = H("Qubiqoin/node-id/v1", public key)`.
//!
//! A node record is the node's own statement of where it can be reached. It
//! authenticates the *record*, not a connection: the transport stays
//! unauthenticated (see `docs/spec/p2p.md`).
//!
//! This module has no upstream counterpart.

use crate::codec::{DecodeError, MAX_ENDPOINT_LEN, Reader, Writer};
use crate::fsutil;
use crate::message::Capabilities;
use crate::netaddr::{AddrPolicy, canonical};
use crate::tags;
use qubiqoin_crypto::Hash32;
use qubiqoin_crypto::hash::{tagged, tagged_parts};
use qubiqoin_crypto::pqdual::{ML_PK_LEN, ML_SIG_LEN, NodeIdentityKey, verify_node_identity};
use rand_core::{OsRng, RngCore};
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use zeroize::Zeroizing;

pub type NodeId = [u8; 32];

/// The only record format version.
pub const RECORD_VERSION: u8 = 1;
/// Endpoints one record may carry.
pub const MAX_RECORD_ENDPOINTS: usize = 4;
/// How long a node makes its own records valid for.
pub const RECORD_LIFETIME_SECS: u64 = 24 * 3600;
/// A record that expires further in the future than this is refused, so a
/// record cannot be made to live forever.
pub const MAX_RECORD_LIFETIME_SECS: u64 = 48 * 3600;
/// Encoded size of a record without endpoints.
pub const MIN_RECORD_LEN: usize = 1 + 32 + ML_PK_LEN + 8 + 8 + 4 + 1 + ML_SIG_LEN;
/// Largest encoded size of a record.
pub const MAX_RECORD_LEN: usize = MIN_RECORD_LEN + MAX_RECORD_ENDPOINTS * MAX_ENDPOINT_LEN;

const KEY_FILE_MAGIC: &[u8; 8] = b"QBQNKEY1";
const KEY_FILE_LEN: usize = 8 + 32 + 32;

pub fn node_id_of(public_key: &[u8]) -> NodeId {
    tagged(tags::NODE_ID, public_key)
}

/// What a record is bound to: a record signed for one network is not valid
/// on another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NetworkBinding {
    pub magic: [u8; 4],
    pub genesis: Hash32,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RecordError {
    #[error("node id is not the hash of the public key")]
    IdMismatch,
    #[error("record has expired")]
    Expired,
    #[error("record expires too far in the future")]
    ExpiryTooFar,
    #[error("record carries an endpoint this network does not accept")]
    BadEndpoint,
    #[error("too many endpoints")]
    TooManyEndpoints,
    #[error("signature does not verify")]
    BadSignature,
    #[error("record is not newer than the one already held (have {have}, got {got})")]
    Replayed { have: u64, got: u64 },
    #[error("signing failed")]
    Signing,
}

/// What happened to the identity key file at start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdentityFile {
    Loaded,
    Created,
    /// The file was damaged; it was set aside under this name (when the
    /// rename worked) and a new identity was created.
    Recreated(Option<std::path::PathBuf>),
}

/// This node's identity key.
pub struct NodeIdentity {
    key: NodeIdentityKey,
    id: NodeId,
}

impl std::fmt::Debug for NodeIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "NodeIdentity({})", hex::encode(&self.id[..8]))
    }
}

impl NodeIdentity {
    /// A new identity from operating system randomness.
    pub fn generate() -> Self {
        let mut seed = Zeroizing::new([0u8; 32]);
        OsRng.fill_bytes(seed.as_mut());
        Self::from_seed(&seed)
    }

    /// Private to the crate on purpose: the public constructors only take
    /// fresh randomness or this module's own key file, so a wallet seed
    /// cannot be handed in by mistake.
    pub(crate) fn from_seed(seed: &[u8; 32]) -> Self {
        let key = NodeIdentityKey::from_seed(seed);
        let id = node_id_of(key.public_bytes());
        Self { key, id }
    }

    /// Loads the identity from `path`, or creates the file. A damaged file
    /// is set aside and replaced by a new identity.
    pub fn load_or_create(path: &Path, now: u64) -> std::io::Result<(Self, IdentityFile)> {
        match std::fs::read(path) {
            Ok(bytes) => {
                if let Some(seed) = parse_key_file(&bytes) {
                    return Ok((Self::from_seed(&seed), IdentityFile::Loaded));
                }
                let aside = fsutil::move_aside(path, now);
                let id = Self::create_file(path)?;
                Ok((id, IdentityFile::Recreated(aside)))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                Ok((Self::create_file(path)?, IdentityFile::Created))
            }
            Err(e) => Err(e),
        }
    }

    fn create_file(path: &Path) -> std::io::Result<Self> {
        let mut seed = Zeroizing::new([0u8; 32]);
        OsRng.fill_bytes(seed.as_mut());
        let mut file = Zeroizing::new(Vec::with_capacity(KEY_FILE_LEN));
        file.extend_from_slice(KEY_FILE_MAGIC);
        file.extend_from_slice(seed.as_ref());
        let sum = tagged(tags::NODE_KEY_FILE, &file);
        file.extend_from_slice(&sum);
        if let Some(dir) = path.parent()
            && !dir.as_os_str().is_empty()
        {
            std::fs::create_dir_all(dir)?;
        }
        fsutil::write_atomic(path, &file)?;
        Ok(Self::from_seed(&seed))
    }

    pub fn id(&self) -> NodeId {
        self.id
    }

    pub fn public_key(&self) -> &[u8; ML_PK_LEN] {
        self.key.public_bytes()
    }

    /// Signs a record for this node.
    pub fn sign_record(
        &self,
        binding: &NetworkBinding,
        endpoints: &[SocketAddr],
        capabilities: Capabilities,
        seq: u64,
        expiry: u64,
    ) -> Result<NodeRecord, RecordError> {
        if endpoints.len() > MAX_RECORD_ENDPOINTS {
            return Err(RecordError::TooManyEndpoints);
        }
        let mut record = NodeRecord {
            node_id: self.id,
            public_key: self.key.public_bytes().to_vec(),
            endpoints: endpoints.iter().map(|a| canonical(*a)).collect(),
            capabilities,
            seq,
            expiry,
            signature: Vec::new(),
        };
        record.signature = self
            .key
            .sign(&record.signed_message(binding))
            .map_err(|_| RecordError::Signing)?;
        Ok(record)
    }
}

fn parse_key_file(bytes: &[u8]) -> Option<Zeroizing<[u8; 32]>> {
    if bytes.len() != KEY_FILE_LEN || &bytes[..8] != KEY_FILE_MAGIC {
        return None;
    }
    if tagged(tags::NODE_KEY_FILE, &bytes[..40])[..] != bytes[40..] {
        return None;
    }
    let mut seed = Zeroizing::new([0u8; 32]);
    seed.copy_from_slice(&bytes[8..40]);
    Some(seed)
}

/// A node's signed statement of how to reach it.
#[derive(Clone, PartialEq, Eq)]
pub struct NodeRecord {
    pub node_id: NodeId,
    /// ML-DSA-87 public key, [`ML_PK_LEN`] bytes.
    pub public_key: Vec<u8>,
    pub endpoints: Vec<SocketAddr>,
    pub capabilities: Capabilities,
    /// Grows with every record a node signs; a receiver keeps the highest.
    pub seq: u64,
    /// Unix seconds after which the record is void.
    pub expiry: u64,
    /// ML-DSA-87 signature, [`ML_SIG_LEN`] bytes.
    pub signature: Vec<u8>,
}

impl std::fmt::Debug for NodeRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NodeRecord")
            .field("node_id", &hex::encode(&self.node_id[..8]))
            .field("endpoints", &self.endpoints)
            .field("capabilities", &self.capabilities)
            .field("seq", &self.seq)
            .field("expiry", &self.expiry)
            .finish()
    }
}

impl NodeRecord {
    fn encode_body(&self, w: &mut Writer) {
        w.u8(RECORD_VERSION)
            .raw(&self.node_id)
            .raw(&self.public_key)
            .u64(self.seq)
            .u64(self.expiry)
            .u32(self.capabilities.bits())
            .u8(self.endpoints.len() as u8);
        for e in &self.endpoints {
            w.endpoint(*e);
        }
    }

    pub fn encode(&self, w: &mut Writer) {
        self.encode_body(w);
        w.raw(&self.signature);
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut w = Writer::default();
        self.encode(&mut w);
        w.0
    }

    /// Reads the structure of a record. Nothing is verified here: this is
    /// cheap, and the signature is checked only when the record is about to
    /// be used (see [`NodeRecord::verify`]).
    pub fn decode(r: &mut Reader) -> Result<Self, DecodeError> {
        if r.u8()? != RECORD_VERSION {
            return Err(DecodeError::Invalid("node record version"));
        }
        let node_id = r.array::<32>()?;
        let public_key = r.take(ML_PK_LEN)?.to_vec();
        let seq = r.u64()?;
        let expiry = r.u64()?;
        let capabilities = Capabilities::from_bits(r.u32()?);
        let n = r.u8()? as usize;
        if n > MAX_RECORD_ENDPOINTS {
            return Err(DecodeError::TooLong("node record endpoints"));
        }
        let mut endpoints = Vec::with_capacity(n);
        for _ in 0..n {
            let e = r.endpoint()?;
            if endpoints.contains(&e) {
                return Err(DecodeError::Invalid("duplicate node record endpoint"));
            }
            endpoints.push(e);
        }
        let signature = r.take(ML_SIG_LEN)?.to_vec();
        Ok(Self {
            node_id,
            public_key,
            endpoints,
            capabilities,
            seq,
            expiry,
            signature,
        })
    }

    pub fn from_bytes(b: &[u8]) -> Result<Self, DecodeError> {
        let mut r = Reader::new(b);
        let rec = Self::decode(&mut r)?;
        r.finish()?;
        Ok(rec)
    }

    /// The 32-byte message the identity key signs.
    fn signed_message(&self, binding: &NetworkBinding) -> Hash32 {
        let mut w = Writer::default();
        self.encode_body(&mut w);
        tagged_parts(tags::NODE_RECORD, &[&binding.magic, &binding.genesis, &w.0])
    }

    /// The checks that cost almost nothing: the node id is the hash of the
    /// key, the record has not expired and does not claim to live too long,
    /// and every endpoint is one this network accepts.
    pub fn check(&self, now: u64, policy: &AddrPolicy) -> Result<(), RecordError> {
        if self.endpoints.len() > MAX_RECORD_ENDPOINTS {
            return Err(RecordError::TooManyEndpoints);
        }
        if self.expiry <= now {
            return Err(RecordError::Expired);
        }
        if self.expiry - now > MAX_RECORD_LIFETIME_SECS {
            return Err(RecordError::ExpiryTooFar);
        }
        if self
            .endpoints
            .iter()
            .any(|e| !policy.accepts_advertised(*e))
        {
            return Err(RecordError::BadEndpoint);
        }
        if node_id_of(&self.public_key) != self.node_id {
            return Err(RecordError::IdMismatch);
        }
        Ok(())
    }

    /// The expensive check: one ML-DSA-87 verification.
    pub fn verify_signature(&self, binding: &NetworkBinding) -> bool {
        verify_node_identity(
            &self.public_key,
            &self.signed_message(binding),
            &self.signature,
        )
    }

    /// Full verification: [`NodeRecord::check`], then the signature.
    pub fn verify(
        self,
        binding: &NetworkBinding,
        now: u64,
        policy: &AddrPolicy,
    ) -> Result<VerifiedRecord, RecordError> {
        self.check(now, policy)?;
        if !self.verify_signature(binding) {
            return Err(RecordError::BadSignature);
        }
        Ok(VerifiedRecord(Arc::new(self)))
    }
}

/// A record whose signature has been verified. Only [`NodeRecord::verify`]
/// creates one, so code that takes this type cannot be handed an unchecked
/// record: the routing table stores it and a dial requires it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedRecord(Arc<NodeRecord>);

impl VerifiedRecord {
    pub fn record(&self) -> &Arc<NodeRecord> {
        &self.0
    }

    /// Tests of table and lookup logic need thousands of records with chosen
    /// contents; signing each would only slow them down. Not compiled into
    /// the library.
    #[cfg(test)]
    pub(crate) fn unverified_for_tests(rec: NodeRecord) -> Self {
        Self(Arc::new(rec))
    }
}

impl std::ops::Deref for VerifiedRecord {
    type Target = NodeRecord;
    fn deref(&self) -> &NodeRecord {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;

    fn binding() -> NetworkBinding {
        NetworkBinding {
            magic: *b"QBQ1",
            genesis: [7u8; 32],
        }
    }

    fn public() -> AddrPolicy {
        AddrPolicy {
            allow_private: false,
        }
    }

    fn endpoints() -> Vec<SocketAddr> {
        vec![
            "8.8.4.4:40333".parse().unwrap(),
            "[2a01:4f8::1]:40333".parse().unwrap(),
        ]
    }

    fn record(id: &NodeIdentity, seq: u64, expiry: u64) -> NodeRecord {
        id.sign_record(&binding(), &endpoints(), Capabilities::FULL, seq, expiry)
            .unwrap()
    }

    #[test]
    fn a_signed_record_verifies_and_round_trips() {
        let id = NodeIdentity::from_seed(&[1u8; 32]);
        assert_eq!(id.id(), node_id_of(id.public_key()));
        let rec = record(&id, 5, NOW + RECORD_LIFETIME_SECS);
        assert_eq!(rec.node_id, id.id());
        let bytes = rec.to_bytes();
        assert_eq!(bytes.len(), MIN_RECORD_LEN + 7 + 19);
        assert!(bytes.len() <= MAX_RECORD_LEN);
        let back = NodeRecord::from_bytes(&bytes).unwrap();
        assert_eq!(back, rec);
        let v = back.verify(&binding(), NOW, &public()).unwrap();
        assert_eq!(v.seq, 5);
        assert_eq!(v.endpoints, endpoints());
        // A record without endpoints is valid too (a node that cannot be reached).
        let none = id
            .sign_record(&binding(), &[], Capabilities::LIGHT, 1, NOW + 10)
            .unwrap();
        assert_eq!(none.to_bytes().len(), MIN_RECORD_LEN);
        assert!(none.verify(&binding(), NOW, &public()).is_ok());
    }

    #[test]
    fn every_signed_field_is_covered_by_the_signature() {
        let id = NodeIdentity::from_seed(&[2u8; 32]);
        let rec = record(&id, 5, NOW + 1000);
        let verify = |r: NodeRecord| r.verify(&binding(), NOW, &public());

        let mut r = rec.clone();
        r.seq += 1;
        assert_eq!(verify(r), Err(RecordError::BadSignature));
        let mut r = rec.clone();
        r.expiry += 1;
        assert_eq!(verify(r), Err(RecordError::BadSignature));
        let mut r = rec.clone();
        r.capabilities = Capabilities::ARCHIVE;
        assert_eq!(verify(r), Err(RecordError::BadSignature));
        let mut r = rec.clone();
        r.endpoints[0] = "8.8.4.5:40333".parse().unwrap();
        assert_eq!(verify(r), Err(RecordError::BadSignature));
        let mut r = rec.clone();
        r.endpoints.pop();
        assert_eq!(verify(r), Err(RecordError::BadSignature));
        let mut r = rec.clone();
        r.signature[100] ^= 1;
        assert_eq!(verify(r), Err(RecordError::BadSignature));
        let mut r = rec.clone();
        r.signature.pop();
        assert_eq!(verify(r), Err(RecordError::BadSignature));
        // Another network, or another genesis under the same magic.
        let other = NetworkBinding {
            magic: *b"QBT1",
            genesis: [7u8; 32],
        };
        assert_eq!(
            rec.clone().verify(&other, NOW, &public()),
            Err(RecordError::BadSignature)
        );
        let other = NetworkBinding {
            magic: *b"QBQ1",
            genesis: [8u8; 32],
        };
        assert_eq!(
            rec.clone().verify(&other, NOW, &public()),
            Err(RecordError::BadSignature)
        );
        assert!(verify(rec).is_ok());
    }

    #[test]
    fn a_record_under_the_wrong_key_is_rejected() {
        let a = NodeIdentity::from_seed(&[3u8; 32]);
        let b = NodeIdentity::from_seed(&[4u8; 32]);
        let rec = record(&a, 1, NOW + 1000);
        // B's key with A's id: the id is not the hash of the key.
        let mut r = rec.clone();
        r.public_key = b.public_key().to_vec();
        assert_eq!(
            r.verify(&binding(), NOW, &public()),
            Err(RecordError::IdMismatch)
        );
        // B's key and B's id over A's signature: the signature fails.
        let mut r = rec.clone();
        r.public_key = b.public_key().to_vec();
        r.node_id = b.id();
        assert_eq!(
            r.verify(&binding(), NOW, &public()),
            Err(RecordError::BadSignature)
        );
        // A's record body signed by B and presented as A's.
        let forged = b
            .sign_record(&binding(), &endpoints(), Capabilities::FULL, 9, NOW + 1000)
            .unwrap();
        let mut r = rec;
        r.seq = 9;
        r.signature = forged.signature;
        assert_eq!(
            r.verify(&binding(), NOW, &public()),
            Err(RecordError::BadSignature)
        );
        // A signature by the right key over the bare record body, without the
        // record tag and the network binding, is not a record signature.
        let mut r = record(&a, 1, NOW + 1000);
        let mut body = Writer::default();
        r.encode_body(&mut body);
        r.signature = a.key.sign(&body.0).unwrap();
        assert_eq!(
            r.verify(&binding(), NOW, &public()),
            Err(RecordError::BadSignature)
        );
    }

    #[test]
    fn expired_and_immortal_records_are_rejected() {
        let id = NodeIdentity::from_seed(&[6u8; 32]);
        let check = |expiry: u64| record(&id, 1, expiry).verify(&binding(), NOW, &public());
        assert_eq!(check(NOW), Err(RecordError::Expired));
        assert_eq!(check(NOW - 1), Err(RecordError::Expired));
        assert_eq!(check(0), Err(RecordError::Expired));
        assert!(check(NOW + 1).is_ok());
        assert!(check(NOW + MAX_RECORD_LIFETIME_SECS).is_ok());
        assert_eq!(
            check(NOW + MAX_RECORD_LIFETIME_SECS + 1),
            Err(RecordError::ExpiryTooFar)
        );
        assert_eq!(check(u64::MAX), Err(RecordError::ExpiryTooFar));
        // A record that was valid becomes invalid when its time passes.
        let rec = record(&id, 1, NOW + 60);
        assert!(rec.clone().verify(&binding(), NOW + 59, &public()).is_ok());
        assert_eq!(
            rec.verify(&binding(), NOW + 60, &public()),
            Err(RecordError::Expired)
        );
    }

    #[test]
    fn records_with_local_endpoints_are_rejected_on_a_public_network() {
        let id = NodeIdentity::from_seed(&[7u8; 32]);
        for bad in ["127.0.0.1:40333", "192.168.1.5:40333", "8.8.8.8:80"] {
            let rec = id
                .sign_record(
                    &binding(),
                    &[bad.parse().unwrap()],
                    Capabilities::FULL,
                    1,
                    NOW + 100,
                )
                .unwrap();
            assert_eq!(
                rec.clone().verify(&binding(), NOW, &public()),
                Err(RecordError::BadEndpoint),
                "{bad}"
            );
            let dev = AddrPolicy {
                allow_private: true,
            };
            assert_eq!(
                rec.verify(&binding(), NOW, &dev).is_ok(),
                !bad.ends_with(":80"),
                "{bad}"
            );
        }
        let five: Vec<SocketAddr> = (0..5)
            .map(|i| format!("8.8.8.{i}:40333").parse().unwrap())
            .collect();
        assert_eq!(
            id.sign_record(&binding(), &five, Capabilities::FULL, 1, NOW + 1)
                .err(),
            Some(RecordError::TooManyEndpoints)
        );
    }

    #[test]
    fn decoding_is_strict() {
        let id = NodeIdentity::from_seed(&[8u8; 32]);
        let bytes = record(&id, 5, NOW + 10).to_bytes();
        for cut in [0, 1, 33, 2000, bytes.len() - 1] {
            assert!(NodeRecord::from_bytes(&bytes[..cut]).is_err(), "{cut}");
        }
        let mut long = bytes.clone();
        long.push(0);
        assert_eq!(NodeRecord::from_bytes(&long), Err(DecodeError::Trailing));
        let mut v = bytes.clone();
        v[0] = 2;
        assert!(NodeRecord::from_bytes(&v).is_err());
        // Five endpoints claimed.
        let at = 1 + 32 + ML_PK_LEN + 8 + 8 + 4;
        let mut v = bytes.clone();
        v[at] = 5;
        assert_eq!(
            NodeRecord::from_bytes(&v),
            Err(DecodeError::TooLong("node record endpoints"))
        );
        // The same endpoint twice.
        let dup = id
            .sign_record(
                &binding(),
                &["8.8.4.4:40333".parse().unwrap()],
                Capabilities::FULL,
                1,
                NOW + 10,
            )
            .unwrap();
        let mut w = Writer::default();
        let mut twice = dup.clone();
        twice.endpoints.push(twice.endpoints[0]);
        twice.encode(&mut w);
        assert!(NodeRecord::from_bytes(&w.0).is_err());
    }

    #[test]
    fn the_identity_file_persists_and_a_damaged_one_is_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub").join("node-identity.key");
        let (a, how) = NodeIdentity::load_or_create(&path, NOW).unwrap();
        assert_eq!(how, IdentityFile::Created);
        assert_eq!(std::fs::read(&path).unwrap().len(), KEY_FILE_LEN);
        let (b, how) = NodeIdentity::load_or_create(&path, NOW).unwrap();
        assert_eq!(how, IdentityFile::Loaded);
        assert_eq!(a.id(), b.id(), "the same identity after a restart");

        // One flipped bit: detected, set aside, replaced.
        let mut bytes = std::fs::read(&path).unwrap();
        bytes[20] ^= 1;
        std::fs::write(&path, &bytes).unwrap();
        let (c, how) = NodeIdentity::load_or_create(&path, NOW).unwrap();
        let IdentityFile::Recreated(Some(aside)) = how else {
            panic!("expected a recreated identity, got {how:?}");
        };
        assert_eq!(std::fs::read(&aside).unwrap(), bytes);
        assert_ne!(c.id(), a.id());
        let (d, how) = NodeIdentity::load_or_create(&path, NOW).unwrap();
        assert_eq!(how, IdentityFile::Loaded);
        assert_eq!(c.id(), d.id());

        // Two generated identities differ.
        assert_ne!(NodeIdentity::generate().id(), NodeIdentity::generate().id());
    }
}
