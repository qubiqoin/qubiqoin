//! Installing a verified release: the only code in the wallet that starts a
//! downloaded file. Everything it needs to be judged is in this file and in
//! `update.rs`; there is no other caller of `Updater::download` and no other
//! place that starts a program from the update path.
//!
//! What happens, in this order, when the person presses "Install and
//! restart", or when the wallet installs a release by itself at a safe
//! moment (`App::maybe_install_update`, automatic updates on; see
//! `update::safe_moment`). Both call `run`:
//!
//! 1. **The key.** [`key_permits`]: a build without the production release
//!    key stops here. It downloads nothing and starts nothing, ever. (A build
//!    that trusts the public TEST key starts a program only inside this
//!    crate's own unit tests.)
//! 2. **An installed wallet.** [`installation_dir`]: only a wallet that was
//!    put in place by the QUBIQOIN installer replaces itself.
//! 3. **A private folder.** [`updates_dir`]: `%LOCALAPPDATA%\QUBIQOIN\updates`,
//!    inside the profile of the account the wallet runs under, never the
//!    folder given with `--data-dir`. `qubiqoin-update` creates a new
//!    directory with a 128-bit random name in it for every download.
//! 4. **The release.** The one `update::check` verified (signature of the
//!    compiled-in key, network, version, sequence number); if its file is not
//!    there yet, `update::download` fetches it and compares length, SHA-256
//!    and SHA3-256 with the signed manifest.
//! 5. **Stopping what runs** (`App::stop_for_install`): the miner, the open
//!    wallet (saved and locked) and the DNA (asked to stop, which flushes and
//!    closes its chain database) end in that order, so that the installer
//!    replaces files nobody uses and kills nothing. If the start below fails,
//!    they are started again (`App::resume_after_failed_install`).
//! 6. **The start** ([`start_installer`]): the file must be exactly
//!    `<updates>\<32 hex digits>\<name>` and none of the three may be a link
//!    or a junction; then `VerifiedFile::hold`, the update crate's own
//!    re-verification: it opens the file so that nobody can write to it,
//!    rename it or delete it, and compares length, SHA-256 and SHA3-256 with
//!    the signed values once more, reading through that handle; while the
//!    handle is held the file is started, with fixed arguments; then the
//!    handle is closed. Between the last verification and the creation of
//!    the process the file cannot change.
//! 7. The wallet quits; the installer replaces the wallet, the DNA and the
//!    miner together and starts the new wallet, which starts its DNA on the
//!    same data and resumes mining if it was running.
//!
//! Nothing in these steps reads a URL, a key or a path from a file or from a
//! setting: sources and key are constants of `qubiqoin-update`, and the only
//! setting about updates is the on/off switch. What is not checked here: the
//! access list of the profile folder itself (Windows gives it to the account,
//! SYSTEM and administrators; reading it needs API calls this crate, which
//! forbids `unsafe`, does not make).

use crate::app::App;
use crate::update::Pending;
use qubiqoin_update::{TrustRootKind, UpdateError, VerifiedFile};
use std::path::{Path, PathBuf};

/// What the installer is started with: no window, and the wallet is started
/// again when it is done. `--dir <folder of this wallet>` follows.
pub const INSTALLER_ARGS: [&str; 2] = ["--silent", "--launch"];

/// The list the installer writes into every folder it installs into.
pub const INSTALLED_LIST: &str = "installed-files.txt";

/// Why nothing was started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    NoReleaseKey,
    TestKey,
    NotInstalled,
    NoPrivateFolder(String),
    NoRelease,
    Download(String),
    Location(String),
    Changed,
    File(String),
    Start(String),
    Busy,
}

