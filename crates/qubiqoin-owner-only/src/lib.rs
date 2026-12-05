//! Files that only their owner can read: the wallet file and the state of
//! the wallet daemon, its authentication cookie, a recovery phrase written
//! to a file.
//!
//! [`create_new`] creates a file that does not exist yet, restricted to its
//! owner from the first instant: the restriction is part of the call that
//! creates the file, not a second step after it. [`is_owner_only`] tells
//! whether a file is restricted that way.
//!
//! * Unix: mode `0600`. A file is owner-only when no permission bit is set
//!   for the group or for others.
//! * Windows: the file is created with a security descriptor whose owner is
//!   the account of the process (the user of its access token, never a name
//!   taken from the environment) and whose access control list is protected
//!   (nothing is inherited from the folder) and has a single entry: full
//!   access for that account. A file is owner-only when its owner and its
//!   access control list are exactly that. The integrity label is not part
//!   of the access control list and does not change the answer.
//!
//! Removing what a file inherited after it was created is not enough on
//! Windows: in a folder that hands nothing down, a new file gets the default
//! access list of the creating process (SYSTEM and, for an elevated
//! process, the Administrators group) as entries of its own, and those stay.
//!
//! A file system without permissions (FAT) ignores the restriction: the file
//! is created all the same, and [`is_owner_only`] says `false` for it.

use std::fs::File;
use std::path::Path;

/// Creates `path` for writing, readable and writable by its owner only.
/// Fails (with [`std::io::ErrorKind::AlreadyExists`] for a file) if
/// anything exists at `path`.
pub fn create_new(path: &Path) -> std::io::Result<File> {
    imp::create_new(path)
}

/// Whether only the owner of the file at `path` can read it, as far as this
/// platform lets a program see it. `false` when it cannot be told.
pub fn is_owner_only(path: &Path) -> bool {
    imp::is_owner_only(path)
}

/// Who may access `path`, for error messages and test output: the mode and
/// the owner on Unix; the owner, the access control list and the integrity
/// label in SDDL on Windows.
pub fn describe(path: &Path) -> String {
    imp::describe(path)
}

#[cfg(unix)]
mod imp {
    use std::fs::File;
    use std::os::unix::fs::{MetadataExt as _, OpenOptionsExt as _, PermissionsExt as _};
    use std::path::Path;

    pub(crate) fn create_new(path: &Path) -> std::io::Result<File> {
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
    }

