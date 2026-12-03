//! Build script: captures facts about the toolchain and the manifest so the
//! benchmark can record them next to its measurements instead of having them
//! typed in by hand.

use std::env;
use std::fs;
use std::path::Path;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=Cargo.lock");
    println!("cargo:rerun-if-env-changed=RUSTC");

    let rustc = env::var("RUSTC").unwrap_or_else(|_| "rustc".to_string());
    let rustc_version = match Command::new(&rustc).arg("-V").output() {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout).trim().to_string(),
        Ok(out) => format!("unavailable (`rustc -V` ended with {})", out.status),
        Err(err) => format!("unavailable (`rustc -V` could not be run: {err})"),
    };
    emit("PQ_BENCH_RUSTC_VERSION", &rustc_version);

    emit("PQ_BENCH_TARGET", &env_or_unknown("TARGET"));
    emit("PQ_BENCH_PROFILE", &env_or_unknown("PROFILE"));
    emit("PQ_BENCH_OPT_LEVEL", &env_or_unknown("OPT_LEVEL"));
    emit(
        "PQ_BENCH_TARGET_FEATURES",
        &env_or_unknown("CARGO_CFG_TARGET_FEATURE"),
    );
    // Cargo separates the individual flags with the ASCII unit separator.
    let rustflags = env::var("CARGO_ENCODED_RUSTFLAGS")
        .unwrap_or_default()
        .replace('\u{1f}', " ");
    emit("PQ_BENCH_RUSTFLAGS", &rustflags);

    let manifest_dir = env_or_unknown("CARGO_MANIFEST_DIR");
    let manifest_dir = Path::new(&manifest_dir);

    let lock = fs::read_to_string(manifest_dir.join("Cargo.lock")).unwrap_or_default();
    for (var, name) in [
        ("PQ_BENCH_LOCK_FIPS204", "fips204"),
        ("PQ_BENCH_LOCK_FIPS205", "fips205"),
        ("PQ_BENCH_LOCK_SHA3", "sha3"),
        ("PQ_BENCH_LOCK_RAND_CORE", "rand_core"),
    ] {
        emit(var, &locked_versions(&lock, name));
    }

    let manifest = fs::read_to_string(manifest_dir.join("Cargo.toml")).unwrap_or_default();
    for (var, key) in [
        ("PQ_BENCH_RELEASE_OPT_LEVEL", "opt-level"),
        ("PQ_BENCH_RELEASE_LTO", "lto"),
        ("PQ_BENCH_RELEASE_CODEGEN_UNITS", "codegen-units"),
    ] {
        emit(var, &release_profile_value(&manifest, key));
    }
}

fn emit(var: &str, value: &str) {
    // A `rustc-env` value must stay on one line.
    let value = value.replace(['\r', '\n'], " ");
    println!("cargo:rustc-env={var}={value}");
}

fn env_or_unknown(name: &str) -> String {
    env::var(name).unwrap_or_else(|_| "unknown".to_string())
}

/// Every version of `name` that appears in the lock file, comma separated.
fn locked_versions(lock: &str, name: &str) -> String {
    let needle = format!("name = \"{name}\"");
    let mut found = Vec::new();
    let mut lines = lock.lines();
    while let Some(line) = lines.next() {
        if line.trim() == needle
            && let Some(version) = lines
                .next()
                .and_then(|next| next.trim().strip_prefix("version = \""))
                .and_then(|rest| rest.strip_suffix('"'))
        {
            found.push(version.to_string());
        }
    }
    if found.is_empty() {
        "not-found".to_string()
    } else {
        found.join(",")
    }
}

/// The value of `key` inside `[profile.release]`, without quotes.
fn release_profile_value(manifest: &str, key: &str) -> String {
    let mut in_section = false;
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_section = line == "[profile.release]";
            continue;
        }
        if in_section
            && let Some((name, value)) = line.split_once('=')
            && name.trim() == key
        {
            return value.trim().trim_matches('"').to_string();
        }
    }
    "unset".to_string()
}
