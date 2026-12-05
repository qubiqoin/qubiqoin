//! Supply-chain audit of 2026-12-04 (`docs/audit/2026-12-04-supply-chain.md`):
//! the manifest encoding. No signature and no network is involved.
//!
//! ```text
//! cargo test --release -p qubiqoin-update --test audit_manifest -- --include-ignored
//! ```
//!
//! Tests named `audit_holds_*` confirm a property and are enabled. Tests
//! marked `#[ignore = "QBQ-S-n: ..."]` demonstrate a finding of the report:
//! they fail today and pass once the finding is fixed.
//!
//! Resolution: QBQ-S-12 is fixed and its test is enabled with its assertions
//! unchanged. The fixture `sample` gained the `lifetime` field that the fix
//! of QBQ-S-3 added to the manifest.

use qubiqoin_update::manifest::ROTATION_MAGIC;
use qubiqoin_update::{Asset, Manifest, ManifestError, Network, Platform, Version};

fn sample() -> Manifest {
    Manifest {
        network: Network::Mainnet,
        version: Version::parse("1.2.3").unwrap(),
        min_supported: Version::parse("1.0.0").unwrap(),
        sequence: 42,
        created: 1_800_000_000,
        lifetime: 30 * 86_400,
        mandatory: false,
        notes_url: "https://github.com/qubiqoin/qubiqoin/releases/tag/v1.2.3".to_string(),
        assets: vec![
            Asset {
                platform: Platform::WindowsX64Setup,
                name: "QUBIQOIN-1.2.3-windows-x64-setup.exe".to_string(),
                length: 1234,
                sha256: [0x11; 32],
                sha3_256: [0x22; 32],
            },
            Asset {
                platform: Platform::LinuxX64Tar,
                name: "qubiqoin-1.2.3-linux-x64.tar.gz".to_string(),
                length: 5678,
                sha256: [0x33; 32],
                sha3_256: [0x44; 32],
            },
        ],
    }
}

/// Canonicalisation: whatever single byte of a valid manifest is changed to
/// whatever value, the result either does not parse or parses to something
/// whose encoding is exactly those bytes. No two byte strings mean the same
/// manifest, so the signer and a verifier cannot read one signed byte string
/// in two ways.
#[test]
fn audit_holds_every_accepted_byte_string_is_its_own_canonical_encoding() {
    let good = sample().encode().unwrap();
    assert_eq!(Manifest::parse(&good).unwrap(), sample());
    let mut accepted = 0u32;
    for at in 0..good.len() {
        for value in 0..=255u8 {
            if value == good[at] {
                continue;
            }
            let mut bytes = good.clone();
            bytes[at] = value;
            if let Ok(parsed) = Manifest::parse(&bytes) {
                accepted += 1;
                assert_ne!(parsed, sample(), "byte {at} = {value:#04x} changed nothing");
                assert_eq!(
                    parsed.encode().unwrap(),
                    bytes,
                    "byte {at} = {value:#04x} parses but is not canonical"
                );
            }
        }
    }
    // Hashes, lengths, the sequence number and the time are free bytes.
    assert!(accepted > 1000, "{accepted}");
    // Truncations, extensions and the reserved rotation magic never parse.
    for len in 0..good.len() {
        assert!(Manifest::parse(&good[..len]).is_err(), "{len}");
    }
    let mut rotation = good.clone();
    rotation[..8].copy_from_slice(&ROTATION_MAGIC);
    assert_eq!(Manifest::parse(&rotation), Err(ManifestError::BadMagic));
}

/// The updater's URL rules accept a notes URL with a port or a query. The
/// website's second parser of the same format (`website/release.py`) does not
/// (QBQ-S-17, `website/tests/audit_release_parity.py`).
#[test]
fn audit_holds_a_notes_url_with_a_port_or_a_query_is_canonical_for_the_updater() {
    for url in [
        "https://qubiqoin.org:8443/releases/1.2.3",
        "https://qubiqoin.org/releases?tag=v1.2.3",
        "https://qubiqoin.org/releases/1.2.3?from=a//b",
    ] {
        let m = Manifest {
            notes_url: url.to_string(),
            ..sample()
        };
        let bytes = m.encode().unwrap_or_else(|e| panic!("{url}: {e}"));
        assert_eq!(Manifest::parse(&bytes).unwrap().notes_url, url);
    }
    // And these it refuses; `website/release.py` accepts them.
    for url in [
        "https://qubiqoin..org/releases/1.2.3",
        "https://-qubiqoin.org/releases/1.2.3",
        "https://qubiqoin.org/releases/a%00b",
        "https://qubiqoin.org/releases/a%zzb",
    ] {
        let m = Manifest {
            notes_url: url.to_string(),
            ..sample()
        };
        assert_eq!(m.encode(), Err(ManifestError::NotesUrl), "{url}");
    }
}

/// QBQ-S-12. "The file name is bound to the version, so files of different
/// releases can never be confused" (`manifest.rs`). The rule is a substring
/// test, so the name of a file of release 11.2.3, 1.2.30 or 1.2.3-rc.1 is
/// accepted in the manifest of release 1.2.3.
#[test]
fn audit_an_asset_name_of_another_version_is_refused() {
    for name in [
        "QUBIQOIN-11.2.3-windows-x64-setup.exe",
        "QUBIQOIN-1.2.30-windows-x64-setup.exe",
        "QUBIQOIN-1.2.3-rc.1-windows-x64-setup.exe",
        "QUBIQOIN-2.1.2.3-windows-x64-setup.exe",
    ] {
        let mut m = sample();
        m.assets[0].name = name.to_string();
        assert!(
            matches!(m.encode(), Err(ManifestError::NameWithoutVersion(_))),
            "a manifest of version 1.2.3 accepted the file name {name}"
        );
    }
}
