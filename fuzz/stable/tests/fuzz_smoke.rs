//! The stable-toolchain fuzz smoke harness: what CI runs on every push.
//!
//! For every target of `qbq-fuzz-harness`, in a fixed order, on one thread:
//!
//! (a) every seed of `fuzz/seeds/<target>/` and the files of the minimised
//!     corpus `fuzz/corpus/<target>/` (all of them; a fixed first part on
//!     the targets where one input costs many milliseconds);
//! (b) systematic mutations of every seed (`qbq_fuzz_harness::mutate`: bit
//!     flips, byte insertions and deletions, truncation at every offset,
//!     length-field extremes, duplicated sections), within a fixed budget
//!     per target;
//! (c) a fixed number of pseudo-random inputs from a fixed seed: half of
//!     them noise, half of them a seed with a random range overwritten.
//!
//! Every input runs under `catch_unwind`; a panic (of the code under test
//! or of a property check) is recorded with the input that caused it and
//! the run goes on. The process exits with status 1 if any input failed.
//!
//! The run is deterministic: the same seeds give the same inputs in the
//! same order, and the lines printed are the same except for the time.
//!
//!   cargo test --release -p qbq-fuzz-stable                 # everything
//!   cargo test --release -p qbq-fuzz-stable -- tx_decode    # some targets
//!
//! Environment:
//!   QBQ_FUZZ_NET=1       also run the targets that open a loopback listener
//!   QBQ_FUZZ_STRICT=1    known findings fail the run
//!   QBQ_FUZZ_SCALE=n     n times the mutation budget and random inputs
//!   QBQ_FUZZ_FAIL_DIR=d  write failing inputs to d (default: a temporary
//!                        directory)

use qbq_fuzz_harness::rng::Rng;
use qbq_fuzz_harness::{Target, alloc, findings, mutate, panics, seeds, targets};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Mutated inputs per target, shared between its seeds.
const MUTATION_BUDGET: usize = 60_000;
/// Pseudo-random inputs per target.
const RANDOM_INPUTS: usize = 6_000;
/// Corpus files replayed per target (divided by `Target::smoke_div`).
const CORPUS_FILES: usize = 2_048;
/// The seed of the pseudo-random inputs.
const RANDOM_SEED: u64 = 0x5155_4249_514f_494e; // "QUBIQOIN"
/// A safety valve, not a budget: the numbers of inputs are fixed per target
/// (`Target::smoke_div` makes them smaller for slow targets), so a run is
/// the same everywhere. Only on a machine many times slower than expected
/// does a target stop at this wall-clock time, and its line says so.
const TARGET_TIME: Duration = Duration::from_secs(90);

struct Failure {
    phase: &'static str,
    message: String,
    input: Vec<u8>,
}

struct Outcome {
    seeds: usize,
    corpus: usize,
    mutations: usize,
    random: usize,
    failures: Vec<Failure>,
    slowest: Duration,
    cut_short: bool,
}

fn run_one(t: &Target, phase: &'static str, input: &[u8], out: &mut Outcome) {
    let started = Instant::now();
    let result = catch_unwind(AssertUnwindSafe(|| (t.run)(input)));
    let took = started.elapsed();
    if took > out.slowest {
        out.slowest = took;
    }
    let mut message = None;
    let recorded = panics::take();
    if result.is_err() {
        message = Some(recorded.unwrap_or_else(|| "panic".to_string()));
    } else if let Some(p) = recorded {
        // A panic that did not unwind into this thread: a task of the
        // node's runtime or a worker thread died of it.
        message = Some(format!("PANIC ON ANOTHER THREAD: {p}"));
    } else if took > Duration::from_secs(u64::from(t.timeout_secs)) {
        message = Some(format!(
            "HANG: one input took {took:?} (limit {} s)",
            t.timeout_secs
        ));
    }
    if let Some(message) = message {
        // The same failure many times over is one failure: keep the
        // shortest input of each message.
        let same = |a: &str, b: &str| {
            let strip = |s: &str| {
                s.chars()
                    .filter(|c| !c.is_ascii_digit())
                    .collect::<String>()
            };
            strip(a) == strip(b)
        };
        match out.failures.iter_mut().find(|f| same(&f.message, &message)) {
            Some(f) => {
                if input.len() < f.input.len() {
                    f.input = input.to_vec();
                    f.phase = phase;
                    f.message = message;
                }
            }
            None => out.failures.push(Failure {
                phase,
                message,
                input: input.to_vec(),
            }),
        }
    }
}

fn random_len(rng: &mut Rng, max: usize) -> usize {
    // Short inputs most of the time, the full range now and then.
    match rng.below(8) {
        0 => rng.below(max as u64 + 1) as usize,
        1..=3 => rng.below(64) as usize,
        _ => rng.below((max as u64 / 4).max(1) + 1) as usize,
    }
}

