// Derived from Genoryn Krypton (apps/krypton-setup/src/install.rs, the extraction loop of `install`); see NOTICE.

//! Reading the embedded payload safely.
//!
//! The payload is a zip made at packaging time. It is still treated as
//! untrusted input: a payload with one unacceptable entry is refused as a
//! whole, before a single byte is written. Upstream skipped entries with
//! unsafe names and extracted the rest; here nothing is extracted at all.
//!
//! An entry is unacceptable if its name is absolute, has a drive letter or a
//! backslash, contains `.` or `..` or an empty component, contains anything
//! outside printable ASCII, names a Windows device, or if it is a symbolic
//! link or any other special file. `ZipArchive::extract` of the zip crate is
//! never called (it had four advisories, see upstream's audit of 2026-11-05);
//! every entry is read and written by this crate.

use std::collections::HashSet;
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};
use zip::ZipArchive;

/// Most entries a payload may have.
pub const MAX_ENTRIES: usize = 10_000;
/// Largest total uncompressed size of a payload: 2 GiB.
pub const MAX_TOTAL_SIZE: u64 = 2 << 30;
/// Longest entry name, in bytes.
pub const MAX_NAME_LEN: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ExtractError {
    #[error("this installer has no payload: it is a developer build and cannot install anything")]
    NoPayload,
    #[error("the installer payload is damaged: {0}")]
    NotAZip(String),
    #[error("the installer payload has more than {MAX_ENTRIES} entries")]
    TooManyEntries,
    #[error("the installer payload is larger than {MAX_TOTAL_SIZE} bytes when unpacked")]
    TooLarge,
    #[error("the installer payload has an entry with an unacceptable path ({reason}): {name:?}")]
    UnsafePath { name: String, reason: &'static str },
    #[error("the installer payload has a symbolic link: {0:?}")]
    Symlink(String),
    #[error("the installer payload has a special file: {0:?}")]
    SpecialFile(String),
    #[error("the installer payload has an encrypted entry: {0:?}")]
    Encrypted(String),
    #[error("the installer payload has two entries for the same path: {0:?}")]
    Duplicate(String),
    #[error("the installer payload entry {0:?} does not have its declared size")]
    SizeMismatch(String),
    #[error("{} is a link or junction; refusing to write through it", .0.display())]
    Link(PathBuf),
}

/// One validated payload entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Index in the archive.
    pub index: usize,
    /// Path relative to the install folder; only normal components.
    pub rel: PathBuf,
    pub is_dir: bool,
    /// Declared uncompressed size.
    pub size: u64,
}

fn reserved_device(component: &str) -> bool {
    let stem = component
        .split('.')
        .next()
        .unwrap_or(component)
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    let numbered = |prefix: &str| {
        stem.strip_prefix(prefix)
            .is_some_and(|rest| rest.len() == 1 && rest.as_bytes()[0].is_ascii_digit())
    };
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || numbered("COM")
        || numbered("LPT")
}

/// Turns a raw zip entry name into a path relative to the install folder, or
/// says why it is not acceptable. A single trailing `/` (a directory entry)
/// is allowed and reported by the second value.
pub fn safe_relative_path(raw: &[u8]) -> Result<(PathBuf, bool), &'static str> {
    if raw.is_empty() {
        return Err("empty name");
    }
    if raw.len() > MAX_NAME_LEN {
        return Err("name too long");
    }
    if raw.contains(&0) {
        return Err("NUL character");
    }
    if !raw.iter().all(|b| (0x20..=0x7e).contains(b)) {
        return Err("character outside printable ASCII");
    }
    let name = std::str::from_utf8(raw).map_err(|_| "character outside printable ASCII")?;
    if name.contains('\\') {
        return Err("backslash");
    }
    if name.contains(':') {
        return Err("drive letter or stream");
    }
    if name.starts_with('/') {
        return Err("absolute path");
    }
    let (body, is_dir) = match name.strip_suffix('/') {
        Some(body) => (body, true),
        None => (name, false),
    };
    let mut rel = PathBuf::new();
    for component in body.split('/') {
        if component.is_empty() {
            return Err("empty path component");
        }
        if component == "." || component == ".." {
            return Err("'.' or '..' path component");
        }
        if component.contains(['<', '>', '"', '|', '?', '*']) {
            return Err("character not allowed in a Windows file name");
        }
        if component.ends_with(['.', ' ']) || component.starts_with(' ') {
            return Err("component starts or ends with a space or ends with a dot");
        }
        if reserved_device(component) {
            return Err("Windows device name");
        }
        rel.push(component);
    }
    // What was built must be exactly a chain of normal components.
    if rel.as_os_str().is_empty()
        || !rel
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
    {
        return Err("not a plain relative path");
    }
    Ok((rel, is_dir))
}

