// Embeds the production public keys, if the repository has them.
//
// They live in `release-keys/` at the repository root:
//
//   production.pub        the release key, which signs manifests: the
//                         hexadecimal text that `qubiqoin-release keygen`
//                         writes (2657 bytes of key bundle, 5314 hexadecimal
//                         digits).
//   root.pub              the root key, which signs key records and nothing
//                         else. Same format, another key.
//   rotation.record       after a key rotation only: the newest key record
//   rotation.record.sig   (it names the key in production.pub) and the root
//                         key's signature over it. They give the release key
//                         in the build its epoch, so that the build ignores
//                         every older key record.
//
// None of the files exists until the owner generates the keys at launch.
// Without `production.pub` this crate is built with no trust root:
// `updates_available()` is false and every check returns
// `UpdateError::NoTrustRoot`.
//
// QUBIQOIN_BUILD_NETWORK=mainnet marks a build that is meant to be shipped to
// mainnet users. Such a build
//   * must have the release key and the root key (the build fails without
//     either), and
//   * can never be built with the `test-trust-root` feature.
//
// This script checks the shape of the files. The signature of the key record
// is verified by the crate when it runs (`trust::assemble`): a build whose
// record does not verify has no trust root at all, and the test
// `the_build_matches_the_key_file` fails.
//
// This script never reads, creates or needs any secret.

use std::path::{Path, PathBuf};

/// `profile || ml_pk || slh_pk`, see `qubiqoin_crypto::pqdual::KEY_BUNDLE_LEN`.
const KEY_BUNDLE_LEN: usize = 2657;
const PROFILE_V1: u8 = 0x01;
/// `ml_sig || slh_sig`, see `qubiqoin_crypto::pqdual::RELEASE_SIG_LEN`.
const SIGNATURE_LEN: usize = 34419;
/// Header of a key record up to and including the action byte
/// (`src/rotation.rs`): magic, format 1, the project identifier, epoch,
/// creation time, action.
const RECORD_HEADER_LEN: usize = 36;
const RECORD_PREFIX: &[u8] = b"QBQROTAT\x01\x00\x08qubiqoin";
const ACTION_REPLACE: u8 = 1;

/// Reads a public key file and returns the key bundle.
fn read_key(file: &Path) -> Vec<u8> {
    let text = std::fs::read_to_string(file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    let bundle = decode_hex(text.trim().trim_start_matches('\u{feff}').trim())
        .unwrap_or_else(|| panic!("{}: not hexadecimal", file.display()));
    if bundle.len() != KEY_BUNDLE_LEN || bundle[0] != PROFILE_V1 {
        panic!(
            "{}: not a public key bundle ({} bytes, expected {KEY_BUNDLE_LEN} with profile 1)",
            file.display(),
            bundle.len()
        );
    }
    bundle
}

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
    let keys = manifest_dir.join("..").join("..").join("release-keys");
    let key_file = keys.join("production.pub");
    let root_file = keys.join("root.pub");
    let record_file = keys.join("rotation.record");
    let signature_file = keys.join("rotation.record.sig");

    // A path that does not exist is not watched: cargo would then rebuild this
    // crate, and everything that depends on it, on every single build. The
    // cost is that the first appearance of a file needs one
    // `cargo clean -p qubiqoin-update`; the test
    // `the_build_matches_the_key_file` fails until that is done, and a mainnet
    // build (below) fails outright without the keys.
    for file in [&key_file, &root_file, &record_file, &signature_file] {
        if file.is_file() {
            println!("cargo::rerun-if-changed={}", file.display());
        }
    }
    if !key_file.is_file() {
        if mainnet_build {
            panic!(
                "a mainnet build needs the production release key at {}",
                key_file.display()
            );
        }
        for stray in [&root_file, &record_file, &signature_file] {
            if stray.is_file() {
                panic!(
                    "{} exists but {} does not: a root key or key record without a release key \
                     cannot be built in",
                    stray.display(),
                    key_file.display()
                );
            }
        }
        return;
    }
    let bundle = read_key(&key_file);

    let root = if root_file.is_file() {
        let root = read_key(&root_file);
        if root == bundle {
            panic!(
                "{} and {} hold the same key: the root key must be a different key, kept offline",
                root_file.display(),
                key_file.display()
            );
        }
        root
    } else {
        if mainnet_build {
            panic!(
                "a mainnet build needs the root key at {}: without it a stolen release key \
                 could never be replaced",
                root_file.display()
            );
        }
        Vec::new()
    };

    let (record, signature) = match (record_file.is_file(), signature_file.is_file()) {
        (false, false) => (Vec::new(), Vec::new()),
        (true, true) => {
            let read = |file: &Path| {
                std::fs::read(file).unwrap_or_else(|e| panic!("{}: {e}", file.display()))
            };
            let (record, signature) = (read(&record_file), read(&signature_file));
            if root.is_empty() {
                panic!(
                    "{} needs the root key that signed it at {}",
                    record_file.display(),
                    root_file.display()
                );
            }
            let names_this_key = record.len() == RECORD_HEADER_LEN + KEY_BUNDLE_LEN
                && record.starts_with(RECORD_PREFIX)
                && record[RECORD_HEADER_LEN - 1] == ACTION_REPLACE
                && record[RECORD_HEADER_LEN..] == bundle[..];
            if !names_this_key {
                panic!(
                    "{} is not a key record that names the release key in {}: after a rotation \
                     both files are replaced together",
                    record_file.display(),
                    key_file.display()
                );
            }
            if signature.len() != SIGNATURE_LEN {
                panic!(
                    "{} is {} bytes, a signature is {SIGNATURE_LEN}",
                    signature_file.display(),
                    signature.len()
                );
            }
            (record, signature)
        }
        _ => panic!(
            "{} and {} belong together: one of them is missing",
            record_file.display(),
            signature_file.display()
        ),
    };

    let out = PathBuf::from(std::env::var("OUT_DIR").expect("out dir"));
    for (name, data) in [
        ("production.bundle", &bundle),
        ("root.bundle", &root),
        ("rotation.record", &record),
        ("rotation.record.sig", &signature),
    ] {
        let path = out.join(name);
        std::fs::write(&path, data).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    }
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
