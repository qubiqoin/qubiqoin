//! Independent audit of `qubiqoin-wallet-cli`, 2026-12-04
//! (`docs/audit/2026-12-04-wallet-stack.md`).
//!
//! The real binary, without a node (`--offline`).
//!
//! Tests marked `#[ignore = "QBQ-W-n: ..."]` demonstrate a defect: they FAIL
//! on the audited commit and are written to PASS once the defect is fixed.
//! Run them with `-- --ignored`. The other tests confirm a property that was
//! checked and found to hold.
//!
//! Passwords are obviously fake. The phrase a test wallet gets is random,
//! is never printed by these tests and is deleted with the test directory.

use qubiqoin_client::private_file::is_private;
use qubiqoin_core::Network;
use qubiqoin_core::tx::{OutPoint, TX_VERSION, Transaction, TxOut};
use qubiqoin_crypto::kdf::Argon2Params;
use qubiqoin_wallet_core::keys::RecoveryPhrase;
use qubiqoin_wallet_core::psqt::{Psqt, PsqtInput, PsqtOutput};
use qubiqoin_wallet_core::wallet::{Wallet, WalletOptions};
use std::path::Path;
use std::process::{Command, Output, Stdio};

/// TEST password. Not a secret.
const PW: &str = "TEST-audit-cli-password-not-a-secret";

fn cli(wallet: &Path, password: Option<&str>, args: &[&str]) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_qubiqoin-wallet-cli"));
    cmd.args(["--network", "devnet", "--offline", "--wallet"])
        .arg(wallet)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env_remove("QUBIQOIN_WALLET_PASSWORD")
        .env_remove("QUBIQOIN_WALLET")
        .env_remove("QUBIQOIN_NETWORK");
    if let Some(p) = password {
        cmd.env("QUBIQOIN_WALLET_PASSWORD", p);
    }
    cmd.output().expect("the command line wallet runs")
}

