//! Atomic file replacement and setting damaged files aside.

use std::io::Write;
use std::path::{Path, PathBuf};

/// Replaces `path` with `bytes` so that a reader sees either the old file or
/// the new one, never a partial write: the bytes go to a temporary file in
/// the same directory, that file is flushed to disk, and it is then renamed
/// over `path`.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = sibling(path, "tmp");
    let res = (|| {
        let mut f = open_private(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)?;
        sync_parent(path);
        Ok(())
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res
}

/// Renames a damaged file to `<name>.corrupt-<unix seconds>` next to it, so
/// it can be examined later, and returns the new path. `None` when the rename
/// failed (the file is then left where it is).
pub fn move_aside(path: &Path, now: u64) -> Option<PathBuf> {
    let mut target = sibling(path, &format!("corrupt-{now}"));
    let mut n = 0u32;
    while target.exists() && n < 100 {
        n += 1;
        target = sibling(path, &format!("corrupt-{now}-{n}"));
    }
    std::fs::rename(path, &target).ok().map(|_| target)
}

/// `path` with `.suffix` appended to its file name.
pub fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(".");
    name.push(suffix);
    path.with_file_name(name)
}

#[cfg(unix)]
fn open_private(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
}

#[cfg(not(unix))]
fn open_private(path: &Path) -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)
}

/// Makes the rename durable where the platform allows it.
#[cfg(unix)]
fn sync_parent(path: &Path) {
    if let Some(dir) = path.parent()
        && let Ok(d) = std::fs::File::open(if dir.as_os_str().is_empty() {
            Path::new(".")
        } else {
            dir
        })
    {
        let _ = d.sync_all();
    }
}

#[cfg(not(unix))]
fn sync_parent(_path: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_whole_files_and_leaves_no_temporary_behind() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("peers.dat");
        write_atomic(&f, b"first").unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"first");
        write_atomic(&f, b"second, longer than the first").unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"second, longer than the first");
        write_atomic(&f, b"").unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"");
        let names: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names, vec!["peers.dat"]);
        assert_eq!(sibling(&f, "tmp").file_name().unwrap(), "peers.dat.tmp");
    }

    #[test]
    fn a_failed_write_keeps_the_old_file() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("peers.dat");
        write_atomic(&f, b"good").unwrap();
        // The temporary name is taken by a directory: the write fails.
        std::fs::create_dir(sibling(&f, "tmp")).unwrap();
        assert!(write_atomic(&f, b"new").is_err());
        assert_eq!(std::fs::read(&f).unwrap(), b"good");
    }

    #[test]
    fn damaged_files_are_kept_under_another_name() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("peers.dat");
        std::fs::write(&f, b"junk").unwrap();
        let a = move_aside(&f, 1_800_000_000).unwrap();
        assert_eq!(a.file_name().unwrap(), "peers.dat.corrupt-1800000000");
        assert!(!f.exists());
        assert_eq!(std::fs::read(&a).unwrap(), b"junk");
        // A second damaged file in the same second gets its own name.
        std::fs::write(&f, b"junk2").unwrap();
        let b = move_aside(&f, 1_800_000_000).unwrap();
        assert_ne!(a, b);
        assert_eq!(std::fs::read(&b).unwrap(), b"junk2");
        assert!(move_aside(&f, 1).is_none(), "nothing to move");
    }
}
