//! End-to-end tests of the `qubiqoin-release` binary.
//!
//! The keys here are TEST keys: either derived from the public seeds below,
//! or created by `keygen --test-only` inside a temporary directory that is
//! deleted when the test ends. None of them is, or can become, a production
//! key: a TEST key file is marked as such, takes its passphrase from standard
//! input (the tests have no terminal), and the tool refuses to sign anything
//! for mainnet with it. What only a production key does (the passphrase typed
//! twice on a terminal, the full key derivation cost) is tested inside the
//! program, in `src/commands.rs` and `src/keyfile.rs`.

use qubiqoin_crypto::pqdual::{
    KEY_BUNDLE_LEN, ML_SIG_LEN, RELEASE_SIG_LEN, SEED_LEN, SecretBundle,
};
use qubiqoin_update::manifest::{Manifest, Network, Platform};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::OnceLock;

/// TEST ONLY. Public seed of the key the fixtures are signed with. Not a secret.
const TEST_ONLY_SEED: [u8; SEED_LEN] = [0x54; SEED_LEN];
/// TEST ONLY. Public seed of a second, unrelated key. Not a secret.
const TEST_ONLY_OTHER_SEED: [u8; SEED_LEN] = [0x55; SEED_LEN];
/// TEST ONLY. The public passphrase of every TEST key file made here, as the
/// line that is fed to standard input. Not a secret.
const TEST_ONLY_PASSPHRASE: &str = "TEST-ONLY passphrase, public\n";

fn tool() -> Command {
    Command::new(env!("CARGO_BIN_EXE_qubiqoin-release"))
}

/// Runs the tool without a terminal and with nothing on standard input.
fn run(args: &[&str]) -> Output {
    tool().args(args).stdin(Stdio::null()).output().unwrap()
}

/// Runs the tool with `input` on standard input.
fn run_with_input(args: &[&str], input: &str) -> Output {
    use std::io::Write as _;
    let mut child = tool()
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // The tool may end without reading (a refusal): a closed pipe is fine.
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    child.wait_with_output().unwrap()
}

/// Runs the tool with the TEST passphrase on standard input.
fn run_unlocked(args: &[&str]) -> Output {
    run_with_input(args, TEST_ONLY_PASSPHRASE)
}

/// A TEST key pair made by the tool: `(secret file, public file)`.
fn keygen_test_only(dir: &Path, name: &str, role: &str) -> (PathBuf, PathBuf) {
    let secret = dir.join(format!("{name}.secret"));
    let public = dir.join(format!("{name}.pub"));
    assert_ok(&run_unlocked(&[
        "keygen",
        "--test-only",
        "--role",
        role,
        "--out-secret",
        s(&secret),
        "--out-public",
        s(&public),
    ]));
    (secret, public)
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn s(path: &Path) -> &str {
    path.to_str().unwrap()
}

#[track_caller]
fn assert_ok(output: &Output) -> String {
    assert!(
        output.status.success(),
        "expected success, got {:?}\nstdout: {}\nstderr: {}",
        output.status,
        text(&output.stdout),
        text(&output.stderr)
    );
    text(&output.stdout)
}

/// The command failed: non-zero exit status and a message on standard error.
#[track_caller]
fn assert_fails(output: &Output) -> String {
    assert!(
        !output.status.success(),
        "expected failure, got success\nstdout: {}",
        text(&output.stdout)
    );
    assert_ne!(output.status.code(), Some(0));
    let stderr = text(&output.stderr);
    assert!(!stderr.trim().is_empty(), "a failure must say why");
    stderr
}

/// The public key file of the key with the public TEST `seed`.
fn write_test_public(dir: &Path, name: &str, seed: &[u8; SEED_LEN]) -> PathBuf {
    let public = dir.join(format!("{name}.pub"));
    std::fs::write(
        &public,
        qubiqoin_update::public_key_text(&SecretBundle::from_seed(seed).public()),
    )
    .unwrap();
    public
}

/// A signed release made once with the tool itself and shared by the tests.
struct Fixture {
    _dir: tempfile::TempDir,
    dir: PathBuf,
    secret: PathBuf,
    public: PathBuf,
    other_public: PathBuf,
    manifest: PathBuf,
    signature: PathBuf,
    /// A second manifest (next sequence) signed by the same key.
    manifest2: PathBuf,
    signature2: PathBuf,
    setup: PathBuf,
    tar: PathBuf,
}

const SETUP_NAME: &str = "QUBIQOIN-1.2.3-windows-x64-setup.exe";
const TAR_NAME: &str = "qubiqoin-1.2.3-linux-x64.tar.gz";

fn manifest_args<'a>(sequence: &'a str, out: &'a str, assets: &[&'a str]) -> Vec<&'a str> {
    let mut args = vec![
        "manifest",
        "--version",
        "1.2.3",
        "--network",
        "testnet",
        "--mandatory",
        "true",
        "--notes-url",
        "https://qubiqoin.org/releases/1.2.3",
        "--min-supported",
        "1.1.0",
        "--sequence",
        sequence,
        "--created",
        "1800000000",
        "--out",
        out,
    ];
    args.extend_from_slice(assets);
    args
}

fn fixture() -> &'static Fixture {
    static FIXTURE: OnceLock<Fixture> = OnceLock::new();
    FIXTURE.get_or_init(|| {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_path_buf();
        let (secret, public) = keygen_test_only(&dir, "test-only", "release");
        let other_public = write_test_public(&dir, "test-only-other", &TEST_ONLY_OTHER_SEED);
        let setup = dir.join(SETUP_NAME);
        let tar = dir.join(TAR_NAME);
        std::fs::write(&setup, b"MZ test installer, not a program").unwrap();
        std::fs::write(&tar, b"test archive, not an archive").unwrap();
        let manifest = dir.join("qubiqoin-testnet.manifest");
        let signature = dir.join("qubiqoin-testnet.manifest.sig");
        let manifest2 = dir.join("second.manifest");
        let signature2 = dir.join("second.manifest.sig");
        for (sequence, manifest, signature) in
            [("7", &manifest, &signature), ("8", &manifest2, &signature2)]
        {
            assert_ok(&run(&manifest_args(
                sequence,
                s(manifest),
                &[s(&tar), s(&setup)],
            )));
            assert_ok(&run_unlocked(&[
                "sign",
                "--secret",
                s(&secret),
                "--manifest",
                s(manifest),
                "--out",
                s(signature),
            ]));
        }
        Fixture {
            _dir: tmp,
            dir,
            secret,
            public,
            other_public,
            manifest,
            signature,
            manifest2,
            signature2,
            setup,
            tar,
        }
    })
}

