//! Supply-chain audit of 2026-12-04 (`docs/audit/2026-12-04-supply-chain.md`).
//!
//! Scenario tests of the updater through its public API, against the
//! in-memory transport and the public TEST key of `testkit`:
//!
//! ```text
//! cargo test --release -p qubiqoin-update --features test-trust-root \
//!     --test audit_supply_chain -- --include-ignored
//! ```
//!
//! Tests named `audit_holds_*` confirm a property and are enabled. Tests
//! marked `#[ignore = "QBQ-S-n: ..."]` demonstrate a finding of the report:
//! they fail today and pass once the finding is fixed.
//!
//! Resolution (see the "Resolution" section of the report). The tests of
//! QBQ-S-3, QBQ-S-10 and QBQ-S-11 are enabled and pass; their assertions are
//! unchanged. Two things in this file were changed for that, neither of them
//! an assertion: the fixture `manifest` gives every manifest a lifetime (the
//! field the fix of QBQ-S-3 added) and an issue time one hour before the
//! clock instead of the constant 1800000000, because these tests run the
//! updater against the system clock and a manifest is now refused once it
//! has expired. The test of QBQ-S-9 stays ignored; the reason is next to it.
#![cfg(feature = "test-trust-root")]

use qubiqoin_update::testkit::{
    MemoryTransport, Route, sign_with_test_only_key, test_only_recent_time,
};
use qubiqoin_update::{
    Asset, DownloadRejection, FetchError, METADATA_TIMEOUT, Manifest, MemorySequenceStore, Network,
    Platform, Rejection, Request, Response, SequenceStore, Source, Transport, TransportError,
    UpdateError, Updater, Version, digest,
};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

const GITHUB_LIST: &str = "https://api.github.com/repos/qubiqoin/qubiqoin/releases?per_page=5";
const MIRROR: &str = "https://updates.qubiqoin.org/testnet";
const WINDOWS: Platform = Platform::WindowsX64Setup;
const LINUX: Platform = Platform::LinuxX64Tar;

fn v(text: &str) -> Version {
    Version::parse(text).unwrap()
}

fn asset_name(version: &str, platform: Platform) -> String {
    match platform {
        Platform::WindowsX64Setup => format!("QUBIQOIN-{version}-windows-x64-setup.exe"),
        Platform::LinuxX64Tar => format!("qubiqoin-{version}-linux-x64.tar.gz"),
        other => format!("qubiqoin-{version}-{other}.bin"),
    }
}

/// TEST payload of one asset. Not a program.
fn asset_bytes(version: &str, platform: Platform) -> Vec<u8> {
    format!("AUDIT TEST payload: QUBIQOIN {version} for {platform}. Not a program.\n")
        .repeat(40)
        .into_bytes()
}

fn manifest(version: &str, sequence: u64, platforms: &[Platform]) -> Manifest {
    Manifest {
        network: Network::Testnet,
        version: v(version),
        min_supported: v("1.0.0"),
        sequence,
        created: test_only_recent_time() + sequence,
        lifetime: 30 * 86_400,
        mandatory: false,
        notes_url: format!("https://qubiqoin.org/releases/{version}"),
        assets: platforms
            .iter()
            .map(|&platform| {
                let d = digest::of_bytes(&asset_bytes(version, platform));
                Asset {
                    platform,
                    name: asset_name(version, platform),
                    length: d.length,
                    sha256: d.sha256,
                    sha3_256: d.sha3_256,
                }
            })
            .collect(),
    }
}

/// `(manifest bytes, signature by the public TEST key)`. SLH-DSA signing takes
/// seconds, so identical bytes are signed once per test process.
fn signed(m: &Manifest) -> (Vec<u8>, Vec<u8>) {
    static CACHE: OnceLock<Mutex<HashMap<Vec<u8>, Vec<u8>>>> = OnceLock::new();
    let bytes = m.encode().unwrap();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(signature) = cache.lock().unwrap().get(&bytes) {
        return (bytes, signature.clone());
    }
    let signature = sign_with_test_only_key(&bytes);
    cache
        .lock()
        .unwrap()
        .insert(bytes.clone(), signature.clone());
    (bytes, signature)
}

