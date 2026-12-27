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
//!
//! And three findings of the supply-chain audit of 2026-12-04:
//!
//! * QBQ-S-8: an upgrade used to replace the files one after the other, so
//!   one that stopped in the middle left two versions mixed. Now every file
//!   is first written, and flushed, next to the one it replaces (`.new`);
//!   only when all of them are there does the switch begin, and it is two
//!   renames per file under a journal ([`JOURNAL`]). A failure before the
//!   switch changes nothing; a failure during it is undone at once; a switch
//!   that was cut off (power loss) is undone by the next run of the
//!   installer, which finds the journal. After any of these the folder holds
//!   the complete previous version.
//! * QBQ-S-13: uninstalling never deletes through a link or junction inside
//!   the install folder, the same rule as for installing.
//! * The installer's own working names next to its files (`<file>.new`,
//!   `<file>.old-<digits>`) are never payload names, and something it cannot
//!   remove under such a name stops an install before anything is changed.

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
/// Explorer caches shortcut images by path. A new name invalidates the old tile.
pub const ICON_FILE: &str = "qbq-coin.ico";
/// Every file an install put into the folder (one relative path per line):
/// uninstalling removes these and nothing else.
pub const FILE_LIST: &str = "installed-files.txt";
/// Present only while an upgrade switches files, and afterwards if it was cut
/// off: the files that were being switched. While this file exists the
/// installation is incomplete; the next run of the installer puts the
/// previous version back before it does anything else.
///
/// ```text
/// qubiqoin-setup-journal 1
/// tag 4242
/// = qubiqoin-wallet.exe
/// + qubiqoin-miner.exe
/// ```
///
/// `tag` is the number in the names of the backups (`<file>.old-<tag>`).
/// `=` marks a file that replaces an installed one, `+` a file that is new.
pub const JOURNAL: &str = "upgrade-journal.txt";
const JOURNAL_HEADER: &str = "qubiqoin-setup-journal 1";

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
    notes: Mutex<Vec<String>>,
}

impl Progress {
    /// Things that did not stop the work and that the user should know.
    pub fn notes(&self) -> Vec<String> {
        self.notes.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn note(&self, text: String) {
        self.notes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(text);
    }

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
    /// Makes `dir` a folder only the installing user, the system and
    /// administrators can change, whatever the folder above it allows.
    /// `Err` says why that could not be done; the install goes on, and the
    /// reason is kept in [`Progress::notes`]. The default does nothing: where
    /// there are no access lists there is nothing to restrict.
    fn protect_dir(&self, _dir: &Path) -> Result<()> {
        Ok(())
    }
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

/// A folder of the computer that the setup window does not install into, and
/// why, in words for the person choosing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemFolder {
    pub dir: PathBuf,
    pub why: &'static str,
}

/// The system folders, from the variables Windows sets for every process
/// (`var` is `std::env::var_os`; the tests pass their own).
pub fn system_folders(var: impl Fn(&str) -> Option<std::ffi::OsString>) -> Vec<SystemFolder> {
    const WINDOWS: &str = "is part of Windows itself";
    const ALL_USERS: &str = "is for programs of all accounts and needs administrator rights; \
                             this setup installs for your account only";
    const SHARED_DATA: &str = "holds data that programs share between all accounts";
    const TEMPORARY: &str = "is a temporary folder that Windows and cleanup tools empty";
    let mut out: Vec<SystemFolder> = Vec::new();
    for (name, why) in [
        ("SystemRoot", WINDOWS),
        ("windir", WINDOWS),
        ("ProgramFiles", ALL_USERS),
        ("ProgramFiles(x86)", ALL_USERS),
        ("ProgramW6432", ALL_USERS),
        ("ProgramData", SHARED_DATA),
        ("TEMP", TEMPORARY),
        ("TMP", TEMPORARY),
    ] {
        let Some(dir) = var(name).map(PathBuf::from).filter(|d| d.is_absolute()) else {
            continue;
        };
        if !out
            .iter()
            .any(|f| is_same_or_inside(&f.dir, &dir) && is_same_or_inside(&dir, &f.dir))
        {
            out.push(SystemFolder { dir, why });
        }
    }
    out
}

/// Folder names that Windows keeps for itself on every drive.
const MANAGED_NAMES: [&str; 2] = ["$Recycle.Bin", "System Volume Information"];

/// A folder the setup window accepted: where the programs go, and whether an
/// installation is there already (then it is updated in place).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub dir: PathBuf,
    pub existing: bool,
}

/// Checks a folder the person chose in the setup window and says, in plain
/// words, why it cannot be used. The folder the programs go into is the one
/// [`install_dir`] makes of the choice (a folder with other files gets a
/// folder of its own inside it); that folder must be new, empty or an
/// installation of ours, outside the wallet data folder and the system
/// folders, and this account must be able to write there. `try_write` makes
/// the last check real by creating and removing a small file; without it the
/// check runs on every edit and changes nothing on the disk.
///
/// The unattended mode (`--silent --dir`) does not use this: it keeps its
/// own, older rules, which the wallet's automatic update relies on.
pub fn check_choice(
    chosen: &Path,
    data_dir: Option<&Path>,
    system: &[SystemFolder],
    try_write: bool,
) -> std::result::Result<Choice, String> {
    if chosen.as_os_str().is_empty() {
        return Err("Choose a folder for the programs.".to_string());
    }
    if !chosen.is_absolute() {
        return Err(format!(
            "\"{}\" is not a complete path. Use Browse, or type the whole path, starting with \
             the drive, such as D:\\Apps\\{INSTALL_FOLDER}.",
            chosen.display()
        ));
    }
    if chosen.is_file() {
        return Err(format!(
            "{} is a file, not a folder. Choose a folder.",
            chosen.display()
        ));
    }
    let dir = install_dir(chosen);
    if check_not_data_dir(&dir, data_dir).is_err() {
        return Err(format!(
            "Your wallets are kept in {}. Programs are never installed there, or around it, so \
             that removing them can never touch a wallet. Choose another folder.",
            data_dir.map_or_else(String::new, |d| d.display().to_string())
        ));
    }
    let real = resolved(&dir);
    for f in system {
        if is_same_or_inside(&dir, &f.dir) || is_same_or_inside(&real, &resolved(&f.dir)) {
            return Err(format!(
                "{} {}. Choose a folder of your own, such as one on another drive.",
                f.dir.display(),
                f.why
            ));
        }
    }
    let managed = |p: &Path| {
        p.components().any(|c| {
            MANAGED_NAMES
                .iter()
                .any(|m| c.as_os_str().to_string_lossy().eq_ignore_ascii_case(m))
        })
    };
    if managed(&dir) || managed(&real) {
        return Err(format!(
            "{} is inside a folder that Windows manages itself. Choose another folder.",
            dir.display()
        ));
    }
    let existing = is_ours(&dir);
    match std::fs::symlink_metadata(&dir) {
        Ok(meta) if meta.file_type().is_symlink() => {
            return Err(format!(
                "{} is a link to another place. Choose the folder itself.",
                dir.display()
            ));
        }
        Ok(meta) if !meta.is_dir() => {
            return Err(format!(
                "{} is a file, not a folder. Choose another folder.",
                dir.display()
            ));
        }
        Ok(_) if !existing => {
            let empty = std::fs::read_dir(&dir).map_or(true, |mut rd| rd.next().is_none());
            if !empty {
                return Err(format!(
                    "{} already holds other files. Choose an empty folder, a new one, or the \
                     folder of an existing {PRODUCT_NAME} installation.",
                    dir.display()
                ));
            }
        }
        _ => {}
    }
    if try_write {
        check_writable(&dir)?;
    }
    Ok(Choice { dir, existing })
}

