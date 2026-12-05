//! Automatic update of the node (DNA).
//!
//! Verifying a release is the work of `qubiqoin-update`, with the release key
//! compiled into it; nothing here can name another key or another source.
//! This module decides when to look (the schedule of
//! `qubiqoin_update::schedule`), takes the node out of the verified archive,
//! checks that the new program starts, and replaces the running program.
//! `docs/spec/releases-and-upgrades.md`, section 19, is the description.
//!
//! Three ways a node is installed, three ways it is updated:
//!
//! * **Part of the desktop wallet on Windows** (an `installed-files.txt` of
//!   the QUBIQOIN installer next to the program, and the wallet starts it
//!   with `--auto-update off`): the wallet's installer replaces the node
//!   together with the wallet. The node never replaces itself there.
//! * **A program the node may replace** (its folder is writable by the
//!   account it runs under: a node unpacked by hand on Windows or Linux): the
//!   node checks by itself ([`agent`]), and replaces and restarts itself.
//! * **A package on Linux** (`/usr/bin/qubiqoind` from the .deb, or
//!   `/usr/local/bin/qubiqoind` from `deploy/server/04-node.sh`): the
//!   program belongs to root and the node runs unprivileged, so it cannot
//!   and does not replace itself. The root-owned `qubiqoin-update.timer`
//!   runs `qubiqoind self-update` ([`command`]), which does.
//!
//! In every case nothing is downloaded or replaced by a build without the
//! production release key ([`key_permits`]).

pub mod agent;
pub mod archive;
pub mod command;
pub mod probe;
pub mod replace;

use qubiqoin_update::digest::Digests;
use qubiqoin_update::transport::Transport;
use qubiqoin_update::{Platform, SequenceStore, TrustRootKind, Updater, VerifiedRelease, Version};
use std::io::{Seek as _, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The exit status of a node that stopped cleanly to be started again in
/// its new version. `qubiqoind.service` restarts on it
/// (`RestartForceExitStatus=75`) and counts it as a clean exit
/// (`SuccessExitStatus=75`). 75 is `EX_TEMPFAIL` of `sysexits.h`.
pub const UPDATE_RESTART_EXIT: i32 = 75;
/// The list the Windows installer writes into every folder it installs.
pub const WALLET_INSTALLATION_LIST: &str = "installed-files.txt";
/// Name prefix of the folder a new program is staged in, next to the
/// program it replaces.
pub const STAGE_PREFIX: &str = ".qubiqoind-update-";
/// The file in the state folder that records the failed attempts of one
/// version here ([`Failures`]).
pub const FAILED_VERSION_FILE: &str = "failed-version";
/// Failed attempts of one manifest before it is held for [`HELD_FOR`].
pub const MAX_ATTEMPTS: u32 = 3;
/// The wait after the first and after the second failed attempt.
pub const RETRY_AFTER: [Duration; 2] = [Duration::from_secs(3600), Duration::from_secs(6 * 3600)];
/// How long a manifest is not tried again after [`MAX_ATTEMPTS`] failures.
/// A newer signed manifest (another one for the same version included, such
/// as a re-issue) ends the hold at once.
pub const HELD_FOR: Duration = Duration::from_secs(7 * 86_400);
/// A mandatory release is never held for long: it is tried again this long
/// after every failure.
pub const MANDATORY_RETRY_AFTER: Duration = Duration::from_secs(6 * 3600);

/// The failed attempts to install one manifest here: a trial start that
/// failed, or a restarted node that did not confirm (QBQ-A2-2). In
/// [`FAILED_VERSION_FILE`]:
///
/// ```text
/// qubiqoin-failed-version 2
/// version 1.2.3
/// manifest <SHA3-256 of the manifest, 64 hexadecimal digits>
/// failures 2
/// last 1800000000
/// ```
///
/// The one-line file of earlier builds (the version alone) reads as one
/// failure of that version long ago.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failures {
    pub version: Version,
    /// `None` for the file of an earlier build: any manifest of the version.
    pub manifest: Option<[u8; 32]>,
    pub count: u32,
    /// Unix seconds.
    pub last: u64,
}

