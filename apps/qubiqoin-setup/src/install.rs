// Derived from Genoryn Krypton (apps/krypton-setup/src/install.rs); see NOTICE.

//! Per-user installation (no administrator rights): files, shortcuts, the
//! uninstaller entry, and their removal.
//!
//! Everything that touches the machine outside the install folder (the
//! registry, shortcuts, other processes) goes through the [`System`] trait, so
//! the logic here runs unchanged against a temporary folder in the tests.
//!
//! Two upstream audit findings shape this file:
//!
//! * R-1: uninstalling once deleted everything in the chosen folder. Now an
//!   install goes into a folder of its own, every installed file is listed in
//!   [`FILE_LIST`], and uninstalling removes exactly the listed files, then
//!   the folder only if nothing else is left in it.
//! * The wallet's data folder (`%APPDATA%\QUBIQOIN`: wallets, chain data) is
//!   never written to and never removed. Installing into it, above it or
//!   below it is refused.

use crate::extract::{self, ExtractError};
use anyhow::{Context, Result, bail};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

/// Name shown to the user, of the shortcuts and of the uninstall entry.
pub const PRODUCT_NAME: &str = "QUBIQOIN Wallet";
/// Folder under `%LOCALAPPDATA%\Programs` the wallet is installed into by default.
pub const INSTALL_FOLDER: &str = "QUBIQOIN";
/// Folder under `%APPDATA%` that holds wallets and chain data. Never touched.
pub const DATA_FOLDER: &str = "QUBIQOIN";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const PUBLISHER: &str = "QUBIQOIN contributors";
pub const HOMEPAGE: &str = "https://qubiqoin.com";
/// The program the shortcuts start.
pub const WALLET_EXE: &str = "qubiqoin-wallet.exe";
/// Programs that are stopped before their files are replaced or removed.
pub const PROCESS_NAMES: [&str; 5] = [
    "qubiqoin-wallet",
    "qubiqoind",
    "qubiqoin-miner",
    "qubiqoin-walletd",
    "qubiqoin-wallet-cli",
];
pub const UNINSTALLER: &str = "Uninstall QUBIQOIN Wallet.exe";
/// Icon file written next to the programs when the installer carries one.
pub const ICON_FILE: &str = "qubiqoin.ico";
/// Every file an install put into the folder (one relative path per line):
/// uninstalling removes these and nothing else.
pub const FILE_LIST: &str = "installed-files.txt";

#[derive(Clone, Debug)]
pub struct Options {
    pub dir: PathBuf,
    pub desktop: bool,
    pub start_menu: bool,
}

/// Shared progress for the UI: permille done and the current step text.
#[derive(Default)]
pub struct Progress {
    pub permille: AtomicU32,
    step: Mutex<String>,
}

impl Progress {
    pub fn set_step(&self, text: &str) {
        *self.step.lock().unwrap_or_else(|e| e.into_inner()) = text.to_string();
    }

    pub fn step(&self) -> String {
        self.step.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn at(&self, permille: u32, step: &str) {
        self.permille.store(permille, Ordering::Relaxed);
        self.set_step(step);
    }
}

/// What Windows shows in "Installed apps" for this program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UninstallEntry {
    pub display_name: String,
    pub display_version: String,
    pub publisher: String,
    pub display_icon: PathBuf,
    pub install_location: PathBuf,
    pub uninstall_string: String,
    pub quiet_uninstall_string: String,
    pub url: String,
    pub estimated_size_kb: u32,
}

/// The machine outside the install folder.
pub trait System {
    /// The user's Desktop folder, if there is one.
    fn desktop_dir(&self) -> Option<PathBuf>;
    /// The unredirected Desktop location; a stale shortcut there is removed.
    fn legacy_desktop_dir(&self) -> Option<PathBuf>;
    /// The Start Menu "Programs" folder.
    fn programs_dir(&self) -> Option<PathBuf>;
    /// The wallet's data folder (`%APPDATA%\QUBIQOIN`).
    fn data_dir(&self) -> Option<PathBuf>;
    /// The running installer, which becomes the uninstaller.
    fn current_exe(&self) -> Result<PathBuf>;
    /// Stops wallet, node and miner processes started from `dir`.
    fn stop_running(&self, dir: &Path);
    fn create_shortcut(
        &self,
        target: &Path,
        icon: &Path,
        working_dir: &Path,
        link: &Path,
    ) -> Result<()>;
    fn register(&self, entry: &UninstallEntry) -> Result<()>;
    fn unregister(&self);
    /// After this process exits: delete the uninstaller in `dir`, then `dir`
    /// itself if it is empty.
    fn remove_uninstaller_later(&self, dir: &Path);
}

pub fn default_dir(local_app_data: Option<PathBuf>) -> PathBuf {
    local_app_data
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Programs")
        .join(INSTALL_FOLDER)
}

/// Whether `dir` holds an install of ours (or a copy of the app).
pub fn is_ours(dir: &Path) -> bool {
    dir.join(FILE_LIST).is_file()
        || dir.join(UNINSTALLER).is_file()
        || dir.join(WALLET_EXE).is_file()
}

/// The folder an install goes into: the chosen one when it is ours or empty,
/// otherwise a "QUBIQOIN Wallet" folder inside it, so a drive, the profile or
/// any folder with other files in it is never treated as the app's own.
pub fn install_dir(chosen: &Path) -> PathBuf {
    let empty = std::fs::read_dir(chosen).map_or(true, |mut rd| rd.next().is_none());
    if chosen.parent().is_some() && (is_ours(chosen) || empty) {
        chosen.to_path_buf()
    } else {
        chosen.join(PRODUCT_NAME)
    }
}

/// A relative path that stays inside the install folder.
fn inside(rel: &Path) -> bool {
    !rel.as_os_str().is_empty() && rel.components().all(|c| matches!(c, Component::Normal(_)))
}

fn same_component(a: &Component<'_>, b: &Component<'_>) -> bool {
    // Windows paths are case-insensitive; comparing that way everywhere only
    // makes the data folder guard stricter.
    a.as_os_str()
        .to_string_lossy()
        .eq_ignore_ascii_case(&b.as_os_str().to_string_lossy())
}

