//! Moving files to the Windows Recycle Bin, in this process.
//!
//! The desktop wallet deletes a wallet file by moving it to the Recycle
//! Bin, so that its owner can restore it. That is done with the Shell's own
//! file operation (`IFileOperation`, `FOF_ALLOWUNDO`, through the `trash`
//! crate), never by starting another program: a wallet that starts a shell
//! looks like malware to antivirus heuristics, and rightly so.
//!
//! A drive without a Recycle Bin (a network share, a removable disk, a RAM
//! disk) makes the Shell delete for good instead. [`recycle`] therefore
//! looks at the drive of every file first and refuses before it touches any
//! of them; only a fixed local disk is accepted.
//!
//! The Shell is called on a thread of its own, which initialises COM for
//! itself and ends with the call: nothing of COM is left on a thread of the
//! caller.

use std::path::{Path, PathBuf};

/// Why files were not moved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The file is on a drive without a Recycle Bin. Nothing was touched.
    NoRecycleBin(PathBuf),
    /// A path that is not absolute, or not a path of a drive.
    NotAbsolute(PathBuf),
    /// The Shell refused or failed; its words.
    Shell(String),
    /// The Shell reported success and the file is still there.
    StillThere(PathBuf),
    /// Not Windows.
    Unsupported,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoRecycleBin(p) => write!(
                f,
                "the drive of {} has no Recycle Bin (a network, removable or RAM drive)",
                p.display()
            ),
            Self::NotAbsolute(p) => write!(f, "{} is not a full path on a drive", p.display()),
            Self::Shell(e) => write!(f, "Windows did not move the file to the Recycle Bin: {e}"),
            Self::StillThere(p) => write!(
                f,
                "{} is still there after it was moved to the Recycle Bin",
                p.display()
            ),
            Self::Unsupported => write!(f, "the Recycle Bin is available on Windows only"),
        }
    }
}

impl std::error::Error for Error {}

/// The root of the drive `path` is on (`C:\`), for a path on a lettered
/// drive. `None` for a share (`\\server\share`), a device path, or a path
/// that is not absolute: none of those has a Recycle Bin.
#[cfg_attr(not(windows), allow(dead_code))]
fn drive_root(path: &Path) -> Option<String> {
    use std::path::{Component, Prefix};
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return None;
    };
    if parts.next() != Some(Component::RootDir) {
        return None;
    }
    match prefix.kind() {
        Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) if letter.is_ascii_alphabetic() => {
            Some(format!("{}:\\", char::from(letter).to_ascii_uppercase()))
        }
        _ => None,
    }
}

/// Whether the drive of `path` has a Recycle Bin: a fixed local disk. The
/// path is resolved first when it exists, so that a drive letter mapped to
/// a share counts as the share it is.
pub fn has_recycle_bin(path: &Path) -> bool {
    imp::has_recycle_bin(path)
}

/// Moves every one of `files` to the Recycle Bin. Every drive is checked
/// before the first file is touched; a file that does not exist is skipped.
/// Afterwards none of the files may be where it was.
pub fn recycle(files: &[PathBuf]) -> Result<(), Error> {
    for f in files {
        if !f.is_absolute() {
            return Err(Error::NotAbsolute(f.clone()));
        }
        if !has_recycle_bin(f) {
            return Err(Error::NoRecycleBin(f.clone()));
        }
    }
    let present: Vec<PathBuf> = files.iter().filter(|f| f.exists()).cloned().collect();
    if present.is_empty() {
        return Ok(());
    }
    imp::move_to_bin(present.clone())?;
    if let Some(left) = present.iter().find(|f| f.exists()) {
        return Err(Error::StillThere(left.clone()));
    }
    Ok(())
}

#[cfg(windows)]
mod imp {
    use super::{Error, drive_root};
    use std::path::{Path, PathBuf};

    /// `DRIVE_FIXED` of `GetDriveTypeW` (WinBase.h).
    const DRIVE_FIXED: u32 = 3;

