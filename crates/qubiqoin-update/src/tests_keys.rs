//! Scenario tests of expiry, freshness, the sequence rule across everything a
//! check sees, and key records (rotation and revocation of the release key by
//! the root key).
//!
//! Every key here is a public TEST key of `testkit`; anyone can sign with
//! them. The clock is a test clock: nothing depends on the day the tests run.

use crate::check::{FreshnessState, Rejection};
use crate::fetch::FetchError;
use crate::manifest::{DEFAULT_LIFETIME, MAX_LIFETIME, MIN_LIFETIME, Manifest, Network};
use crate::rotation::{KeyAction, KeyRecord, KeyRecordError};
use crate::source::{KEY_RECORD_NAME, Source, key_record_signature_name};
use crate::state::{
    Accepted, FileSequenceStore, MemorySequenceStore, SequenceStore, StateError, StoredKey,
    UpdateRecord,
};
use crate::testkit::{
    MemoryTransport, Route, TEST_ONLY_OTHER_SEED, TEST_ONLY_RELEASE_SEED, TEST_ONLY_ROOT_SEED,
    TestClock, test_only_other_public_key, test_only_public_key, test_only_root_public_key,
};
use crate::tests::{
    GITHUB_LIST, ISSUED, NOW, WINDOWS, World, manifest, mirror_manifest_url, release_1_1,
    release_1_2, sign, sign_with, signed, v,
};
use crate::trust::TrustRoot;
use crate::{STALE_AFTER, UpdateError, Updater, digest};

const DAY: u64 = 86_400;
const LIFETIME: u64 = DEFAULT_LIFETIME as u64;
const MIRROR_RECORD: &str = "https://updates.qubiqoin.org/qubiqoin-release-key.rotation";

fn replace_record(epoch: u64) -> KeyRecord {
    KeyRecord {
        epoch,
        created: ISSUED,
        action: KeyAction::Replace(test_only_other_public_key()),
    }
}

fn revoke_record(epoch: u64) -> KeyRecord {
    KeyRecord {
        epoch,
        created: ISSUED,
        action: KeyAction::Revoke,
    }
}

/// `(record bytes, signature by the TEST root key)`.
fn root_signed(record: &KeyRecord) -> (Vec<u8>, Vec<u8>) {
    let bytes = record.encode().unwrap();
    let signature = sign_with(&TEST_ONLY_ROOT_SEED, &bytes);
    (bytes, signature)
}

/// A manifest signed by the second TEST key: the release key after a rotation.
fn signed_by_next_key(m: &Manifest) -> (Vec<u8>, Vec<u8>) {
    let bytes = m.encode().unwrap();
    let signature = sign_with(&TEST_ONLY_OTHER_SEED, &bytes);
    (bytes, signature)
}

impl World {
    fn mirror_key_record(&self, record: &[u8], signature: &[u8]) {
        self.transport
            .route(MIRROR_RECORD, Route::Body(record.to_vec()));
        self.transport.route(
            &format!("{MIRROR_RECORD}.sig"),
            Route::Body(signature.to_vec()),
        );
    }

    fn publish_key_record(&self, record: &KeyRecord) {
        let (bytes, signature) = root_signed(record);
        self.mirror_key_record(&bytes, &signature);
    }

    fn check(&self, current: &str) -> Result<crate::CheckReport, UpdateError> {
        self.updater()
            .check_detailed(&v(current), Network::Testnet, WINDOWS, &Source::defaults())
    }

    fn state(&self) -> FreshnessState {
        self.updater().freshness().unwrap().state
    }

    fn record(&self) -> UpdateRecord {
        self.store.load_record().unwrap()
    }
}

// ------------------------------------------------------------------- expiry

/// Audit finding QBQ-S-3: a manifest is believed only until its issue time
/// plus its lifetime.
#[test]
fn an_expired_manifest_is_refused() {
    let world = World::new();
    let (m, bytes, signature) = release_1_1();
    world.mirror(Network::Testnet, &bytes, &signature);
    let expires = m.created + LIFETIME;
    assert_eq!(m.expires(), expires);

    // One second before the expiry: accepted.
    world.clock.set(expires - 1);
    let release = world.report("1.0.0").release.expect("not expired yet");
    assert_eq!(release.expires(), expires);
    // At the expiry and after it: refused, by the wallet that has seen it
    // before and by one that has not.
    let new_wallet = World::new();
    new_wallet.mirror(Network::Testnet, &bytes, &signature);
    for (wallet, now) in [
        (&world, expires),
        (&world, expires + 1),
        (&world, expires + 400 * DAY),
        (&new_wallet, expires),
    ] {
        wallet.clock.set(now);
        assert_eq!(
            wallet.mirror_reason("1.0.0"),
            Rejection::Expired { expired: expires },
            "at {now}"
        );
        let report = wallet.report("1.0.0");
        assert_eq!(
            report.signed_manifests, 1,
            "it is signed, and it is expired"
        );
        // It was still seen: nothing older can come back.
        assert_eq!(wallet.store.load().unwrap().sequence, 2);
    }
    assert_eq!(
        Rejection::Expired { expired: expires }.to_string(),
        "the manifest expired on 2027-02-14 08:00 UTC"
    );
}

#[test]
fn the_lifetime_is_signed_and_bounded() {
    // The shortest and the longest lifetime a manifest can have.
    for (lifetime, ok_at, expired_at) in [
        (MIN_LIFETIME, ISSUED + 3600, ISSUED + 3602),
        (MAX_LIFETIME, ISSUED + 90 * DAY, ISSUED + 90 * DAY + 2),
    ] {
        let mut m = manifest("1.1.0", 2);
        m.lifetime = lifetime;
        let (bytes, signature) = signed(&m);
        let world = World::new();
        world.mirror(Network::Testnet, &bytes, &signature);
        world.clock.set(ok_at);
        assert!(world.report("1.0.0").release.is_some(), "{lifetime}");
        world.clock.set(expired_at);
        assert!(matches!(
            world.mirror_reason("1.0.0"),
            Rejection::Expired { .. }
        ));
    }
    // A lifetime outside the bounds cannot be encoded, and a validly signed
    // byte string that carries one is refused as malformed: the key holder
    // cannot issue a manifest that is believed for longer than 90 days.
    let mut m = manifest("1.1.0", 2);
    m.lifetime = MAX_LIFETIME + 1;
    assert!(m.encode().is_err());
    let bytes = m.encode_unchecked();
    let signature = sign(&bytes);
    let world = World::new();
    world.mirror(Network::Testnet, &bytes, &signature);
    assert_eq!(
        world.mirror_reason("1.0.0"),
        Rejection::Malformed(crate::ManifestError::Lifetime)
    );
    // Changing the lifetime of a signed manifest breaks its signature.
    let (_, mut bytes, signature) = release_1_1();
    assert_eq!(bytes[50..54], DEFAULT_LIFETIME.to_le_bytes());
    bytes[50..54].copy_from_slice(&MAX_LIFETIME.to_le_bytes());
    assert!(Manifest::parse(&bytes).is_ok());
    let world = World::new();
    world.mirror(Network::Testnet, &bytes, &signature);
    assert_eq!(world.mirror_reason("1.0.0"), Rejection::BadSignature);
}

