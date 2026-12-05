// Derived from Genoryn Krypton (apps/krypton-wallet/src/update.rs, `check`); see NOTICE.

//! Where manifests, signatures and assets are fetched from.
//!
//! A source is a place, not an authority. Nothing a source returns is believed
//! until the release key's signature over the manifest (or the root key's
//! signature over a key record) has verified, and the only things taken from
//! a source before that are those bytes, their signature bytes and, for
//! GitHub, the names of release tags.

use crate::fetch::{self, FetchError};
use crate::manifest::Network;
use crate::transport::Transport;
use crate::url::HttpsUrl;
use crate::version::Version;
use std::time::Duration;

/// The GitHub repository whose releases are a source.
pub const GITHUB_REPOSITORY: &str = "qubiqoin/qubiqoin";
/// Host of the GitHub REST API.
pub const GITHUB_API_HOST: &str = "api.github.com";
/// Host of GitHub release download links.
pub const GITHUB_HOST: &str = "github.com";
/// Hosts GitHub redirects release asset downloads to. A redirect from a GitHub
/// URL to one of these is followed; a redirect to any other host is refused.
pub const GITHUB_ASSET_HOSTS: [&str; 2] = [
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];
/// Host of the project's own update mirror.
pub const MIRROR_HOST: &str = "updates.qubiqoin.org";

/// Largest accepted answer of the GitHub release list.
pub const MAX_RELEASE_LIST_LEN: u64 = 2 << 20;
/// How many releases the list request asks for.
const RELEASE_LIST_PAGE: usize = 5;
/// Most manifests one source may offer in one check.
pub const MAX_CANDIDATES_PER_SOURCE: usize = 3;

/// A place to look for releases.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    /// The GitHub Releases API of [`GITHUB_REPOSITORY`]. The newest releases
    /// are listed; each one that carries `qubiqoin-<network>.manifest` and
    /// `qubiqoin-<network>.manifest.sig` is a candidate.
    GitHubReleases,
    /// `https://updates.qubiqoin.org/<network>/latest.manifest` and
    /// `latest.manifest.sig`.
    Mirror,
}

/// One signed file a source offers (a manifest or a key record), not yet
/// fetched or verified.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Candidate {
    pub(crate) manifest: HttpsUrl,
    pub(crate) signature: HttpsUrl,
}

/// What a source offers in one check.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Offers {
    /// Manifests for the wallet's network.
    pub(crate) manifests: Vec<Candidate>,
    /// Key records ([`crate::rotation`]). They are not per network: the
    /// release key is the same for all of them.
    pub(crate) key_records: Vec<Candidate>,
}

/// File name of a key record among the assets of a GitHub release, and last
/// path segment of the key record on the mirror.
pub const KEY_RECORD_NAME: &str = "qubiqoin-release-key.rotation";

/// File name of the detached root signature that belongs to
/// [`KEY_RECORD_NAME`].
pub fn key_record_signature_name() -> String {
    format!("{KEY_RECORD_NAME}.sig")
}

/// File name of the manifest of `network` among the assets of a GitHub release.
pub fn manifest_asset_name(network: Network) -> String {
    format!("qubiqoin-{network}.manifest")
}

/// File name of the detached signature that belongs to
/// [`manifest_asset_name`].
pub fn signature_asset_name(network: Network) -> String {
    format!("qubiqoin-{network}.manifest.sig")
}

fn url(text: String) -> HttpsUrl {
    // Every URL built here is made of constants, a network name, a canonical
    // version and a validated asset name, all of which are URL-safe.
    HttpsUrl::parse(&text).expect("URL built from validated parts")
}

impl Source {
    /// The default order: GitHub first, then the project's mirror.
    pub fn defaults() -> [Source; 2] {
        [Source::GitHubReleases, Source::Mirror]
    }