impl Refusal {
    /// One sentence for the page. Every one says that nothing was started.
    pub fn text(&self) -> String {
        let why = match self {
            Refusal::NoReleaseKey => "This build has no release key, so it cannot verify a release: it never downloads or starts an installer.".to_string(),
            Refusal::TestKey => "This build trusts the public TEST release key. It never starts an installer.".to_string(),
            Refusal::NotInstalled => "This wallet was not put in place by the QUBIQOIN installer, so it does not replace itself: get the release from the release page.".to_string(),
            Refusal::NoPrivateFolder(e) => format!("There is no private folder for the download ({e})."),
            Refusal::NoRelease => "No verified release is known. Check for updates first.".to_string(),
            Refusal::Download(e) => format!("The release file could not be downloaded and verified ({e})."),
            Refusal::Location(e) => format!("The downloaded file is not where the wallet put it ({e})."),
            Refusal::Changed => "The downloaded file is not the signed release any more: it changed on disk after it was verified.".to_string(),
            Refusal::File(e) => format!("The downloaded file could not be opened for the last check ({e})."),
            Refusal::Start(e) => format!("The installer could not be started ({e})."),
            Refusal::Busy => "A look for a release or a download is running. Try again in a moment.".to_string(),
        };
        format!("{why} Nothing was started.")
    }
}

/// Step 1. Only the production release key lets the wallet start a file.
pub fn key_permits(kind: TrustRootKind) -> Result<(), Refusal> {
    match kind {
        TrustRootKind::Production => Ok(()),
        // The public TEST key: only in the unit tests of this crate, where
        // the "installer" is a harmless file of the test.
        TrustRootKind::TestOnly if cfg!(test) => Ok(()),
        TrustRootKind::TestOnly => Err(Refusal::TestKey),
        TrustRootKind::None => Err(Refusal::NoReleaseKey),
    }
}

/// Step 2. The folder of the running wallet, if the installer put it there.
pub fn installation_dir() -> Option<PathBuf> {
    installation_dir_of(&std::env::current_exe().ok()?)
}

/// The folder of the wallet program `exe`, if the installer put it there:
/// wherever the person chose to install, the update goes into that folder.
pub fn installation_dir_of(exe: &Path) -> Option<PathBuf> {
    let dir = exe.parent()?.to_path_buf();
    dir.join(INSTALLED_LIST).is_file().then_some(dir)
}

/// The installer's arguments for an update of the installation in `install_dir`.
pub fn installer_args(install_dir: &Path) -> Vec<String> {
    let mut args: Vec<String> = INSTALLER_ARGS.iter().map(|a| a.to_string()).collect();
    args.push("--dir".into());
    args.push(install_dir.display().to_string());
    args
}

/// Step 3. Where release files are downloaded to.
pub fn updates_dir() -> Result<PathBuf, Refusal> {
    if !cfg!(windows) {
        return Err(Refusal::NoPrivateFolder(
            "installing by itself exists on Windows only".into(),
        ));
    }
    let local = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or_else(|| Refusal::NoPrivateFolder("LOCALAPPDATA is not set".into()))?;
    Ok(local.join("QUBIQOIN").join("updates"))
}

/// Whether this wallet can install a release by itself, and if not, why.
pub fn offer() -> Result<(), Refusal> {
    key_permits(qubiqoin_update::trust_root_kind())?;
    installation_dir().ok_or(Refusal::NotInstalled)?;
    updates_dir().map(|_| ())
}

/// Starts a program. The real one is [`OsStarter`]; tests record instead.
pub trait Starter {
    fn start(&self, program: &Path, args: &[String]) -> std::io::Result<u32>;
}

pub struct OsStarter;

impl Starter for OsStarter {
    fn start(&self, program: &Path, args: &[String]) -> std::io::Result<u32> {
        use std::process::Stdio;
        std::process::Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(|child| child.id())
    }
}

fn is_link(path: &Path) -> Result<bool, Refusal> {
    // On Windows this is true for symbolic links and for junctions.
    std::fs::symlink_metadata(path)
        .map(|m| m.file_type().is_symlink())
        .map_err(|e| Refusal::Location(format!("{}: {e}", path.display())))
}

/// The file must be `<base>/<32 hex digits>/<name>`, each of the three a real
/// directory or file and none a link, also after every link above them has
/// been resolved.
pub fn check_location(base: &Path, file: &Path) -> Result<(), Refusal> {
    let no = |what: &str| Err(Refusal::Location(what.to_string()));
    let (Some(dir), Some(_name)) = (file.parent(), file.file_name()) else {
        return no("it has no folder");
    };
    if dir.parent() != Some(base) {
        return no("it is not in a download folder of the wallet");
    }
    let random = dir.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if random.len() != 32 || !random.bytes().all(|b| b.is_ascii_hexdigit()) {
        return no("its folder is not one the wallet made");
    }
    for part in [base, dir, file] {
        if is_link(part)? {
            return no("a link or a junction is in its path");
        }
    }
    let meta = std::fs::metadata(file).map_err(|e| Refusal::Location(e.to_string()))?;
    if !meta.is_file() {
        return no("it is not a file");
    }
    let real = |p: &Path| std::fs::canonicalize(p).map_err(|e| Refusal::Location(e.to_string()));
    let (real_base, real_file) = (real(base)?, real(file)?);
    if real_file.parent().and_then(Path::parent) != Some(real_base.as_path()) {
        return no("it leads out of the wallet's download folder");
    }
    Ok(())
}