/// A wallet whose clock is behind must still be able to update: an issue
/// time in the future is not a reason to refuse.
#[test]
fn a_manifest_issued_after_the_wallets_clock_is_accepted() {
    let world = World::new();
    let (_, bytes, signature) = release_1_1();
    world.mirror(Network::Testnet, &bytes, &signature);
    world.clock.set(ISSUED - 5 * 365 * DAY);
    assert!(world.report("1.0.0").release.is_some());
    assert_eq!(world.state(), FreshnessState::Fresh);
    // The issue time it saw does not run ahead of its own clock.
    assert_eq!(world.record().newest_created, ISSUED - 5 * 365 * DAY);
}

/// Setting the clock back does not make an expired manifest current again:
/// the newest issue time ever seen under a valid signature is a floor for
/// "now".
#[test]
fn a_clock_that_was_set_back_does_not_revive_an_expired_manifest() {
    let world = World::new();
    let (old, old_bytes, old_signature) = release_1_1();
    // A later release, issued 40 days after the first one expired.
    let mut newer = manifest("1.2.0", 3);
    newer.created = old.expires() + 40 * DAY;
    let (newer_bytes, newer_signature) = signed(&newer);

    // The wallet sees the later release with a correct clock.
    world.clock.set(newer.created + DAY);
    world.mirror(Network::Testnet, &newer_bytes, &newer_signature);
    assert!(world.report("1.0.0").release.is_some());
    assert_eq!(world.record().newest_created, newer.created);

    // An attacker sets the clock back to a day on which the first release
    // was current and serves it. The sequence rule refuses it ...
    world.clock.set(NOW);
    world.mirror(Network::Testnet, &old_bytes, &old_signature);
    assert_eq!(
        world.mirror_reason("1.0.0"),
        Rejection::SequenceNotNewer {
            offered: 2,
            accepted: 3
        }
    );
    // ... and so would the expiry rule, for a manifest the sequence rule
    // lets through: the same later release, re-served after the clock was
    // put back, is judged at the remembered time, not at the clock's.
    let mut short = manifest("1.3.0", 4);
    short.created = newer.created - 10 * DAY;
    short.lifetime = MIN_LIFETIME;
    let (short_bytes, short_signature) = signed(&short);
    world.mirror(Network::Testnet, &short_bytes, &short_signature);
    world.clock.set(short.created + 60);
    assert_eq!(
        world.mirror_reason("1.0.0"),
        Rejection::Expired {
            expired: short.expires()
        },
        "by the clock it would be current; by what the wallet has seen it is not"
    );
    let freshness = world.updater().freshness().unwrap();
    assert_eq!(freshness.now, newer.created);
}

// ---------------------------------------------------------------- freshness

/// Audit finding QBQ-S-3: the wallet is told when it has not been able to
/// obtain a current manifest, instead of silently reporting "up to date".
#[test]
fn freshness_follows_what_the_checks_obtain() {
    let world = World::new();
    // Nothing checked yet.
    let before = world.updater().freshness().unwrap();
    assert_eq!(before.state, FreshnessState::Unknown);
    assert_eq!((before.last_fresh, before.fresh_until), (None, None));
    assert_eq!(before.warning(), None);
    assert!(!before.is_stale());

    // A check that reaches no source: still unknown, but the first attempt
    // is remembered.
    assert!(world.report("1.0.0").release.is_none());
    assert_eq!(world.state(), FreshnessState::Unknown);
    assert_eq!(world.record().first_check, NOW);
    // Seven days of that: still within the stated period. One second more:
    // stale, although no manifest was ever seen.
    world.clock.set(NOW + STALE_AFTER.as_secs());
    assert_eq!(world.state(), FreshnessState::Unknown);
    world.clock.advance(1);
    let never = world.updater().freshness().unwrap();
    assert_eq!(never.state, FreshnessState::Stale);
    let warning = never.warning().unwrap();
    assert!(
        warning.starts_with(
            "This wallet has not been able to obtain signed release information for more than 7 days."
        ),
        "{warning}"
    );
    assert!(warning.contains("security fixes"), "{warning}");

    // A current manifest arrives.
    let (m, bytes, signature) = release_1_1();
    world.mirror(Network::Testnet, &bytes, &signature);
    let at = world.clock.now();
    assert!(world.report("1.0.0").release.is_some());
    let fresh = world.updater().freshness().unwrap();
    assert_eq!(fresh.state, FreshnessState::Fresh);
    assert_eq!(fresh.last_fresh, Some(at));
    assert_eq!(fresh.fresh_until, Some(m.expires()));
    assert_eq!(fresh.warning(), None);

    // The wallet is updated to 1.1.0. The same manifest is no update any
    // more, and it still tells the wallet that its picture is current.
    world.clock.advance(3 * DAY);
    let report = world.report("1.1.0");
    assert!(report.release.is_none());
    assert_eq!(
        report.rejections.last().unwrap().reason,
        Rejection::NotNewer {
            offered: v("1.1.0")
        }
    );
    let fresh = world.updater().freshness().unwrap();
    assert_eq!(fresh.state, FreshnessState::Fresh);
    assert_eq!(fresh.last_fresh, Some(at + 3 * DAY));

    // The sources go silent (or are cut off). Seven days later: stale.
    world
        .transport
        .route(&mirror_manifest_url(Network::Testnet), Route::Unreachable);
    world.clock.advance(STALE_AFTER.as_secs());
    assert!(world.report("1.1.0").release.is_none());
    assert_eq!(world.state(), FreshnessState::Fresh);
    world.clock.advance(1);
    assert!(world.report("1.1.0").release.is_none());
    let stale = world.updater().freshness().unwrap();
    assert_eq!(stale.state, FreshnessState::Stale);
    let warning = stale.warning().unwrap();
    assert!(
        warning.starts_with("This wallet has not been able to confirm the newest release since"),
        "{warning}"
    );
    assert!(warning.contains("(7 days)"), "{warning}");

    // The source comes back: fresh again.
    world.mirror(Network::Testnet, &bytes, &signature);
    assert!(world.report("1.1.0").release.is_none());
    assert_eq!(world.state(), FreshnessState::Fresh);
}