fn run_target(t: &Target, scale: usize) -> Outcome {
    let mut out = Outcome {
        seeds: 0,
        corpus: 0,
        mutations: 0,
        random: 0,
        failures: Vec::new(),
        slowest: Duration::ZERO,
        cut_short: false,
    };
    // (a) seeds and corpus.
    let seed_files = seeds::read_dir(&seeds::seed_dir(t.name));
    for (_, bytes) in &seed_files {
        run_one(t, "seed", bytes, &mut out);
        out.seeds += 1;
    }
    // The corpus: every file, except on slow targets, where the first
    // `CORPUS_FILES / smoke_div` files by name are replayed (a fixed set).
    let corpus = seeds::read_dir(&seeds::corpus_dir(t.name));
    let take = (CORPUS_FILES / t.smoke_div.max(1)).max(8);
    for (_, bytes) in corpus.iter().take(take) {
        run_one(t, "corpus", bytes, &mut out);
        out.corpus += 1;
    }
    let started = Instant::now();
    let time = TARGET_TIME * scale as u32;
    // (b) systematic mutations, the budget shared between the seeds.
    if !seed_files.is_empty() {
        let per_seed = (MUTATION_BUDGET * scale / t.smoke_div.max(1) / seed_files.len()).max(8);
        for (_, bytes) in &seed_files {
            if started.elapsed() > time / 2 {
                out.cut_short = true;
                break;
            }
            let mut n = 0usize;
            mutate::for_each(bytes, per_seed, &mut |input| {
                // The budget is checked inside too: one large seed must not
                // take the whole time.
                if n % 256 == 0 && started.elapsed() > time / 2 {
                    out.cut_short = true;
                }
                // Never more than this seed's share, whatever its length.
                if n < per_seed && !out.cut_short {
                    run_one(t, "mutation", input, &mut out);
                    n += 1;
                }
            });
            out.mutations += n;
        }
    }
    // (c) pseudo-random inputs from a fixed seed.
    let mut rng = Rng::new(RANDOM_SEED ^ Rng::from_bytes(t.name.as_bytes()).next_u64());
    for i in 0..RANDOM_INPUTS * scale / t.smoke_div.max(1) {
        if i % 64 == 0 && started.elapsed() > time {
            out.cut_short = true;
            break;
        }
        let input = if i % 2 == 0 || seed_files.is_empty() {
            let len = random_len(&mut rng, t.max_len);
            rng.bytes(len)
        } else {
            // A seed with a random range overwritten by noise.
            let pick = rng.below(seed_files.len() as u64) as usize;
            let mut bytes = seed_files
                .get(pick)
                .map(|s| s.1.clone())
                .unwrap_or_default();
            if !bytes.is_empty() {
                let at = rng.below(bytes.len() as u64) as usize;
                let len = (1 + rng.below(16) as usize).min(bytes.len() - at);
                if let Some(range) = bytes.get_mut(at..at + len) {
                    rng.fill(range);
                }
            }
            bytes
        };
        run_one(t, "random", &input, &mut out);
        out.random += 1;
    }
    out
}

fn fail_dir() -> PathBuf {
    match std::env::var_os("QBQ_FUZZ_FAIL_DIR") {
        Some(d) => PathBuf::from(d),
        None => std::env::temp_dir().join("qbq-fuzz-smoke-failures"),
    }
}

fn main() {
    // `cargo test` passes its own flags; anything that is not a flag is a
    // target name (or a part of one) to run.
    let filters: Vec<String> = std::env::args()
        .skip(1)
        .filter(|a| !a.starts_with('-'))
        .collect();
    let scale: usize = std::env::var("QBQ_FUZZ_SCALE")
        .ok()
        .and_then(|v| v.parse().ok())
        .filter(|v| *v >= 1)
        .unwrap_or(1);
    let net = targets::p2p_net::net_allowed();

    panics::install_recording();

    let started = Instant::now();
    let (mut ran, mut skipped, mut inputs, mut failed) = (0usize, 0usize, 0usize, 0usize);
    for t in qbq_fuzz_harness::targets() {
        if !filters.is_empty() && !filters.iter().any(|f| t.name.contains(f.as_str())) {
            continue;
        }
        if t.needs_net && !net {
            println!(
                "fuzz_smoke: {:<24} skipped (opens a loopback listener; set QBQ_FUZZ_NET=1)",
                t.name
            );
            skipped += 1;
            continue;
        }
        let t0 = Instant::now();
        let out = run_target(t, scale);
        let n = out.seeds + out.corpus + out.mutations + out.random;
        inputs += n;
        ran += 1;
        println!(
            "fuzz_smoke: {:<24} {} seeds={} corpus={} mutations={} random={}{} failures={} [{:.1} s, slowest input {:.1} ms]",
            t.name,
            if out.failures.is_empty() {
                "ok  "
            } else {
                "FAIL"
            },
            out.seeds,
            out.corpus,
            out.mutations,
            out.random,
            if out.cut_short {
                " (time budget reached)"
            } else {
                ""
            },
            out.failures.len(),
            t0.elapsed().as_secs_f64(),
            out.slowest.as_secs_f64() * 1000.0,
        );
        if !out.failures.is_empty() {
            failed += 1;
            let dir = fail_dir();
            let _ = std::fs::create_dir_all(&dir);
            for (i, f) in out.failures.iter().enumerate() {
                let path = dir.join(format!("{}-{i}.bin", t.name));
                let _ = std::fs::write(&path, &f.input);
                let shown: String = f.message.chars().take(600).collect();
                println!(
                    "    {} input of {} bytes -> {}",
                    f.phase,
                    f.input.len(),
                    path.display()
                );
                println!("    {shown}");
            }
        }
    }
    let known = findings::counts();
    for (id, count) in &known {
        let what = findings::KNOWN
            .iter()
            .find(|k| k.0 == *id)
            .map_or("", |k| k.1);
        println!("fuzz_smoke: known finding {id} reproduced {count} times ({what})");
    }
    if std::env::var_os("QBQ_FUZZ_SHOW_ALLOC").is_some() {
        for (label, used, len) in alloc::worst() {
            println!(
                "fuzz_smoke: alloc {label}: at most {used} bytes (for an input of {len} bytes)"
            );
        }
    }
    println!(
        "fuzz_smoke: result: {}. {} targets run, {} skipped, {} inputs, {} targets failed, {} known findings reproduced; {:.1} s",
        if failed == 0 { "ok" } else { "FAILED" },
        ran,
        skipped,
        inputs,
        failed,
        known.len(),
        started.elapsed().as_secs_f64()
    );
    if failed != 0 {
        std::process::exit(1);
    }
}
