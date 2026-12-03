//! Benchmark of the PQ-DUAL-v1 signature pair: ML-DSA-87 (FIPS 204) together
//! with SLH-DSA-SHAKE-256s (FIPS 205).
//!
//! What is timed, and how:
//!
//! * Every sample is one call, timed with `std::time::Instant`. Nothing is
//!   averaged over a batch, so the percentiles are percentiles of real calls.
//! * Verification is timed the way a node sees it: from serialized bytes. The
//!   public key is parsed inside the timed region and then used to verify.
//! * Signing is timed with a private key that is already in memory.
//! * Seeds, keys and messages are derived with SHAKE256 from a counter, so
//!   every iteration works on different input.
//! * The program exits with a non-zero status if a valid signature fails to
//!   verify or a tampered one verifies. It never prints a number it did not
//!   measure.

#![forbid(unsafe_code)]

mod cli;
mod json;
mod stats;

use std::fs;
use std::hint::black_box;
use std::ops::Range;
use std::process::ExitCode;
use std::sync::Barrier;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use fips204::ml_dsa_87;
use fips204::traits::{KeyGen as _, SerDes as _, Signer as _, Verifier as _};
use fips205::slh_dsa_shake_256s;
use fips205::traits::{SerDes as _, Signer as _, Verifier as _};
use sha3::Shake256;
use sha3::digest::{ExtendableOutput, Update, XofReader};

use cli::{Config, Fault};
use json::Json;
use stats::Summary;

// ---------------------------------------------------------------------------
// Versions. Keep in sync with Cargo.toml. `check_versions` compares them with
// what Cargo.lock resolved to when this binary was built.
// ---------------------------------------------------------------------------

const FIPS204_VERSION: &str = "0.4.6";
const FIPS205_VERSION: &str = "0.4.1";
const SHA3_VERSION: &str = "0.10.9";
const RAND_CORE_VERSION: &str = "0.6.4";

// ---------------------------------------------------------------------------
// Sizes, taken from the crates' own constants.
// ---------------------------------------------------------------------------

const ML_PK_LEN: usize = ml_dsa_87::PK_LEN;
const ML_SK_LEN: usize = ml_dsa_87::SK_LEN;
const ML_SIG_LEN: usize = ml_dsa_87::SIG_LEN;
const SLH_N: usize = slh_dsa_shake_256s::N;
const SLH_PK_LEN: usize = slh_dsa_shake_256s::PK_LEN;
const SLH_SK_LEN: usize = slh_dsa_shake_256s::SK_LEN;
const SLH_SIG_LEN: usize = slh_dsa_shake_256s::SIG_LEN;
const PAIR_PK_LEN: usize = ML_PK_LEN + SLH_PK_LEN;
const PAIR_SIG_LEN: usize = ML_SIG_LEN + SLH_SIG_LEN;

const EXPECTED_ML_PK_LEN: usize = 2592;
const EXPECTED_ML_SIG_LEN: usize = 4627;
const EXPECTED_SLH_PK_LEN: usize = 64;
const EXPECTED_SLH_SIG_LEN: usize = 29792;
const EXPECTED_PAIR_PK_LEN: usize = 2656;
const EXPECTED_PAIR_SIG_LEN: usize = 34419;

// ---------------------------------------------------------------------------
// Inputs.
// ---------------------------------------------------------------------------

/// A transaction sighash is 32 bytes, so that is what gets signed.
const MSG_LEN: usize = 32;
const CTX_ML: &[u8] = b"Qubiqoin/bench/pqdual-v1/ml-dsa-87";
const CTX_SLH: &[u8] = b"Qubiqoin/bench/pqdual-v1/slh-dsa-shake-256s";
const DERIVE_DOMAIN: &[u8] = b"Qubiqoin/bench/pqdual-v1/derive";

/// Untimed calls made before a timed loop of a fast operation.
const WARMUP_CALLS: usize = 16;
/// Index offset that keeps warm-up inputs apart from measured inputs.
const WARMUP_BASE: usize = usize::MAX / 2;
const THREAD_COUNTS: [usize; 6] = [1, 2, 4, 8, 16, 32];

const MAIN_STACK_BYTES: usize = 64 * 1024 * 1024;
const WORKER_STACK_BYTES: usize = 16 * 1024 * 1024;

const EXIT_CORRECTNESS: u8 = 1;
const EXIT_USAGE: u8 = 2;
const EXIT_SIZE_MISMATCH: u8 = 3;
const EXIT_INTERNAL: u8 = 4;

type Msg = [u8; MSG_LEN];
type MlPk = [u8; ML_PK_LEN];
type MlSig = [u8; ML_SIG_LEN];
type SlhPk = [u8; SLH_PK_LEN];
type SlhSig = [u8; SLH_SIG_LEN];

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let config = match cli::parse(&args) {
        Ok(cli::Parsed::Run(config)) => config,
        Ok(cli::Parsed::Help) => {
            print!("{}", cli::USAGE);
            return ExitCode::SUCCESS;
        }
        Err(message) => {
            eprintln!("error: {message}\n\n{}", cli::USAGE);
            return ExitCode::from(EXIT_USAGE);
        }
    };

    // The single-thread measurements run on one dedicated thread with a large
    // stack: the main thread's stack is only 1 MiB on Windows.
    let worker = thread::Builder::new()
        .name("pq-bench".to_string())
        .stack_size(MAIN_STACK_BYTES)
        .spawn(move || run(&config, &args));
    match worker.map(thread::JoinHandle::join) {
        Ok(Ok(code)) => ExitCode::from(code),
        Ok(Err(_)) => {
            eprintln!("FATAL: the benchmark thread panicked; no results were written");
            ExitCode::from(EXIT_INTERNAL)
        }
        Err(err) => {
            eprintln!("FATAL: could not start the benchmark thread: {err}");
            ExitCode::from(EXIT_INTERNAL)
        }
    }
}

/// A cryptographic result was wrong. Stop at once: timings of a broken run
/// must not be reported.
fn fail_correctness(message: &str) -> ! {
    eprintln!("\nFATAL (correctness): {message}");
    eprintln!("No results were written.");
    std::process::exit(i32::from(EXIT_CORRECTNESS))
}

fn fail_internal(message: &str) -> ! {
    eprintln!("\nFATAL (internal): {message}");
    eprintln!("No results were written.");
    std::process::exit(i32::from(EXIT_INTERNAL))
}

// ---------------------------------------------------------------------------
// Deterministic input derivation.
// ---------------------------------------------------------------------------

/// `N` bytes of SHAKE256(domain || len(label) || label || index).
fn derive<const N: usize>(label: &[u8], index: usize) -> [u8; N] {
    let mut hasher = Shake256::default();
    hasher.update(DERIVE_DOMAIN);
    hasher.update(&(label.len() as u64).to_le_bytes());
    hasher.update(label);
    hasher.update(&(index as u64).to_le_bytes());
    let mut out = [0u8; N];
    hasher.finalize_xof().read(&mut out);
    out
}

