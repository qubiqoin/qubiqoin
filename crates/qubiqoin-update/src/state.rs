//! What this installation remembers between checks.
//!
//! * **The key record**, once the root key has replaced or revoked the
//!   compiled-in release key ([`crate::rotation`]): the record's own bytes
//!   and the root key's signature, never a bare key. The epoch and the key
//!   are derived from the record when it is read, and the updater verifies
//!   the signature with the compiled-in root key at every check; a record
//!   that does not verify is dropped and the compiled-in keys apply
//!   (audit finding QBQ-A3-2). An epoch never goes down, so an old key
//!   record can never bring an old key back.
//! * **The highest release sequence number** it has seen under a valid
//!   signature of the release key of that epoch, with the SHA3-256 of the
//!   manifest that carried it. This is the rollback and freeze-then-replay
//!   protection: a manifest is acceptable only if no higher sequence number
//!   was ever seen, and at the stored sequence number only the very manifest
//!   that was seen (recognised by its hash), so that a download that failed,
//!   or a notice the user has not acted on, survives a restart.
//! * **Times**: the newest issue time seen (a lower bound for the real time
//!   that a clock set back cannot undo), and when a current, unexpired
//!   manifest was last verified ([`crate::Freshness`]).
//!
//! The record is small and written atomically (a temporary file renamed over
//! the old one, under a lock file, so two programs that share a data folder
//! cannot interleave). A record that cannot be read is an error, never a
//! silent reset.

use crate::rotation::{KeyAction, KeyRecord, MAX_KEY_RECORD_LEN};
use qubiqoin_crypto::pqdual::{KEY_BUNDLE_LEN, RELEASE_SIG_LEN};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

/// The highest sequence number seen and the manifest that carried it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Accepted {
    /// 0 when no manifest was ever seen.
    pub sequence: u64,
    /// SHA3-256 of the manifest bytes that carried `sequence`.
    pub manifest_digest: Option<[u8; 32]>,
}

/// Which release key this installation verifies manifests with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum StoredKey {
    /// The release key compiled into the build.
    #[default]
    BuiltIn,
    /// The key of a key record the root key signed: the 2657-byte key bundle.
    Replaced(Vec<u8>),
    /// The root key revoked the release key and named no successor. Nothing
    /// is accepted.
    Revoked,
}

/// A key record as published: its bytes and the root key's detached
/// signature over them. Kept so that it can be verified again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedKeyRecord {
    pub record: Vec<u8>,
    pub signature: Vec<u8>,
}

impl SignedKeyRecord {
    pub fn digest(&self) -> [u8; 32] {
        crate::digest::sha3_256(&self.record)
    }

    /// The epoch and the key the record states, read without checking the
    /// signature; `None` if it is not a canonical key record or the
    /// signature is not of the right length.
    pub fn states(&self) -> Option<(u64, StoredKey)> {
        if self.signature.len() != RELEASE_SIG_LEN {
            return None;
        }
        let record = KeyRecord::parse(&self.record).ok()?;
        let key = match &record.action {
            KeyAction::Replace(key) => StoredKey::Replaced(key.to_bytes().to_vec()),
            KeyAction::Revoke => StoredKey::Revoked,
        };
        Some((record.epoch, key))
    }
}

/// Everything the updater remembers. See the module documentation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UpdateRecord {
    /// Epoch of the release key in use: that of `key_record`, or of the
    /// compiled-in key the sequence number belongs to. 0 until a key record
    /// was accepted or a build with a later compiled-in key ran.
    pub key_epoch: u64,
    /// What `key_record` states, or `BuiltIn`.
    pub key: StoredKey,
    /// SHA3-256 of `key_record`, when there is one.
    pub key_record_digest: Option<[u8; 32]>,
    /// The root-signed record that set `key`; `None` for `BuiltIn`. The
    /// updater verifies it with the compiled-in root key at every check.
    pub key_record: Option<SignedKeyRecord>,
    /// Not stored. Why the key part of the stored record was dropped when it
    /// was read (it named a key without a record that can be verified), if
    /// it was; the updater reports it ([`crate::CheckReport::ignored_state`]).
    pub ignored: Option<String>,
    /// Highest sequence number seen under the key of `key_epoch`.
    pub sequence: u64,
    /// SHA3-256 of the manifest that carried `sequence`.
    pub manifest_digest: Option<[u8; 32]>,
    /// Newest issue time seen in a validly signed manifest, capped by the
    /// clock at that moment. Unix seconds.
    pub newest_created: u64,
    /// When the first check ran. Unix seconds, 0 if never.
    pub first_check: u64,
    /// When a current, unexpired manifest was last verified. Unix seconds, 0
    /// if never.
    pub last_fresh: u64,
    /// Expiry of the newest manifest seen (the one at `sequence`), whether or
    /// not it was current when it was seen. Unix seconds, 0 if none.
    pub fresh_until: u64,
}

impl UpdateRecord {
    /// The sequence part of the record.
    pub fn accepted(&self) -> Accepted {
        Accepted {
            sequence: self.sequence,
            manifest_digest: self.manifest_digest,
        }
    }

    /// Whether the fields agree with each other: a key other than the
    /// built-in one is exactly what its stored record states.
    fn consistent(&self) -> bool {
        let key_ok = match (&self.key, &self.key_record) {
            (StoredKey::BuiltIn, None) => self.key_record_digest.is_none(),
            (StoredKey::BuiltIn, Some(_)) => false,
            (key, Some(signed)) => {
                let bundle_ok = match key {
                    StoredKey::Replaced(bundle) => bundle.len() == KEY_BUNDLE_LEN,
                    _ => true,
                };
                bundle_ok
                    && self.key_epoch >= 1
                    && self.key_record_digest == Some(signed.digest())
                    && signed.states() == Some((self.key_epoch, key.clone()))
            }
            (_, None) => false,
        };
        key_ok && (self.sequence == 0) == self.manifest_digest.is_none()
    }

    /// This record with its key part dropped: the built-in key at epoch 0,
    /// no sequence line (it belonged to the dropped key), the times kept.
    pub fn without_key_record(&self, why: &str) -> UpdateRecord {
        UpdateRecord {
            key_epoch: 0,
            key: StoredKey::BuiltIn,
            key_record_digest: None,
            key_record: None,
            sequence: 0,
            manifest_digest: None,
            ignored: Some(why.to_string()),
            ..self.clone()
        }
    }

