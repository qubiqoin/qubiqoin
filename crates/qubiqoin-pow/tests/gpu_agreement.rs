//! CPU / CUDA / OpenCL agreement on DEVNET parameters.
//!
//! Built only with `--features cuda` and/or `--features opencl`. Each enabled
//! backend must produce exactly the hashes of the CPU implementation.
//!
//! The OpenCL backend has no kernel that returns hashes, only the nonce
//! search, so equality is proven through the search itself: for the nonce
//! with the r-th smallest CPU hash `H` of a range, a search with target `H`
//! must return exactly the r best nonces, and a search with target `H - 1`
//! exactly the r - 1 best. Together that pins the GPU hash of that nonce to
//! `H` and shows every other nonce of the range hashes above it. The CUDA
//! backend is additionally compared hash by hash through its batch kernel.
//!
//! Without a usable device a backend is reported as skipped, with the error
//! text, and the test passes. Set `QUBIQOIN_REQUIRE_GPU=1` to turn a skipped
//! backend into a failure. Run with `-- --nocapture` to see the report.

#![cfg(any(feature = "cuda", feature = "opencl"))]

use qubiqoin_pow::cpu::Job;
use qubiqoin_pow::{
    Cache, Dataset, PowParams, U256, hash_full, hash_le_cmp_target, hash_light, header_words,
    target_from_difficulty,
};

const CHAIN_SEED: [u8; 32] = [8; 32];
const REQUIRE_ENV: &str = "QUBIQOIN_REQUIRE_GPU";
/// Nonces per searched range; a multiple of the kernels' block size (256),
/// so the GPU scans exactly this many.
const RANGE: u32 = 4096;
/// The search kernels report at most this many nonces.
const MAX_RESULTS: usize = 8;

fn required() -> bool {
    std::env::var(REQUIRE_ENV).is_ok_and(|v| v == "1")
}

/// The hash as the little-endian 256-bit integer the kernels compare.
fn target_of(hash: &[u8; 32]) -> U256 {
    let mut t = [0u64; 4];
    for (i, limb) in t.iter_mut().enumerate() {
        *limb = u64::from_le_bytes(hash[i * 8..i * 8 + 8].try_into().unwrap());
    }
    t
}

fn minus_one(mut t: U256) -> U256 {
    for limb in t.iter_mut() {
        let (v, borrow) = limb.overflowing_sub(1);
        *limb = v;
        if !borrow {
            return t;
        }
    }
    panic!("target was zero");
}

struct Epoch {
    cache: Cache,
    dataset: Dataset,
}

fn epochs(params: &PowParams) -> Vec<Epoch> {
    [0u64, 1]
        .into_iter()
        .map(|e| {
            let cache = Cache::new(params, &CHAIN_SEED, e);
            let dataset = Dataset::generate(params, &cache, 4);
            Epoch { cache, dataset }
        })
        .collect()
}

/// (header digest, first nonce) of every searched range.
fn ranges() -> Vec<([u8; 32], u64)> {
    vec![
        ([0x42; 32], 0),
        // Crosses the 32-bit boundary of the nonce.
        ([0x17; 32], (1u64 << 32) - (RANGE as u64 / 2)),
        // Ends at the largest nonce.
        ([0xe3; 32], u64::MAX - (RANGE as u64 - 1)),
    ]
}

/// A backend's nonce search: (job, nonce count) -> nonces at or below the target.
type Search<'a> = dyn FnMut(&Job, u32) -> Result<Vec<u64>, String> + 'a;

/// Runs the agreement check for one backend and epoch. Returns how many
/// hashes were pinned exactly.
fn check_search(backend: &str, ep: &Epoch, search: &mut Search<'_>) -> usize {
    let mut pinned = 0;
    for (header, start) in ranges() {
        let hdr = header_words(&header);
        // CPU reference: every hash of the range, best (smallest) first.
        let mut all: Vec<([u8; 32], u64)> = (0..RANGE as u64)
            .map(|k| {
                let nonce = start + k;
                (hash_full(&ep.dataset, &hdr, nonce), nonce)
            })
            .collect();
        all.sort_by_key(|(h, _)| {
            let mut be = *h;
            be.reverse();
            be
        });
        for (h, nonce) in &all[..MAX_RESULTS] {
            assert_eq!(
                hash_light(&ep.cache, ep.dataset.pairs, &hdr, *nonce),
                *h,
                "CPU light and full hashes differ"
            );
        }
        assert!(all.windows(2).all(|w| w[0].0 != w[1].0), "hash collision");

        for r in 1..=MAX_RESULTS {
            let target = target_of(&all[r - 1].0);
            for (target, expect_n) in [(target, r), (minus_one(target), r - 1)] {
                let mut expected: Vec<u64> = all[..expect_n].iter().map(|(_, n)| *n).collect();
                expected.sort_unstable();
                let job = Job {
                    header: hdr,
                    target,
                    start_nonce: start,
                };
                let mut got =
                    search(&job, RANGE).unwrap_or_else(|e| panic!("{backend}: search failed: {e}"));
                got.sort_unstable();
                assert_eq!(
                    got, expected,
                    "{backend}: epoch {}, start nonce {start}, rank {r}: nonces at or below the target differ from the CPU",
                    ep.cache.epoch
                );
            }
            pinned += 1;
        }

        // An ordinary difficulty target as a miner would use it.
        let target = target_from_difficulty(1500);
        let mut expected: Vec<u64> = all
            .iter()
            .filter(|(h, _)| hash_le_cmp_target(h, &target))
            .map(|(_, n)| *n)
            .collect();
        expected.sort_unstable();
        let job = Job {
            header: hdr,
            target,
            start_nonce: start,
        };
        let mut got =
            search(&job, RANGE).unwrap_or_else(|e| panic!("{backend}: search failed: {e}"));
        got.sort_unstable();
        if expected.len() <= MAX_RESULTS {
            assert_eq!(got, expected, "{backend}: difficulty 1500 solutions differ");
        } else {
            assert_eq!(got.len(), MAX_RESULTS);
            assert!(got.iter().all(|n| expected.contains(n)));
        }
    }
    pinned
}