/// Copy of `sig` with every bit of one byte flipped. The position is derived
/// from `index`, so the damage lands anywhere in the signature.
fn flip_one_byte<const N: usize>(sig: &[u8; N], label: &[u8], index: usize) -> [u8; N] {
    let position = u64::from_le_bytes(derive::<8>(label, index)) % N as u64;
    let mut bad = *sig;
    bad[position as usize] ^= 0xff;
    bad
}

fn elapsed_us(since: Instant) -> f64 {
    duration_us(since.elapsed())
}

fn duration_us(duration: Duration) -> f64 {
    duration.as_nanos() as f64 / 1_000.0
}

// ---------------------------------------------------------------------------
// The operations under test.
// ---------------------------------------------------------------------------

fn ml_keygen(index: usize) -> (ml_dsa_87::PublicKey, ml_dsa_87::PrivateKey) {
    let seed: [u8; 32] = derive(b"ml-dsa-87/keygen-seed", index);
    ml_dsa_87::KG::keygen_from_seed(&seed)
}

fn slh_seeds(index: usize) -> [[u8; SLH_N]; 3] {
    [
        derive(b"slh-dsa-shake-256s/sk-seed", index),
        derive(b"slh-dsa-shake-256s/sk-prf", index),
        derive(b"slh-dsa-shake-256s/pk-seed", index),
    ]
}

fn slh_keygen_from(
    seeds: &[[u8; SLH_N]; 3],
) -> (
    slh_dsa_shake_256s::PublicKey,
    slh_dsa_shake_256s::PrivateKey,
) {
    <slh_dsa_shake_256s::KG as fips205::traits::KeyGen>::keygen_with_seeds(
        &seeds[0], &seeds[1], &seeds[2],
    )
}

/// ML-DSA-87 signing exactly as the upstream code calls it. In fips204 this
/// form draws 32 fresh bytes from the operating system for every signature
/// (the hedged variant of FIPS 204).
fn ml_sign(sk: &ml_dsa_87::PrivateKey, msg: &Msg) -> Result<MlSig, &'static str> {
    sk.try_sign(msg, CTX_ML)
}

/// SLH-DSA-SHAKE-256s signing exactly as the upstream code calls it:
/// `hedged = false`, the deterministic variant of FIPS 205.
fn slh_sign(sk: &slh_dsa_shake_256s::PrivateKey, msg: &Msg) -> Result<SlhSig, &'static str> {
    sk.try_sign(msg, CTX_SLH, false)
}

/// ML-DSA-87 verification from wire bytes: parse the public key, then verify.
#[inline(never)]
fn ml_verify(pk: &MlPk, msg: &Msg, sig: &MlSig) -> bool {
    match ml_dsa_87::PublicKey::try_from_bytes(*pk) {
        Ok(pk) => pk.verify(msg, sig, CTX_ML),
        Err(_) => false,
    }
}

/// SLH-DSA-SHAKE-256s verification from wire bytes.
#[inline(never)]
fn slh_verify(pk: &SlhPk, msg: &Msg, sig: &SlhSig) -> bool {
    match slh_dsa_shake_256s::PublicKey::try_from_bytes(pk) {
        Ok(pk) => pk.verify(msg, sig, CTX_SLH),
        Err(_) => false,
    }
}

#[derive(Clone, Copy)]
enum Order {
    MlFirst,
    SlhFirst,
}

/// Verification of one PQ-DUAL-v1 authorization from wire bytes:
/// `pk = ml_pk || slh_pk`, `sig = ml_sig || slh_sig`. Both components must
/// verify. The second component is not checked if the first one fails.
#[inline(never)]
fn pair_verify(pk: &[u8; PAIR_PK_LEN], msg: &Msg, sig: &[u8; PAIR_SIG_LEN], order: Order) -> bool {
    let Some((ml_pk, slh_pk)) = pk.split_first_chunk::<ML_PK_LEN>() else {
        return false;
    };
    let Ok(slh_pk) = <&SlhPk>::try_from(slh_pk) else {
        return false;
    };
    let Some((ml_sig, slh_sig)) = sig.split_first_chunk::<ML_SIG_LEN>() else {
        return false;
    };
    let Ok(slh_sig) = <&SlhSig>::try_from(slh_sig) else {
        return false;
    };
    match order {
        Order::MlFirst => ml_verify(ml_pk, msg, ml_sig) && slh_verify(slh_pk, msg, slh_sig),
        Order::SlhFirst => slh_verify(slh_pk, msg, slh_sig) && ml_verify(ml_pk, msg, ml_sig),
    }
}

// ---------------------------------------------------------------------------
// Recording.
// ---------------------------------------------------------------------------

struct Measurement {
    id: &'static str,
    description: &'static str,
    distinct_inputs: usize,
    summary: Summary,
}

#[derive(Default)]
struct Recorder {
    measurements: Vec<Measurement>,
    /// Timed or warm-up calls that had to accept, and did.
    valid_accepted: u64,
    /// Timed or warm-up calls that had to reject, and did.
    invalid_rejected: u64,
}

impl Recorder {
    fn record(
        &mut self,
        id: &'static str,
        description: &'static str,
        distinct_inputs: usize,
        samples: &[f64],
    ) {
        let Some(summary) = stats::summarize(samples) else {
            fail_internal(&format!("{id}: no samples were taken"));
        };
        print_row(id, &summary);
        self.measurements.push(Measurement {
            id,
            description,
            distinct_inputs,
            summary,
        });
    }

    fn count(&mut self, expect_valid: bool, calls: usize) {
        if expect_valid {
            self.valid_accepted += calls as u64;
        } else {
            self.invalid_rejected += calls as u64;
        }
    }

    fn summary(&self, id: &str) -> &Summary {
        match self.measurements.iter().find(|m| m.id == id) {
            Some(measurement) => &measurement.summary,
            None => fail_internal(&format!("measurement {id} is missing")),
        }
    }
}

fn print_header() {
    println!(
        "{:<40} {:>6} {:>11} {:>11} {:>11} {:>11} {:>11} {:>11}",
        "operation (microseconds)", "iters", "min", "p50", "p95", "p99", "max", "mean"
    );
}

fn print_row(id: &str, s: &Summary) {
    println!(
        "{:<40} {:>6} {:>11.1} {:>11.1} {:>11.1} {:>11.1} {:>11.1} {:>11.1}",
        id, s.iterations, s.min, s.p50, s.p95, s.p99, s.max, s.mean
    );
}