/// Whether this account can create `dir` and files in it: done for real, and
/// undone. What did not exist before is removed again, so nothing is left.
fn check_writable(dir: &Path) -> std::result::Result<(), String> {
    let Some(existing) = dir.ancestors().find(|a| a.is_dir()) else {
        return Err(format!(
            "The drive of {} cannot be found. Choose a folder on a drive of this computer.",
            dir.display()
        ));
    };
    let refused = |at: &Path, e: std::io::Error| {
        format!(
            "Windows does not let this account write to {} ({e}). Choose a folder you can write \
             to, such as one in your user folder.",
            at.display()
        )
    };
    let made: Vec<PathBuf> = dir
        .ancestors()
        .take_while(|a| *a != existing)
        .map(Path::to_path_buf)
        .collect();
    let undo = || {
        for d in &made {
            let _ = std::fs::remove_dir(d);
        }
    };
    if let Err(e) = std::fs::create_dir_all(dir) {
        undo();
        return Err(refused(existing, e));
    }
    let probe = dir.join(format!(".qubiqoin-setup-write-test-{}", std::process::id()));
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
        .map(drop);
    let _ = std::fs::remove_file(&probe);
    undo();
    written.map_err(|e| refused(dir, e))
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

fn all_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

/// `path` with `suffix` added to its file name.
fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(suffix);
    path.with_file_name(name)
}

/// Whether `name` is one of the installer's own working names: a file being
/// staged (`.new`), a backup (`.old-<digits>`), the list or the journal. A
/// payload cannot use them.
fn reserved_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == FILE_LIST
        || lower == JOURNAL
        || lower.ends_with(".new")
        || lower
            .rsplit_once(".old-")
            .is_some_and(|(_, tag)| all_digits(tag))
}

/// Removes leftovers of interrupted upgrades next to the program's own
/// files, and no other file: for a file `name.ext`, the staged `name.ext.new`
/// and the backups `name.ext.old-<digits>` (and, as an earlier version of
/// this installer named them, `name.new` and `name.old-<digits>`).
///
/// Returns what is in the way under such a name and could not be removed (a
/// folder, a link, a file in use). Nothing is ever removed through a link or
/// junction: a file whose path leads through one is skipped.
fn sweep(dir: &Path, files: &[PathBuf]) -> Vec<PathBuf> {
    let mut stuck = Vec::new();
    for rel in files.iter().filter(|f| inside(f)) {
        let Ok(dest) = extract::destination(dir, rel) else {
            continue;
        };
        let (Some(parent), Some(name), Some(stem)) =
            (dest.parent(), dest.file_name(), dest.file_stem())
        else {
            continue;
        };
        let (name, stem) = (name.to_string_lossy(), stem.to_string_lossy());
        let mut leftovers = vec![
            parent.join(format!("{name}.new")),
            parent.join(format!("{stem}.new")),
        ];
        if let Ok(rd) = std::fs::read_dir(parent) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().into_owned();
                let backup = [format!("{name}.old-"), format!("{stem}.old-")]
                    .iter()
                    .any(|prefix| n.strip_prefix(prefix.as_str()).is_some_and(all_digits));
                if backup {
                    leftovers.push(e.path());
                }
            }
        }
        for leftover in leftovers {
            if std::fs::symlink_metadata(&leftover).is_ok()
                && std::fs::remove_file(&leftover).is_err()
                && !stuck.contains(&leftover)
            {
                stuck.push(leftover);
            }
        }
    }
    stuck
}

/// One file of an upgrade: where it goes, where it waits, and where the file
/// it replaces is kept until the upgrade is complete.
struct Staged {
    rel: PathBuf,
    dest: PathBuf,
    new: PathBuf,
    backup: PathBuf,
    /// Whether an installed file is replaced (and so has a backup).
    replaces: bool,
}

/// Writes `data` to the waiting place of `rel` and flushes it to the disk.
/// The installed file is not touched.
fn stage(dir: &Path, rel: &Path, data: &[u8], tag: u32) -> Result<Staged> {
    use std::io::Write as _;
    // Checked again right before the write: the folder may have changed.
    let dest = extract::destination(dir, rel)?;
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let new = with_suffix(&dest, ".new");
    let written = (|| -> std::io::Result<()> {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&new)?;
        file.write_all(data)?;
        // On the disk, not in a cache: after a power loss a file that was
        // renamed into place must not turn out to be empty.
        file.sync_all()
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_file(&new);
        return Err(e).with_context(|| format!("write {}", new.display()));
    }
    let replaces = match std::fs::symlink_metadata(&dest) {
        Ok(meta) if meta.is_file() => true,
        Ok(_) => {
            let _ = std::fs::remove_file(&new);
            bail!(
                "{} is in the way and is not a file; nothing was changed",
                dest.display()
            );
        }
        Err(_) => false,
    };
    Ok(Staged {
        rel: rel.to_path_buf(),
        backup: with_suffix(&dest, &format!(".old-{tag}")),
        dest,
        new,
        replaces,
    })
}

fn discard(staged: &[Staged]) {
    for item in staged {
        let _ = std::fs::remove_file(&item.new);
    }
}

fn write_journal(dir: &Path, staged: &[Staged], tag: u32) -> Result<()> {
    use std::io::Write as _;
    let mut text = format!("{JOURNAL_HEADER}\ntag {tag}\n");
    for item in staged {
        let mark = if item.replaces { '=' } else { '+' };
        text.push_str(&format!(
            "{mark} {}\n",
            item.rel.display().to_string().replace('\\', "/")
        ));
    }
    let path = dir.join(JOURNAL);
    let mut file = std::fs::File::create(&path).context("write the upgrade journal")?;
    file.write_all(text.as_bytes())
        .and_then(|()| file.sync_all())
        .context("write the upgrade journal")
}

