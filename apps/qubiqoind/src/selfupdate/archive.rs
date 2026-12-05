//! Taking one program out of a verified release archive.
//!
//! The archive's length, SHA-256 and SHA3-256 were compared with a manifest
//! signed by the release key, and it is read here through the handle that
//! comparison was made through (`VerifiedFile::hold`). The rules below are
//! defence in depth for a file the release key vouches for: exactly one
//! regular file with the program's name, at the top of the archive or in
//! one folder, nothing written outside the one new file this module creates.
//!
//! * Linux: `qubiqoin-<version>-linux-x86_64.tar.gz`, a gzip-compressed
//!   POSIX ustar archive (`deploy/packaging/build-packages.sh`).
//! * Windows: `QUBIQOIN-<version>-windows-x64-portable.zip`.

use qubiqoin_update::digest::{Digests, DualHasher};
use std::io::{Read, Write};
use std::path::{Component, Path};

/// Largest program taken out of an archive: 256 MiB.
pub const MAX_PROGRAM_LEN: u64 = 256 << 20;

/// Why a program could not be taken out of an archive.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ArchiveError {
    #[error("the archive has no file {0}")]
    Missing(String),
    #[error("the archive has {0} more than once")]
    Twice(String),
    #[error("{0} in the archive is not a regular file")]
    NotAFile(String),
    #[error("{0} in the archive is larger than {MAX_PROGRAM_LEN} bytes")]
    TooLarge(String),
    #[error("the archive is damaged: {0}")]
    Damaged(String),
    #[error("file error: {0}")]
    Io(String),
}

fn io(e: std::io::Error) -> ArchiveError {
    ArchiveError::Io(e.to_string())
}

/// Whether `path` (as the archive names it) is `name` or `<folder>/name`,
/// with plain components only.
fn names_program(path: &str, name: &str) -> bool {
    let p = Path::new(path.trim_end_matches('/'));
    let parts: Vec<Component<'_>> = p.components().collect();
    if path.contains('\\') || parts.iter().any(|c| !matches!(c, Component::Normal(_))) {
        return false;
    }
    match parts.as_slice() {
        [Component::Normal(file)] | [Component::Normal(_), Component::Normal(file)] => {
            *file == std::ffi::OsStr::new(name)
        }
        _ => false,
    }
}

/// Creates `dest` (which must not exist) with the next `len` bytes of
/// `body`, readable and executable, flushed to the disk. Returns their
/// length and hashes.
fn write_program(body: &mut dyn Read, len: u64, dest: &Path) -> Result<Digests, ArchiveError> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o755);
    let mut file = options.open(dest).map_err(io)?;
    let mut hasher = DualHasher::new();
    let mut left = len;
    let mut buf = vec![0u8; 64 * 1024];
    while left > 0 {
        let want = buf.len().min(usize::try_from(left).unwrap_or(usize::MAX));
        let n = body.read(&mut buf[..want]).map_err(io)?;
        if n == 0 {
            return Err(ArchiveError::Damaged("a file ends early".into()));
        }
        hasher.update(&buf[..n]);
        file.write_all(&buf[..n]).map_err(io)?;
        left -= n as u64;
    }
    file.sync_all().map_err(io)?;
    Ok(hasher.finish())
}

/// The value of an octal number field of a tar header.
fn octal(field: &[u8]) -> Result<u64, ArchiveError> {
    let text: Vec<u8> = field
        .iter()
        .copied()
        .take_while(|b| *b != 0)
        .filter(|b| *b != b' ')
        .collect();
    if text.is_empty() {
        return Ok(0);
    }
    let text = std::str::from_utf8(&text).map_err(|_| ArchiveError::Damaged("a number".into()))?;
    u64::from_str_radix(text, 8).map_err(|_| ArchiveError::Damaged("a number".into()))
}

fn text(field: &[u8]) -> Result<String, ArchiveError> {
    let end = field.iter().position(|b| *b == 0).unwrap_or(field.len());
    String::from_utf8(field[..end].to_vec()).map_err(|_| ArchiveError::Damaged("a name".into()))
}

fn read_block(r: &mut dyn Read, block: &mut [u8; 512]) -> Result<bool, ArchiveError> {
    let mut got = 0;
    while got < 512 {
        let n = r.read(&mut block[got..]).map_err(io)?;
        if n == 0 {
            return if got == 0 {
                Ok(false)
            } else {
                Err(ArchiveError::Damaged("a header ends early".into()))
            };
        }
        got += n;
    }
    Ok(true)
}

fn skip(r: &mut dyn Read, len: u64) -> Result<(), ArchiveError> {
    let copied = std::io::copy(&mut r.take(len), &mut std::io::sink()).map_err(io)?;
    if copied != len {
        return Err(ArchiveError::Damaged("a file ends early".into()));
    }
    Ok(())
}

fn padded(len: u64) -> u64 {
    len.div_ceil(512) * 512
}