impl Failures {
    pub fn load(state_dir: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(state_dir.join(FAILED_VERSION_FILE)).ok()?;
        let mut lines = text.lines();
        let first = lines.next()?.trim();
        if first != "qubiqoin-failed-version 2" {
            return Some(Failures {
                version: Version::parse(first).ok()?,
                manifest: None,
                count: 1,
                last: 0,
            });
        }
        let mut field = |name: &str| -> Option<String> {
            Some(
                lines
                    .next()?
                    .strip_prefix(name)?
                    .strip_prefix(' ')?
                    .to_string(),
            )
        };
        let version = Version::parse(&field("version")?).ok()?;
        let manifest: [u8; 32] = hex::decode(field("manifest")?).ok()?.try_into().ok()?;
        Some(Failures {
            version,
            manifest: Some(manifest),
            count: field("failures")?.parse().ok()?,
            last: field("last")?.parse().ok()?,
        })
    }

    /// Records one more failed attempt of `version` under the manifest
    /// `digest` at `now`; the count starts again for another manifest.
    pub fn record(state_dir: &Path, version: &Version, digest: [u8; 32], now: u64) -> Self {
        let count = match Self::load(state_dir) {
            Some(f) if f.version == *version && f.manifest == Some(digest) => {
                f.count.saturating_add(1)
            }
            _ => 1,
        };
        let f = Failures {
            version: version.clone(),
            manifest: Some(digest),
            count,
            last: now,
        };
        let _ = std::fs::write(
            state_dir.join(FAILED_VERSION_FILE),
            format!(
                "qubiqoin-failed-version 2\nversion {}\nmanifest {}\nfailures {}\nlast {}\n",
                f.version,
                hex::encode(digest),
                f.count,
                f.last
            ),
        );
        f
    }

    /// After a successful installation.
    pub fn clear(state_dir: &Path) {
        let _ = std::fs::remove_file(state_dir.join(FAILED_VERSION_FILE));
    }

    /// Until when (Unix seconds) the manifest `digest` of `version` is not
    /// tried here; `None`: it may be tried now.
    pub fn holds(
        &self,
        version: &Version,
        digest: [u8; 32],
        mandatory: bool,
        now: u64,
    ) -> Option<u64> {
        if self.version != *version || self.manifest.is_some_and(|m| m != digest) {
            return None;
        }
        let wait = if mandatory {
            MANDATORY_RETRY_AFTER
        } else if self.count < MAX_ATTEMPTS {
            RETRY_AFTER[(self.count.max(1) - 1) as usize]
        } else {
            HELD_FOR
        };
        let until = self.last.saturating_add(wait.as_secs());
        (now < until).then_some(until)
    }
}

/// Unix seconds now.
pub fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// What the node does about updates (`--auto-update`,
/// `QUBIQOIN_AUTO_UPDATE`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, clap::ValueEnum)]
pub enum Mode {
    /// Check, download, verify, install and restart. The default.
    #[default]
    Install,
    /// Check and say so in the log; install nothing.
    Notify,
    /// Do not check.
    Off,
}

/// `--update-interval`: minutes between checks (at least 15), or `off`.
pub fn parse_interval(text: &str) -> Result<Option<Duration>, String> {
    let text = text.trim();
    if text.eq_ignore_ascii_case("off") {
        return Ok(None);
    }
    let minutes: u64 = text
        .parse()
        .map_err(|_| format!("--update-interval {text:?}: give minutes (15 or more) or off"))?;
    let interval = Duration::from_secs(minutes.saturating_mul(60));
    if interval < qubiqoin_update::schedule::CHECK_INTERVAL {
        return Err(format!(
            "--update-interval {minutes}: the shortest interval is {} minutes",
            qubiqoin_update::schedule::CHECK_INTERVAL.as_secs() / 60
        ));
    }
    Ok(qubiqoin_update::schedule::clamp_interval(Some(interval)))
}

/// The file name of a program of the release on this system.
pub fn program_file(stem: &str) -> String {
    if cfg!(windows) {
        format!("{stem}.exe")
    } else {
        stem.to_string()
    }
}

