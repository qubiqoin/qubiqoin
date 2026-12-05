//! Security audit 2026-12-04, proof of work (specification section 8.3).
//!
//! * `qbq_c_3_...` demonstrates finding QBQ-C-3. It failed until the fix and
//!   is enabled since: an epoch's cache is built once and shared by
//!   concurrent callers, and the epoch used least recently is evicted.
//! * The other tests confirm properties that hold, or measure, and stay
//!   enabled.

use qubiqoin_pow::{
    EPOCH_LENGTH, PowParams, Verifier, epoch_of, hash_le_cmp_target, meets_difficulty,
    target_from_difficulty,
};
use std::sync::{Arc, Barrier};
use std::time::Instant;

/// QBQ-C-3. When several threads need the cache of an epoch that is not held
/// yet, every one of them builds its own copy (16 MiB and about a million
/// BLAKE3 compressions each with the STANDARD parameters). `check_block`
/// verifies up to 256 share proofs of work in parallel, so the first block
/// after a restart, or one that brings shares of another epoch, makes every
/// worker thread do the same work.
///
/// Fixed means: concurrent first users of an epoch share one cache.
#[test]
fn qbq_c_3_concurrent_first_use_of_an_epoch_builds_one_cache() {
    const THREADS: usize = 8;
    let verifier = Verifier::new(PowParams::STANDARD, [0x11; 32]);
    let barrier = Barrier::new(THREADS);
    let caches: Vec<_> = std::thread::scope(|sc| {
        let handles: Vec<_> = (0..THREADS)
            .map(|_| {
                sc.spawn(|| {
                    barrier.wait();
                    verifier.cache(7)
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let distinct = caches
        .iter()
        .enumerate()
        .filter(|(i, c)| caches[..*i].iter().all(|d| !Arc::ptr_eq(c, d)))
        .count();
    assert_eq!(
        distinct, 1,
        "{distinct} separate caches were built for one epoch by {THREADS} concurrent callers"
    );
}

/// Measurement for QBQ-C-3 (no assertion on time): what one header with an
/// invalid proof of work costs when its height is in an epoch whose cache is
/// not held, against one whose cache is held. The verifier keeps three
/// caches, first in first out, so heights rotating through four epochs miss
/// every time.
#[test]
#[cfg_attr(debug_assertions, ignore = "slow: run with cargo test --release")]
fn measure_the_cost_of_rotating_through_four_epochs() {
    let verifier = Verifier::new(PowParams::STANDARD, [0x22; 32]);
    let header = [0x33; 32];
    let heights: Vec<u64> = (0..4).map(|e| e * EPOCH_LENGTH + 5).collect();
    let pass = |label: &str| {
        let t = Instant::now();
        for h in &heights {
            // An arbitrary nonce at an astronomic difficulty: never valid.
            assert!(!verifier.verify(*h, &header, 1, u128::MAX));
        }
        let per = t.elapsed().as_secs_f64() * 1000.0 / heights.len() as f64;
        eprintln!("{label}: {per:.2} ms per header");
        per
    };
    let first = pass("four epochs, nothing cached");
    let again = pass("the same four epochs again (three caches are kept)");
    // One epoch only: the cache is held after the first call.
    let t = Instant::now();
    for i in 0..200u64 {
        assert!(!verifier.verify(heights[3], &header, i, u128::MAX));
    }
    let cached = t.elapsed().as_secs_f64() * 1000.0 / 200.0;
    eprintln!("one epoch, cache held: {cached:.3} ms per header");
    eprintln!(
        "amplification of a rotating sender over a cached epoch: {:.0}x",
        again / cached
    );
    // The fact the measurement rests on: the second pass was not faster by
    // an order of magnitude, i.e. every cache was rebuilt.
    assert!(
        again * 5.0 > first,
        "caches were reused: {first} ms then {again} ms"
    );
    // And the fourth epoch back evicted the first.
    let before = verifier.cache(3);
    let _ = verifier.cache(0);
    let _ = verifier.cache(1);
    let _ = verifier.cache(2);
    assert!(!Arc::ptr_eq(&before, &verifier.cache(3)));
}

/// `hash * difficulty < 2^256` at the exact boundary, for difficulties of
/// every size up to `2^128 - 1`, against the long-division target.
#[test]
fn the_difficulty_boundary_is_exact_up_to_the_largest_difficulty() {
    let le = |t: [u64; 4]| {
        let mut b = [0u8; 32];
        for (i, l) in t.iter().enumerate() {
            b[i * 8..i * 8 + 8].copy_from_slice(&l.to_le_bytes());
        }
        b
    };
    let plus_one = |mut t: [u64; 4]| {
        for l in t.iter_mut() {
            let (v, carry) = l.overflowing_add(1);
            *l = v;
            if !carry {
                break;
            }
        }
        t
    };
    let mut ds: Vec<u128> = vec![2, 3, 5, 31, 32, 33, 6_000_000_000, u128::MAX, u128::MAX - 1];
    for shift in [1u32, 31, 32, 33, 63, 64, 65, 95, 96, 97, 126, 127] {
        let p = 1u128 << shift;
        ds.extend([p - 1, p, p + 1]);
    }
    for d in ds {
        // Difficulty 1 has no failing hash (see below).
        if d == 1 {
            continue;
        }
        // target = floor((2^256 - 1) / d): the largest hash that passes.
        let t = target_from_difficulty(d);
        assert!(meets_difficulty(&le(t), d), "target of {d}");
        assert!(hash_le_cmp_target(&le(t), &t));
        assert!(!meets_difficulty(&le(plus_one(t)), d), "target + 1 of {d}");
        assert!(!hash_le_cmp_target(&le(plus_one(t)), &t));
    }
    // Difficulty 1 accepts everything, difficulty 0 nothing.
    assert!(meets_difficulty(&[0xff; 32], 1));
    assert!(!meets_difficulty(&[0; 32], 0));
    // The hash is read little-endian: the last byte is the most significant.
    let mut h = [0u8; 32];
    h[31] = 1;
    // 2^248 * 255 < 2^256 = 2^248 * 256.
    assert!(meets_difficulty(&h, 255) && !meets_difficulty(&h, 256));
    let mut h = [0u8; 32];
    h[0] = 1;
    assert!(meets_difficulty(&h, u128::MAX));
}

/// The dataset epoch changes exactly at multiples of 16,384 and a proof of
/// work is bound to the epoch of its height.
#[test]
fn the_epoch_boundary_binds_the_proof_of_work_to_its_height() {
    assert_eq!(epoch_of(0), 0);
    assert_eq!(epoch_of(EPOCH_LENGTH - 1), 0);
    assert_eq!(epoch_of(EPOCH_LENGTH), 1);
    assert_eq!(epoch_of(u64::MAX), u64::MAX / EPOCH_LENGTH);
    let v = Verifier::new(PowParams::DEVNET, [0x44; 32]);
    let header = [0x55; 32];
    let last = v.pow_hash(EPOCH_LENGTH - 1, &header, 9);
    assert_eq!(last, v.pow_hash(0, &header, 9));
    assert_eq!(last, v.pow_hash(EPOCH_LENGTH - 2, &header, 9));
    let first = v.pow_hash(EPOCH_LENGTH, &header, 9);
    assert_ne!(first, last);
    assert_eq!(first, v.pow_hash(2 * EPOCH_LENGTH - 1, &header, 9));
    // Another chain seed: another hash in the same epoch.
    let other = Verifier::new(PowParams::DEVNET, [0x45; 32]);
    assert_ne!(other.pow_hash(0, &header, 9), last);
    // The dataset size stops growing at its cap and never reaches zero
    // pairs, at any epoch a u64 height can name.
    for p in [PowParams::DEVNET, PowParams::STANDARD] {
        for e in [0, 1, 24, 2560, 2561, 1 << 40, u64::MAX / EPOCH_LENGTH] {
            assert!(p.dataset_pairs(e) > 0);
            assert!(p.dataset_items(e) * 64 <= p.dataset_max_bytes);
        }
    }
}