const S_IFMT: u32 = 0o170000;
const S_IFREG: u32 = 0o100000;
const S_IFDIR: u32 = 0o040000;
const S_IFLNK: u32 = 0o120000;

fn key(path: &Path) -> String {
    // Windows file names are case-insensitive.
    path.to_string_lossy().to_ascii_lowercase()
}

/// Checks every entry of the payload and returns them in archive order.
///
/// Besides the names and types, this reads every file entry to its end, so
/// that a payload with a wrong size or checksum is refused before anything is
/// written to disk.
pub fn validate<R: Read + Seek>(archive: &mut ZipArchive<R>) -> Result<Vec<Entry>, ExtractError> {
    if archive.len() > MAX_ENTRIES {
        return Err(ExtractError::TooManyEntries);
    }
    if archive.has_duplicate_names() {
        return Err(ExtractError::Duplicate(
            "the same name more than once".to_string(),
        ));
    }
    let mut entries = Vec::with_capacity(archive.len());
    let mut files = HashSet::new();
    // Folders with an entry of their own, and all folders including those
    // that only appear as part of a longer path.
    let mut listed_dirs = HashSet::new();
    let mut dirs = HashSet::new();
    let mut total = 0u64;
    // First everything that can be told from the directory of the archive.
    for index in 0..archive.len() {
        let file = archive
            .by_index(index)
            .map_err(|e| ExtractError::NotAZip(e.to_string()))?;
        let shown = String::from_utf8_lossy(file.name_raw()).into_owned();
        let mode = file.unix_mode();
        if file.is_symlink() || mode.is_some_and(|m| m & S_IFMT == S_IFLNK) {
            return Err(ExtractError::Symlink(shown));
        }
        if let Some(kind) = mode.map(|m| m & S_IFMT)
            && kind != 0
            && kind != S_IFREG
            && kind != S_IFDIR
        {
            return Err(ExtractError::SpecialFile(shown));
        }
        if file.encrypted() {
            return Err(ExtractError::Encrypted(shown));
        }
        let (rel, is_dir) =
            safe_relative_path(file.name_raw()).map_err(|reason| ExtractError::UnsafePath {
                name: shown.clone(),
                reason,
            })?;
        if is_dir != file.is_dir() || (is_dir && mode.is_some_and(|m| m & S_IFMT == S_IFREG)) {
            return Err(ExtractError::SpecialFile(shown));
        }

        // No path twice, and no path that is a file here and a folder there.
        let own = key(&rel);
        let taken = if is_dir {
            files.contains(&own) || !listed_dirs.insert(own.clone())
        } else {
            dirs.contains(&own) || !files.insert(own.clone())
        };
        if taken {
            return Err(ExtractError::Duplicate(shown));
        }
        if is_dir {
            dirs.insert(own);
        }
        let mut parent = rel.parent();
        while let Some(p) = parent.filter(|p| !p.as_os_str().is_empty()) {
            if files.contains(&key(p)) {
                return Err(ExtractError::Duplicate(shown));
            }
            // A folder that is only implied by this path; a later file with
            // the same name is a conflict.
            dirs.insert(key(p));
            parent = p.parent();
        }

        let size = file.size();
        if is_dir && size != 0 {
            return Err(ExtractError::SpecialFile(shown));
        }
        total = total.saturating_add(size);
        if total > MAX_TOTAL_SIZE {
            return Err(ExtractError::TooLarge);
        }
        entries.push(Entry {
            index,
            rel,
            is_dir,
            size,
        });
    }
    // Then the content: every file is read to its end once, which checks its
    // declared size and its checksum.
    for entry in entries.iter().filter(|e| !e.is_dir) {
        let shown = entry.rel.display().to_string();
        let mut file = archive
            .by_index(entry.index)
            .map_err(|e| ExtractError::NotAZip(e.to_string()))?;
        let read = std::io::copy(&mut (&mut file).take(entry.size + 1), &mut std::io::sink())
            .map_err(|e| ExtractError::NotAZip(format!("{shown}: {e}")))?;
        if read != entry.size {
            return Err(ExtractError::SizeMismatch(shown));
        }
    }
    Ok(entries)
}