    /// `next` merged over `self`, or the reason it would take the record
    /// back. The epoch never goes down; within an epoch the sequence number
    /// never goes down and its manifest never changes; times never go down.
    fn advanced_to(&self, next: &UpdateRecord) -> Result<UpdateRecord, StateError> {
        if !next.consistent() {
            return Err(StateError::Io(
                "the update record to store is not consistent".to_string(),
            ));
        }
        if next.key_epoch < self.key_epoch {
            return Err(StateError::KeyEpochWouldGoBack {
                current: self.key_epoch,
                new: next.key_epoch,
            });
        }
        if next.key_epoch == self.key_epoch {
            if next.sequence < self.sequence
                || (next.sequence == self.sequence && next.manifest_digest != self.manifest_digest)
            {
                return Err(StateError::WouldGoBack {
                    current: self.sequence,
                    new: next.sequence,
                });
            }
            // One epoch, one key. A revocation is never undone at its epoch.
            if next.key != self.key && self.key != StoredKey::BuiltIn {
                return Err(StateError::KeyEpochWouldGoBack {
                    current: self.key_epoch,
                    new: next.key_epoch,
                });
            }
        }
        let fresher = next.last_fresh >= self.last_fresh;
        Ok(UpdateRecord {
            key_epoch: next.key_epoch,
            key: next.key.clone(),
            key_record_digest: next.key_record_digest,
            key_record: next.key_record.clone(),
            ignored: None,
            sequence: next.sequence,
            manifest_digest: next.manifest_digest,
            newest_created: self.newest_created.max(next.newest_created),
            first_check: match (self.first_check, next.first_check) {
                (0, new) => new,
                (old, 0) => old,
                (old, new) => old.min(new),
            },
            last_fresh: self.last_fresh.max(next.last_fresh),
            fresh_until: if fresher {
                next.fresh_until
            } else {
                self.fresh_until
            },
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum StateError {
    #[error("the update record {0} is damaged; it is not reset automatically")]
    Corrupt(String),
    #[error("the update record would go back from sequence {current} to {new}")]
    WouldGoBack { current: u64, new: u64 },
    #[error("the update record would go back from release key epoch {current} to {new}")]
    KeyEpochWouldGoBack { current: u64, new: u64 },
    #[error(
        "this store keeps the sequence number only and cannot remember a replaced or revoked \
         release key"
    )]
    KeyNotSupported,
    #[error("update record: {0}")]
    Io(String),
}

/// Persists what the updater remembers. Implementations must never let the
/// key epoch or the sequence number go down.
///
/// `load` and `store` are the sequence part alone and exist for callers and
/// stores written before key records and expiry. The updater itself uses
/// `load_record` and `store_record`; an implementation that only provides
/// the first two works until the root key replaces or revokes the release
/// key (then `store_record` fails and so does the check), and does not
/// remember freshness across restarts. Both stores of this crate implement
/// all four.
pub trait SequenceStore: Send + Sync {
    fn load(&self) -> Result<Accepted, StateError>;
    fn store(&self, accepted: &Accepted) -> Result<(), StateError>;

    /// The whole record.
    fn load_record(&self) -> Result<UpdateRecord, StateError> {
        let accepted = self.load()?;
        Ok(UpdateRecord {
            sequence: accepted.sequence,
            manifest_digest: accepted.manifest_digest,
            ..UpdateRecord::default()
        })
    }

    /// Stores the whole record. Must refuse a record that goes back.
    fn store_record(&self, record: &UpdateRecord) -> Result<(), StateError> {
        if record.key_epoch != 0 || record.key != StoredKey::BuiltIn {
            return Err(StateError::KeyNotSupported);
        }
        if record.sequence == 0 {
            return Ok(());
        }
        self.store(&record.accepted())
    }

    /// The random identifier of this installation, which places it in the
    /// rollout of a release ([`crate::rollout`]). Made on first use and kept;
    /// it never leaves the computer. A store that keeps nothing gives one
    /// identifier per process.
    fn installation_id(&self) -> Result<[u8; 32], StateError> {
        static PROCESS: std::sync::OnceLock<[u8; 32]> = std::sync::OnceLock::new();
        Ok(*PROCESS.get_or_init(crate::rollout::new_installation_id))
    }

    /// Drops the stored key record whose SHA3-256 is `digest`, with the
    /// sequence line that belonged to it ([`UpdateRecord::without_key_record`]),
    /// because it did not verify under the compiled-in root key. This is the
    /// only way the epoch goes down. Nothing happens if another record is
    /// stored by now. A store that keeps no key record has nothing to drop.
    fn discard_key_record(&self, digest: [u8; 32]) -> Result<(), StateError> {
        let _ = digest;
        Ok(())
    }
}

impl<S: SequenceStore + ?Sized> SequenceStore for &S {
    fn load(&self) -> Result<Accepted, StateError> {
        (**self).load()
    }

    fn store(&self, accepted: &Accepted) -> Result<(), StateError> {
        (**self).store(accepted)
    }

    fn load_record(&self) -> Result<UpdateRecord, StateError> {
        (**self).load_record()
    }

    fn store_record(&self, record: &UpdateRecord) -> Result<(), StateError> {
        (**self).store_record(record)
    }

    fn installation_id(&self) -> Result<[u8; 32], StateError> {
        (**self).installation_id()
    }

    fn discard_key_record(&self, digest: [u8; 32]) -> Result<(), StateError> {
        (**self).discard_key_record(digest)
    }
}

impl<S: SequenceStore + ?Sized> SequenceStore for std::sync::Arc<S> {
    fn load(&self) -> Result<Accepted, StateError> {
        (**self).load()
    }

    fn store(&self, accepted: &Accepted) -> Result<(), StateError> {
        (**self).store(accepted)
    }

    fn load_record(&self) -> Result<UpdateRecord, StateError> {
        (**self).load_record()
    }

    fn store_record(&self, record: &UpdateRecord) -> Result<(), StateError> {
        (**self).store_record(record)
    }

    fn installation_id(&self) -> Result<[u8; 32], StateError> {
        (**self).installation_id()
    }

    fn discard_key_record(&self, digest: [u8; 32]) -> Result<(), StateError> {
        (**self).discard_key_record(digest)
    }
}

/// `current` with the sequence part replaced by `accepted`.
fn with_accepted(current: &UpdateRecord, accepted: &Accepted) -> UpdateRecord {
    UpdateRecord {
        sequence: accepted.sequence,
        manifest_digest: accepted.manifest_digest,
        ..current.clone()
    }
}

/// A record that lives only as long as the process. For tests, and for tools
/// that check once and exit. Its installation identifier is random unless
/// given ([`MemorySequenceStore::with_installation_id`]).
#[derive(Debug)]
pub struct MemorySequenceStore {
    record: Mutex<UpdateRecord>,
    id: [u8; 32],
}

impl Default for MemorySequenceStore {
    fn default() -> Self {
        Self {
            record: Mutex::default(),
            id: crate::rollout::new_installation_id(),
        }
    }
}

impl MemorySequenceStore {
    pub fn new(accepted: Accepted) -> Self {
        Self {
            record: Mutex::new(with_accepted(&UpdateRecord::default(), &accepted)),
            ..Self::default()
        }
    }

    /// The same store with this installation identifier.
    pub fn with_installation_id(mut self, id: [u8; 32]) -> Self {
        self.id = id;
        self
    }
}

impl SequenceStore for MemorySequenceStore {
    fn load(&self) -> Result<Accepted, StateError> {
        Ok(self.load_record()?.accepted())
    }

    fn store(&self, accepted: &Accepted) -> Result<(), StateError> {
        let mut current = self.record.lock().unwrap_or_else(|e| e.into_inner());
        let next = current.advanced_to(&with_accepted(&current, accepted))?;
        *current = next;
        Ok(())
    }

    fn load_record(&self) -> Result<UpdateRecord, StateError> {
        Ok(self
            .record
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone())
    }

    fn store_record(&self, record: &UpdateRecord) -> Result<(), StateError> {
        let mut current = self.record.lock().unwrap_or_else(|e| e.into_inner());
        let next = current.advanced_to(record)?;
        *current = next;
        Ok(())
    }

    fn installation_id(&self) -> Result<[u8; 32], StateError> {
        Ok(self.id)
    }

    fn discard_key_record(&self, digest: [u8; 32]) -> Result<(), StateError> {
        let mut current = self.record.lock().unwrap_or_else(|e| e.into_inner());
        if current.key_record_digest == Some(digest) {
            let mut next = current.without_key_record("");
            next.ignored = None;
            *current = next;
        }
        Ok(())
    }
}

const ID_HEADER: &str = "qubiqoin-installation-id 1";
const HEADER_V1: &str = "qubiqoin-update-state 1";
const HEADER_V2: &str = "qubiqoin-update-state 2";
const HEADER: &str = "qubiqoin-update-state 3";
const KEY_RECORD_HEADER: &str = "qubiqoin-key-record 1";
/// A well-formed record is under 1 KiB; format 2 held a key of 5314
/// hexadecimal digits.
const MAX_RECORD_LEN: u64 = 16 * 1024;
/// The key record file: a record of at most 2693 bytes and a signature of
/// 34419, in hexadecimal, and the line names.
const MAX_KEY_RECORD_FILE_LEN: u64 = 80 * 1024;
/// Makes the temporary file name unique within the process.
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// The record in a file, by default `update-state` in the wallet's data
/// directory. `-` stands for "none".
///
/// ```text
/// qubiqoin-update-state 3
/// key-epoch 0
/// key builtin
/// key-record-sha3-256 -
/// sequence 42
/// manifest-sha3-256 <64 hexadecimal digits>
/// newest-created 1800000000
/// first-check 1800000100
/// last-fresh 1800000100
/// fresh-until 1802592000
/// ```
///
/// `key` is `builtin`, or `record`: then `<record>.key-record` holds the
/// root-signed key record (`qubiqoin-key-record 1`, `record <hex>`,
/// `signature <hex>`), whose SHA3-256 is `key-record-sha3-256` and whose
/// epoch is `key-epoch`; the key is read from the record. A key record file
/// that is missing or does not match drops the key part (the built-in key,
/// no sequence line, [`UpdateRecord::ignored`]); so does a format-2 file
/// that names a key, because format 2 kept the bare key and nothing can
/// verify it. Format 1 (header, `sequence`, `manifest-sha3-256`) and format
/// 2 are read and rewritten in format 3 at the next change.
#[derive(Clone, Debug)]
pub struct FileSequenceStore {
    path: PathBuf,
}

fn digits(text: &str) -> Option<u64> {
    (!text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()))
        .then(|| text.parse::<u64>().ok())
        .flatten()
}

fn optional_digest(text: &str) -> Option<Option<[u8; 32]>> {
    if text == "-" {
        return Some(None);
    }
    let lower = text
        .bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    let bytes: [u8; 32] = hex::decode(text).ok()?.try_into().ok()?;
    lower.then_some(Some(bytes))
}

fn digest_text(digest: Option<[u8; 32]>) -> String {
    digest.map_or_else(|| "-".to_string(), hex::encode)
}

impl FileSequenceStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn corrupt(&self) -> StateError {
        StateError::Corrupt(self.path.display().to_string())
    }