/// The freeze attack of audit finding QBQ-S-3, from the wallet's side: every
/// source keeps serving the manifest of the day the attack began. The wallet
/// accepts nothing from it once it has expired, and says so.
#[test]
fn a_frozen_source_makes_the_wallet_stale_when_its_manifest_expires() {
    let world = World::new();
    let (m, bytes, signature) = release_1_1();
    world.mirror(Network::Testnet, &bytes, &signature);
    world.github(Network::Testnet, &[("1.1.0", &bytes, &signature)]);
    // The wallet runs 1.1.0 and checks every day; the frozen manifest keeps
    // it "fresh" until the day it expires.
    let mut day = NOW;
    while day < m.expires() {
        world.clock.set(day);
        let report = world.report("1.1.0");
        assert!(report.release.is_none());
        assert_eq!(report.signed_manifests, 2);
        assert_eq!(world.state(), FreshnessState::Fresh, "day {day}");
        day += DAY;
    }
    world.clock.set(m.expires());
    let report = world.report("1.1.0");
    assert!(report.release.is_none());
    // The check still counts two signed manifests: counting alone would read
    // as "up to date".
    assert_eq!(report.signed_manifests, 2);
    assert!(
        report
            .rejections
            .iter()
            .all(|r| matches!(r.reason, Rejection::Expired { .. }))
    );
    let stale = world.updater().freshness().unwrap();
    assert_eq!(stale.state, FreshnessState::Stale);
    let warning = stale.warning().unwrap();
    assert!(
        warning.starts_with(
            "The newest release information this wallet has received expired on 2027-02-14 08:00 UTC"
        ),
        "{warning}"
    );
    // The project re-issues the release (same files, next sequence number,
    // new issue time) and the wallet reaches it: fresh again, still no
    // update to install.
    let mut reissued = manifest("1.1.0", 3);
    reissued.created = m.expires() - DAY;
    let (bytes, signature) = signed(&reissued);
    world.mirror(Network::Testnet, &bytes, &signature);
    assert!(world.report("1.1.0").release.is_none());
    assert_eq!(world.state(), FreshnessState::Fresh);
    assert_eq!(world.store.load().unwrap().sequence, 3);
}

#[test]
fn freshness_survives_a_restart_and_is_not_known_without_a_key() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("update-state");
    let transport = MemoryTransport::new();
    let (m, bytes, signature) = release_1_1();
    transport.route(&mirror_manifest_url(Network::Testnet), Route::Body(bytes));
    transport.route(
        &format!("{}.sig", mirror_manifest_url(Network::Testnet)),
        Route::Body(signature),
    );
    let wallet = |now: u64| {
        Updater::with_trust_root(
            Some(TrustRoot::test_only()),
            &transport,
            FileSequenceStore::new(&path),
        )
        .with_test_only_clock(TestClock::at(now))
    };
    assert!(
        wallet(NOW)
            .check(&v("1.0.0"), Network::Testnet, WINDOWS, &[Source::Mirror])
            .unwrap()
            .is_some()
    );
    // A restarted wallet knows without asking anybody.
    let before = transport.requests().len();
    let fresh = wallet(NOW + DAY).freshness().unwrap();
    assert_eq!(fresh.state, FreshnessState::Fresh);
    assert_eq!(fresh.last_fresh, Some(NOW));
    assert_eq!(fresh.fresh_until, Some(m.expires()));
    assert_eq!(
        wallet(NOW + 8 * DAY).freshness().unwrap().state,
        FreshnessState::Stale
    );
    assert_eq!(
        wallet(m.expires()).freshness().unwrap().state,
        FreshnessState::Stale
    );
    assert_eq!(transport.requests().len(), before, "no request");
    // A build without a release key has nothing to say.
    let keyless = Updater::with_trust_root(None, &transport, FileSequenceStore::new(&path));
    assert_eq!(keyless.freshness(), Err(UpdateError::NoTrustRoot));
}

// ------------------------------------------------------- the sequence rule

/// Audit finding QBQ-S-10: a higher sequence number that is seen under a
/// valid signature withdraws everything below it, whether or not this wallet
/// can use the manifest that carries it.
#[test]
fn a_seen_sequence_withdraws_everything_below_it() {
    let (_, old_bytes, old_signature) = release_1_1();
    // Two manifests with sequence 3 that a Windows wallet on the final
    // release 1.0.0 cannot use: no file for it, not newer. (A pre-release is
    // not on its channel at all: see the next test.)
    let mut no_windows = manifest("1.2.0", 3);
    no_windows.assets.remove(0);
    let not_newer = manifest("1.0.0", 3);
    for (unusable, why) in [
        (no_windows, Rejection::NoAssetForPlatform),
        (
            not_newer,
            Rejection::NotNewer {
                offered: v("1.0.0"),
            },
        ),
    ] {
        let (bytes, signature) = signed(&unusable);
        let world = World::new();
        // The same check sees both; the older one is listed second.
        world.github(
            Network::Testnet,
            &[
                (&unusable.version.to_string(), &bytes, &signature),
                ("1.1.0", &old_bytes, &old_signature),
            ],
        );
        let report = world.report("1.0.0");
        assert!(report.release.is_none(), "{why:?}");
        assert_eq!(report.signed_manifests, 2);
        let reasons: Vec<&Rejection> = report.rejections.iter().map(|r| &r.reason).collect();
        assert!(reasons.contains(&&why), "{reasons:?}");
        assert!(
            reasons.contains(&&Rejection::SequenceNotNewer {
                offered: 2,
                accepted: 3
            }),
            "{reasons:?}"
        );
        assert_eq!(
            world.store.load().unwrap(),
            Accepted {
                sequence: 3,
                manifest_digest: Some(digest::sha3_256(&bytes)),
            }
        );
        // The unusable manifest is current, so the wallet is fresh: it knows
        // that the release line has moved on.
        assert_eq!(world.state(), FreshnessState::Fresh);
        // Later the sources serve only the older release: still refused.
        let later = World {
            transport: MemoryTransport::new(),
            store: MemorySequenceStore::new(world.store.load().unwrap()),
            clock: TestClock::at(NOW),
        };
        later.mirror(Network::Testnet, &old_bytes, &old_signature);
        assert_eq!(
            later.mirror_reason("1.0.0"),
            Rejection::SequenceNotNewer {
                offered: 2,
                accepted: 3
            }
        );
    }
}