/// Step 5. Verifies `file` once more and starts it. See the module text.
pub fn start_installer(
    file: &VerifiedFile,
    base: &Path,
    install_dir: &Path,
    kind: TrustRootKind,
    starter: &dyn Starter,
) -> Result<u32, Refusal> {
    key_permits(kind)?;
    check_location(base, file.path())?;
    // The update crate's re-verification, immediately before the start:
    // from here until `held` is dropped nobody can change the file.
    let held = match file.hold() {
        Ok(held) => held,
        Err(UpdateError::ChangedOnDisk) => return Err(Refusal::Changed),
        Err(e) => return Err(Refusal::File(e.to_string())),
    };
    let started = starter
        .start(held.path(), &installer_args(install_dir))
        .map_err(|e| Refusal::Start(e.to_string()));
    drop(held);
    started
}

/// The whole of "Install and restart" for the running wallet, and of the
/// automatic installation. On success the installer runs and the wallet has
/// been asked to quit.
pub fn run(app: &App, starter: &dyn Starter) -> Result<String, Refusal> {
    key_permits(qubiqoin_update::trust_root_kind())?;
    let install_dir = installation_dir().ok_or(Refusal::NotInstalled)?;
    let base = updates_dir()?;
    run_in(app, starter, &install_dir, &base)
}

