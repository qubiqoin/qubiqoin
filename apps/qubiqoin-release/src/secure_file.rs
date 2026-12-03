// Derived from Genoryn Krypton (apps/krypton-release/src/main.rs, `keygen`); see NOTICE.

//! Creating the secret key file.
//!
//! The file is created here and now, never over something that is already
//! there, and with permissions that let only its owner in from the first
//! instant: the restriction is part of the creation call, not a second step
//! after it. Upstream audit finding R-4 (the key file was readable by other
//! users on Unix) is why; upstream fixed Unix only, this also covers Windows.

use std::fs::File;
use std::path::Path;

/// Creates `path` for writing, readable and writable by its owner only.
/// Fails if anything exists at `path`.
#[cfg(unix)]
pub fn create_private(path: &Path) -> std::io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt as _;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
}

/// The security descriptor of the secret key file on Windows, in SDDL: a
/// protected access list (`D:P`, nothing is inherited from the folder) with a
/// single entry that allows full access (`FA`) to the owner of the file
/// (`OW`, the well-known "owner rights" identity S-1-3-4).
#[cfg(windows)]
pub const PRIVATE_FILE_SDDL: &str = "D:P(A;;FA;;;OW)";

/// Creates `path` for writing with an access list that names its owner only.
/// Fails if anything exists at `path`.
#[cfg(windows)]
pub fn create_private(path: &Path) -> std::io::Result<File> {
    use std::os::windows::ffi::OsStrExt as _;
    use std::os::windows::io::FromRawHandle as _;
    use windows_sys::Win32::Foundation::{GENERIC_WRITE, INVALID_HANDLE_VALUE, LocalFree};
    use windows_sys::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    use windows_sys::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
    use windows_sys::Win32::Storage::FileSystem::{CREATE_NEW, CreateFileW, FILE_ATTRIBUTE_NORMAL};

    let wide_path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    if wide_path[..wide_path.len() - 1].contains(&0) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "path contains a NUL character",
        ));
    }
    let sddl: Vec<u16> = PRIVATE_FILE_SDDL.encode_utf16().chain([0]).collect();

    let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    // SAFETY: `sddl` is a NUL-terminated UTF-16 string that lives across the
    // call; `descriptor` is a valid place for the returned pointer; the size
    // output is optional and null. On success the system allocates the
    // descriptor, and it is released with LocalFree below.
    let converted = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            std::ptr::null_mut(),
        )
    };
    if converted == 0 {
        return Err(std::io::Error::last_os_error());
    }
    let attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor,
        bInheritHandle: 0,
    };
    // SAFETY: `wide_path` is NUL-terminated and lives across the call;
    // `attributes` points at the descriptor allocated above, which is still
    // alive. CREATE_NEW makes the call fail if the path exists, so the access
    // list is applied to a file this call created. Share mode 0: nobody else
    // can open the file while the key is being written.
    let handle = unsafe {
        CreateFileW(
            wide_path.as_ptr(),
            GENERIC_WRITE,
            0,
            &attributes,
            CREATE_NEW,
            FILE_ATTRIBUTE_NORMAL,
            std::ptr::null_mut(),
        )
    };
    let error = std::io::Error::last_os_error();
    // SAFETY: `descriptor` was allocated by the conversion call above and is
    // not used after this line.
    unsafe {
        LocalFree(descriptor);
    }
    if handle == INVALID_HANDLE_VALUE {
        return Err(error);
    }
    // SAFETY: `handle` is a valid file handle that this function owns and
    // hands to exactly one `File`.
    Ok(unsafe { File::from_raw_handle(handle) })
}

#[cfg(not(any(unix, windows)))]
pub fn create_private(path: &Path) -> std::io::Result<File> {
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    #[test]
    fn creates_a_new_file_and_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("release.secret");
        let mut file = create_private(&path).unwrap();
        file.write_all(b"first").unwrap();
        drop(file);
        // The owner can read it back.
        assert_eq!(std::fs::read(&path).unwrap(), b"first");
        let again = create_private(&path).unwrap_err();
        assert_eq!(again.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(&path).unwrap(), b"first");
        // A directory in the way is refused as well.
        assert!(create_private(dir.path()).is_err());
        assert!(create_private(&dir.path().join("missing").join("x")).is_err());
    }

    /// Regression test for upstream audit finding R-4, on Windows: the access
    /// list of the new file is read back through PowerShell (started from the
    /// system folder) and must be exactly "protected, owner only".
    #[cfg(windows)]
    #[test]
    fn the_file_is_owner_only() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("release.secret");
        drop(create_private(&path).unwrap());
        let powershell = std::path::PathBuf::from(
            std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()),
        )
        .join("System32\\WindowsPowerShell\\v1.0\\powershell.exe");
        let script = format!(
            "(Get-Acl -LiteralPath '{}').Sddl",
            path.display().to_string().replace('\'', "''")
        );
        let output = std::process::Command::new(powershell)
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .output()
            .unwrap();
        let sddl = String::from_utf8_lossy(&output.stdout).trim().to_string();
        assert!(output.status.success(), "{output:?}");
        // "O:<owner>G:<group>D:P(A;;FA;;;OW)": one entry, nothing inherited.
        let dacl = sddl
            .split("D:")
            .nth(1)
            .unwrap_or_else(|| panic!("no DACL in {sddl:?}"));
        assert_eq!(format!("D:{dacl}"), PRIVATE_FILE_SDDL, "{sddl}");
    }

    #[cfg(unix)]
    #[test]
    fn the_file_is_owner_only() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("release.secret");
        drop(create_private(&path).unwrap());
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