/// A beta manifest with a higher sequence number is not part of a stable
/// wallet's release line: it neither offers the pre-release nor withdraws the
/// stable release below it, and it does not count as current information.
/// A wallet on a pre-release follows both channels in one sequence line.
#[test]
fn a_beta_manifest_never_withdraws_a_stable_release() {
    let (_, stable_bytes, stable_signature) = release_1_1();
    let beta = manifest("1.2.0-rc.1", 3);
    let (beta_bytes, beta_signature) = signed(&beta);
    let publish = |world: &World| {
        world.github(
            Network::Testnet,
            &[
                ("1.2.0-rc.1", &beta_bytes, &beta_signature),
                ("1.1.0", &stable_bytes, &stable_signature),
            ],
        );
    };

    let stable_wallet = World::new();
    publish(&stable_wallet);
    let report = stable_wallet.report("1.0.0");
    assert_eq!(report.release.unwrap().version(), &v("1.1.0"));
    assert_eq!(report.signed_manifests, 2);
    assert!(report.rejections.iter().any(|r| r.reason
        == Rejection::PrereleaseNotOffered {
            offered: v("1.2.0-rc.1")
        }));
    assert_eq!(stable_wallet.store.load().unwrap().sequence, 2);
    assert_eq!(stable_wallet.state(), FreshnessState::Fresh);

    let beta_wallet = World::new();
    publish(&beta_wallet);
    let report = beta_wallet.report("1.0.0-rc.1");
    assert_eq!(report.release.unwrap().version(), &v("1.2.0-rc.1"));
    assert_eq!(beta_wallet.store.load().unwrap().sequence, 3);
}

/// Audit finding QBQ-S-3, honest reporting: a wallet whose first check sees
/// only an expired manifest is stale at once. It must not say "newest
/// release" because one validly signed, but old, manifest arrived.
#[test]
fn a_first_check_that_sees_only_an_expired_manifest_is_stale() {
    let world = World::new();
    let (m, bytes, signature) = release_1_1();
    world.mirror(Network::Testnet, &bytes, &signature);
    world.clock.set(m.expires() + DAY);
    let report = world.report("1.0.0");
    assert!(report.release.is_none());
    assert_eq!(report.signed_manifests, 1);
    let freshness = world.updater().freshness().unwrap();
    assert_eq!(freshness.state, FreshnessState::Stale);
    assert_eq!(freshness.last_fresh, None);
    assert_eq!(freshness.fresh_until, Some(m.expires()));
    let warning = freshness.warning().unwrap();
    assert!(
        warning.contains("expired on 2027-02-14 08:00 UTC"),
        "{warning}"
    );
}

/// Two different manifests with one sequence number (an operator mistake,
/// audit finding QBQ-S-21): a wallet takes the first it sees and never the
/// other.
#[test]
fn two_manifests_with_one_sequence_number_never_both() {
    let (first_bytes, first_signature) = signed(&manifest("1.1.0", 2));
    let (second_bytes, second_signature) = signed(&manifest("1.1.1", 2));
    let world = World::new();
    world.github(
        Network::Testnet,
        &[("1.1.0", &first_bytes, &first_signature)],
    );
    world.mirror(Network::Testnet, &second_bytes, &second_signature);
    let report = world.report("1.0.0");
    assert_eq!(report.release.unwrap().version(), &v("1.1.0"));
    assert_eq!(
        report.rejections,
        [crate::SourceRejection {
            source: Source::Mirror,
            reason: Rejection::SequenceNotNewer {
                offered: 2,
                accepted: 2
            },
        }]
    );
    // And never afterwards.
    world.transport.remove(GITHUB_LIST);
    assert_eq!(
        world.mirror_reason("1.0.0"),
        Rejection::SequenceNotNewer {
            offered: 2,
            accepted: 2
        }
    );
}

/// A store that only has the two old methods still gives rollback
/// protection; it cannot follow a key record.
#[test]
fn a_store_with_the_two_old_methods_still_protects_against_rollback() {
    struct Legacy(std::sync::Mutex<Accepted>);
    impl SequenceStore for Legacy {
        fn load(&self) -> Result<Accepted, StateError> {
            Ok(*self.0.lock().unwrap())
        }
        fn store(&self, accepted: &Accepted) -> Result<(), StateError> {
            *self.0.lock().unwrap() = *accepted;
            Ok(())
        }
    }
    let world = World::new();
    let store = Legacy(Default::default());
    let wallet = || {
        Updater::with_trust_root(Some(TrustRoot::test_only()), &world.transport, &store)
            .with_test_only_clock(world.clock.clone())
    };
    let check = || wallet().check(&v("1.0.0"), Network::Testnet, WINDOWS, &[Source::Mirror]);
    let (_, new_bytes, new_signature) = release_1_2();
    let (_, old_bytes, old_signature) = release_1_1();
    world.mirror(Network::Testnet, &new_bytes, &new_signature);
    assert_eq!(check().unwrap().unwrap().sequence(), 3);
    world.mirror(Network::Testnet, &old_bytes, &old_signature);
    assert!(check().unwrap().is_none());
    assert_eq!(store.load().unwrap().sequence, 3);
    // A key record needs a store that can keep it: the check fails rather
    // than forget the new key.
    world.publish_key_record(&replace_record(1));
    assert_eq!(
        check().unwrap_err(),
        UpdateError::State(StateError::KeyNotSupported)
    );
}

// --------------------------------------------------------------- key records