/// The release file a node on this system updates from, if there is one.
pub fn platform() -> Option<Platform> {
    if cfg!(all(windows, target_arch = "x86_64")) {
        Some(Platform::WindowsX64Portable)
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some(Platform::LinuxX64Tar)
    } else {
        None
    }
}

/// Only the production release key lets the node replace a program.
pub fn key_permits(kind: TrustRootKind) -> Result<(), String> {
    match kind {
        TrustRootKind::Production => Ok(()),
        // The public TEST key: only in the unit tests of this crate, where
        // the programs are files of the test.
        TrustRootKind::TestOnly if cfg!(test) => Ok(()),
        TrustRootKind::TestOnly => {
            Err("this build trusts the public TEST release key: it never replaces a program".into())
        }
        TrustRootKind::None => {
            Err("this build has no release key: it never checks for or installs updates".into())
        }
    }
}

pub fn update_network(n: qubiqoin_core::Network) -> qubiqoin_update::Network {
    match n {
        qubiqoin_core::Network::Mainnet => qubiqoin_update::Network::Mainnet,
        qubiqoin_core::Network::Testnet => qubiqoin_update::Network::Testnet,
        qubiqoin_core::Network::Devnet => qubiqoin_update::Network::Devnet,
    }
}

/// Whether `program` is part of a desktop wallet installation, which only
/// the wallet's installer updates.
pub fn in_wallet_installation(program: &Path) -> bool {
    program
        .parent()
        .is_some_and(|d| d.join(WALLET_INSTALLATION_LIST).is_file())
}

/// Whether this process can create files in `dir` (the test file is
/// removed at once).
pub fn can_write_dir(dir: &Path) -> bool {
    let probe = dir.join(format!(
        "{STAGE_PREFIX}write-{:016x}",
        rand::random::<u64>()
    ));
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// Creates `dir` readable by its owner only (Unix mode 0700).
pub fn private_dir(dir: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)
}

/// One program taken out of the verified archive.
#[derive(Debug)]
pub struct StagedProgram {
    /// The installed program it replaces.
    pub target: PathBuf,
    /// The new program, in the staging folder.
    pub staged: PathBuf,
    /// Length and hashes recorded when it was taken out of the archive; it
    /// is compared with them again immediately before it runs.
    pub digests: Digests,
}

/// A verified release, taken out and checked, ready to replace the running
/// programs. The staging folder is removed when this is dropped.
#[derive(Debug)]
pub struct Staged {
    pub dir: PathBuf,
    pub version: Version,
    pub mandatory: bool,
    /// SHA3-256 of the manifest it was verified under ([`Failures`]).
    pub manifest_digest: [u8; 32],
    /// The node first, then the miner if it is replaced too.
    pub programs: Vec<StagedProgram>,
}

impl Drop for Staged {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Why a release could not be staged.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum StageError {
    #[error("{0}")]
    Refused(String),
    #[error("download: {0}")]
    Download(String),
    #[error("the release file: {0}")]
    Extract(String),
    /// The new program did not pass its check. It counts as a failed
    /// attempt ([`Failures`]).
    #[error("the new program failed its check: {0}")]
    Probe(String),
}

/// Removes staging folders of earlier attempts next to `program`.
fn remove_old_stages(program_dir: &Path) {
    let Ok(entries) = std::fs::read_dir(program_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let random = name.strip_prefix(STAGE_PREFIX).unwrap_or("");
        if random.len() == 32 && random.bytes().all(|b| b.is_ascii_hexdigit()) {
            let path = entry.path();
            let is_link =
                std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink());
            if is_link {
                let _ = std::fs::remove_file(&path).or_else(|_| std::fs::remove_dir(&path));
            } else {
                let _ = std::fs::remove_dir_all(&path);
            }
        }
    }
}

