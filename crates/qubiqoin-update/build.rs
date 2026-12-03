// Embeds the production release public key, if the repository has one.
//
// The key lives in `release-keys/production.pub` at the repository root: the
// hexadecimal text that `qubiqoin-release keygen` writes (2657 bytes of key
// bundle, 5314 hexadecimal digits). The file does not exist until the owner
// generates the key at launch. Without it this crate is built with no trust
// root: `updates_available()` is false and every check returns
// `UpdateError::NoTrustRoot`.
//
// QUBIQOIN_BUILD_NETWORK=mainnet marks a build that is meant to be shipped to
// mainnet users. Such a build
//   * must have the production key (the build fails without it), and
//   * can never be built with the `test-trust-root` feature.
//
// This script never reads, creates or needs any secret.

use std::path::PathBuf;

/// `profile || ml_pk || slh_pk`, see `qubiqoin_crypto::pqdual::KEY_BUNDLE_LEN`.
const KEY_BUNDLE_LEN: usize = 2657;
const PROFILE_V1: u8 = 0x01;

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-env-changed=QUBIQOIN_BUILD_NETWORK");
    println!("cargo::rustc-check-cfg=cfg(qubiqoin_production_trust_root)");

    let mainnet_build = match std::env::var("QUBIQOIN_BUILD_NETWORK") {
        Ok(v) if v == "mainnet" => true,
        Ok(v) if v.is_empty() || v == "testnet" || v == "devnet" => false,
        Ok(v) => panic!("QUBIQOIN_BUILD_NETWORK must be mainnet, testnet or devnet, not {v:?}"),
        Err(_) => false,
    };
    let test_trust_root = std::env::var_os("CARGO_FEATURE_TEST_TRUST_ROOT").is_some();
    if mainnet_build && test_trust_root {
        panic!(
            "the test-trust-root feature can never be part of a mainnet build \
             (QUBIQOIN_BUILD_NETWORK=mainnet): it replaces the release key with a public TEST key"
        );
    }

    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let key_file = manifest_dir
        .join("..")
        .join("..")
        .join("release-keys")
        .join("production.pub");

    // A path that does not exist is not watched: cargo would then rebuild this
    // crate, and everything that depends on it, on every single build. The
    // cost is that the first appearance of the key needs one
    // `cargo clean -p qubiqoin-update`; the test
    // `the_build_matches_the_key_file` fails until that is done, and a mainnet
    // build (above) fails outright without the key.
    if !key_file.is_file() {
        if mainnet_build {
            panic!(
                "a mainnet build needs the production release key at {}",
                key_file.display()
            );
        }
        return;
    }
    println!("cargo::rerun-if-changed={}", key_file.display());

    let text = std::fs::read_to_string(&key_file)
        .unwrap_or_else(|e| panic!("{}: {e}", key_file.display()));
    let bundle = decode_hex(text.trim().trim_start_matches('\u{feff}').trim())
        .unwrap_or_else(|| panic!("{}: not hexadecimal", key_file.display()));
    if bundle.len() != KEY_BUNDLE_LEN || bundle[0] != PROFILE_V1 {
        panic!(
            "{}: not a release public key bundle ({} bytes, expected {KEY_BUNDLE_LEN} with profile 1)",
            key_file.display(),
            bundle.len()
        );
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("out dir")).join("production.bundle");
    std::fs::write(&out, &bundle).unwrap_or_else(|e| panic!("{}: {e}", out.display()));
    println!("cargo::rustc-cfg=qubiqoin_production_trust_root");
}

fn decode_hex(s: &str) -> Option<Vec<u8>> {
    let b = s.as_bytes();
    if !b.len().is_multiple_of(2) {
        return None;
    }
    let digit = |c: u8| match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    };
    b.chunks(2)
        .map(|p| Some(digit(p[0])? << 4 | digit(p[1])?))
        .collect()
}
