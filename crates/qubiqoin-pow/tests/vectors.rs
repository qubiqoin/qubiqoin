//! Differential vectors against upstream.
//!
//! `docs/spec/vectors/kryptohash.json` was produced by a throwaway program
//! linked against the upstream `krypton-pow` crate (see `upstream_commit` in
//! the file). This test recomputes every value with `qubiqoin-pow` and
//! requires equality: the mining algorithm must stay bit-identical.

use qubiqoin_pow::{
    ACCESSES, CACHE_ROUNDS, DATASET_PARENTS, EPOCH_LENGTH, PowParams, Verifier, epoch_of,
    epoch_seed, hash_le_cmp_target, meets_difficulty, target_from_difficulty,
};
use serde_json::Value;

const VECTORS: &str = include_str!("../../../docs/spec/vectors/kryptohash.json");

fn hash32(v: &Value) -> [u8; 32] {
    hex::decode(v.as_str().expect("hex string"))
        .expect("valid hex")
        .try_into()
        .expect("32 bytes")
}

fn u64_of(v: &Value) -> u64 {
    v.as_u64().expect("unsigned integer")
}

fn dec<T: std::str::FromStr>(v: &Value) -> T
where
    T::Err: std::fmt::Debug,
{
    v.as_str().expect("decimal string").parse().expect("number")
}

#[test]
fn matches_upstream_vectors() {
    let v: Value = serde_json::from_str(VECTORS).expect("kryptohash.json parses");

    assert_eq!(v["algorithm"], "KryptoHash v1");
    assert_eq!(v["epoch_seed_tag"], "KryptoHash/v1/epoch-seed");
    assert_eq!(u64_of(&v["epoch_length"]), EPOCH_LENGTH);
    assert_eq!(u64_of(&v["accesses"]), ACCESSES as u64);
    assert_eq!(u64_of(&v["dataset_parents"]), DATASET_PARENTS as u64);
    assert_eq!(u64_of(&v["cache_rounds"]), CACHE_ROUNDS as u64);

    let networks = v["networks"].as_array().expect("networks");
    assert_eq!(networks.len(), 2);
    let mut cases_checked = 0;
    let mut verifications_checked = 0;
    let mut heights = Vec::new();

    for net in networks {
        let name = net["params"].as_str().expect("params name");
        let params = match name {
            "DEVNET" => PowParams::DEVNET,
            "STANDARD" => PowParams::STANDARD,
            other => panic!("unknown parameter set {other}"),
        };
        assert_eq!(u64_of(&net["cache_items"]), params.cache_items as u64);
        assert_eq!(
            u64_of(&net["dataset_init_bytes"]),
            params.dataset_init_bytes
        );
        assert_eq!(
            u64_of(&net["dataset_growth_bytes"]),
            params.dataset_growth_bytes
        );
        assert_eq!(u64_of(&net["dataset_max_bytes"]), params.dataset_max_bytes);

        let chain_seed = hash32(&net["chain_seed_hex"]);
        let verifier = Verifier::new(params, chain_seed);

        for case in net["cases"].as_array().expect("cases") {
            let note = case["note"].as_str().expect("note");
            let height = u64_of(&case["height"]);
            let epoch = u64_of(&case["epoch"]);
            let pow_hash = hash32(&case["pow_hash_hex"]);
            let nonce: u64 = dec(&case["nonce"]);
            let expected = hash32(&case["kryptohash_hex"]);

            assert_eq!(epoch_of(height), epoch, "{name}: {note}: epoch");
            assert_eq!(
                epoch_seed(&chain_seed, epoch),
                hash32(&case["epoch_seed_hex"]),
                "{name}: {note}: epoch seed"
            );
            assert_eq!(
                params.dataset_pairs(epoch) as u64,
                u64_of(&case["dataset_pairs"]),
                "{name}: {note}: dataset pairs"
            );
            let got = verifier.pow_hash(height, &pow_hash, nonce);
            assert_eq!(got, expected, "{name}: {note}: KryptoHash output");

            for check in case["verify"].as_array().expect("verify") {
                let difficulty: u128 = dec(&check["difficulty"]);
                let valid = check["valid"].as_bool().expect("valid");
                assert_eq!(
                    verifier.verify(height, &pow_hash, nonce, difficulty),
                    valid,
                    "{name}: {note}: verify at difficulty {difficulty}"
                );
                // The GPU target form of the same comparison must agree.
                assert_eq!(
                    hash_le_cmp_target(&got, &target_from_difficulty(difficulty)),
                    valid,
                    "{name}: {note}: target comparison at difficulty {difficulty}"
                );
                verifications_checked += 1;
            }

            let max_d: u128 = dec(&case["max_difficulty"]);
            assert!(
                meets_difficulty(&got, max_d),
                "{name}: {note}: max difficulty"
            );
            if max_d < u128::MAX {
                assert!(
                    !meets_difficulty(&got, max_d + 1),
                    "{name}: {note}: max difficulty + 1"
                );
            }

            if name == "DEVNET" {
                heights.push(height);
            }
            cases_checked += 1;
        }
    }

    // The file must really contain what this test is meant to cover.
    assert_eq!(cases_checked, 18);
    assert!(verifications_checked >= 8 * cases_checked);
    for boundary in [
        EPOCH_LENGTH - 1,
        EPOCH_LENGTH,
        2 * EPOCH_LENGTH - 1,
        2 * EPOCH_LENGTH,
    ] {
        assert!(heights.contains(&boundary), "no DEVNET case at {boundary}");
    }
}

#[test]
fn epoch_boundary_changes_the_hash() {
    // Same header digest and nonce on both sides of the first epoch boundary.
    let v: Value = serde_json::from_str(VECTORS).expect("kryptohash.json parses");
    let cases = v["networks"][0]["cases"].as_array().expect("cases");
    let at = |height: u64, note_part: &str| {
        cases
            .iter()
            .find(|c| {
                u64_of(&c["height"]) == height && c["note"].as_str().unwrap().contains(note_part)
            })
            .expect("case present")
    };
    let before = at(EPOCH_LENGTH - 1, "last block of epoch 0");
    let after = at(EPOCH_LENGTH, "first block of epoch 1");
    assert_eq!(before["pow_hash_hex"], after["pow_hash_hex"]);
    assert_eq!(before["nonce"], after["nonce"]);
    assert_ne!(before["epoch_seed_hex"], after["epoch_seed_hex"]);
    assert_ne!(before["kryptohash_hex"], after["kryptohash_hex"]);

    // A solution mined in epoch 0 is not a solution in epoch 1.
    let mined = at(EPOCH_LENGTH - 1, "meeting difficulty 5000");
    let replayed = at(EPOCH_LENGTH, "replayed in epoch 1");
    assert_eq!(mined["nonce"], replayed["nonce"]);
    assert_eq!(mined["pow_hash_hex"], replayed["pow_hash_hex"]);
    let mined_max: u128 = dec(&mined["max_difficulty"]);
    let replayed_max: u128 = dec(&replayed["max_difficulty"]);
    assert!(mined_max >= 5000);
    assert!(replayed_max < 5000);
}