fn publish_on_mirror(transport: &MemoryTransport, m: &Manifest) {
    let (bytes, signature) = signed(m);
    transport.route(&format!("{MIRROR}/latest.manifest"), Route::Body(bytes));
    transport.route(
        &format!("{MIRROR}/latest.manifest.sig"),
        Route::Body(signature),
    );
}

/// Publishes `releases` on GitHub, newest first.
fn publish_on_github(transport: &MemoryTransport, releases: &[&Manifest]) {
    let list: Vec<_> = releases
        .iter()
        .map(|m| {
            serde_json::json!({
                "tag_name": format!("v{}", m.version),
                "draft": false,
                "assets": [
                    { "name": "qubiqoin-testnet.manifest" },
                    { "name": "qubiqoin-testnet.manifest.sig" },
                ],
            })
        })
        .collect();
    transport.route(
        GITHUB_LIST,
        Route::Body(serde_json::Value::Array(list).to_string().into_bytes()),
    );
    for m in releases {
        let (bytes, signature) = signed(m);
        let base = format!(
            "https://github.com/qubiqoin/qubiqoin/releases/download/v{}/qubiqoin-testnet.manifest",
            m.version
        );
        transport.route(&base, Route::Body(bytes));
        transport.route(&format!("{base}.sig"), Route::Body(signature));
    }
}

fn mirror_asset_url(m: &Manifest, platform: Platform) -> String {
    format!(
        "{MIRROR}/{}/{}",
        m.version,
        m.asset_for(platform).unwrap().name
    )
}

fn entries(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect()
}

// ------------------------------------------------------- properties that hold

/// Mix-and-match between platforms: the Linux file of the same signed release,
/// served where the Windows installer should be, is refused and not kept.
#[test]
fn audit_holds_a_file_of_another_platform_is_refused() {
    let transport = MemoryTransport::new();
    let store = MemorySequenceStore::default();
    let m = manifest("1.1.0", 2, &[WINDOWS, LINUX]);
    publish_on_mirror(&transport, &m);
    transport.route(
        &mirror_asset_url(&m, WINDOWS),
        Route::Body(asset_bytes("1.1.0", LINUX)),
    );
    let updater = Updater::new(&transport, &store);
    let release = updater
        .check(&v("1.0.0"), Network::Testnet, WINDOWS, &[Source::Mirror])
        .unwrap()
        .expect("the release is validly signed");
    let dest = tempfile::tempdir().unwrap();
    let error = updater.download(&release, dest.path()).unwrap_err();
    let UpdateError::Download(failures) = error else {
        panic!("{error:?}");
    };
    assert_eq!(failures.len(), 1);
    assert!(
        matches!(
            failures[0].reason,
            DownloadRejection::TooLong { .. }
                | DownloadRejection::TooShort { .. }
                | DownloadRejection::Sha256Mismatch
        ),
        "{failures:?}"
    );
    assert!(entries(dest.path()).is_empty(), "nothing stays on disk");
}

/// An interrupted download (connection cut, power loss before completion)
/// leaves no file, the release is offered again by the next check, and a file
/// changed after verification is caught by `reverify`.
#[test]
fn audit_holds_an_interrupted_download_leaves_nothing_and_is_retried() {
    let transport = MemoryTransport::new();
    let store = MemorySequenceStore::default();
    let m = manifest("1.1.0", 2, &[WINDOWS, LINUX]);
    publish_on_mirror(&transport, &m);
    let full = asset_bytes("1.1.0", WINDOWS);
    transport.route(
        &mirror_asset_url(&m, WINDOWS),
        Route::Body(full[..full.len() / 2].to_vec()),
    );
    let updater = Updater::new(&transport, &store);
    let check = || {
        updater
            .check(&v("1.0.0"), Network::Testnet, WINDOWS, &[Source::Mirror])
            .unwrap()
    };
    let release = check().expect("first offer");
    let dest = tempfile::tempdir().unwrap();
    assert!(matches!(
        updater.download(&release, dest.path()),
        Err(UpdateError::Download(_))
    ));
    assert!(entries(dest.path()).is_empty());
    assert_eq!(store.load().unwrap().sequence, 2);

    // The very same manifest is acceptable again; the full file then verifies.
    let again = check().expect("the accepted release is offered again");
    assert_eq!(again.manifest_digest(), release.manifest_digest());
    transport.route(&mirror_asset_url(&m, WINDOWS), Route::Body(full.clone()));
    let file = updater.download(&again, dest.path()).unwrap();
    assert_eq!(std::fs::read(file.path()).unwrap(), full);
    assert_eq!(
        file.path().file_name().unwrap().to_str().unwrap(),
        asset_name("1.1.0", WINDOWS)
    );
    file.reverify().unwrap();

    // Time of check to time of use: a change after verification is detected
    // by the check the caller runs immediately before starting the file.
    let mut tampered = full;
    tampered[0] ^= 1;
    std::fs::write(file.path(), &tampered).unwrap();
    assert_eq!(file.reverify(), Err(UpdateError::ChangedOnDisk));
}