fn verify_args<'a>(public: &'a Path, manifest: &'a Path, signature: &'a Path) -> Vec<&'a str> {
    vec![
        "verify",
        "--public",
        s(public),
        "--manifest",
        s(manifest),
        "--sig",
        s(signature),
    ]
}

/// A scratch directory inside the fixture directory.
fn scratch(name: &str) -> PathBuf {
    let dir = fixture().dir.join(name);
    std::fs::create_dir(&dir).unwrap();
    dir
}

// ------------------------------------------------------------------ keygen

#[test]
fn keygen_prints_only_the_fingerprint_and_never_overwrites() {
    let dir = tempfile::tempdir().unwrap();
    let secret = dir.path().join("release.secret");
    let public = dir.path().join("release.pub");
    let output = run_unlocked(&[
        "keygen",
        "--test-only",
        "--out-secret",
        s(&secret),
        "--out-public",
        s(&public),
    ]);
    let stdout = assert_ok(&output);
    // Standard output is one line: 64 hexadecimal digits.
    let fingerprint = stdout.strip_suffix('\n').expect("one line");
    assert_eq!(fingerprint.len(), 64, "{stdout:?}");
    assert!(
        fingerprint
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    );
    // Standard error says that this is a TEST key, and nothing else.
    let stderr = text(&output.stderr);
    assert!(stderr.contains("TEST release key"), "{stderr}");
    assert_eq!(stderr.lines().count(), 1, "{stderr}");
    assert!(!stderr.contains(TEST_ONLY_PASSPHRASE.trim()));

    // Audit finding QBQ-S-2: the secret file is not the seed. It is one line
    // of 448 hexadecimal digits that starts with the format's magic and
    // gives the key to nobody without the passphrase. Nothing of it is
    // printed, and it does not contain the fingerprint.
    let secret_text = std::fs::read_to_string(&secret).unwrap();
    let secret_hex = secret_text.trim();
    assert_eq!(secret_hex.len(), 448);
    let file = hex::decode(secret_hex).unwrap();
    assert_eq!(&file[..8], b"QBQSKENC");
    assert_eq!(
        file[8..12],
        [1, 2, 1, 1],
        "format 1, TEST, release, Argon2id"
    );
    assert_ne!(secret_hex.len(), 2 * SEED_LEN);
    for window in secret_hex.as_bytes().windows(8) {
        let piece = std::str::from_utf8(window).unwrap();
        assert!(
            !stdout.contains(piece) && !stderr.contains(piece),
            "secret key file content was printed"
        );
    }
    // Operating-system randomness: two key files share neither salt, nor
    // nonce, nor ciphertext.
    let (second_secret, _) = keygen_test_only(dir.path(), "second", "release");
    let second = hex::decode(std::fs::read_to_string(&second_secret).unwrap().trim()).unwrap();
    assert_eq!(file[..24], second[..24], "the same parameters");
    assert_ne!(file[24..56], second[24..56], "salt");
    assert_ne!(file[56..80], second[56..80], "nonce");
    assert_ne!(file[80..], second[80..], "sealed key");

    // The public file is a key bundle, and the fingerprint is its SHA3-256.
    let public_text = std::fs::read_to_string(&public).unwrap();
    assert_eq!(public_text.trim().len(), 2 * KEY_BUNDLE_LEN);
    let key = qubiqoin_update::parse_public_key_text(&public_text).unwrap();
    assert_eq!(fingerprint, qubiqoin_update::fingerprint(&key));
    assert_eq!(
        fingerprint,
        hex::encode(qubiqoin_update::digest::sha3_256(&key.to_bytes()))
    );
    assert_eq!(
        assert_ok(&run(&["fingerprint", "--public", s(&public)])),
        stdout
    );

    // A second run refuses, whichever of the two files exists, and changes nothing.
    let other_secret = dir.path().join("other.secret");
    let other_public = dir.path().join("other.pub");
    for (a, b) in [
        (&secret, &public),
        (&secret, &other_public),
        (&other_secret, &public),
    ] {
        let stderr = assert_fails(&run_unlocked(&[
            "keygen",
            "--test-only",
            "--out-secret",
            s(a),
            "--out-public",
            s(b),
        ]));
        assert!(stderr.contains("refusing to overwrite"), "{stderr}");
        assert!(!stderr.contains(&secret_hex[..16]));
    }
    assert_eq!(std::fs::read_to_string(&secret).unwrap(), secret_text);
    assert_eq!(std::fs::read_to_string(&public).unwrap(), public_text);
    assert!(!other_secret.exists() && !other_public.exists());
    // Both in one file, or into a folder that does not exist: refused, nothing left behind.
    let same = dir.path().join("same");
    assert_fails(&run_unlocked(&[
        "keygen",
        "--test-only",
        "--out-secret",
        s(&same),
        "--out-public",
        s(&same),
    ]));
    assert!(!same.exists());
    let nowhere = dir.path().join("missing").join("x.pub");
    assert_fails(&run_unlocked(&[
        "keygen",
        "--test-only",
        "--out-secret",
        s(&other_secret),
        "--out-public",
        s(&nowhere),
    ]));
    assert!(
        !other_secret.exists(),
        "a secret without its public key is removed"
    );

    // The new key signs and verifies, with its passphrase and with no other.
    let f = fixture();
    let signature = dir.path().join("fresh.sig");
    let sign = [
        "sign",
        "--secret",
        s(&secret),
        "--manifest",
        s(&f.manifest),
        "--out",
        s(&signature),
    ];
    for wrong in ["wrong passphrase\n", "\n", ""] {
        let stderr = assert_fails(&run_with_input(&sign, wrong));
        assert!(
            stderr.contains("wrong passphrase") || stderr.contains("passphrase"),
            "{stderr}"
        );
        assert!(!signature.exists());
    }
    assert_ok(&run_unlocked(&sign));
    assert_ok(&run(&verify_args(&public, &f.manifest, &signature)));
    assert_fails(&run(&verify_args(&f.public, &f.manifest, &signature)));
    // The backup check: the file opens with the passphrase and holds this key.
    let checked = assert_ok(&run_unlocked(&[
        "check-key",
        "--secret",
        s(&secret),
        "--public",
        s(&public),
    ]));
    assert!(checked.starts_with("OK:"), "{checked}");
    assert!(checked.contains(fingerprint), "{checked}");
    let stderr = assert_fails(&run_unlocked(&[
        "check-key",
        "--secret",
        s(&secret),
        "--public",
        s(&f.public),
    ]));
    assert!(stderr.contains("MISMATCH"), "{stderr}");
    assert_fails(&run_with_input(
        &["check-key", "--secret", s(&secret), "--public", s(&public)],
        "wrong passphrase\n",
    ));
}

