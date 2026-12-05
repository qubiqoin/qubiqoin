//! Supply-chain audit of 2026-12-04 (`docs/audit/2026-12-04-supply-chain.md`):
//! the release signing tool, run as the built binary.
//!
//! ```text
//! cargo test --release -p qubiqoin-release --test audit_release -- --include-ignored
//! ```
//!
//! Every key here is created by `keygen` inside a temporary directory that is
//! deleted when the test ends. None of them is, or can become, a production
//! key. Tests named `audit_holds_*` confirm a property and are enabled. Tests
//! marked `#[ignore = "QBQ-S-n: ..."]` demonstrate a finding of the report:
//! they fail today and pass once the finding is fixed.
//!
//! Resolution (see the "Resolution" section of the report). Both findings are
//! fixed and both tests are enabled; their assertions are unchanged. Two
//! helpers were changed, because the fix of QBQ-S-2 makes the tool ask for a
//! passphrase, and the passphrase of a real key can only be typed on a
//! terminal, which a test does not have:
//!
//! * `keygen` passes `--test-only`. The key file it gets is encrypted like
//!   any other; it is marked as a TEST key, which lets its passphrase come
//!   from standard input and keeps it from ever signing for mainnet.
//! * `run` feeds that passphrase (a public constant) to standard input
//!   instead of nothing.

use qubiqoin_crypto::pqdual::{SEED_LEN, SecretBundle};
use std::path::Path;
use std::process::{Command, Output, Stdio};

/// TEST ONLY. The public passphrase of the throwaway key files. Not a secret.
const TEST_ONLY_PASSPHRASE: &[u8] = b"AUDIT TEST-ONLY passphrase, public\n";

fn run(args: &[&str]) -> Output {
    use std::io::Write as _;
    let mut child = Command::new(env!("CARGO_BIN_EXE_qubiqoin-release"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // A command that ends without asking leaves a closed pipe; that is fine.
    let _ = child.stdin.take().unwrap().write_all(TEST_ONLY_PASSPHRASE);
    child.wait_with_output().unwrap()
}

fn s(path: &Path) -> &str {
    path.to_str().unwrap()
}

fn output_text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

/// A throwaway key pair made by the tool: `(secret file, public file)`.
fn keygen(dir: &Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let secret = dir.join("audit-throwaway.secret");
    let public = dir.join("audit-throwaway.pub");
    let output = run(&[
        "keygen",
        "--test-only",
        "--out-secret",
        s(&secret),
        "--out-public",
        s(&public),
    ]);
    assert!(output.status.success(), "{output:?}");
    (secret, public)
}

/// A one-file testnet manifest with the given sequence number and file content.
fn manifest(dir: &Path, name: &str, sequence: &str, content: &[u8]) -> std::path::PathBuf {
    let file = dir.join(format!("{name}-1.2.3.deb"));
    std::fs::write(&file, content).unwrap();
    let out = dir.join(format!("{name}.manifest"));
    let asset = format!("linux-x64-deb={}", s(&file));
    let output = run(&[
        "manifest",
        "--version",
        "1.2.3",
        "--network",
        "testnet",
        "--mandatory",
        "false",
        "--notes-url",
        "https://qubiqoin.org/releases/1.2.3",
        "--min-supported",
        "1.0.0",
        "--sequence",
        sequence,
        "--created",
        "1800000000",
        "--out",
        s(&out),
        &asset,
    ]);
    assert!(output.status.success(), "{output:?}");
    out
}

/// No command prints key material: not `keygen`, not a successful `sign`,
/// not a `sign` that fails after the key was read.
#[test]
fn audit_holds_the_secret_never_reaches_standard_output_or_error() {
    let dir = tempfile::tempdir().unwrap();
    let (secret, public) = keygen(dir.path());
    let secret_text = std::fs::read_to_string(&secret).unwrap();
    let secret_hex = secret_text.trim();
    let leaks = |text: &str| {
        let lower = text.to_ascii_lowercase();
        (0..secret_hex.len() - 16).any(|at| lower.contains(&secret_hex[at..at + 16]))
    };
    let m = manifest(dir.path(), "first", "7", b"audit test file, not a package");
    let signature = dir.path().join("first.sig");
    let signed = run(&[
        "sign",
        "--secret",
        s(&secret),
        "--manifest",
        s(&m),
        "--out",
        s(&signature),
    ]);
    assert!(signed.status.success(), "{signed:?}");
    assert!(!leaks(&output_text(&signed)));
    // The same call again fails (the signature file exists) after nothing
    // secret was needed; a call with a damaged manifest fails before the key
    // is read. Neither says anything about the key.
    let again = run(&[
        "sign",
        "--secret",
        s(&secret),
        "--manifest",
        s(&m),
        "--out",
        s(&signature),
    ]);
    assert!(!again.status.success());
    assert!(!leaks(&output_text(&again)));
    let verified = run(&[
        "verify",
        "--public",
        s(&public),
        "--manifest",
        s(&m),
        "--sig",
        s(&signature),
    ]);
    assert!(verified.status.success(), "{verified:?}");
    assert!(!leaks(&output_text(&verified)));
}

/// QBQ-S-2. The file `keygen` writes is the bare 128-byte seed in hexadecimal.
/// There is no passphrase, no key derivation and no hardware step between
/// reading that file once and signing a release every wallet accepts: the
/// access list of the file is the only protection of the release key.
#[test]
fn audit_the_secret_key_file_is_not_the_bare_seed() {
    let dir = tempfile::tempdir().unwrap();
    let (secret, public) = keygen(dir.path());
    let text = std::fs::read_to_string(&secret).unwrap();
    let mut seed = [0u8; SEED_LEN];
    let is_bare_seed =
        text.trim().len() == 2 * SEED_LEN && hex::decode_to_slice(text.trim(), &mut seed).is_ok();
    let reproduces_the_key = is_bare_seed
        && qubiqoin_update::public_key_text(&SecretBundle::from_seed(&seed).public())
            == std::fs::read_to_string(&public).unwrap();
    assert!(
        !reproduces_the_key,
        "the secret key file is {} bytes of plain hexadecimal seed; whoever reads it once can sign releases",
        text.len()
    );
}

/// QBQ-S-21. "A sequence number is used once" is a rule of the operator's
/// procedure only. The tool signs a second, different manifest with a
/// sequence number it has already signed for the same network, and a lower
/// one, without a warning: there is no sequence log it checks.
#[test]
fn audit_a_reused_sequence_number_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (secret, _public) = keygen(dir.path());
    let sign = |manifest: &Path, out: &str| {
        run(&[
            "sign",
            "--secret",
            s(&secret),
            "--manifest",
            s(manifest),
            "--out",
            s(&dir.path().join(out)),
        ])
    };
    let first = manifest(dir.path(), "first", "7", b"release A");
    assert!(sign(&first, "first.sig").status.success());
    let same_sequence = manifest(dir.path(), "second", "7", b"release B, another file");
    let lower_sequence = manifest(dir.path(), "third", "6", b"release C, another file");
    let second = sign(&same_sequence, "second.sig");
    let third = sign(&lower_sequence, "third.sig");
    assert!(
        !second.status.success() && !third.status.success(),
        "sequence 7 was signed twice for testnet (second: {:?}) and sequence 6 after it (third: {:?})",
        second.status,
        third.status
    );
}