/// A source that redirects to itself for ever costs six requests, not more.
#[test]
fn audit_holds_a_redirect_loop_is_cut_off() {
    let transport = MemoryTransport::new();
    let store = MemorySequenceStore::default();
    let url = format!("{MIRROR}/latest.manifest");
    transport.route(&url, Route::Redirect("/testnet/latest.manifest".into()));
    let report = Updater::new(&transport, &store)
        .check_detailed(&v("1.0.0"), Network::Testnet, WINDOWS, &[Source::Mirror])
        .unwrap();
    assert!(report.release.is_none());
    assert_eq!(report.signed_manifests, 0);
    assert_eq!(
        report.rejections[0].reason,
        Rejection::Manifest(FetchError::TooManyRedirects)
    );
    assert_eq!(transport.requests().len(), 6, "{:?}", transport.requests());
}

// ----------------------------------------------------------------- findings

/// QBQ-S-3. A manifest carries a creation time and no expiry, and the updater
/// never looks at the clock. A source that withholds newer releases can serve
/// a validly signed manifest of any age for ever; the wallet accepts it.
#[test]
fn audit_a_manifest_from_1970_is_not_accepted() {
    let transport = MemoryTransport::new();
    let store = MemorySequenceStore::default();
    let mut m = manifest("1.1.0", 2, &[WINDOWS, LINUX]);
    m.created = 1; // 1970-01-01T00:00:01Z, more than fifty years old
    publish_on_mirror(&transport, &m);
    let report = Updater::new(&transport, &store)
        .check_detailed(&v("1.0.0"), Network::Testnet, WINDOWS, &[Source::Mirror])
        .unwrap();
    assert_eq!(report.signed_manifests, 1);
    assert!(
        report.release.is_none(),
        "a release signed (as far as the manifest says) in 1970 was accepted as current: {:?}",
        report
            .release
            .map(|r| (r.version().to_string(), r.created()))
    );
}

/// A transport that records the deadline the updater grants each request.
struct Recording<'a> {
    inner: &'a MemoryTransport,
    granted: Mutex<Vec<(String, Duration)>>,
}

impl Transport for Recording<'_> {
    fn get(&self, request: &Request) -> Result<Response, TransportError> {
        self.granted
            .lock()
            .unwrap()
            .push((request.url.to_string(), request.timeout));
        self.inner.get(request)
    }
}