/// An opened payload and its validated entries.
pub type Opened<'a> = (ZipArchive<std::io::Cursor<&'a [u8]>>, Vec<Entry>);

/// Opens the payload and validates it.
pub fn open(payload: &[u8]) -> Result<Opened<'_>, ExtractError> {
    if payload.is_empty() {
        return Err(ExtractError::NoPayload);
    }
    let mut archive = ZipArchive::new(std::io::Cursor::new(payload))
        .map_err(|e| ExtractError::NotAZip(e.to_string()))?;
    let entries = validate(&mut archive)?;
    Ok((archive, entries))
}

/// The files (not folders) of a payload as relative paths. Empty when the
/// payload is missing or not acceptable.
pub fn payload_files(payload: &[u8]) -> Vec<PathBuf> {
    open(payload)
        .map(|(_, entries)| {
            entries
                .into_iter()
                .filter(|e| !e.is_dir)
                .map(|e| e.rel)
                .collect()
        })
        .unwrap_or_default()
}

/// Reads one validated entry in full.
pub fn read_entry<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    entry: &Entry,
) -> Result<Vec<u8>, ExtractError> {
    let file = archive
        .by_index(entry.index)
        .map_err(|e| ExtractError::NotAZip(e.to_string()))?;
    let mut data = Vec::with_capacity(entry.size.min(64 << 20) as usize);
    file.take(entry.size + 1)
        .read_to_end(&mut data)
        .map_err(|e| ExtractError::NotAZip(format!("{}: {e}", entry.rel.display())))?;
    if data.len() as u64 != entry.size {
        return Err(ExtractError::SizeMismatch(entry.rel.display().to_string()));
    }
    Ok(data)
}

/// Where `rel` lands under `dir`, after making sure that the way there does
/// not lead out of `dir`: `rel` must be a chain of normal components, and no
/// existing component on the way (including the target itself) may be a
/// symbolic link or a junction.
pub fn destination(dir: &Path, rel: &Path) -> Result<PathBuf, ExtractError> {
    let mut path = dir.to_path_buf();
    if rel.as_os_str().is_empty() {
        return Err(ExtractError::UnsafePath {
            name: String::new(),
            reason: "empty name",
        });
    }
    for component in rel.components() {
        let std::path::Component::Normal(part) = component else {
            return Err(ExtractError::UnsafePath {
                name: rel.display().to_string(),
                reason: "not a plain relative path",
            });
        };
        path.push(part);
        if let Ok(meta) = std::fs::symlink_metadata(&path)
            && meta.file_type().is_symlink()
        {
            return Err(ExtractError::Link(path));
        }
    }
    if !path.starts_with(dir) || path == dir {
        return Err(ExtractError::UnsafePath {
            name: rel.display().to_string(),
            reason: "outside the install folder",
        });
    }
    Ok(path)
}

#[cfg(test)]
pub(crate) mod testzip {
    //! Hand-made zip files for tests. The zip crate's writer would refuse or
    //! rewrite some of the names these tests need.

