//! What this installation remembers between checks: the highest release
//! sequence number it has ever accepted.
//!
//! This is the rollback and freeze-then-replay protection. A manifest is
//! accepted only if its sequence number is strictly greater than the stored
//! one. The single exception is the very manifest that was accepted last
//! (recognised by its SHA3-256): it may be offered again, so that a download
//! that failed, or a notice the user has not acted on, survives a restart.
//!
//! The record is tiny and written atomically (a temporary file renamed over
//! the old one). A record that cannot be read is an error, never a silent
//! reset to zero.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The highest accepted sequence number and the manifest that carried it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Accepted {
    /// 0 when nothing was ever accepted.
    pub sequence: u64,
    /// SHA3-256 of the manifest bytes that carried `sequence`.
    pub manifest_digest: Option<[u8; 32]>,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum StateError {
    #[error("the update record {0} is damaged; it is not reset automatically")]
    Corrupt(String),
    #[error("the update record would go back from sequence {current} to {new}")]
    WouldGoBack { current: u64, new: u64 },
    #[error("update record: {0}")]
    Io(String),
}

/// Persists [`Accepted`]. Implementations must never let the sequence go down.
pub trait SequenceStore: Send + Sync {
    fn load(&self) -> Result<Accepted, StateError>;
    fn store(&self, accepted: &Accepted) -> Result<(), StateError>;
}

impl<S: SequenceStore + ?Sized> SequenceStore for &S {
    fn load(&self) -> Result<Accepted, StateError> {
        (**self).load()
    }

    fn store(&self, accepted: &Accepted) -> Result<(), StateError> {
        (**self).store(accepted)
    }
}

impl<S: SequenceStore + ?Sized> SequenceStore for std::sync::Arc<S> {
    fn load(&self) -> Result<Accepted, StateError> {
        (**self).load()
    }

    fn store(&self, accepted: &Accepted) -> Result<(), StateError> {
        (**self).store(accepted)
    }
}

/// A record that lives only as long as the process. For tests, and for tools
/// that check once and exit.
#[derive(Debug, Default)]
pub struct MemorySequenceStore(Mutex<Accepted>);

impl MemorySequenceStore {
    pub fn new(accepted: Accepted) -> Self {
        Self(Mutex::new(accepted))
    }
}

impl SequenceStore for MemorySequenceStore {
    fn load(&self) -> Result<Accepted, StateError> {
        Ok(*self.0.lock().unwrap_or_else(|e| e.into_inner()))
    }

    fn store(&self, accepted: &Accepted) -> Result<(), StateError> {
        let mut current = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if accepted.sequence < current.sequence {
            return Err(StateError::WouldGoBack {
                current: current.sequence,
                new: accepted.sequence,
            });
        }
        *current = *accepted;
        Ok(())
    }
}

const HEADER: &str = "qubiqoin-update-state 1";
/// A well-formed record is under 200 bytes.
const MAX_RECORD_LEN: u64 = 1024;

/// The record in a file, by default `update-state` in the wallet's data
/// directory.
///
/// ```text
/// qubiqoin-update-state 1
/// sequence 42
/// manifest-sha3-256 <64 hexadecimal digits>
/// ```
#[derive(Clone, Debug)]
pub struct FileSequenceStore {
    path: PathBuf,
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

    fn parse(&self, text: &str) -> Result<Accepted, StateError> {
        let mut lines = text.lines();
        if lines.next() != Some(HEADER) {
            return Err(self.corrupt());
        }
        let sequence = lines
            .next()
            .and_then(|l| l.strip_prefix("sequence "))
            .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|n| n.parse::<u64>().ok())
            .ok_or_else(|| self.corrupt())?;
        let digest: [u8; 32] = lines
            .next()
            .and_then(|l| l.strip_prefix("manifest-sha3-256 "))
            .and_then(|h| hex::decode(h).ok())
            .and_then(|d| d.try_into().ok())
            .ok_or_else(|| self.corrupt())?;
        if lines.next().is_some() || sequence == 0 {
            return Err(self.corrupt());
        }
        Ok(Accepted {
            sequence,
            manifest_digest: Some(digest),
        })
    }
}