/// Rotation: the root key replaces the release key. From the moment a wallet
/// has seen the record it verifies manifests with the new key only.
#[test]
fn rotation_replaces_the_release_key() {
    let world = World::new();
    let (_, old_bytes, old_signature) = release_1_1();
    world.mirror(Network::Testnet, &old_bytes, &old_signature);
    assert!(world.report("1.0.0").release.is_some());
    assert_eq!(world.record().key_epoch, 0);

    // The project rotates: a key record, and the next release signed by the
    // next key.
    let (record_bytes, record_signature) = root_signed(&replace_record(1));
    world.mirror_key_record(&record_bytes, &record_signature);
    let next = manifest("1.2.0", 1);
    let (next_bytes, next_signature) = signed_by_next_key(&next);
    world.mirror(Network::Testnet, &next_bytes, &next_signature);

    let report = world.report("1.0.0");
    let release = report.release.expect("the release signed by the next key");
    assert_eq!(release.version(), &v("1.2.0"));
    assert_eq!(release.key_epoch(), 1);
    assert!(report.rejections.iter().all(|r| r.source != Source::Mirror));
    let stored = world.record();
    assert_eq!(stored.key_epoch, 1);
    assert_eq!(
        stored.key,
        StoredKey::Replaced(test_only_other_public_key().to_bytes().to_vec())
    );
    assert_eq!(
        stored.key_record_digest,
        Some(digest::sha3_256(&record_bytes))
    );
    // The new epoch has its own sequence numbers: 1 is acceptable although
    // the old key had reached 2.
    assert_eq!(
        stored.accepted(),
        Accepted {
            sequence: 1,
            manifest_digest: Some(digest::sha3_256(&next_bytes)),
        }
    );
    assert_eq!(world.state(), FreshnessState::Fresh);

    // The old key is dead for this wallet: whatever it signs, old or new,
    // with any sequence number, is refused, with or without the record
    // still being served.
    let (forged_bytes, forged_signature) = signed(&manifest("9.9.9", 1_000_000));
    for serve_record in [true, false] {
        if !serve_record {
            world.transport.remove(MIRROR_RECORD);
        }
        for (bytes, signature) in [
            (&old_bytes, &old_signature),
            (&forged_bytes, &forged_signature),
        ] {
            world.mirror(Network::Testnet, bytes, signature);
            assert_eq!(world.mirror_reason("1.0.0"), Rejection::BadSignature);
            assert_eq!(world.report("1.0.0").signed_manifests, 0);
        }
    }
    assert_eq!(world.record(), stored, "nothing of it was recorded");
    // The new key keeps working without the record being served.
    world.mirror(Network::Testnet, &next_bytes, &next_signature);
    assert!(world.report("1.0.0").release.is_some());
}

/// A wallet that learns of the rotation while the sources still carry the
/// last manifest of the old key takes the record and refuses that manifest.
#[test]
fn a_rotation_takes_effect_in_the_check_that_sees_it() {
    let world = World::new();
    let (_, old_bytes, old_signature) = release_1_2();
    world.mirror(Network::Testnet, &old_bytes, &old_signature);
    world.publish_key_record(&replace_record(1));
    assert_eq!(world.mirror_reason("1.0.0"), Rejection::BadSignature);
    assert_eq!(world.record().key_epoch, 1);
    assert_eq!(world.record().sequence, 0);
    // It knows nothing current yet: not fresh.
    assert_eq!(world.state(), FreshnessState::Unknown);
}

/// The record reaches the wallet from GitHub as well, as two more files of a
/// release.
#[test]
fn a_key_record_on_github_is_followed() {
    let world = World::new();
    let (record_bytes, record_signature) = root_signed(&replace_record(1));
    let next = manifest("1.2.0", 1);
    let (next_bytes, next_signature) = signed_by_next_key(&next);
    let list = serde_json::json!([{
        "tag_name": "v1.2.0",
        "draft": false,
        "assets": [
            { "name": "qubiqoin-testnet.manifest" },
            { "name": "qubiqoin-testnet.manifest.sig" },
            { "name": KEY_RECORD_NAME },
            { "name": key_record_signature_name() },
        ],
    }]);
    world
        .transport
        .route(GITHUB_LIST, Route::Body(list.to_string().into_bytes()));
    let base = "https://github.com/qubiqoin/qubiqoin/releases/download/v1.2.0";
    for (name, body) in [
        ("qubiqoin-testnet.manifest", &next_bytes),
        ("qubiqoin-testnet.manifest.sig", &next_signature),
        (KEY_RECORD_NAME, &record_bytes),
        ("qubiqoin-release-key.rotation.sig", &record_signature),
    ] {
        world
            .transport
            .route(&format!("{base}/{name}"), Route::Body(body.clone()));
    }
    let release = world.report("1.0.0").release.unwrap();
    assert_eq!((release.version(), release.key_epoch()), (&v("1.2.0"), 1));
}

/// Revocation: the root key withdraws the release key without naming a new
/// one. The wallet accepts nothing, says why, and recovers when the root key
/// names a successor.
#[test]
fn revocation_stops_every_update_until_a_new_key_is_named() {
    let world = World::new();
    let (_, bytes, signature) = release_1_1();
    world.mirror(Network::Testnet, &bytes, &signature);
    assert!(world.report("1.0.0").release.is_some());

    let (revoke_bytes, revoke_signature) = root_signed(&revoke_record(1));
    world.mirror_key_record(&revoke_bytes, &revoke_signature);
    // The thief serves a new, validly signed manifest of the stolen key.
    let (stolen_bytes, stolen_signature) = signed(&manifest("9.9.9", 50));
    world.mirror(Network::Testnet, &stolen_bytes, &stolen_signature);
    assert_eq!(
        world.check("1.0.0").unwrap_err(),
        UpdateError::ReleaseKeyRevoked { epoch: 1 }
    );
    let stored = world.record();
    assert_eq!((stored.key_epoch, &stored.key), (1, &StoredKey::Revoked));
    assert_eq!(stored.sequence, 0);
    assert_eq!(
        UpdateError::ReleaseKeyRevoked { epoch: 1 }.to_string(),
        "the release key was revoked by the project's root key (key epoch 1); no update is \
         accepted until the root key names a new release key"
    );
    // It stays revoked when the record is no longer served (the thief
    // controls the source), and across a restart.
    world.transport.remove(MIRROR_RECORD);
    assert_eq!(
        world.check("1.0.0").unwrap_err(),
        UpdateError::ReleaseKeyRevoked { epoch: 1 }
    );
    assert_eq!(world.record(), stored);
    // After seven days without a current manifest the wallet is stale.
    world.clock.advance(STALE_AFTER.as_secs() + 1);
    assert_eq!(world.state(), FreshnessState::Stale);

    // The root key names the next release key: updates work again, with
    // that key only.
    world.publish_key_record(&replace_record(2));
    assert_eq!(world.mirror_reason("1.0.0"), Rejection::BadSignature);
    let mut next = manifest("1.2.0", 1);
    next.created = world.clock.now() - 60;
    let (next_bytes, next_signature) = signed_by_next_key(&next);
    world.mirror(Network::Testnet, &next_bytes, &next_signature);
    let release = world.report("1.0.0").release.unwrap();
    assert_eq!((release.version(), release.key_epoch()), (&v("1.2.0"), 2));
    assert_eq!(world.state(), FreshnessState::Fresh);
}