    /// One entry of a hand-made zip.
    pub struct Raw<'a> {
        pub name: &'a [u8],
        pub data: &'a [u8],
        /// Unix mode including the file type bits; `None` for a zip made on Windows.
        pub unix_mode: Option<u32>,
        /// Declared uncompressed size, if it should differ from `data.len()`.
        pub declared_size: Option<u32>,
    }

    impl<'a> Raw<'a> {
        pub fn file(name: &'a str, data: &'a [u8]) -> Self {
            Self {
                name: name.as_bytes(),
                data,
                unix_mode: None,
                declared_size: None,
            }
        }
    }

    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xffff_ffffu32;
        for &byte in data {
            crc ^= byte as u32;
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    (crc >> 1) ^ 0xedb8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }

    /// A zip with the given entries, stored without compression.
    pub fn build(entries: &[Raw<'_>]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central = Vec::new();
        for entry in entries {
            let offset = out.len() as u32;
            let crc = crc32(entry.data);
            let stored = entry.data.len() as u32;
            let declared = entry.declared_size.unwrap_or(stored);
            let fixed = |out: &mut Vec<u8>| {
                out.extend_from_slice(&20u16.to_le_bytes()); // version needed
                out.extend_from_slice(&0u16.to_le_bytes()); // flags
                out.extend_from_slice(&0u16.to_le_bytes()); // method: stored
                out.extend_from_slice(&0u16.to_le_bytes()); // time
                out.extend_from_slice(&0x0021u16.to_le_bytes()); // date: 1980-01-01
                out.extend_from_slice(&crc.to_le_bytes());
                out.extend_from_slice(&stored.to_le_bytes());
                out.extend_from_slice(&declared.to_le_bytes());
                out.extend_from_slice(&(entry.name.len() as u16).to_le_bytes());
                out.extend_from_slice(&0u16.to_le_bytes()); // extra length
            };
            out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            fixed(&mut out);
            out.extend_from_slice(entry.name);
            out.extend_from_slice(entry.data);

            central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            let made_by: u16 = if entry.unix_mode.is_some() {
                (3 << 8) | 20
            } else {
                20
            };
            central.extend_from_slice(&made_by.to_le_bytes());
            fixed(&mut central);
            central.extend_from_slice(&0u16.to_le_bytes()); // comment length
            central.extend_from_slice(&0u16.to_le_bytes()); // disk number
            central.extend_from_slice(&0u16.to_le_bytes()); // internal attributes
            central.extend_from_slice(&(entry.unix_mode.unwrap_or(0) << 16).to_le_bytes());
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(entry.name);
        }
        let central_offset = out.len() as u32;
        out.extend_from_slice(&central);
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(central.len() as u32).to_le_bytes());
        out.extend_from_slice(&central_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    /// A well-formed payload made with the zip crate's writer (deflate).
    pub fn payload(files: &[(&str, &[u8])]) -> Vec<u8> {
        use std::io::Write as _;
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        for (name, data) in files {
            if let Some(dir) = name.strip_suffix('/') {
                writer.add_directory(dir, options).unwrap();
            } else {
                writer.start_file(*name, options).unwrap();
                writer.write_all(data).unwrap();
            }
        }
        writer.finish().unwrap().into_inner()
    }
}

#[cfg(test)]
mod tests {
    use super::testzip::{Raw, build, payload};
    use super::*;

    fn names(payload: &[u8]) -> Result<Vec<(String, bool)>, ExtractError> {
        open(payload).map(|(_, entries)| {
            entries
                .into_iter()
                .map(|e| (e.rel.to_string_lossy().replace('\\', "/"), e.is_dir))
                .collect()
        })
    }

    #[test]
    fn a_well_formed_payload_is_accepted() {
        let zip = payload(&[
            ("qubiqoin-wallet.exe", b"wallet"),
            ("lib/", b""),
            ("lib/a.dll", b"dll"),
            ("docs/licenses/MIT.txt", &[b'x'; 5000]),
        ]);
        assert_eq!(
            names(&zip).unwrap(),
            [
                ("qubiqoin-wallet.exe".to_string(), false),
                ("lib".to_string(), true),
                ("lib/a.dll".to_string(), false),
                ("docs/licenses/MIT.txt".to_string(), false),
            ]
        );
        let (mut archive, entries) = open(&zip).unwrap();
        assert_eq!(read_entry(&mut archive, &entries[0]).unwrap(), b"wallet");
        assert_eq!(
            read_entry(&mut archive, &entries[3]).unwrap(),
            vec![b'x'; 5000]
        );
        assert_eq!(
            payload_files(&zip),
            [
                PathBuf::from("qubiqoin-wallet.exe"),
                PathBuf::from("lib").join("a.dll"),
                PathBuf::from("docs").join("licenses").join("MIT.txt"),
            ]
        );
        // The hand-made zips of the other tests are readable too.
        let raw = build(&[Raw::file("a.txt", b"hello"), Raw::file("d/b.txt", b"")]);
        assert_eq!(
            names(&raw).unwrap(),
            [("a.txt".to_string(), false), ("d/b.txt".to_string(), false)]
        );
    }

    #[test]
    fn missing_or_damaged_payload() {
        assert_eq!(open(&[]).unwrap_err(), ExtractError::NoPayload);
        assert!(payload_files(&[]).is_empty());
        assert!(matches!(
            open(b"not a zip at all"),
            Err(ExtractError::NotAZip(_))
        ));
        let mut cut = payload(&[("a.txt", b"hello hello hello")]);
        cut.truncate(cut.len() - 10);
        assert!(matches!(open(&cut), Err(ExtractError::NotAZip(_))));
        // A flipped byte in the stored data: the checksum no longer matches.
        let mut flipped = build(&[Raw::file("a.txt", b"hello hello hello")]);
        let at = flipped.windows(5).position(|w| w == b"hello").unwrap();
        flipped[at] ^= 1;
        assert!(matches!(open(&flipped), Err(ExtractError::NotAZip(_))));
        assert!(payload_files(&flipped).is_empty());
    }

    #[test]
    fn entries_that_leave_the_install_folder_are_rejected() {
        for (name, reason) in [
            ("../evil.exe", "'.' or '..' path component"),
            ("..", "'.' or '..' path component"),
            ("a/../../evil.exe", "'.' or '..' path component"),
            ("a/..", "'.' or '..' path component"),
            ("a/../b", "'.' or '..' path component"),
            ("./a", "'.' or '..' path component"),
            ("a/./b", "'.' or '..' path component"),
            ("/evil.exe", "absolute path"),
            ("/etc/passwd", "absolute path"),
            ("//server/share/evil.exe", "absolute path"),
            ("C:/evil.exe", "drive letter or stream"),
            ("C:evil.exe", "drive letter or stream"),
            ("c:/Windows/System32/evil.dll", "drive letter or stream"),
            ("a.exe:stream", "drive letter or stream"),
            ("..\\evil.exe", "backslash"),
            ("a\\..\\..\\evil.exe", "backslash"),
            ("C:\\evil.exe", "backslash"),
            ("\\\\server\\share\\evil.exe", "backslash"),
            ("\\evil.exe", "backslash"),
            ("a//b", "empty path component"),
            ("a//", "empty path component"),
        ] {
            let zip = build(&[Raw::file("ok.txt", b"ok"), Raw::file(name, b"evil")]);
            assert_eq!(
                open(&zip).unwrap_err(),
                ExtractError::UnsafePath {
                    name: name.to_string(),
                    reason
                },
                "{name}"
            );
            assert!(payload_files(&zip).is_empty(), "{name}");
        }
    }

    #[test]
    fn entries_with_unusable_names_are_rejected() {
        let long = "a".repeat(MAX_NAME_LEN + 1);
        for (name, reason) in [
            (&b""[..], "empty name"),
            (b"evil\0.exe", "NUL character"),
            (b"\0", "NUL character"),
            (b"evil\n.exe", "character outside printable ASCII"),
            (b"evil\x7f.exe", "character outside printable ASCII"),
            (b"\xc3\xa9vil.exe", "character outside printable ASCII"),
            (b"\xff\xfe", "character outside printable ASCII"),
            (b"NUL", "Windows device name"),
            (b"nul.txt", "Windows device name"),
            (b"lib/CON", "Windows device name"),
            (b"lib/com1.dll", "Windows device name"),
            (b"LPT9", "Windows device name"),
            (b"aux .txt", "Windows device name"),
            (
                b"evil.",
                "component starts or ends with a space or ends with a dot",
            ),
            (
                b"evil ",
                "component starts or ends with a space or ends with a dot",
            ),
            (
                b" evil",
                "component starts or ends with a space or ends with a dot",
            ),
            (
                b"lib./a.dll",
                "component starts or ends with a space or ends with a dot",
            ),
            (b"evil?.exe", "character not allowed in a Windows file name"),
            (b"evil*.exe", "character not allowed in a Windows file name"),
            (b"a|b", "character not allowed in a Windows file name"),
            (b"a<b>", "character not allowed in a Windows file name"),
            (b"a\"b", "character not allowed in a Windows file name"),
            (long.as_bytes(), "name too long"),
        ] {
            assert_eq!(safe_relative_path(name), Err(reason), "{name:?}");
            if name.is_empty() {
                continue;
            }
            let zip = build(&[Raw {
                name,
                data: b"x",
                unix_mode: None,
                declared_size: None,
            }]);
            assert!(open(&zip).is_err(), "{name:?}");
        }
        // Ordinary names, including ones that only look suspicious.
        for name in [
            "a",
            "a.b",
            "lib/a.dll",
            "My Folder/read me.txt",
            "console.exe",
            "com.dll",
            "COM10",
            "..a",
            "a..b",
            "...a",
            "a/b/c/d/e/f",
            "nullable",
        ] {
            let (rel, is_dir) = safe_relative_path(name.as_bytes()).unwrap();
            assert!(!is_dir);
            assert_eq!(rel.to_string_lossy().replace('\\', "/"), name);
        }
        assert_eq!(
            safe_relative_path(b"lib/sub/").unwrap(),
            (PathBuf::from("lib").join("sub"), true)
        );
    }

    #[test]
    fn symbolic_links_and_special_files_are_rejected() {
        let link = |mode: u32| {
            build(&[
                Raw::file("ok.txt", b"ok"),
                Raw {
                    name: b"link",
                    data: b"C:\\Windows\\System32",
                    unix_mode: Some(mode),
                    declared_size: None,
                },
            ])
        };
        assert_eq!(
            open(&link(0o120777)).unwrap_err(),
            ExtractError::Symlink("link".to_string())
        );
        assert_eq!(
            open(&link(0o120000)).unwrap_err(),
            ExtractError::Symlink("link".to_string())
        );
        for special in [0o010644, 0o020644, 0o060644, 0o140644] {
            assert_eq!(
                open(&link(special)).unwrap_err(),
                ExtractError::SpecialFile("link".to_string()),
                "{special:o}"
            );
        }
        // A regular file and a folder made on Unix are fine.
        assert!(open(&link(0o100644)).is_ok());
        let dir = build(&[Raw {
            name: b"lib/",
            data: b"",
            unix_mode: Some(0o040755),
            declared_size: None,
        }]);
        assert_eq!(names(&dir).unwrap(), [("lib".to_string(), true)]);
        // A "folder" with content, and a folder name with a file mode.
        let fat = build(&[Raw {
            name: b"lib/",
            data: b"content",
            unix_mode: None,
            declared_size: None,
        }]);
        assert!(open(&fat).is_err());
        let confused = build(&[Raw {
            name: b"lib/",
            data: b"",
            unix_mode: Some(0o100644),
            declared_size: None,
        }]);
        assert!(open(&confused).is_err());
    }

    #[test]
    fn duplicate_and_conflicting_paths_are_rejected() {
        for entries in [
            vec![Raw::file("a.txt", b"1"), Raw::file("A.TXT", b"2")],
            vec![Raw::file("lib/a.dll", b"1"), Raw::file("LIB/A.DLL", b"2")],
            vec![Raw::file("lib", b"1"), Raw::file("lib/a.dll", b"2")],
            vec![Raw::file("lib/a.dll", b"1"), Raw::file("lib", b"2")],
            vec![Raw::file("lib/", b""), Raw::file("lib", b"2")],
            vec![Raw::file("lib", b"1"), Raw::file("lib/", b"")],
            vec![Raw::file("lib/", b""), Raw::file("LIB/", b"")],
            vec![Raw::file("a/b/c.txt", b"1"), Raw::file("a/b", b"2")],
        ] {
            let listing: Vec<_> = entries
                .iter()
                .map(|e| String::from_utf8_lossy(e.name).into_owned())
                .collect();
            assert!(
                matches!(open(&build(&entries)), Err(ExtractError::Duplicate(_))),
                "{listing:?}"
            );
        }
        // The same name twice, byte for byte.
        let twice = build(&[Raw::file("a.txt", b"1"), Raw::file("a.txt", b"2")]);
        assert!(matches!(open(&twice), Err(ExtractError::Duplicate(_))));
        // A folder entry after a file inside it is ordinary, not a conflict.
        let ordinary = build(&[
            Raw::file("lib/a.dll", b"1"),
            Raw::file("lib/", b""),
            Raw::file("lib/b.dll", b"2"),
        ]);
        assert_eq!(names(&ordinary).unwrap().len(), 3);
    }

    #[test]
    fn declared_sizes_are_enforced() {
        // The entry stores 11 bytes and declares 5.
        let short = build(&[Raw {
            name: b"a.txt",
            data: b"hello world",
            unix_mode: None,
            declared_size: Some(5),
        }]);
        assert!(open(&short).is_err());
        // The entry stores 5 bytes and declares a gigabyte.
        let long = build(&[Raw {
            name: b"a.txt",
            data: b"hello",
            unix_mode: None,
            declared_size: Some(1 << 30),
        }]);
        assert!(open(&long).is_err());
        // Three entries that each declare a gigabyte: over the total limit
        // before any of them is read.
        let entries: Vec<Raw<'_>> = ["a", "b", "c"]
            .iter()
            .map(|name| Raw {
                name: name.as_bytes(),
                data: b"",
                unix_mode: None,
                declared_size: Some(1 << 30),
            })
            .collect();
        assert_eq!(open(&build(&entries)).unwrap_err(), ExtractError::TooLarge);
    }

    #[test]
    fn too_many_entries_are_rejected() {
        let names: Vec<String> = (0..MAX_ENTRIES + 1).map(|i| format!("f{i}")).collect();
        let entries: Vec<Raw<'_>> = names.iter().map(|n| Raw::file(n, b"")).collect();
        assert_eq!(
            open(&build(&entries)).unwrap_err(),
            ExtractError::TooManyEntries
        );
    }

    #[test]
    fn destinations_stay_inside_the_install_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("install");
        std::fs::create_dir_all(dir.join("lib")).unwrap();
        assert_eq!(
            destination(&dir, Path::new("lib/a.dll")).unwrap(),
            dir.join("lib").join("a.dll")
        );
        assert_eq!(
            destination(&dir, Path::new("new/deep/file.txt")).unwrap(),
            dir.join("new").join("deep").join("file.txt")
        );
        for bad in ["", "..", "../x", "lib/../../x", "/x", "./x"] {
            assert!(destination(&dir, Path::new(bad)).is_err(), "{bad:?}");
        }
        #[cfg(windows)]
        for bad in ["C:\\x", "C:x", "\\x", "\\\\server\\share\\x"] {
            assert!(destination(&dir, Path::new(bad)).is_err(), "{bad:?}");
        }
    }

    /// A folder inside the install folder that is really a link to somewhere
    /// else must not be written through.
    #[test]
    fn links_inside_the_install_folder_are_not_followed() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("install");
        let outside = tmp.path().join("outside");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let link = dir.join("lib");
        #[cfg(windows)]
        {
            // A junction needs no privilege. cmd.exe is started from the system folder.
            let cmd = std::path::PathBuf::from(
                std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()),
            )
            .join("System32\\cmd.exe");
            let status = std::process::Command::new(cmd)
                .args(["/C", "mklink", "/J"])
                .arg(&link)
                .arg(&outside)
                .output()
                .unwrap();
            assert!(status.status.success(), "{status:?}");
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, &link).unwrap();
        assert!(link.join(".").exists(), "the link works");
        assert_eq!(
            destination(&dir, Path::new("lib/a.dll")).unwrap_err(),
            ExtractError::Link(link.clone())
        );
        assert_eq!(
            destination(&dir, Path::new("lib")).unwrap_err(),
            ExtractError::Link(link.clone())
        );
        // Other paths are unaffected.
        assert!(destination(&dir, Path::new("bin/a.exe")).is_ok());
    }
}
