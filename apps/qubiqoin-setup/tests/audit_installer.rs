//! Supply-chain audit of 2026-12-04 (`docs/audit/2026-12-04-supply-chain.md`):
//! the Windows installer.
//!
//! ```text
//! cargo test --release -p qubiqoin-setup --test audit_installer audit_ -- --include-ignored
//! ```
//!
//! The installer is a program without a library, so its install and extract
//! modules are compiled into this test as they are (`#[path]`), and run
//! against the temporary-folder `FakeSystem` those modules provide for their
//! own tests. Nothing here touches the registry, the Desktop, the Start Menu
//! or any folder outside a temporary directory. The filter `audit_` selects
//! the tests of this file; without it the unit tests of the two modules run
//! here a second time.
//!
//! Tests named `audit_holds_*` confirm a property and are enabled. Tests
//! marked `#[ignore = "QBQ-S-n: ..."]` demonstrate a finding of the report:
//! they fail today and pass once the finding is fixed.
//!
//! Resolution: QBQ-S-8 and QBQ-S-13 are fixed and both tests are enabled.
//! Nothing else in this file was changed.
#![allow(dead_code, unused_imports)]

#[path = "../src/extract.rs"]
mod extract;
#[path = "../src/install.rs"]
mod install;

use extract::testzip::payload;
use install::testing::FakeSystem;
use install::{FILE_LIST, Options, Progress, System, WALLET_EXE};
use std::path::Path;
use std::sync::Arc;

fn options(dir: &Path) -> Options {
    Options {
        dir: dir.to_path_buf(),
        desktop: false,
        start_menu: false,
    }
}

fn progress() -> Arc<Progress> {
    Arc::new(Progress::default())
}

/// A directory junction (Windows) or symbolic link (elsewhere) `link -> target`.
fn link_dir(link: &Path, target: &Path) {
    #[cfg(windows)]
    {
        let cmd = std::path::PathBuf::from(
            std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()),
        )
        .join("System32\\cmd.exe");
        let made = std::process::Command::new(cmd)
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
}

/// Names a payload must never be able to use on Windows, beyond the ones the
/// module's own tests list: alternate data streams, devices with an
/// extension, trailing dots and spaces, wildcard and shell characters.
#[test]
fn audit_holds_hostile_payload_names_are_refused() {
    for name in [
        "qubiqoin-wallet.exe::$DATA",
        "qubiqoin-wallet.exe:evil",
        "lib/COM1.dll",
        "lib/nul.txt",
        "lib/CONIN$",
        "lib/a.dll.",
        "lib/a.dll ",
        " lib/a.dll",
        "lib//a.dll",
        "lib/./a.dll",
        "lib/../a.dll",
        "..",
        "/lib/a.dll",
        "\\\\server\\share\\a.dll",
        "C:a.dll",
        "lib/a?.dll",
        "lib/a*.dll",
        "lib/a|b.dll",
        "lib/a\"b.dll",
        "lib/a<b>.dll",
        "lib/\u{202e}lld.exe",
        "lib/a\tb.dll",
    ] {
        assert!(
            extract::safe_relative_path(name.as_bytes()).is_err(),
            "{name:?} was accepted"
        );
    }
    assert!(extract::safe_relative_path(b"lib/a.dll").is_ok());
    assert!(extract::safe_relative_path(&[b'a'; 201]).is_err());
}

/// QBQ-S-8. An upgrade replaces the installed files one after the other. When
/// it stops in the middle (here: the second file cannot be written; in the
/// field: power loss, a full disk, a file held by another program), the files
/// before that point are already the new version and the rest are the old
/// one. Nothing rolls back and nothing marks the installation as incomplete.
#[test]
fn audit_a_failed_upgrade_leaves_the_previous_version_intact() {
    let tmp = tempfile::tempdir().unwrap();
    let sys = FakeSystem::new(tmp.path());
    let dir = tmp.path().join("app");
    let v1 = payload(&[(WALLET_EXE, b"wallet v1"), ("qubiqoind.exe", b"node v1")]);
    install::install(&options(&dir), &v1, b"", &sys, &progress()).unwrap();

    // The temporary name of the second file is occupied by something that
    // cannot be removed as a file, so writing the new node fails.
    std::fs::create_dir(dir.join("qubiqoind.new")).unwrap();
    std::fs::write(dir.join("qubiqoind.new").join("in-the-way"), b"x").unwrap();
    let v2 = payload(&[(WALLET_EXE, b"wallet v2"), ("qubiqoind.exe", b"node v2")]);
    let result = install::install(&options(&dir), &v2, b"", &sys, &progress());
    assert!(result.is_err(), "the upgrade must have failed");

    let wallet = std::fs::read(dir.join(WALLET_EXE)).unwrap();
    let node = std::fs::read(dir.join("qubiqoind.exe")).unwrap();
    assert_eq!(
        (wallet.as_slice(), node.as_slice()),
        (&b"wallet v1"[..], &b"node v1"[..]),
        "after a failed upgrade the folder holds {:?} next to {:?}",
        String::from_utf8_lossy(&wallet),
        String::from_utf8_lossy(&node)
    );
}

/// QBQ-S-13. Installing refuses to write through a link or junction inside
/// the install folder (`extract::destination`). Uninstalling has no such
/// check: it deletes every listed path as it is, so a folder of the
/// installation that has been replaced by a junction leads the uninstaller
/// out of the install folder, here into the wallet data folder that "is never
/// touched". The list of installed files is a text file in the install
/// folder; this test adds one line to it, as anything that can write there
/// could.
#[test]
fn audit_uninstall_does_not_delete_through_a_junction() {
    let tmp = tempfile::tempdir().unwrap();
    let sys = FakeSystem::new(tmp.path());
    let wallets = sys.data_dir().unwrap().join("wallets");
    std::fs::create_dir_all(&wallets).unwrap();
    std::fs::write(wallets.join("main.wallet"), b"keys").unwrap();

    let dir = tmp.path().join("app");
    let zip = payload(&[(WALLET_EXE, b"wallet"), ("lib/a.dll", b"dll")]);
    install::install(&options(&dir), &zip, b"", &sys, &progress()).unwrap();

    // `lib` becomes a junction into the data folder, and the list gains a line.
    std::fs::remove_dir_all(dir.join("lib")).unwrap();
    link_dir(&dir.join("lib"), &wallets);
    let mut list = std::fs::read_to_string(dir.join(FILE_LIST)).unwrap();
    list.push_str("lib/main.wallet\n");
    std::fs::write(dir.join(FILE_LIST), list).unwrap();

    // Installing again into this folder is refused because of the junction...
    let reinstall = install::install(&options(&dir), &zip, b"", &sys, &progress());
    assert!(reinstall.is_err(), "install refuses the junction");
    assert!(wallets.join("main.wallet").exists());

    // ...uninstalling is not, and follows it.
    let _ = install::uninstall(&dir, &zip, &sys, &progress());
    assert!(
        wallets.join("main.wallet").exists(),
        "the uninstaller deleted {} through the junction {}",
        wallets.join("main.wallet").display(),
        dir.join("lib").display()
    );
}