    fn sibling(&self, suffix: &str) -> Result<PathBuf, StateError> {
        let mut name = self
            .path
            .file_name()
            .ok_or_else(|| StateError::Io("the record path has no file name".to_string()))?
            .to_os_string();
        name.push(suffix);
        Ok(self.path.with_file_name(name))
    }

    fn parse(&self, text: &str) -> Result<UpdateRecord, StateError> {
        let mut lines = text.lines();
        let header = lines.next();
        // Why the key part is dropped, if it is.
        let mut dropped: Option<&str> = None;
        let mut field =
            |name: &str| -> Option<&str> { lines.next()?.strip_prefix(name)?.strip_prefix(' ') };
        let record = (|| -> Option<UpdateRecord> {
            let mut record = UpdateRecord::default();
            match header? {
                HEADER_V1 => {
                    record.sequence = digits(field("sequence")?)?;
                    record.manifest_digest = optional_digest(field("manifest-sha3-256")?)?;
                    // Format 1 had no record without a manifest.
                    record.manifest_digest?;
                }
                HEADER_V2 | HEADER => {
                    record.key_epoch = digits(field("key-epoch")?)?;
                    let key = field("key")?;
                    record.key_record_digest = optional_digest(field("key-record-sha3-256")?)?;
                    record.sequence = digits(field("sequence")?)?;
                    record.manifest_digest = optional_digest(field("manifest-sha3-256")?)?;
                    record.newest_created = digits(field("newest-created")?)?;
                    record.first_check = digits(field("first-check")?)?;
                    record.last_fresh = digits(field("last-fresh")?)?;
                    record.fresh_until = digits(field("fresh-until")?)?;
                    match (header?, key) {
                        (_, "builtin") => {
                            record.key_record_digest.is_none().then_some(())?;
                        }
                        (HEADER, "record") => {
                            record.key_record_digest?;
                            dropped = Some(
                                "the key record named by the update record is missing or does \
                                 not match it",
                            );
                            if let Some(signed) = self.read_key_record() {
                                (record.key, record.key_record) = match signed.states() {
                                    Some((epoch, key))
                                        if epoch == record.key_epoch
                                            && record.key_record_digest
                                                == Some(signed.digest()) =>
                                    {
                                        dropped = None;
                                        (key, Some(signed))
                                    }
                                    _ => (StoredKey::BuiltIn, None),
                                };
                            }
                        }
                        // Format 2 kept the key itself, without the record
                        // that names it: nothing can verify it.
                        (HEADER_V2, "revoked") => {
                            dropped = Some(
                                "the update record (format 2) names a revoked key \
                                            without the root key's record",
                            );
                        }
                        (HEADER_V2, bundle) => {
                            let lower = bundle
                                .bytes()
                                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
                            let bytes = hex::decode(bundle).ok()?;
                            (lower && bytes.len() == KEY_BUNDLE_LEN).then_some(())?;
                            dropped = Some(
                                "the update record (format 2) names a release key without the \
                                 root key's record",
                            );
                        }
                        _ => return None,
                    }
                }
                _ => return None,
            }
            Some(record)
        })()
        .ok_or_else(|| self.corrupt())?;
        if lines.next().is_some() {
            return Err(self.corrupt());
        }
        if let Some(why) = dropped {
            return Ok(record.without_key_record(why));
        }
        if !record.consistent() {
            return Err(self.corrupt());
        }
        Ok(record)
    }