/// The passphrase of a production key comes from a terminal and from nowhere
/// else. These tests have no terminal: every way of handing the tool a
/// passphrase must fail, and must not hang waiting for one.
#[test]
fn a_production_key_takes_its_passphrase_from_a_terminal_only() {
    let dir = tempfile::tempdir().unwrap();
    let secret = dir.path().join("release.secret");
    let public = dir.path().join("release.pub");
    let keygen = [
        "keygen",
        "--out-secret",
        s(&secret),
        "--out-public",
        s(&public),
    ];
    let passphrase = "a production passphrase, long enough";
    // Nothing on standard input; the passphrase piped in; piped in twice.
    for input in [
        None,
        Some(format!("{passphrase}\n")),
        Some(format!("{passphrase}\n{passphrase}\n")),
    ] {
        let output = match &input {
            None => run(&keygen),
            Some(input) => run_with_input(&keygen, input),
        };
        let stderr = assert_fails(&output);
        assert!(stderr.contains("typed on a terminal"), "{stderr}");
        assert!(!stderr.contains(passphrase), "{stderr}");
        assert!(!secret.exists() && !public.exists(), "nothing was written");
    }
    // No option carries a passphrase, under any plausible name.
    for option in [
        "--passphrase",
        "--password",
        "--pass",
        "--passphrase-file",
        "--passphrase-fd",
    ] {
        let mut args = keygen.to_vec();
        args.extend([option, passphrase]);
        let stderr = assert_fails(&run(&args));
        assert!(stderr.contains("unexpected argument"), "{option}: {stderr}");
        assert!(!secret.exists() && !public.exists());
    }
    for command in ["keygen", "sign", "rotate", "revoke", "check-key"] {
        let help = assert_ok(&run(&[command, "--help"])).to_lowercase();
        for option in ["--pass", "--password", "--passphrase", "--pin", "[env:"] {
            assert!(!help.contains(option), "{command} --help offers {option}");
        }
    }
    // No environment variable does either.
    let mut with_environment = tool();
    with_environment.args(keygen).stdin(Stdio::null());
    for name in [
        "QUBIQOIN_PASSPHRASE",
        "QUBIQOIN_RELEASE_PASSPHRASE",
        "QUBIQOIN_RELEASE_KEY_PASSPHRASE",
        "PASSPHRASE",
        "PASSWORD",
        "RPASSWORD",
    ] {
        with_environment.env(name, passphrase);
    }
    let stderr = assert_fails(&with_environment.output().unwrap());
    assert!(stderr.contains("typed on a terminal"), "{stderr}");
    assert!(!secret.exists() && !public.exists());

    // Unlocking is the same. There is no production key file to try it on
    // (making one needs a terminal), so a TEST key file is relabelled as a
    // production file. The tool then treats it as one: it wants a terminal,
    // and does not take the passphrase from the pipe. (With a terminal the
    // file would not open either: the class is part of what the passphrase
    // authenticates.)
    let (test_secret, _) = keygen_test_only(dir.path(), "test", "release");
    let mut bytes = hex::decode(std::fs::read_to_string(&test_secret).unwrap().trim()).unwrap();
    assert_eq!(bytes[9], 2);
    bytes[9] = 1;
    bytes[12..24].copy_from_slice(
        &[
            (1u32 << 20).to_le_bytes(),
            3u32.to_le_bytes(),
            4u32.to_le_bytes(),
        ]
        .concat(),
    );
    let relabelled = dir.path().join("relabelled.secret");
    std::fs::write(&relabelled, hex::encode(&bytes)).unwrap();
    let f = fixture();
    let stderr = assert_fails(&run_unlocked(&[
        "sign",
        "--secret",
        s(&relabelled),
        "--manifest",
        s(&f.manifest2),
        "--out",
        s(&dir.path().join("relabelled.sig")),
    ]));
    assert!(stderr.contains("typed on a terminal"), "{stderr}");
    assert!(!dir.path().join("relabelled.sig").exists());
}

#[cfg(unix)]
#[test]
fn keygen_secret_is_readable_by_its_owner_only() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    let (secret, _) = keygen_test_only(dir.path(), "release", "release");
    let mode = std::fs::metadata(&secret).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[cfg(windows)]
#[test]
fn keygen_secret_is_readable_by_its_owner_only() {
    let dir = tempfile::tempdir().unwrap();
    let (secret, public) = keygen_test_only(dir.path(), "release", "release");
    let powershell =
        PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()))
            .join("System32\\WindowsPowerShell\\v1.0\\powershell.exe");
    let sddl = |path: &Path| {
        let script = format!(
            "(Get-Acl -LiteralPath '{}').Sddl",
            s(path).replace('\'', "''")
        );
        let output = Command::new(&powershell)
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        text(&output.stdout).trim().to_string()
    };
    // Protected access list with one entry: full access for the owner.
    let secret_sddl = sddl(&secret);
    assert!(secret_sddl.ends_with("D:P(A;;FA;;;OW)"), "{secret_sddl}");
    // The public key is an ordinary file with the folder's inherited access list.
    assert!(!sddl(&public).ends_with("D:P(A;;FA;;;OW)"));
}

// ------------------------------------------------------- manifest and sign

