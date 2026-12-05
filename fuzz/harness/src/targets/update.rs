//! `qubiqoin-update`: the release manifest, versions, URLs, asset names,
//! the detached signature and a whole update check against hostile servers.

use super::common::{Gen, text};
use crate::alloc::{self, Bound};
use crate::{prop, prop_eq};
use qubiqoin_crypto::pqdual::RELEASE_SIG_LEN;
use qubiqoin_update::manifest::{
    MAX_ASSETS, MAX_LIFETIME, MAX_MANIFEST_LEN, MAX_NAME_LEN, MIN_LIFETIME, Manifest,
    ManifestDocument, ManifestError, validate_asset_name,
};
use qubiqoin_update::testkit::{MemoryTransport, Route, test_only_public_key};
use qubiqoin_update::url::HttpsUrl;
use qubiqoin_update::{
    Accepted, MemorySequenceStore, Network, Platform, Source, UpdatePolicy, Updater, Version,
    verify_detached,
};
use std::cmp::Ordering;

fn networks() -> Vec<Network> {
    (0..=u8::MAX).filter_map(Network::from_id).collect()
}

fn platforms() -> Vec<Platform> {
    (0..=u8::MAX).filter_map(Platform::from_id).collect()
}

fn check_version(s: &str) {
    match Version::parse(s) {
        Ok(v) => {
            prop!(
                v.to_string() == s,
                "Version::parse accepted {s:?}, which prints as {v}"
            );
            prop!(
                Version::parse_tag(s).as_ref() == Ok(&v),
                "parse_tag refuses a canonical version"
            );
            prop!(
                Version::parse_tag(&format!("v{s}")).as_ref() == Ok(&v),
                "parse_tag refuses a version with one v"
            );
            prop!(
                Version::parse_tag(&format!("vv{s}")).is_err(),
                "parse_tag accepted two v"
            );
            prop!(
                s.parse::<Version>().as_ref() == Ok(&v),
                "FromStr and parse disagree"
            );
            prop!(
                v.cmp(&v) == Ordering::Equal,
                "a version is not equal to itself"
            );
            let release = Version::new(v.major(), v.minor(), v.patch());
            prop!(
                v.is_prerelease() == (v < release) && (v.is_prerelease() || v == release),
                "a pre-release is not below its release"
            );
        }
        Err(_) => {
            if let Some(rest) = s.strip_prefix('v') {
                prop!(
                    Version::parse_tag(s).is_ok() == Version::parse(rest).is_ok(),
                    "parse_tag and parse disagree about {s:?}"
                );
            } else {
                prop!(
                    Version::parse_tag(s).is_err(),
                    "parse_tag accepted what parse refuses"
                );
            }
        }
    }
}

fn check_url(s: &str) {
    match HttpsUrl::parse(s) {
        Ok(u) => {
            let shown = u.to_string();
            // The one normalisation: an explicit port 443 is dropped.
            match HttpsUrl::parse(&shown) {
                Ok(again) => prop!(again == u, "a printed URL parses to another URL"),
                Err(e) => panic!("PROPERTY VIOLATED: a printed URL does not parse: {e}"),
            }
            // Two normalisations only: an explicit port 443 is dropped and
            // an empty path becomes `/`.
            let authority_end = s
                .get(8..)
                .and_then(|r| r.find(['/', '?']))
                .map_or(s.len(), |i| i + 8);
            let (authority, tail) = s.split_at(authority_end);
            let authority = authority.strip_suffix(":443").unwrap_or(authority);
            let expected = if tail.starts_with('/') {
                format!("{authority}{tail}")
            } else {
                format!("{authority}/{tail}")
            };
            prop!(
                shown == expected,
                "HttpsUrl::parse changed {s:?} to {shown:?}"
            );
            prop!(
                !u.host().is_empty() && u.path().starts_with('/'),
                "host or path"
            );
            prop!(u.same_origin(&u), "same_origin");
            for location in [
                "/a/b",
                "https://example.org/x",
                "//evil.example/x",
                "http://example.org/",
                "x",
                "",
            ] {
                if let Ok(r) = u.resolve(location) {
                    prop!(
                        location.starts_with("https://") || r.same_origin(&u),
                        "a relative redirect left the origin"
                    );
                    prop!(
                        !location.starts_with("//") && !location.starts_with("http://"),
                        "resolve accepted {location:?}"
                    );
                }
            }
            let _ = u.resolve(s);
        }
        Err(_) => {}
    }
}