#[cfg(feature = "cuda")]
fn run_cuda(params: &PowParams, eps: &[Epoch]) -> Result<String, String> {
    use qubiqoin_pow::cuda::{CudaMiner, devices};
    let devs = devices().map_err(|e| e.to_string())?;
    let dev = devs.first().ok_or("no CUDA device found")?;
    let mut miner = CudaMiner::new(dev.ordinal).map_err(|e| e.to_string())?;
    let (mut pinned, mut batch) = (0, 0);
    for ep in eps {
        miner
            .prepare(params, &ep.cache)
            .map_err(|e| e.to_string())?;
        pinned += check_search("CUDA", ep, &mut |job, count| {
            miner.search(job, count).map_err(|e| e.to_string())
        });
        // Hash by hash through the batch kernel.
        for (header, start) in ranges() {
            let hdr = header_words(&header);
            let gpu = miner
                .hash_batch(&header, start, 512)
                .map_err(|e| e.to_string())?;
            assert_eq!(gpu.len(), 512);
            for (k, g) in gpu.iter().enumerate() {
                let nonce = start + k as u64;
                assert_eq!(
                    *g,
                    hash_full(&ep.dataset, &hdr, nonce),
                    "CUDA: epoch {}, nonce {nonce}: hash differs from the CPU",
                    ep.cache.epoch
                );
                batch += 1;
            }
        }
    }
    Ok(format!(
        "device \"{}\" ({} MiB): {pinned} hashes pinned through search, {batch} batch hashes equal to the CPU",
        dev.name,
        dev.memory_bytes >> 20
    ))
}

#[cfg(feature = "opencl")]
fn run_opencl(params: &PowParams, eps: &[Epoch]) -> Result<String, String> {
    use qubiqoin_pow::opencl::{ClMiner, devices};
    let devs = devices().map_err(|e| e.to_string())?;
    let (index, name, mem) = devs.first().cloned().ok_or("no OpenCL GPU found")?;
    let mut miner = ClMiner::new(index).map_err(|e| e.to_string())?;
    let mut pinned = 0;
    for ep in eps {
        miner
            .prepare(params, &ep.cache)
            .map_err(|e| e.to_string())?;
        pinned += check_search("OpenCL", ep, &mut |job, count| {
            miner.search(job, count).map_err(|e| e.to_string())
        });
    }
    Ok(format!(
        "device \"{name}\" ({} MiB): {pinned} hashes pinned through search (this backend has no batch-hash kernel)",
        mem >> 20
    ))
}

fn report(backend: &str, result: Result<String, String>) {
    match result {
        Ok(msg) => println!("gpu_agreement: {backend}: AGREES with the CPU: {msg}"),
        Err(e) if required() => {
            panic!("gpu_agreement: {backend}: could not run and {REQUIRE_ENV}=1: {e}")
        }
        Err(e) => println!("gpu_agreement: {backend}: SKIPPED, backend unavailable: {e}"),
    }
}

#[test]
fn gpu_backends_agree_with_cpu() {
    let params = PowParams::DEVNET;
    let eps = epochs(&params);
    println!(
        "gpu_agreement: DEVNET parameters, epochs 0 and 1 ({} and {} dataset pairs), {} ranges of {RANGE} nonces each",
        eps[0].dataset.pairs,
        eps[1].dataset.pairs,
        ranges().len()
    );
    #[cfg(feature = "cuda")]
    report("CUDA", run_cuda(&params, &eps));
    #[cfg(not(feature = "cuda"))]
    println!("gpu_agreement: CUDA: not built (feature `cuda` is off)");
    #[cfg(feature = "opencl")]
    report("OpenCL", run_opencl(&params, &eps));
    #[cfg(not(feature = "opencl"))]
    println!("gpu_agreement: OpenCL: not built (feature `opencl` is off)");
}