/// Times `iterations` calls of `verify`, cycling over `distinct` inputs, and
/// stops the program if any call returns something other than `expect`.
fn bench_verify(
    recorder: &mut Recorder,
    id: &'static str,
    description: &'static str,
    iterations: usize,
    distinct: usize,
    expect: bool,
    verify: impl Fn(usize) -> bool,
) {
    let check = |index: usize, got: bool| {
        if got != expect {
            fail_correctness(&format!(
                "{id}: input {index} returned {got}, expected {expect}"
            ));
        }
    };

    let warmup = WARMUP_CALLS.min(distinct);
    for index in 0..warmup {
        check(index, black_box(verify(black_box(index))));
    }

    let mut samples = Vec::with_capacity(iterations);
    for iteration in 0..iterations {
        let index = iteration % distinct;
        let start = Instant::now();
        let got = black_box(verify(black_box(index)));
        samples.push(elapsed_us(start));
        check(index, got);
    }
    recorder.count(expect, warmup + iterations);
    recorder.record(id, description, distinct.min(iterations), &samples);
}

/// Runs `job` for every index in `range` on `threads` threads and returns the
/// results in index order. Used only for untimed fixture generation.
fn par_collect<T: Send>(
    threads: usize,
    range: Range<usize>,
    job: impl Fn(usize) -> T + Sync,
) -> Vec<T> {
    let next = AtomicUsize::new(range.start);
    let end = range.end;
    let mut parts: Vec<(usize, T)> = thread::scope(|scope| {
        let handles: Vec<_> = (0..threads.max(1))
            .map(|_| {
                let spawned = thread::Builder::new()
                    .stack_size(WORKER_STACK_BYTES)
                    .spawn_scoped(scope, || {
                        let mut done = Vec::new();
                        loop {
                            let index = next.fetch_add(1, Ordering::Relaxed);
                            if index >= end {
                                break done;
                            }
                            done.push((index, job(index)));
                        }
                    });
                match spawned {
                    Ok(handle) => handle,
                    Err(err) => fail_internal(&format!("could not start a setup thread: {err}")),
                }
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|handle| match handle.join() {
                Ok(done) => done,
                Err(_) => fail_internal("a setup thread panicked"),
            })
            .collect()
    });
    parts.sort_by_key(|(index, _)| *index);
    parts.into_iter().map(|(_, value)| value).collect()
}

// ---------------------------------------------------------------------------
// Phase 1: ML-DSA-87.
// ---------------------------------------------------------------------------

struct MlMaterial {
    pks: Vec<MlPk>,
    sigs: Vec<MlSig>,
    bad_sigs: Vec<MlSig>,
}

fn bench_ml_dsa(
    config: &Config,
    recorder: &mut Recorder,
    msgs: &[Msg],
    wrong_msgs: &[Msg],
) -> MlMaterial {
    let n = config.ml_iters;

    // Key generation from a 32-byte seed.
    for warm in 0..WARMUP_CALLS {
        black_box(ml_keygen(WARMUP_BASE + warm));
    }
    let mut pks: Vec<MlPk> = Vec::with_capacity(n);
    let mut samples = Vec::with_capacity(n);
    for index in 0..n {
        let seed: [u8; 32] = derive(b"ml-dsa-87/keygen-seed", index);
        let start = Instant::now();
        let (pk, sk) = black_box(ml_dsa_87::KG::keygen_from_seed(black_box(&seed)));
        samples.push(elapsed_us(start));
        drop(sk);
        pks.push(pk.into_bytes());
    }
    recorder.record(
        "ml_dsa_87.keygen",
        "ML-DSA-87 key generation from a 32-byte seed (keygen_from_seed); a new seed every iteration",
        n,
        &samples,
    );

    // Signing. The key is rebuilt from its seed outside the timed region, so
    // 2000 expanded private keys do not have to stay in memory.
    {
        let (_, sk) = ml_keygen(WARMUP_BASE);
        for warm in 0..WARMUP_CALLS {
            let msg: Msg = derive(b"warmup-msg", warm);
            if black_box(ml_sign(&sk, &msg)).is_err() {
                fail_internal("ML-DSA-87 signing failed during warm-up");
            }
        }
    }
    let mut sigs: Vec<MlSig> = Vec::with_capacity(n);
    let mut samples = Vec::with_capacity(n);
    for (index, msg) in msgs.iter().enumerate().take(n) {
        let (_, sk) = ml_keygen(index);
        let start = Instant::now();
        let sig = black_box(ml_sign(black_box(&sk), black_box(msg)));
        samples.push(elapsed_us(start));
        match sig {
            Ok(sig) => sigs.push(sig),
            Err(err) => fail_internal(&format!("ML-DSA-87 signing failed: {err}")),
        }
    }
    recorder.record(
        "ml_dsa_87.sign",
        "ML-DSA-87 sign of a 32-byte message, try_sign(msg, ctx): hedged, 32 random bytes from the OS per signature; a new key and message every iteration",
        n,
        &samples,
    );

    let mut bad_sigs: Vec<MlSig> = sigs
        .iter()
        .enumerate()
        .map(|(index, sig)| flip_one_byte(sig, b"ml-dsa-87/tamper", index))
        .collect();

    // Self-test only: swap one fixture so the checks below have to fire.
    match config.inject_fault {
        Some(Fault::ValidRejected) => sigs[0] = bad_sigs[0],
        Some(Fault::InvalidAccepted) => bad_sigs[0] = sigs[0],
        None => {}
    }

    bench_verify(
        recorder,
        "ml_dsa_87.verify_valid",
        "ML-DSA-87 verify of a valid signature from wire bytes (public key parsing included)",
        n,
        n,
        true,
        |i| ml_verify(&pks[i], &msgs[i], &sigs[i]),
    );
    bench_verify(
        recorder,
        "ml_dsa_87.verify_invalid_sig",
        "ML-DSA-87 verify of a signature with one byte flipped at a derived position; must reject",
        n,
        n,
        false,
        |i| ml_verify(&pks[i], &msgs[i], &bad_sigs[i]),
    );
    bench_verify(
        recorder,
        "ml_dsa_87.verify_wrong_msg",
        "ML-DSA-87 verify of a valid signature against a different 32-byte message; must reject",
        n,
        n,
        false,
        |i| ml_verify(&pks[i], &wrong_msgs[i], &sigs[i]),
    );

    MlMaterial {
        pks,
        sigs,
        bad_sigs,
    }
}

// ---------------------------------------------------------------------------
// Phase 2: SLH-DSA-SHAKE-256s, and signing of the pair.
// ---------------------------------------------------------------------------

struct SlhMaterial {
    pks: Vec<SlhPk>,
    sigs: Vec<SlhSig>,
    bad_sigs: Vec<SlhSig>,
}

fn bench_slh_dsa(
    config: &Config,
    setup_threads: usize,
    recorder: &mut Recorder,
    msgs: &[Msg],
    wrong_msgs: &[Msg],
) -> SlhMaterial {
    let pool = config.pool;

    // One untimed key generation and one untimed signature first, so the
    // first timed sample is not the one that pages the code in.
    let warm_seeds = slh_seeds(WARMUP_BASE);
    let (_, warm_sk) = black_box(slh_keygen_from(&warm_seeds));
    let warm_msg: Msg = derive(b"warmup-msg", 0);
    if black_box(slh_sign(&warm_sk, &warm_msg)).is_err() {
        fail_internal("SLH-DSA signing failed during warm-up");
    }

    // Key generation.
    let timed_keys = config.slh_keygen_iters;
    let mut pks: Vec<SlhPk> = Vec::with_capacity(pool);
    let mut sks: Vec<slh_dsa_shake_256s::PrivateKey> = Vec::with_capacity(pool);
    let mut samples = Vec::with_capacity(timed_keys);
    for index in 0..timed_keys {
        let seeds = slh_seeds(index);
        let start = Instant::now();
        let (pk, sk) = black_box(slh_keygen_from(black_box(&seeds)));
        samples.push(elapsed_us(start));
        pks.push(pk.into_bytes());
        sks.push(sk);
    }
    recorder.record(
        "slh_dsa_shake_256s.keygen",
        "SLH-DSA-SHAKE-256s key generation from three 32-byte seeds (keygen_with_seeds); new seeds every iteration",
        timed_keys,
        &samples,
    );

    if timed_keys < pool {
        eprintln!(
            "[setup] generating {} more SLH-DSA key pairs on {setup_threads} threads (untimed)",
            pool - timed_keys
        );
        let rest = par_collect(setup_threads, timed_keys..pool, |index| {
            let (pk, sk) = slh_keygen_from(&slh_seeds(index));
            (pk.into_bytes(), sk)
        });
        for (pk, sk) in rest {
            pks.push(pk);
            sks.push(sk);
        }
    }

    // Signing. One loop gives two measurements: the SLH-DSA signature on its
    // own, and the pair (ML-DSA signature followed by SLH-DSA signature over
    // the same message), which is what one participant produces for one spend.
    let timed_sigs = config.slh_sign_iters;
    let mut sigs: Vec<SlhSig> = Vec::with_capacity(pool);
    let mut slh_samples = Vec::with_capacity(timed_sigs);
    let mut pair_samples = Vec::with_capacity(timed_sigs);
    for index in 0..timed_sigs {
        let (ml_pk, ml_sk) = ml_keygen(index);
        let msg = &msgs[index];
        let start = Instant::now();
        let ml_sig = black_box(ml_sign(black_box(&ml_sk), black_box(msg)));
        let between = Instant::now();
        let slh_sig = black_box(slh_sign(black_box(&sks[index]), black_box(msg)));
        let end = Instant::now();
        slh_samples.push(duration_us(end - between));
        pair_samples.push(duration_us(end - start));

        let (Ok(ml_sig), Ok(slh_sig)) = (ml_sig, slh_sig) else {
            fail_internal(&format!("signing the pair failed at index {index}"));
        };
        // The ML-DSA half made here is checked right away (untimed). The
        // SLH-DSA half goes into the pool and is verified by every later test.
        if !ml_verify(&ml_pk.into_bytes(), msg, &ml_sig) {
            fail_correctness(&format!(
                "pair.sign: ML-DSA-87 signature {index} does not verify"
            ));
        }
        recorder.count(true, 1);
        sigs.push(slh_sig);
    }
    recorder.record(
        "slh_dsa_shake_256s.sign",
        "SLH-DSA-SHAKE-256s sign of a 32-byte message, try_sign(msg, ctx, hedged = false): the deterministic variant, same as upstream; a new key and message every iteration",
        timed_sigs,
        &slh_samples,
    );
    recorder.record(
        "pair.sign",
        "PQ-DUAL-v1 sign: ML-DSA-87 sign followed by SLH-DSA-SHAKE-256s sign of the same 32-byte message, timed as one region; same loop as slh_dsa_shake_256s.sign",
        timed_sigs,
        &pair_samples,
    );

    if timed_sigs < pool {
        eprintln!(
            "[setup] generating {} more SLH-DSA signatures on {setup_threads} threads (untimed); this is the slow part",
            pool - timed_sigs
        );
        let started = Instant::now();
        let rest = par_collect(setup_threads, timed_sigs..pool, |index| {
            match slh_sign(&sks[index], &msgs[index]) {
                Ok(sig) => sig,
                Err(err) => fail_internal(&format!("SLH-DSA signing failed: {err}")),
            }
        });
        sigs.extend(rest);
        eprintln!("[setup] done in {:.1} s", started.elapsed().as_secs_f64());
    }
    drop(sks);

    let bad_sigs: Vec<SlhSig> = sigs
        .iter()
        .enumerate()
        .map(|(index, sig)| flip_one_byte(sig, b"slh-dsa-shake-256s/tamper", index))
        .collect();

    let n = config.slh_verify_iters;
    bench_verify(
        recorder,
        "slh_dsa_shake_256s.verify_valid",
        "SLH-DSA-SHAKE-256s verify of a valid signature from wire bytes",
        n,
        pool,
        true,
        |i| slh_verify(&pks[i], &msgs[i], &sigs[i]),
    );
    bench_verify(
        recorder,
        "slh_dsa_shake_256s.verify_invalid_sig",
        "SLH-DSA-SHAKE-256s verify of a signature with one byte flipped at a derived position; must reject",
        n,
        pool,
        false,
        |i| slh_verify(&pks[i], &msgs[i], &bad_sigs[i]),
    );
    bench_verify(
        recorder,
        "slh_dsa_shake_256s.verify_wrong_msg",
        "SLH-DSA-SHAKE-256s verify of a valid signature against a different 32-byte message; must reject",
        n,
        pool,
        false,
        |i| slh_verify(&pks[i], &wrong_msgs[i], &sigs[i]),
    );

    SlhMaterial {
        pks,
        sigs,
        bad_sigs,
    }
}

// ---------------------------------------------------------------------------
// Phase 3: verification of the pair.
// ---------------------------------------------------------------------------

/// One participant authorization in wire form, plus two damaged variants.
struct PairWire {
    pk: [u8; PAIR_PK_LEN],
    sig: Box<[u8; PAIR_SIG_LEN]>,
    sig_bad_ml: Box<[u8; PAIR_SIG_LEN]>,
    sig_bad_slh: Box<[u8; PAIR_SIG_LEN]>,
}

fn concat_sig(ml: &MlSig, slh: &SlhSig) -> Box<[u8; PAIR_SIG_LEN]> {
    let mut bytes = Vec::with_capacity(PAIR_SIG_LEN);
    bytes.extend_from_slice(ml);
    bytes.extend_from_slice(slh);
    match bytes.into_boxed_slice().try_into() {
        Ok(sig) => sig,
        Err(_) => fail_internal("pair signature has the wrong length"),
    }
}

fn build_pairs(pool: usize, ml: &MlMaterial, slh: &SlhMaterial) -> Vec<PairWire> {
    (0..pool)
        .map(|i| {
            let mut pk = [0u8; PAIR_PK_LEN];
            pk[..ML_PK_LEN].copy_from_slice(&ml.pks[i]);
            pk[ML_PK_LEN..].copy_from_slice(&slh.pks[i]);
            PairWire {
                pk,
                sig: concat_sig(&ml.sigs[i], &slh.sigs[i]),
                sig_bad_ml: concat_sig(&ml.bad_sigs[i], &slh.sigs[i]),
                sig_bad_slh: concat_sig(&ml.sigs[i], &slh.bad_sigs[i]),
            }
        })
        .collect()
}

fn bench_pair_verify(config: &Config, recorder: &mut Recorder, msgs: &[Msg], pairs: &[PairWire]) {
    let n = config.pair_iters;
    let pool = pairs.len();
    bench_verify(
        recorder,
        "pair.verify_valid",
        "PQ-DUAL-v1 verify from wire bytes, both signatures valid; ML-DSA-87 checked first, then SLH-DSA-SHAKE-256s",
        n,
        pool,
        true,
        |i| pair_verify(&pairs[i].pk, &msgs[i], &pairs[i].sig, Order::MlFirst),
    );
    bench_verify(
        recorder,
        "pair.reject.ml_first.bad_slh",
        "Rejection, ML-DSA checked first: valid ML-DSA + invalid SLH-DSA (both components are computed)",
        n,
        pool,
        false,
        |i| {
            pair_verify(
                &pairs[i].pk,
                &msgs[i],
                &pairs[i].sig_bad_slh,
                Order::MlFirst,
            )
        },
    );
    bench_verify(
        recorder,
        "pair.reject.ml_first.bad_ml",
        "Rejection, ML-DSA checked first: invalid ML-DSA + valid SLH-DSA (stops after ML-DSA)",
        n,
        pool,
        false,
        |i| pair_verify(&pairs[i].pk, &msgs[i], &pairs[i].sig_bad_ml, Order::MlFirst),
    );
    bench_verify(
        recorder,
        "pair.reject.slh_first.bad_slh",
        "Rejection, SLH-DSA checked first: valid ML-DSA + invalid SLH-DSA (stops after SLH-DSA)",
        n,
        pool,
        false,
        |i| {
            pair_verify(
                &pairs[i].pk,
                &msgs[i],
                &pairs[i].sig_bad_slh,
                Order::SlhFirst,
            )
        },
    );
    bench_verify(
        recorder,
        "pair.reject.slh_first.bad_ml",
        "Rejection, SLH-DSA checked first: invalid ML-DSA + valid SLH-DSA (both components are computed)",
        n,
        pool,
        false,
        |i| {
            pair_verify(
                &pairs[i].pk,
                &msgs[i],
                &pairs[i].sig_bad_ml,
                Order::SlhFirst,
            )
        },
    );
}

// ---------------------------------------------------------------------------
// Phase 4: multi-threaded verification throughput.
// ---------------------------------------------------------------------------

struct ThreadResult {
    threads: usize,
    batch: usize,
    /// Wall time of each round in milliseconds, in the order they ran.
    wall_ms: Vec<f64>,
    /// Pair verifications per second of each round, in the order they ran.
    per_second: Vec<f64>,
}

impl ThreadResult {
    fn sorted_per_second(&self) -> Vec<f64> {
        let mut sorted = self.per_second.clone();
        sorted.sort_by(f64::total_cmp);
        sorted
    }

    fn median_per_second(&self) -> f64 {
        stats::nearest_rank(&self.sorted_per_second(), 50)
    }
}

/// Verifies every pair in `pairs` once on `threads` threads, the batch split
/// into contiguous chunks whose sizes differ by at most one. Returns the wall
/// time from the first thread starting work to the last one finishing.
fn verify_batch_once(pairs: &[PairWire], msgs: &[Msg], threads: usize) -> Duration {
    let total = pairs.len();
    let base = total / threads;
    let extra = total % threads;
    let barrier = Barrier::new(threads);

    let spans: Vec<(Instant, Instant, usize)> = thread::scope(|scope| {
        let mut handles = Vec::with_capacity(threads);
        let mut begin = 0;
        for worker in 0..threads {
            let len = base + usize::from(worker < extra);
            let range = begin..begin + len;
            begin += len;
            let barrier = &barrier;
            let spawned = thread::Builder::new()
                .stack_size(WORKER_STACK_BYTES)
                .spawn_scoped(scope, move || {
                    barrier.wait();
                    let start = Instant::now();
                    let mut accepted = 0;
                    for index in range {
                        let pair = &pairs[index];
                        if black_box(pair_verify(
                            black_box(&pair.pk),
                            &msgs[index],
                            &pair.sig,
                            Order::MlFirst,
                        )) {
                            accepted += 1;
                        }
                    }
                    (start, Instant::now(), accepted)
                });
            match spawned {
                Ok(handle) => handles.push(handle),
                Err(err) => fail_internal(&format!("could not start a verify thread: {err}")),
            }
        }
        handles
            .into_iter()
            .map(|handle| match handle.join() {
                Ok(span) => span,
                Err(_) => fail_internal("a verify thread panicked"),
            })
            .collect()
    });

    let accepted: usize = spans.iter().map(|span| span.2).sum();
    if accepted != total {
        fail_correctness(&format!(
            "multi-thread verify with {threads} threads accepted {accepted} of {total} valid pairs"
        ));
    }
    let first_start = spans.iter().map(|span| span.0).min();
    let last_end = spans.iter().map(|span| span.1).max();
    match (first_start, last_end) {
        (Some(start), Some(end)) => end - start,
        _ => fail_internal("multi-thread verify ran no threads"),
    }
}

fn bench_threads(
    config: &Config,
    logical_cores: usize,
    recorder: &mut Recorder,
    msgs: &[Msg],
    pairs: &[PairWire],
) -> (Vec<ThreadResult>, Vec<String>) {
    let batch = pairs.len();
    let mut thread_counts: Vec<usize> = THREAD_COUNTS
        .iter()
        .map(|&threads| threads.min(logical_cores))
        .collect();
    thread_counts.dedup();

    println!();
    println!(
        "pair verification throughput, batch of {batch} valid pairs, {} rounds per thread count",
        config.mt_rounds
    );
    println!(
        "{:>8} {:>16} {:>16} {:>16}   (pair verifications per second)",
        "threads", "min", "median", "max"
    );

    let mut results = Vec::new();
    let mut skipped = Vec::new();
    for threads in thread_counts {
        if threads > batch {
            let note = format!(
                "multi-thread run with {threads} threads skipped: the batch has only {batch} pairs"
            );
            println!("{threads:>8}   skipped: batch smaller than thread count");
            skipped.push(note);
            continue;
        }
        let mut wall_ms = Vec::with_capacity(config.mt_rounds);
        let mut per_second = Vec::with_capacity(config.mt_rounds);
        for _ in 0..config.mt_rounds {
            let wall = verify_batch_once(pairs, msgs, threads);
            recorder.count(true, batch);
            wall_ms.push(wall.as_secs_f64() * 1_000.0);
            per_second.push(batch as f64 / wall.as_secs_f64());
        }
        let result = ThreadResult {
            threads,
            batch,
            wall_ms,
            per_second,
        };
        let sorted = result.sorted_per_second();
        println!(
            "{:>8} {:>16.1} {:>16.1} {:>16.1}",
            threads,
            sorted[0],
            result.median_per_second(),
            sorted[sorted.len() - 1]
        );
        results.push(result);
    }
    (results, skipped)
}

// ---------------------------------------------------------------------------
// Checks that run before anything is measured.
// ---------------------------------------------------------------------------

struct SizeCheck {
    name: &'static str,
    actual: usize,
    expected: usize,
}

fn size_checks() -> [SizeCheck; 6] {
    [
        SizeCheck {
            name: "ML-DSA-87 public key",
            actual: ML_PK_LEN,
            expected: EXPECTED_ML_PK_LEN,
        },
        SizeCheck {
            name: "ML-DSA-87 signature",
            actual: ML_SIG_LEN,
            expected: EXPECTED_ML_SIG_LEN,
        },
        SizeCheck {
            name: "SLH-DSA-SHAKE-256s public key",
            actual: SLH_PK_LEN,
            expected: EXPECTED_SLH_PK_LEN,
        },
        SizeCheck {
            name: "SLH-DSA-SHAKE-256s signature",
            actual: SLH_SIG_LEN,
            expected: EXPECTED_SLH_SIG_LEN,
        },
        SizeCheck {
            name: "PQ-DUAL-v1 pair public key",
            actual: PAIR_PK_LEN,
            expected: EXPECTED_PAIR_PK_LEN,
        },
        SizeCheck {
            name: "PQ-DUAL-v1 pair signature",
            actual: PAIR_SIG_LEN,
            expected: EXPECTED_PAIR_SIG_LEN,
        },
    ]
}

/// The hard-coded crate versions must be the ones Cargo.lock resolved to.
fn check_versions() {
    let pairs = [
        ("fips204", FIPS204_VERSION, env!("PQ_BENCH_LOCK_FIPS204")),
        ("fips205", FIPS205_VERSION, env!("PQ_BENCH_LOCK_FIPS205")),
        ("sha3", SHA3_VERSION, env!("PQ_BENCH_LOCK_SHA3")),
        (
            "rand_core",
            RAND_CORE_VERSION,
            env!("PQ_BENCH_LOCK_RAND_CORE"),
        ),
    ];
    for (name, declared, locked) in pairs {
        if declared != locked {
            fail_internal(&format!(
                "crate version mismatch for {name}: main.rs says {declared}, Cargo.lock had {locked} at build time"
            ));
        }
    }
}

// ---------------------------------------------------------------------------
// The run.
// ---------------------------------------------------------------------------

fn run(config: &Config, args: &[String]) -> u8 {
    check_versions();
    let started = SystemTime::now();
    let run_clock = Instant::now();
    let logical_cores = thread::available_parallelism().map_or(1, usize::from);
    let setup_threads = config.setup_threads.unwrap_or(logical_cores);
    let release_build = env!("PQ_BENCH_PROFILE") == "release" && !cfg!(debug_assertions);

    println!("qubiqoin-pq-bench {}", env!("CARGO_PKG_VERSION"));
    println!(
        "mode            : {}",
        if config.quick {
            "quick (smoke run)"
        } else {
            "full"
        }
    );
    println!("host label      : {}", config.host_label);
    println!("cpu (as given)  : {}", config.cpu);
    println!("logical cores   : {logical_cores}");
    println!(
        "os / target     : {} / {}",
        std::env::consts::OS,
        env!("PQ_BENCH_TARGET")
    );
    println!("rustc           : {}", env!("PQ_BENCH_RUSTC_VERSION"));
    println!(
        "build           : profile {}, opt-level {}",
        env!("PQ_BENCH_PROFILE"),
        env!("PQ_BENCH_OPT_LEVEL")
    );
    println!(
        "crates          : fips204 {FIPS204_VERSION}, fips205 {FIPS205_VERSION}, sha3 {SHA3_VERSION}, rand_core {RAND_CORE_VERSION}"
    );
    println!("ML-DSA-87 sign  : hedged (try_sign draws 32 bytes from the OS per signature)");
    println!("SLH-DSA sign    : deterministic variant (hedged = false), same as upstream");
    if !release_build {
        println!("WARNING: this is not a release build; the timings are not representative.");
    }
    if let Some(fault) = config.inject_fault {
        println!(
            "SELF-TEST: fault {fault:?} injected on purpose; this run must stop with exit code {EXIT_CORRECTNESS} and write nothing."
        );
    }
    println!();

    // Sizes first: a mismatch must be the first thing anyone sees.
    let sizes = size_checks();
    let mismatches: Vec<String> = sizes
        .iter()
        .filter(|check| check.actual != check.expected)
        .map(|check| {
            format!(
                "{}: actual {} bytes, expected {} bytes",
                check.name, check.actual, check.expected
            )
        })
        .collect();
    if !mismatches.is_empty() {
        println!("!!! SIZE MISMATCH: the crates' constants differ from the expected sizes !!!");
        for line in &mismatches {
            println!("!!!   {line}");
        }
        println!();
    }
    println!("sizes in bytes (from the crates' constants)");
    for check in &sizes {
        println!(
            "  {:<32} {:>6}   expected {:>6}   {}",
            check.name,
            check.actual,
            check.expected,
            if check.actual == check.expected {
                "ok"
            } else {
                "MISMATCH"
            }
        );
    }
    println!();

    // Messages: one per index, and a different one per index for the
    // wrong-message tests.
    let msgs: Vec<Msg> = (0..config.ml_iters)
        .map(|index| derive(b"sighash", index))
        .collect();
    let wrong_msgs: Vec<Msg> = (0..config.ml_iters)
        .map(|index| derive(b"other-sighash", index))
        .collect();
    if msgs.iter().zip(&wrong_msgs).any(|(a, b)| a == b) {
        fail_internal("a wrong-message fixture equals the signed message");
    }

    let mut recorder = Recorder::default();
    print_header();
    let ml = bench_ml_dsa(config, &mut recorder, &msgs, &wrong_msgs);
    let slh = bench_slh_dsa(config, setup_threads, &mut recorder, &msgs, &wrong_msgs);
    let pairs = build_pairs(config.pool, &ml, &slh);
    bench_pair_verify(config, &mut recorder, &msgs, &pairs);
    let (thread_results, skipped_notes) = if config.no_mt {
        println!();
        println!("pair verification throughput on several threads: skipped (--no-mt)");
        (
            Vec::new(),
            vec!["The multi-thread throughput test was skipped (--no-mt).".to_string()],
        )
    } else {
        bench_threads(config, logical_cores, &mut recorder, &msgs, &pairs)
    };

    if config.inject_fault.is_some() {
        // The injected fault breaks the first ML-DSA fixture, so the run
        // cannot legitimately get this far.
        fail_internal("an injected fault was not detected by the correctness checks");
    }

    let finished = SystemTime::now();
    let wall_seconds = run_clock.elapsed().as_secs_f64();

    // Worst rejection cost among the four orderings, by p50.
    let reject_ids = [
        "pair.reject.ml_first.bad_slh",
        "pair.reject.ml_first.bad_ml",
        "pair.reject.slh_first.bad_slh",
        "pair.reject.slh_first.bad_ml",
    ];
    let worst_reject = reject_ids
        .iter()
        .copied()
        .max_by(|a, b| recorder.summary(a).p50.total_cmp(&recorder.summary(b).p50))
        .unwrap_or(reject_ids[0]);
    let pair_valid = recorder.summary("pair.verify_valid");
    let single_thread_per_second = 1_000_000.0 / pair_valid.p50;

    println!();
    println!(
        "pair verify, one thread : p50 {:.1} us = {:.1} pair verifications per second",
        pair_valid.p50, single_thread_per_second
    );
    println!(
        "worst rejection case    : {worst_reject}, p50 {:.1} us, p99 {:.1} us",
        recorder.summary(worst_reject).p50,
        recorder.summary(worst_reject).p99
    );
    println!(
        "correctness             : {} valid inputs accepted, {} invalid inputs rejected, 0 failures",
        recorder.valid_accepted, recorder.invalid_rejected
    );
    println!("run time                : {wall_seconds:.1} s");

    let mut notes = vec![
        "All times are wall-clock microseconds from std::time::Instant, one sample per call.".to_string(),
        "Percentiles use the nearest-rank method on the sorted samples (no interpolation). With 40 samples p99 equals the maximum.".to_string(),
        "Verification is measured from wire bytes: the public key is parsed inside the timed region.".to_string(),
        "Signing is measured with a private key already in memory; key generation is measured separately.".to_string(),
        "ML-DSA-87 signing uses try_sign(msg, ctx), which in fips204 is the hedged variant with 32 random bytes from the operating system.".to_string(),
        "SLH-DSA-SHAKE-256s signing uses try_sign(msg, ctx, hedged = false): the deterministic variant, same as the upstream code.".to_string(),
        "slh_dsa_shake_256s.sign and pair.sign come from the same loop: pair.sign is the ML-DSA signature plus the SLH-DSA signature timed as one region.".to_string(),
        "Invalid signatures have every bit of one byte flipped at a position derived from the iteration index. In ML-DSA-87 a flip inside the hint section at the end of the signature can be rejected early, which shows up as a low minimum.".to_string(),
        "distinct_inputs is the number of different (key, message, signature) inputs a measurement cycled over.".to_string(),
        "Pool entries beyond the timed SLH-DSA iterations were generated on several threads outside any timed region.".to_string(),
        "Multi-thread throughput is batch size divided by the wall time from the first worker starting to the last worker finishing; thread creation is excluded by a barrier. Threads are not pinned to cores.".to_string(),
        "No process priority or CPU affinity was set by the program.".to_string(),
    ];
    notes.extend(skipped_notes);

    let document = Json::obj([
        ("schema", Json::str("qubiqoin.pq-bench")),
        ("schema_version", Json::UInt(1)),
        ("size_mismatch", Json::Bool(!mismatches.is_empty())),
        ("size_mismatches", Json::strings(&mismatches)),
        (
            "generated_utc",
            json::utc_rfc3339(finished).map_or(Json::Null, Json::Str),
        ),
        (
            "started_utc",
            json::utc_rfc3339(started).map_or(Json::Null, Json::Str),
        ),
        ("run_seconds", Json::Num(wall_seconds)),
        (
            "mode",
            Json::str(if config.quick { "quick" } else { "full" }),
        ),
        ("arguments", Json::strings(args)),
        (
            "host",
            Json::obj([
                ("label", Json::str(&config.host_label)),
                ("cpu_name_as_given", Json::str(&config.cpu)),
                ("logical_cores", Json::uint(logical_cores)),
                ("os", Json::str(std::env::consts::OS)),
                ("os_family", Json::str(std::env::consts::FAMILY)),
                ("arch", Json::str(std::env::consts::ARCH)),
                ("target_triple", Json::str(env!("PQ_BENCH_TARGET"))),
            ]),
        ),
        (
            "build",
            Json::obj([
                ("package", Json::str(env!("CARGO_PKG_NAME"))),
                ("package_version", Json::str(env!("CARGO_PKG_VERSION"))),
                ("rustc_version", Json::str(env!("PQ_BENCH_RUSTC_VERSION"))),
                ("profile", Json::str(env!("PQ_BENCH_PROFILE"))),
                ("opt_level", Json::str(env!("PQ_BENCH_OPT_LEVEL"))),
                ("debug_assertions", Json::Bool(cfg!(debug_assertions))),
                ("is_release_build", Json::Bool(release_build)),
                (
                    "release_profile_in_manifest",
                    Json::obj([
                        ("opt-level", Json::str(env!("PQ_BENCH_RELEASE_OPT_LEVEL"))),
                        ("lto", Json::str(env!("PQ_BENCH_RELEASE_LTO"))),
                        (
                            "codegen-units",
                            Json::str(env!("PQ_BENCH_RELEASE_CODEGEN_UNITS")),
                        ),
                    ]),
                ),
                ("rustflags", Json::str(env!("PQ_BENCH_RUSTFLAGS"))),
                (
                    "target_features",
                    Json::str(env!("PQ_BENCH_TARGET_FEATURES")),
                ),
            ]),
        ),
        (
            "crates",
            Json::obj([
                ("fips204", Json::str(FIPS204_VERSION)),
                ("fips205", Json::str(FIPS205_VERSION)),
                ("sha3", Json::str(SHA3_VERSION)),
                ("rand_core", Json::str(RAND_CORE_VERSION)),
            ]),
        ),
        (
            "parameters",
            Json::obj([
                ("message_bytes", Json::uint(MSG_LEN)),
                (
                    "ml_dsa_87_context",
                    Json::str(String::from_utf8_lossy(CTX_ML)),
                ),
                (
                    "slh_dsa_shake_256s_context",
                    Json::str(String::from_utf8_lossy(CTX_SLH)),
                ),
                ("ml_dsa_87_signing", Json::str("hedged, try_sign(msg, ctx)")),
                (
                    "slh_dsa_shake_256s_signing",
                    Json::str("deterministic, try_sign(msg, ctx, hedged = false)"),
                ),
                ("ml_iters", Json::uint(config.ml_iters)),
                ("slh_keygen_iters", Json::uint(config.slh_keygen_iters)),
                ("slh_sign_iters", Json::uint(config.slh_sign_iters)),
                ("slh_verify_iters", Json::uint(config.slh_verify_iters)),
                ("pair_iters", Json::uint(config.pair_iters)),
                ("pool", Json::uint(config.pool)),
                ("mt_rounds", Json::uint(config.mt_rounds)),
                ("setup_threads", Json::uint(setup_threads)),
                ("warmup_calls_fast_ops", Json::uint(WARMUP_CALLS)),
                ("warmup_calls_slh_keygen_and_sign", Json::UInt(1)),
            ]),
        ),
        (
            "sizes",
            Json::obj([
                ("unit", Json::str("bytes")),
                ("ml_dsa_87_public_key", Json::uint(ML_PK_LEN)),
                ("ml_dsa_87_signature", Json::uint(ML_SIG_LEN)),
                ("ml_dsa_87_private_key", Json::uint(ML_SK_LEN)),
                ("slh_dsa_shake_256s_public_key", Json::uint(SLH_PK_LEN)),
                ("slh_dsa_shake_256s_signature", Json::uint(SLH_SIG_LEN)),
                ("slh_dsa_shake_256s_private_key", Json::uint(SLH_SK_LEN)),
                ("pair_public_key", Json::uint(PAIR_PK_LEN)),
                ("pair_signature", Json::uint(PAIR_SIG_LEN)),
                (
                    "pair_public_key_plus_signature",
                    Json::uint(PAIR_PK_LEN + PAIR_SIG_LEN),
                ),
                (
                    "expected",
                    Json::obj([
                        ("ml_dsa_87_public_key", Json::uint(EXPECTED_ML_PK_LEN)),
                        ("ml_dsa_87_signature", Json::uint(EXPECTED_ML_SIG_LEN)),
                        (
                            "slh_dsa_shake_256s_public_key",
                            Json::uint(EXPECTED_SLH_PK_LEN),
                        ),
                        (
                            "slh_dsa_shake_256s_signature",
                            Json::uint(EXPECTED_SLH_SIG_LEN),
                        ),
                        ("pair_public_key", Json::uint(EXPECTED_PAIR_PK_LEN)),
                        ("pair_signature", Json::uint(EXPECTED_PAIR_SIG_LEN)),
                    ]),
                ),
                ("all_match_expected", Json::Bool(mismatches.is_empty())),
            ]),
        ),
        (
            "measurements",
            Json::Arr(
                recorder
                    .measurements
                    .iter()
                    .map(|m| {
                        Json::obj([
                            ("id", Json::str(m.id)),
                            ("description", Json::str(m.description)),
                            ("threads", Json::UInt(1)),
                            ("unit", Json::str("microseconds")),
                            ("iterations", Json::uint(m.summary.iterations)),
                            ("distinct_inputs", Json::uint(m.distinct_inputs)),
                            ("min", Json::Num(m.summary.min)),
                            ("p50", Json::Num(m.summary.p50)),
                            ("p95", Json::Num(m.summary.p95)),
                            ("p99", Json::Num(m.summary.p99)),
                            ("max", Json::Num(m.summary.max)),
                            ("mean", Json::Num(m.summary.mean)),
                            ("total", Json::Num(m.summary.total)),
                        ])
                    })
                    .collect(),
            ),
        ),
        (
            "pair_verify_single_thread",
            Json::obj([
                ("p50_microseconds", Json::Num(pair_valid.p50)),
                ("per_second_at_p50", Json::Num(single_thread_per_second)),
            ]),
        ),
        (
            "worst_rejection_case",
            Json::obj([
                (
                    "selected_by",
                    Json::str("highest p50 of the four pair.reject measurements"),
                ),
                ("id", Json::str(worst_reject)),
                ("p50", Json::Num(recorder.summary(worst_reject).p50)),
                ("p95", Json::Num(recorder.summary(worst_reject).p95)),
                ("p99", Json::Num(recorder.summary(worst_reject).p99)),
                ("max", Json::Num(recorder.summary(worst_reject).max)),
            ]),
        ),
        (
            "multi_thread_pair_verify",
            Json::Arr(
                thread_results
                    .iter()
                    .map(|r| {
                        let sorted = r.sorted_per_second();
                        Json::obj([
                            ("threads", Json::uint(r.threads)),
                            ("batch", Json::uint(r.batch)),
                            ("rounds", Json::uint(r.wall_ms.len())),
                            (
                                "wall_milliseconds",
                                Json::Arr(r.wall_ms.iter().map(|&v| Json::Num(v)).collect()),
                            ),
                            (
                                "verifications_per_second",
                                Json::Arr(r.per_second.iter().map(|&v| Json::Num(v)).collect()),
                            ),
                            ("verifications_per_second_min", Json::Num(sorted[0])),
                            (
                                "verifications_per_second_median",
                                Json::Num(r.median_per_second()),
                            ),
                            (
                                "verifications_per_second_max",
                                Json::Num(sorted[sorted.len() - 1]),
                            ),
                        ])
                    })
                    .collect(),
            ),
        ),
        (
            "correctness",
            Json::obj([
                ("valid_inputs_accepted", Json::UInt(recorder.valid_accepted)),
                (
                    "invalid_inputs_rejected",
                    Json::UInt(recorder.invalid_rejected),
                ),
                ("failures", Json::UInt(0)),
            ]),
        ),
        ("operator_notes", Json::strings(&config.notes)),
        ("notes", Json::strings(&notes)),
    ]);

    match &config.out {
        Some(path) => {
            if let Some(parent) = path.parent()
                && !parent.as_os_str().is_empty()
                && let Err(err) = fs::create_dir_all(parent)
            {
                eprintln!("FATAL: cannot create {}: {err}", parent.display());
                return EXIT_INTERNAL;
            }
            if let Err(err) = fs::write(path, document.to_pretty()) {
                eprintln!("FATAL: cannot write {}: {err}", path.display());
                return EXIT_INTERNAL;
            }
            println!("results written to      : {}", path.display());
        }
        None => println!("results written to      : nowhere (no --out given)"),
    }

    if mismatches.is_empty() {
        0
    } else {
        eprintln!("FATAL: size mismatch, see the top of the output");
        EXIT_SIZE_MISMATCH
    }
}