    pub(crate) fn is_owner_only(path: &Path) -> bool {
        std::fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o077 == 0)
    }

    pub(crate) fn describe(path: &Path) -> String {
        match std::fs::metadata(path) {
            Ok(m) => format!("mode {:o}, owner uid {}", m.mode() & 0o7777, m.uid()),
            Err(e) => format!("no metadata: {}", e.kind()),
        }
    }
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::fs::File;
    use std::io;
    use std::os::windows::ffi::OsStrExt as _;
    use std::os::windows::io::FromRawHandle as _;
    use std::path::Path;
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_SUCCESS, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE, LocalFree,
    };
    use windows_sys::Win32::Security::Authorization::{
        ConvertSecurityDescriptorToStringSecurityDescriptorW, ConvertSidToStringSidW,
        ConvertStringSecurityDescriptorToSecurityDescriptorW, GetNamedSecurityInfoW,
        SDDL_REVISION_1, SE_FILE_OBJECT,
    };
    use windows_sys::Win32::Security::{
        ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, ACL_SIZE_INFORMATION, AclSizeInformation,
        DACL_SECURITY_INFORMATION, GetAce, GetAclInformation, GetSecurityDescriptorControl,
        GetTokenInformation, INHERIT_ONLY_ACE, INHERITED_ACE, LABEL_SECURITY_INFORMATION,
        OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SE_DACL_PROTECTED,
        SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CREATE_NEW, CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_DELETE, FILE_SHARE_READ,
        FILE_SHARE_WRITE,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    /// `ACCESS_ALLOWED_ACE_TYPE`.
    const ACCESS_ALLOWED: u8 = 0;

    /// Memory the system allocated with `LocalAlloc`, released on drop.
    struct Local(*mut c_void);

    impl Drop for Local {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: the pointer was returned by a system call that
                // allocates with LocalAlloc, and it is released once, here.
                unsafe { LocalFree(self.0) };
            }
        }
    }

    /// A handle this module opened, closed on drop.
    struct Handle(HANDLE);

    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: the handle was opened by this module and is closed
            // once, here.
            unsafe { CloseHandle(self.0) };
        }
    }

    /// # Safety
    ///
    /// `p` points at a NUL-terminated UTF-16 string.
    unsafe fn wide_to_string(p: *const u16) -> String {
        let mut len = 0;
        // SAFETY: the string is NUL-terminated (the caller's promise), so
        // every index up to the NUL is inside it.
        while unsafe { *p.add(len) } != 0 {
            len += 1;
        }
        // SAFETY: the `len` units before the NUL are initialised.
        String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, len) })
    }

    /// The string form (`S-1-5-...`) of a SID.
    ///
    /// # Safety
    ///
    /// `sid` points at a valid SID.
    unsafe fn sid_string(sid: PSID) -> io::Result<String> {
        let mut text: *mut u16 = null_mut();
        // SAFETY: `sid` is valid (the caller's promise); on success `text`
        // receives a string allocated with LocalAlloc.
        if unsafe { ConvertSidToStringSidW(sid, &mut text) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let _free = Local(text.cast());
        // SAFETY: on success `text` is a NUL-terminated UTF-16 string.
        Ok(unsafe { wide_to_string(text) })
    }

    /// The SID of the account this process runs as: the user of its access
    /// token.
    pub(crate) fn current_user_sid() -> io::Result<String> {
        let mut token: HANDLE = null_mut();
        // SAFETY: the pseudo handle of the current process needs no closing;
        // `token` receives a handle that the guard below closes.
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let token = Handle(token);
        let mut len = 0u32;
        // SAFETY: an empty buffer asks for the length the answer needs.
        unsafe { GetTokenInformation(token.0, TokenUser, null_mut(), 0, &mut len) };
        if len == 0 {
            return Err(io::Error::last_os_error());
        }
        // Eight-byte units: the buffer is aligned for TOKEN_USER and for the
        // SID it points into.
        let mut buf = vec![0u64; (len as usize).div_ceil(8)];
        // SAFETY: `buf` has at least `len` writable bytes.
        if unsafe {
            GetTokenInformation(token.0, TokenUser, buf.as_mut_ptr().cast(), len, &mut len)
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: on success the buffer starts with a TOKEN_USER whose SID
        // lies inside the buffer, which lives until the end of this block.
        unsafe {
            let user = &*buf.as_ptr().cast::<TOKEN_USER>();
            sid_string(user.User.Sid)
        }
    }

    /// `path` as a NUL-terminated wide string, absolute, with the `\\?\`
    /// prefix when it is too long for the plain form.
    fn wide_path(path: &Path) -> io::Result<Vec<u16>> {
        let full = std::path::absolute(path)?;
        let mut wide: Vec<u16> = full.as_os_str().encode_wide().collect();
        if wide.contains(&0) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "path contains a NUL character",
            ));
        }
        let units = |s: &str| -> Vec<u16> { s.encode_utf16().collect() };
        if wide.len() > 247
            && !wide.starts_with(&units(r"\\?\"))
            && !wide.starts_with(&units(r"\\.\"))
        {
            wide = if wide.starts_with(&units(r"\\")) {
                [units(r"\\?\UNC\"), wide[2..].to_vec()].concat()
            } else {
                [units(r"\\?\"), wide].concat()
            };
        }
        wide.push(0);
        Ok(wide)
    }

    pub(crate) fn create_new(path: &Path) -> io::Result<File> {
        let user = current_user_sid()?;
        let sddl: Vec<u16> = format!("O:{user}D:P(A;;FA;;;{user})")
            .encode_utf16()
            .chain([0])
            .collect();
        let wide = wide_path(path)?;
        let mut descriptor: PSECURITY_DESCRIPTOR = null_mut();
        // SAFETY: `sddl` is NUL-terminated and lives across the call;
        // `descriptor` receives a descriptor allocated with LocalAlloc,
        // released by the guard below; the size output is optional.
        if unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        let descriptor = Local(descriptor);
        let attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: 0,
        };
        // SAFETY: `wide` is NUL-terminated and `attributes` points at the
        // live descriptor; both outlive the call. CREATE_NEW fails if the
        // path exists, so the descriptor is applied to a file this call
        // created. The share mode is that of `std::fs::OpenOptions`.
        let handle = unsafe {
            CreateFileW(
                wide.as_ptr(),
                GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                &attributes,
                CREATE_NEW,
                FILE_ATTRIBUTE_NORMAL,
                null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `handle` is a valid file handle that this function owns
        // and hands to exactly one `File`.
        Ok(unsafe { File::from_raw_handle(handle) })
    }

    /// The security descriptor of `path` with the parts in `what`. `owner`
    /// and `dacl` point into it (null if not asked for or not present).
    struct Descriptor {
        sd: Local,
        owner: PSID,
        dacl: *mut ACL,
    }

    fn descriptor(path: &Path, what: u32) -> io::Result<Descriptor> {
        let wide = wide_path(path)?;
        let mut owner: PSID = null_mut();
        let mut dacl: *mut ACL = null_mut();
        let mut sd: PSECURITY_DESCRIPTOR = null_mut();
        // SAFETY: `wide` is NUL-terminated and lives across the call; the
        // outputs are valid places; the descriptor is allocated with
        // LocalAlloc and released by the guard of the result.
        let e = unsafe {
            GetNamedSecurityInfoW(
                wide.as_ptr(),
                SE_FILE_OBJECT,
                what,
                &mut owner,
                null_mut(),
                &mut dacl,
                null_mut(),
                &mut sd,
            )
        };
        if e != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(e as i32));
        }
        Ok(Descriptor {
            sd: Local(sd),
            owner,
            dacl,
        })
    }

    fn owner_only(path: &Path) -> io::Result<bool> {
        let user = current_user_sid()?;
        let d = descriptor(path, OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION)?;
        // No access control list at all (a null DACL) lets everybody in.
        if d.owner.is_null() || d.dacl.is_null() {
            return Ok(false);
        }
        let (mut control, mut revision) = (0u16, 0u32);
        // SAFETY: `d.sd` is the live descriptor returned above.
        if unsafe { GetSecurityDescriptorControl(d.sd.0, &mut control, &mut revision) } == 0 {
            return Err(io::Error::last_os_error());
        }
        if control & SE_DACL_PROTECTED == 0 {
            return Ok(false);
        }
        let mut info = ACL_SIZE_INFORMATION {
            AceCount: 0,
            AclBytesInUse: 0,
            AclBytesFree: 0,
        };
        // SAFETY: `d.dacl` points into the live descriptor; `info` is a
        // writable ACL_SIZE_INFORMATION of the size passed.
        if unsafe {
            GetAclInformation(
                d.dacl,
                (&raw mut info).cast(),
                size_of::<ACL_SIZE_INFORMATION>() as u32,
                AclSizeInformation,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        if info.AceCount != 1 {
            return Ok(false);
        }
        let mut ace: *mut c_void = null_mut();
        // SAFETY: the list has one entry, index 0; `ace` receives a pointer
        // into the list.
        if unsafe { GetAce(d.dacl, 0, &mut ace) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: every entry starts with an ACE_HEADER.
        let header = unsafe { &*ace.cast::<ACE_HEADER>() };
        if header.AceType != ACCESS_ALLOWED
            || u32::from(header.AceFlags) & (INHERITED_ACE | INHERIT_ONLY_ACE) != 0
        {
            return Ok(false);
        }
        // SAFETY: an access-allowed entry is an ACCESS_ALLOWED_ACE whose SID
        // starts at `SidStart`; it and the owner lie in the live descriptor.
        let (entry, owner) = unsafe {
            let sid = (&raw mut (*ace.cast::<ACCESS_ALLOWED_ACE>()).SidStart).cast();
            (sid_string(sid)?, sid_string(d.owner)?)
        };
        Ok(entry == user && owner == user)
    }

    pub(crate) fn is_owner_only(path: &Path) -> bool {
        owner_only(path).unwrap_or(false)
    }

    pub(crate) fn describe(path: &Path) -> String {
        let what =
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION | LABEL_SECURITY_INFORMATION;
        let d = match descriptor(path, what) {
            Ok(d) => d,
            Err(e) => return format!("no security descriptor: {e}"),
        };
        let mut text: *mut u16 = null_mut();
        // SAFETY: `d.sd` is the live descriptor; on success `text` receives
        // a string allocated with LocalAlloc, released by the guard below.
        if unsafe {
            ConvertSecurityDescriptorToStringSecurityDescriptorW(
                d.sd.0,
                SDDL_REVISION_1,
                what,
                &mut text,
                null_mut(),
            )
        } == 0
        {
            return format!("no SDDL: {}", io::Error::last_os_error());
        }
        let _free = Local(text.cast());
        let user = current_user_sid().unwrap_or_else(|e| format!("unknown ({e})"));
        // SAFETY: on success `text` is a NUL-terminated UTF-16 string.
        format!("{} (this process: {user})", unsafe { wide_to_string(text) })
    }
}

#[cfg(not(any(unix, windows)))]
mod imp {
    use std::fs::File;
    use std::path::Path;

    pub(crate) fn create_new(path: &Path) -> std::io::Result<File> {
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
    }

    pub(crate) fn is_owner_only(_path: &Path) -> bool {
        false
    }

    pub(crate) fn describe(_path: &Path) -> String {
        "this platform has no known file permissions".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    #[test]
    fn a_new_file_is_owner_only_and_nothing_is_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("secret.txt");
        let mut file = create_new(&path).unwrap();
        file.write_all(b"TEST content, not a secret").unwrap();
        file.sync_all().unwrap();
        drop(file);
        assert_eq!(std::fs::read(&path).unwrap(), b"TEST content, not a secret");
        assert!(is_owner_only(&path), "{}", describe(&path));
        let again = create_new(&path).unwrap_err();
        assert_eq!(again.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(&path).unwrap(), b"TEST content, not a secret");
        // A directory in the way, a missing parent.
        assert!(create_new(dir.path()).is_err());
        assert!(create_new(&dir.path().join("missing").join("x")).is_err());
        assert!(!is_owner_only(&dir.path().join("missing")));
    }

    #[test]
    fn an_ordinary_file_is_not_owner_only() {
        let dir = tempfile::tempdir().unwrap();
        let plain = dir.path().join("plain.txt");
        std::fs::write(&plain, b"x").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&plain, std::fs::Permissions::from_mode(0o644)).unwrap();
        }
        assert!(!is_owner_only(&plain), "{}", describe(&plain));
    }

    #[cfg(unix)]
    #[test]
    fn the_mode_is_0600() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("secret.txt");
        drop(create_new(&path).unwrap());
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();
        assert!(!is_owner_only(&path));
    }

    #[cfg(windows)]
    fn icacls(args: &[&str]) {
        let out = std::process::Command::new("icacls")
            .args(args)
            .stdin(std::process::Stdio::null())
            .output()
            .expect("icacls");
        assert!(out.status.success(), "icacls {args:?}: {out:?}");
    }

    /// A folder that hands nothing down to new files (an access list without
    /// inheritable entries): a file created there the ordinary way gets the
    /// default access list of this process as entries of its own, which is
    /// what a restriction after the creation failed to remove on the CI
    /// runner. A file made by [`create_new`] there is owner-only.
    #[cfg(windows)]
    #[test]
    fn a_folder_that_hands_nothing_down_does_not_matter() {
        let dir = tempfile::tempdir().unwrap();
        let bare = dir.path().join("bare");
        std::fs::create_dir(&bare).unwrap();
        let me = imp::current_user_sid().unwrap();
        let bare_text = bare.to_string_lossy().into_owned();
        icacls(&[
            &bare_text,
            "/inheritance:r",
            "/grant:r",
            &format!("*{me}:(F)"),
        ]);
        let plain = bare.join("plain.txt");
        std::fs::write(&plain, b"x").unwrap();
        assert!(!is_owner_only(&plain), "{}", describe(&plain));
        let secret = bare.join("secret.txt");
        drop(create_new(&secret).unwrap());
        assert!(is_owner_only(&secret), "{}", describe(&secret));
    }

    /// The verdict follows the access control list alone: an integrity
    /// label does not change it; another account's entry, or entries
    /// inherited again, do.
    #[cfg(windows)]
    #[test]
    fn only_the_access_control_list_decides() {
        let dir = tempfile::tempdir().unwrap();
        let labelled = dir.path().join("labelled.txt");
        drop(create_new(&labelled).unwrap());
        icacls(&[&labelled.to_string_lossy(), "/setintegritylevel", "low"]);
        assert!(
            describe(&labelled).contains("S:"),
            "{}",
            describe(&labelled)
        );
        assert!(is_owner_only(&labelled), "{}", describe(&labelled));

        let shared = dir.path().join("shared.txt");
        drop(create_new(&shared).unwrap());
        // Read access for the built-in group Users.
        icacls(&[&shared.to_string_lossy(), "/grant", "*S-1-5-32-545:(R)"]);
        assert!(!is_owner_only(&shared), "{}", describe(&shared));

        let inheriting = dir.path().join("inheriting.txt");
        drop(create_new(&inheriting).unwrap());
        icacls(&[&inheriting.to_string_lossy(), "/inheritance:e"]);
        assert!(!is_owner_only(&inheriting), "{}", describe(&inheriting));
    }
}
