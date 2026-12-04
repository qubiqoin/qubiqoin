//! Files only their owner can read: the authentication cookie of the
//! wallet daemon, a recovery phrase written to a file.
//!
//! The file is created new (never over an existing one), restricted to its
//! owner while it is still empty, and only then written.
//!
//! * Unix: created with mode `0600`.
//! * Windows: created, then inheritance is removed from its access control
//!   list and the current user is the only entry, with the system tool
//!   `icacls`. If that fails the file is removed and the call fails: a
//!   secret is never written to a file that could not be restricted.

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

#[cfg(unix)]
fn create(path: &Path) -> Result<std::fs::File, PrivateFileError> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::AlreadyExists => PrivateFileError::Exists,
            k => PrivateFileError::Create(k),
        })
}

#[cfg(windows)]
fn current_user() -> Result<String, PrivateFileError> {
    let name = std::env::var("USERNAME")
        .ok()
        .filter(|n| !n.is_empty())
        .ok_or_else(|| PrivateFileError::Restrict("the user name is not known".into()))?;
    Ok(
        match std::env::var("USERDOMAIN").ok().filter(|d| !d.is_empty()) {
            Some(domain) => format!("{domain}\\{name}"),
            None => name,
        },
    )
}

#[cfg(windows)]
fn create(path: &Path) -> Result<std::fs::File, PrivateFileError> {
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::AlreadyExists => PrivateFileError::Exists,
            k => PrivateFileError::Create(k),
        })?;
    let restrict = || -> Result<(), PrivateFileError> {
        let user = current_user()?;
        let status = std::process::Command::new("icacls")
            .arg(path)
            .arg("/inheritance:r")
            .arg("/grant:r")
            .arg(format!("{user}:(F)"))
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map_err(|e| PrivateFileError::Restrict(format!("icacls: {}", e.kind())))?;
        if status.success() {
            Ok(())
        } else {
            Err(PrivateFileError::Restrict("icacls refused".into()))
        }
    };
    if let Err(e) = restrict() {
        drop(file);
        let _ = std::fs::remove_file(path);
        return Err(e);
    }
    Ok(file)
}

#[cfg(not(any(unix, windows)))]
fn create(_path: &Path) -> Result<std::fs::File, PrivateFileError> {
    Err(PrivateFileError::Restrict(
        "this platform has no known way to restrict a file to its owner".into(),
    ))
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
/// lets a program see it: mode `0600` on Unix; on Windows an access control
/// list without inherited entries that names nobody but the current user.
pub fn is_private(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o077 == 0)
    }
    #[cfg(windows)]
    {
        let Ok(user) = current_user() else {
            return false;
        };
        let Ok(out) = std::process::Command::new("icacls")
            .arg(path)
            .stdin(std::process::Stdio::null())
            .output()
        else {
            return false;
        };
        if !out.status.success() {
            return false;
        }
        let text = String::from_utf8_lossy(&out.stdout).to_lowercase();
        let user = user.to_lowercase();
        // One line per entry, each `account:(rights)`; inherited entries
        // carry `(I)`. The first line starts with the file's path.
        let entries: Vec<&str> = text
            .lines()
            .filter(|l| l.contains(":(") && !l.trim().is_empty())
            .collect();
        entries.len() == 1
            && entries
                .iter()
                .all(|l| l.contains(&format!("{user}:(")) && !l.contains("(i)"))
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = path;
        false
    }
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
        assert!(is_private(&path), "only the owner may read the file");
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