impl SequenceStore for FileSequenceStore {
    fn load(&self) -> Result<Accepted, StateError> {
        let meta = match std::fs::metadata(&self.path) {
            Ok(meta) => meta,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Accepted::default()),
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

    fn store(&self, accepted: &Accepted) -> Result<(), StateError> {
        let current = self.load()?;
        if accepted.sequence < current.sequence {
            return Err(StateError::WouldGoBack {
                current: current.sequence,
                new: accepted.sequence,
            });
        }
        let digest = accepted
            .manifest_digest
            .filter(|_| accepted.sequence > 0)
            .ok_or_else(|| StateError::Io("nothing to record".to_string()))?;
        let io = |e: std::io::Error| StateError::Io(e.to_string());
        if let Some(parent) = self.path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent).map_err(io)?;
        }
        let text = format!(
            "{HEADER}\nsequence {}\nmanifest-sha3-256 {}\n",
            accepted.sequence,
            hex::encode(digest)
        );
        let mut name = self
            .path
            .file_name()
            .ok_or_else(|| StateError::Io("the record path has no file name".to_string()))?
            .to_os_string();
        name.push(format!(".tmp-{}", std::process::id()));
        let tmp = self.path.with_file_name(name);
        let write = || -> std::io::Result<()> {
            use std::io::Write as _;
            let mut file = std::fs::File::create(&tmp)?;
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            drop(file);
            std::fs::rename(&tmp, &self.path)
        };
        write().map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            io(e)
        })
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

    #[test]
    fn file_record_round_trips_and_survives_a_new_handle() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("update-state");
        let store = FileSequenceStore::new(&path);
        assert_eq!(store.load().unwrap(), Accepted::default());
        store.store(&accepted(5, 0xaa)).unwrap();
        assert_eq!(store.load().unwrap(), accepted(5, 0xaa));
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            format!(
                "qubiqoin-update-state 1\nsequence 5\nmanifest-sha3-256 {}\n",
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
        // No temporary file is left behind.
        let names: Vec<_> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["update-state"]);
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
            assert_eq!(store.load().unwrap(), accepted(9, 1));
            store.store(&accepted(9, 1)).unwrap();
            store.store(&accepted(10, 3)).unwrap();
            assert_eq!(store.load().unwrap(), accepted(10, 3));
        }
        assert!(file.store(&Accepted::default()).is_err());
    }

    #[test]
    fn a_damaged_record_is_an_error_not_a_reset() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("update-state");
        let store = FileSequenceStore::new(&path);
        let good = format!(
            "qubiqoin-update-state 1\nsequence 5\nmanifest-sha3-256 {}\n",
            "aa".repeat(32)
        );
        for bad in [
            String::new(),
            "sequence 5\n".to_string(),
            good.replace("state 1", "state 2"),
            good.replace("sequence 5", "sequence -5"),
            good.replace("sequence 5", "sequence +5"),
            good.replace("sequence 5", "sequence 0"),
            good.replace("sequence 5", "sequence 99999999999999999999"),
            good.replace("sequence 5", "sequence"),
            good.replace("aa", "zz"),
            good.replacen("aa", "", 1),
            format!("{good}extra\n"),
            "x".repeat(2000),
        ] {
            std::fs::write(&path, &bad).unwrap();
            assert!(
                matches!(store.load(), Err(StateError::Corrupt(_))),
                "{bad:?}"
            );
            // Nothing can be recorded over a damaged record either.
            assert!(store.store(&accepted(100, 1)).is_err());
            assert_eq!(std::fs::read_to_string(&path).unwrap(), bad);
        }
        std::fs::write(&path, [0xff, 0xfe, 0x00]).unwrap();
        assert!(matches!(store.load(), Err(StateError::Corrupt(_))));
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert!(store.load().is_err());
    }
}
