// Derived from Genoryn Krypton (apps/krypton-setup/src/install.rs and main.rs, the Windows-specific parts); see NOTICE.

//! The real machine: registry, shortcuts, processes.
//!
//! Upstream audit finding R-2: the installer once started `powershell` and
//! `cmd` by name, and Windows looks for a program named that way in the
//! installer's own folder first (often Downloads). Every program this file
//! starts is named by its full path inside the Windows system folder.
//!
//! DLLs are loaded from the system folder only, in two steps (audit finding
//! QBQ-S-6). The DLLs the program itself imports are loaded by Windows
//! before any of its code runs, so the rule for them is in the program
//! file: `build.rs` links with `/DEPENDENTLOADFLAG:0x800`
//! (`LOAD_LIBRARY_SEARCH_SYSTEM32`), which the loader applies to every
//! import. [`system_dlls_only`] then sets the same rule for everything that
//! is loaded while the program runs.

use crate::install::{self, PRODUCT_NAME, System, UninstallEntry};
use anyhow::Result;
use std::os::windows::process::CommandExt as _;
use std::path::{Path, PathBuf};

const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\QUBIQOINWallet";
/// `CREATE_NO_WINDOW`: helper programs do not flash a console.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn SetDefaultDllDirectories(flags: u32) -> i32;
    fn GetSystemDirectoryW(buffer: *mut u16, size: u32) -> u32;
    fn AttachConsole(process_id: u32) -> i32;
}

/// DLLs that are loaded from now on come from the system folder only, not
/// from the folder the installer runs in (usually Downloads, where a planted
/// one could sit). The DLLs in the program's import table were loaded before
/// this call; for those the same rule is linked into the program file (see
/// the module text).
pub fn system_dlls_only() {
    const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x0000_0800;
    // SAFETY: a plain Win32 call with a constant flag; it only changes the
    // DLL search order of this process.
    unsafe {
        SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32);
    }
}