/// The manifest as `ManifestDocument::parse` must leave it (format 3 or 4).
fn check_manifest(m: &Manifest, bytes: &[u8]) {
    prop!(
        bytes.len() <= MAX_MANIFEST_LEN,
        "a manifest above the size limit parsed"
    );
    match ManifestDocument::parse(bytes).and_then(|d| d.encode()) {
        Ok(enc) => prop_eq!(
            enc.as_slice(),
            bytes,
            "ManifestDocument::parse accepted a non-canonical encoding (the signature covers the bytes, the updater acts on the parsed value)"
        ),
        Err(e) => panic!("PROPERTY VIOLATED: a parsed manifest does not encode: {e}"),
    }
    prop!(m.validate().is_ok(), "a parsed manifest fails validate()");
    prop!(m.sequence >= 1, "sequence 0 parsed");
    prop!(
        m.min_supported <= m.version,
        "min_supported above the release"
    );
    prop!((1..=MAX_ASSETS).contains(&m.assets.len()), "asset count");
    prop!(
        HttpsUrl::parse(&m.notes_url).is_ok(),
        "a notes URL that is not an https URL parsed"
    );
    let version = m.version.to_string();
    for (i, a) in m.assets.iter().enumerate() {
        prop!(
            validate_asset_name(&a.name).is_ok(),
            "an unsafe asset name parsed: {:?}",
            a.name
        );
        prop!(
            a.name.contains(&version),
            "an asset name without the version parsed"
        );
        prop!(a.length >= 1, "an empty asset parsed");
        prop!(m.asset_for(a.platform) == Some(a), "asset_for");
        for other in m.assets.iter().take(i) {
            prop!(other.platform.id() < a.platform.id(), "assets out of order");
            prop!(
                !other.name.eq_ignore_ascii_case(&a.name),
                "two assets with one file name"
            );
        }
        // A file name that is safe on every system: no separator, no
        // device name, no dot games.
        prop!(
            !a.name.contains(['/', '\\', ':'])
                && !a.name.contains("..")
                && !a.name.starts_with('.'),
            "an asset name that is not a plain file name parsed"
        );
        prop!(a.name.len() <= MAX_NAME_LEN, "asset name length");
    }
}