/// Whether `a` is `b` or lies inside `b`.
fn is_same_or_inside(a: &Path, b: &Path) -> bool {
    let (a, b): (Vec<_>, Vec<_>) = (a.components().collect(), b.components().collect());
    a.len() >= b.len() && a.iter().zip(&b).all(|(x, y)| same_component(x, y))
}

/// `path` with links, junctions and short names resolved as far as it exists.
fn resolved(path: &Path) -> PathBuf {
    let mut existing = path.to_path_buf();
    let mut rest = Vec::new();
    loop {
        if let Ok(mut real) = std::fs::canonicalize(&existing) {
            real.extend(rest.iter().rev());
            return real;
        }
        match (existing.parent(), existing.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_os_string());
                existing = parent.to_path_buf();
            }
            _ => return path.to_path_buf(),
        }
    }
}

/// Refuses a program folder that is the wallet's data folder, inside it, or
/// one that contains it. Program files and wallets never share a folder. The
/// paths are compared as given and with links and junctions resolved, so a
/// link that leads into the data folder is refused as well.
pub fn check_not_data_dir(dir: &Path, data_dir: Option<&Path>) -> Result<()> {
    let Some(data) = data_dir else {
        return Ok(());
    };
    let related = |a: &Path, b: &Path| is_same_or_inside(a, b) || is_same_or_inside(b, a);
    if related(dir, data) || related(&resolved(dir), &resolved(data)) {
        bail!(
            "{} is, contains or is inside the wallet data folder {}; program files are never \
             put there and nothing there is ever removed",
            dir.display(),
            data.display()
        );
    }
    Ok(())
}

/// The list of installed files of `dir`. Lines that are not plain relative
/// paths (absolute, with `..`, empty) are ignored: the list can only ever
/// name files inside the folder.
pub fn read_file_list(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_to_string(dir.join(FILE_LIST))
        .unwrap_or_default()
        .lines()
        .map(|l| PathBuf::from(l.trim()))
        .filter(|p| inside(p))
        .collect()
}

fn write_file_list(dir: &Path, files: &[PathBuf]) -> Result<()> {
    let list: String = files
        .iter()
        .map(|f| format!("{}\n", f.display().to_string().replace('\\', "/")))
        .collect();
    std::fs::write(dir.join(FILE_LIST), list).context("write the list of installed files")
}