/// Takes `name` out of a gzip-compressed ustar archive into `dest`.
///
/// The whole archive is read, so that a second entry with the same name is
/// noticed; `dest` is removed again if anything is wrong.
pub fn extract_from_tar_gz(
    archive: &mut dyn Read,
    name: &str,
    dest: &Path,
) -> Result<Digests, ArchiveError> {
    refuse_existing(dest)?;
    let result = tar_gz_inner(archive, name, dest);
    if result.is_err() {
        let _ = std::fs::remove_file(dest);
    }
    result
}

/// The destination is created by this module and by nothing else: a path
/// that exists already is refused before anything is read, and left alone.
fn refuse_existing(dest: &Path) -> Result<(), ArchiveError> {
    if std::fs::symlink_metadata(dest).is_ok() {
        return Err(ArchiveError::Io(format!(
            "{} exists already",
            dest.display()
        )));
    }
    Ok(())
}

fn tar_gz_inner(archive: &mut dyn Read, name: &str, dest: &Path) -> Result<Digests, ArchiveError> {
    let mut gz = flate2::read::GzDecoder::new(archive);
    let r: &mut dyn Read = &mut gz;
    let mut block = [0u8; 512];
    let mut found: Option<Digests> = None;
    loop {
        if !read_block(r, &mut block)? {
            break;
        }
        if block.iter().all(|b| *b == 0) {
            break;
        }
        let stored = octal(&block[148..156])?;
        let sum: u64 = block
            .iter()
            .enumerate()
            .map(|(i, b)| {
                if (148..156).contains(&i) {
                    32
                } else {
                    u64::from(*b)
                }
            })
            .sum();
        if sum != stored {
            return Err(ArchiveError::Damaged("a header checksum".into()));
        }
        let mut path = text(&block[0..100])?;
        if &block[257..262] == b"ustar" {
            let prefix = text(&block[345..500])?;
            if !prefix.is_empty() {
                path = format!("{prefix}/{path}");
            }
        }
        let size = octal(&block[124..136])?;
        let kind = block[156];
        if names_program(&path, name) {
            if !matches!(kind, b'0' | 0) {
                return Err(ArchiveError::NotAFile(name.to_string()));
            }
            if found.is_some() {
                return Err(ArchiveError::Twice(name.to_string()));
            }
            if size > MAX_PROGRAM_LEN {
                return Err(ArchiveError::TooLarge(name.to_string()));
            }
            found = Some(write_program(r, size, dest)?);
            skip(r, padded(size) - size)?;
        } else {
            skip(r, padded(size))?;
        }
    }
    found.ok_or_else(|| ArchiveError::Missing(name.to_string()))
}

/// Takes `name` out of a zip archive into `dest`.
#[cfg(windows)]
pub fn extract_from_zip(
    archive: &std::fs::File,
    name: &str,
    dest: &Path,
) -> Result<Digests, ArchiveError> {
    refuse_existing(dest)?;
    let result = zip_inner(archive, name, dest);
    if result.is_err() {
        let _ = std::fs::remove_file(dest);
    }
    result
}

#[cfg(windows)]
fn zip_inner(archive: &std::fs::File, name: &str, dest: &Path) -> Result<Digests, ArchiveError> {
    let damaged = |e: zip::result::ZipError| ArchiveError::Damaged(e.to_string());
    let mut zip = zip::ZipArchive::new(archive).map_err(damaged)?;
    let mut index = None;
    for i in 0..zip.len() {
        let entry = zip.by_index_raw(i).map_err(damaged)?;
        let entry_name = entry.name().map_err(damaged)?;
        if names_program(&entry_name, name) {
            if index.is_some() {
                return Err(ArchiveError::Twice(name.to_string()));
            }
            if !entry.is_file() || entry.is_symlink() {
                return Err(ArchiveError::NotAFile(name.to_string()));
            }
            if entry.size() > MAX_PROGRAM_LEN {
                return Err(ArchiveError::TooLarge(name.to_string()));
            }
            index = Some(i);
        }
    }
    let i = index.ok_or_else(|| ArchiveError::Missing(name.to_string()))?;
    let mut entry = zip.by_index(i).map_err(damaged)?;
    let size = entry.size();
    let digests = write_program(&mut entry, size, dest)?;
    let mut rest = [0u8; 1];
    if entry.read(&mut rest).map_err(io)? != 0 {
        return Err(ArchiveError::Damaged(
            "an entry is longer than it says".into(),
        ));
    }
    Ok(digests)
}

#[cfg(test)]
pub(crate) mod testing {
    //! Archives for the tests, made the way `build-packages.sh` makes them
    //! (`tar --format=ustar`, then `gzip`).

    use std::io::Write;

