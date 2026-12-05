//! `qubiqoin-store`: opening a chain database whose file bytes were changed
//! (a damaged disk, a file from someone else).
//!
//! A database of the devnet fixture chain is made once and its file image
//! kept in memory. Every input is a list of edits to that image: bursts of
//! changed bytes, zeroed or swapped pages, a cut, appended bytes. The
//! edited image is written to a file and opened. The property: an error,
//! or a consistent chain (a whole committed state of this chain); never a
//! panic outside the store's own panic boundary, never a mixture.

use super::common::Gen;
use super::core_block::{FIXTURE_BLOCKS, fixture_miner};
use crate::{panics, prop};
use qubiqoin_core::testutil::MemChain;
use qubiqoin_core::{Hash32, Network};
use qubiqoin_store::{Chain, Durability, Outcome, StoreError, StoreOptions};
use std::path::PathBuf;
use std::sync::OnceLock;

const DB_FILE: &str = "chain.redb";
/// A time after every fixture block.
const NOW: u64 = u64::MAX / 4;

struct Fixture {
    /// The file image of the sound database.
    image: Vec<u8>,
    /// The state digest after each block: `digests[h]` is the state with
    /// the tip at height `h`.
    digests: Vec<Hash32>,
    work_dir: PathBuf,
}

fn options(verify_engine: bool) -> StoreOptions {
    StoreOptions {
        durability: Durability::Eventual,
        verify_engine,
        ..StoreOptions::default()
    }
}

fn scratch() -> PathBuf {
    // Memory-backed where there is one: an input writes the whole file.
    let base = std::path::Path::new("/dev/shm");
    let root = if base.is_dir() {
        base.to_path_buf()
    } else {
        std::env::temp_dir()
    };
    root.join(format!("qbq-fuzz-store-{}", std::process::id()))
}

fn fixture() -> &'static Fixture {
    static F: OnceLock<Fixture> = OnceLock::new();
    F.get_or_init(|| {
        let root = scratch();
        let _ = std::fs::remove_dir_all(&root);
        let base = root.join("base");
        std::fs::create_dir_all(&base).expect("scratch directory");
        let mut digests = Vec::new();
        {
            let chain =
                Chain::open_with(&base, Network::Devnet, options(false)).expect("new database");
            digests.push(chain.state_digest().expect("digest"));
            let mut mem = MemChain::new(Network::Devnet);
            for _ in 0..FIXTURE_BLOCKS {
                let block = mem.extend(fixture_miner(), vec![]);
                let outcome = chain.process_block(&block, NOW).expect("fixture block");
                assert_eq!(outcome, Outcome::Connected { reorg_depth: 0 });
                digests.push(chain.state_digest().expect("digest"));
            }
        }
        let image = std::fs::read(base.join(DB_FILE)).expect("database file");
        let work_dir = root.join("work");
        std::fs::create_dir_all(&work_dir).expect("scratch directory");
        Fixture {
            image,
            digests,
            work_dir,
        }
    })
}

/// Applies the edits the input describes to a copy of the image.
fn edited(image: &[u8], g: &mut Gen) -> Vec<u8> {
    let mut bytes = image.to_vec();
    let edits = g.range(1, 4);
    for _ in 0..edits {
        if bytes.is_empty() {
            break;
        }
        // Half of the edits in the first pages, where the engine keeps its
        // own header.
        let span = if g.bool() {
            bytes.len().min(8192)
        } else {
            bytes.len()
        };
        let at = (g.u32() as usize) % span;
        match g.range(0, 7) {
            0 => {
                let n = 1 + g.range(0, 63);
                let x = g.u8() | 1;
                for b in bytes.iter_mut().skip(at).take(n) {
                    *b ^= x;
                }
            }
            1 => {
                let bit = 1u8 << (g.u8() % 8);
                if let Some(b) = bytes.get_mut(at) {
                    *b ^= bit;
                }
            }
            2 => {
                let page = at / 4096 * 4096;
                for b in bytes.iter_mut().skip(page).take(4096) {
                    *b = 0;
                }
            }
            3 => {
                let other = (g.u32() as usize) % bytes.len() / 4096 * 4096;
                let page = at / 4096 * 4096;
                if page != other && page + 4096 <= bytes.len() && other + 4096 <= bytes.len() {
                    for i in 0..4096 {
                        bytes.swap(page + i, other + i);
                    }
                }
            }
            4 => bytes.truncate(at),
            5 => {
                let patch = g.bytes(64);
                for (b, p) in bytes.iter_mut().skip(at).zip(&patch) {
                    *b = *p;
                }
            }
            6 => {
                let extra = g.bytes(64);
                bytes.extend_from_slice(&extra);
            }
            _ => {
                // An integer field at the extreme.
                let v = if g.bool() { u64::MAX } else { 0 };
                for (b, p) in bytes.iter_mut().skip(at / 8 * 8).zip(v.to_le_bytes()) {
                    *b = p;
                }
            }
        }
    }
    bytes
}