    /// The file that holds the stored key record, next to the record.
    pub fn key_record_path(&self) -> Result<PathBuf, StateError> {
        self.sibling(".key-record")
    }

    /// `qubiqoin-key-record 1`, then `record <hex>` and `signature <hex>`,
    /// each line ending in a line feed; `None` if missing or not in this form.
    fn read_key_record(&self) -> Option<SignedKeyRecord> {
        let path = self.key_record_path().ok()?;
        let meta = std::fs::symlink_metadata(&path).ok()?;
        if !meta.is_file() || meta.len() > MAX_KEY_RECORD_FILE_LEN {
            return None;
        }
        let text = std::fs::read_to_string(&path).ok()?;
        let mut lines = text.split('\n');
        (lines.next()? == KEY_RECORD_HEADER).then_some(())?;
        let hex_field = |line: Option<&str>, name: &str| -> Option<Vec<u8>> {
            let value = line?.strip_prefix(name)?.strip_prefix(' ')?;
            value
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                .then(|| hex::decode(value).ok())
                .flatten()
        };
        let record = hex_field(lines.next(), "record")?;
        let signature = hex_field(lines.next(), "signature")?;
        (lines.next()?.is_empty() && lines.next().is_none()).then_some(())?;
        (record.len() <= MAX_KEY_RECORD_LEN && signature.len() == RELEASE_SIG_LEN).then_some(())?;
        Some(SignedKeyRecord { record, signature })
    }

    fn render_key_record(signed: &SignedKeyRecord) -> String {
        format!(
            "{KEY_RECORD_HEADER}\nrecord {}\nsignature {}\n",
            hex::encode(&signed.record),
            hex::encode(&signed.signature)
        )
    }

    fn render(record: &UpdateRecord) -> String {
        let key = match &record.key_record {
            None => "builtin",
            Some(_) => "record",
        };
        format!(
            "{HEADER}\nkey-epoch {}\nkey {key}\nkey-record-sha3-256 {}\nsequence {}\n\
             manifest-sha3-256 {}\nnewest-created {}\nfirst-check {}\nlast-fresh {}\n\
             fresh-until {}\n",
            record.key_epoch,
            digest_text(record.key_record_digest),
            record.sequence,
            digest_text(record.manifest_digest),
            record.newest_created,
            record.first_check,
            record.last_fresh,
            record.fresh_until,
        )
    }

    /// The lock file, taken. The lock is a file of its own: the record itself
    /// is replaced by a rename, and a lock on the replaced file would protect
    /// nothing. It is released when the file is dropped.
    fn lock(&self) -> Result<std::fs::File, StateError> {
        let io = |e: std::io::Error| StateError::Io(e.to_string());
        if let Some(parent) = self.path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent).map_err(io)?;
        }
        let lock = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.sibling(".lock")?)
            .map_err(io)?;
        lock.lock().map_err(io)?;
        Ok(lock)
    }

    /// Loads, lets `change` produce the next record, and writes it, all
    /// under the lock file so that no other writer comes in between.
    fn update(
        &self,
        change: impl FnOnce(&UpdateRecord) -> Result<UpdateRecord, StateError>,
    ) -> Result<(), StateError> {
        let _lock = self.lock()?;
        let current = self.load_record()?;
        let next = change(&current)?;
        if next == current {
            return Ok(());
        }
        // The key record first: the record names it by its hash, and a
        // record whose key record is missing or another is read without it.
        if let Some(signed) = &next.key_record
            && current.key_record.as_ref() != Some(signed)
        {
            self.write_atomically(&self.key_record_path()?, &Self::render_key_record(signed))?;
        }
        self.write_atomically(&self.path, &Self::render(&next))
    }

    /// The file that holds the installation identifier, next to the record.
    pub fn installation_id_path(&self) -> Result<PathBuf, StateError> {
        self.sibling(".installation-id")
    }

    fn read_installation_id(path: &Path) -> Option<[u8; 32]> {
        let meta = std::fs::symlink_metadata(path).ok()?;
        if !meta.is_file() || meta.len() > 256 {
            return None;
        }
        let text = std::fs::read_to_string(path).ok()?;
        let mut lines = text.split('\n');
        (lines.next()? == ID_HEADER).then_some(())?;
        let hex = lines.next()?;
        (lines.next()?.is_empty() && lines.next().is_none()).then_some(())?;
        optional_digest(hex).flatten()
    }

    /// Writes `text` to `path` through a temporary file that is flushed and
    /// renamed over it.
    fn write_atomically(&self, path: &Path, text: &str) -> Result<(), StateError> {
        let io = |e: std::io::Error| StateError::Io(e.to_string());
        let tmp = self.sibling(&format!(
            ".tmp-{}-{}",
            std::process::id(),
            TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ))?;
        let write = || -> std::io::Result<()> {
            use std::io::Write as _;
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp)?;
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            drop(file);
            // On Windows the rename can be refused for an instant while a
            // reader (another program, an indexer, a scanner) has the old
            // file open.
            let mut tries = 0;
            loop {
                match std::fs::rename(&tmp, path) {
                    Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied && tries < 20 => {
                        tries += 1;
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                    other => return other,
                }
            }
        };
        write().map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            io(e)
        })
    }
}