    /// Hosts a request to this source may be redirected to.
    pub(crate) fn redirect_hosts(self) -> &'static [&'static str] {
        match self {
            Source::GitHubReleases => &GITHUB_ASSET_HOSTS,
            Source::Mirror => &[],
        }
    }

    /// The manifests for `network` and the key records this source currently
    /// offers. The mirror has fixed addresses for both; whether anything is
    /// there shows when it is fetched.
    pub(crate) fn offers(
        self,
        transport: &dyn Transport,
        network: Network,
        timeout: Duration,
        cache: &fetch::ConditionalCache,
    ) -> Result<Offers, FetchError> {
        match self {
            Source::Mirror => {
                let base = format!("https://{MIRROR_HOST}/{network}/latest.manifest");
                let record = format!("https://{MIRROR_HOST}/{KEY_RECORD_NAME}");
                Ok(Offers {
                    manifests: vec![Candidate {
                        signature: url(format!("{base}.sig")),
                        manifest: url(base),
                    }],
                    key_records: vec![Candidate {
                        signature: url(format!("{record}.sig")),
                        manifest: url(record),
                    }],
                })
            }
            Source::GitHubReleases => {
                let list = url(format!(
                    "https://{GITHUB_API_HOST}/repos/{GITHUB_REPOSITORY}/releases?per_page={RELEASE_LIST_PAGE}"
                ));
                let body = fetch::fetch_bounded_cached(
                    transport,
                    &list,
                    &[],
                    Some("application/vnd.github+json"),
                    timeout,
                    MAX_RELEASE_LIST_LEN,
                    cache,
                )?;
                Ok(Offers {
                    manifests: github_candidates(
                        &body,
                        &manifest_asset_name(network),
                        &signature_asset_name(network),
                    ),
                    key_records: github_candidates(
                        &body,
                        KEY_RECORD_NAME,
                        &key_record_signature_name(),
                    ),
                })
            }
        }
    }

    /// Where this source serves the asset `name` of release `version`. Built
    /// only from signed fields; nothing a source said is used.
    pub(crate) fn asset_url(self, network: Network, version: &Version, name: &str) -> HttpsUrl {
        match self {
            Source::GitHubReleases => url(format!(
                "https://{GITHUB_HOST}/{GITHUB_REPOSITORY}/releases/download/v{version}/{name}"
            )),
            Source::Mirror => url(format!("https://{MIRROR_HOST}/{network}/{version}/{name}")),
        }
    }
}

/// The page of a release, built from the signed version and never taken from
/// a server (upstream audit finding W-6).
pub fn release_page(version: &Version) -> String {
    format!("https://{GITHUB_HOST}/{GITHUB_REPOSITORY}/releases/tag/v{version}")
}