/// Downloads and verifies the file of `release` into `downloads`, takes
/// the node (and `qubiqoin-miner`, if `with_miner` and it is installed next
/// to the node) out of it into a new staging folder next to `program`, and
/// runs the new node through `prober`. Nothing installed is changed.
pub fn stage<T: Transport, S: SequenceStore>(
    updater: &Updater<T, S>,
    release: &VerifiedRelease,
    downloads: &Path,
    program: &Path,
    network: &str,
    prober: &dyn probe::Prober,
    with_miner: bool,
) -> Result<Staged, StageError> {
    key_permits(qubiqoin_update::trust_root_kind()).map_err(StageError::Refused)?;
    let program_dir = program
        .parent()
        .ok_or_else(|| StageError::Refused("the program has no folder".into()))?;
    private_dir(downloads).map_err(|e| StageError::Download(e.to_string()))?;
    let file = updater
        .download(release, downloads)
        .map_err(|e| StageError::Download(e.to_string()))?;
    // From here the archive is read through the handle it was verified
    // through; on Windows nobody can change it until `held` is dropped.
    let held = file
        .hold()
        .map_err(|e| StageError::Download(e.to_string()))?;
    remove_old_stages(program_dir);
    let dir = program_dir.join(format!("{STAGE_PREFIX}{:032x}", rand::random::<u128>()));
    private_dir(&dir).map_err(|e| StageError::Extract(format!("{}: {e}", dir.display())))?;
    let mut staged = Staged {
        dir,
        version: release.version().clone(),
        mandatory: release.mandatory(),
        manifest_digest: release.manifest_digest(),
        programs: Vec::new(),
    };
    let platform = release.asset().platform;
    let inside_name = |stem: &str| {
        if platform == Platform::WindowsX64Portable {
            format!("{stem}.exe")
        } else {
            stem.to_string()
        }
    };
    let mut wanted = vec![(inside_name("qubiqoind"), program.to_path_buf())];
    let miner = program_dir.join(program_file("qubiqoin-miner"));
    if with_miner && miner.is_file() {
        wanted.push((inside_name("qubiqoin-miner"), miner));
    }
    for (inside, target) in wanted {
        let Some(file_name) = target.file_name() else {
            return Err(StageError::Refused("a program without a name".into()));
        };
        let dest = staged.dir.join(file_name);
        let mut reader = held.file();
        reader
            .seek(SeekFrom::Start(0))
            .map_err(|e| StageError::Extract(e.to_string()))?;
        let digests = match platform {
            Platform::LinuxX64Tar => archive::extract_from_tar_gz(&mut reader, &inside, &dest),
            #[cfg(windows)]
            Platform::WindowsX64Portable => archive::extract_from_zip(held.file(), &inside, &dest),
            other => {
                return Err(StageError::Extract(format!(
                    "a {other} file holds no program this node can take out"
                )));
            }
        }
        .map_err(|e| StageError::Extract(e.to_string()))?;
        staged.programs.push(StagedProgram {
            target,
            staged: dest,
            digests,
        });
    }
    drop(held);
    let node = &staged.programs[0];
    let run = replace::hold_verified(&node.staged, &node.digests).map_err(StageError::Extract)?;
    prober
        .probe(run.path(), &staged.version, network)
        .map_err(StageError::Probe)?;
    drop(run);
    Ok(staged)
}

/// Puts every staged program in the place of the installed one, each
/// verified once more first. If one fails, those already replaced are put
/// back and nothing is left changed.
pub fn install_staged(staged: &Staged) -> Result<Vec<replace::Swap>, String> {
    let mut swaps = Vec::new();
    for p in &staged.programs {
        let checked = replace::hold_verified(&p.staged, &p.digests).map(drop);
        match checked.and_then(|()| replace::install(&p.staged, &p.target)) {
            Ok(swap) => swaps.push(swap),
            Err(e) => {
                let _ = rollback(&swaps);
                return Err(e);
            }
        }
    }
    Ok(swaps)
}

/// Puts the previous programs back, the last replaced first.
pub fn rollback(swaps: &[replace::Swap]) -> Result<(), String> {
    let mut errors = Vec::new();
    for swap in swaps.iter().rev() {
        if let Err(e) = swap.rollback() {
            errors.push(e);
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

#[cfg(test)]
mod tests;