    fn header(path: &str, size: usize, kind: u8) -> [u8; 512] {
        let mut h = [0u8; 512];
        h[..path.len()].copy_from_slice(path.as_bytes());
        h[100..107].copy_from_slice(b"0000755");
        h[108..115].copy_from_slice(b"0000000");
        h[116..123].copy_from_slice(b"0000000");
        let size = format!("{size:011o}");
        h[124..135].copy_from_slice(size.as_bytes());
        h[136..147].copy_from_slice(b"00000000000");
        h[156] = kind;
        h[257..263].copy_from_slice(b"ustar\0");
        h[263..265].copy_from_slice(b"00");
        h[148..156].copy_from_slice(b"        ");
        let sum: u32 = h.iter().map(|b| u32::from(*b)).sum();
        h[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
        h
    }

    /// A .tar.gz with these `(path, contents, type)` entries.
    pub fn tar_gz(entries: &[(&str, &[u8], u8)]) -> Vec<u8> {
        let mut tar = Vec::new();
        for (path, data, kind) in entries {
            tar.extend_from_slice(&header(path, data.len(), *kind));
            tar.extend_from_slice(data);
            tar.resize(tar.len().div_ceil(512) * 512, 0);
        }
        tar.extend_from_slice(&[0u8; 1024]);
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gz.write_all(&tar).unwrap();
        gz.finish().unwrap()
    }

    /// The Linux release archive of `version` with these two programs.
    pub fn release_tar_gz(version: &str, node: &[u8], miner: &[u8]) -> Vec<u8> {
        let top = format!("qubiqoin-{version}-linux-x86_64");
        tar_gz(&[
            (&format!("{top}/"), b"", b'5'),
            (&format!("{top}/README.txt"), b"read me\n", b'0'),
            (&format!("{top}/qubiqoin-miner"), miner, b'0'),
            (&format!("{top}/qubiqoind"), node, b'0'),
            (
                &format!("{top}/systemd/qubiqoind.service"),
                b"[Unit]\n",
                b'0',
            ),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;
    use super::*;

    struct Taken {
        _dir: tempfile::TempDir,
    }

    fn take(
        archive: &[u8],
        name: &str,
    ) -> (Result<Digests, ArchiveError>, std::path::PathBuf, Taken) {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("out");
        let got = extract_from_tar_gz(&mut &archive[..], name, &dest);
        (got, dest, Taken { _dir: dir })
    }

    #[test]
    fn the_program_is_taken_out_of_the_linux_release_archive() {
        let node = b"\x7fELF test node, not a program".repeat(100);
        let archive = release_tar_gz("1.2.3", &node, b"miner");
        let (got, dest, _d) = take(&archive, "qubiqoind");
        let got = got.unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), node);
        assert_eq!(got, qubiqoin_update::digest::of_bytes(&node));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&dest).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o755);
        }
        let (miner, dest, _m) = take(&archive, "qubiqoin-miner");
        assert_eq!(miner.unwrap().length, 5);
        assert_eq!(std::fs::read(dest).unwrap(), b"miner");
    }

    #[test]
    fn anything_unexpected_is_refused_and_leaves_nothing() {
        let cases: Vec<(Vec<u8>, ArchiveError)> = vec![
            (
                tar_gz(&[("top/README.txt", b"x", b'0')]),
                ArchiveError::Missing("qubiqoind".into()),
            ),
            (
                tar_gz(&[
                    ("top/qubiqoind", b"a", b'0'),
                    ("other/qubiqoind", b"b", b'0'),
                ]),
                ArchiveError::Twice("qubiqoind".into()),
            ),
            (
                tar_gz(&[("top/qubiqoind", b"", b'2')]),
                ArchiveError::NotAFile("qubiqoind".into()),
            ),
            (
                tar_gz(&[("top/qubiqoind", b"", b'1')]),
                ArchiveError::NotAFile("qubiqoind".into()),
            ),
        ];
        for (archive, want) in cases {
            let (got, dest, _d) = take(&archive, "qubiqoind");
            assert_eq!(got.unwrap_err(), want);
            assert!(!dest.exists(), "nothing stays behind");
        }
        // Deeper, parent or absolute paths are not the program.
        for path in [
            "a/b/qubiqoind",
            "../qubiqoind",
            "/qubiqoind",
            "top/../qubiqoind",
        ] {
            let (got, dest, _d) = take(&tar_gz(&[(path, b"x", b'0')]), "qubiqoind");
            assert_eq!(
                got.unwrap_err(),
                ArchiveError::Missing("qubiqoind".into()),
                "{path}"
            );
            assert!(!dest.exists());
        }
        // A damaged header checksum, a cut archive, not gzip at all.
        let mut bad = tar_gz(&[("top/qubiqoind", b"x", b'0')]);
        let mut raw = Vec::new();
        flate2::read::GzDecoder::new(&bad[..])
            .read_to_end(&mut raw)
            .unwrap();
        raw[0] ^= 1;
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gz.write_all(&raw).unwrap();
        let (got, _, _d) = take(&gz.finish().unwrap(), "qubiqoind");
        assert!(matches!(got, Err(ArchiveError::Damaged(_))), "{got:?}");
        bad.truncate(bad.len() / 2);
        assert!(take(&bad, "qubiqoind").0.is_err());
        assert!(take(b"not an archive", "qubiqoind").0.is_err());
    }

    #[test]
    fn an_existing_destination_is_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("out");
        std::fs::write(&dest, b"mine").unwrap();
        let archive = release_tar_gz("1.2.3", b"node", b"miner");
        assert!(matches!(
            extract_from_tar_gz(&mut &archive[..], "qubiqoind", &dest),
            Err(ArchiveError::Io(_))
        ));
        assert_eq!(std::fs::read(&dest).unwrap(), b"mine", "left alone");
    }
}