impl SequenceStore for FileSequenceStore {
    fn load(&self) -> Result<Accepted, StateError> {
        Ok(self.load_record()?.accepted())
    }

    fn store(&self, accepted: &Accepted) -> Result<(), StateError> {
        if accepted.sequence == 0 || accepted.manifest_digest.is_none() {
            // Still reports a damaged record, as before.
            self.load_record()?;
            return Err(StateError::Io("nothing to record".to_string()));
        }
        self.update(|current| current.advanced_to(&with_accepted(current, accepted)))
    }

    fn load_record(&self) -> Result<UpdateRecord, StateError> {
        let meta = match std::fs::metadata(&self.path) {
            Ok(meta) => meta,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(UpdateRecord::default());
            }
            Err(e) => return Err(StateError::Io(e.to_string())),
        };
        if !meta.is_file() || meta.len() > MAX_RECORD_LEN {
            return Err(self.corrupt());
        }
        let text = std::fs::read_to_string(&self.path).map_err(|e| match e.kind() {
            std::io::ErrorKind::InvalidData => self.corrupt(),
            _ => StateError::Io(e.to_string()),
        })?;
        self.parse(&text)
    }

    fn store_record(&self, record: &UpdateRecord) -> Result<(), StateError> {
        self.update(|current| current.advanced_to(record))
    }

    fn discard_key_record(&self, digest: [u8; 32]) -> Result<(), StateError> {
        let _lock = self.lock()?;
        let current = self.load_record()?;
        if current.key_record_digest != Some(digest) {
            return Ok(());
        }
        self.write_atomically(&self.path, &Self::render(&current.without_key_record("")))?;
        let _ = std::fs::remove_file(self.key_record_path()?);
        Ok(())
    }

    /// Kept in `<record>.installation-id`:
    /// `qubiqoin-installation-id 1`, a line feed, 64 lower-case hexadecimal
    /// digits and a line feed. A missing or damaged file is replaced by a
    /// new identifier: that only moves this installation to another place in
    /// the rollouts to come.
    fn installation_id(&self) -> Result<[u8; 32], StateError> {
        let path = self.installation_id_path()?;
        if let Some(id) = Self::read_installation_id(&path) {
            return Ok(id);
        }
        let _lock = self.lock()?;
        if let Some(id) = Self::read_installation_id(&path) {
            return Ok(id);
        }
        let id = crate::rollout::new_installation_id();
        self.write_atomically(&path, &format!("{ID_HEADER}\n{}\n", hex::encode(id)))?;
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn accepted(sequence: u64, fill: u8) -> Accepted {
        Accepted {
            sequence,
            manifest_digest: Some([fill; 32]),
        }
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// A key record of `epoch` that replaces the release key with the second
    /// TEST key (or revokes it), with a signature of the right length. The
    /// store does not verify signatures; the updater does.
    fn signed_record(epoch: u64, revoke: bool) -> SignedKeyRecord {
        let action = if revoke {
            KeyAction::Revoke
        } else {
            KeyAction::Replace(crate::testkit::test_only_other_public_key())
        };
        SignedKeyRecord {
            record: KeyRecord {
                epoch,
                created: 1_800_000_000,
                action,
            }
            .encode()
            .unwrap(),
            signature: vec![0x5a; RELEASE_SIG_LEN],
        }
    }

    /// `base` with the key part of `signed`.
    fn with_record(base: UpdateRecord, signed: SignedKeyRecord) -> UpdateRecord {
        let (key_epoch, key) = signed.states().unwrap();
        UpdateRecord {
            key_epoch,
            key,
            key_record_digest: Some(signed.digest()),
            key_record: Some(signed),
            ..base
        }
    }

    fn full_record() -> UpdateRecord {
        let signed = signed_record(2, false);
        UpdateRecord {
            key_epoch: 2,
            key: signed.states().unwrap().1,
            key_record_digest: Some(signed.digest()),
            key_record: Some(signed),
            ignored: None,
            sequence: 42,
            manifest_digest: Some([0xaa; 32]),
            newest_created: 1_800_000_000,
            first_check: 1_800_000_050,
            last_fresh: 1_800_000_100,
            fresh_until: 1_802_592_000,
        }
    }

    #[test]
    fn file_record_round_trips_and_survives_a_new_handle() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("update-state");
        let store = FileSequenceStore::new(&path);
        assert_eq!(store.load().unwrap(), Accepted::default());
        assert_eq!(store.load_record().unwrap(), UpdateRecord::default());
        store.store(&accepted(5, 0xaa)).unwrap();
        assert_eq!(store.load().unwrap(), accepted(5, 0xaa));
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            format!(
                "qubiqoin-update-state 3\nkey-epoch 0\nkey builtin\nkey-record-sha3-256 -\n\
                 sequence 5\nmanifest-sha3-256 {}\nnewest-created 0\nfirst-check 0\n\
                 last-fresh 0\nfresh-until 0\n",
                "aa".repeat(32)
            )
        );
        // A second instance (a restarted wallet) reads the same record.
        assert_eq!(
            FileSequenceStore::new(&path).load().unwrap(),
            accepted(5, 0xaa)
        );
        store.store(&accepted(u64::MAX, 0xbb)).unwrap();
        assert_eq!(store.load().unwrap(), accepted(u64::MAX, 0xbb));
        // No temporary file is left behind; the lock file stays.
        assert_eq!(
            names(path.parent().unwrap()),
            ["update-state", "update-state.lock"]
        );
    }

    #[test]
    fn the_whole_record_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let file = FileSequenceStore::new(dir.path().join("update-state"));
        let memory = MemorySequenceStore::default();
        for store in [&file as &dyn SequenceStore, &memory] {
            store.store_record(&full_record()).unwrap();
            assert_eq!(store.load_record().unwrap(), full_record());
            assert_eq!(store.load().unwrap(), accepted(42, 0xaa));
            // Storing the same again changes nothing.
            store.store_record(&full_record()).unwrap();
            assert_eq!(store.load_record().unwrap(), full_record());
        }
        // The record names the key record by its hash; the key record itself,
        // with its signature, is in a file of its own. No key is stored bare.
        let text = std::fs::read_to_string(file.path()).unwrap();
        let digest = hex::encode(full_record().key_record_digest.unwrap());
        assert!(
            text.starts_with(&format!(
                "qubiqoin-update-state 3\nkey-epoch 2\nkey record\nkey-record-sha3-256 {digest}\n"
            )),
            "{text}"
        );
        assert_eq!(text.lines().count(), 10);
        let signed = full_record().key_record.unwrap();
        assert_eq!(
            std::fs::read_to_string(file.key_record_path().unwrap()).unwrap(),
            format!(
                "qubiqoin-key-record 1\nrecord {}\nsignature {}\n",
                hex::encode(&signed.record),
                hex::encode(&signed.signature)
            )
        );
        // A revocation, and a record without any manifest yet.
        let revoked = with_record(
            UpdateRecord {
                sequence: 0,
                manifest_digest: None,
                ..full_record()
            },
            signed_record(3, true),
        );
        assert_eq!(revoked.key, StoredKey::Revoked);
        for store in [&file as &dyn SequenceStore, &memory] {
            store.store_record(&revoked).unwrap();
            assert_eq!(store.load_record().unwrap(), revoked);
        }
        assert!(
            std::fs::read_to_string(file.path())
                .unwrap()
                .contains("\nkey-epoch 3\nkey record\n")
        );
    }

    /// QBQ-A3-2. What the record says about the key is taken from the key
    /// record, never from the record's own lines; a format-2 record that
    /// names a key, and a format-3 record whose key record is missing or
    /// another, lose their key part and say why; the updater drops a stored
    /// key record that does not verify ([`SequenceStore::discard_key_record`]).
    #[test]
    fn a_key_is_never_read_from_the_record_itself() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("update-state");
        let store = FileSequenceStore::new(&path);
        let times =
            |r: &UpdateRecord| (r.newest_created, r.first_check, r.last_fresh, r.fresh_until);
        let format_2 = |key: &str| {
            format!(
                "qubiqoin-update-state 2\nkey-epoch 7\nkey {key}\nkey-record-sha3-256 {}\n\
                 sequence 42\nmanifest-sha3-256 {}\nnewest-created 1800000000\nfirst-check 1\n\
                 last-fresh 2\nfresh-until 3\n",
                "11".repeat(32),
                "aa".repeat(32)
            )
        };
        let bundle = hex::encode(crate::testkit::test_only_other_public_key().to_bytes());
        for text in [format_2(&bundle), format_2("revoked")] {
            std::fs::write(&path, &text).unwrap();
            let loaded = store.load_record().unwrap();
            assert_eq!(
                (
                    loaded.key_epoch,
                    &loaded.key,
                    loaded.key_record_digest,
                    loaded.sequence
                ),
                (0, &StoredKey::BuiltIn, None, 0)
            );
            assert!(loaded.ignored.as_deref().unwrap().contains("format 2"));
            assert_eq!(times(&loaded), (1_800_000_000, 1, 2, 3));
            // The next change writes format 3, without the key.
            store.store(&accepted(1, 1)).unwrap();
            let rewritten = std::fs::read_to_string(&path).unwrap();
            assert!(rewritten.starts_with("qubiqoin-update-state 3\nkey-epoch 0\nkey builtin\n"));
            assert_eq!(store.load_record().unwrap().ignored, None);
        }
        // A format-3 record that says "record": the key record must be there
        // and be the one named, of the epoch named.
        std::fs::remove_file(&path).unwrap();
        store.store_record(&full_record()).unwrap();
        assert_eq!(store.load_record().unwrap(), full_record());
        let good = std::fs::read_to_string(&path).unwrap();
        let key_file = store.key_record_path().unwrap();
        let good_key_file = std::fs::read_to_string(&key_file).unwrap();
        let other = FileSequenceStore::render_key_record(&signed_record(2, true));
        for (record, key_record) in [
            (good.clone(), None),
            (good.clone(), Some(other.clone())),
            (
                good.replace("key-epoch 2", "key-epoch 9"),
                Some(good_key_file.clone()),
            ),
            (
                good.clone(),
                Some(good_key_file.replace("record ", "record 00")),
            ),
            (good.clone(), Some(format!("{good_key_file}x"))),
        ] {
            std::fs::write(&path, &record).unwrap();
            match &key_record {
                Some(text) => std::fs::write(&key_file, text).unwrap(),
                None => {
                    let _ = std::fs::remove_file(&key_file);
                }
            }
            let loaded = store.load_record().unwrap();
            assert_eq!(
                (loaded.key_epoch, &loaded.key, loaded.sequence),
                (0, &StoredKey::BuiltIn, 0)
            );
            assert!(loaded.ignored.is_some(), "{key_record:?}");
        }
        // Dropping a key record: only the one named, and with its sequence.
        let memory = MemorySequenceStore::default();
        std::fs::write(&key_file, &good_key_file).unwrap();
        std::fs::write(&path, &good).unwrap();
        for s in [&store as &dyn SequenceStore, &memory] {
            s.store_record(&full_record()).unwrap();
            s.discard_key_record([0; 32]).unwrap();
            assert_eq!(s.load_record().unwrap(), full_record());
            s.discard_key_record(full_record().key_record_digest.unwrap())
                .unwrap();
            let after = s.load_record().unwrap();
            assert_eq!(
                (
                    after.key_epoch,
                    &after.key,
                    &after.key_record,
                    after.sequence
                ),
                (0, &StoredKey::BuiltIn, &None, 0)
            );
            assert_eq!(times(&after), times(&full_record()));
            assert_eq!(after.ignored, None);
        }
        assert!(!key_file.exists());
    }

    #[test]
    fn a_format_1_record_is_still_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("update-state");
        std::fs::write(
            &path,
            format!(
                "qubiqoin-update-state 1\nsequence 5\nmanifest-sha3-256 {}\n",
                "aa".repeat(32)
            ),
        )
        .unwrap();
        let store = FileSequenceStore::new(&path);
        assert_eq!(store.load().unwrap(), accepted(5, 0xaa));
        assert_eq!(
            store.load_record().unwrap(),
            UpdateRecord {
                sequence: 5,
                manifest_digest: Some([0xaa; 32]),
                ..UpdateRecord::default()
            }
        );
        // The next change rewrites it in format 3 and keeps what it said.
        assert_eq!(
            store.store(&accepted(4, 1)),
            Err(StateError::WouldGoBack { current: 5, new: 4 })
        );
        store.store(&accepted(6, 0xbb)).unwrap();
        assert!(
            std::fs::read_to_string(&path)
                .unwrap()
                .starts_with("qubiqoin-update-state 3\n")
        );
        assert_eq!(store.load().unwrap(), accepted(6, 0xbb));
    }

    #[test]
    fn the_sequence_never_goes_back() {
        let dir = tempfile::tempdir().unwrap();
        let file = FileSequenceStore::new(dir.path().join("update-state"));
        let memory = MemorySequenceStore::default();
        for store in [&file as &dyn SequenceStore, &memory] {
            store.store(&accepted(9, 1)).unwrap();
            assert_eq!(
                store.store(&accepted(8, 2)),
                Err(StateError::WouldGoBack { current: 9, new: 8 })
            );
            // The same number with another manifest is going back as well.
            assert_eq!(
                store.store(&accepted(9, 2)),
                Err(StateError::WouldGoBack { current: 9, new: 9 })
            );
            assert_eq!(store.load().unwrap(), accepted(9, 1));
            store.store(&accepted(9, 1)).unwrap();
            store.store(&accepted(10, 3)).unwrap();
            assert_eq!(store.load().unwrap(), accepted(10, 3));
        }
        assert!(file.store(&Accepted::default()).is_err());
    }

    #[test]
    fn the_key_epoch_never_goes_back_and_a_new_epoch_starts_a_new_sequence() {
        let dir = tempfile::tempdir().unwrap();
        let file = FileSequenceStore::new(dir.path().join("update-state"));
        let memory = MemorySequenceStore::default();
        for store in [&file as &dyn SequenceStore, &memory] {
            store.store(&accepted(900, 1)).unwrap();
            // Epoch 2: the sequence starts again.
            let epoch_2 = UpdateRecord {
                sequence: 0,
                manifest_digest: None,
                newest_created: 5,
                first_check: 0,
                last_fresh: 0,
                fresh_until: 0,
                ..full_record()
            };
            store.store_record(&epoch_2).unwrap();
            assert_eq!(store.load().unwrap(), Accepted::default());
            store.store(&accepted(1, 7)).unwrap();
            let now = store.load_record().unwrap();
            assert_eq!((now.key_epoch, now.sequence), (2, 1));
            assert_eq!(now.key, full_record().key);
            // Back to epoch 1, or to the built-in key of epoch 0: refused.
            for older in [
                with_record(full_record(), signed_record(1, false)),
                UpdateRecord {
                    sequence: 901,
                    manifest_digest: Some([1; 32]),
                    ..UpdateRecord::default()
                },
            ] {
                assert_eq!(
                    store.store_record(&older),
                    Err(StateError::KeyEpochWouldGoBack {
                        current: 2,
                        new: older.key_epoch
                    })
                );
            }
            // Another key, or a revocation undone, at the same epoch: refused.
            let other_key = UpdateRecord {
                key: StoredKey::Replaced(vec![0x77; KEY_BUNDLE_LEN]),
                ..now.clone()
            };
            assert!(store.store_record(&other_key).is_err());
            assert_eq!(store.load_record().unwrap(), now);
            // Times only move forward.
            let earlier = UpdateRecord {
                newest_created: 1,
                last_fresh: 0,
                fresh_until: 0,
                ..now.clone()
            };
            store.store_record(&earlier).unwrap();
            assert_eq!(store.load_record().unwrap(), now);
        }
    }

    #[test]
    fn records_that_do_not_agree_with_themselves_are_refused() {
        let memory = MemorySequenceStore::default();
        for bad in [
            // A replaced key at epoch 0, without a record hash, of a wrong length.
            UpdateRecord {
                key_epoch: 0,
                ..full_record()
            },
            UpdateRecord {
                key_record_digest: None,
                ..full_record()
            },
            UpdateRecord {
                key: StoredKey::Replaced(vec![1; 10]),
                ..full_record()
            },
            // The built-in key with a record hash.
            UpdateRecord {
                key: StoredKey::BuiltIn,
                ..full_record()
            },
            // A sequence without its manifest and the reverse.
            UpdateRecord {
                manifest_digest: None,
                ..full_record()
            },
            UpdateRecord {
                sequence: 0,
                ..full_record()
            },
        ] {
            assert!(memory.store_record(&bad).is_err(), "{bad:?}");
        }
        assert_eq!(memory.load_record().unwrap(), UpdateRecord::default());
    }

    /// A store written before key records: the two old methods only.
    struct Legacy(Mutex<Accepted>);

    impl SequenceStore for Legacy {
        fn load(&self) -> Result<Accepted, StateError> {
            Ok(*self.0.lock().unwrap())
        }

        fn store(&self, accepted: &Accepted) -> Result<(), StateError> {
            *self.0.lock().unwrap() = *accepted;
            Ok(())
        }
    }

    #[test]
    fn a_store_with_the_two_old_methods_keeps_the_sequence_and_refuses_a_key() {
        let legacy = Legacy(Mutex::new(Accepted::default()));
        assert_eq!(legacy.load_record().unwrap(), UpdateRecord::default());
        legacy
            .store_record(&UpdateRecord {
                sequence: 4,
                manifest_digest: Some([4; 32]),
                last_fresh: 99,
                ..UpdateRecord::default()
            })
            .unwrap();
        assert_eq!(legacy.load().unwrap(), accepted(4, 4));
        assert_eq!(legacy.load_record().unwrap().last_fresh, 0);
        assert_eq!(
            legacy.store_record(&full_record()),
            Err(StateError::KeyNotSupported)
        );
        // Through a reference and an `Arc` the same methods are reached, not
        // the defaults of the trait.
        fn through<S: SequenceStore>(store: S) -> UpdateRecord {
            store.store_record(&full_record()).unwrap();
            store.load_record().unwrap()
        }
        let arc = std::sync::Arc::new(MemorySequenceStore::default());
        assert_eq!(through(&*arc), full_record());
        assert_eq!(through(arc.clone()), full_record());
        assert_eq!(arc.load_record().unwrap(), full_record());
    }

    #[test]
    fn a_damaged_record_is_an_error_not_a_reset() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("update-state");
        let store = FileSequenceStore::new(&path);
        let v1 = format!(
            "qubiqoin-update-state 1\nsequence 5\nmanifest-sha3-256 {}\n",
            "aa".repeat(32)
        );
        store.store_record(&full_record()).unwrap();
        let good = std::fs::read_to_string(&path).unwrap();
        let digest = hex::encode(full_record().key_record_digest.unwrap());
        for bad in [
            String::new(),
            "sequence 5\n".to_string(),
            v1.replace("state 1", "state 3"),
            v1.replace("sequence 5", "sequence -5"),
            v1.replace("sequence 5", "sequence +5"),
            v1.replace("sequence 5", "sequence 0"),
            v1.replace("sequence 5", "sequence 99999999999999999999"),
            v1.replace("sequence 5", "sequence"),
            v1.replace("aa", "zz"),
            v1.replacen("aa", "", 1),
            v1.replacen("aa", "AA", 1),
            format!("{v1}extra\n"),
            "x".repeat(20_000),
            good.replace("key-epoch 2", "key-epoch two"),
            good.replace("key record", "key recorded"),
            good.replace("key record", "key RECORD"),
            good.replace("key record", "key revoked"),
            good.replace(
                &format!("key-record-sha3-256 {digest}"),
                "key-record-sha3-256 -",
            ),
            good.replace("key record", "key builtin"),
            good.replace("state 3", "state 4"),
            good.replace("sequence 42", "sequence 0"),
            good.replace("fresh-until 1802592000\n", ""),
            good.replace("last-fresh ", "last-fresh  "),
            format!("{good}extra\n"),
            good.replace("newest-created", "newest_created"),
        ] {
            std::fs::write(&path, &bad).unwrap();
            assert!(
                matches!(store.load(), Err(StateError::Corrupt(_))),
                "{bad:?}"
            );
            assert!(matches!(store.load_record(), Err(StateError::Corrupt(_))));
            // Nothing can be recorded over a damaged record either.
            assert!(store.store(&accepted(100, 1)).is_err());
            assert!(
                store
                    .store_record(&UpdateRecord {
                        key_epoch: 9,
                        ..full_record()
                    })
                    .is_err()
            );
            assert_eq!(std::fs::read_to_string(&path).unwrap(), bad);
        }
        std::fs::write(&path, [0xff, 0xfe, 0x00]).unwrap();
        assert!(matches!(store.load(), Err(StateError::Corrupt(_))));
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert!(store.load().is_err());
    }

    #[test]
    fn the_installation_id_is_made_once_kept_and_replaced_only_when_damaged() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("update-state");
        let store = FileSequenceStore::new(&path);
        let id = store.installation_id().unwrap();
        assert_eq!(store.installation_id().unwrap(), id);
        assert_eq!(FileSequenceStore::new(&path).installation_id().unwrap(), id);
        let file = dir.path().join("update-state.installation-id");
        assert_eq!(store.installation_id_path().unwrap(), file);
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            format!("qubiqoin-installation-id 1\n{}\n", hex::encode(id))
        );
        // Nothing else was written: no record, no temporary file.
        assert_eq!(
            names(dir.path()),
            ["update-state.installation-id", "update-state.lock"]
        );
        // A damaged file gives way to a new identifier.
        for bad in [
            String::new(),
            format!("qubiqoin-installation-id 2\n{}\n", hex::encode(id)),
            format!(
                "qubiqoin-installation-id 1\n{}\n",
                hex::encode(id).to_uppercase()
            ),
            format!("qubiqoin-installation-id 1\n{}", hex::encode(id)),
            format!("qubiqoin-installation-id 1\n{}\nx\n", hex::encode(id)),
            "qubiqoin-installation-id 1\n-\n".to_string(),
        ] {
            std::fs::write(&file, &bad).unwrap();
            let new = store.installation_id().unwrap();
            assert_ne!(new, id, "{bad:?}");
            assert_eq!(store.installation_id().unwrap(), new);
        }
        // The memory store: random unless given, and the same through a
        // reference and an `Arc`.
        let memory = MemorySequenceStore::default().with_installation_id([7; 32]);
        assert_eq!(memory.installation_id().unwrap(), [7; 32]);
        assert_eq!(SequenceStore::installation_id(&&memory).unwrap(), [7; 32]);
        let arc = std::sync::Arc::new(memory);
        assert_eq!(arc.installation_id().unwrap(), [7; 32]);
        assert_ne!(
            MemorySequenceStore::default().installation_id().unwrap(),
            MemorySequenceStore::default().installation_id().unwrap()
        );
        // A store with the old methods only: one identifier per process.
        let legacy = Legacy(Mutex::new(Accepted::default()));
        assert_eq!(
            legacy.installation_id().unwrap(),
            Legacy(Mutex::new(Accepted::default()))
                .installation_id()
                .unwrap()
        );
    }

    /// Audit report, unproven suspicion 1: two writers that share a data
    /// folder. Sixteen threads, each through its own handle, raise the
    /// sequence number at the same time; the record must end at the highest
    /// number, never be damaged, and never be seen going down.
    #[test]
    fn concurrent_writers_never_take_the_record_back_or_damage_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("update-state");
        let threads: Vec<_> = (0..16u64)
            .map(|t| {
                let path = path.clone();
                std::thread::spawn(move || {
                    let store = FileSequenceStore::new(&path);
                    let mut seen = 0;
                    for i in 0..40u64 {
                        let sequence = i * 16 + t + 1;
                        let result = store.store(&accepted(sequence, (sequence % 251) as u8));
                        assert!(
                            matches!(result, Ok(()) | Err(StateError::WouldGoBack { .. })),
                            "{result:?}"
                        );
                        let now = store.load().expect("the record is never damaged");
                        assert!(now.sequence >= seen, "{} after {seen}", now.sequence);
                        assert_eq!(
                            now.manifest_digest,
                            Some([(now.sequence % 251) as u8; 32]),
                            "sequence and manifest belong together"
                        );
                        seen = now.sequence;
                    }
                })
            })
            .collect();
        for thread in threads {
            thread.join().unwrap();
        }
        let end = FileSequenceStore::new(&path).load().unwrap();
        assert_eq!(end.sequence, 39 * 16 + 16);
        assert_eq!(names(dir.path()), ["update-state", "update-state.lock"]);
    }
}