/// `Manifest::parse`, `Version::parse`, `HttpsUrl::parse` and
/// `validate_asset_name` on raw input.
pub fn update_manifest(data: &[u8]) {
    let (res, used) = alloc::measured(|| Manifest::parse(data));
    alloc::check("Manifest::parse", data.len(), used, Bound::new(8, 4096));
    match res {
        Ok(m) => check_manifest(&m, data),
        Err(ManifestError::TooLarge) => prop!(
            data.len() > MAX_MANIFEST_LEN,
            "TooLarge for a small manifest"
        ),
        Err(_) => {}
    }
    let s = text(data);
    check_version(&s);
    check_url(&s);
    if validate_asset_name(&s).is_ok() {
        prop!(
            s.is_ascii() && !s.is_empty() && s.len() <= MAX_NAME_LEN,
            "validate_asset_name accepted {s:?}"
        );
        let upper = s.to_ascii_uppercase();
        let stem = upper.split('.').next().unwrap_or("");
        prop!(
            !["CON", "PRN", "AUX", "NUL"].contains(&stem),
            "a Windows device name is a valid asset name: {s:?}"
        );
    }
    for line in s.lines().take(8) {
        check_version(line);
        check_url(line);
    }
    // Two versions from the input: the order is total and consistent.
    if let Some((a, b)) = s.split_once(' ')
        && let (Ok(a), Ok(b)) = (Version::parse(a), Version::parse(b))
    {
        prop!(
            a.cmp(&b) == b.cmp(&a).reverse(),
            "version order is not antisymmetric"
        );
        prop!(
            (a == b) == (a.cmp(&b) == Ordering::Equal),
            "version equality and order disagree"
        );
    }

    // A manifest built in memory.
    let mut g = Gen::new(data);
    let nets = networks();
    let plats = platforms();
    let version = Version::new(u32::from(g.u8()), u32::from(g.u8()), u32::from(g.u16()));
    let min_supported = if g.chance(7, 8) {
        Version::new(0, 0, u32::from(g.u8() % 2))
    } else {
        Version::new(u32::from(g.u8()), u32::from(g.u8()), 0)
    };
    let n_assets = g.range(0, plats.len().min(4));
    let mut chosen: Vec<Platform> = plats.iter().copied().take(n_assets).collect();
    if g.chance(1, 8) {
        chosen.reverse();
    }
    let assets = chosen
        .iter()
        .enumerate()
        .map(|(i, p)| qubiqoin_update::Asset {
            platform: *p,
            name: if g.chance(7, 8) {
                format!("qubiqoin-{version}-{i}.bin")
            } else {
                String::from_utf8_lossy(&g.bytes(20)).into_owned()
            },
            length: if g.chance(7, 8) {
                u64::from(g.u32()) + 1
            } else {
                g.u64()
            },
            sha256: g.hash(),
            sha3_256: g.hash(),
        })
        .collect();
    let m = Manifest {
        network: nets
            .get(g.range(0, nets.len().max(1) - 1))
            .copied()
            .unwrap_or(Network::Devnet),
        version,
        min_supported,
        sequence: g.u64(),
        created: g.u64(),
        lifetime: if g.chance(7, 8) {
            MIN_LIFETIME + g.u32() % (MAX_LIFETIME - MIN_LIFETIME + 1)
        } else {
            g.u32()
        },
        mandatory: g.bool(),
        notes_url: if g.chance(7, 8) {
            "https://qubiqoin.com/releases/notes".to_string()
        } else {
            String::from_utf8_lossy(&g.bytes(40)).into_owned()
        },
        assets,
    };
    match (m.validate(), m.encode()) {
        (Ok(()), Ok(bytes)) => match Manifest::parse(&bytes) {
            Ok(d) => {
                prop_eq!(&d, &m, "parse(encode(manifest)) != manifest");
                check_manifest(&d, &bytes);
            }
            Err(e) => panic!("PROPERTY VIOLATED: a valid manifest does not parse: {e}"),
        },
        (Err(_), Err(_)) => {}
        (Ok(()), Err(e)) => prop!(
            e == ManifestError::TooLarge,
            "a valid manifest does not encode: {e}"
        ),
        (Err(e), Ok(_)) => panic!("PROPERTY VIOLATED: an invalid manifest was encoded: {e}"),
    }
}

