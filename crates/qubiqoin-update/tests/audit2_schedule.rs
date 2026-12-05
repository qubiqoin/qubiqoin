//! Pre-launch delta audit 2026-12-05 (docs/audit/2026-12-05-pre-launch-delta.md),
//! finding QBQ-A2-1: how fast one signed release reaches every installation
//! that updates automatically.
//!
//! Every node in the default mode (`--auto-update install`, and the root
//! `qubiqoin-update.timer` that the package enables) checks every 15 minutes
//! plus a jitter of at most 5, and installs and restarts as soon as a check
//! sees a newer release. Nothing in the manifest (format 3) or in the schedule
//! spreads the installation over time, so a release that passes the
//! start-up probe is running on the whole fleet about 20 minutes after it is
//! published, before anybody can withdraw it.

use qubiqoin_update::schedule::{CHECK_INTERVAL, CHECK_JITTER, delay};
use qubiqoin_update::{Network, Rollout, Version, rollout::bucket};
use std::time::Duration;

/// Resolution of QBQ-A2-1: a node installs at its first check at or after
/// the moment the signed rollout reaches its bucket. Each of `n` nodes has
/// a random installation identifier and a random phase of its check cycle;
/// the release is published at minute 0, which is also the start of its
/// rollout, with the rollout `qubiqoin-release manifest` writes for a
/// release that is (or is not) mandatory. Returns the minute at which each
/// node installs.
fn install_after_publication(n: usize, seed: u64, mandatory: bool) -> Vec<f64> {
    let mut x = seed;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    let rollout = Rollout::standard(0, mandatory);
    let version = Version::parse("0.2.0").unwrap();
    (0..n)
        .map(|_| {
            let mut id = [0u8; 32];
            for chunk in id.chunks_mut(8) {
                chunk.copy_from_slice(&next().to_le_bytes());
            }
            let admitted = rollout
                .admits_from(bucket(&id, Network::Mainnet, &version))
                .expect("the standard rollouts reach everybody") as f64
                / 60.0;
            let jitter = Duration::from_millis(next() % (CHECK_JITTER.as_millis() as u64 + 1));
            let cycle = delay(CHECK_INTERVAL, 0, jitter).as_secs_f64() / 60.0;
            let phase = (next() % 1_000_000) as f64 / 1_000_000.0;
            // Checks at first, first + cycle, first + 2 cycle, ...
            let first = cycle * (1.0 - phase);
            if admitted <= first {
                first
            } else {
                first + ((admitted - first) / cycle).ceil() * cycle
            }
        })
        .collect()
}

fn share_by(times: &[f64], minutes: f64) -> f64 {
    times.iter().filter(|t| **t <= minutes).count() as f64 / times.len() as f64
}

/// The rest of the resolution: still prompt. Every node has the release
/// within 12 hours and 20 minutes, a mandatory one within 2 hours and 20
/// minutes, and a mandatory release is never on more than half the fleet
/// in its first hour.
#[test]
fn every_node_still_installs_a_release_within_half_a_day() {
    let plain = install_after_publication(100_000, 0x00A2_0003, false);
    let mandatory = install_after_publication(100_000, 0x00A2_0004, true);
    let latest = |t: &[f64]| t.iter().cloned().fold(0.0, f64::max);
    eprintln!(
        "not mandatory: {:.1} % in 1 h, {:.1} % in 4 h, last after {:.0} min; mandatory: {:.1} % in \
         15 min, {:.1} % in 1 h, last after {:.0} min",
        share_by(&plain, 60.0) * 100.0,
        share_by(&plain, 240.0) * 100.0,
        latest(&plain),
        share_by(&mandatory, 15.0) * 100.0,
        share_by(&mandatory, 60.0) * 100.0,
        latest(&mandatory)
    );
    assert!(latest(&plain) <= 12.0 * 60.0 + 20.0);
    assert!(latest(&mandatory) <= 2.0 * 60.0 + 20.0);
    assert!(share_by(&mandatory, 59.9) <= 0.30);
    assert!(share_by(&mandatory, 15.0) <= 0.10);
}

/// A fleet of `n` nodes, each at a random phase of its own check cycle at
/// the moment of publication. Returns the minutes after publication at
/// which each one first checks (and so installs).
fn first_check_after_publication(n: usize, seed: u64) -> Vec<f64> {
    let mut x = seed;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    (0..n)
        .map(|_| {
            // Time between two checks of this node: interval + jitter.
            let jitter = Duration::from_millis(next() % (CHECK_JITTER.as_millis() as u64 + 1));
            let cycle = delay(CHECK_INTERVAL, 0, jitter).as_secs_f64();
            // Publication falls uniformly into the current cycle.
            let phase = (next() % 1_000_000) as f64 / 1_000_000.0;
            cycle * (1.0 - phase) / 60.0
        })
        .collect()
}

/// What held before the resolution: the whole fleet installed within 20
/// minutes. The check schedule is unchanged, so every node still *checks*
/// within 20 minutes; that is how fast a halt (QBQ-A2-1) reaches the fleet.
#[test]
fn every_node_installs_a_release_within_twenty_minutes() {
    assert_eq!(
        delay(CHECK_INTERVAL, 0, CHECK_JITTER),
        Duration::from_secs(20 * 60)
    );
    let times = first_check_after_publication(100_000, 0x00A2_0001);
    let latest = times.iter().cloned().fold(0.0, f64::max);
    let within_10 = times.iter().filter(|t| **t <= 10.0).count() as f64 / times.len() as f64;
    eprintln!(
        "fleet of {}: the last node installs {latest:.1} min after publication; {:.0} % within 10 min",
        times.len(),
        within_10 * 100.0
    );
    assert!(latest <= 20.0);
    assert!(within_10 > 0.5);
}

/// The property a staged rollout would give: a release that is not
/// mandatory reaches at most a tenth of the fleet in its first hour, so a
/// defect that the start-up probe cannot see (a consensus difference, a
/// crash at the next block, a leak) can be noticed and the release
/// withdrawn before it is everywhere. Failed before the resolution: 100 % in
/// 20 minutes. The install times now follow the signed rollout
/// ([`install_after_publication`]); the assertion is the auditor's.
#[test]
fn a_release_that_is_not_mandatory_reaches_at_most_a_tenth_of_the_fleet_in_its_first_hour() {
    let times = install_after_publication(100_000, 0x00A2_0002, false);
    let first_hour = times.iter().filter(|t| **t <= 60.0).count() as f64 / times.len() as f64;
    assert!(
        first_hour <= 0.10,
        "{:.1} % of the fleet installs within the first hour",
        first_hour * 100.0
    );
}