fn text(o: &Output) -> String {
    format!(
        "{}\n{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

/// A well-formed PSQT that spends nothing real.
fn any_psqt() -> Psqt {
    Psqt::create(
        Network::Devnet.params().domain(),
        Transaction {
            version: TX_VERSION,
            inputs: vec![OutPoint {
                txid: [1; 32],
                index: 0,
            }],
            outputs: vec![TxOut::Pay {
                value: 1_000_000,
                commitment: [2; 32],
            }],
            witnesses: Vec::new(),
        },
        vec![PsqtInput::new(
            TxOut::Pay {
                value: 2_000_000,
                commitment: [3; 32],
            },
            1,
            false,
            Vec::new(),
            0,
        )],
        vec![PsqtOutput::default()],
    )
    .expect("a PSQT")
}

// ---------------------------------------------------------------------------
// QBQ-W-11
// ---------------------------------------------------------------------------

/// `write_text` (commands.rs) is `std::fs::write`: every `--out` of the
/// PSQT, name and message commands replaces whatever file it names, without
/// a question, the wallet file included. `new`, `restore` and `backup`
/// refuse to write over a file; these do not.
#[test]
fn an_output_file_option_does_not_destroy_the_wallet_file() {
    let dir = tempfile::tempdir().unwrap();
    let wallet = dir.path().join("wallet.qbq");
    let mut w = Wallet::create(
        Network::Devnet,
        &RecoveryPhrase::from_entropy(&[0xB1; 48]),
        "",
        WalletOptions {
            account: 0,
            birthday: 0,
            gap_limit: 1,
        },
    )
    .unwrap();
    w.save_as(&wallet, PW, Argon2Params::TEST).unwrap();
    drop(w);
    let input = dir.path().join("in.psqt");
    std::fs::write(&input, any_psqt().to_base64()).unwrap();
    // A slip of the hand: the output file is the wallet file.
    let out = cli(
        &wallet,
        None,
        &[
            "psqt",
            "combine",
            &input.to_string_lossy(),
            "--out",
            &wallet.to_string_lossy(),
        ],
    );
    let opened = Wallet::open(&wallet, PW, None);
    assert!(
        opened.is_ok(),
        "`psqt combine --out <the wallet file>` ended with exit code {:?} and the wallet file no longer opens: {:?}",
        out.status.code(),
        opened.err()
    );
}

// ---------------------------------------------------------------------------
// QBQ-W-10
// ---------------------------------------------------------------------------

/// On Windows `open_private` (wallet-core `file.rs`) creates the wallet
/// file with the access control list it inherits from its directory. The
/// phrase file and the daemon's cookie are restricted to their owner with
/// `icacls` (`private_file.rs`); the wallet file, the daemon's
/// `wallet-state.qbq` and `ledger.json` are not.
///
/// The directory here grants read access to the built-in group Users, as a
/// directory made outside the user profile (`C:\qubiqoin`, a data drive)
/// does by default.
#[cfg(windows)]
#[test]
fn the_wallet_file_is_readable_by_its_owner_only() {
    let dir = tempfile::tempdir().unwrap();
    let shared = dir.path().join("shared");
    std::fs::create_dir(&shared).unwrap();
    let granted = Command::new("icacls")
        .arg(&shared)
        .args(["/grant", "*S-1-5-32-545:(OI)(CI)(RX)"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .expect("icacls");
    assert!(granted.success(), "the test directory could not be shared");
    let wallet = shared.join("wallet.qbq");
    let phrase = shared.join("phrase.txt");
    let out = cli(
        &wallet,
        Some(PW),
        &["new", "--phrase-out", &phrase.to_string_lossy()],
    );
    assert!(out.status.success(), "new: {}", text(&out));
    assert!(is_private(&phrase), "the phrase file is restricted");
    let acl = Command::new("icacls")
        .arg(&wallet)
        .stdin(Stdio::null())
        .output()
        .expect("icacls");
    assert!(
        is_private(&wallet),
        "the wallet file carries inherited entries for other accounts:\n{}",
        String::from_utf8_lossy(&acl.stdout)
    );
}

/// The same property on Unix: mode 0600 for the wallet file. (Not run by
/// the audit, which was made on Windows.)
#[cfg(unix)]
#[test]
fn the_wallet_file_is_readable_by_its_owner_only() {
    let dir = tempfile::tempdir().unwrap();
    let wallet = dir.path().join("wallet.qbq");
    let phrase = dir.path().join("phrase.txt");
    let out = cli(
        &wallet,
        Some(PW),
        &["new", "--phrase-out", &phrase.to_string_lossy()],
    );
    assert!(out.status.success(), "new: {}", text(&out));
    assert!(is_private(&phrase));
    assert!(is_private(&wallet));
}

// ---------------------------------------------------------------------------
// Properties checked and found to hold.
// ---------------------------------------------------------------------------

/// The phrase leaves `new` only into the file asked for, which only its
/// owner can read; no output of any command contains a word of it or the
/// password; failures end with exit code 1 (2 for a malformed command
/// line); the password is not an argument.
#[test]
fn secrets_stay_out_of_output_arguments_and_errors() {
    let dir = tempfile::tempdir().unwrap();
    let wallet = dir.path().join("wallet.qbq");
    let phrase_file = dir.path().join("phrase.txt");

    // Without a terminal and without a file for the phrase: nothing is made.
    let out = cli(&wallet, Some(PW), &["new"]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    assert!(!wallet.exists() && !phrase_file.exists());
    // Without a password source: nothing is made.
    let out = cli(
        &wallet,
        None,
        &["new", "--phrase-out", &phrase_file.to_string_lossy()],
    );
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    assert!(!wallet.exists() && !phrase_file.exists());
    // The password is not an option of the command line.
    for flag in ["--password", "--passphrase", "--phrase"] {
        let out = cli(&wallet, None, &["new", flag, "x"]);
        assert_eq!(out.status.code(), Some(2), "{flag}: {}", text(&out));
    }

    let out = cli(
        &wallet,
        Some(PW),
        &[
            "--json",
            "new",
            "--phrase-out",
            &phrase_file.to_string_lossy(),
        ],
    );
    assert!(out.status.success(), "new: {}", text(&out));
    assert!(wallet.is_file() && phrase_file.is_file());
    assert!(is_private(&phrase_file));
    let phrase_text = std::fs::read_to_string(&phrase_file).unwrap();
    let phrase = RecoveryPhrase::parse(&phrase_text).expect("the phrase file holds the phrase");
    let tokens: Vec<String> = phrase.tokens().iter().map(|t| t.to_string()).collect();
    assert_eq!(tokens.len(), 24);
    let leaked = |shown: &str| {
        let lower = shown.to_lowercase();
        tokens.iter().any(|t| lower.contains(t.as_str()))
            || lower.contains(&hex::encode(&phrase.entropy()[..8]))
            || shown.contains(PW)
    };
    assert!(!leaked(&text(&out)), "new printed a secret");
    // Neither file is written over.
    let again = cli(
        &wallet,
        Some(PW),
        &["new", "--phrase-out", &phrase_file.to_string_lossy()],
    );
    assert_eq!(again.status.code(), Some(1));
    assert_eq!(std::fs::read_to_string(&phrase_file).unwrap(), phrase_text);

    // Commands that open the wallet: right password, wrong password.
    let mut outputs = vec![
        cli(&wallet, Some(PW), &["--json", "address"]),
        cli(&wallet, Some(PW), &["--json", "info"]),
        cli(&wallet, Some(PW), &["--json", "mining-address"]),
        cli(&wallet, Some(PW), &["--json", "descriptor", "key"]),
    ];
    for o in &outputs {
        assert!(o.status.success(), "{}", text(o));
    }
    let wrong = cli(&wallet, Some("TEST-wrong-password"), &["address"]);
    assert_eq!(wrong.status.code(), Some(1));
    assert!(!text(&wrong).contains("TEST-wrong-password"));
    outputs.push(wrong);
    // A backup: to a new file only.
    let backup = dir.path().join("backup.qbq");
    let b = cli(&wallet, Some(PW), &["backup", &backup.to_string_lossy()]);
    assert!(b.status.success(), "{}", text(&b));
    let b2 = cli(&wallet, Some(PW), &["backup", &backup.to_string_lossy()]);
    assert_eq!(b2.status.code(), Some(1));
    outputs.push(b);
    outputs.push(b2);
    // A restore from a phrase file with one wrong number: the error names
    // a position or the checksum and repeats nothing of the phrase.
    let damaged = dir.path().join("damaged.txt");
    let mut wrong_tokens = tokens.clone();
    let last = wrong_tokens[5].pop().unwrap_or('0');
    wrong_tokens[5].push(if last == '0' { '1' } else { '0' });
    std::fs::write(&damaged, wrong_tokens.join(" ")).unwrap();
    let restored = dir.path().join("restored.qbq");
    let r = cli(
        &restored,
        Some(PW),
        &["restore", "--phrase-file", &damaged.to_string_lossy()],
    );
    assert_eq!(r.status.code(), Some(1));
    assert!(!restored.exists());
    outputs.push(r);
    // The right phrase restores the same wallet.
    let r = cli(
        &restored,
        Some(PW),
        &[
            "--json",
            "restore",
            "--phrase-file",
            &phrase_file.to_string_lossy(),
        ],
    );
    assert!(r.status.success(), "{}", text(&r));
    let id = |o: &Output| {
        serde_json::from_slice::<serde_json::Value>(&o.stdout)
            .ok()
            .and_then(|v| v["wallet_id"].as_str().map(str::to_string))
    };
    assert!(id(&r).is_some() && id(&r) == id(&out));
    outputs.push(r);
    for o in &outputs {
        assert!(!leaked(&text(o)), "a command printed a secret");
    }
}