/// Replay: a record with an epoch that is not above the wallet's own is
/// ignored. An old record can never bring back the key it named, and a
/// revocation cannot be undone by the record that came before it.
#[test]
fn an_old_key_record_is_ignored() {
    let world = World::new();
    // Epoch 1 named the second TEST key; epoch 2 revoked it.
    world.publish_key_record(&replace_record(1));
    assert!(world.check("1.0.0").is_ok());
    assert_eq!(world.record().key_epoch, 1);
    world.publish_key_record(&revoke_record(2));
    assert_eq!(
        world.check("1.0.0").unwrap_err(),
        UpdateError::ReleaseKeyRevoked { epoch: 2 }
    );
    let stored = world.record();

    // The attacker, who holds the key of epoch 1, replays the record of
    // epoch 1 and serves a manifest signed with that key.
    world.publish_key_record(&replace_record(1));
    let (bytes, signature) = signed_by_next_key(&manifest("9.9.9", 7));
    world.mirror(Network::Testnet, &bytes, &signature);
    assert_eq!(
        world.check("1.0.0").unwrap_err(),
        UpdateError::ReleaseKeyRevoked { epoch: 2 }
    );
    assert_eq!(world.record(), stored);
    // The same epoch again (here: a replacement with the number of the
    // revocation, which only the root key could have signed) is not above it
    // either.
    world.publish_key_record(&replace_record(2));
    assert_eq!(
        world.check("1.0.0").unwrap_err(),
        UpdateError::ReleaseKeyRevoked { epoch: 2 }
    );
    assert_eq!(world.record(), stored);

    // Where a check goes on, the replay is reported: a wallet at epoch 2
    // that is offered the record of epoch 1. The record it follows, which
    // the sources keep serving, is not reported.
    let world = World::new();
    world.publish_key_record(&replace_record(1));
    assert!(world.check("1.0.0").unwrap().rejections.len() == 2);
    assert!(world.check("1.0.0").unwrap().rejections.len() == 2);
    world.publish_key_record(&replace_record(2));
    assert!(world.check("1.0.0").is_ok());
    assert_eq!(world.record().key_epoch, 2);
    world.publish_key_record(&replace_record(1));
    let report = world.check("1.0.0").unwrap();
    assert_eq!(
        report.rejections.last(),
        Some(&crate::SourceRejection {
            source: Source::Mirror,
            reason: Rejection::KeyRecordNotNewer {
                offered: 1,
                current: 2
            },
        })
    );
    assert_eq!(world.record().key_epoch, 2);
}

/// A record signed by the wrong key: by the release key itself (a thief who
/// holds it cannot rotate), by another key, or with a damaged signature.
#[test]
fn a_key_record_not_signed_by_the_root_key_is_refused() {
    let record = replace_record(1).encode().unwrap();
    let good = sign_with(&TEST_ONLY_ROOT_SEED, &record);
    let by_release_key = sign_with(&TEST_ONLY_RELEASE_SEED, &record);
    let by_other_key = sign_with(&TEST_ONLY_OTHER_SEED, &record);
    assert!(crate::verify_detached(
        &test_only_public_key(),
        &record,
        &by_release_key
    ));
    let mut flipped = good.clone();
    flipped[10] ^= 1;
    let half = good[..qubiqoin_crypto::pqdual::ML_SIG_LEN].to_vec();
    // The ML-DSA half of the root key with the SLH-DSA half of another key.
    let grafted = [
        &good[..qubiqoin_crypto::pqdual::ML_SIG_LEN],
        &by_other_key[qubiqoin_crypto::pqdual::ML_SIG_LEN..],
    ]
    .concat();
    let (_, bytes, signature) = release_1_1();
    for (name, bad) in [
        ("release key", by_release_key),
        ("other key", by_other_key),
        ("flipped", flipped),
        ("half", half),
        ("grafted", grafted),
        ("empty", Vec::new()),
    ] {
        let world = World::new();
        world.mirror(Network::Testnet, &bytes, &signature);
        world.mirror_key_record(&record, &bad);
        let report = world.report("1.0.0");
        // The record changes nothing: the release key of the build is still
        // the one in force.
        assert!(report.release.is_some(), "{name}");
        assert!(
            report.rejections.contains(&crate::SourceRejection {
                source: Source::Mirror,
                reason: Rejection::KeyRecordBadSignature,
            }),
            "{name}: {:?}",
            report.rejections
        );
        let stored = world.record();
        assert_eq!((stored.key_epoch, &stored.key), (0, &StoredKey::BuiltIn));
    }
    // A record changed after signing.
    let mut changed = record.clone();
    changed[19] = 9;
    let world = World::new();
    world.mirror_key_record(&changed, &good);
    assert!(
        world
            .report("1.0.0")
            .rejections
            .iter()
            .any(|r| r.reason == Rejection::KeyRecordBadSignature)
    );
    assert_eq!(world.record().key_epoch, 0);
    // A manifest served as a key record, with its valid release signature.
    let world = World::new();
    world.mirror_key_record(&bytes, &signature);
    assert!(
        world
            .report("1.0.0")
            .rejections
            .iter()
            .any(|r| r.reason == Rejection::KeyRecordBadSignature)
    );
}