/// QBQ-S-9. The specification bounds one manifest request to "30 s in total".
/// Every redirect hop is granted the full deadline again, so a source that
/// answers each hop just before the deadline holds one fetch for six times as
/// long (three minutes per manifest or signature, three hours per asset).
///
/// Resolution: fixed as the report recommends ("compute one deadline per
/// fetch and pass the remaining time to each hop"), and this test is left
/// ignored because it cannot pass with that fix. It adds up the time
/// *granted* to each hop. With one deadline every hop is granted what is
/// left of the 30 s at that moment, and the in-memory transport of this test
/// answers at once, so each of the six hops is granted nearly 30 s and the
/// sum is nearly 180 s, although the whole fetch can never take longer than
/// 30 s: a hop that uses its allowance leaves nothing for the next. The sum
/// of the allowances is not the time a fetch can take. The test also expects
/// seven requests; there are eight now, the last one for a key record. The
/// fix is proven by `fetch::tests::every_hop_is_granted_only_what_is_left_of_one_deadline`
/// and `fetch::tests::a_chain_that_uses_up_the_deadline_is_cut_off`, which
/// use a transport that takes time to answer.
#[test]
#[ignore = "QBQ-S-9 is fixed with one deadline per fetch; this test adds up per-hop allowances, which is not the time a fetch can take (see the comment above it)"]
fn audit_redirect_hops_share_one_deadline() {
    let memory = MemoryTransport::new();
    let hops = [
        "/testnet/latest.manifest",
        "/hop/1",
        "/hop/2",
        "/hop/3",
        "/hop/4",
        "/hop/5",
    ];
    for pair in hops.windows(2) {
        memory.route(
            &format!("https://updates.qubiqoin.org{}", pair[0]),
            Route::Redirect(pair[1].to_string()),
        );
    }
    memory.route(
        "https://updates.qubiqoin.org/hop/5",
        Route::Body(b"not a manifest".to_vec()),
    );
    let transport = Recording {
        inner: &memory,
        granted: Mutex::new(Vec::new()),
    };
    let store = MemorySequenceStore::default();
    Updater::new(&transport, &store)
        .check_detailed(&v("1.0.0"), Network::Testnet, WINDOWS, &[Source::Mirror])
        .unwrap();
    let granted = transport.granted.lock().unwrap();
    let for_manifest: Duration = granted
        .iter()
        .filter(|(url, _)| !url.ends_with(".sig"))
        .map(|(_, timeout)| *timeout)
        .sum();
    assert_eq!(granted.len(), 7, "six hops for the manifest, one signature");
    assert!(
        for_manifest <= METADATA_TIMEOUT,
        "one manifest fetch was granted {for_manifest:?} in total; the specification says {METADATA_TIMEOUT:?}"
    );
}

/// QBQ-S-10. "Withdrawal: wallets that see the new one never take the old
/// one" (specification, section 8). The stored sequence number is raised only
/// by a manifest that is accepted. A validly signed manifest with a higher
/// sequence number that this wallet cannot use (here: no file for its
/// platform) is seen, counted as signed, and forgotten; the older manifest is
/// accepted in the same check and stays acceptable afterwards.
#[test]
fn audit_a_seen_higher_sequence_withdraws_the_older_manifest() {
    let transport = MemoryTransport::new();
    let store = MemorySequenceStore::default();
    let old = manifest("1.1.0", 5, &[WINDOWS, LINUX]);
    let newer = manifest("1.1.1", 6, &[LINUX]); // replaces sequence 5; no Windows file
    publish_on_github(&transport, &[&newer, &old]);
    let report = Updater::new(&transport, &store)
        .check_detailed(
            &v("1.0.0"),
            Network::Testnet,
            WINDOWS,
            &[Source::GitHubReleases],
        )
        .unwrap();
    assert_eq!(report.signed_manifests, 2, "both manifests were verified");
    assert!(
        report.release.is_none() && store.load().unwrap().sequence >= 6,
        "the wallet verified sequence 6 and still accepted sequence {:?} (stored: {})",
        report.release.as_ref().map(|r| r.sequence()),
        store.load().unwrap().sequence
    );
}

/// QBQ-S-11. Every call of `download` creates a new directory and nothing
/// ever removes an earlier one: the library has no cleanup, and a wallet that
/// retries an update that does not install keeps one full copy (up to 512 MiB)
/// per attempt.
#[test]
fn audit_repeated_downloads_do_not_accumulate() {
    let transport = MemoryTransport::new();
    let store = MemorySequenceStore::default();
    let m = manifest("1.1.0", 2, &[WINDOWS, LINUX]);
    publish_on_mirror(&transport, &m);
    transport.route(
        &mirror_asset_url(&m, WINDOWS),
        Route::Body(asset_bytes("1.1.0", WINDOWS)),
    );
    let updater = Updater::new(&transport, &store);
    let dest = tempfile::tempdir().unwrap();
    for _ in 0..3 {
        let release = updater
            .check(&v("1.0.0"), Network::Testnet, WINDOWS, &[Source::Mirror])
            .unwrap()
            .expect("offered again until installed");
        updater.download(&release, dest.path()).unwrap();
    }
    let copies = entries(dest.path()).len();
    assert_eq!(
        copies, 1,
        "three checks of the same release left {copies} copies"
    );
}