#[test]
fn manifest_is_canonical_and_complete() {
    let f = fixture();
    let bytes = std::fs::read(&f.manifest).unwrap();
    let document = qubiqoin_update::ManifestDocument::parse(&bytes).unwrap();
    assert_eq!(document.encode().unwrap(), bytes);
    // Format 4, with the default rollout of a mandatory release from the
    // issue time.
    assert_eq!(document.format(), 4);
    assert_eq!(
        document.rollout,
        Some(qubiqoin_update::Rollout::standard(1_800_000_000, true))
    );
    let manifest = document.manifest;
    assert_eq!(&bytes[..8], b"QBQMANIF");
    assert_eq!(manifest.network, Network::Testnet);
    assert_eq!(manifest.version.to_string(), "1.2.3");
    assert_eq!(manifest.min_supported.to_string(), "1.1.0");
    assert_eq!(manifest.sequence, 7);
    assert_eq!(manifest.created, 1_800_000_000);
    // The default lifetime: 30 days.
    assert_eq!(manifest.lifetime, 30 * 86_400);
    assert_eq!(manifest.expires(), 1_802_592_000);
    assert!(manifest.mandatory);
    assert_eq!(manifest.notes_url, "https://qubiqoin.org/releases/1.2.3");
    // Given as tar then setup; stored in platform order.
    let assets: Vec<_> = manifest
        .assets
        .iter()
        .map(|a| (a.platform, a.name.as_str(), a.length))
        .collect();
    assert_eq!(
        assets,
        [
            (Platform::WindowsX64Setup, SETUP_NAME, 32),
            (Platform::LinuxX64Tar, TAR_NAME, 28),
        ]
    );
    let setup = qubiqoin_update::digest::of_file(&f.setup).unwrap();
    assert_eq!(manifest.assets[0].sha256, setup.sha256);
    assert_eq!(manifest.assets[0].sha3_256, setup.sha3_256);
    // The signature file is exactly ml_sig || slh_sig.
    assert_eq!(
        std::fs::metadata(&f.signature).unwrap().len(),
        RELEASE_SIG_LEN as u64
    );
    // Building the same manifest again gives the same bytes.
    let again = scratch("again").join("again.manifest");
    assert_ok(&run(&manifest_args(
        "7",
        s(&again),
        &[s(&f.setup), s(&f.tar)],
    )));
    assert_eq!(std::fs::read(&again).unwrap(), bytes);
    // Another lifetime is another manifest, and is what was asked for.
    let week = scratch("week").join("week.manifest");
    let mut args = manifest_args("7", s(&week), &[s(&f.setup), s(&f.tar)]);
    args.extend(["--lifetime-days", "7"]);
    let stdout = assert_ok(&run(&args));
    assert!(stdout.contains("7 days after it was created"), "{stdout}");
    let short = Manifest::parse(&std::fs::read(&week).unwrap()).unwrap();
    assert_eq!(short.lifetime, 7 * 86_400);
    assert_eq!(short.expires(), 1_800_000_000 + 7 * 86_400);
}

#[test]
fn manifest_refuses_bad_input_with_a_non_zero_exit() {
    let f = fixture();
    let dir = scratch("bad-manifest");
    let out = dir.join("out.manifest");
    let good = manifest_args("7", s(&out), &[s(&f.setup)]);
    let with = |flag: &str, value: &str| {
        let mut args: Vec<String> = good.iter().map(|a| a.to_string()).collect();
        let at = args.iter().position(|a| a == flag).unwrap();
        args[at + 1] = value.to_string();
        args
    };
    for (flag, value) in [
        ("--version", "1.2"),
        ("--version", "1.2.3.4"),
        ("--version", "01.2.3"),
        ("--version", "1.2.4"),
        // Contains "1.2.3" as text, but is another version (QBQ-S-12).
        ("--version", "11.2.3"),
        ("--network", "moon"),
        ("--network", "MAINNET"),
        ("--mandatory", "yes"),
        ("--mandatory", "1"),
        ("--notes-url", "http://qubiqoin.org/x"),
        ("--notes-url", "not a url"),
        ("--min-supported", "2.0.0"),
        ("--sequence", "0"),
        ("--sequence", "-1"),
        ("--sequence", "seven"),
        ("--created", "soon"),
    ] {
        let args = with(flag, value);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        assert_fails(&run(&args));
        assert!(!out.exists(), "{flag} {value}: nothing may be written");
    }
    // A lifetime outside 1 to 90 days.
    for days in ["0", "91", "365", "-1", "a month"] {
        let mut args = good.clone();
        args.extend(["--lifetime-days", days]);
        assert_fails(&run(&args));
        assert!(!out.exists(), "--lifetime-days {days}");
    }
    // No assets, an asset that does not exist, an unknown platform, a missing flag.
    assert_fails(&run(&manifest_args("7", s(&out), &[])));
    assert_fails(&run(&manifest_args(
        "7",
        s(&out),
        &[s(&dir.join(SETUP_NAME))],
    )));
    let unknown = dir.join("thing-1.2.3.bin");
    std::fs::write(&unknown, b"x").unwrap();
    assert_fails(&run(&manifest_args("7", s(&out), &[s(&unknown)])));
    let twice = format!("windows-x64-setup={}", s(&unknown));
    assert_fails(&run(&manifest_args("7", s(&out), &[s(&f.setup), &twice])));
    let no_sequence: Vec<&str> = good
        .iter()
        .copied()
        .filter(|a| *a != "--sequence" && *a != "7")
        .collect();
    assert_fails(&run(&no_sequence));
    assert!(!out.exists());
    // An existing output file is never overwritten.
    std::fs::write(&out, b"keep").unwrap();
    let stderr = assert_fails(&run(&good));
    assert!(stderr.contains("refusing to overwrite"), "{stderr}");
    assert_eq!(std::fs::read(&out).unwrap(), b"keep");
}