/// What the root key itself must not be able to do by mistake, and what a
/// source cannot do with the record's files.
#[test]
fn key_record_rules_beyond_the_signature() {
    // The root key names itself as the release key: one key in both roles.
    let own = KeyRecord {
        epoch: 1,
        created: ISSUED,
        action: KeyAction::Replace(test_only_root_public_key()),
    };
    let world = World::new();
    world.publish_key_record(&own);
    let report = world.report("1.0.0");
    assert!(
        report
            .rejections
            .iter()
            .any(|r| r.reason == Rejection::KeyRecordNamesRootKey)
    );
    assert_eq!(world.record().key_epoch, 0);

    // Validly signed bytes that are not a canonical record.
    let mut long = replace_record(1).encode().unwrap();
    long[8] = 2;
    let signature = sign_with(&TEST_ONLY_ROOT_SEED, &long);
    let world = World::new();
    world.mirror_key_record(&long, &signature);
    assert!(
        world.report("1.0.0").rejections.iter().any(
            |r| r.reason == Rejection::KeyRecordMalformed(KeyRecordError::UnsupportedFormat(2))
        )
    );

    // An endless record, an endless signature, a record on another host.
    let (record, signature) = root_signed(&replace_record(1));
    let world = World::new();
    world.transport.route(MIRROR_RECORD, Route::Zeros(u64::MAX));
    assert!(world.report("1.0.0").rejections.iter().any(|r| matches!(
        r.reason,
        Rejection::KeyRecord(FetchError::TooLarge { limit: 2693 })
    )));
    assert!(world.transport.body_bytes_read() <= 2694);
    let world = World::new();
    world
        .transport
        .route(MIRROR_RECORD, Route::Body(record.clone()));
    world
        .transport
        .route(&format!("{MIRROR_RECORD}.sig"), Route::Zeros(u64::MAX));
    assert!(world.report("1.0.0").rejections.iter().any(|r| matches!(
        r.reason,
        Rejection::KeyRecordSignature(FetchError::TooLarge { .. })
    )));
    let world = World::new();
    world.transport.route(
        MIRROR_RECORD,
        Route::Redirect("https://evil.example/record".into()),
    );
    world
        .transport
        .route("https://evil.example/record", Route::Body(record));
    world
        .transport
        .route("https://evil.example/record.sig", Route::Body(signature));
    assert!(world.report("1.0.0").rejections.iter().any(|r| matches!(
        r.reason,
        Rejection::KeyRecord(FetchError::RedirectRefused { .. })
    )));
    assert!(
        !world
            .transport
            .requests()
            .iter()
            .any(|u| u.contains("evil.example"))
    );
    assert_eq!(world.record().key_epoch, 0);
}

/// Among several valid records the one with the highest epoch decides, and a
/// wallet that missed records in between follows the newest directly.
#[test]
fn the_highest_epoch_wins_and_epochs_may_be_skipped() {
    let world = World::new();
    // GitHub still carries the record of epoch 3 (a revocation); the mirror
    // already has the record of epoch 5.
    let (revoke_bytes, revoke_signature) = root_signed(&revoke_record(3));
    let list = serde_json::json!([{
        "tag_name": "v1.1.0",
        "draft": false,
        "assets": [
            { "name": KEY_RECORD_NAME },
            { "name": key_record_signature_name() },
        ],
    }]);
    world
        .transport
        .route(GITHUB_LIST, Route::Body(list.to_string().into_bytes()));
    let base = "https://github.com/qubiqoin/qubiqoin/releases/download/v1.1.0";
    world.transport.route(
        &format!("{base}/{KEY_RECORD_NAME}"),
        Route::Body(revoke_bytes),
    );
    world.transport.route(
        &format!("{base}/{KEY_RECORD_NAME}.sig"),
        Route::Body(revoke_signature),
    );
    world.publish_key_record(&replace_record(5));
    let (bytes, signature) = signed_by_next_key(&manifest("1.2.0", 1));
    world.mirror(Network::Testnet, &bytes, &signature);
    let release = world.report("1.0.0").release.unwrap();
    assert_eq!(release.key_epoch(), 5);
    assert_eq!(world.record().key_epoch, 5);
}

/// The thief of a release key signs one manifest with the highest possible
/// sequence number. Wallets that see it can accept nothing from that key
/// afterwards. A rotation gives them a new sequence line.
#[test]
fn a_rotation_recovers_wallets_whose_sequence_was_exhausted() {
    let world = World::new();
    let mut poison = manifest("1.0.0", 5);
    poison.sequence = u64::MAX;
    poison.assets.remove(0);
    let (bytes, signature) = signed(&poison);
    world.mirror(Network::Testnet, &bytes, &signature);
    assert!(world.report("1.0.0").release.is_none());
    assert_eq!(world.store.load().unwrap().sequence, u64::MAX);
    // Nothing the old key signs can follow.
    let (_, honest_bytes, honest_signature) = release_1_2();
    world.mirror(Network::Testnet, &honest_bytes, &honest_signature);
    assert_eq!(
        world.mirror_reason("1.0.0"),
        Rejection::SequenceNotNewer {
            offered: 3,
            accepted: u64::MAX
        }
    );
    // The root key rotates; the next key starts at 1.
    world.publish_key_record(&replace_record(1));
    let (bytes, signature) = signed_by_next_key(&manifest("1.2.0", 1));
    world.mirror(Network::Testnet, &bytes, &signature);
    assert_eq!(
        world.report("1.0.0").release.unwrap().version(),
        &v("1.2.0")
    );
    assert_eq!(world.store.load().unwrap().sequence, 1);
}

/// A build made after a rotation carries the next key and its epoch. It
/// ignores every record up to that epoch, starts a new sequence line over a
/// record file of an earlier build, and an earlier build put back over its
/// record file refuses to guess.
#[test]
fn a_build_with_a_later_key_starts_at_that_keys_epoch() {
    let later_build = || {
        TrustRoot::test_only_with(
            test_only_other_public_key(),
            2,
            Some(test_only_root_public_key()),
        )
    };
    let world = World::new();
    // The record file of the earlier build: epoch 0, sequence 40.
    world
        .store
        .store(&Accepted {
            sequence: 40,
            manifest_digest: Some([4; 32]),
        })
        .unwrap();
    let (bytes, signature) = signed_by_next_key(&manifest("1.2.0", 1));
    world.mirror(Network::Testnet, &bytes, &signature);
    // The record of epoch 2, which the build was made with, is still being
    // served: nothing to do, nothing to report.
    world.publish_key_record(&replace_record(2));
    let report = world
        .updater_trusting(later_build())
        .check_detailed(&v("1.0.0"), Network::Testnet, WINDOWS, &[Source::Mirror])
        .unwrap();
    let release = report.release.expect("signed by the key of the build");
    assert_eq!(release.key_epoch(), 2);
    assert_eq!(report.rejections, []);
    // The record of epoch 1 is a replay for this build.
    world.publish_key_record(&revoke_record(1));
    let report = world
        .updater_trusting(later_build())
        .check_detailed(&v("1.0.0"), Network::Testnet, WINDOWS, &[Source::Mirror])
        .unwrap();
    assert!(report.release.is_some());
    assert_eq!(
        report.rejections,
        [crate::SourceRejection {
            source: Source::Mirror,
            reason: Rejection::KeyRecordNotNewer {
                offered: 1,
                current: 2
            },
        }]
    );
    let stored = world.record();
    assert_eq!(
        (stored.key_epoch, &stored.key, stored.sequence),
        (2, &StoredKey::BuiltIn, 1)
    );
    // The key of the first builds is not accepted by the later build.
    let (old_bytes, old_signature) = signed(&manifest("9.9.9", 99));
    world.mirror(Network::Testnet, &old_bytes, &old_signature);
    let report = world
        .updater_trusting(later_build())
        .check_detailed(&v("1.0.0"), Network::Testnet, WINDOWS, &[Source::Mirror])
        .unwrap();
    assert_eq!(report.signed_manifests, 0);
    // A record of a higher epoch is followed by the later build as well.
    world.publish_key_record(&revoke_record(3));
    assert_eq!(
        world
            .updater_trusting(later_build())
            .check(&v("1.0.0"), Network::Testnet, WINDOWS, &[Source::Mirror])
            .unwrap_err(),
        UpdateError::ReleaseKeyRevoked { epoch: 3 }
    );

    // The earlier build (epoch 0) over a record file that a later build
    // left at epoch 2 with the key of that build: it cannot know that key.
    let world = World::new();
    world
        .store
        .store_record(&UpdateRecord {
            key_epoch: 2,
            sequence: 1,
            manifest_digest: Some([1; 32]),
            ..UpdateRecord::default()
        })
        .unwrap();
    world.mirror(Network::Testnet, &old_bytes, &old_signature);
    assert_eq!(
        world.check("1.0.0").unwrap_err(),
        UpdateError::NewerInstallationRecord {
            stored: 2,
            built_in: 0
        }
    );
}