/// Removes leftovers of interrupted or in-place upgrades: the `.new` and
/// `.old-*` copies [`replace_file`] makes of the program's own files, and no
/// other file.
fn sweep(dir: &Path, files: &[PathBuf]) {
    for rel in files.iter().filter(|f| inside(f)) {
        let dest = dir.join(rel);
        let _ = std::fs::remove_file(dest.with_extension("new"));
        let (Some(parent), Some(stem)) = (dest.parent(), dest.file_stem()) else {
            continue;
        };
        let aside = format!("{}.old-", stem.to_string_lossy());
        if let Ok(rd) = std::fs::read_dir(parent) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().into_owned();
                if n.strip_prefix(&aside)
                    .is_some_and(|pid| !pid.is_empty() && pid.bytes().all(|b| b.is_ascii_digit()))
                {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
    }
}

/// Replaces `dest` with `data`, even if `dest` is a running executable
/// (Windows lets a running .exe be renamed, not overwritten).
fn replace_file(dest: &Path, data: &[u8]) -> Result<()> {
    let tmp = dest.with_extension("new");
    std::fs::write(&tmp, data).with_context(|| format!("write {}", tmp.display()))?;
    if dest.exists() && std::fs::remove_file(dest).is_err() {
        let aside = dest.with_extension(format!("old-{}", std::process::id()));
        std::fs::rename(dest, &aside).with_context(|| {
            format!(
                "{} is in use; close {PRODUCT_NAME} and retry",
                dest.display()
            )
        })?;
    }
    std::fs::rename(&tmp, dest).with_context(|| format!("replace {}", dest.display()))?;
    Ok(())
}

fn add(files: &mut Vec<PathBuf>, file: PathBuf) {
    if !files.contains(&file) {
        files.push(file);
    }
}

/// Installs `payload` (a zip) into `opts.dir`. `icon` is the installer's own
/// icon file, or empty.
///
/// The payload is checked completely before anything is written; a payload
/// with a single unacceptable entry installs nothing.
pub fn install(
    opts: &Options,
    payload: &[u8],
    icon: &[u8],
    sys: &dyn System,
    p: &Arc<Progress>,
) -> Result<()> {
    p.at(0, "Checking the installer");
    let (mut archive, entries) = extract::open(payload)?;
    if !opts.dir.is_absolute() {
        bail!("the install folder must be an absolute path");
    }
    check_not_data_dir(&opts.dir, sys.data_dir().as_deref())?;
    // Every destination is worked out, and checked, before the first write.
    let mut destinations = Vec::with_capacity(entries.len());
    for entry in &entries {
        destinations.push(extract::destination(&opts.dir, &entry.rel)?);
    }

    std::fs::create_dir_all(&opts.dir).context("create install directory")?;
    let own_icon = !icon.is_empty() && !entries.iter().any(|e| e.rel == Path::new(ICON_FILE));
    let mut files = read_file_list(&opts.dir);
    for entry in entries.iter().filter(|e| !e.is_dir) {
        add(&mut files, entry.rel.clone());
    }
    add(&mut files, PathBuf::from(UNINSTALLER));
    if own_icon {
        add(&mut files, PathBuf::from(ICON_FILE));
    }
    // The list is on disk before the files are, so an install that is cut
    // short can still be removed completely.
    write_file_list(&opts.dir, &files)?;

    p.at(20, "Preparing");
    sys.stop_running(&opts.dir);
    sweep(&opts.dir, &files);
    let total: u64 = entries.iter().map(|e| e.size).sum::<u64>().max(1);
    let mut done = 0u64;
    for (entry, dest) in entries.iter().zip(&destinations) {
        // Checked again right before the write: the folder may have changed.
        let dest_now = extract::destination(&opts.dir, &entry.rel)?;
        debug_assert_eq!(&dest_now, dest);
        if entry.is_dir {
            std::fs::create_dir_all(&dest_now)?;
            continue;
        }
        p.set_step(&format!(
            "Installing {}",
            dest_now.file_name().and_then(|n| n.to_str()).unwrap_or("")
        ));
        if let Some(parent) = dest_now.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let data = extract::read_entry(&mut archive, entry)?;
        replace_file(&dest_now, &data)?;
        done += data.len() as u64;
        p.permille
            .store(20 + (done * 860 / total) as u32, Ordering::Relaxed);
    }
    if own_icon {
        replace_file(&opts.dir.join(ICON_FILE), icon).context("write the icon")?;
    }

    p.set_step("Creating the uninstaller");
    let me = sys.current_exe()?;
    let uninst = opts.dir.join(UNINSTALLER);
    if me != uninst {
        replace_file(&uninst, &std::fs::read(&me)?).context("copy uninstaller")?;
    }
    sweep(&opts.dir, &files);
    write_file_list(&opts.dir, &files)?;

    p.at(920, "Creating shortcuts");
    let wallet = opts.dir.join(WALLET_EXE);
    let icon_path = if opts.dir.join(ICON_FILE).is_file() {
        opts.dir.join(ICON_FILE)
    } else {
        wallet.clone()
    };
    if opts.desktop
        && let Some(d) = sys.desktop_dir()
    {
        let lnk = d.join(format!("{PRODUCT_NAME}.lnk"));
        sys.create_shortcut(&wallet, &icon_path, &opts.dir, &lnk)?;
        if let Some(old) = legacy_desktop_lnk(sys).filter(|o| *o != lnk) {
            let _ = std::fs::remove_file(old);
        }
    }
    if opts.start_menu
        && let Some(d) = start_menu_dir(sys)
    {
        std::fs::create_dir_all(&d)?;
        sys.create_shortcut(
            &wallet,
            &icon_path,
            &opts.dir,
            &d.join(format!("{PRODUCT_NAME}.lnk")),
        )?;
        sys.create_shortcut(
            &uninst,
            &icon_path,
            &opts.dir,
            &d.join(format!("Uninstall {PRODUCT_NAME}.lnk")),
        )?;
    }

    p.at(960, "Registering with Windows");
    let size_kb: u64 = files
        .iter()
        .filter_map(|f| std::fs::metadata(opts.dir.join(f)).ok())
        .map(|m| m.len() / 1024)
        .sum();
    sys.register(&UninstallEntry {
        display_name: PRODUCT_NAME.to_string(),
        display_version: VERSION.to_string(),
        publisher: PUBLISHER.to_string(),
        display_icon: icon_path,
        install_location: opts.dir.clone(),
        uninstall_string: format!("\"{}\" --uninstall", uninst.display()),
        quiet_uninstall_string: format!("\"{}\" --uninstall --silent", uninst.display()),
        url: HOMEPAGE.to_string(),
        estimated_size_kb: u32::try_from(size_kb).unwrap_or(u32::MAX),
    })?;
    p.at(1000, "Ready");
    Ok(())
}

fn start_menu_dir(sys: &dyn System) -> Option<PathBuf> {
    sys.programs_dir().map(|p| p.join(PRODUCT_NAME))
}

fn legacy_desktop_lnk(sys: &dyn System) -> Option<PathBuf> {
    sys.legacy_desktop_dir()
        .map(|d| d.join(format!("{PRODUCT_NAME}.lnk")))
}

/// Removes program files, shortcuts and the uninstaller entry. Wallet data in
/// `%APPDATA%\QUBIQOIN` (wallets, chain) is never touched.
pub fn uninstall(dir: &Path, payload: &[u8], sys: &dyn System, p: &Arc<Progress>) -> Result<()> {
    if !dir.is_absolute() {
        bail!("the install folder must be an absolute path");
    }
    check_not_data_dir(dir, sys.data_dir().as_deref())?;
    if !is_ours(dir) {
        bail!(
            "{} is not a {PRODUCT_NAME} installation; nothing was removed",
            dir.display()
        );
    }
    p.at(0, &format!("Stopping {PRODUCT_NAME}"));
    sys.stop_running(dir);

    p.at(200, "Removing shortcuts");
    for lnk in [
        sys.desktop_dir()
            .map(|d| d.join(format!("{PRODUCT_NAME}.lnk"))),
        legacy_desktop_lnk(sys),
    ]
    .into_iter()
    .flatten()
    {
        let _ = std::fs::remove_file(lnk);
    }
    // Our two shortcuts, then the Start Menu folder only if that emptied it.
    if let Some(d) = start_menu_dir(sys) {
        let _ = std::fs::remove_file(d.join(format!("{PRODUCT_NAME}.lnk")));
        let _ = std::fs::remove_file(d.join(format!("Uninstall {PRODUCT_NAME}.lnk")));
        let _ = std::fs::remove_dir(d);
    }

    p.at(450, "Removing program files");
    // Only what an install put there: other files in the folder stay, and so
    // does the folder then.
    let mut files = read_file_list(dir);
    for file in extract::payload_files(payload) {
        add(&mut files, file);
    }
    add(&mut files, PathBuf::from(ICON_FILE));
    remove_installed(dir, &files);

    p.at(800, "Cleaning up");
    sys.unregister();
    // The running uninstaller removes itself after it exits, then the folder
    // if nothing else is left in it.
    sys.remove_uninstaller_later(dir);
    p.at(
        1000,
        &format!("Removed. Your wallets in %APPDATA%\\{DATA_FOLDER} were kept."),
    );
    Ok(())
}

/// Deletes the listed files (and the folders they leave empty) and the list;
/// the uninstaller itself goes after it exits.
pub fn remove_installed(dir: &Path, files: &[PathBuf]) {
    let files: Vec<PathBuf> = files
        .iter()
        .filter(|f| inside(f) && f.as_os_str() != UNINSTALLER)
        .cloned()
        .collect();
    sweep(dir, &files);
    for rel in &files {
        let _ = std::fs::remove_file(dir.join(rel));
    }
    for rel in &files {
        let mut d = dir.join(rel);
        while d.pop() && d != dir && d.starts_with(dir) {
            if std::fs::remove_dir(&d).is_err() {
                break;
            }
        }
    }
    let _ = std::fs::remove_file(dir.join(FILE_LIST));
}

/// The PowerShell script that stops our programs started from `dir`. The
/// folder is compared as plain text, not as a wildcard pattern.
pub fn stop_script(dir: &Path) -> String {
    let mut prefix = dir.display().to_string();
    if !prefix.ends_with('\\') {
        prefix.push('\\');
    }
    format!(
        "Get-Process {} -ErrorAction SilentlyContinue | Where-Object {{ $_.Path -and \
         $_.Path.StartsWith('{}', [System.StringComparison]::OrdinalIgnoreCase) }} | \
         Stop-Process -Force",
        PROCESS_NAMES.join(","),
        prefix.replace('\'', "''")
    )
}

/// The `cmd` command line that deletes the uninstaller and then the folder if
/// it is empty, a few seconds from now. `ping` is the delay and is named by
/// its full path like everything else that is started. `None` if the folder
/// path has a character that `cmd` would interpret: such a folder is left.
pub fn removal_script(dir: &Path, system_dir: &Path) -> Option<String> {
    let dir_text = dir.display().to_string();
    let system_text = system_dir.display().to_string();
    let unsafe_for_cmd = |s: &str| s.contains(['"', '%', '^', '&', '|', '<', '>', '!', '\r', '\n']);
    if unsafe_for_cmd(&dir_text) || unsafe_for_cmd(&system_text) {
        return None;
    }
    Some(format!(
        "\"{}\" 127.0.0.1 -n 3 > nul & del /f /q \"{}\" & rmdir \"{}\"",
        system_dir.join("PING.EXE").display(),
        dir.join(UNINSTALLER).display(),
        dir_text
    ))
}

pub fn launch(dir: &Path) {
    let _ = std::process::Command::new(dir.join(WALLET_EXE))
        .current_dir(dir)
        .spawn();
}

/// Maps an install failure to the process exit code of silent mode.
pub fn exit_code(result: &Result<()>) -> i32 {
    match result {
        Ok(()) => 0,
        Err(e) if e.downcast_ref::<ExtractError>() == Some(&ExtractError::NoPayload) => 2,
        Err(_) => 1,
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;

    /// A [`System`] that lives entirely inside one temporary folder and
    /// records what was asked of it.
    pub struct FakeSystem {
        pub root: PathBuf,
        pub registered: Mutex<Option<UninstallEntry>>,
        pub unregistered: Mutex<u32>,
        pub stopped: Mutex<Vec<PathBuf>>,
        pub removal_requested: Mutex<Vec<PathBuf>>,
        pub shortcuts: Mutex<Vec<(PathBuf, PathBuf)>>,
    }

    impl FakeSystem {
        pub fn new(root: &Path) -> Self {
            for sub in ["Desktop", "OldDesktop", "Programs", "Roaming"] {
                std::fs::create_dir_all(root.join(sub)).unwrap();
            }
            std::fs::write(root.join("setup.exe"), b"installer image").unwrap();
            Self {
                root: root.to_path_buf(),
                registered: Mutex::new(None),
                unregistered: Mutex::new(0),
                stopped: Mutex::new(Vec::new()),
                removal_requested: Mutex::new(Vec::new()),
                shortcuts: Mutex::new(Vec::new()),
            }
        }
    }

    impl System for FakeSystem {
        fn desktop_dir(&self) -> Option<PathBuf> {
            Some(self.root.join("Desktop"))
        }

        fn legacy_desktop_dir(&self) -> Option<PathBuf> {
            Some(self.root.join("OldDesktop"))
        }

        fn programs_dir(&self) -> Option<PathBuf> {
            Some(self.root.join("Programs"))
        }

        fn data_dir(&self) -> Option<PathBuf> {
            Some(self.root.join("Roaming").join(DATA_FOLDER))
        }

        fn current_exe(&self) -> Result<PathBuf> {
            Ok(self.root.join("setup.exe"))
        }

        fn stop_running(&self, dir: &Path) {
            self.stopped.lock().unwrap().push(dir.to_path_buf());
        }

        fn create_shortcut(
            &self,
            target: &Path,
            _icon: &Path,
            _working_dir: &Path,
            link: &Path,
        ) -> Result<()> {
            std::fs::write(link, target.display().to_string())?;
            self.shortcuts
                .lock()
                .unwrap()
                .push((link.to_path_buf(), target.to_path_buf()));
            Ok(())
        }

        fn register(&self, entry: &UninstallEntry) -> Result<()> {
            *self.registered.lock().unwrap() = Some(entry.clone());
            Ok(())
        }

        fn unregister(&self) {
            *self.unregistered.lock().unwrap() += 1;
            *self.registered.lock().unwrap() = None;
        }

        fn remove_uninstaller_later(&self, dir: &Path) {
            self.removal_requested
                .lock()
                .unwrap()
                .push(dir.to_path_buf());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::FakeSystem;
    use super::*;
    use crate::extract::testzip::{Raw, build, payload};

    fn progress() -> Arc<Progress> {
        Arc::new(Progress::default())
    }

    fn options(dir: &Path) -> Options {
        Options {
            dir: dir.to_path_buf(),
            desktop: true,
            start_menu: true,
        }
    }

    fn sample_payload() -> Vec<u8> {
        payload(&[
            (WALLET_EXE, b"wallet v1"),
            ("qubiqoind.exe", b"node v1"),
            ("lib/", b""),
            ("lib/a.dll", b"dll v1"),
            ("licenses/MIT.txt", b"license"),
        ])
    }

    /// Every file under `root`, as sorted relative paths with `/`.
    fn tree(root: &Path) -> Vec<String> {
        fn walk(dir: &Path, root: &Path, out: &mut Vec<String>) {
            let Ok(rd) = std::fs::read_dir(dir) else {
                return;
            };
            for e in rd.flatten() {
                let path = e.path();
                let meta = std::fs::symlink_metadata(&path).unwrap();
                if meta.is_dir() {
                    walk(&path, root, out);
                } else {
                    out.push(
                        path.strip_prefix(root)
                            .unwrap()
                            .to_string_lossy()
                            .replace('\\', "/"),
                    );
                }
            }
        }
        let mut out = Vec::new();
        walk(root, root, &mut out);
        out.sort();
        out
    }

    #[test]
    fn a_folder_with_other_files_gets_its_own_subfolder() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path().join("chosen");
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(install_dir(&d), d, "an empty folder is used as it is");
        assert_eq!(install_dir(&d.join("new")), d.join("new"));
        std::fs::write(d.join("notes.txt"), "mine").unwrap();
        assert_eq!(install_dir(&d), d.join(PRODUCT_NAME));
        std::fs::write(d.join(UNINSTALLER), "").unwrap();
        assert_eq!(install_dir(&d), d, "an install of ours is updated in place");
        let root = d.ancestors().last().unwrap().to_path_buf();
        assert_eq!(install_dir(&root), root.join(PRODUCT_NAME));
        // The subfolder is never the name of the data folder.
        assert_ne!(PRODUCT_NAME, DATA_FOLDER);
        assert_eq!(
            default_dir(Some(PathBuf::from("C:\\Users\\u\\AppData\\Local"))),
            PathBuf::from("C:\\Users\\u\\AppData\\Local")
                .join("Programs")
                .join("QUBIQOIN")
        );
    }

    #[test]
    fn install_writes_the_payload_the_list_and_nothing_else() {
        let tmp = tempfile::tempdir().unwrap();
        let sys = FakeSystem::new(tmp.path());
        let dir = tmp
            .path()
            .join("Local")
            .join("Programs")
            .join(INSTALL_FOLDER);
        let p = progress();
        install(&options(&dir), &sample_payload(), b"ICON", &sys, &p).unwrap();
        assert_eq!(
            tree(&dir),
            [
                "Uninstall QUBIQOIN Wallet.exe",
                "installed-files.txt",
                "lib/a.dll",
                "licenses/MIT.txt",
                "qubiqoin-wallet.exe",
                "qubiqoin.ico",
                "qubiqoind.exe",
            ]
        );
        assert_eq!(std::fs::read(dir.join(WALLET_EXE)).unwrap(), b"wallet v1");
        assert_eq!(std::fs::read(dir.join("lib/a.dll")).unwrap(), b"dll v1");
        assert_eq!(std::fs::read(dir.join(ICON_FILE)).unwrap(), b"ICON");
        assert_eq!(
            std::fs::read(dir.join(UNINSTALLER)).unwrap(),
            b"installer image"
        );
        assert_eq!(
            std::fs::read_to_string(dir.join(FILE_LIST)).unwrap(),
            "qubiqoin-wallet.exe\nqubiqoind.exe\nlib/a.dll\nlicenses/MIT.txt\n\
             Uninstall QUBIQOIN Wallet.exe\nqubiqoin.ico\n"
        );
        assert_eq!(p.permille.load(Ordering::Relaxed), 1000);
        assert_eq!(p.step(), "Ready");
        assert_eq!(
            sys.stopped.lock().unwrap().as_slice(),
            std::slice::from_ref(&dir)
        );

        // Shortcuts: one on the desktop, two in a Start Menu folder of our own.
        assert_eq!(tree(&tmp.path().join("Desktop")), ["QUBIQOIN Wallet.lnk"]);
        assert_eq!(
            tree(&tmp.path().join("Programs")),
            [
                "QUBIQOIN Wallet/QUBIQOIN Wallet.lnk",
                "QUBIQOIN Wallet/Uninstall QUBIQOIN Wallet.lnk",
            ]
        );
        // The uninstall entry.
        let entry = sys.registered.lock().unwrap().clone().unwrap();
        assert_eq!(entry.display_name, "QUBIQOIN Wallet");
        assert_eq!(entry.display_version, VERSION);
        assert_eq!(entry.install_location, dir);
        assert_eq!(entry.display_icon, dir.join(ICON_FILE));
        assert_eq!(
            entry.uninstall_string,
            format!("\"{}\" --uninstall", dir.join(UNINSTALLER).display())
        );
        assert_eq!(
            entry.quiet_uninstall_string,
            format!(
                "\"{}\" --uninstall --silent",
                dir.join(UNINSTALLER).display()
            )
        );
        assert_eq!(entry.publisher, "QUBIQOIN contributors");
        // Nothing was created in the data folder.
        assert!(!sys.data_dir().unwrap().exists());
    }

    #[test]
    fn install_without_shortcuts_creates_none() {
        let tmp = tempfile::tempdir().unwrap();
        let sys = FakeSystem::new(tmp.path());
        let dir = tmp.path().join("app");
        let opts = Options {
            dir: dir.clone(),
            desktop: false,
            start_menu: false,
        };
        install(&opts, &sample_payload(), b"", &sys, &progress()).unwrap();
        assert!(tree(&tmp.path().join("Desktop")).is_empty());
        assert!(tree(&tmp.path().join("Programs")).is_empty());
        assert!(sys.shortcuts.lock().unwrap().is_empty());
        // No icon in the installer: the wallet program is the icon.
        assert!(!dir.join(ICON_FILE).exists());
        let entry = sys.registered.lock().unwrap().clone().unwrap();
        assert_eq!(entry.display_icon, dir.join(WALLET_EXE));
    }

    #[test]
    fn a_developer_build_without_payload_installs_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let sys = FakeSystem::new(tmp.path());
        let dir = tmp.path().join("app");
        let result = install(&options(&dir), &[], b"ICON", &sys, &progress());
        let error = result.as_ref().unwrap_err();
        assert_eq!(
            error.downcast_ref::<ExtractError>(),
            Some(&ExtractError::NoPayload)
        );
        assert!(error.to_string().contains("no payload"));
        assert!(error.to_string().contains("developer build"));
        assert_eq!(exit_code(&result), 2);
        assert_eq!(exit_code(&Ok(())), 0);
        assert_eq!(exit_code(&Err(anyhow::anyhow!("other"))), 1);
        assert!(!dir.exists());
        assert!(sys.registered.lock().unwrap().is_none());
        assert!(sys.stopped.lock().unwrap().is_empty());
        assert!(tree(&tmp.path().join("Desktop")).is_empty());
    }

    #[test]
    fn a_payload_with_one_bad_entry_installs_nothing() {
        let bad_payloads: Vec<(&str, Vec<u8>)> = vec![
            (
                "dot-dot",
                build(&[
                    Raw::file(WALLET_EXE, b"wallet"),
                    Raw::file("../evil.exe", b"evil"),
                ]),
            ),
            (
                "deep dot-dot",
                build(&[
                    Raw::file(WALLET_EXE, b"wallet"),
                    Raw::file("lib/../../evil.exe", b"evil"),
                ]),
            ),
            (
                "absolute",
                build(&[
                    Raw::file(WALLET_EXE, b"wallet"),
                    Raw::file("/evil.exe", b"evil"),
                ]),
            ),
            (
                "drive",
                build(&[
                    Raw::file(WALLET_EXE, b"wallet"),
                    Raw::file("C:/evil.exe", b"evil"),
                ]),
            ),
            (
                "backslash",
                build(&[
                    Raw::file(WALLET_EXE, b"wallet"),
                    Raw::file("..\\evil.exe", b"evil"),
                ]),
            ),
            (
                "symlink",
                build(&[
                    Raw::file(WALLET_EXE, b"wallet"),
                    Raw {
                        name: b"evil",
                        data: b"..",
                        unix_mode: Some(0o120777),
                        declared_size: None,
                    },
                ]),
            ),
            (
                "wrong size",
                build(&[
                    Raw::file(WALLET_EXE, b"wallet"),
                    Raw {
                        name: b"lib/a.dll",
                        data: b"hello world",
                        unix_mode: None,
                        declared_size: Some(3),
                    },
                ]),
            ),
            ("garbage", b"this is not a zip".to_vec()),
        ];
        for (name, bad) in bad_payloads {
            let tmp = tempfile::tempdir().unwrap();
            let sys = FakeSystem::new(tmp.path());
            let before = tree(tmp.path());
            let dir = tmp.path().join("deep").join("app");
            let result = install(&options(&dir), &bad, b"ICON", &sys, &progress());
            assert!(result.is_err(), "{name}");
            assert_eq!(exit_code(&result), 1, "{name}");
            // Not one file anywhere: not the good entry before the bad one,
            // not the install folder, not a shortcut, not "evil.exe" outside.
            assert_eq!(tree(tmp.path()), before, "{name}");
            assert!(!dir.exists(), "{name}");
            assert!(sys.registered.lock().unwrap().is_none(), "{name}");
            assert!(sys.stopped.lock().unwrap().is_empty(), "{name}");
        }
    }

    #[test]
    fn install_does_not_write_through_a_link_in_the_install_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let sys = FakeSystem::new(tmp.path());
        let dir = tmp.path().join("app");
        let outside = tmp.path().join("outside");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let link = dir.join("lib");
        #[cfg(windows)]
        {
            let cmd = PathBuf::from(
                std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()),
            )
            .join("System32\\cmd.exe");
            let made = std::process::Command::new(cmd)
                .args(["/C", "mklink", "/J"])
                .arg(&link)
                .arg(&outside)
                .output()
                .unwrap();
            assert!(made.status.success(), "{made:?}");
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, &link).unwrap();
        let result = install(&options(&dir), &sample_payload(), b"", &sys, &progress());
        let error = result.unwrap_err();
        assert!(
            matches!(
                error.downcast_ref::<ExtractError>(),
                Some(ExtractError::Link(_))
            ),
            "{error:#}"
        );
        assert!(
            tree(&outside).is_empty(),
            "nothing was written through the link"
        );
        assert!(!dir.join(WALLET_EXE).exists(), "and nothing next to it");
    }

    #[test]
    fn upgrade_in_place_replaces_files_and_keeps_the_list_complete() {
        let tmp = tempfile::tempdir().unwrap();
        let sys = FakeSystem::new(tmp.path());
        let dir = tmp.path().join("app");
        install(
            &options(&dir),
            &sample_payload(),
            b"ICON",
            &sys,
            &progress(),
        )
        .unwrap();
        // Leftovers of an interrupted upgrade, and a file of the user.
        std::fs::write(dir.join("qubiqoin-wallet.new"), b"x").unwrap();
        std::fs::write(dir.join("qubiqoin-wallet.old-4242"), b"x").unwrap();
        std::fs::write(dir.join("notes.new"), b"mine").unwrap();
        // The next version drops lib/a.dll and adds a file.
        let v2 = payload(&[
            (WALLET_EXE, b"wallet v2, longer"),
            ("qubiqoind.exe", b"node v2"),
            ("licenses/MIT.txt", b"license"),
            ("qubiqoin-miner.exe", b"miner v2"),
        ]);
        install(&options(&dir), &v2, b"ICON", &sys, &progress()).unwrap();
        assert_eq!(
            std::fs::read(dir.join(WALLET_EXE)).unwrap(),
            b"wallet v2, longer"
        );
        assert_eq!(
            std::fs::read(dir.join("qubiqoin-miner.exe")).unwrap(),
            b"miner v2"
        );
        assert!(!dir.join("qubiqoin-wallet.new").exists());
        assert!(!dir.join("qubiqoin-wallet.old-4242").exists());
        assert_eq!(std::fs::read(dir.join("notes.new")).unwrap(), b"mine");
        // The file of the old version is still listed, so uninstalling removes it.
        let list = read_file_list(&dir);
        assert!(list.contains(&PathBuf::from("lib/a.dll")));
        assert!(list.contains(&PathBuf::from("qubiqoin-miner.exe")));
        uninstall(&dir, &v2, &sys, &progress()).unwrap();
        assert_eq!(tree(&dir), ["Uninstall QUBIQOIN Wallet.exe", "notes.new"]);
    }

    /// Regression test for upstream audit finding R-1.
    #[test]
    fn uninstalling_removes_only_what_was_installed() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path().join("rm");
        std::fs::create_dir_all(d.join("lib")).unwrap();
        for f in [
            "qubiqoin-wallet.exe",
            "lib/a.dll",
            "photo.jpg",
            "keep.new",
            "qubiqoin-wallet.old-123",
            "qubiqoin-wallet.new",
        ] {
            std::fs::write(d.join(f), "x").unwrap();
        }
        std::fs::write(tmp.path().join("outside.txt"), "x").unwrap();
        let mut list =
            "qubiqoin-wallet.exe\nlib/a.dll\n../outside.txt\n\n..\n/abs.txt\n./x\n".to_string();
        if cfg!(windows) {
            list.push_str("C:\\abs.txt\nC:abs.txt\n\\abs.txt\n..\\outside.txt\n");
        }
        std::fs::write(d.join(FILE_LIST), list).unwrap();
        let files = read_file_list(&d);
        assert_eq!(
            files,
            [
                PathBuf::from("qubiqoin-wallet.exe"),
                PathBuf::from("lib/a.dll")
            ],
            "a path out of the folder is never listed"
        );
        remove_installed(&d, &files);
        assert!(!d.join("qubiqoin-wallet.exe").exists());
        assert!(
            !d.join("lib").exists(),
            "an emptied folder of ours goes too"
        );
        assert!(!d.join("qubiqoin-wallet.old-123").exists());
        assert!(!d.join("qubiqoin-wallet.new").exists());
        assert!(!d.join(FILE_LIST).exists());
        assert!(d.join("photo.jpg").exists(), "other files stay");
        assert!(
            d.join("keep.new").exists(),
            "only leftovers of our own files are swept"
        );
        assert!(tmp.path().join("outside.txt").exists());
        // Even if a caller passes paths that leave the folder, they are ignored.
        remove_installed(
            &d,
            &[
                PathBuf::from("../outside.txt"),
                PathBuf::from(".."),
                tmp.path().join("outside.txt"),
                PathBuf::from("photo.jpg/../../outside.txt"),
            ],
        );
        assert!(tmp.path().join("outside.txt").exists());
        assert!(d.join("photo.jpg").exists());
    }

    /// Regression test for upstream audit finding R-1, through the whole
    /// uninstall: a folder that held other things before keeps them.
    #[test]
    fn uninstall_leaves_other_files_shortcuts_and_the_data_folder_alone() {
        let tmp = tempfile::tempdir().unwrap();
        let sys = FakeSystem::new(tmp.path());
        // The wallet's data: wallets and chain. Must survive everything.
        let data = sys.data_dir().unwrap();
        std::fs::create_dir_all(data.join("wallets")).unwrap();
        std::fs::write(data.join("wallets").join("main.wallet"), b"keys").unwrap();
        std::fs::write(data.join("chain.db"), b"chain").unwrap();
        // Things of the user next to our shortcuts.
        std::fs::write(tmp.path().join("Desktop").join("My Notes.lnk"), b"x").unwrap();
        std::fs::write(
            tmp.path().join("OldDesktop").join("QUBIQOIN Wallet.lnk"),
            b"stale",
        )
        .unwrap();

        let dir = tmp.path().join("app");
        let zip = sample_payload();
        install(&options(&dir), &zip, b"ICON", &sys, &progress()).unwrap();
        assert!(
            !tmp.path()
                .join("OldDesktop")
                .join("QUBIQOIN Wallet.lnk")
                .exists()
        );
        // The user puts files into the install folder and the Start Menu folder.
        std::fs::write(dir.join("my-backup.zip"), b"mine").unwrap();
        std::fs::create_dir_all(dir.join("lib").join("mine")).unwrap();
        std::fs::write(dir.join("lib").join("mine").join("x.txt"), b"mine").unwrap();
        let menu = tmp.path().join("Programs").join(PRODUCT_NAME);
        std::fs::write(menu.join("Other.lnk"), b"mine").unwrap();

        let p = progress();
        uninstall(&dir, &zip, &sys, &p).unwrap();
        assert_eq!(
            tree(&dir),
            [
                "Uninstall QUBIQOIN Wallet.exe",
                "lib/mine/x.txt",
                "my-backup.zip",
            ],
            "only the installed files are gone; the uninstaller goes after exit"
        );
        assert_eq!(tree(&tmp.path().join("Desktop")), ["My Notes.lnk"]);
        assert_eq!(
            tree(&menu),
            ["Other.lnk"],
            "the Start Menu folder is not wiped"
        );
        assert_eq!(
            tree(&data),
            ["chain.db", "wallets/main.wallet"],
            "wallet data is never touched"
        );
        assert_eq!(
            std::fs::read(data.join("wallets").join("main.wallet")).unwrap(),
            b"keys"
        );
        assert!(sys.registered.lock().unwrap().is_none());
        assert_eq!(*sys.unregistered.lock().unwrap(), 1);
        assert_eq!(
            sys.removal_requested.lock().unwrap().as_slice(),
            std::slice::from_ref(&dir)
        );
        assert_eq!(p.permille.load(Ordering::Relaxed), 1000);
        assert_eq!(
            p.step(),
            "Removed. Your wallets in %APPDATA%\\QUBIQOIN were kept."
        );
    }

    #[test]
    fn a_clean_install_is_removed_completely() {
        let tmp = tempfile::tempdir().unwrap();
        let sys = FakeSystem::new(tmp.path());
        let dir = tmp.path().join("app");
        let zip = sample_payload();
        install(&options(&dir), &zip, b"ICON", &sys, &progress()).unwrap();
        // The uninstaller of a real install carries the payload; one without
        // it (a developer build) relies on the list alone.
        uninstall(&dir, &[], &sys, &progress()).unwrap();
        assert_eq!(tree(&dir), ["Uninstall QUBIQOIN Wallet.exe"]);
        assert!(tree(&tmp.path().join("Desktop")).is_empty());
        assert!(!tmp.path().join("Programs").join(PRODUCT_NAME).exists());
    }

    #[test]
    fn uninstall_refuses_a_folder_that_is_not_an_installation() {
        let tmp = tempfile::tempdir().unwrap();
        let sys = FakeSystem::new(tmp.path());
        let dir = tmp.path().join("documents");
        std::fs::create_dir_all(dir.join("lib")).unwrap();
        // Files with the very names a payload has.
        std::fs::write(dir.join("qubiqoind.exe"), b"mine").unwrap();
        std::fs::write(dir.join("lib").join("a.dll"), b"mine").unwrap();
        std::fs::write(dir.join("thesis.docx"), b"mine").unwrap();
        let before = tree(tmp.path());
        let error = uninstall(&dir, &sample_payload(), &sys, &progress()).unwrap_err();
        assert!(error.to_string().contains("nothing was removed"), "{error}");
        assert_eq!(tree(tmp.path()), before);
        assert_eq!(*sys.unregistered.lock().unwrap(), 0);
        assert!(sys.stopped.lock().unwrap().is_empty());
        assert!(sys.removal_requested.lock().unwrap().is_empty());
        // A folder that does not exist, and a relative one.
        assert!(uninstall(&tmp.path().join("missing"), &[], &sys, &progress()).is_err());
        assert!(uninstall(Path::new("relative"), &[], &sys, &progress()).is_err());
        assert_eq!(tree(tmp.path()), before);
    }

    #[test]
    fn the_data_folder_is_never_a_program_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let sys = FakeSystem::new(tmp.path());
        let data = sys.data_dir().unwrap();
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("main.wallet"), b"keys").unwrap();
        // Looks like an install: even then nothing in it may be removed.
        std::fs::write(data.join(FILE_LIST), "main.wallet\n").unwrap();
        std::fs::write(data.join(WALLET_EXE), b"x").unwrap();
        let before = tree(tmp.path());
        let roaming = tmp.path().join("Roaming");
        let upper = PathBuf::from(data.display().to_string().to_uppercase());
        for dir in [
            data.clone(),
            data.join("programs"),
            data.join("a").join("b"),
            roaming.clone(),
            tmp.path().to_path_buf(),
            upper,
        ] {
            let install_error =
                install(&options(&dir), &sample_payload(), b"", &sys, &progress()).unwrap_err();
            assert!(
                install_error.to_string().contains("wallet data folder"),
                "{}: {install_error}",
                dir.display()
            );
            let uninstall_error =
                uninstall(&dir, &sample_payload(), &sys, &progress()).unwrap_err();
            assert!(
                uninstall_error.to_string().contains("wallet data folder"),
                "{}: {uninstall_error}",
                dir.display()
            );
        }
        assert_eq!(tree(tmp.path()), before);
        assert_eq!(std::fs::read(data.join("main.wallet")).unwrap(), b"keys");
        assert_eq!(*sys.unregistered.lock().unwrap(), 0);
        // A junction (or symbolic link) that leads into the data folder.
        let jump = tmp.path().join("jump");
        #[cfg(windows)]
        {
            let cmd = PathBuf::from(
                std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()),
            )
            .join("System32\\cmd.exe");
            let made = std::process::Command::new(cmd)
                .args(["/C", "mklink", "/J"])
                .arg(&jump)
                .arg(&data)
                .output()
                .unwrap();
            assert!(made.status.success(), "{made:?}");
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(&data, &jump).unwrap();
        for dir in [jump.clone(), jump.join("programs")] {
            assert!(install(&options(&dir), &sample_payload(), b"", &sys, &progress()).is_err());
            assert!(uninstall(&dir, &sample_payload(), &sys, &progress()).is_err());
        }
        assert_eq!(std::fs::read(data.join("main.wallet")).unwrap(), b"keys");
        assert!(!data.join("qubiqoind.exe").exists());
        assert!(data.join(FILE_LIST).exists());
        // A sibling of the data folder is fine.
        assert!(check_not_data_dir(&roaming.join("QUBIQOIN Wallet"), Some(&data)).is_ok());
        assert!(check_not_data_dir(&roaming.join("QUBIQOIN2"), Some(&data)).is_ok());
        assert!(check_not_data_dir(&data, None).is_ok());
    }

    /// Regression test for upstream audit finding R-2: nothing is started by
    /// bare name, and no path is pasted into a script where it could become
    /// code.
    #[cfg(windows)]
    #[test]
    fn scripts_use_full_paths_and_quote_the_folder() {
        let system = Path::new("C:\\Windows\\System32");
        let dir = Path::new("C:\\Users\\O'Brien\\AppData\\Local\\Programs\\QUBIQOIN");
        let stop = stop_script(dir);
        assert!(stop.contains("'C:\\Users\\O''Brien\\AppData\\Local\\Programs\\QUBIQOIN\\'"));
        assert!(
            stop.contains("StartsWith("),
            "plain text, not a -like pattern"
        );
        assert!(!stop.contains("-like"));
        for name in PROCESS_NAMES {
            assert!(stop.contains(name));
        }
        let removal = removal_script(dir, system).unwrap();
        assert_eq!(
            removal,
            "\"C:\\Windows\\System32\\PING.EXE\" 127.0.0.1 -n 3 > nul & \
             del /f /q \"C:\\Users\\O'Brien\\AppData\\Local\\Programs\\QUBIQOIN\\Uninstall QUBIQOIN Wallet.exe\" & \
             rmdir \"C:\\Users\\O'Brien\\AppData\\Local\\Programs\\QUBIQOIN\""
        );
        assert!(
            !removal.starts_with("ping"),
            "the delay is not started by bare name"
        );
        assert!(
            !removal.contains("rmdir /s"),
            "the folder is removed only if empty"
        );
        // A folder name that cmd would interpret is left in place.
        for hostile in [
            "C:\\a & del C:\\x",
            "C:\\a\" & del \"C:\\x",
            "C:\\%TEMP%\\a",
            "C:\\a|b",
            "C:\\a^b",
            "C:\\a<b",
            "C:\\a>b",
            "C:\\a!b",
            "C:\\a\nb",
        ] {
            assert_eq!(
                removal_script(Path::new(hostile), system),
                None,
                "{hostile}"
            );
        }
    }
}