/// Reads the GitHub release list. The answer is untrusted: the only thing
/// taken from it is which strictly formed `v<version>` tags have both the
/// file `manifest_name` and its signature `signature_name`. The download URLs
/// are built here from the tag, never copied from the answer. Anything
/// unexpected is skipped. The newest releases come first, at most
/// [`MAX_CANDIDATES_PER_SOURCE`] of them.
fn github_candidates(body: &[u8], manifest_name: &str, signature_name: &str) -> Vec<Candidate> {
    let Ok(serde_json::Value::Array(releases)) = serde_json::from_slice(body) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for release in &releases {
        if found.len() == MAX_CANDIDATES_PER_SOURCE {
            break;
        }
        if release["draft"].as_bool() != Some(false) {
            continue;
        }
        let Some(tag) = release["tag_name"].as_str() else {
            continue;
        };
        let Some(version) = tag
            .strip_prefix('v')
            .and_then(|text| Version::parse(text).ok())
        else {
            continue;
        };
        let Some(assets) = release["assets"].as_array() else {
            continue;
        };
        let has = |name: &str| assets.iter().any(|a| a["name"].as_str() == Some(name));
        if !has(manifest_name) || !has(signature_name) {
            continue;
        }
        let base =
            format!("https://{GITHUB_HOST}/{GITHUB_REPOSITORY}/releases/download/v{version}");
        found.push(Candidate {
            manifest: url(format!("{base}/{manifest_name}")),
            signature: url(format!("{base}/{signature_name}")),
        });
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::{MemoryTransport, Route};

    #[test]
    fn key_records_are_offered_next_to_manifests() {
        let transport = MemoryTransport::new();
        let timeout = Duration::from_secs(5);
        let cache = fetch::ConditionalCache::new();
        // The mirror: fixed addresses, no request to learn them.
        let mirror = Source::Mirror
            .offers(&transport, Network::Testnet, timeout, &cache)
            .unwrap();
        assert!(transport.requests().is_empty());
        assert_eq!(mirror.manifests.len(), 1);
        assert_eq!(
            mirror.manifests[0].manifest.to_string(),
            "https://updates.qubiqoin.org/testnet/latest.manifest"
        );
        assert_eq!(mirror.key_records.len(), 1);
        assert_eq!(
            mirror.key_records[0].manifest.to_string(),
            "https://updates.qubiqoin.org/qubiqoin-release-key.rotation"
        );
        assert_eq!(
            mirror.key_records[0].signature.to_string(),
            "https://updates.qubiqoin.org/qubiqoin-release-key.rotation.sig"
        );
        // GitHub: one list request tells both. A key record is taken only
        // from a release that has the record and its signature.
        let record = KEY_RECORD_NAME;
        let record_sig = key_record_signature_name();
        let list = serde_json::json!([
            release("v1.3.0", false, &[M, S, record, &record_sig]),
            release("v1.2.0", false, &[M, S, record]),
            release("v1.1.0", true, &[record, &record_sig]),
            release("v1.0.0", false, &[record, &record_sig]),
        ]);
        transport.route(
            "https://api.github.com/repos/qubiqoin/qubiqoin/releases?per_page=5",
            Route::Body(list.to_string().into_bytes()),
        );
        let github = Source::GitHubReleases
            .offers(&transport, Network::Testnet, timeout, &cache)
            .unwrap();
        assert_eq!(transport.requests().len(), 1);
        assert_eq!(github.manifests.len(), 2);
        let records: Vec<String> = github
            .key_records
            .iter()
            .map(|c| {
                assert_eq!(c.signature.to_string(), format!("{}.sig", c.manifest));
                c.manifest.to_string()
            })
            .collect();
        assert_eq!(
            records,
            [
                "https://github.com/qubiqoin/qubiqoin/releases/download/v1.3.0/qubiqoin-release-key.rotation",
                "https://github.com/qubiqoin/qubiqoin/releases/download/v1.0.0/qubiqoin-release-key.rotation",
            ]
        );
    }

    fn release(tag: &str, draft: bool, assets: &[&str]) -> serde_json::Value {
        serde_json::json!({
            "tag_name": tag,
            "draft": draft,
            "html_url": "https://evil.example/not-used",
            "assets": assets.iter().map(|n| serde_json::json!({
                "name": n,
                "browser_download_url": format!("https://evil.example/{n}"),
            })).collect::<Vec<_>>(),
        })
    }

    const M: &str = "qubiqoin-testnet.manifest";
    const S: &str = "qubiqoin-testnet.manifest.sig";

    fn manifests(body: &[u8]) -> Vec<Candidate> {
        github_candidates(
            body,
            &manifest_asset_name(Network::Testnet),
            &signature_asset_name(Network::Testnet),
        )
    }

    fn candidates(list: serde_json::Value) -> Vec<String> {
        manifests(list.to_string().as_bytes())
            .into_iter()
            .map(|c| {
                assert_eq!(c.signature.to_string(), format!("{}.sig", c.manifest));
                c.manifest.to_string()
            })
            .collect()
    }

    #[test]
    fn github_list_yields_urls_built_from_strict_tags_only() {
        let list = serde_json::json!([
            release("v1.3.0", true, &[M, S]), // draft
            release(
                "v1.2.0",
                false,
                &["qubiqoin-mainnet.manifest", "qubiqoin-mainnet.manifest.sig"]
            ),
            release("v1.1.0", false, &[M]),            // no signature
            release("1.0.9", false, &[M, S]),          // tag without v
            release("v1.0.8/../../x", false, &[M, S]), // upstream finding M-9
            release("v01.0.7", false, &[M, S]),
            release("v1.0.6", false, &[S, M, "other.zip"]),
            release("v1.0.5-rc.1", false, &[M, S]),
        ]);
        assert_eq!(
            candidates(list),
            [
                "https://github.com/qubiqoin/qubiqoin/releases/download/v1.0.6/qubiqoin-testnet.manifest",
                "https://github.com/qubiqoin/qubiqoin/releases/download/v1.0.5-rc.1/qubiqoin-testnet.manifest",
            ]
        );
    }

    #[test]
    fn github_list_is_capped_and_garbage_is_ignored() {
        let many: Vec<_> = (0..10)
            .map(|i| release(&format!("v2.0.{i}"), false, &[M, S]))
            .collect();
        assert_eq!(
            candidates(serde_json::Value::Array(many)).len(),
            MAX_CANDIDATES_PER_SOURCE
        );
        for garbage in [
            &b""[..],
            b"not json",
            b"{}",
            b"null",
            b"[1, \"x\", null, {}, []]",
            b"[{\"tag_name\": 5, \"draft\": false}]",
            b"[{\"tag_name\": \"v1.0.0\", \"draft\": false, \"assets\": \"x\"}]",
            b"[{\"tag_name\": \"v1.0.0\", \"assets\": []}]",
            b"[{\"tag_name\": \"v1.0.0\", \"draft\": \"false\", \"assets\": []}]",
        ] {
            assert!(manifests(garbage).is_empty());
        }
        // A release without an explicit `draft: false` is not used.
        let mut no_flag = release("v1.0.0", false, &[M, S]);
        no_flag.as_object_mut().unwrap().remove("draft");
        assert!(candidates(serde_json::json!([no_flag])).is_empty());
    }

    #[test]
    fn urls_are_fixed_by_source_network_and_version() {
        let v = Version::parse("1.2.3").unwrap();
        assert_eq!(
            Source::GitHubReleases
                .asset_url(Network::Mainnet, &v, "QUBIQOIN-1.2.3-windows-x64-setup.exe")
                .to_string(),
            "https://github.com/qubiqoin/qubiqoin/releases/download/v1.2.3/QUBIQOIN-1.2.3-windows-x64-setup.exe"
        );
        assert_eq!(
            Source::Mirror
                .asset_url(Network::Devnet, &v, "qubiqoin_1.2.3_amd64.deb")
                .to_string(),
            "https://updates.qubiqoin.org/devnet/1.2.3/qubiqoin_1.2.3_amd64.deb"
        );
        assert_eq!(
            release_page(&v),
            "https://github.com/qubiqoin/qubiqoin/releases/tag/v1.2.3"
        );
        assert_eq!(
            manifest_asset_name(Network::Mainnet),
            "qubiqoin-mainnet.manifest"
        );
        assert_eq!(
            signature_asset_name(Network::Mainnet),
            "qubiqoin-mainnet.manifest.sig"
        );
        assert_eq!(KEY_RECORD_NAME, "qubiqoin-release-key.rotation");
        assert_eq!(
            key_record_signature_name(),
            "qubiqoin-release-key.rotation.sig"
        );
        assert_eq!(Source::defaults(), [Source::GitHubReleases, Source::Mirror]);
        assert!(Source::Mirror.redirect_hosts().is_empty());
        assert_eq!(Source::GitHubReleases.redirect_hosts(), GITHUB_ASSET_HOSTS);
    }
}