#[test]
fn sign_refuses_what_it_should_not_sign() {
    let f = fixture();
    let dir = scratch("bad-sign");
    let out = dir.join("out.sig");
    let sign = |secret: &str, manifest: &Path, out: &Path| {
        run_unlocked(&[
            "sign",
            "--secret",
            secret,
            "--manifest",
            s(manifest),
            "--out",
            s(out),
        ])
    };
    // Not a manifest: arbitrary bytes, a truncated manifest, a manifest with a byte appended.
    let bytes = std::fs::read(&f.manifest).unwrap();
    let mut longer = bytes.clone();
    longer.push(0);
    for (name, content) in [
        ("garbage", b"SHA256SUMS or anything else".to_vec()),
        ("short", bytes[..bytes.len() - 1].to_vec()),
        ("long", longer),
        ("empty", Vec::new()),
        ("huge", vec![0u8; 100_000]),
    ] {
        let path = dir.join(name);
        std::fs::write(&path, content).unwrap();
        let stderr = assert_fails(&sign(s(&f.secret), &path, &out));
        assert!(!out.exists(), "{name}");
        assert!(!stderr.contains("5454"), "{name}: {stderr}");
    }
    // A bad secret: the public key, a short file, a missing file, a key file
    // cut short, and the old format (the bare seed in a file), which is no
    // longer read. The key is never echoed.
    let short = dir.join("short.secret");
    std::fs::write(&short, &hex::encode(TEST_ONLY_SEED)[..200]).unwrap();
    let plain = dir.join("plain.secret");
    std::fs::write(&plain, format!("{}\n", hex::encode(TEST_ONLY_SEED))).unwrap();
    let cut = dir.join("cut.secret");
    let key_file = std::fs::read_to_string(&f.secret).unwrap();
    std::fs::write(&cut, &key_file[..key_file.len() - 3]).unwrap();
    for secret in [
        s(&f.public),
        s(&short),
        s(&dir.join("missing.secret")),
        s(&cut),
        s(&plain),
    ] {
        let stderr = assert_fails(&sign(secret, &f.manifest, &out));
        assert!(!stderr.contains("5454"), "{stderr}");
        assert!(!out.exists());
    }
    let stderr = assert_fails(&sign(s(&plain), &f.manifest, &out));
    assert!(stderr.contains("not encrypted"), "{stderr}");
    // A key file with one changed character: the passphrase no longer opens it.
    let mut changed = key_file.clone().into_bytes();
    changed[300] = if changed[300] == b'0' { b'1' } else { b'0' };
    let damaged = dir.join("damaged.secret");
    std::fs::write(&damaged, changed).unwrap();
    let stderr = assert_fails(&sign(s(&damaged), &f.manifest, &out));
    assert!(
        stderr.contains("wrong passphrase, or the secret key file is damaged"),
        "{stderr}"
    );
    assert!(!out.exists());
    // A TEST key does not sign for mainnet.
    let mainnet = dir.join("mainnet.manifest");
    let mut args = manifest_args("1", s(&mainnet), &[s(&f.setup)]);
    let at = args.iter().position(|a| *a == "testnet").unwrap();
    args[at] = "mainnet";
    assert_ok(&run(&args));
    let stderr = assert_fails(&sign(s(&f.secret), &mainnet, &out));
    assert!(stderr.contains("TEST key"), "{stderr}");
    assert!(!out.exists());
    // A format-3 manifest (no rollout: everybody at once), however valid,
    // is not signed (QBQ-A2-1).
    let format_3 = dir.join("format-3.manifest");
    let document = qubiqoin_update::ManifestDocument::parse(&bytes).unwrap();
    std::fs::write(&format_3, document.manifest.encode().unwrap()).unwrap();
    let stderr = assert_fails(&sign(s(&f.secret), &format_3, &out));
    assert!(stderr.contains("format-3 manifest"), "{stderr}");
    assert!(!out.exists());
    // Missing manifest.
    assert_fails(&sign(s(&f.secret), &dir.join("missing.manifest"), &out));
    // An existing signature file is never overwritten.
    std::fs::write(&out, b"keep").unwrap();
    let stderr = assert_fails(&sign(s(&f.secret), &f.manifest, &out));
    assert!(stderr.contains("refusing to overwrite"), "{stderr}");
    assert_eq!(std::fs::read(&out).unwrap(), b"keep");
}

