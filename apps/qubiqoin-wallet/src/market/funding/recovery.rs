//! Local, return-only discovery. Never take a path or an output ID from
//! the caller. Use only the active wallet's own automatic backup names.
use super::{App, BAD, BUSY, LIMIT, MAX_ACTIVE, Store, current, is_hex, restore_job};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    fs::{self, File, Metadata, OpenOptions},
    io::{ErrorKind, Read},
    path::Path,
};

const MAX_COPIES: usize = 4 * MAX_ACTIVE;
const MAX_ENTRIES: usize = 4 * MAX_COPIES;

fn plain(m: &Metadata, directory: bool) -> Result<()> {
    ensure!(
        !m.is_symlink() && if directory { m.is_dir() } else { m.is_file() },
        BAD
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_REPARSE_POINT includes junctions and mount points.
        ensure!(m.file_attributes() & 0x400 == 0, BAD);
    }
    Ok(())
}

fn open(path: &Path, before: Metadata, directory: bool) -> Result<File> {
    plain(&before, directory)?;
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        const BACKUP_SEMANTICS: u32 = 0x0200_0000;
        // Do not follow a swapped reparse point. Holding these directory
        // handles without FILE_SHARE_DELETE prevents a rename under us.
        options
            .custom_flags(OPEN_REPARSE_POINT | BACKUP_SEMANTICS)
            .share_mode(3);
    }
    let f = options.open(path)?;
    let after = f.metadata()?;
    plain(&after, directory)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        ensure!(
            before.dev() == after.dev() && before.ino() == after.ino(),
            BAD
        );
    }
    Ok(f)
}

/// Retain all three handles until the operation is complete. The network
/// data directory already exists. Only create the two private subfolders.
pub(super) fn directories(dir: &Path, create: bool) -> Result<Option<Vec<File>>> {
    let parent = dir.parent().context(BAD)?;
    let root = parent.parent().context(BAD)?;
    let mut held = Vec::with_capacity(3);
    for path in [root, parent, dir] {
        if create && path != root {
            match fs::create_dir(path) {
                Ok(()) => (),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => (),
                Err(e) => return Err(e.into()),
            }
        }
        match fs::symlink_metadata(path) {
            Ok(m) => held.push(open(path, m, true)?),
            Err(e) if e.kind() == ErrorKind::NotFound && !create => return Ok(None),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(Some(held))
}

pub(super) fn check_file(path: &Path) -> Result<()> {
    plain(&fs::symlink_metadata(path)?, false)
}

pub(super) fn read(path: &Path, max: usize) -> Result<Vec<u8>> {
    let file = open(path, fs::symlink_metadata(path)?, false)?;
    let length = file.metadata()?.len();
    ensure!(length <= max as u64, BAD);
    let mut bytes = Vec::with_capacity(length as usize);
    file.take(max as u64 + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 == length, BAD);
    Ok(bytes)
}

/// Only the aggregate result crosses the native boundary. One bad copy
/// cannot prevent the other independent return files from being restored.
pub(super) fn discover(app: &App, id: &str, epoch: u64, store: &Store) -> Result<Value> {
    let (mut restored, mut tracked, mut unavailable) = (0usize, 0usize, 0usize);
    let dir = store.backups()?;
    let report = |restored: usize, tracked: usize, unavailable: usize| {
        json!({
            "ok": true,
            "restored": restored,
            "already_tracked": tracked,
            "unavailable": unavailable
        })
    };
    let _held = match directories(&dir, false) {
        Ok(Some(held)) => held,
        Ok(None) => return Ok(report(0, 0, 0)),
        Err(_) => return Ok(report(0, 0, 1)),
    };
    let Ok(entries) = fs::read_dir(&dir) else {
        return Ok(report(0, 0, 1));
    };
    for (index, entry) in entries.take(MAX_ENTRIES + 1).enumerate() {
        if index == MAX_ENTRIES {
            // Count an incomplete scan, without walking the rest of a
            // potentially unbounded directory.
            unavailable += 1;
            break;
        }
        let Ok(entry) = entry else {
            unavailable += 1;
            continue;
        };
        let name = entry.file_name();
        let Some(txid) = name
            .to_str()
            .and_then(|s| s.strip_prefix("QBQ-"))
            .and_then(|s| s.strip_suffix(".qbqlock"))
        else {
            continue;
        };
        if !is_hex(txid, 64) || restored + tracked + unavailable >= MAX_COPIES {
            unavailable += 1;
            continue;
        }
        drop(current(app, id, Some(epoch))?);
        ensure!(app.locks_in() != Some(0) && !app.signing.is_active(), BUSY);
        let try_copy = || -> Result<bool> {
            let bytes = read(&dir.join(name.as_os_str()), LIMIT * 2)?;
            let mut job = store.unpack(&hex::decode(bytes)?)?;
            ensure!(job.terms.txid == txid, BAD);
            // A return is independent of listing state. Do not query the
            // relay or revive any authorization carried in an old export.
            job.listed = None;
            job.receipt = false;
            restore_job(app, id, epoch, store, job)
        };
        match try_copy() {
            Ok(true) => restored += 1,
            Ok(false) => tracked += 1,
            Err(_) => unavailable += 1,
        }
    }
    Ok(report(restored, tracked, unavailable))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_untrusted_paths_and_holds_windows_directories() -> Result<()> {
        let root = tempfile::tempdir()?;
        let other = tempfile::tempdir()?;
        let backup = root.path().join("quote-backups");
        let target = backup.join("wallet");
        let held = directories(&target, true)?.unwrap();
        let input = target.join("kit");
        fs::write(&input, b"123")?;
        assert_eq!(read(&input, 3)?, b"123");
        assert!(read(&input, 2).is_err());
        assert!(read(&target, 20).is_err());
        assert!(directories(&input, false).is_err());
        #[cfg(windows)]
        assert!(fs::rename(&target, backup.join("replacement")).is_err());
        drop(held);
        let redirected = backup.join("other-wallet");
        #[cfg(windows)]
        {
            use std::os::windows::fs::{symlink_dir, symlink_file};
            match symlink_dir(other.path(), &redirected) {
                // Windows may require developer mode to create a symlink.
                Err(e) if e.raw_os_error() == Some(1314) => return Ok(()),
                result => result?,
            }
            symlink_file(&input, target.join("redirected"))?;
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(other.path(), &redirected)?;
            std::os::unix::fs::symlink(&input, target.join("redirected"))?;
        }
        assert!(directories(&redirected, false).is_err());
        assert!(directories(&redirected.join("jobs"), true).is_err());
        assert!(!other.path().join("jobs").exists());
        assert!(read(&target.join("redirected"), 3).is_err());
        Ok(())
    }
}
