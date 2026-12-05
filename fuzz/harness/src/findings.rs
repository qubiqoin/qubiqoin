//! Findings that are already reported (`docs/audit/2026-12-04-fuzzing.md`).
//!
//! A check that fails for a known finding calls [`known`]. Unless
//! `QBQ_FUZZ_STRICT=1` is set it is counted and the input goes on, so the
//! fuzzers can look for the next problem behind a known one and the smoke
//! harness stays green until the owner of the code fixes it. When a finding
//! is fixed its check no longer fires; remove its entry here then.

use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};

/// `(id, one-line description)`.
pub const KNOWN: &[(&str, &str)] = &[
    (
        "QBQ-F-1",
        "Psqt::from_bytes accepts bytes after the base transaction: non-canonical PSQT encoding",
    ),
    (
        "QBQ-F-2",
        "Psqt::from_bytes allocates for 65,535 inputs before it checks the base length",
    ),
    (
        "QBQ-F-3",
        "ChunkAssembler allocates for the announced chunk count and object length of one small chunk",
    ),
    (
        "QBQ-F-5",
        "a damaged page number in the header of the database file aborts the process in Chain::open (allocation failure)",
    ),
];

static COUNTS: Mutex<BTreeMap<&'static str, u64>> = Mutex::new(BTreeMap::new());

/// Whether known findings fail the input (`QBQ_FUZZ_STRICT=1`).
pub fn strict() -> bool {
    static STRICT: OnceLock<bool> = OnceLock::new();
    *STRICT.get_or_init(|| std::env::var("QBQ_FUZZ_STRICT").is_ok_and(|v| v == "1"))
}

/// Identifiers treated as known besides [`KNOWN`]: `QBQ_FUZZ_KNOWN`, a
/// comma-separated list (for going on with a campaign past a finding that
/// was just made, without a rebuild).
fn also_known(id: &str) -> bool {
    static EXTRA: OnceLock<Vec<String>> = OnceLock::new();
    EXTRA
        .get_or_init(|| {
            std::env::var("QBQ_FUZZ_KNOWN")
                .map(|v| v.split(',').map(|s| s.trim().to_string()).collect())
                .unwrap_or_default()
        })
        .iter()
        .any(|k| k == id)
}

/// A check failed. Panics unless `id` is a known finding and strict mode is
/// off.
pub fn known(id: &'static str, detail: impl FnOnce() -> String) {
    if strict() || !(KNOWN.iter().any(|k| k.0 == id) || also_known(id)) {
        panic!("FINDING {id}: {}", detail());
    }
    if let Ok(mut c) = COUNTS.lock() {
        *c.entry(id).or_insert(0) += 1;
    }
}

/// How often each known finding fired in this process.
pub fn counts() -> Vec<(&'static str, u64)> {
    COUNTS
        .lock()
        .map(|c| c.iter().map(|(k, v)| (*k, *v)).collect())
        .unwrap_or_default()
}