/// The key record that installed a key is remembered next to the record
/// file and verified again at every check; one that no longer verifies is
/// dropped, reported, and the keys of the build apply (QBQ-A3-2).
#[test]
fn the_replaced_key_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("update-state");
    let world = World::new();
    let wallet = || {
        Updater::with_trust_root(
            Some(TrustRoot::test_only()),
            &world.transport,
            FileSequenceStore::new(&path),
        )
        .with_test_only_clock(TestClock::at(NOW))
    };
    let check =
        || wallet().check_detailed(&v("1.0.0"), Network::Testnet, WINDOWS, &[Source::Mirror]);
    world.publish_key_record(&replace_record(1));
    let (bytes, signature) = signed_by_next_key(&manifest("1.2.0", 1));
    world.mirror(Network::Testnet, &bytes, &signature);
    assert!(check().unwrap().release.is_some());
    // The record is gone from the source; the old key signs something new.
    world.transport.remove(MIRROR_RECORD);
    let (old_bytes, old_signature) = signed(&manifest("9.9.9", 99));
    world.mirror(Network::Testnet, &old_bytes, &old_signature);
    let report = check().unwrap();
    assert!(report.release.is_none());
    assert_eq!(report.rejections[0].reason, Rejection::BadSignature);
    // QBQ-A3-2: the record names the key record; the key record itself, with
    // the root key's signature, is in a file of its own. No key is stored.
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("\nkey-epoch 1\nkey record\n"), "{text}");
    let key_hex = hex::encode(test_only_other_public_key().to_bytes());
    assert!(!text.contains(&key_hex));
    let key_file = FileSequenceStore::new(&path).key_record_path().unwrap();
    let key_text = std::fs::read_to_string(&key_file).unwrap();
    assert!(key_text.starts_with("qubiqoin-key-record 1\nrecord "));
    assert!(
        key_text.contains(&key_hex),
        "the key is inside the signed record"
    );
    // The signature in the file changed by hand: the root key does not
    // verify it, so the record is dropped and reported, and the keys of the
    // build apply, as if the file had been removed. Removing the file has
    // always had that effect: this is the limit the specification states,
    // the record protects against the network, not against someone who can
    // change the user's files, but no change to the files can make a key
    // trusted that the root key did not name.
    let at = key_text.find("signature ").unwrap() + 10;
    let flip = if &key_text[at..at + 1] == "0" {
        "1"
    } else {
        "0"
    };
    let mut tampered = key_text.clone();
    tampered.replace_range(at..at + 1, flip);
    std::fs::write(&key_file, &tampered).unwrap();
    let report = check().unwrap();
    assert!(
        report
            .ignored_state
            .as_deref()
            .unwrap()
            .contains("the root key did not sign it")
    );
    assert_eq!(
        report.release.expect("the build's key applies").version(),
        &v("9.9.9")
    );
    let after = FileSequenceStore::new(&path).load_record().unwrap();
    assert_eq!((after.key_epoch, after.key_record), (0, None));
    std::fs::remove_file(&path).unwrap();
    assert!(check().unwrap().release.is_some());
}

/// A build without a root key (possible outside mainnet) never asks for a
/// key record and never follows one.
#[test]
fn without_a_root_key_no_key_record_is_asked_for() {
    let world = World::new();
    world.publish_key_record(&replace_record(1));
    let (_, bytes, signature) = release_1_1();
    world.mirror(Network::Testnet, &bytes, &signature);
    let report = world
        .updater_trusting(TrustRoot::test_only_with(test_only_public_key(), 0, None))
        .check_detailed(&v("1.0.0"), Network::Testnet, WINDOWS, &[Source::Mirror])
        .unwrap();
    assert!(report.release.is_some());
    assert!(report.rejections.is_empty());
    assert!(
        !world
            .transport
            .requests()
            .iter()
            .any(|u| u.contains("rotation"))
    );
    assert_eq!(world.record().key_epoch, 0);
}

/// A source that does not answer the manifest request is not asked for a key
/// record; one that answers "not found" is, so that a revocation reaches
/// wallets when no manifest is published at all.
#[test]
fn a_key_record_is_asked_for_whenever_the_source_answers() {
    // Nothing published but a revocation.
    let world = World::new();
    world.publish_key_record(&revoke_record(1));
    assert_eq!(
        world.check("1.0.0").unwrap_err(),
        UpdateError::ReleaseKeyRevoked { epoch: 1 }
    );
    assert_eq!(
        world.transport.requests(),
        [
            GITHUB_LIST.to_string(),
            mirror_manifest_url(Network::Testnet),
            MIRROR_RECORD.to_string(),
            format!("{MIRROR_RECORD}.sig"),
        ]
    );
    // An unreachable mirror, and one that redirects where it may not.
    for route in [
        Route::Unreachable,
        Route::Redirect("https://evil.example/x".into()),
    ] {
        let world = World::new();
        world.publish_key_record(&revoke_record(1));
        world
            .transport
            .route(&mirror_manifest_url(Network::Testnet), route);
        assert!(world.check("1.0.0").is_ok());
        assert_eq!(
            world.transport.requests(),
            [
                GITHUB_LIST.to_string(),
                mirror_manifest_url(Network::Testnet)
            ]
        );
    }
}