/// [`run`] with the installation folder and the download folder given:
/// the tests "install" into temporary folders with it.
pub(crate) fn run_in(
    app: &App,
    starter: &dyn Starter,
    install_dir: &Path,
    base: &Path,
) -> Result<String, Refusal> {
    let kind = qubiqoin_update::trust_root_kind();
    key_permits(kind)?;
    // Never while a look or a download runs, and never two at once.
    let _gate = app.update_gate.try_enter().ok_or(Refusal::Busy)?;
    let mut slot = app.pending.lock();
    let Pending { release, file } = slot.as_mut().ok_or(Refusal::NoRelease)?;
    if file.is_none() {
        *file = Some(
            crate::update::download(&app.live_updater, &app.dir, release, base)
                .map_err(Refusal::Download)?,
        );
    }
    let Some(verified) = file.as_ref() else {
        return Err(Refusal::NoRelease);
    };
    let version = release.version().to_string();
    // A file that is not the signed one any more stops everything here,
    // before anything is stopped; `start_installer` checks it again.
    check_location(base, verified.path())?;
    if verified.reverify().is_err() {
        *file = None;
        return Err(Refusal::Changed);
    }
    let stopped = app.stop_for_install();
    match start_installer(verified, base, install_dir, kind, starter) {
        Ok(pid) => {
            app.log
                .line("installer_started", &[("version", &version), ("pid", &pid)]);
            app.quit.notify_one();
            Ok(version)
        }
        Err(why) => {
            if why == Refusal::Changed {
                *file = None;
            }
            drop(slot);
            app.resume_after_failed_install(stopped);
            Err(why)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RANDOM: &str = "0123456789abcdef0123456789abcdef";

    fn download_folder(base: &Path) -> PathBuf {
        let dir = base.join(RANDOM);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("QUBIQOIN-9.0.0-windows-x64-setup.exe"), b"x").unwrap();
        dir.join("QUBIQOIN-9.0.0-windows-x64-setup.exe")
    }

    #[test]
    fn only_the_production_key_starts_anything() {
        assert_eq!(key_permits(TrustRootKind::None), Err(Refusal::NoReleaseKey));
        assert_eq!(key_permits(TrustRootKind::Production), Ok(()));
        // The TEST key passes here because this is a unit test of the crate;
        // the built wallet refuses it (`cfg!(test)` is false there).
        assert_eq!(key_permits(TrustRootKind::TestOnly), Ok(()));
        for r in [
            Refusal::NoReleaseKey,
            Refusal::TestKey,
            Refusal::NotInstalled,
            Refusal::NoRelease,
            Refusal::Changed,
            Refusal::Location("x".into()),
            Refusal::Download("x".into()),
            Refusal::File("x".into()),
            Refusal::Start("x".into()),
            Refusal::NoPrivateFolder("x".into()),
            Refusal::Busy,
        ] {
            assert!(r.text().ends_with("Nothing was started."), "{r:?}");
        }
    }

    /// The installer lets a person choose the folder. The update follows the
    /// folder the running wallet is in, whichever it is, and hands exactly
    /// that folder to the installer, which updates an installation of its
    /// own in place.
    #[test]
    fn an_update_goes_into_the_folder_the_wallet_was_installed_in() {
        let tmp = tempfile::tempdir().unwrap();
        for chosen in [
            tmp.path().join("Programs").join("QUBIQOIN"),
            tmp.path()
                .join("D drive")
                .join("My Apps")
                .join("QUBIQOIN Wallet"),
            tmp.path().join("O'Brien & Co").join("wallet"),
        ] {
            std::fs::create_dir_all(&chosen).unwrap();
            let exe = chosen.join("qubiqoin-wallet.exe");
            std::fs::write(&exe, b"x").unwrap();
            assert_eq!(
                installation_dir_of(&exe),
                None,
                "not put there by the installer"
            );
            std::fs::write(chosen.join(INSTALLED_LIST), "qubiqoin-wallet.exe\n").unwrap();
            assert_eq!(installation_dir_of(&exe), Some(chosen.clone()));
            assert_eq!(
                installer_args(&chosen),
                [
                    "--silent".to_string(),
                    "--launch".to_string(),
                    "--dir".to_string(),
                    chosen.display().to_string()
                ],
                "one argument for the folder, spaces and all"
            );
        }
        assert_eq!(installation_dir_of(Path::new("qubiqoin-wallet.exe")), None);
    }

    #[test]
    fn the_file_must_be_where_the_download_put_it() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().join("updates");
        let file = download_folder(&base);
        assert_eq!(check_location(&base, &file), Ok(()));
        // Another base, a file directly in the base, a folder with another
        // kind of name, a folder instead of a file: all refused.
        let other = tmp.path().join("elsewhere");
        std::fs::create_dir_all(&other).unwrap();
        assert!(matches!(
            check_location(&other, &file),
            Err(Refusal::Location(_))
        ));
        std::fs::write(base.join("setup.exe"), b"x").unwrap();
        assert!(check_location(&base, &base.join("setup.exe")).is_err());
        let named = base.join("not-a-random-name");
        std::fs::create_dir_all(&named).unwrap();
        std::fs::write(named.join("setup.exe"), b"x").unwrap();
        assert!(check_location(&base, &named.join("setup.exe")).is_err());
        let folder = base
            .join("ffffffffffffffffffffffffffffffff")
            .join("setup.exe");
        std::fs::create_dir_all(&folder).unwrap();
        assert!(check_location(&base, &folder).is_err());
        assert!(check_location(&base, &base.join(RANDOM).join("missing.exe")).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn a_junction_in_the_path_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().join("updates");
        std::fs::create_dir_all(&base).unwrap();
        // The real file is somewhere else; a junction with a download
        // folder's name points there.
        let outside = tmp.path().join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("setup.exe"), b"x").unwrap();
        let link = base.join(RANDOM);
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&outside)
            .output()
            .unwrap();
        assert!(made.status.success(), "the junction for the test was made");
        assert!(
            link.join("setup.exe").is_file(),
            "the file is reachable through it"
        );
        assert!(matches!(
            check_location(&base, &link.join("setup.exe")),
            Err(Refusal::Location(_))
        ));
        // A base that is itself a junction is refused as well.
        let linked_base = tmp.path().join("linked-updates");
        let real_base = tmp.path().join("real-updates");
        let file = download_folder(&real_base);
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&linked_base)
            .arg(&real_base)
            .output()
            .unwrap();
        assert!(made.status.success());
        let through = linked_base.join(RANDOM).join(file.file_name().unwrap());
        assert!(matches!(
            check_location(&linked_base, &through),
            Err(Refusal::Location(_))
        ));
        assert_eq!(check_location(&real_base, &file), Ok(()));
    }

    /// The default build: no release key. Nothing is asked, nothing is
    /// written, nothing is started.
    #[cfg(not(feature = "test-trust-root"))]
    #[test]
    fn a_build_without_a_release_key_downloads_nothing_and_starts_nothing() {
        use crate::app::Options;
        struct Never;
        impl Starter for Never {
            fn start(&self, _: &Path, _: &[String]) -> std::io::Result<u32> {
                panic!("a build without a release key started a program");
            }
        }
        if qubiqoin_update::trust_root_kind() != TrustRootKind::None {
            eprintln!("skipped: this build carries the release key (release-keys/)");
            return;
        }
        assert_eq!(offer(), Err(Refusal::NoReleaseKey));
        let tmp = tempfile::tempdir().unwrap();
        let app = App::new(
            Options {
                network: qubiqoin_core::Network::Devnet,
                base_dir: tmp.path().to_path_buf(),
                port: 0,
                headless: true,
                fixture: false,
                dna_api_port: None,
                dna_p2p_port: None,
            },
            crate::proc::testing::FakeLauncher::obedient(),
        )
        .unwrap();
        // The look for a release finds nothing to hold and asks nobody.
        let started = std::time::Instant::now();
        app.look_for_update();
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
        assert!(app.pending.lock().is_none());
        assert_eq!(*app.update.lock(), crate::update::UpdateState::NoReleaseKey);
        assert_eq!(run(&app, &Never), Err(Refusal::NoReleaseKey));
        assert!(!app.quitting.load(std::sync::atomic::Ordering::SeqCst));
        // No update folder and no rollback record came into being.
        assert!(!app.dir.join("update-state").exists());
        let text = std::fs::read_to_string(app.dir.join("wallet.log")).unwrap_or_default();
        assert!(!text.contains("installer_started"));
    }

    /// With the public TEST key (`--features test-trust-root`): the whole
    /// path against an in-memory transport, a release signed with the TEST
    /// key, and an "installer" that is a file of the test.
    #[cfg(all(feature = "test-trust-root", windows))]
    mod with_the_test_key {
        use super::*;
        use crate::update::{self, UpdateState};
        use qubiqoin_update::manifest::DEFAULT_LIFETIME;
        use qubiqoin_update::testkit::test_only_recent_time;
        use qubiqoin_update::testkit::{MemoryTransport, Route, sign_with_test_only_key};
        use qubiqoin_update::{
            Asset, Manifest, MemorySequenceStore, Network, Platform, Updater, Version, digest,
        };

        const NAME: &str = "QUBIQOIN-9.0.0-windows-x64-setup.exe";

        /// What would have been started, and what the file allowed at that
        /// moment.
        struct Call {
            program: PathBuf,
            args: Vec<String>,
            writable: bool,
            renamable: bool,
        }

        #[derive(Default)]
        struct Recorder {
            calls: std::sync::Mutex<Vec<Call>>,
        }

        impl Starter for Recorder {
            fn start(&self, program: &Path, args: &[String]) -> std::io::Result<u32> {
                let writable = std::fs::OpenOptions::new()
                    .write(true)
                    .open(program)
                    .is_ok();
                let renamable = std::fs::rename(program, program.with_extension("moved")).is_ok();
                self.calls.lock().unwrap().push(Call {
                    program: program.to_path_buf(),
                    args: args.to_vec(),
                    writable,
                    renamable,
                });
                Ok(4242)
            }
        }

        /// Publishes a TEST-signed release with `installer` as its file on
        /// the mirror address the updater has compiled in.
        fn publish(transport: &MemoryTransport, network: Network, installer: &[u8]) {
            let d = digest::of_bytes(installer);
            let manifest = Manifest {
                network,
                version: Version::parse("9.0.0").unwrap(),
                min_supported: Version::parse("0.0.1").unwrap(),
                sequence: 7,
                created: test_only_recent_time(),
                lifetime: DEFAULT_LIFETIME,
                mandatory: false,
                notes_url: "https://qubiqoin.org/releases/9.0.0".to_string(),
                assets: vec![Asset {
                    platform: Platform::WindowsX64Setup,
                    name: NAME.to_string(),
                    length: d.length,
                    sha256: d.sha256,
                    sha3_256: d.sha3_256,
                }],
            };
            let bytes = manifest.encode().unwrap();
            let base = format!("https://updates.qubiqoin.org/{network}");
            transport.route(
                &format!("{base}/latest.manifest.sig"),
                Route::Body(sign_with_test_only_key(&bytes)),
            );
            transport.route(&format!("{base}/latest.manifest"), Route::Body(bytes));
            transport.route(
                &format!("{base}/9.0.0/{NAME}"),
                Route::Body(installer.to_vec()),
            );
        }

        struct Staged {
            _tmp: tempfile::TempDir,
            base: PathBuf,
            install_dir: PathBuf,
            file: VerifiedFile,
        }

        fn staged(installer: &[u8]) -> Staged {
            let transport = MemoryTransport::new();
            publish(&transport, Network::Devnet, installer);
            let store = MemorySequenceStore::default();
            let updater = Updater::new(&transport, &store);
            let found = update::look(&updater, qubiqoin_core::Network::Devnet, true);
            assert!(
                matches!(&found.state, UpdateState::Available { version, .. } if version == "9.0.0"),
                "{:?}",
                found.state
            );
            let release = found.release.expect("the TEST-signed release");
            let tmp = tempfile::tempdir().unwrap();
            let base = tmp.path().join("updates");
            let install_dir = tmp.path().join("Programs").join("QUBIQOIN");
            std::fs::create_dir_all(&install_dir).unwrap();
            let file = update::download_with(&updater, &release, &base).unwrap();
            assert_eq!(std::fs::read(file.path()).unwrap(), installer);
            Staged {
                _tmp: tmp,
                base,
                install_dir,
                file,
            }
        }

        #[test]
        fn a_signed_release_is_verified_again_and_started_with_the_file_held() {
            let s = staged(b"TEST installer bytes, not a program");
            let rec = Recorder::default();
            let pid = start_installer(
                &s.file,
                &s.base,
                &s.install_dir,
                TrustRootKind::TestOnly,
                &rec,
            );
            assert_eq!(pid, Ok(4242));
            let calls = rec.calls.lock().unwrap();
            assert_eq!(calls.len(), 1);
            let call = &calls[0];
            assert_eq!(call.program, s.file.path());
            assert_eq!(
                call.args,
                vec![
                    "--silent".to_string(),
                    "--launch".to_string(),
                    "--dir".to_string(),
                    s.install_dir.display().to_string()
                ]
            );
            // At the moment of the start nobody could write to the file or
            // move it away: the wallet held it.
            assert!(
                !call.writable,
                "the file could be opened for writing during the start"
            );
            assert!(
                !call.renamable,
                "the file could be renamed during the start"
            );
            // Afterwards the handle is closed again.
            assert!(
                std::fs::OpenOptions::new()
                    .write(true)
                    .open(s.file.path())
                    .is_ok()
            );
        }

        #[test]
        fn a_file_that_changed_after_the_download_is_not_started() {
            let s = staged(b"TEST installer bytes, not a program");
            // Same length, other content: what an attacker with access to
            // the folder would do between download and start.
            std::fs::write(s.file.path(), b"EVIL installer bytes, not a program").unwrap();
            let rec = Recorder::default();
            assert_eq!(
                start_installer(
                    &s.file,
                    &s.base,
                    &s.install_dir,
                    TrustRootKind::TestOnly,
                    &rec
                ),
                Err(Refusal::Changed)
            );
            // Another length, a missing file, another folder, no key: the same.
            std::fs::write(s.file.path(), b"short").unwrap();
            assert_eq!(
                start_installer(
                    &s.file,
                    &s.base,
                    &s.install_dir,
                    TrustRootKind::TestOnly,
                    &rec
                ),
                Err(Refusal::Changed)
            );
            assert!(matches!(
                start_installer(
                    &s.file,
                    &s.install_dir,
                    &s.install_dir,
                    TrustRootKind::TestOnly,
                    &rec
                ),
                Err(Refusal::Location(_))
            ));
            assert_eq!(
                start_installer(&s.file, &s.base, &s.install_dir, TrustRootKind::None, &rec),
                Err(Refusal::NoReleaseKey)
            );
            std::fs::remove_file(s.file.path()).unwrap();
            assert!(matches!(
                start_installer(
                    &s.file,
                    &s.base,
                    &s.install_dir,
                    TrustRootKind::TestOnly,
                    &rec
                ),
                Err(Refusal::Location(_))
            ));
            assert!(rec.calls.lock().unwrap().is_empty(), "nothing was started");
        }

        #[test]
        fn a_file_someone_is_writing_to_is_not_started() {
            let s = staged(b"TEST installer bytes, not a program");
            let writer = std::fs::OpenOptions::new()
                .write(true)
                .open(s.file.path())
                .unwrap();
            let rec = Recorder::default();
            assert!(matches!(
                start_installer(
                    &s.file,
                    &s.base,
                    &s.install_dir,
                    TrustRootKind::TestOnly,
                    &rec
                ),
                Err(Refusal::File(_))
            ));
            drop(writer);
            assert!(rec.calls.lock().unwrap().is_empty());
        }

        /// The automatic installation, end to end: a release signed with the
        /// TEST key is found, downloaded and verified; the wallet waits for a
        /// safe moment, says "Updating to 9.0.0", stops the miner, the open
        /// wallet and the DNA, verifies the file once more and "installs" it
        /// into a temporary folder (the installer is a file of the test,
        /// recorded, not run).
        #[test]
        fn the_wallet_installs_a_verified_release_by_itself_at_a_safe_moment() {
            use crate::app::{App, Options};
            use std::sync::atomic::Ordering;
            use std::time::Duration;
            let transport = MemoryTransport::new();
            publish(
                &transport,
                Network::Devnet,
                b"TEST installer bytes, not a program",
            );
            let store = MemorySequenceStore::default();
            let updater = Updater::new(&transport, &store);
            let found = update::look(&updater, qubiqoin_core::Network::Devnet, true);
            let release = found.release.expect("the TEST-signed release");
            let tmp = tempfile::tempdir().unwrap();
            let base = tmp.path().join("updates");
            let install_dir = tmp.path().join("Programs").join("QUBIQOIN");
            std::fs::create_dir_all(&install_dir).unwrap();
            let file = update::download_with(&updater, &release, &base).unwrap();

            let launcher = crate::proc::testing::FakeLauncher::obedient();
            let app = App::new(
                Options {
                    network: qubiqoin_core::Network::Devnet,
                    base_dir: tmp.path().join("data"),
                    port: 0,
                    headless: true,
                    fixture: false,
                    dna_api_port: Some(42791),
                    dna_p2p_port: Some(42790),
                },
                launcher.clone(),
            )
            .unwrap();
            app.apply_dna_mode();
            app.start_miner(
                "dqbq1qf4x56n2df4x56n2df4x56n2df4x56n2df4x56n2df4x56n2df4xs6x2exk",
                "cpu",
                50,
                2,
            )
            .unwrap();
            *app.pending.lock() = Some(update::Pending {
                release,
                file: Some(file),
            });
            let rec = Recorder::default();
            let run = |a: &App| run_in(a, &rec, &install_dir, &base);
            let installing = |a: &App| matches!(*a.update.lock(), UpdateState::Installing { .. });

            // The person is using the window: not now.
            app.touch();
            assert!(app.maybe_install_update(Ok(()), &run).is_none());
            assert!(!installing(&app));
            // A wallet operation holds the open wallet: not now.
            app.pretend_idle_for(Duration::from_secs(600));
            {
                let _busy = app.session.lock();
                assert!(app.maybe_install_update(Ok(()), &run).is_none());
                assert!(!installing(&app) && !app.updating.load(Ordering::SeqCst));
            }
            // A safe moment: first the notice, and no operation can begin.
            assert!(app.maybe_install_update(Ok(()), &run).is_none());
            match &*app.update.lock() {
                UpdateState::Installing { version, mandatory } => {
                    assert_eq!(version, "9.0.0");
                    assert!(!mandatory);
                }
                other => panic!("{other:?}"),
            }
            assert!(app.updating.load(Ordering::SeqCst));
            let banner = update::screen(&app.update.lock(), true).banner;
            assert_eq!(banner.as_deref(), Some("Updating to 9.0.0."));
            // The person clicks during the notice: it is withdrawn.
            app.touch();
            assert!(app.maybe_install_update(Ok(()), &run).is_none());
            assert!(matches!(*app.update.lock(), UpdateState::Ready { .. }));
            assert!(!app.updating.load(Ordering::SeqCst));
            // Quiet again: the notice, and only after it the installer.
            app.pretend_idle_for(Duration::from_secs(600));
            assert!(app.maybe_install_update(Ok(()), &run).is_none());
            assert!(app.maybe_install_update(Ok(()), &run).is_none());
            assert!(
                rec.calls.lock().unwrap().is_empty(),
                "not during the notice"
            );
            app.pretend_notice_shown_for(update::NOTICE_BEFORE_INSTALL);
            let result = app.maybe_install_update(Ok(()), &run);
            assert_eq!(result, Some(Ok("9.0.0".to_string())));

            let calls = rec.calls.lock().unwrap();
            assert_eq!(calls.len(), 1);
            assert_eq!(
                calls[0].args,
                vec![
                    "--silent".to_string(),
                    "--launch".to_string(),
                    "--dir".to_string(),
                    install_dir.display().to_string()
                ]
            );
            assert!(
                !calls[0].writable && !calls[0].renamable,
                "held while started"
            );
            // Before the start the miner and the DNA were asked to stop
            // (each got `stop` on its standard input) and nothing was killed.
            for child in launcher.launched.lock().iter() {
                let s = child.state.lock();
                assert_eq!(s.lines, ["stop"]);
                assert!(!s.killed);
            }
            assert!(!app.miner.is_running());
            // The new version resumes mining once.
            let mining = crate::settings::load(&app.dir).mining;
            assert!(mining.was_running && mining.resume_after_update);
            assert!(app.updating.load(Ordering::SeqCst));
            assert!(app.snapshot.lock().is_none(), "the open wallet was locked");
        }

        /// When no source answers for longer than the update crate allows,
        /// the wallet shows the crate's warning instead of "could not check".
        #[test]
        fn long_silence_of_every_source_becomes_a_warning() {
            use qubiqoin_update::testkit::TestClock;
            let transport = MemoryTransport::new();
            let store = MemorySequenceStore::default();
            let clock = TestClock::at(test_only_recent_time());
            let updater = Updater::new(&transport, &store).with_test_only_clock(clock.clone());
            let first = update::look(&updater, qubiqoin_core::Network::Devnet, true);
            assert!(
                matches!(first.state, UpdateState::CouldNotCheck { .. }),
                "{:?}",
                first.state
            );
            clock.advance(60 * 86_400);
            let later = update::look(&updater, qubiqoin_core::Network::Devnet, true);
            match &later.state {
                UpdateState::Stale { warning } => {
                    assert!(
                        warning.contains("may be missing a newer release"),
                        "{warning}"
                    )
                }
                other => panic!("after sixty silent days the wallet says {other:?}"),
            }
            assert!(later.release.is_none());
        }

        #[test]
        fn the_test_key_is_refused_on_mainnet_without_a_request() {
            let transport = MemoryTransport::new();
            publish(
                &transport,
                Network::Mainnet,
                b"TEST installer bytes, not a program",
            );
            let store = MemorySequenceStore::default();
            let updater = Updater::new(&transport, &store);
            let found = update::look(&updater, qubiqoin_core::Network::Mainnet, true);
            assert_eq!(found.state, UpdateState::TestKeyOnMainnet);
            assert!(found.release.is_none());
            assert!(transport.requests().is_empty(), "no request was made");
        }

        /// The real start: Windows creates a process from the file while the
        /// wallet holds it. The "installer" is a copy of a small program of
        /// Windows itself, which prints an error about the arguments and ends.
        #[test]
        fn windows_starts_the_held_file() {
            let program = std::fs::read(r"C:\Windows\System32\whoami.exe").unwrap();
            let s = staged(&program);
            let pid = start_installer(
                &s.file,
                &s.base,
                &s.install_dir,
                TrustRootKind::TestOnly,
                &OsStarter,
            );
            assert!(matches!(pid, Ok(id) if id > 0), "{pid:?}");
            // Give it the moment it needs to end, so that the folder of the
            // test can be removed.
            for _ in 0..50 {
                if std::fs::OpenOptions::new()
                    .write(true)
                    .open(s.file.path())
                    .is_ok()
                {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
    }
}