/// Puts back what a switch has moved, newest first, and removes what it
/// brought. `items` are `(dest, new, backup, replaces)` of every file the
/// switch was to move, switched or not.
fn undo(items: &[(PathBuf, PathBuf, PathBuf, bool)]) -> Result<()> {
    let mut failed = Vec::new();
    for (dest, new, backup, replaces) in items.iter().rev() {
        let restored = if *replaces {
            if backup.exists() {
                // Switched, or caught between its two renames.
                let _ = std::fs::remove_file(dest);
                std::fs::rename(backup, dest).is_ok()
            } else {
                // Not switched yet: the installed file is still in place.
                true
            }
        } else if new.exists() {
            // Not switched yet: there was no such file before.
            true
        } else {
            // Switched: the file is new and goes.
            std::fs::remove_file(dest).is_ok() || !dest.exists()
        };
        let _ = std::fs::remove_file(new);
        if !restored {
            failed.push(dest.display().to_string());
        }
    }
    if !failed.is_empty() {
        bail!(
            "could not put back {}; close {PRODUCT_NAME} and run the installer again",
            failed.join(", ")
        );
    }
    Ok(())
}

/// The switch: under the journal, each installed file is moved aside and the
/// new one takes its name. If any step fails, everything is put back.
fn commit(dir: &Path, staged: &[Staged], tag: u32) -> Result<()> {
    write_journal(dir, staged, tag)?;
    let items: Vec<_> = staged
        .iter()
        .map(|s| (s.dest.clone(), s.new.clone(), s.backup.clone(), s.replaces))
        .collect();
    let switched = (|| -> Result<()> {
        for item in staged {
            if item.replaces {
                // Windows lets a running program be renamed, not overwritten.
                std::fs::rename(&item.dest, &item.backup).with_context(|| {
                    format!(
                        "{} is in use; close {PRODUCT_NAME} and retry",
                        item.dest.display()
                    )
                })?;
            }
            std::fs::rename(&item.new, &item.dest)
                .with_context(|| format!("replace {}", item.dest.display()))?;
        }
        Ok(())
    })();
    if let Err(e) = switched {
        return match undo(&items) {
            Ok(()) => {
                let _ = std::fs::remove_file(dir.join(JOURNAL));
                Err(e.context("the upgrade failed and the previous version was put back"))
            }
            // The journal stays: the next run tries again.
            Err(again) => Err(e.context(again)),
        };
    }
    // From here on the new version is complete. The journal goes first, so
    // that a run cut off now is not undone; the backups are only clutter.
    std::fs::remove_file(dir.join(JOURNAL)).context("remove the upgrade journal")?;
    for item in staged.iter().filter(|s| s.replaces) {
        let _ = std::fs::remove_file(&item.backup);
    }
    Ok(())
}

/// Undoes an upgrade that was cut off while it switched files (the journal
/// is still there): the previous version is put back. Returns whether there
/// was anything to undo. Paths in the journal that are not plain relative
/// paths, or that lead through a link, are ignored.
pub fn recover(dir: &Path) -> Result<bool> {
    let path = dir.join(JOURNAL);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e).context("read the upgrade journal"),
    };
    let mut lines = text.lines();
    let tag = (lines.next() == Some(JOURNAL_HEADER))
        .then(|| lines.next())
        .flatten()
        .and_then(|l| l.strip_prefix("tag "))
        .filter(|t| all_digits(t))
        .and_then(|t| t.parse::<u32>().ok());
    let Some(tag) = tag else {
        // Not a journal this installer wrote (it is flushed before the first
        // rename, so it is never half-written): nothing can be learned from
        // it. The install that follows writes every file again.
        std::fs::remove_file(&path).context("remove the unreadable upgrade journal")?;
        return Ok(false);
    };
    let mut items = Vec::new();
    for line in lines {
        let (replaces, rel) = match line.split_once(' ') {
            Some(("=", rel)) => (true, rel),
            Some(("+", rel)) => (false, rel),
            _ => continue,
        };
        let rel = PathBuf::from(rel);
        if !inside(&rel) {
            continue;
        }
        let Ok(dest) = extract::destination(dir, &rel) else {
            continue;
        };
        items.push((
            dest.clone(),
            with_suffix(&dest, ".new"),
            with_suffix(&dest, &format!(".old-{tag}")),
            replaces,
        ));
    }
    undo(&items)?;
    std::fs::remove_file(&path).context("remove the upgrade journal")?;
    Ok(true)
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
    for entry in &entries {
        extract::destination(&opts.dir, &entry.rel)?;
        let name = entry
            .rel
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if reserved_name(&name) {
            bail!(
                "the installer payload has an entry with a name the installer uses for its \
                 own work: {}",
                entry.rel.display()
            );
        }
    }

    std::fs::create_dir_all(&opts.dir).context("create install directory")?;
    if let Err(e) = sys.protect_dir(&opts.dir) {
        p.note(format!(
            "the access list of {} could not be restricted to this account ({e:#}); other \
             accounts of this computer may be able to change the programs in it",
            opts.dir.display()
        ));
    }
    let own_icon = !icon.is_empty() && !entries.iter().any(|e| e.rel == Path::new(ICON_FILE));
    let mut files = read_file_list(&opts.dir);
    for entry in entries.iter().filter(|e| !e.is_dir) {
        add(&mut files, entry.rel.clone());
    }
    add(&mut files, PathBuf::from(UNINSTALLER));
    if own_icon {
        add(&mut files, PathBuf::from(ICON_FILE));
    }

    p.at(20, "Preparing");
    sys.stop_running(&opts.dir);
    // An upgrade that was cut off while it switched files: the previous
    // version is put back first, so that whatever happens next starts from a
    // complete installation.
    if recover(&opts.dir)? {
        p.note("an earlier upgrade had been cut off; it was undone first".to_string());
    }
    let stuck = sweep(&opts.dir, &files);
    if !stuck.is_empty() {
        bail!(
            "{} is in the way of the installer and cannot be removed; nothing was changed. \
             Close {PRODUCT_NAME} and retry, or remove it by hand",
            stuck[0].display()
        );
    }
    // The list is on disk before the files are, so an install that is cut
    // short can still be removed completely.
    write_file_list(&opts.dir, &files)?;

    // First everything is written next to what it will replace. Until the
    // switch below nothing of the installed version has changed.
    let tag = std::process::id();
    let total: u64 = entries.iter().map(|e| e.size).sum::<u64>().max(1);
    let mut done = 0u64;
    let mut staged: Vec<Staged> = Vec::new();
    let me = sys.current_exe()?;
    let uninst = opts.dir.join(UNINSTALLER);
    let staging = (|| -> Result<()> {
        for entry in &entries {
            if entry.is_dir {
                std::fs::create_dir_all(extract::destination(&opts.dir, &entry.rel)?)?;
                continue;
            }
            p.set_step(&format!(
                "Unpacking {}",
                entry.rel.file_name().and_then(|n| n.to_str()).unwrap_or("")
            ));
            let data = extract::read_entry(&mut archive, entry)?;
            staged.push(stage(&opts.dir, &entry.rel, &data, tag)?);
            done += data.len() as u64;
            p.permille
                .store(20 + (done * 800 / total) as u32, Ordering::Relaxed);
        }
        if own_icon {
            staged
                .push(stage(&opts.dir, Path::new(ICON_FILE), icon, tag).context("write the icon")?);
        }
        if me != uninst {
            let image = std::fs::read(&me).context("read the installer")?;
            staged.push(
                stage(&opts.dir, Path::new(UNINSTALLER), &image, tag)
                    .context("copy uninstaller")?,
            );
        }
        Ok(())
    })();
    if let Err(e) = staging {
        discard(&staged);
        return Err(e.context("nothing of the installed version was changed"));
    }

    p.at(860, "Installing");
    commit(&opts.dir, &staged, tag)?;
    let _ = sweep(&opts.dir, &files);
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
    // An upgrade that was cut off: its staged files and backups go with the
    // rest, whichever version they are.
    let _ = recover(dir);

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