    pub fn has_recycle_bin(path: &Path) -> bool {
        let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let Some(root) = drive_root(&resolved) else {
            return false;
        };
        let wide: Vec<u16> = root.encode_utf16().chain(Some(0)).collect();
        // SAFETY: `wide` is a NUL-terminated UTF-16 string that lives across
        // the call; the function only reads it.
        let kind = unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(wide.as_ptr()) };
        kind == DRIVE_FIXED
    }

    pub fn move_to_bin(files: Vec<PathBuf>) -> Result<(), Error> {
        std::thread::Builder::new()
            .name("recycle-bin".into())
            .spawn(move || trash::delete_all(&files).map_err(|e| Error::Shell(e.to_string())))
            .map_err(|e| Error::Shell(e.to_string()))?
            .join()
            .map_err(|_| Error::Shell("the Shell's file operation ended abnormally".into()))?
    }
}

#[cfg(not(windows))]
mod imp {
    use super::Error;
    use std::path::{Path, PathBuf};

    pub fn has_recycle_bin(_path: &Path) -> bool {
        false
    }

    pub fn move_to_bin(_files: Vec<PathBuf>) -> Result<(), Error> {
        Err(Error::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn only_a_lettered_drive_has_a_root() {
        let root = |p: &str| drive_root(Path::new(p));
        assert_eq!(root(r"C:\Users\x\wallet.qbqw").as_deref(), Some(r"C:\"));
        assert_eq!(root(r"\\?\d:\data\w.qbqw").as_deref(), Some(r"D:\"));
        for none in [
            r"\\server\share\w.qbqw",
            r"\\?\UNC\server\share\w.qbqw",
            r"\\.\PhysicalDrive0",
            r"C:relative\w.qbqw",
            r"relative\w.qbqw",
            r"\w.qbqw",
        ] {
            assert_eq!(root(none), None, "{none}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_share_is_refused_before_anything_is_touched() {
        let dir = tempfile::tempdir().unwrap();
        let mine = dir.path().join("keep.qbqw");
        std::fs::write(&mine, b"x").unwrap();
        let far = PathBuf::from(r"\\localhost\no-such-share-of-this-test\w.qbqw");
        assert_eq!(
            recycle(&[mine.clone(), far.clone()]),
            Err(Error::NoRecycleBin(far))
        );
        assert!(mine.is_file(), "the file on the fixed disk was not touched");
        assert_eq!(
            recycle(&[PathBuf::from("relative.qbqw")]),
            Err(Error::NotAbsolute(PathBuf::from("relative.qbqw")))
        );
        assert!(
            has_recycle_bin(dir.path()),
            "the temporary directory is on a fixed disk"
        );
    }

    /// The real Recycle Bin: a file of this test goes there and is purged
    /// from it again right away.
    #[cfg(windows)]
    #[test]
    fn a_file_goes_to_the_recycle_bin_and_can_be_found_there() {
        let dir = tempfile::tempdir().unwrap();
        let name = format!("qubiqoin-recycle-test-{}.tmp", std::process::id());
        let file = dir.path().join(&name);
        let other = dir.path().join(format!("{name}.side"));
        std::fs::write(&file, b"test").unwrap();
        std::fs::write(&other, b"test").unwrap();
        let missing = dir.path().join("not-there.tmp");
        recycle(&[file.clone(), other.clone(), missing]).unwrap();
        assert!(!file.exists() && !other.exists());
        let ours: Vec<trash::TrashItem> = trash::os_limited::list()
            .unwrap()
            .into_iter()
            .filter(|i| i.name.to_string_lossy().starts_with(&name))
            .collect();
        assert_eq!(ours.len(), 2, "both files are in the Recycle Bin");
        trash::os_limited::purge_all(ours).unwrap();
    }

    #[cfg(not(windows))]
    #[test]
    fn elsewhere_nothing_is_moved() {
        assert_eq!(
            recycle(&[PathBuf::from("/tmp/x")]),
            Err(Error::NoRecycleBin(PathBuf::from("/tmp/x")))
        );
    }
}
