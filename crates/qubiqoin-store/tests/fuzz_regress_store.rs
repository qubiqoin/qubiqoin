//! Regression test for a finding of the fuzzing of 2026-12-04
//! (`docs/audit/2026-12-04-fuzzing.md`, harness in `fuzz/`, target
//! `store_open`).
//!
//! QBQ-F-5. `Chain::open` runs the database engine behind a panic boundary,
//! so that a damaged file ends as `StoreError::ResyncRequired` and the node
//! can set the file aside and synchronize again. The engine (redb 2.6.4)
//! reads page numbers from the header of the file (the region tracker's in
//! the first 64 bytes, the tree roots' in the two commit slots after them)
//! and allocates read buffers of the sizes that follow from them: the top
//! byte of a page number is a size class
//! (`Allocators::from_bytes`, `get_page_extended`, `FileBackend::read`:
//! `vec![0; len]`). With a damaged size class the length is terabytes; the
//! allocation fails,
//! and a failed allocation is not a panic: Rust aborts the process
//! ("memory allocation of N bytes failed"). The panic boundary does not
//! catch an abort, so the node dies at every start instead of recovering.
//!
//! An abort cannot be asserted inside the process that suffers it. The
//! test below damages a database file and opens it in a child process (this
//! test binary, running the helper test `fuzz_regress_qbq_f_5_child`), and
//! requires the child to end normally whatever `Chain::open` returned.
//!
//! Run it with
//! `cargo test -p qubiqoin-store --test fuzz_regress_store -- --ignored fuzz_regress_qbq_f_5_a_damaged`.

use qubiqoin_core::Network;
use qubiqoin_store::Chain;
use std::path::Path;
use std::process::Command;

const DIR_VAR: &str = "QBQ_F_5_DIR";

/// Offsets of the geometry fields in the engine's file header (redb 2.6.4,
/// `tree_store/page_store/header.rs`): magic (9 bytes), one flag byte, two
/// bytes of padding, then five `u32`.
const PAGE_SIZE_AT: usize = 12;
const REGION_HEADER_PAGES_AT: usize = 16;
const REGION_MAX_DATA_PAGES_AT: usize = 20;
const NUM_FULL_REGIONS_AT: usize = 24;
const TRAILING_REGION_DATA_PAGES_AT: usize = 28;
/// The page number of the region tracker (eight bytes).
const REGION_TRACKER_PAGE_NUMBER_AT: usize = 32;

/// The helper: opens the database the parent test prepared. Does nothing
/// when it is not run by the parent.
#[test]
#[ignore = "helper of fuzz_regress_qbq_f_5_a_damaged_file_header_does_not_abort_the_process"]
fn fuzz_regress_qbq_f_5_child() {
    let Some(dir) = std::env::var_os(DIR_VAR) else {
        return;
    };
    match Chain::open(Path::new(&dir), Network::Devnet) {
        Ok(chain) => println!("opened at height {}", chain.tip().height()),
        Err(e) => println!("refused: {e}"),
    }
}

/// Opens the database in `dir` in a child process; `Ok(what it printed)`
/// when the child ended normally, `Err(how it died)` otherwise.
fn open_in_child(dir: &Path) -> Result<String, String> {
    let exe = std::env::current_exe().expect("test binary");
    let out = Command::new(exe)
        .args([
            "--exact",
            "fuzz_regress_qbq_f_5_child",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(DIR_VAR, dir)
        .output()
        .expect("run the child");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    if out.status.success() {
        Ok(text)
    } else {
        let line = text
            .lines()
            .find(|l| l.contains("memory allocation") || l.contains("panicked"))
            .unwrap_or("")
            .to_string();
        Err(format!("{:?}: {line}", out.status))
    }
}

/// A fresh devnet database (the genesis block only); returns its file image.
fn fresh_database(dir: &Path) -> Vec<u8> {
    drop(Chain::open(dir, Network::Devnet).expect("a new database"));
    std::fs::read(dir.join("chain.redb")).expect("the database file")
}

/// The sound file opens in the child (the mechanism of the test works).
#[test]
fn fuzz_regress_qbq_f_5_the_child_opens_a_sound_database() {
    let dir = tempfile::tempdir().unwrap();
    fresh_database(dir.path());
    let out = open_in_child(dir.path()).expect("the child ends normally");
    assert!(out.contains("opened at height 0"), "{out}");
}

#[test]
#[ignore = "QBQ-F-5: a damaged page number in the database file header aborts the process (allocation failure in the engine, not caught by the panic boundary of Chain::open)"]
fn fuzz_regress_qbq_f_5_a_damaged_file_header_does_not_abort_the_process() {
    let dir = tempfile::tempdir().unwrap();
    let image = fresh_database(dir.path());
    let file = dir.path().join("chain.redb");
    let mut died = Vec::new();
    let mut cases = 0;
    // The input the fuzzer found: one byte, the top byte of the region
    // tracker's page number (its size class), `0x00 -> 0xef`.
    let mut patches: Vec<(&str, usize, Vec<u8>)> = vec![(
        "region tracker page number, top byte (the fuzzer's input)",
        REGION_TRACKER_PAGE_NUMBER_AT + 7,
        vec![0xef],
    )];
    for (name, at) in [
        ("page size", PAGE_SIZE_AT),
        ("region header pages", REGION_HEADER_PAGES_AT),
        ("region max data pages", REGION_MAX_DATA_PAGES_AT),
        ("number of full regions", NUM_FULL_REGIONS_AT),
        ("trailing region data pages", TRAILING_REGION_DATA_PAGES_AT),
    ] {
        for value in [0x2000_0000u32, 0x7fff_ffff, 0xffff_ffff, 0x0010_0000] {
            patches.push((name, at, value.to_le_bytes().to_vec()));
        }
    }
    for (name, at, bytes) in patches {
        cases += 1;
        let mut damaged = image.clone();
        damaged[at..at + bytes.len()].copy_from_slice(&bytes);
        std::fs::write(&file, &damaged).unwrap();
        if let Err(how) = open_in_child(dir.path()) {
            died.push(format!("{name} = {bytes:02x?}: {how}"));
        }
    }
    assert!(
        died.is_empty(),
        "opening a database with a damaged header ended the process in {} of {cases} cases:\n{}",
        died.len(),
        died.join("\n")
    );
}
