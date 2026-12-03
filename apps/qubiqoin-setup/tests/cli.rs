//! Runs the built installer in unattended mode.
//!
//! Only cases that end before the installer changes anything are run here:
//! a developer build without payload, wrong arguments, and an uninstall of a
//! folder that is not an installation. A real install and uninstall (registry
//! entry, shortcuts, self-removal) needs a packaged build and is not part of
//! the automatic tests; the logic behind it is tested against a temporary
//! folder in `src/install.rs`.

use std::path::Path;
use std::process::{Command, Output, Stdio};

fn setup(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_qubiqoin-setup"))
        .args(args)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn s(path: &Path) -> &str {
    path.to_str().unwrap()
}

/// Every file below `dir`.
fn files(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            if e.file_type().unwrap().is_dir() {
                stack.push(e.path());
            } else {
                out.push(e.path());
            }
        }
    }
    out.sort();
    out
}

#[test]
fn a_developer_build_says_it_has_no_payload_and_exits() {
    if env!("QUBIQOIN_SETUP_HAS_PAYLOAD") == "1" {
        eprintln!("skipped: this installer was built with a payload and would really install");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("install here");
    let log = tmp.path().join("setup.log");
    let output = setup(&[
        "--silent",
        "--dir",
        s(&dir),
        "--no-shortcuts",
        "--log",
        s(&log),
    ]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let stderr = text(&output.stderr);
    assert!(stderr.contains("no payload"), "{stderr}");
    assert!(stderr.contains("developer build"), "{stderr}");
    let logged = std::fs::read_to_string(&log).unwrap();
    assert!(logged.starts_with("error "), "{logged}");
    assert!(logged.contains("no payload"), "{logged}");
    assert!(!dir.exists(), "nothing was created");
    assert_eq!(files(tmp.path()), [log]);
}

#[test]
fn wrong_arguments_exit_with_status_2_and_do_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    for args in [
        &["--frobnicate"][..],
        &["--silent", "--dir"],
        &["--silent", "--uninstall", "--launch"],
        &["--silent", "--dir", s(tmp.path()), "surprise"],
    ] {
        let output = setup(args);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        let stderr = text(&output.stderr);
        assert!(stderr.contains("qubiqoin-setup: "), "{args:?}: {stderr}");
        assert!(
            stderr.contains("--silent"),
            "the usage text is shown: {stderr}"
        );
    }
    assert!(files(tmp.path()).is_empty());
}

#[test]
fn help_prints_the_usage() {
    let output = setup(&["--help"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let stdout = text(&output.stdout);
    for flag in [
        "--silent",
        "--dir",
        "--no-shortcuts",
        "--launch",
        "--uninstall",
    ] {
        assert!(stdout.contains(flag), "{flag}: {stdout}");
    }
    assert!(stdout.contains("never removed"), "{stdout}");
}

#[test]
fn uninstalling_a_folder_that_is_not_an_installation_removes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("documents");
    std::fs::create_dir_all(dir.join("lib")).unwrap();
    std::fs::write(dir.join("thesis.docx"), b"mine").unwrap();
    std::fs::write(dir.join("qubiqoind.exe"), b"mine too").unwrap();
    std::fs::write(dir.join("lib").join("a.dll"), b"mine as well").unwrap();
    let before = files(&dir);
    let log = tmp.path().join("setup.log");
    let output = setup(&[
        "--silent",
        "--uninstall",
        "--dir",
        s(&dir),
        "--log",
        s(&log),
    ]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let stderr = text(&output.stderr);
    assert!(stderr.contains("nothing was removed"), "{stderr}");
    assert_eq!(files(&dir), before);
    assert_eq!(std::fs::read(dir.join("thesis.docx")).unwrap(), b"mine");
    assert!(
        std::fs::read_to_string(&log)
            .unwrap()
            .contains("nothing was removed")
    );
}