/// The update check: every URL the updater asks for is answered from the
/// input (`u16 manifest length | manifest | u16 list length | release list
/// JSON | signature`). Nothing is accepted unless the TEST release key
/// signed exactly the manifest bytes.
pub fn update_check(data: &[u8]) {
    let mut g = Gen::new(data);
    let m_len = usize::from(g.u16()).min(MAX_MANIFEST_LEN + 2);
    let manifest: Vec<u8> =
        g.u.bytes(m_len.min(g.u.len()))
            .map(<[u8]>::to_vec)
            .unwrap_or_default();
    let l_len = usize::from(g.u16());
    let list: Vec<u8> =
        g.u.bytes(l_len.min(g.u.len()))
            .map(<[u8]>::to_vec)
            .unwrap_or_default();
    let signature = g.rest();

    // The detached signature on its own.
    let key = test_only_public_key();
    let signed = verify_detached(&key, &manifest, &signature);
    prop!(
        !signed || signature.len() == RELEASE_SIG_LEN,
        "a signature of {} bytes verified",
        signature.len()
    );
    if signed {
        let mut other = manifest.clone();
        other.push(0);
        prop!(
            !verify_detached(&key, &other, &signature),
            "the signature does not cover the whole manifest"
        );
        if let Some(cut) = signature.get(..signature.len() - 1) {
            prop!(
                !verify_detached(&key, &manifest, cut),
                "a cut signature verified"
            );
        }
    }
    let parsed = Manifest::parse(&manifest);

    let nets = networks();
    let plats = platforms();
    let network = parsed
        .as_ref()
        .map(|m| m.network)
        .unwrap_or_else(|_| nets.last().copied().unwrap_or(Network::Devnet));
    let platform = parsed
        .as_ref()
        .ok()
        .and_then(|m| m.assets.first().map(|a| a.platform))
        .or_else(|| plats.first().copied())
        .unwrap_or(Platform::LinuxX64Tar);
    let current = Version::new(0, 0, 0);
    let transport = MemoryTransport::new();
    let store = MemorySequenceStore::new(Accepted::default());
    let updater = Updater::new(transport.clone(), &store);
    let sources = Source::defaults();
    // Three rounds: every URL asked for so far gets an answer from the
    // input, which makes the updater ask for more.
    let mut accepted = None;
    for _ in 0..3 {
        let report = match updater.check_detailed(&current, network, platform, &sources) {
            Ok(r) => r,
            Err(e) => {
                // The TEST key is refused on mainnet, whatever is served.
                prop!(
                    !qubiqoin_update::updates_available_on(network),
                    "the update check failed with {e}"
                );
                return;
            }
        };
        if let Some(release) = report.release {
            accepted = Some(release);
            break;
        }
        for url in transport.requests() {
            let body = if url.ends_with(".sig") {
                signature.clone()
            } else if url.ends_with(".manifest") {
                manifest.clone()
            } else {
                list.clone()
            };
            transport.route(&url, Route::Body(body));
        }
    }
    match accepted {
        Some(release) => {
            prop!(
                signed,
                "a release was accepted without a valid signature of the release key"
            );
            let m = match &parsed {
                Ok(m) => m,
                Err(e) => panic!(
                    "PROPERTY VIOLATED: a release was accepted from a manifest that does not parse: {e}"
                ),
            };
            prop_eq!(
                release.manifest(),
                m,
                "the accepted release is not the signed manifest"
            );
            prop!(
                release.network() == network,
                "a release for another network was accepted"
            );
            prop!(
                *release.version() > current,
                "a release that is not newer was accepted"
            );
            prop!(
                release.asset().platform == platform,
                "the asset of another platform was chosen"
            );
            prop!(release.sequence() >= 1, "sequence");
            // Rollback protection: the same manifest is not accepted as new
            // again, and nothing with a lower sequence ever is.
            let again = updater.check(&current, network, platform, &sources);
            if let Ok(Some(r)) = again {
                prop!(
                    r.sequence() >= release.sequence(),
                    "the accepted sequence went back"
                );
            }
            let decision = UpdatePolicy::NotifyOnly.decide(Some(&release));
            prop!(
                decision.newer_version_exists(),
                "the policy does not see the accepted release"
            );
        }
        None => {
            // Not accepting is always allowed; but a manifest that was not
            // signed must never have raised the stored sequence.
            if !signed {
                use qubiqoin_update::SequenceStore;
                prop!(
                    store.load() == Ok(Accepted::default()),
                    "an unsigned manifest changed the stored sequence"
                );
            }
        }
    }
    prop!(
        transport.body_bytes_read()
            <= 16 * (MAX_MANIFEST_LEN as u64 + RELEASE_SIG_LEN as u64) + 8 * (2 << 20),
        "the updater read {} bytes of answers",
        transport.body_bytes_read()
    );
}