/// Deletes the listed files (and the folders they leave empty), the list and
/// the journal; the uninstaller itself goes after it exits.
///
/// A listed path that leads through a link or junction is left alone (audit
/// finding QBQ-S-13): the list is a text file in the install folder, and a
/// folder of the installation that has become a junction must not take the
/// uninstaller somewhere else, least of all into the wallet data folder.
pub fn remove_installed(dir: &Path, files: &[PathBuf]) {
    let files: Vec<PathBuf> = files
        .iter()
        .filter(|f| inside(f) && f.as_os_str() != UNINSTALLER)
        .cloned()
        .collect();
    let _ = sweep(dir, &files);
    let mut removed_from = Vec::new();
    for rel in &files {
        // The same check as for installing: no component, and not the file
        // itself, may be a link.
        let Ok(dest) = extract::destination(dir, rel) else {
            continue;
        };
        let _ = std::fs::remove_file(&dest);
        removed_from.push(dest);
    }
    for mut d in removed_from {
        while d.pop() && d != dir && d.starts_with(dir) {
            // Only a real, empty folder; a link is not ours to remove.
            let is_link = std::fs::symlink_metadata(&d).is_ok_and(|m| m.file_type().is_symlink());
            if is_link || std::fs::remove_dir(&d).is_err() {
                break;
            }
        }
    }
    let _ = std::fs::remove_file(dir.join(JOURNAL));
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
        pub shortcuts: Mutex<Vec<(PathBuf, PathBuf, PathBuf)>>,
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
            icon: &Path,
            _working_dir: &Path,
            link: &Path,
        ) -> Result<()> {
            std::fs::write(link, target.display().to_string())?;
            self.shortcuts.lock().unwrap().push((
                link.to_path_buf(),
                target.to_path_buf(),
                icon.to_path_buf(),
            ));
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
                "qbq-coin.ico",
                "qubiqoin-wallet.exe",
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
             Uninstall QUBIQOIN Wallet.exe\nqbq-coin.ico\n"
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
        let shortcuts = sys.shortcuts.lock().unwrap();
        assert_eq!(shortcuts.len(), 3);
        for (_, _, icon) in shortcuts.iter() {
            assert_eq!(icon, &dir.join(ICON_FILE));
        }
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

    /// The release payload carries the DNA Map's country table in a folder
    /// of its own (lane-windows.ps1): it is installed, listed, upgraded and
    /// removed like every other file, and its folder goes with it.
    #[test]
    fn the_country_table_folder_is_installed_listed_and_removed() {
        let tmp = tempfile::tempdir().unwrap();
        let sys = FakeSystem::new(tmp.path());
        let dir = tmp.path().join("app");
        let table = "geo/dbip-country-lite.csv";
        let v1 = payload(&[
            (WALLET_EXE, b"wallet v1"),
            ("qubiqoind.exe", b"node v1"),
            (table, b"1.0.0.0,1.0.0.255,AU\n"),
        ]);
        install(&options(&dir), &v1, b"", &sys, &progress()).unwrap();
        assert_eq!(
            std::fs::read(dir.join("geo").join("dbip-country-lite.csv")).unwrap(),
            b"1.0.0.0,1.0.0.255,AU\n"
        );
        assert_eq!(
            std::fs::read_to_string(dir.join(FILE_LIST)).unwrap(),
            "qubiqoin-wallet.exe\nqubiqoind.exe\ngeo/dbip-country-lite.csv\n\
             Uninstall QUBIQOIN Wallet.exe\n"
        );
        // The next release brings the next month's table.
        let v2 = payload(&[
            (WALLET_EXE, b"wallet v2"),
            ("qubiqoind.exe", b"node v2"),
            (table, b"1.0.0.0,1.0.0.255,AU\n1.0.1.0,1.0.3.255,CN\n"),
        ]);
        install(&options(&dir), &v2, b"", &sys, &progress()).unwrap();
        assert_eq!(
            std::fs::read(dir.join("geo").join("dbip-country-lite.csv")).unwrap(),
            b"1.0.0.0,1.0.0.255,AU\n1.0.1.0,1.0.3.255,CN\n"
        );
        assert_eq!(read_file_list(&dir).len(), 4, "nothing listed twice");
        assert_eq!(
            tree(&dir),
            [
                "Uninstall QUBIQOIN Wallet.exe",
                "geo/dbip-country-lite.csv",
                "installed-files.txt",
                "qubiqoin-wallet.exe",
                "qubiqoind.exe",
            ],
            "no staged copy or backup of the table is left"
        );
        uninstall(&dir, &v2, &sys, &progress()).unwrap();
        assert_eq!(tree(&dir), ["Uninstall QUBIQOIN Wallet.exe"]);
        assert!(!dir.join("geo").exists(), "the emptied folder goes too");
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

    // ----------------------------------------------- upgrades (QBQ-S-8)

    fn v1() -> Vec<u8> {
        payload(&[
            (WALLET_EXE, b"wallet v1"),
            ("qubiqoind.exe", b"node v1"),
            ("lib/a.dll", b"dll v1"),
        ])
    }

    fn v2() -> Vec<u8> {
        payload(&[
            (WALLET_EXE, b"wallet v2"),
            ("qubiqoind.exe", b"node v2"),
            ("lib/a.dll", b"dll v2"),
            ("qubiqoin-miner.exe", b"miner v2"),
        ])
    }

    fn read(dir: &Path, rel: &str) -> String {
        String::from_utf8_lossy(&std::fs::read(dir.join(rel)).unwrap()).into_owned()
    }

    /// The folder holds exactly the files of version 1, and nothing of an
    /// upgrade: no staged file, no backup, no journal.
    fn assert_is_v1(dir: &Path) {
        assert_eq!(
            tree(dir),
            [
                "Uninstall QUBIQOIN Wallet.exe",
                "installed-files.txt",
                "lib/a.dll",
                "qubiqoin-wallet.exe",
                "qubiqoind.exe",
            ]
        );
        assert_eq!(read(dir, WALLET_EXE), "wallet v1");
        assert_eq!(read(dir, "qubiqoind.exe"), "node v1");
        assert_eq!(read(dir, "lib/a.dll"), "dll v1");
    }

    #[test]
    fn an_upgrade_replaces_every_file_and_leaves_no_working_file() {
        let tmp = tempfile::tempdir().unwrap();
        let sys = FakeSystem::new(tmp.path());
        let dir = tmp.path().join("app");
        install(&options(&dir), &v1(), b"", &sys, &progress()).unwrap();
        assert_is_v1(&dir);
        let p = progress();
        install(&options(&dir), &v2(), b"", &sys, &p).unwrap();
        assert_eq!(
            tree(&dir),
            [
                "Uninstall QUBIQOIN Wallet.exe",
                "installed-files.txt",
                "lib/a.dll",
                "qubiqoin-miner.exe",
                "qubiqoin-wallet.exe",
                "qubiqoind.exe",
            ]
        );
        assert_eq!(read(&dir, WALLET_EXE), "wallet v2");
        assert_eq!(read(&dir, "qubiqoind.exe"), "node v2");
        assert_eq!(read(&dir, "lib/a.dll"), "dll v2");
        assert_eq!(read(&dir, "qubiqoin-miner.exe"), "miner v2");
        assert!(p.notes().is_empty(), "{:?}", p.notes());
    }

    /// Files that differ only in their extension do not get in each other's
    /// way while they wait to be switched.
    #[test]
    fn files_with_one_stem_are_staged_side_by_side() {
        let tmp = tempfile::tempdir().unwrap();
        let sys = FakeSystem::new(tmp.path());
        let dir = tmp.path().join("app");
        let zip = payload(&[
            (WALLET_EXE, b"wallet"),
            ("qubiqoind.exe", b"node program"),
            ("qubiqoind.pdb", b"node symbols"),
            ("qubiqoind", b"node without extension"),
        ]);
        for _ in 0..2 {
            install(&options(&dir), &zip, b"", &sys, &progress()).unwrap();
            assert_eq!(read(&dir, "qubiqoind.exe"), "node program");
            assert_eq!(read(&dir, "qubiqoind.pdb"), "node symbols");
            assert_eq!(read(&dir, "qubiqoind"), "node without extension");
        }
    }

    /// A failure while the new files are being written: the installed
    /// version was not touched and nothing of the new one stays.
    #[test]
    fn a_failure_before_the_switch_changes_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let sys = FakeSystem::new(tmp.path());
        let dir = tmp.path().join("app");
        install(&options(&dir), &v1(), b"", &sys, &progress()).unwrap();
        // The new miner cannot be written: a folder has its name.
        std::fs::create_dir(dir.join("qubiqoin-miner.exe")).unwrap();
        let error = install(&options(&dir), &v2(), b"", &sys, &progress()).unwrap_err();
        assert!(
            format!("{error:#}").contains("nothing of the installed version was changed"),
            "{error:#}"
        );
        std::fs::remove_dir(dir.join("qubiqoin-miner.exe")).unwrap();
        // The list already names the file that was to come (so that a cut
        // short install can be removed completely); the files are version 1.
        assert_eq!(read(&dir, WALLET_EXE), "wallet v1");
        assert_eq!(read(&dir, "qubiqoind.exe"), "node v1");
        assert_eq!(read(&dir, "lib/a.dll"), "dll v1");
        assert_eq!(
            tree(&dir),
            [
                "Uninstall QUBIQOIN Wallet.exe",
                "installed-files.txt",
                "lib/a.dll",
                "qubiqoin-wallet.exe",
                "qubiqoind.exe",
            ]
        );
        // The same upgrade then goes through.
        install(&options(&dir), &v2(), b"", &sys, &progress()).unwrap();
        assert_eq!(read(&dir, "qubiqoind.exe"), "node v2");
    }

    /// A failure in the middle of the switch (here: a file another program
    /// holds open cannot be moved aside): the files that were already
    /// switched are switched back.
    #[cfg(windows)]
    #[test]
    fn a_failure_during_the_switch_is_undone_at_once() {
        use std::os::windows::fs::OpenOptionsExt as _;
        let tmp = tempfile::tempdir().unwrap();
        let sys = FakeSystem::new(tmp.path());
        let dir = tmp.path().join("app");
        install(&options(&dir), &v1(), b"", &sys, &progress()).unwrap();
        // Another program holds the node open and allows nobody to move it.
        // The wallet comes before it in the payload and is switched first.
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(dir.join("qubiqoind.exe"))
            .unwrap();
        let error = install(&options(&dir), &v2(), b"", &sys, &progress()).unwrap_err();
        let text = format!("{error:#}");
        assert!(text.contains("the previous version was put back"), "{text}");
        assert!(text.contains("is in use"), "{text}");
        drop(held);
        assert_is_v1(&dir);
        install(&options(&dir), &v2(), b"", &sys, &progress()).unwrap();
        assert_eq!(read(&dir, WALLET_EXE), "wallet v2");
    }

    /// A switch that was cut off (power loss, a killed process): the folder
    /// is left exactly as the switch leaves it at each of its steps, and the
    /// next run of the installer puts version 1 back.
    #[test]
    fn a_switch_that_was_cut_off_is_undone_by_the_next_run() {
        // What the switch does, step by step, for three files: the wallet
        // (replaced), the node (replaced), the miner (new).
        type Step = fn(&Path);
        let steps: [Step; 7] = [
            |d| std::fs::rename(d.join(WALLET_EXE), d.join("qubiqoin-wallet.exe.old-77")).unwrap(),
            |d| std::fs::rename(d.join("qubiqoin-wallet.exe.new"), d.join(WALLET_EXE)).unwrap(),
            |d| std::fs::rename(d.join("qubiqoind.exe"), d.join("qubiqoind.exe.old-77")).unwrap(),
            |d| std::fs::rename(d.join("qubiqoind.exe.new"), d.join("qubiqoind.exe")).unwrap(),
            |d| std::fs::rename(d.join("lib/a.dll"), d.join("lib/a.dll.old-77")).unwrap(),
            |d| std::fs::rename(d.join("lib/a.dll.new"), d.join("lib/a.dll")).unwrap(),
            |d| {
                std::fs::rename(
                    d.join("qubiqoin-miner.exe.new"),
                    d.join("qubiqoin-miner.exe"),
                )
                .unwrap()
            },
        ];
        for cut_after in 0..=steps.len() {
            let tmp = tempfile::tempdir().unwrap();
            let sys = FakeSystem::new(tmp.path());
            let dir = tmp.path().join("app");
            install(&options(&dir), &v1(), b"", &sys, &progress()).unwrap();
            // Everything staged and the journal written, as `install` does
            // before the first rename.
            for (name, content) in [
                ("qubiqoin-wallet.exe.new", "wallet v2"),
                ("qubiqoind.exe.new", "node v2"),
                ("lib/a.dll.new", "dll v2"),
                ("qubiqoin-miner.exe.new", "miner v2"),
            ] {
                std::fs::write(dir.join(name), content).unwrap();
            }
            std::fs::write(
                dir.join(JOURNAL),
                "qubiqoin-setup-journal 1\ntag 77\n= qubiqoin-wallet.exe\n= qubiqoind.exe\n\
                 = lib/a.dll\n+ qubiqoin-miner.exe\n",
            )
            .unwrap();
            for step in &steps[..cut_after] {
                step(&dir);
            }
            if cut_after == 2 {
                // In between, the folder really is a mix of two versions.
                assert_eq!(read(&dir, WALLET_EXE), "wallet v2");
                assert_eq!(read(&dir, "qubiqoind.exe"), "node v1");
            }
            assert!(recover(&dir).unwrap(), "cut after step {cut_after}");
            assert_is_v1(&dir);
            assert!(!recover(&dir).unwrap(), "nothing left to undo");
        }

        // Through the installer: the next run undoes the cut-off upgrade,
        // says so, and then installs.
        let tmp = tempfile::tempdir().unwrap();
        let sys = FakeSystem::new(tmp.path());
        let dir = tmp.path().join("app");
        install(&options(&dir), &v1(), b"", &sys, &progress()).unwrap();
        std::fs::write(dir.join("qubiqoind.exe.new"), "node v2").unwrap();
        std::fs::write(
            dir.join(JOURNAL),
            "qubiqoin-setup-journal 1\ntag 77\n= qubiqoin-wallet.exe\n= qubiqoind.exe\n",
        )
        .unwrap();
        std::fs::rename(dir.join(WALLET_EXE), dir.join("qubiqoin-wallet.exe.old-77")).unwrap();
        std::fs::write(dir.join(WALLET_EXE), "wallet v2").unwrap();
        let p = progress();
        install(&options(&dir), &v2(), b"", &sys, &p).unwrap();
        assert_eq!(
            p.notes(),
            ["an earlier upgrade had been cut off; it was undone first"]
        );
        assert_eq!(read(&dir, WALLET_EXE), "wallet v2");
        assert!(!dir.join(JOURNAL).exists());
        assert!(!dir.join("qubiqoin-wallet.exe.old-77").exists());
        // Uninstalling a folder with a cut-off upgrade leaves nothing of it.
        std::fs::write(dir.join("qubiqoind.exe.new"), "node v3").unwrap();
        std::fs::write(
            dir.join(JOURNAL),
            "qubiqoin-setup-journal 1\ntag 78\n= qubiqoind.exe\n",
        )
        .unwrap();
        uninstall(&dir, &v2(), &sys, &progress()).unwrap();
        assert_eq!(tree(&dir), ["Uninstall QUBIQOIN Wallet.exe"]);
    }

    /// The journal is a text file in the install folder. Whatever it says, it
    /// can only ever name files inside the folder, and never through a link.
    #[test]
    fn a_journal_cannot_point_out_of_the_install_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let sys = FakeSystem::new(tmp.path());
        let dir = tmp.path().join("app");
        install(&options(&dir), &v1(), b"", &sys, &progress()).unwrap();
        let outside = tmp.path().join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("precious.txt"), b"mine").unwrap();
        std::fs::write(outside.join("precious.txt.old-5"), b"an old copy").unwrap();
        std::fs::write(tmp.path().join("above.txt"), b"mine").unwrap();
        let hostile = format!(
            "qubiqoin-setup-journal 1\ntag 5\n+ ../above.txt\n= ../outside/precious.txt\n\
             + {}\n= /etc/passwd\n+ \n= .\n",
            outside.join("precious.txt").display()
        );
        std::fs::write(dir.join(JOURNAL), hostile).unwrap();
        assert!(recover(&dir).unwrap());
        assert_eq!(
            std::fs::read(outside.join("precious.txt")).unwrap(),
            b"mine"
        );
        assert!(outside.join("precious.txt.old-5").exists());
        assert!(tmp.path().join("above.txt").exists());
        assert_is_v1(&dir);
        // Something that is not a journal is removed and nothing is undone.
        for garbage in [
            "",
            "garbage\n",
            "qubiqoin-setup-journal 2\ntag 5\n",
            "qubiqoin-setup-journal 1\ntag x\n",
        ] {
            std::fs::write(dir.join(JOURNAL), garbage).unwrap();
            assert!(!recover(&dir).unwrap(), "{garbage:?}");
            assert!(!dir.join(JOURNAL).exists());
            assert_is_v1(&dir);
        }
    }

    #[test]
    fn the_installers_working_names_are_not_payload_names() {
        for name in [
            "installed-files.txt",
            "INSTALLED-FILES.TXT",
            "upgrade-journal.txt",
            "qubiqoind.exe.new",
            "qubiqoind.NEW",
            "qubiqoind.exe.old-1",
            "qubiqoind.old-4242",
        ] {
            assert!(reserved_name(name), "{name}");
            let tmp = tempfile::tempdir().unwrap();
            let sys = FakeSystem::new(tmp.path());
            let dir = tmp.path().join("app");
            let zip = payload(&[(WALLET_EXE, b"wallet"), (name, b"x")]);
            let error = install(&options(&dir), &zip, b"", &sys, &progress()).unwrap_err();
            assert!(error.to_string().contains("own work"), "{name}: {error}");
            assert!(!dir.exists(), "{name}: nothing was created");
        }
        for name in [
            WALLET_EXE, "news.txt", "renew", "a.old", "a.old-", "a.old-x1", "new",
        ] {
            assert!(!reserved_name(name), "{name}");
        }
    }

    /// What the installer could not do without stopping is kept for the user.
    #[test]
    fn a_folder_that_cannot_be_protected_is_noted_not_fatal() {
        struct Unprotectable(FakeSystem);
        impl System for Unprotectable {
            fn protect_dir(&self, _: &Path) -> Result<()> {
                bail!("no access lists on this drive")
            }
            fn desktop_dir(&self) -> Option<PathBuf> {
                self.0.desktop_dir()
            }
            fn legacy_desktop_dir(&self) -> Option<PathBuf> {
                self.0.legacy_desktop_dir()
            }
            fn programs_dir(&self) -> Option<PathBuf> {
                self.0.programs_dir()
            }
            fn data_dir(&self) -> Option<PathBuf> {
                self.0.data_dir()
            }
            fn current_exe(&self) -> Result<PathBuf> {
                self.0.current_exe()
            }
            fn stop_running(&self, dir: &Path) {
                self.0.stop_running(dir)
            }
            fn create_shortcut(&self, a: &Path, b: &Path, c: &Path, d: &Path) -> Result<()> {
                self.0.create_shortcut(a, b, c, d)
            }
            fn register(&self, entry: &UninstallEntry) -> Result<()> {
                self.0.register(entry)
            }
            fn unregister(&self) {
                self.0.unregister()
            }
            fn remove_uninstaller_later(&self, dir: &Path) {
                self.0.remove_uninstaller_later(dir)
            }
        }
        let tmp = tempfile::tempdir().unwrap();
        let sys = Unprotectable(FakeSystem::new(tmp.path()));
        let dir = tmp.path().join("app");
        let p = progress();
        install(&options(&dir), &v1(), b"", &sys, &p).unwrap();
        assert_is_v1(&dir);
        let notes = p.notes();
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(notes[0].contains("could not be restricted"), "{notes:?}");
        assert!(
            notes[0].contains("no access lists on this drive"),
            "{notes:?}"
        );
    }

    /// Audit finding QBQ-S-13, beyond the auditor's test: the folder of a
    /// listed file is a junction, and so is the place of a listed file.
    #[test]
    fn uninstall_never_deletes_or_sweeps_through_a_link() {
        let tmp = tempfile::tempdir().unwrap();
        let sys = FakeSystem::new(tmp.path());
        let outside = tmp.path().join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        for name in [
            "a.dll",
            "a.dll.new",
            "a.dll.old-9",
            "a.new",
            "a.old-9",
            "mine.txt",
        ] {
            std::fs::write(outside.join(name), b"mine").unwrap();
        }
        let dir = tmp.path().join("app");
        install(&options(&dir), &v1(), b"", &sys, &progress()).unwrap();
        std::fs::remove_dir_all(dir.join("lib")).unwrap();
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
        let before = tree(&outside);
        assert_eq!(before.len(), 6);
        uninstall(&dir, &v1(), &sys, &progress()).unwrap();
        assert_eq!(
            tree(&outside),
            before,
            "nothing behind the link was touched"
        );
        // The files of the installation itself are gone; the link stays where
        // it is, as something the installer did not put there.
        assert!(!dir.join(WALLET_EXE).exists());
        assert!(!dir.join("qubiqoind.exe").exists());
        assert!(std::fs::symlink_metadata(&link).is_ok());
    }

    // ------------------------------------- the folder chosen in the window

    fn choose(chosen: &Path, sys: &FakeSystem) -> std::result::Result<Choice, String> {
        check_choice(chosen, sys.data_dir().as_deref(), &[], true)
    }

    #[test]
    fn the_window_accepts_a_new_an_empty_and_an_installed_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let sys = FakeSystem::new(tmp.path());
        // A folder that does not exist yet: checked by really creating it,
        // and gone again afterwards.
        let new = tmp.path().join("D").join("Apps").join("Wallet");
        assert_eq!(
            choose(&new, &sys),
            Ok(Choice {
                dir: new.clone(),
                existing: false
            })
        );
        assert!(
            !tmp.path().join("D").exists(),
            "the check left nothing behind"
        );
        // An empty folder stays empty.
        let empty = tmp.path().join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        assert_eq!(choose(&empty, &sys).unwrap().dir, empty);
        assert!(tree(&empty).is_empty());
        // A folder with other files gets a folder of its own inside, which
        // is not created by the check.
        let busy = tmp.path().join("Documents");
        std::fs::create_dir_all(&busy).unwrap();
        std::fs::write(busy.join("thesis.docx"), b"mine").unwrap();
        assert_eq!(
            choose(&busy, &sys),
            Ok(Choice {
                dir: busy.join(PRODUCT_NAME),
                existing: false
            })
        );
        assert_eq!(tree(&busy), ["thesis.docx"]);
        // An installation of ours is updated where it is.
        let installed = tmp.path().join("Apps").join("QUBIQOIN");
        install(&options(&installed), &v1(), b"", &sys, &progress()).unwrap();
        assert_eq!(
            choose(&installed, &sys),
            Ok(Choice {
                dir: installed.clone(),
                existing: true
            })
        );
        assert_is_v1(&installed);
    }

    #[test]
    fn the_window_says_in_plain_words_why_a_folder_cannot_be_used() {
        let tmp = tempfile::tempdir().unwrap();
        let sys = FakeSystem::new(tmp.path());
        let refused = |chosen: &Path, words: &str| {
            let why = choose(chosen, &sys).unwrap_err();
            assert!(why.contains(words), "{}: {why}", chosen.display());
            assert!(why.ends_with('.'), "a sentence: {why}");
        };
        refused(Path::new(""), "Choose a folder");
        refused(Path::new("Apps\\QUBIQOIN"), "not a complete path");
        std::fs::write(tmp.path().join("a-file"), b"x").unwrap();
        refused(&tmp.path().join("a-file"), "is a file");
        // The subfolder the installer would use is taken by something else.
        let busy = tmp.path().join("busy");
        std::fs::create_dir_all(busy.join(PRODUCT_NAME)).unwrap();
        std::fs::write(busy.join("mine.txt"), b"mine").unwrap();
        std::fs::write(busy.join(PRODUCT_NAME).join("other.txt"), b"mine").unwrap();
        refused(&busy, "already holds other files");
        std::fs::remove_file(busy.join(PRODUCT_NAME).join("other.txt")).unwrap();
        std::fs::remove_dir(busy.join(PRODUCT_NAME)).unwrap();
        std::fs::write(busy.join(PRODUCT_NAME), b"a file with that name").unwrap();
        refused(&busy, "is a file");
        // The wallet data folder, inside it and around it.
        let data = sys.data_dir().unwrap();
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("main.wallet"), b"keys").unwrap();
        for dir in [
            data.clone(),
            data.join("programs"),
            data.join("a").join("b"),
        ] {
            refused(&dir, "Your wallets are kept in");
        }
        assert_eq!(tree(&data), ["main.wallet"]);
        // Folders that Windows manages itself, on any drive.
        refused(
            &tmp.path().join("$RECYCLE.BIN").join("x"),
            "Windows manages",
        );
        refused(
            &tmp.path().join("System Volume Information"),
            "Windows manages",
        );
        // A drive that does not exist.
        if let Some(letter) = (b'D'..=b'Z')
            .rev()
            .map(|l| format!("{}:\\", l as char))
            .find(|d| cfg!(windows) && !Path::new(d).exists())
        {
            refused(&Path::new(&letter).join("QUBIQOIN"), "cannot be found");
        }
        // Nothing of the checks is left anywhere.
        assert!(!tmp.path().join("$RECYCLE.BIN").exists());
    }

    #[test]
    fn system_folders_come_from_the_environment_and_are_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let windows = tmp.path().join("Windows");
        let programs = tmp.path().join("Program Files");
        let vars = |name: &str| -> Option<std::ffi::OsString> {
            match name {
                "SystemRoot" => Some(windows.clone().into()),
                // The same folder again, in other letters: listed once.
                "windir" => Some(windows.display().to_string().to_uppercase().into()),
                "ProgramFiles" => Some(programs.clone().into()),
                // Not a full path: ignored.
                "TEMP" => Some("relative\\temp".into()),
                _ => None,
            }
        };
        let system = system_folders(vars);
        assert_eq!(
            system.iter().map(|f| f.dir.clone()).collect::<Vec<_>>(),
            [windows.clone(), programs.clone()]
        );
        let sys = FakeSystem::new(tmp.path());
        let check = |p: &Path| check_choice(p, sys.data_dir().as_deref(), &system, true);
        let why = check(&windows.join("QUBIQOIN")).unwrap_err();
        assert!(why.contains("part of Windows itself"), "{why}");
        std::fs::create_dir_all(&programs).unwrap();
        std::fs::write(programs.join("other.exe"), b"x").unwrap();
        // A folder with other files: the subfolder would be inside it too.
        let why = check(&programs).unwrap_err();
        assert!(why.contains("administrator rights"), "{why}");
        assert!(check(&tmp.path().join("Program Files (mine)")).is_ok());
        // The real environment of this computer has at least the Windows folder.
        if cfg!(windows) {
            let real = system_folders(|n| std::env::var_os(n));
            assert!(real.iter().any(|f| f.why.contains("Windows")), "{real:?}");
            let default = default_dir(std::env::var_os("LOCALAPPDATA").map(PathBuf::from));
            for f in &real {
                assert!(
                    !is_same_or_inside(&default, &f.dir),
                    "the default folder {} is inside {}",
                    default.display(),
                    f.dir.display()
                );
            }
        }
    }

    /// A folder this account may not write to. The access list is changed
    /// with `icacls` for the test and put back afterwards.
    #[cfg(windows)]
    #[test]
    fn a_folder_this_account_cannot_write_to_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let sys = FakeSystem::new(tmp.path());
        let locked = tmp.path().join("locked");
        std::fs::create_dir_all(&locked).unwrap();
        let icacls = |args: &[&str]| {
            let system = PathBuf::from(
                std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()),
            );
            let out = std::process::Command::new(system.join("System32\\icacls.exe"))
                .arg(&locked)
                .args(args)
                .output()
                .unwrap();
            assert!(out.status.success(), "{out:?}");
        };
        // Everyone, this account included, may not add files or folders.
        icacls(&["/deny", "*S-1-1-0:(WD,AD)", "/Q"]);
        let result = choose(&locked, &sys);
        let without_writing = check_choice(&locked, sys.data_dir().as_deref(), &[], false);
        icacls(&["/remove:d", "*S-1-1-0", "/Q"]);
        let why = result.unwrap_err();
        assert!(why.contains("does not let this account write"), "{why}");
        assert!(
            without_writing.is_ok(),
            "the check while typing writes nothing"
        );
        assert!(tree(&locked).is_empty());
    }

    /// Wherever the programs were installed, the uninstall entry, the
    /// uninstaller and every later update use that folder.
    #[test]
    fn a_chosen_folder_is_what_windows_and_later_updates_are_told() {
        let tmp = tempfile::tempdir().unwrap();
        let sys = FakeSystem::new(tmp.path());
        let chosen = tmp.path().join("Games & Apps").join("QUBIQOIN");
        let choice = choose(&chosen, &sys).unwrap();
        install(&options(&choice.dir), &v1(), b"", &sys, &progress()).unwrap();
        let entry = sys.registered.lock().unwrap().clone().unwrap();
        assert_eq!(entry.install_location, chosen);
        assert_eq!(
            entry.uninstall_string,
            format!("\"{}\" --uninstall", chosen.join(UNINSTALLER).display())
        );
        assert!(
            is_ours(&chosen),
            "the uninstaller finds its folder by itself"
        );
        // The wallet's update runs `--silent --dir <its own folder>`: the
        // installation is updated in place, even with a file of the user in
        // it, and never moved into a subfolder.
        std::fs::write(chosen.join("notes.txt"), b"mine").unwrap();
        assert_eq!(install_dir(&chosen), chosen);
        install(
            &options(&install_dir(&chosen)),
            &v2(),
            b"",
            &sys,
            &progress(),
        )
        .unwrap();
        assert_eq!(read(&chosen, WALLET_EXE), "wallet v2");
        assert!(!chosen.join(PRODUCT_NAME).exists());
        assert_eq!(
            sys.registered
                .lock()
                .unwrap()
                .clone()
                .unwrap()
                .install_location,
            chosen
        );
        uninstall(&chosen, &v2(), &sys, &progress()).unwrap();
        assert_eq!(
            tree(&chosen),
            ["Uninstall QUBIQOIN Wallet.exe", "notes.txt"]
        );
    }
}
