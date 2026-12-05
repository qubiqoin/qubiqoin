//! Where the seeds and corpora live, and reading them in a fixed order.
//!
//! * `fuzz/seeds/<target>/`: inputs made from the test vectors of
//!   `docs/spec/vectors` and from the crates' own encoders (see
//!   `qbq-fuzz-seedgen`). Small, committed, the starting corpus of every
//!   libFuzzer run and the seeds the smoke harness mutates.
//! * `fuzz/corpus/<target>/`: the minimised corpus the libFuzzer runs left
//!   behind. The smoke harness replays every file of it once.

use std::path::{Path, PathBuf};

/// The `fuzz/` directory: `QBQ_FUZZ_DIR`, or the parent of this crate.
pub fn fuzz_dir() -> PathBuf {
    match std::env::var_os("QBQ_FUZZ_DIR") {
        Some(d) => PathBuf::from(d),
        None => Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from(".")),
    }
}

pub fn seed_dir(target: &str) -> PathBuf {
    fuzz_dir().join("seeds").join(target)
}

pub fn corpus_dir(target: &str) -> PathBuf {
    fuzz_dir().join("corpus").join(target)
}

/// The files of `dir`, sorted by name: `(name, bytes)`. A missing directory
/// is an empty one.
pub fn read_dir(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    names.sort();
    names
        .into_iter()
        .filter_map(|p| {
            let name = p.file_name()?.to_string_lossy().into_owned();
            let bytes = std::fs::read(&p).ok()?;
            Some((name, bytes))
        })
        .collect()
}

/// The repository root as seen from `fuzz/` (for the test vectors).
pub fn repo_dir() -> PathBuf {
    match std::env::var_os("QBQ_REPO_DIR") {
        Some(d) => PathBuf::from(d),
        None => fuzz_dir()
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from(".")),
    }
}
