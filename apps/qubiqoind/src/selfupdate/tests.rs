//! Tests of the node's update path. Every program here is a file of the
//! test in a temporary folder; nothing installed on this computer is read,
//! replaced or started, and no request leaves the process.

use super::agent::{self, AgentConfig, Cycle, CycleContext};
use super::command::{self, Backoff};
use super::probe::Prober;
use super::*;
use qubiqoin_update::schedule::Outcome;
use std::net::SocketAddr;
use std::sync::Mutex;

#[test]
fn the_interval_is_fifteen_minutes_or_longer_or_off() {
    assert_eq!(
        parse_interval("15").unwrap(),
        Some(Duration::from_secs(900))
    );
    assert_eq!(
        parse_interval(" 60 ").unwrap(),
        Some(Duration::from_secs(3600))
    );
    assert_eq!(parse_interval("off").unwrap(), None);
    assert_eq!(parse_interval("OFF").unwrap(), None);
    assert_eq!(
        parse_interval("100000").unwrap(),
        Some(qubiqoin_update::schedule::MAX_CHECK_INTERVAL)
    );
    for bad in ["14", "0", "", "soon", "-5"] {
        assert!(parse_interval(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn the_timer_backs_off_by_the_same_rule_as_the_schedule() {
    let dir = tempfile::tempdir().unwrap();
    let mut b = Backoff::load(dir.path());
    assert_eq!(b, Backoff::default());
    assert_eq!(b.until(), 0, "no failure: no waiting beyond the timer");
    let t0 = 1_800_000_000;
    let mut waits = Vec::new();
    for i in 0..6 {
        b.record(Outcome::Failure, t0 + i);
        waits.push((b.until() - (t0 + i)) / 60);
    }
    // On top of the timer's own 15 minutes: 15, 30, 60, 120, 240, 240.
    assert_eq!(waits, [0, 15, 45, 105, 225, 225]);
    b.save(dir.path());
    assert_eq!(Backoff::load(dir.path()), b);
    b.record(Outcome::Success, t0 + 100);
    assert_eq!(b, Backoff::default());
    b.save(dir.path());
    assert!(!dir.path().join("backoff").exists());
}

#[test]
fn the_api_is_found_in_the_settings_of_the_service() {
    use qubiqoin_core::Network;
    let default = command::api_address(Network::Testnet, None);
    assert_eq!(default, "127.0.0.1:41334".parse::<SocketAddr>().unwrap());
    assert_eq!(
        command::api_address(
            Network::Mainnet,
            Some("--mode archive --listen 0.0.0.0:40333 --rpc 127.0.0.1:40334")
        ),
        "127.0.0.1:40334".parse::<SocketAddr>().unwrap()
    );
    assert_eq!(
        command::api_address(Network::Devnet, Some("--rpc=127.0.0.1:5000")),
        "127.0.0.1:5000".parse::<SocketAddr>().unwrap()
    );
    assert_eq!(
        command::api_address(Network::Devnet, Some("--rpc nonsense")),
        command::api_address(Network::Devnet, None)
    );
}

fn agent_config(program: PathBuf) -> AgentConfig {
    AgentConfig {
        mode: Mode::Install,
        interval: Some(qubiqoin_update::schedule::CHECK_INTERVAL),
        network: qubiqoin_core::Network::Devnet,
        data_dir: program.parent().unwrap().join("data"),
        program,
    }
}

#[test]
fn the_node_replaces_itself_only_where_it_may() {
    let dir = tempfile::tempdir().unwrap();
    let program = dir.path().join(program_file("qubiqoind"));
    std::fs::write(&program, b"TEST program").unwrap();
    let production = TrustRootKind::Production;
    if platform().is_some() {
        assert_eq!(
            agent::refusal(&agent_config(program.clone()), production),
            None
        );
    }
    // Without a release key, with the TEST key outside the unit tests, off,
    // or no automatic checks: nothing runs.
    let why = agent::refusal(&agent_config(program.clone()), TrustRootKind::None).unwrap();
    assert!(why.contains("no release key"), "{why}");
    assert!(key_permits(TrustRootKind::None).is_err());
    assert_eq!(key_permits(TrustRootKind::Production), Ok(()));
    for (mode, interval) in [
        (Mode::Off, Some(Duration::from_secs(900))),
        (Mode::Install, None),
    ] {
        let cfg = AgentConfig {
            mode,
            interval,
            ..agent_config(program.clone())
        };
        assert!(agent::refusal(&cfg, production).is_some());
    }
    // Part of the desktop wallet: the wallet's installer updates it.
    std::fs::write(
        dir.path().join(WALLET_INSTALLATION_LIST),
        b"qubiqoind.exe\n",
    )
    .unwrap();
    assert!(in_wallet_installation(&program));
    if platform().is_some() {
        let why = agent::refusal(&agent_config(program.clone()), production).unwrap();
        assert!(why.contains("desktop wallet"), "{why}");
        // Notification only is still allowed there: it changes nothing.
        let notify = AgentConfig {
            mode: Mode::Notify,
            ..agent_config(program.clone())
        };
        assert_eq!(agent::refusal(&notify, production), None);
    }
    assert!(can_write_dir(dir.path()));
    assert!(!can_write_dir(&dir.path().join("missing")));
    assert_eq!(
        std::fs::read_dir(dir.path()).unwrap().count(),
        2,
        "the write test left nothing behind"
    );
}

#[cfg(not(feature = "test-trust-root"))]
#[test]
fn a_build_without_a_release_key_checks_nothing_and_replaces_nothing() {
    use qubiqoin_update::{MemorySequenceStore, Request, Response, TransportError};
    struct Never;
    impl Transport for Never {
        fn get(&self, _: &Request) -> Result<Response, TransportError> {
            panic!("a build without a release key made a request");
        }
    }
    let key_file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../release-keys/production.pub");
    if key_file.is_file() {
        // The owner has created the key: this build carries it.
        assert_eq!(
            qubiqoin_update::trust_root_kind(),
            TrustRootKind::Production
        );
        return;
    }
    assert_eq!(qubiqoin_update::trust_root_kind(), TrustRootKind::None);
    let dir = tempfile::tempdir().unwrap();
    let program = dir.path().join("qubiqoind");
    std::fs::write(&program, b"TEST program").unwrap();
    let why = agent::refusal(
        &agent_config(program.clone()),
        qubiqoin_update::trust_root_kind(),
    );
    assert!(why.unwrap().contains("no release key"));
    assert!(agent::start(agent_config(program.clone())).is_none());
    let updater = Updater::new(Never, MemorySequenceStore::default());
    let current = Version::parse("0.1.0").unwrap();
    let state = dir.path().join("state");
    let cycle = agent::one_cycle(
        &updater,
        &CycleContext {
            current: &current,
            network: qubiqoin_core::Network::Devnet,
            platform: Platform::LinuxX64Tar,
            mode: Mode::Install,
            state_dir: &state,
            program: &program,
            with_miner: true,
        },
        &FakeProber::default(),
    );
    match cycle {
        Cycle::CouldNotCheck(why) => assert!(why.contains("no release key"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(std::fs::read(&program).unwrap(), b"TEST program");
    assert!(!state.exists(), "nothing was written");
}

#[test]
fn a_failed_version_is_remembered_and_only_that_one() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(failed_version(dir.path()), None);
    let v = Version::parse("9.0.0").unwrap();
    record_failed_version(dir.path(), &v);
    assert_eq!(failed_version(dir.path()), Some(v));
}

/// A prober that records what it was given and answers as told.
#[derive(Default)]
struct FakeProber {
    calls: Mutex<Vec<(PathBuf, Vec<u8>, String)>>,
    fail: Option<String>,
}

impl Prober for FakeProber {
    fn probe(&self, program: &Path, version: &Version, network: &str) -> Result<(), String> {
        let bytes = std::fs::read(program).unwrap();
        self.calls.lock().unwrap().push((
            program.to_path_buf(),
            bytes,
            format!("{version} {network}"),
        ));
        match &self.fail {
            Some(why) => Err(why.clone()),
            None => Ok(()),
        }
    }
}

#[cfg(feature = "test-trust-root")]
mod with_the_test_key {
    use super::agent::Finished;
    use super::command::{Applied, ApplyContext, ServiceControl};
    use super::*;
    use crate::selfupdate::archive::testing::release_tar_gz;
    use qubiqoin_update::manifest::DEFAULT_LIFETIME;
    use qubiqoin_update::testkit::{
        MemoryTransport, Route, sign_with_test_only_key, test_only_recent_time,
    };
    use qubiqoin_update::{Asset, Manifest, MemorySequenceStore, Network, digest};
    use std::sync::OnceLock;

    const VERSION: &str = "9.0.0";
    const NAME: &str = "qubiqoin-9.0.0-linux-x86_64.tar.gz";
    const NEW_NODE: &[u8] = b"TEST node 9.0.0, not a program";
    const NEW_MINER: &[u8] = b"TEST miner 9.0.0, not a program";

    fn archive() -> Vec<u8> {
        release_tar_gz(VERSION, NEW_NODE, NEW_MINER)
    }

    /// A service manager that records what it was asked.
    #[derive(Default)]
    struct FakeControl {
        restarts: Mutex<Vec<String>>,
    }

    impl ServiceControl for FakeControl {
        fn is_active(&self, _unit: &str) -> bool {
            true
        }
        fn restart(&self, unit: &str) -> Result<(), String> {
            self.restarts.lock().unwrap().push(unit.to_string());
            Ok(())
        }
    }

    /// The TEST-signed manifest of 9.0.0 for a devnet node and its signature,
    /// made once per test process (signing takes seconds).
    fn signed(mandatory: bool) -> &'static (Vec<u8>, Vec<u8>) {
        static PLAIN: OnceLock<(Vec<u8>, Vec<u8>)> = OnceLock::new();
        static MANDATORY: OnceLock<(Vec<u8>, Vec<u8>)> = OnceLock::new();
        let slot = if mandatory { &MANDATORY } else { &PLAIN };
        slot.get_or_init(|| {
            let d = digest::of_bytes(&archive());
            let manifest = Manifest {
                network: Network::Devnet,
                version: Version::parse(VERSION).unwrap(),
                min_supported: Version::parse("0.0.1").unwrap(),
                sequence: if mandatory { 8 } else { 7 },
                created: test_only_recent_time(),
                lifetime: DEFAULT_LIFETIME,
                mandatory,
                notes_url: "https://qubiqoin.org/releases/9.0.0".to_string(),
                assets: vec![Asset {
                    platform: Platform::LinuxX64Tar,
                    name: NAME.to_string(),
                    length: d.length,
                    sha256: d.sha256,
                    sha3_256: d.sha3_256,
                }],
            };
            let bytes = manifest.encode().unwrap();
            let signature = sign_with_test_only_key(&bytes);
            (bytes, signature)
        })
    }

    /// Publishes the release on the mirror address the updater has compiled
    /// in, with `file` as the archive the mirror serves.
    fn publish(transport: &MemoryTransport, mandatory: bool, file: Vec<u8>) {
        let (bytes, signature) = signed(mandatory);
        let base = "https://updates.qubiqoin.org/devnet";
        transport.route(
            &format!("{base}/latest.manifest"),
            Route::Body(bytes.clone()),
        );
        transport.route(
            &format!("{base}/latest.manifest.sig"),
            Route::Body(signature.clone()),
        );
        transport.route(&format!("{base}/{VERSION}/{NAME}"), Route::Body(file));
    }

    /// An "installed" node and miner of an older version in a temporary
    /// folder, and the node's state folder.
    struct Installed {
        _tmp: tempfile::TempDir,
        program: PathBuf,
        miner: PathBuf,
        state: PathBuf,
    }

    fn installed() -> Installed {
        let tmp = tempfile::tempdir().unwrap();
        let bin = tmp.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let program = bin.join("qubiqoind");
        let miner = bin.join(program_file("qubiqoin-miner"));
        std::fs::write(&program, b"TEST node 0.1.0").unwrap();
        std::fs::write(&miner, b"TEST miner 0.1.0").unwrap();
        let state = tmp.path().join("state");
        private_dir(&state).unwrap();
        Installed {
            _tmp: tmp,
            program,
            miner,
            state,
        }
    }

    fn current() -> Version {
        Version::parse("0.1.0").unwrap()
    }

    fn cx<'a>(i: &'a Installed, current: &'a Version, mode: Mode) -> CycleContext<'a> {
        CycleContext {
            current,
            network: qubiqoin_core::Network::Devnet,
            platform: Platform::LinuxX64Tar,
            mode,
            state_dir: &i.state,
            program: &i.program,
            with_miner: true,
        }
    }

    #[test]
    fn a_node_detects_downloads_verifies_and_installs_into_a_temporary_folder() {
        let transport = MemoryTransport::new();
        publish(&transport, false, archive());
        let updater = Updater::new(&transport, MemorySequenceStore::default());
        let i = installed();
        let v = current();
        let prober = FakeProber::default();
        let staged = match agent::one_cycle(&updater, &cx(&i, &v, Mode::Install), &prober) {
            Cycle::Staged(staged) => staged,
            other => panic!("{other:?}"),
        };
        assert_eq!(staged.version.to_string(), VERSION);
        assert!(!staged.mandatory);
        assert_eq!(staged.programs.len(), 2, "the node and the miner");
        // The new node was checked from the staging folder, as taken out of
        // the verified archive, before anything was replaced.
        {
            let calls = prober.calls.lock().unwrap();
            assert_eq!(calls.len(), 1);
            assert!(calls[0].0.starts_with(&staged.dir));
            assert_eq!(calls[0].1, NEW_NODE);
            assert_eq!(calls[0].2, "9.0.0 devnet");
        }
        assert_eq!(std::fs::read(&i.program).unwrap(), b"TEST node 0.1.0");
        // "Install" into the temporary folder.
        let swaps = install_staged(&staged).unwrap();
        assert_eq!(std::fs::read(&i.program).unwrap(), NEW_NODE);
        assert_eq!(std::fs::read(&i.miner).unwrap(), NEW_MINER);
        assert_eq!(
            std::fs::read(replace::previous_path(&i.program)).unwrap(),
            b"TEST node 0.1.0"
        );
        let dir = staged.dir.clone();
        drop(staged);
        assert!(!dir.exists(), "the staging folder is removed");
        // And back.
        rollback(&swaps).unwrap();
        assert_eq!(std::fs::read(&i.program).unwrap(), b"TEST node 0.1.0");
        assert_eq!(std::fs::read(&i.miner).unwrap(), b"TEST miner 0.1.0");
        // Notification only: the same release is reported, nothing staged.
        let notify = agent::one_cycle(&updater, &cx(&i, &v, Mode::Notify), &prober);
        assert!(matches!(notify, Cycle::Available { .. }), "{notify:?}");
        assert_eq!(prober.calls.lock().unwrap().len(), 1);
        // The running version is the new one: up to date.
        let newest = Version::parse(VERSION).unwrap();
        let up = agent::one_cycle(&updater, &cx(&i, &newest, Mode::Install), &prober);
        assert!(matches!(up, Cycle::UpToDate), "{up:?}");
    }

    #[test]
    fn a_mandatory_release_says_so() {
        let transport = MemoryTransport::new();
        publish(&transport, true, archive());
        let updater = Updater::new(&transport, MemorySequenceStore::default());
        let i = installed();
        let v = current();
        match agent::one_cycle(&updater, &cx(&i, &v, Mode::Notify), &FakeProber::default()) {
            c @ Cycle::Available {
                mandatory: true, ..
            } => {
                assert!(c.describe().contains("mandatory"), "{}", c.describe())
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_tampered_file_or_a_failed_check_installs_nothing() {
        let i = installed();
        let v = current();
        // The mirror serves another archive of the same length: refused by
        // the download, nothing staged, nothing replaced.
        let mut evil = archive();
        let last = evil.len() - 1;
        evil[last] ^= 0xff;
        let transport = MemoryTransport::new();
        publish(&transport, false, evil);
        let updater = Updater::new(&transport, MemorySequenceStore::default());
        let prober = FakeProber::default();
        match agent::one_cycle(&updater, &cx(&i, &v, Mode::Install), &prober) {
            Cycle::Failed {
                error: StageError::Download(_),
                ..
            } => {}
            other => panic!("{other:?}"),
        }
        assert!(prober.calls.lock().unwrap().is_empty(), "nothing was run");
        assert_eq!(std::fs::read(&i.program).unwrap(), b"TEST node 0.1.0");
        assert_eq!(failed_version(&i.state), None, "a bad download is retried");
        // The right file, but the new node fails its check: not installed,
        // and that version is not tried again here.
        let transport = MemoryTransport::new();
        publish(&transport, false, archive());
        let updater = Updater::new(&transport, MemorySequenceStore::default());
        let failing = FakeProber {
            fail: Some("did not report ready".into()),
            ..FakeProber::default()
        };
        match agent::one_cycle(&updater, &cx(&i, &v, Mode::Install), &failing) {
            Cycle::Failed {
                error: StageError::Probe(_),
                ..
            } => {}
            other => panic!("{other:?}"),
        }
        assert_eq!(std::fs::read(&i.program).unwrap(), b"TEST node 0.1.0");
        assert_eq!(failed_version(&i.state).unwrap().to_string(), VERSION);
        match agent::one_cycle(&updater, &cx(&i, &v, Mode::Install), &prober) {
            Cycle::Available { why, .. } => assert!(why.contains("not tried"), "{why}"),
            other => panic!("{other:?}"),
        }
        // No staging folder is left next to the program.
        let left: Vec<_> = std::fs::read_dir(i.program.parent().unwrap())
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert_eq!(left.len(), 2, "{left:?}");
    }

    #[test]
    fn the_timer_restarts_the_service_checks_it_and_rolls_back_if_it_does_not_answer() {
        let transport = MemoryTransport::new();
        publish(&transport, false, archive());
        let updater = Updater::new(&transport, MemorySequenceStore::default());
        let i = installed();
        let v = current();
        let api: SocketAddr = "127.0.0.1:42334".parse().unwrap();
        // The new node never answers: everything is put back.
        let control = FakeControl::default();
        let never = |_: SocketAddr, _: &Version| false;
        let applied = command::apply(
            &updater,
            &ApplyContext {
                cycle: cx(&i, &v, Mode::Install),
                service: Some("qubiqoind.service"),
                miner_service: Some("qubiqoin-miner.service"),
                api,
                control: &control,
                ready: &never,
            },
            &FakeProber::default(),
        );
        match applied {
            Applied::Failed(line) => assert!(line.contains("put back"), "{line}"),
            other => panic!("{other:?}"),
        }
        assert_eq!(std::fs::read(&i.program).unwrap(), b"TEST node 0.1.0");
        assert_eq!(std::fs::read(&i.miner).unwrap(), b"TEST miner 0.1.0");
        assert_eq!(
            *control.restarts.lock().unwrap(),
            ["qubiqoind.service", "qubiqoind.service"],
            "restarted with the new program, then with the previous one"
        );
        assert_eq!(failed_version(&i.state).unwrap().to_string(), VERSION);

        // The next run does not try that version again.
        let again = command::apply(
            &updater,
            &ApplyContext {
                cycle: cx(&i, &v, Mode::Install),
                service: Some("qubiqoind.service"),
                miner_service: None,
                api,
                control: &control,
                ready: &never,
            },
            &FakeProber::default(),
        );
        assert!(matches!(again, Applied::Nothing(_)), "{again:?}");

        // The new node answers: installed, node and then miner restarted.
        std::fs::remove_file(i.state.join(FAILED_VERSION_FILE)).unwrap();
        let control = FakeControl::default();
        let answers =
            |at: SocketAddr, version: &Version| at == api && version.to_string() == VERSION;
        let applied = command::apply(
            &updater,
            &ApplyContext {
                cycle: cx(&i, &v, Mode::Install),
                service: Some("qubiqoind.service"),
                miner_service: Some("qubiqoin-miner.service"),
                api,
                control: &control,
                ready: &answers,
            },
            &FakeProber::default(),
        );
        assert_eq!(
            applied,
            Applied::Installed(Version::parse(VERSION).unwrap())
        );
        assert_eq!(std::fs::read(&i.program).unwrap(), NEW_NODE);
        assert_eq!(std::fs::read(&i.miner).unwrap(), NEW_MINER);
        assert_eq!(
            *control.restarts.lock().unwrap(),
            ["qubiqoind.service", "qubiqoin-miner.service"]
        );
    }

    /// What `finish` would have started, and a switch for whether it keeps
    /// running.
    #[derive(Default)]
    struct FakeLauncher {
        started: Mutex<Vec<Started>>,
    }

    /// The program path, its contents at the start, and the arguments.
    type Started = (PathBuf, Vec<u8>, Vec<std::ffi::OsString>);

    struct FakeChild(bool);

    impl agent::Launched for FakeChild {
        fn id(&self) -> u32 {
            4242
        }
        fn running(&mut self) -> bool {
            self.0
        }
        fn stop(&mut self) {
            self.0 = false;
        }
    }

    impl agent::Launcher for FakeLauncher {
        fn launch(
            &self,
            program: &Path,
            args: &[std::ffi::OsString],
        ) -> Result<Box<dyn agent::Launched>, String> {
            let bytes = std::fs::read(program).unwrap();
            self.started
                .lock()
                .unwrap()
                .push((program.to_path_buf(), bytes, args.to_vec()));
            Ok(Box::new(FakeChild(true)))
        }
    }

    fn stage_one(i: &Installed) -> Staged {
        let transport = MemoryTransport::new();
        publish(&transport, false, archive());
        let updater = Updater::new(&transport, MemorySequenceStore::default());
        let v = current();
        let cx = CycleContext {
            with_miner: false,
            ..cx(i, &v, Mode::Install)
        };
        match agent::one_cycle(&updater, &cx, &FakeProber::default()) {
            Cycle::Staged(s) => s,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_node_restarts_itself_into_the_new_version_and_back_if_it_does_not_answer() {
        let api: SocketAddr = "127.0.0.1:42334".parse().unwrap();
        let args: Vec<std::ffi::OsString> = vec!["--network".into(), "devnet".into()];
        // Not under systemd, the new version does not answer: put back.
        let i = installed();
        let launcher = FakeLauncher::default();
        let never = |_: SocketAddr, _: &Version| false;
        let finished = agent::finish(
            stage_one(&i),
            &agent::FinishContext {
                state_dir: &i.state,
                api,
                args: args.clone(),
                under_systemd: false,
                launcher: &launcher,
                ready: &never,
            },
        );
        match finished {
            Finished::Resume(why) => assert!(why.contains("put back"), "{why}"),
            other => panic!("{other:?}"),
        }
        {
            let started = launcher.started.lock().unwrap();
            assert_eq!(started.len(), 1);
            assert_eq!(
                started[0].0, i.program,
                "the new program at the program's place"
            );
            assert_eq!(started[0].1, NEW_NODE);
            assert_eq!(started[0].2, args, "with the node's own arguments");
        }
        assert_eq!(std::fs::read(&i.program).unwrap(), b"TEST node 0.1.0");
        assert_eq!(failed_version(&i.state).unwrap().to_string(), VERSION);

        // It answers: this process ends with status 0, the new one runs.
        let i = installed();
        let yes = |_: SocketAddr, _: &Version| true;
        let finished = agent::finish(
            stage_one(&i),
            &agent::FinishContext {
                state_dir: &i.state,
                api,
                args: args.clone(),
                under_systemd: false,
                launcher: &FakeLauncher::default(),
                ready: &yes,
            },
        );
        assert_eq!(finished, Finished::Exit(0));
        assert_eq!(std::fs::read(&i.program).unwrap(), NEW_NODE);

        // Under systemd: replaced, marker left, exit status 75; systemd
        // starts the new version and nothing is started here.
        let i = installed();
        let launcher = FakeLauncher::default();
        let finished = agent::finish(
            stage_one(&i),
            &agent::FinishContext {
                state_dir: &i.state,
                api,
                args,
                under_systemd: true,
                launcher: &launcher,
                ready: &never,
            },
        );
        assert_eq!(finished, Finished::Exit(UPDATE_RESTART_EXIT));
        assert_eq!(UPDATE_RESTART_EXIT, 75);
        assert!(launcher.started.lock().unwrap().is_empty());
        assert_eq!(std::fs::read(&i.program).unwrap(), NEW_NODE);
        assert_eq!(
            std::fs::read_to_string(i.state.join(agent::PENDING_RESTART_FILE)).unwrap(),
            "9.0.0\n"
        );
    }

    #[test]
    fn a_program_changed_after_its_check_is_not_started() {
        let api: SocketAddr = "127.0.0.1:42334".parse().unwrap();
        let i = installed();
        let staged = stage_one(&i);
        // Someone with access to the program's folder changes the staged
        // node between its check and the restart.
        std::fs::write(
            &staged.programs[0].staged,
            b"EVIL node 9.0.0, not a program",
        )
        .unwrap();
        let launcher = FakeLauncher::default();
        let finished = agent::finish(
            staged,
            &agent::FinishContext {
                state_dir: &i.state,
                api,
                args: Vec::new(),
                under_systemd: false,
                launcher: &launcher,
                ready: &|_: SocketAddr, _: &Version| true,
            },
        );
        assert!(matches!(finished, Finished::Resume(_)), "{finished:?}");
        assert!(launcher.started.lock().unwrap().is_empty());
        assert_eq!(std::fs::read(&i.program).unwrap(), b"TEST node 0.1.0");
    }

    #[test]
    fn the_test_key_is_refused_on_mainnet_without_a_request() {
        let transport = MemoryTransport::new();
        publish(&transport, false, archive());
        let updater = Updater::new(&transport, MemorySequenceStore::default());
        let i = installed();
        let v = current();
        let mainnet = CycleContext {
            network: qubiqoin_core::Network::Mainnet,
            ..cx(&i, &v, Mode::Install)
        };
        let cycle = agent::one_cycle(&updater, &mainnet, &FakeProber::default());
        assert!(matches!(cycle, Cycle::CouldNotCheck(_)), "{cycle:?}");
        assert!(transport.requests().is_empty());
    }
}