/// Lets `--silent` and `--help` write to the console the installer was
/// started from. A windowed program has no console of its own.
pub fn attach_parent_console() {
    const ATTACH_PARENT_PROCESS: u32 = 0xffff_ffff;
    // SAFETY: a plain Win32 call with a constant argument. It fails harmlessly
    // when there is no parent console or one is already attached.
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

/// The Windows system folder (`C:\Windows\System32`), asked from Windows
/// itself and not taken from an environment variable.
pub fn system_dir() -> PathBuf {
    use std::os::windows::ffi::OsStringExt as _;
    let mut buffer = [0u16; 512];
    // SAFETY: `buffer` is a valid, writable array of `buffer.len()` UTF-16
    // units, and its length is passed as the size. The call writes at most
    // that many units and returns how many it wrote (without the NUL), or 0
    // on failure, or a larger number if the buffer was too small.
    let written = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    if written > 0 && written < buffer.len() {
        let dir = PathBuf::from(std::ffi::OsString::from_wide(&buffer[..written]));
        if dir.is_absolute() {
            return dir;
        }
    }
    PathBuf::from(r"C:\Windows\System32")
}

/// A program of Windows itself, by full path. A `powershell.exe` or `cmd.exe`
/// next to the installer, or earlier in `PATH`, is never the one that runs.
pub fn system_tool(rel: &str) -> PathBuf {
    system_dir().join(rel)
}

/// Program and arguments that stop our programs started from `dir`.
pub fn stop_command(dir: &Path) -> (PathBuf, Vec<String>) {
    (
        system_tool(r"WindowsPowerShell\v1.0\powershell.exe"),
        vec![
            "-NoProfile".to_string(),
            "-NonInteractive".to_string(),
            "-Command".to_string(),
            install::stop_script(dir),
        ],
    )
}

/// Program and raw command line that remove the uninstaller, then the folder
/// if it is empty, after this process has exited. `None` when the folder name
/// cannot be passed to `cmd` safely.
pub fn removal_command(dir: &Path) -> Option<(PathBuf, String)> {
    let script = install::removal_script(dir, &system_dir())?;
    // /D: no AutoRun commands from the registry. /S /C "...": the text
    // between the outer quotes is the command line, exactly as written.
    Some((system_tool("cmd.exe"), format!("/D /S /C \"{script}\"")))
}

/// The access list [`WindowsSystem::protect_dir`] gives the install folder,
/// as arguments of `icacls`: nothing inherited from the folder above, and
/// full access, inherited by everything inside, for three identities only:
/// the owner of the folder (`S-1-3-4`, "owner rights": the account that
/// installs), the system (`S-1-5-18`) and administrators (`S-1-5-32-544`).
pub const PRIVATE_DIR_GRANTS: [&str; 3] = [
    "*S-1-3-4:(OI)(CI)F",
    "*S-1-5-18:(OI)(CI)F",
    "*S-1-5-32-544:(OI)(CI)F",
];

/// Program and arguments that restrict `dir` to the installing account.
pub fn protect_command(dir: &Path) -> (PathBuf, Vec<std::ffi::OsString>) {
    let mut args: Vec<std::ffi::OsString> = vec![dir.as_os_str().to_os_string()];
    args.push("/inheritance:r".into());
    args.push("/grant:r".into());
    args.extend(PRIVATE_DIR_GRANTS.iter().map(std::ffi::OsString::from));
    // /Q: no success messages. The folder is given as one argument, never
    // as part of a command line that something could interpret.
    args.push("/Q".into());
    (system_tool("icacls.exe"), args)
}

/// Expands `%NAME%` references the way Explorer does for shell folders.
fn expand_env(raw: &str) -> String {
    let mut out = String::new();
    let mut rest = raw;
    while let Some(start) = rest.find('%') {
        let Some(len) = rest[start + 1..].find('%') else {
            break;
        };
        out.push_str(&rest[..start]);
        let var = &rest[start + 1..start + 1 + len];
        match std::env::var(var) {
            Ok(v) => out.push_str(&v),
            Err(_) => out.push_str(&rest[start..start + len + 2]),
        }
        rest = &rest[start + len + 2..];
    }
    out.push_str(rest);
    out
}

/// Resolves a per-user shell folder the way Explorer does, so redirected
/// folders (OneDrive Desktop, roaming profiles) get the shortcut the user
/// actually sees.
fn shell_folder(name: &str) -> Option<PathBuf> {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders")
        .ok()?;
    let raw: String = key.get_value(name).ok()?;
    let p = PathBuf::from(expand_env(&raw));
    (p.is_absolute() && p.is_dir()).then_some(p)
}

fn env_dir(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

/// `%LOCALAPPDATA%`, where the default install folder lives.
pub fn local_app_data() -> Option<PathBuf> {
    shell_folder("Local AppData").or_else(|| env_dir("LOCALAPPDATA"))
}

/// The machine this installer runs on.
pub struct WindowsSystem;

impl System for WindowsSystem {
    /// A program folder that other accounts of the computer can write to
    /// lets them replace the wallet a user starts. The default folder is in
    /// the user's profile and is private already; a folder the user chose
    /// (another drive, a shared folder) often is not, because it inherits
    /// what the folder above it allows. So the install folder gets an access
    /// list of its own.
    fn protect_dir(&self, dir: &Path) -> Result<()> {
        let (program, args) = protect_command(dir);
        let output = std::process::Command::new(&program)
            .args(args)
            .current_dir(system_dir())
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| anyhow::anyhow!("{}: {e}", program.display()))?;
        if !output.status.success() {
            anyhow::bail!(
                "icacls ended with {}: {}",
                output.status,
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        Ok(())
    }

    fn desktop_dir(&self) -> Option<PathBuf> {
        shell_folder("Desktop").or_else(|| self.legacy_desktop_dir())
    }

    fn legacy_desktop_dir(&self) -> Option<PathBuf> {
        env_dir("USERPROFILE").map(|p| p.join("Desktop"))
    }

    fn programs_dir(&self) -> Option<PathBuf> {
        shell_folder("Programs").or_else(|| {
            env_dir("APPDATA").map(|p| p.join(r"Microsoft\Windows\Start Menu\Programs"))
        })
    }

    fn data_dir(&self) -> Option<PathBuf> {
        shell_folder("AppData")
            .or_else(|| env_dir("APPDATA"))
            .map(|p| p.join(install::DATA_FOLDER))
    }

    fn current_exe(&self) -> Result<PathBuf> {
        Ok(std::env::current_exe()?)
    }

    fn stop_running(&self, dir: &Path) {
        let (program, args) = stop_command(dir);
        let _ = std::process::Command::new(program)
            .args(args)
            .current_dir(system_dir())
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        std::thread::sleep(std::time::Duration::from_millis(600));
    }

    fn create_shortcut(
        &self,
        target: &Path,
        icon: &Path,
        working_dir: &Path,
        link: &Path,
    ) -> Result<()> {
        let mut sl = mslnk::ShellLink::new(target).map_err(|e| anyhow::anyhow!("shortcut: {e}"))?;
        sl.set_icon_location(Some(icon.to_string_lossy().into_owned()));
        sl.set_working_dir(Some(working_dir.to_string_lossy().into_owned()));
        sl.set_name(Some(PRODUCT_NAME.to_string()));
        sl.create_lnk(link)
            .map_err(|e| anyhow::anyhow!("shortcut: {e}"))?;
        Ok(())
    }

    fn register(&self, entry: &UninstallEntry) -> Result<()> {
        use winreg::RegKey;
        use winreg::enums::HKEY_CURRENT_USER;
        let (k, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(UNINSTALL_KEY)?;
        k.set_value("DisplayName", &entry.display_name)?;
        k.set_value("DisplayVersion", &entry.display_version)?;
        k.set_value("Publisher", &entry.publisher)?;
        k.set_value(
            "DisplayIcon",
            &entry.display_icon.to_string_lossy().as_ref(),
        )?;
        k.set_value(
            "InstallLocation",
            &entry.install_location.to_string_lossy().as_ref(),
        )?;
        k.set_value("UninstallString", &entry.uninstall_string)?;
        k.set_value("QuietUninstallString", &entry.quiet_uninstall_string)?;
        k.set_value("URLInfoAbout", &entry.url)?;
        k.set_value("EstimatedSize", &entry.estimated_size_kb)?;
        k.set_value("NoModify", &1u32)?;
        k.set_value("NoRepair", &1u32)?;
        Ok(())
    }

    fn unregister(&self) {
        use winreg::RegKey;
        use winreg::enums::HKEY_CURRENT_USER;
        let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(UNINSTALL_KEY);
    }

    fn remove_uninstaller_later(&self, dir: &Path) {
        let Some((program, command_line)) = removal_command(dir) else {
            return;
        };
        // Started in the system folder: a process whose current directory is
        // the install folder would keep that folder from being removed.
        let _ = std::process::Command::new(program)
            .raw_arg(command_line)
            .current_dir(system_dir())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Regression test for upstream audit finding R-2: every helper program is
    /// named by its full path in the Windows system folder.
    #[test]
    fn helper_programs_are_started_from_the_system_folder_by_full_path() {
        let system = system_dir();
        assert!(system.is_absolute());
        assert!(system.is_dir());
        assert!(
            system
                .file_name()
                .unwrap()
                .to_string_lossy()
                .eq_ignore_ascii_case("System32"),
            "{}",
            system.display()
        );
        let dir = Path::new(r"C:\Users\someone\AppData\Local\Programs\QUBIQOIN");

        let (powershell, args) = stop_command(dir);
        assert!(powershell.is_absolute(), "never started by bare name");
        assert!(powershell.starts_with(&system));
        assert!(powershell.is_file(), "{}", powershell.display());
        assert_eq!(powershell.file_name().unwrap(), "powershell.exe");
        assert_eq!(args[..3], ["-NoProfile", "-NonInteractive", "-Command"]);
        assert_eq!(args[3], install::stop_script(dir));

        let (cmd, line) = removal_command(dir).unwrap();
        assert!(cmd.is_absolute(), "never started by bare name");
        assert!(cmd.starts_with(&system));
        assert!(cmd.is_file(), "{}", cmd.display());
        assert_eq!(cmd.file_name().unwrap(), "cmd.exe");
        assert!(line.starts_with("/D /S /C \""), "{line}");
        // Inside the script the delay program is a full path as well.
        let ping = system.join("PING.EXE");
        assert!(ping.is_file(), "{}", ping.display());
        assert!(
            line.contains(&format!("\"{}\" 127.0.0.1", ping.display())),
            "{line}"
        );
        assert!(!line.to_ascii_lowercase().contains(" ping "), "{line}");
        // A folder cmd would misread gets no command at all.
        assert!(removal_command(Path::new(r"C:\a & b")).is_none());

        // A fake cmd.exe in the current folder or first in PATH changes nothing:
        // the path that would be started is still the system one.
        assert_eq!(system_tool("cmd.exe"), system.join("cmd.exe"));
        assert_ne!(system_tool("cmd.exe"), PathBuf::from("cmd.exe"));
    }

    /// The install folder is restricted to the installing account, the
    /// system and administrators, whatever the folder above it allows; what
    /// is created in it afterwards inherits that. Run against a temporary
    /// folder; the access list is read back through PowerShell.
    #[test]
    fn the_install_folder_gets_an_access_list_of_its_own() {
        let tmp = tempfile::tempdir().unwrap();
        // A folder name with a space and a quote character in it.
        let dir = tmp.path().join("Program Files of O'Brien");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("before.txt"), b"x").unwrap();
        let (program, args) = protect_command(&dir);
        assert_eq!(program, system_dir().join("icacls.exe"));
        assert!(program.is_file(), "{}", program.display());
        assert_eq!(args[0], dir.as_os_str());
        WindowsSystem.protect_dir(&dir).unwrap();
        std::fs::write(dir.join("after.txt"), b"x").unwrap();
        std::fs::create_dir(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub").join("deep.txt"), b"x").unwrap();

        let sddl = |path: &Path| {
            let script = format!(
                "(Get-Acl -LiteralPath '{}').Sddl",
                path.display().to_string().replace('\'', "''")
            );
            let output =
                std::process::Command::new(system_tool(r"WindowsPowerShell\v1.0\powershell.exe"))
                    .args(["-NoProfile", "-NonInteractive", "-Command", &script])
                    .output()
                    .unwrap();
            assert!(output.status.success(), "{output:?}");
            String::from_utf8_lossy(&output.stdout).trim().to_string()
        };
        let folder = sddl(&dir);
        let dacl = folder.split("D:").nth(1).expect("an access list");
        // Protected (nothing inherited), three entries, each full access
        // that objects and containers inside inherit.
        assert!(dacl.starts_with("PAI") || dacl.starts_with('P'), "{folder}");
        assert_eq!(dacl.matches("(A;").count(), 3, "{folder}");
        for who in ["OW", "SY", "BA"] {
            assert!(
                dacl.contains(&format!("(A;OICI;FA;;;{who})")),
                "{who}: {folder}"
            );
        }
        // Nobody else: not Users, not Authenticated Users, not Everyone.
        for other in [";;;BU)", ";;;AU)", ";;;WD)"] {
            assert!(!dacl.contains(other), "{other}: {folder}");
        }
        // Files and folders inside, old and new, have exactly the same three
        // entries, inherited.
        for inside in ["before.txt", "after.txt", "sub", "sub\\deep.txt"] {
            let inner = sddl(&dir.join(inside));
            let dacl = inner.split("D:").nth(1).expect("an access list");
            assert_eq!(dacl.matches("(A;").count(), 3, "{inside}: {inner}");
            for who in ["OW", "SY", "BA"] {
                assert!(
                    dacl.contains(&format!(";;;{who})")),
                    "{inside} {who}: {inner}"
                );
            }
            assert!(dacl.contains("ID;"), "{inside}: inherited, {inner}");
        }
        // The owner can still read and write there.
        assert_eq!(std::fs::read(dir.join("before.txt")).unwrap(), b"x");
        std::fs::remove_file(dir.join("after.txt")).unwrap();
        // A folder that does not exist: an error, not a panic.
        assert!(
            WindowsSystem
                .protect_dir(&tmp.path().join("missing"))
                .is_err()
        );
    }

    #[test]
    fn shell_folder_variables_are_expanded() {
        // Set by Windows for every process.
        let root = std::env::var("SystemRoot").unwrap();
        assert_eq!(expand_env(r"%SystemRoot%\x"), format!(r"{root}\x"));
        assert_eq!(expand_env(r"C:\plain"), r"C:\plain");
        assert_eq!(
            expand_env(r"%QUBIQOIN_SETUP_NO_SUCH_VARIABLE%\x"),
            r"%QUBIQOIN_SETUP_NO_SUCH_VARIABLE%\x"
        );
        assert_eq!(expand_env("50% done"), "50% done");
    }

    #[test]
    fn the_data_folder_is_under_roaming_appdata_and_is_not_the_install_folder() {
        let sys = WindowsSystem;
        let data = sys.data_dir().expect("APPDATA");
        assert_eq!(data.file_name().unwrap(), install::DATA_FOLDER);
        let default = install::default_dir(local_app_data());
        assert!(
            default.ends_with(r"Programs\QUBIQOIN"),
            "{}",
            default.display()
        );
        // The default install folder is acceptable; the data folder is not.
        assert!(install::check_not_data_dir(&default, Some(&data)).is_ok());
        assert!(install::check_not_data_dir(&data, Some(&data)).is_err());
    }
}
