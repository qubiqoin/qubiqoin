//! Files only their owner can read: the authentication cookie of the
//! wallet daemon, a recovery phrase written to a file.
//!
//! The file is created new (never over an existing one) and restricted to
//! its owner by the call that creates it (`qubiqoin_owner_only`: mode `0600`
//! on Unix; on Windows an access control list that names the account of the
//! process alone). Before anything is written the restriction is read back;
//! if it did not take (a file system without permissions), the empty file is
//! removed and the call fails: a secret is never written to a file that is
//! not restricted.

use std::io::Write;
use std::path::Path;

/// Why a private file was not written.
#[derive(Debug, thiserror::Error)]
pub enum PrivateFileError {
    #[error("the file exists already")]
    Exists,
    #[error("cannot create the file: {0}")]
    Create(std::io::ErrorKind),
    #[error("cannot restrict the file to its owner: {0}")]
    Restrict(String),
    #[error("cannot write the file: {0}")]
    Write(std::io::ErrorKind),
}

fn create(path: &Path) -> Result<std::fs::File, PrivateFileError> {
    let file = qubiqoin_owner_only::create_new(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => PrivateFileError::Exists,
        k => PrivateFileError::Create(k),
    })?;
    if !is_private(path) {
        drop(file);
        let _ = std::fs::remove_file(path);
        return Err(PrivateFileError::Restrict(
            "the file system did not keep the restriction".into(),
        ));
    }
    Ok(file)
}

/// Creates `path` (which must not exist) readable by its owner only and
/// writes `bytes` to it.
pub fn write_private(path: &Path, bytes: &[u8]) -> Result<(), PrivateFileError> {
    let mut file = create(path)?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    if let Err(e) = written {
        drop(file);
        let _ = std::fs::remove_file(path);
        return Err(PrivateFileError::Write(e.kind()));
    }
    Ok(())
}

/// Whether `path` is readable by its owner only, as far as this platform
/// lets a program see it: mode without bits for group and others on Unix;
/// on Windows a protected access control list with one entry, for the
/// account of the process, which also owns the file.
pub fn is_private(path: &Path) -> bool {
    qubiqoin_owner_only::is_owner_only(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_private_file_is_new_and_owner_only() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("secret.txt");
        write_private(&path, b"TEST content, not a secret").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"TEST content, not a secret");
        assert!(
            is_private(&path),
            "only the owner may read the file: {}",
            qubiqoin_owner_only::describe(&path)
        );
        // An existing file is never replaced.
        assert!(matches!(
            write_private(&path, b"x"),
            Err(PrivateFileError::Exists)
        ));
        assert_eq!(std::fs::read(&path).unwrap(), b"TEST content, not a secret");
        // An ordinary file in the same directory is not private on Windows
        // (it inherits) and is 0644 or similar on Unix.
        let plain = dir.path().join("plain.txt");
        std::fs::write(&plain, b"x").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&plain, std::fs::Permissions::from_mode(0o644)).unwrap();
        }
        assert!(!is_private(&plain));
    }
}