#[test]
fn sign_reads_the_secret_from_standard_input() {
    use std::io::Write as _;
    let f = fixture();
    let dir = scratch("stdin");
    let out = dir.join("stdin.sig");
    let log = dir.join("offline-key.signing-log");
    let public = write_test_public(&dir, "offline", &TEST_ONLY_SEED);
    // As Windows PowerShell pipes it: byte-order mark first, CRLF last.
    let seed = format!("\u{feff}{}\r\n", hex::encode(TEST_ONLY_SEED));
    // A key that has no file has no place for its signing log: it is named.
    let without_log = [
        "sign",
        "--secret",
        "-",
        "--manifest",
        s(&f.manifest),
        "--out",
        s(&out),
    ];
    let stderr = assert_fails(&run_with_input(&without_log, &seed));
    assert!(stderr.contains("--log FILE is required"), "{stderr}");
    assert!(!stderr.contains("5454"), "{stderr}");
    assert!(!out.exists());
    let mut with_log = without_log.to_vec();
    with_log.extend(["--log", s(&log)]);
    let mut child = tool()
        .args(&with_log)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(seed.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    let stdout = assert_ok(&output);
    assert!(!stdout.contains("5454"), "the key must not be printed");
    assert!(!text(&output.stderr).contains("5454"));
    assert_ok(&run(&verify_args(&public, &f.manifest, &out)));
    assert!(
        std::fs::read_to_string(&log)
            .unwrap()
            .contains("manifest testnet 7 ")
    );
    // The log holds for this way in as well: sequence 7 again, for another
    // manifest, is refused.
    let other = dir.join("other.manifest");
    assert_ok(&run(&manifest_args("7", s(&other), &[s(&f.setup)])));
    let other_sig = dir.join("other.sig");
    let stderr = assert_fails(&run_with_input(
        &[
            "sign",
            "--secret",
            "-",
            "--manifest",
            s(&other),
            "--out",
            s(&other_sig),
            "--log",
            s(&log),
        ],
        &seed,
    ));
    assert!(stderr.contains("sequence 7 is not above 7"), "{stderr}");
    assert!(!other_sig.exists());
    // Something that is not a seed on standard input.
    let bad_out = dir.join("bad.sig");
    for bad in ["", "not a key\n", &seed[..100]] {
        let stderr = assert_fails(&run_with_input(
            &[
                "sign",
                "--secret",
                "-",
                "--manifest",
                s(&f.manifest2),
                "--out",
                s(&bad_out),
                "--log",
                s(&log),
            ],
            bad,
        ));
        assert!(stderr.contains("not 128 bytes of hexadecimal"), "{stderr}");
        assert!(!stderr.contains("5454"), "{stderr}");
        assert!(!bad_out.exists());
    }
}

/// Audit finding QBQ-S-21 through the program: the tool keeps a log next to
/// the key and refuses a sequence number that is not above the last one.
#[test]
fn sign_refuses_a_sequence_number_that_was_used_or_passed() {
    let f = fixture();
    let dir = scratch("sequence");
    let (secret, public) = keygen_test_only(&dir, "sequence", "release");
    let log = dir.join("sequence.secret.signing-log");
    let sign = |manifest: &Path, out: &Path| {
        run_unlocked(&[
            "sign",
            "--secret",
            s(&secret),
            "--manifest",
            s(manifest),
            "--out",
            s(out),
        ])
    };
    let manifest = |name: &str, sequence: &str, asset: &Path| {
        let path = dir.join(format!("{name}.manifest"));
        assert_ok(&run(&manifest_args(sequence, s(&path), &[s(asset)])));
        path
    };
    let ten = manifest("ten", "10", &f.setup);
    let stdout = assert_ok(&sign(&ten, &dir.join("ten.sig")));
    assert!(stdout.contains(s(&log)), "{stdout}");
    let logged = std::fs::read_to_string(&log).unwrap();
    assert_eq!(logged.lines().count(), 2, "{logged}");
    assert!(
        logged.starts_with("qubiqoin-signing-log 1\nmanifest testnet 10 "),
        "{logged}"
    );
    // The same number for other content, a lower number, and one far below.
    for (name, sequence) in [("ten-other", "10"), ("nine", "9"), ("one", "1")] {
        let path = manifest(name, sequence, &f.tar);
        let out = dir.join(format!("{name}.sig"));
        let stderr = assert_fails(&sign(&path, &out));
        assert!(stderr.contains("is not above 10"), "{name}: {stderr}");
        assert!(stderr.contains("Use sequence 11"), "{name}: {stderr}");
        assert!(!out.exists(), "{name}");
    }
    assert_eq!(std::fs::read_to_string(&log).unwrap(), logged);
    // The very same manifest again is not a reuse.
    assert_ok(&sign(&ten, &dir.join("ten-again.sig")));
    assert_eq!(std::fs::read_to_string(&log).unwrap(), logged);
    // The next number is signed and logged, and verifies.
    let eleven = manifest("eleven", "11", &f.tar);
    let output = sign(&eleven, &dir.join("eleven.sig"));
    assert_ok(&output);
    // The manifest before it had the Windows installer and this one has not:
    // the tool says so.
    let stderr = text(&output.stderr);
    assert!(stderr.contains("warning"), "{stderr}");
    assert!(stderr.contains("windows-x64-setup"), "{stderr}");
    assert_ok(&run(&verify_args(
        &public,
        &eleven,
        &dir.join("eleven.sig"),
    )));
    assert_eq!(std::fs::read_to_string(&log).unwrap().lines().count(), 3);
    // A log that cannot be read as it was written stops the tool.
    let complete = std::fs::read_to_string(&log).unwrap();
    std::fs::write(&log, format!("{complete}not a line of the log\n")).unwrap();
    let twelve = manifest("twelve", "12", &f.setup);
    let stderr = assert_fails(&sign(&twelve, &dir.join("twelve.sig")));
    assert!(stderr.contains("damaged"), "{stderr}");
    assert!(!dir.join("twelve.sig").exists());
    std::fs::write(&log, complete).unwrap();
    assert_ok(&sign(&twelve, &dir.join("twelve.sig")));
}

// -------------------------------------------------------------- key records

/// The root key replaces and revokes the release key; the record verifies
/// against the root public key only. Everything through the program.
#[test]
fn rotate_revoke_and_verify_key_record() {
    let f = fixture();
    let dir = scratch("rotation");
    let (root_secret, root_public) = keygen_test_only(&dir, "root", "root");
    let (_, next_public) = keygen_test_only(&dir, "next", "release");
    let record = dir.join("qubiqoin-release-key.rotation");
    let signature = dir.join("qubiqoin-release-key.rotation.sig");
    let stdout = assert_ok(&run_unlocked(&[
        "rotate",
        "--root-secret",
        s(&root_secret),
        "--epoch",
        "1",
        "--new-public",
        s(&next_public),
        "--out",
        s(&record),
        "--created",
        "1800000000",
    ]));
    assert!(stdout.contains("replace the release key"), "{stdout}");
    let bytes = std::fs::read(&record).unwrap();
    assert_eq!(bytes.len(), 2693);
    assert_eq!(&bytes[..8], b"QBQROTAT");
    let parsed = qubiqoin_update::KeyRecord::parse(&bytes).unwrap();
    assert_eq!((parsed.epoch, parsed.created), (1, 1_800_000_000));
    let next_key =
        qubiqoin_update::parse_public_key_text(&std::fs::read_to_string(&next_public).unwrap())
            .unwrap();
    assert_eq!(parsed.release_key(), Some(&next_key));
    assert_eq!(
        std::fs::metadata(&signature).unwrap().len(),
        RELEASE_SIG_LEN as u64
    );
    let verify = |public: &Path, record: &Path, signature: &Path| {
        run(&[
            "verify-key-record",
            "--root-public",
            s(public),
            "--record",
            s(record),
            "--sig",
            s(signature),
        ])
    };
    let stdout = assert_ok(&verify(&root_public, &record, &signature));
    assert!(stdout.starts_with("OK: valid ML-DSA-87 + SLH-DSA-SHAKE-256s signature by root key"));
    assert!(
        stdout.contains(&qubiqoin_update::fingerprint(&next_key)),
        "{stdout}"
    );
    // Under any other key, with a changed record, with a changed signature.
    for other in [&next_public, &f.public, &f.other_public] {
        let stderr = assert_fails(&verify(other, &record, &signature));
        assert!(stderr.contains("INVALID signature"), "{stderr}");
    }
    let mut changed = bytes.clone();
    changed[19] = 2;
    let changed_record = dir.join("changed.rotation");
    std::fs::write(&changed_record, &changed).unwrap();
    assert_fails(&verify(&root_public, &changed_record, &signature));
    let mut bad_signature = std::fs::read(&signature).unwrap();
    bad_signature[ML_SIG_LEN + 5] ^= 1;
    let bad = dir.join("bad.sig");
    std::fs::write(&bad, bad_signature).unwrap();
    assert_fails(&verify(&root_public, &record, &bad));
    // A key record is not a manifest and the reverse.
    let stderr = assert_fails(&run(&verify_args(&root_public, &record, &signature)));
    assert!(stderr.contains("not a canonical manifest"), "{stderr}");
    assert_fails(&verify(&f.public, &f.manifest, &f.signature));

    // The release key cannot rotate: its file is refused, whatever it signs.
    let stderr = assert_fails(&run_unlocked(&[
        "rotate",
        "--root-secret",
        s(&f.secret),
        "--epoch",
        "1",
        "--new-public",
        s(&next_public),
        "--out",
        s(&dir.join("by-release-key.rotation")),
    ]));
    assert!(
        stderr.contains("this command needs the root key"),
        "{stderr}"
    );
    assert!(!dir.join("by-release-key.rotation").exists());
    // And the root key file does not sign manifests.
    let stderr = assert_fails(&run_unlocked(&[
        "sign",
        "--secret",
        s(&root_secret),
        "--manifest",
        s(&f.manifest2),
        "--out",
        s(&dir.join("by-root-key.sig")),
    ]));
    assert!(
        stderr.contains("this command needs the release key"),
        "{stderr}"
    );

    // The epoch is used once; the root key does not name itself.
    let again = dir.join("again.rotation");
    let rotate_again = |epoch: &str, new_public: &Path| {
        run_unlocked(&[
            "rotate",
            "--root-secret",
            s(&root_secret),
            "--epoch",
            epoch,
            "--new-public",
            s(new_public),
            "--out",
            s(&again),
        ])
    };
    let stderr = assert_fails(&rotate_again("1", &f.public));
    assert!(stderr.contains("epoch 1 is not above 1"), "{stderr}");
    assert_fails(&rotate_again("0", &f.public));
    let stderr = assert_fails(&rotate_again("2", &root_public));
    assert!(stderr.contains("the root key itself"), "{stderr}");
    assert!(!again.exists() && !dir.join("again.rotation.sig").exists());

    // Revocation.
    let revocation = dir.join("revocation.rotation");
    let stdout = assert_ok(&run_unlocked(&[
        "revoke",
        "--root-secret",
        s(&root_secret),
        "--epoch",
        "2",
        "--out",
        s(&revocation),
    ]));
    assert!(stdout.contains("revoke the release key"), "{stdout}");
    assert_eq!(std::fs::metadata(&revocation).unwrap().len(), 36);
    let stdout = assert_ok(&verify(
        &root_public,
        &revocation,
        &dir.join("revocation.rotation.sig"),
    ));
    assert!(stdout.contains("no update is accepted"), "{stdout}");
    let log = std::fs::read_to_string(dir.join("root.secret.signing-log")).unwrap();
    assert_eq!(log.lines().count(), 3, "{log}");
}

// ------------------------------------------------------------------ verify

#[test]
fn verify_accepts_the_signed_release_and_its_files() {
    let f = fixture();
    let stdout = assert_ok(&run(&verify_args(&f.public, &f.manifest, &f.signature)));
    assert!(
        stdout.starts_with("OK: valid ML-DSA-87 + SLH-DSA-SHAKE-256s signature"),
        "{stdout}"
    );
    assert!(stdout.contains("1.2.3") && stdout.contains("testnet") && stdout.contains(SETUP_NAME));
    let mut args = verify_args(&f.public, &f.manifest, &f.signature);
    args.extend(["--asset", s(&f.setup), "--asset", s(&f.tar)]);
    let stdout = assert_ok(&run(&args));
    assert_eq!(
        stdout
            .matches("name, length, SHA-256 and SHA3-256 match")
            .count(),
        2
    );
    // With the right fingerprint expected.
    let fingerprint = assert_ok(&run(&["fingerprint", "--public", s(&f.public)]));
    let mut args = verify_args(&f.public, &f.manifest, &f.signature);
    args.extend(["--expect-fingerprint", fingerprint.trim()]);
    assert_ok(&run(&args));
    let mut args = verify_args(&f.public, &f.manifest, &f.signature);
    let wrong = "0".repeat(64);
    args.extend(["--expect-fingerprint", wrong.as_str()]);
    assert_fails(&run(&args));
}

#[test]
fn verify_rejects_every_kind_of_bad_signature() {
    let f = fixture();
    let dir = scratch("bad-signature");
    let good = std::fs::read(&f.signature).unwrap();
    let other = std::fs::read(&f.signature2).unwrap();
    assert_eq!(good.len(), RELEASE_SIG_LEN);
    let mut ml_flipped = good.clone();
    ml_flipped[10] ^= 1;
    let mut slh_flipped = good.clone();
    slh_flipped[ML_SIG_LEN + 10] ^= 1;
    let mut longer = good.clone();
    longer.push(0);
    let cases: Vec<(&str, Vec<u8>)> = vec![
        // Only the ML-DSA component valid: the SLH-DSA half is a genuine
        // signature by the same key over another manifest.
        (
            "only-ml-dsa",
            [&good[..ML_SIG_LEN], &other[ML_SIG_LEN..]].concat(),
        ),
        // Only the SLH-DSA component valid.
        (
            "only-slh-dsa",
            [&other[..ML_SIG_LEN], &good[ML_SIG_LEN..]].concat(),
        ),
        ("ml-dsa-bit", ml_flipped),
        ("slh-dsa-bit", slh_flipped),
        ("ml-dsa-alone", good[..ML_SIG_LEN].to_vec()),
        ("slh-dsa-alone", good[ML_SIG_LEN..].to_vec()),
        (
            "swapped",
            [&good[ML_SIG_LEN..], &good[..ML_SIG_LEN]].concat(),
        ),
        ("another-release", other.clone()),
        ("too-long", longer),
        ("empty", Vec::new()),
        ("hex-text", hex::encode(&good).into_bytes()),
    ];
    for (name, signature) in cases {
        let path = dir.join(name);
        std::fs::write(&path, signature).unwrap();
        let stderr = assert_fails(&run(&verify_args(&f.public, &f.manifest, &path)));
        assert!(
            stderr.contains("INVALID") || stderr.contains("larger than"),
            "{name}: {stderr}"
        );
    }
    // The signature of one manifest never fits another, in either direction.
    assert_ok(&run(&verify_args(&f.public, &f.manifest2, &f.signature2)));
    assert_fails(&run(&verify_args(&f.public, &f.manifest2, &f.signature)));
    // The right signature under the wrong key.
    let stderr = assert_fails(&run(&verify_args(
        &f.other_public,
        &f.manifest,
        &f.signature,
    )));
    assert!(stderr.contains("INVALID signature"), "{stderr}");
    // The secret key file, or the manifest, given as the public key.
    assert_fails(&run(&verify_args(&f.secret, &f.manifest, &f.signature)));
    assert_fails(&run(&verify_args(&f.manifest, &f.manifest, &f.signature)));
    // Missing files.
    assert_fails(&run(&verify_args(
        &dir.join("no.pub"),
        &f.manifest,
        &f.signature,
    )));
    assert_fails(&run(&verify_args(
        &f.public,
        &dir.join("no.manifest"),
        &f.signature,
    )));
    assert_fails(&run(&verify_args(
        &f.public,
        &f.manifest,
        &dir.join("no.sig"),
    )));
}

#[test]
fn verify_rejects_a_manifest_altered_by_one_byte() {
    let f = fixture();
    let dir = scratch("altered-manifest");
    let bytes = std::fs::read(&f.manifest).unwrap();
    for at in [
        0,
        9,
        19,
        21,
        32,
        40,
        48,
        52,
        bytes.len() / 2,
        bytes.len() - 1,
    ] {
        let mut altered = bytes.clone();
        altered[at] ^= 0x01;
        let path = dir.join(format!("altered-{at}.manifest"));
        std::fs::write(&path, altered).unwrap();
        let stderr = assert_fails(&run(&verify_args(&f.public, &path, &f.signature)));
        assert!(stderr.contains("INVALID signature"), "byte {at}: {stderr}");
    }
}

#[test]
fn verify_rejects_assets_that_do_not_match() {
    let f = fixture();
    let dir = scratch("bad-assets");
    let verify_asset = |asset: &Path| {
        let mut args = verify_args(&f.public, &f.manifest, &f.signature);
        args.extend(["--asset", s(asset)]);
        run(&args)
    };
    let truth = std::fs::read(&f.setup).unwrap();
    // Same name, same length, one byte different: both hashes differ.
    let content = dir.join("content");
    std::fs::create_dir(&content).unwrap();
    let mut altered = truth.clone();
    altered[5] ^= 1;
    std::fs::write(content.join(SETUP_NAME), &altered).unwrap();
    let stderr = assert_fails(&verify_asset(&content.join(SETUP_NAME)));
    assert!(stderr.contains("SHA-256"), "{stderr}");
    // Same name, wrong length.
    let length = dir.join("length");
    std::fs::create_dir(&length).unwrap();
    std::fs::write(length.join(SETUP_NAME), &truth[..truth.len() - 1]).unwrap();
    let stderr = assert_fails(&verify_asset(&length.join(SETUP_NAME)));
    assert!(stderr.contains("bytes"), "{stderr}");
    // Right content under another name, even one that differs only in case.
    for name in ["renamed-1.2.3.exe", "qubiqoin-1.2.3-windows-x64-setup.exe"] {
        let renamed = dir.join(name);
        if cfg!(windows) && name.eq_ignore_ascii_case(SETUP_NAME) {
            // The file system would open the original; use a separate folder.
            let case = dir.join("case");
            std::fs::create_dir(&case).unwrap();
            std::fs::write(case.join(name), &truth).unwrap();
            let stderr = assert_fails(&verify_asset(&case.join(name)));
            assert!(stderr.contains("not a file of this release"), "{stderr}");
            continue;
        }
        std::fs::write(&renamed, &truth).unwrap();
        let stderr = assert_fails(&verify_asset(&renamed));
        assert!(stderr.contains("not a file of this release"), "{stderr}");
    }
    // The other asset's content under this asset's name.
    let crossed = dir.join("crossed");
    std::fs::create_dir(&crossed).unwrap();
    std::fs::copy(&f.tar, crossed.join(SETUP_NAME)).unwrap();
    assert_fails(&verify_asset(&crossed.join(SETUP_NAME)));
    // A missing asset. One bad asset fails the run even next to a good one.
    assert_fails(&verify_asset(&dir.join("missing").join(SETUP_NAME)));
    let altered_setup = content.join(SETUP_NAME);
    let mut args = verify_args(&f.public, &f.manifest, &f.signature);
    args.extend(["--asset", s(&f.tar), "--asset", s(&altered_setup)]);
    assert_fails(&run(&args));
    // The control.
    assert_ok(&verify_asset(&f.setup));
}

// -------------------------------------------------------------------- misc

#[test]
fn sums_writes_the_classic_file() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("b.bin"), b"abc").unwrap();
    std::fs::write(dir.path().join("a.bin"), b"").unwrap();
    let want = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855  a.bin\n\
                ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  b.bin\n";
    assert_eq!(assert_ok(&run(&["sums", s(dir.path())])), want);
    assert_eq!(
        std::fs::read_to_string(dir.path().join("SHA256SUMS")).unwrap(),
        want
    );
    assert_fails(&run(&["sums", s(&dir.path().join("missing"))]));
    let empty = tempfile::tempdir().unwrap();
    assert_fails(&run(&["sums", s(empty.path())]));
}

#[test]
fn usage_errors_exit_non_zero() {
    let cases: [&[&str]; 17] = [
        &[],
        &["frobnicate"],
        &["keygen"],
        &["keygen", "--out-secret", "x"],
        &[
            "keygen",
            "--out-secret",
            "x",
            "--out-public",
            "y",
            "--role",
            "owner",
        ],
        &["fingerprint"],
        &["sign"],
        &["verify"],
        &["sums"],
        &["manifest"],
        &["verify", "--public"],
        &["sign-coins", "a", "b"],
        &["rotate"],
        &["rotate", "--root-secret", "x", "--epoch", "one"],
        &["revoke"],
        &["verify-key-record"],
        &["check-key"],
    ];
    for args in cases {
        assert_fails(&run(args));
    }
    assert_ok(&run(&["--help"]));
    assert_ok(&run(&["--version"]));
    // The public key file of a fingerprint must be a public key.
    let f = fixture();
    assert_fails(&run(&["fingerprint", "--public", s(&f.secret)]));
    assert_fails(&run(&["fingerprint", "--public", s(&f.manifest)]));
    assert_fails(&run(&[
        "fingerprint",
        "--public",
        s(&f.dir.join("missing.pub")),
    ]));
}
