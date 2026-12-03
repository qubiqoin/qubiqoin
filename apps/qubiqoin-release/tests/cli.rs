//! End-to-end tests of the `qubiqoin-release` binary.
//!
//! The keys here are TEST keys: either derived from the public seed below, or
//! created by `keygen` inside a temporary directory that is deleted when the
//! test ends. None of them is, or can become, a production key.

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

fn tool() -> Command {
    Command::new(env!("CARGO_BIN_EXE_qubiqoin-release"))
}

fn run(args: &[&str]) -> Output {
    tool().args(args).stdin(Stdio::null()).output().unwrap()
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

fn write_test_key(dir: &Path, name: &str, seed: &[u8; SEED_LEN]) -> (PathBuf, PathBuf) {
    let secret = dir.join(format!("{name}.secret"));
    let public = dir.join(format!("{name}.pub"));
    std::fs::write(&secret, format!("{}\n", hex::encode(seed))).unwrap();
    std::fs::write(
        &public,
        qubiqoin_update::public_key_text(&SecretBundle::from_seed(seed).public()),
    )
    .unwrap();
    (secret, public)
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
        let (secret, public) = write_test_key(&dir, "test-only", &TEST_ONLY_SEED);
        let (_, other_public) = write_test_key(&dir, "test-only-other", &TEST_ONLY_OTHER_SEED);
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
            assert_ok(&run(&[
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
    let output = run(&[
        "keygen",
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
    assert!(text(&output.stderr).is_empty(), "nothing on standard error");

    // The secret is 128 bytes of hexadecimal; none of it was printed.
    let secret_text = std::fs::read_to_string(&secret).unwrap();
    let secret_hex = secret_text.trim();
    assert_eq!(secret_hex.len(), 2 * SEED_LEN);
    let seed: [u8; SEED_LEN] = hex::decode(secret_hex).unwrap().try_into().unwrap();
    for window in secret_hex.as_bytes().windows(8) {
        let piece = std::str::from_utf8(window).unwrap();
        assert!(
            !stdout.contains(piece),
            "secret material on standard output"
        );
    }
    // Operating-system randomness: not a constant, not all one byte.
    assert!(seed.iter().any(|b| *b != seed[0]));

    // The public file is the key of that seed, and the fingerprint is its SHA3-256.
    let public_text = std::fs::read_to_string(&public).unwrap();
    assert_eq!(public_text.trim().len(), 2 * KEY_BUNDLE_LEN);
    let key = qubiqoin_update::parse_public_key_text(&public_text).unwrap();
    assert_eq!(key, SecretBundle::from_seed(&seed).public());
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
        let stderr = assert_fails(&run(&[
            "keygen",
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
    assert_fails(&run(&[
        "keygen",
        "--out-secret",
        s(&same),
        "--out-public",
        s(&same),
    ]));
    assert!(!same.exists());
    let nowhere = dir.path().join("missing").join("x.pub");
    assert_fails(&run(&[
        "keygen",
        "--out-secret",
        s(&other_secret),
        "--out-public",
        s(&nowhere),
    ]));
    assert!(
        !other_secret.exists(),
        "a secret without its public key is removed"
    );

    // The new key signs and verifies.
    let f = fixture();
    let signature = dir.path().join("fresh.sig");
    assert_ok(&run(&[
        "sign",
        "--secret",
        s(&secret),
        "--manifest",
        s(&f.manifest),
        "--out",
        s(&signature),
    ]));
    assert_ok(&run(&verify_args(&public, &f.manifest, &signature)));
    assert_fails(&run(&verify_args(&f.public, &f.manifest, &signature)));
}

#[cfg(unix)]
#[test]
fn keygen_secret_is_readable_by_its_owner_only() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    let secret = dir.path().join("release.secret");
    let public = dir.path().join("release.pub");
    assert_ok(&run(&[
        "keygen",
        "--out-secret",
        s(&secret),
        "--out-public",
        s(&public),
    ]));
    let mode = std::fs::metadata(&secret).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[cfg(windows)]
#[test]
fn keygen_secret_is_readable_by_its_owner_only() {
    let dir = tempfile::tempdir().unwrap();
    let secret = dir.path().join("release.secret");
    let public = dir.path().join("release.pub");
    assert_ok(&run(&[
        "keygen",
        "--out-secret",
        s(&secret),
        "--out-public",
        s(&public),
    ]));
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
    let manifest = Manifest::parse(&bytes).unwrap();
    assert_eq!(manifest.encode().unwrap(), bytes);
    assert_eq!(&bytes[..8], b"QBQMANIF");
    assert_eq!(manifest.network, Network::Testnet);
    assert_eq!(manifest.version.to_string(), "1.2.3");
    assert_eq!(manifest.min_supported.to_string(), "1.1.0");
    assert_eq!(manifest.sequence, 7);
    assert_eq!(manifest.created, 1_800_000_000);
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
        run(&[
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
    // A bad secret: the public key, a short seed, a missing file. The key is never echoed.
    let short = dir.join("short.secret");
    std::fs::write(&short, &hex::encode(TEST_ONLY_SEED)[..200]).unwrap();
    for secret in [s(&f.public), s(&short), s(&dir.join("missing.secret"))] {
        let stderr = assert_fails(&sign(secret, &f.manifest, &out));
        assert!(!stderr.contains("5454"), "{stderr}");
        assert!(!out.exists());
    }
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
    let out = scratch("stdin").join("stdin.sig");
    let mut child = tool()
        .args([
            "sign",
            "--secret",
            "-",
            "--manifest",
            s(&f.manifest),
            "--out",
            s(&out),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // As Windows PowerShell pipes it: byte-order mark first, CRLF last.
    child
        .stdin
        .take()
        .unwrap()
        .write_all(format!("\u{feff}{}\r\n", hex::encode(TEST_ONLY_SEED)).as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    let stdout = assert_ok(&output);
    assert!(!stdout.contains("5454"), "the key must not be printed");
    assert_ok(&run(&verify_args(&f.public, &f.manifest, &out)));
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
    for at in [0, 9, 19, 21, 32, 48, bytes.len() / 2, bytes.len() - 1] {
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
    let cases: [&[&str]; 11] = [
        &[],
        &["frobnicate"],
        &["keygen"],
        &["keygen", "--out-secret", "x"],
        &["fingerprint"],
        &["sign"],
        &["verify"],
        &["sums"],
        &["manifest"],
        &["verify", "--public"],
        &["sign-coins", "a", "b"],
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