/// The engine's file header (redb 2.6.4, `header.rs`): 64 bytes of
/// geometry, among them the page number of the region tracker, and two
/// commit slots of 128 bytes with the page numbers of the tree roots.
const ENGINE_HEADER: std::ops::Range<usize> = 0..320;

fn check_open(fx: &Fixture, damaged: &[u8], verify_engine: bool) {
    // QBQ-F-5: the engine sizes read buffers from page numbers in its
    // header (the region tracker's, the tree roots' in the commit slots);
    // the top byte of a page number is a size class. A damaged one is an
    // allocation of terabytes, and a failed allocation aborts the process,
    // behind the store's panic boundary or not. libFuzzer found it at two
    // call sites (`Allocators::from_bytes`, `get_page_extended`). A file
    // with a changed engine header is therefore not opened here while the
    // finding is open (an abort would end the fuzzer or the smoke harness
    // with it); it is counted. Remove this when QBQ-F-5 is fixed.
    if damaged.get(ENGINE_HEADER) != fx.image.get(ENGINE_HEADER) {
        crate::findings::known("QBQ-F-5", || {
            "the engine header of the database file (its first 320 bytes) was changed: opening the file can abort the process".to_string()
        });
        return;
    }
    let path = fx.work_dir.join(DB_FILE);
    std::fs::write(&path, damaged).expect("write the database file");
    // The store's own panic boundary is around the whole open.
    let (opened, caught) =
        panics::guarded(|| Chain::open_with(&fx.work_dir, Network::Devnet, options(verify_engine)));
    let chain = match opened {
        Ok(chain) => {
            prop!(
                caught.is_none(),
                "the database opened although the engine panicked while opening it: {caught:?}"
            );
            chain
        }
        Err(e) => {
            prop!(
                matches!(
                    e,
                    StoreError::ResyncRequired(_)
                        | StoreError::Db(_)
                        | StoreError::Corrupt { .. }
                        | StoreError::Read(_)
                ),
                "a damaged database was refused with an unexpected error: {e}"
            );
            if caught.is_some() {
                prop!(
                    matches!(e, StoreError::ResyncRequired(_)),
                    "a panic of the engine did not end as ResyncRequired: {e}"
                );
            }
            return;
        }
    };
    // What opened is one committed state of this chain, whole.
    let height = chain.tip().height() as usize;
    let Some(expected) = fx.digests.get(height) else {
        panic!(
            "PROPERTY VIOLATED: a damaged database opened with a tip at height {height}, above the chain it held"
        );
    };
    // Reading a damaged page later is an error, never a panic and never
    // another state.
    match chain.state_digest() {
        Ok(digest) => {
            prop!(
                digest == *expected,
                "a damaged database opened to a state that is no committed state of its chain (tip height {height}, engine check {verify_engine})"
            );
            match chain.verify_supply() {
                Ok(_) => {}
                Err(e) => prop!(
                    !verify_engine,
                    "the opened database fails the supply check after the engine check passed: {e}"
                ),
            }
            match chain.verify_integrity(0, u64::MAX) {
                Ok(issues) => prop!(
                    issues.is_empty() || !verify_engine,
                    "the opened database has {} damaged records after the engine check passed",
                    issues.len()
                ),
                Err(e) => prop!(
                    !verify_engine,
                    "verify_integrity failed after the engine check passed: {e}"
                ),
            }
        }
        Err(e) => {
            prop!(
                !verify_engine,
                "the state of a database the engine verified could not be read: {e}"
            );
        }
    }
    drop(chain);
}

/// The sound file image and the image after the edits of `data`, for
/// looking at what an input does (`qbq-fuzz-seedgen --store-damage`).
pub fn images_for(data: &[u8]) -> (Vec<u8>, Vec<u8>, bool) {
    let fx = fixture();
    let mut g = Gen::new(data);
    let verify_engine = g.bool();
    let damaged = edited(&fx.image, &mut g);
    (fx.image.clone(), damaged, verify_engine)
}

/// Opens the fixture database after the edits the input describes.
pub fn store_open(data: &[u8]) {
    let fx = fixture();
    let mut g = Gen::new(data);
    let verify_engine = g.bool();
    let damaged = edited(&fx.image, &mut g);
    check_open(fx, &damaged, verify_engine);
    // The sound image always opens to the full chain (the scratch file is
    // rewritten for every input, so nothing of the damage is left).
    if data.first().is_some_and(|b| b % 16 == 0) {
        std::fs::write(fx.work_dir.join(DB_FILE), &fx.image).expect("write the database file");
        match Chain::open_with(&fx.work_dir, Network::Devnet, options(true)) {
            Ok(chain) => {
                prop!(
                    chain.tip().height() as usize + 1 == fx.digests.len()
                        && chain.state_digest().ok().as_ref() == fx.digests.last(),
                    "the sound database does not open to its chain"
                );
            }
            Err(e) => panic!("PROPERTY VIOLATED: the sound database does not open: {e}"),
        }
    }
}
