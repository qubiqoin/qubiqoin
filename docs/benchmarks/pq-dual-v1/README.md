# PQ-DUAL-v1 signature cost: first measurement

PQ-DUAL-v1 is the pair of signatures every QUBIQOIN spend is planned to carry:
ML-DSA-87 (FIPS 204) and SLH-DSA-SHAKE-256s (FIPS 205), both over the same
32-byte sighash. This report records what that pair costs on one development
machine, so block limits can be chosen from measurements instead of guesses.

Every number below was produced by `tools/pq-bench` and is copied from the JSON
files in this directory. Nothing is estimated unless it says so.

## Status

| Item | Result |
|---|---|
| Sizes | All six match the expected values (table below). No mismatch. |
| Correctness | 19,448 valid inputs accepted, 10,128 invalid inputs rejected, 0 failures. |
| Full run | One run, completed, exit code 0, 188.3 s. Not repeated, not selected from several. |
| Machine state | Not idle. See "Environment" and "Limitations". |
| Weaker hardware (8-vCPU seed server) | NOT RUN. |

The single-thread percentiles of the full run mix two kinds of core. Read
"Single-thread numbers on this hybrid CPU" before using any per-core figure.

## What was measured and how

The program is `tools/pq-bench` (package `qubiqoin-pq-bench`), a standalone
Cargo package that calls the same crates, at the same versions, and through the
same API calls as the upstream reference code
(`crates/krypton-crypto/src/sign.rs`).

| Crate | Version | Used for |
|---|---|---|
| `fips204` | 0.4.6 | ML-DSA-87 |
| `fips205` | 0.4.1 | SLH-DSA-SHAKE-256s |
| `sha3` | 0.10.9 | SHAKE256 for deriving test inputs |
| `rand_core` | 0.6.4 | OS randomness used by the two crates above |

The four are pinned exactly (`=x.y.z`) in `Cargo.toml`. All 23 registry
packages in the committed `Cargo.lock` have the same version and checksum as in
the upstream reference `Cargo.lock`.

Method:

- Each sample is one call timed with `std::time::Instant`. Results are in
  microseconds. Percentiles use the nearest-rank method, so every reported value
  is a value that was measured. With 40 samples, p99 equals the maximum.
- Message: 32 bytes, as a transaction sighash would be.
- Context strings differ per component: `Qubiqoin/bench/pqdual-v1/ml-dsa-87` and
  `Qubiqoin/bench/pqdual-v1/slh-dsa-shake-256s`.
- Inputs change every iteration. Seeds and messages are derived with SHAKE256
  from a counter. ML-DSA tests use 2,000 different keys and messages. SLH-DSA
  and pair verification cycle over a pool of 512 different keys, messages and
  signatures (`distinct_inputs` in the JSON).
- Results pass through `std::hint::black_box`.
- Verification is timed from wire bytes: the public key is parsed inside the
  timed region, then used to verify. This is what a node has to do.
- Signing is timed with the private key already in memory. Key generation is
  measured separately.
- ML-DSA-87 signing uses `try_sign(msg, ctx)`. In `fips204` this is the hedged
  variant: 32 random bytes from the operating system per signature.
- SLH-DSA-SHAKE-256s signing uses `try_sign(msg, ctx, hedged = false)`: the
  deterministic variant, same as upstream.
- `pair.sign` is the ML-DSA signature followed by the SLH-DSA signature, timed
  as one region. `slh_dsa_shake_256s.sign` is the SLH-DSA part of that same
  loop.
- Invalid signatures have one byte inverted at a position derived from the
  iteration index. Wrong-message tests verify a valid signature against a
  different 32-byte message.
- Pair verification takes `pk = ml_pk || slh_pk` and `sig = ml_sig || slh_sig`.
  Both must verify. The second component is not checked when the first fails.
- Multi-thread throughput: a batch of 512 valid pairs is split into contiguous
  chunks whose sizes differ by at most one, one chunk per thread
  (`std::thread::scope`). Throughput is 512 divided by the wall time from the
  first worker starting to the last worker finishing. A barrier keeps thread
  creation out of the timing. Five rounds per thread count. Threads are not
  pinned.
- Before a timed loop there are untimed warm-up calls (16 for fast operations,
  1 for SLH-DSA key generation and signing).
- The 472 pool entries beyond the 40 timed SLH-DSA signatures were produced on
  32 threads outside any timed region (63.4 s).
- The program stops with exit code 1, and writes nothing, if a valid signature
  fails to verify or an invalid one verifies. This was tested with
  `--inject-fault` (commands below).

## Command lines

All commands were run in PowerShell. `CARGO_TARGET_DIR` keeps build output in
the repository's git-ignored `target` directory. `<repo>` stands for the
absolute path of the repository root on the development machine; everything
else is as typed.

```powershell
$env:CARGO_TARGET_DIR = "<repo>\target"
cd <repo>\tools\pq-bench

# Lock file: created by the first build, then one package moved to the version
# the upstream lock file uses.
cargo build --release
cargo update -p zeroize --precise 1.9.1

# Checks. All passed.
cargo fmt --check
cargo clippy --release -- -D warnings
cargo clippy --release --locked --all-targets -- -D warnings
cargo test --release --locked          # 15 unit tests
cargo build --release --locked
```

Smoke run, then the self-test of the correctness checks (from the repository
root):

```powershell
cd <repo>
cargo run --release --locked --manifest-path tools\pq-bench\Cargo.toml -- --quick --cpu "Intel Core i9-13900K (24 cores / 32 threads)" --host-label dev-windows-i9-13900k --out target\pq-bench-smoke.json
# exit code 0

target\release\qubiqoin-pq-bench.exe --quick --inject-fault valid-rejected --out target\pq-bench-fault-probe.json
# exit code 1, "ml_dsa_87.verify_valid: input 0 returned false, expected true", no file written
target\release\qubiqoin-pq-bench.exe --quick --inject-fault invalid-accepted --out target\pq-bench-fault-probe.json
# exit code 1, "ml_dsa_87.verify_invalid_sig: input 0 returned true, expected false", no file written
```

The full run that produced `dev-windows-i9-13900k.json`:

```powershell
cargo run --release --locked --manifest-path tools\pq-bench\Cargo.toml -- --cpu "Intel Core i9-13900K (24 cores / 32 threads)" --host-label dev-windows-i9-13900k --out docs\benchmarks\pq-dual-v1\dev-windows-i9-13900k.json --note "The machine was not otherwise idle-verified: other heavy work could not be closed for this run." --note "Another process may have been mining on 4 CPU threads at the same time on this machine; this is a known source of noise."
```

The two diagnostic runs, each restricted to one logical CPU (`<cpu>` was 10 for
the P-core run and 30 for the E-core run; `<kind>` is `p-core` or `e-core`):

```powershell
$a = '--quick --no-mt --ml-iters 400 --pool 8 --slh-keygen-iters 8 --slh-sign-iters 8 --slh-verify-iters 400 --pair-iters 400 --cpu "Intel Core i9-13900K (24 cores / 32 threads)" --host-label dev-windows-i9-13900k-pinned-<kind> --out docs\benchmarks\pq-dual-v1\diagnostic-pinned-<kind>.json --note "..." --note "..."'
$p = Start-Process -FilePath target\release\qubiqoin-pq-bench.exe -ArgumentList $a -PassThru -NoNewWindow -RedirectStandardOutput target\pq-bench-diagnostic-<kind>.log -RedirectStandardError target\pq-bench-diagnostic-<kind>.log.err
$p.ProcessorAffinity = [IntPtr]([int64]1 -shl <cpu>)
$p.WaitForExit()
```

Both diagnostic runs finished and wrote their JSON with 0 correctness failures.
Their process exit codes were not captured by this launcher.

The exact `--note` texts are in each JSON file under `operator_notes`, and the
full argument list under `arguments`.

## Environment

| Field | Value |
|---|---|
| Host label | `dev-windows-i9-13900k` |
| CPU, as given on the command line | Intel Core i9-13900K (24 cores / 32 threads) |
| CPU, as Windows reports it | 13th Gen Intel(R) Core(TM) i9-13900K, 24 cores, 32 logical processors |
| Core types | 8 P-cores with two hardware threads each (logical CPUs 0-15) and 16 E-cores (logical CPUs 16-31), from `GetLogicalProcessorInformationEx` |
| Logical cores seen by the program | 32 (`std::thread::available_parallelism`) |
| RAM | 64 GB |
| OS | Windows 11 Pro, version 10.0.26300, `windows` / `x86_64` |
| Target triple | `x86_64-pc-windows-msvc` |
| Toolchain | rustc 1.98.0 (88d9e12ae 2026-08-18), cargo 1.98.0 (797e8a9bc 2026-08-05) |
| Build profile | `release`: `opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, no debug assertions |
| RUSTFLAGS | none |
| Compiler target features | `cmpxchg16b,fxsr,sse,sse2,sse3` (baseline x86-64; no `-C target-cpu=native`, so the compiler generated no AVX2 code) |
| Full run | started 2026-12-03T20:30:37Z, finished 2026-12-03T20:33:45Z, 188.3 s |
| Process priority / affinity | not set for the full run |

Known noise during the run:

- The machine was not otherwise idle-verified. Other heavy work could not be
  closed.
- Another process may have been mining on 4 CPU threads at the same time.
- Observed: per-logical-CPU utility
  (`Get-Counter '\Processor Information(*)\% Processor Utility'`) sampled a few
  minutes before the run showed 10 of 32 logical CPUs above 30 %, and a sample a
  few minutes after it showed 16 of 32 above 30 %. The benchmark was not running
  during either sample.

## Sizes

Taken from the crates' own constants and checked in code against the expected
values. The program prints a mismatch first and exits with code 3 if any
differ. None did.

| Object | Bytes | Expected | Match |
|---|---:|---:|---|
| ML-DSA-87 public key | 2,592 | 2,592 | yes |
| ML-DSA-87 signature | 4,627 | 4,627 | yes |
| SLH-DSA-SHAKE-256s public key | 64 | 64 | yes |
| SLH-DSA-SHAKE-256s signature | 29,792 | 29,792 | yes |
| Pair public key | 2,656 | 2,656 | yes |
| Pair signature | 34,419 | 34,419 | yes |
| Pair public key + signature | 37,075 | | |

Not asserted, for information: private keys are 4,896 bytes (ML-DSA-87) and
128 bytes (SLH-DSA-SHAKE-256s). The SLH-DSA signature is 86.6 % of the pair
signature.

## Results: single thread

From `dev-windows-i9-13900k.json`. Microseconds. Trailing zeros dropped.

| Operation | Iterations | min | p50 | p95 | p99 |
|---|---:|---:|---:|---:|---:|
| `ml_dsa_87.keygen` | 2000 | 169.6 | 179.6 | 374.3 | 427.3 |
| `ml_dsa_87.sign` | 2000 | 176.7 | 365.7 | 1079.1 | 1650.3 |
| `ml_dsa_87.verify_valid` | 2000 | 150.5 | 164.3 | 367.4 | 456.3 |
| `ml_dsa_87.verify_invalid_sig` | 2000 | 23.1 | 229.1 | 384.8 | 444.3 |
| `ml_dsa_87.verify_wrong_msg` | 2000 | 149.8 | 335.8 | 388.5 | 475.0 |
| `slh_dsa_shake_256s.keygen` | 40 | 137740.0 | 145042.3 | 230574.0 | 235152.0 |
| `slh_dsa_shake_256s.sign` | 40 | 1540587.3 | 1659729.0 | 1889389.7 | 2166574.7 |
| `slh_dsa_shake_256s.verify_valid` | 1000 | 1955.7 | 3850.7 | 4120.7 | 4287.6 |
| `slh_dsa_shake_256s.verify_invalid_sig` | 1000 | 1917.5 | 3803.9 | 4093.4 | 4311.0 |
| `slh_dsa_shake_256s.verify_wrong_msg` | 1000 | 1915.5 | 3830.9 | 4116.1 | 4249.8 |
| `pair.sign` | 40 | 1540782.0 | 1659989.2 | 1890064.5 | 2166851.4 |
| `pair.verify_valid` | 1000 | 2121.8 | 4069.2 | 4450.8 | 4574.6 |
| `pair.reject.ml_first.bad_slh` | 1000 | 2082.8 | 3134.5 | 4407.7 | 4532.6 |
| `pair.reject.ml_first.bad_ml` | 1000 | 23.9 | 334.1 | 367.5 | 433.3 |
| `pair.reject.slh_first.bad_slh` | 1000 | 1922.3 | 2866.9 | 4151.0 | 4498.7 |
| `pair.reject.slh_first.bad_ml` | 1000 | 2040.3 | 3015.7 | 4459.2 | 4641.5 |

In plain units, at p50: signing one pair takes 1.66 s, almost all of it
SLH-DSA; verifying one pair takes 4.07 ms, of which ML-DSA is about 0.16 ms to
0.34 ms.

Notes on reading the table:

- ML-DSA-87 signing has a long tail by design (it retries internally until a
  candidate passes its checks), so p99 is several times p50.
- `ml_dsa_87.verify_invalid_sig` and `pair.reject.ml_first.bad_ml` have a
  minimum near 23 microseconds. A flipped byte that lands in the hint section
  at the end of an ML-DSA signature is rejected while decoding. Any other
  position costs a full verification.
- A wrong message, or a flipped byte, costs the same as a valid verification
  for SLH-DSA: there is no early exit.

## Rejection cost of an invalid pair

| Check order | Valid ML-DSA + invalid SLH-DSA | Invalid ML-DSA + valid SLH-DSA |
|---|---|---|
| ML-DSA first | both computed: p50 3134.5, p99 4532.6, max 6633.0 | stops after ML-DSA: p50 334.1, p99 433.3, max 550.8 |
| SLH-DSA first | stops after SLH-DSA: p50 2866.9, p99 4498.7, max 7248.1 | both computed: p50 3015.7, p99 4641.5, max 5955.8 |

Microseconds, 1,000 iterations each.

- The worst case is an invalid pair that costs as much as a valid one. Budget
  for it with the full verification cost: p99 up to 4641.5 microseconds across
  the four cases and 4574.6 for a valid pair. The largest single sample among
  the rejection cases was 7248.1 microseconds.
- Checking ML-DSA first is the better order. It makes one of the two cases
  roughly an order of magnitude cheaper (p50 334.1 instead of about 3000) and
  costs nothing in the other. Checking SLH-DSA first has no cheap case.
- The two "both computed" cases and `pair.verify_valid` do the same work. Their
  p50 values differ (3134.5, 3015.7, 4069.2) because the benchmark thread moved
  between core types while they were being measured, not because of the
  algorithms. See the next section.

## Results: pair verification on several threads

Batch of 512 valid pairs, 5 rounds per thread count. Pair verifications per
second.

| Threads | min | median | max | median / threads |
|---:|---:|---:|---:|---:|
| 1 | 370.5 | 380.6 | 400.1 | 380.6 |
| 2 | 736.1 | 745.6 | 769.5 | 372.8 |
| 4 | 1452.2 | 1497.5 | 1533.7 | 374.4 |
| 8 | 2557.3 | 2596.4 | 2670.2 | 324.5 |
| 16 | 2949.9 | 3278.6 | 3771.3 | 204.9 |
| 32 | 3577.4 | 4015.5 | 4111.7 | 125.5 |

With all 32 threads the machine verified 4015.5 pairs per second (median),
10.6 times the one-thread figure. Scaling stops being linear after 8 threads:
this CPU has 8 fast cores and 16 slower ones, the remaining 8 logical CPUs are
second hardware threads on the fast cores, and other work was running.

## Single-thread numbers on this hybrid CPU

The full run shows two populations. For `pair.verify_valid` the minimum is
2121.8 microseconds and the p50 is 4069.2. The one-thread row of the batch test
measured the same operation at 380.6 per second, which is 2627.8 microseconds
per pair. The scheduler was free to move the benchmark thread between fast and
slow cores, and it did.

Two short diagnostic runs, each restricted to one logical CPU, separate the two
populations. They use reduced iteration counts (400 per verify measurement, 8
per SLH-DSA sign and keygen, 8 distinct pairs) and are not the headline result.
Files: `diagnostic-pinned-p-core.json`, `diagnostic-pinned-e-core.json`.

| Operation, p50 / p99 in microseconds | P-core thread (logical CPU 10) | E-core (logical CPU 30) |
|---|---|---|
| `ml_dsa_87.sign` | 319.8 / 1325.3 | 636.5 / 2306.1 |
| `ml_dsa_87.verify_valid` | 152.7 / 209.0 | 330.4 / 390.8 |
| `slh_dsa_shake_256s.sign` (8 samples) | 1620249.2 / 1645903.5 | 2881742.9 / 2933414.3 |
| `slh_dsa_shake_256s.verify_valid` | 2100.5 / 3845.0 | 3909.2 / 5200.4 |
| `pair.verify_valid` | 2296.3 / 4273.8 | 4214.1 / 5456.5 |
| Pair verifications per second at p50 | 435.5 | 237.3 |

What this shows:

- The full run's single-thread verification p50 values (pair 4069.2, SLH-DSA
  3850.7) match the E-core run. Its minimums, and its SLH-DSA signing times
  (p50 1.66 s), match the P-core run.
- For this work an E-core took about 1.8 to 2.2 times as long as a P-core
  thread.
- So "per core" has no single answer on this machine: about 435 pair
  verifications per second on a P-core thread, about 237 on an E-core.

Caveats for the diagnostic runs: the machine was not idle; logical CPU 10 was
itself about 60 % busy with other work when it was chosen (no P-core was free),
which is the likely reason for its high p95 and p99; affinity was set by the
launching shell immediately after process start, not before it.

## Derived figures

The p50 used here is the full run's `pair.verify_valid` p50 of 4069.2
microseconds, as planned. It is the conservative choice: it is the E-core
figure.

(a) Pair verifications per second per core at p50:
`1,000,000 / 4069.2 = 245.7` per second.
For comparison: 380.6 per second in the one-thread batch test of the same run,
435.5 on a pinned P-core thread, 237.3 on a pinned E-core.

(b) Single-signer inputs per second one core can verify: one single-signer
input needs exactly one pair verification, so the figure is the same,
**245.7 inputs per second per core** at p50. This counts signature
verification only. Computing the sighash, running the script, and looking up
the spent output are not included.

(c) Bytes per single-signer input witness:
`2,656 + 34,419 = 37,075` bytes. Script and encoding overhead (length
prefixes, the outpoint, sequence, any script bytes) is extra and not counted.

(d) Inputs that fit in 4 MiB, ignoring all other overhead:
`floor(4,194,304 / 37,075) = 113` inputs (4,189,475 bytes, 4,829 bytes left).
This is an **upper bound**. Real blocks carry headers, outputs and encoding
overhead, so the real number is lower.

(e) Estimated time to verify 113 such inputs, using the measured throughput:

| Basis | Throughput | Time for 113 inputs |
|---|---:|---:|
| 1 core, single-thread p50 (4069.2 microseconds each) | 245.7 per second | 459.8 ms |
| 1 core, single-thread p99 (4574.6 microseconds each) | 218.6 per second | 516.9 ms |
| 1 thread, batch test median | 380.6 per second | 296.9 ms |
| All 32 threads, batch test median | 4015.5 per second | 28.1 ms |
| All 32 threads, slowest of 5 rounds | 3577.4 per second | 31.6 ms |

These are estimates, not measurements of a 113-input block. The 32-thread
throughput was measured on a batch of 512, which gives each thread 16 pairs;
113 inputs give each thread 3 or 4, so the real parallel time for one block
would be less even and probably somewhat worse.

For the signer: one pair signature took 1.66 s at p50 and 2.17 s at worst in
the full run (40 samples; the p50 matches the pinned P-core run), and 2.88 s
at p50 on a pinned E-core (8 samples). A
transaction with several inputs pays this once per input unless signing is
done in parallel.

## Second host: the 8-vCPU seed server

Added 2026-12-04. Same program, built on the host from the public repository
at commit `3c19067` with `cargo build --release --locked`, run once by an
unprivileged user. File: `seed1-linux-8vcpu.json`.

| Field | Value |
|---|---|
| Host label | `seed1-linux-8vcpu` |
| CPU | AMD EPYC 9355P, 8 vCPU (KVM guest; the physical host is shared and its load is unknown) |
| RAM / OS | 31 GiB, Ubuntu 24.04.5, kernel 6.8 |
| Target / toolchain | `x86_64-unknown-linux-gnu`, rustc 1.98.0 |
| Run | one full run, exit code 0, 260.0 s, 0 correctness failures |

Single thread, microseconds:

| Operation | Iterations | min | p50 | p95 | p99 |
|---|---:|---:|---:|---:|---:|
| `ml_dsa_87.sign` | 2000 | 201.0 | 412.6 | 1109.4 | 1678.7 |
| `ml_dsa_87.verify_valid` | 2000 | 168.9 | 191.5 | 248.5 | 257.6 |
| `slh_dsa_shake_256s.keygen` | 40 | 149281.7 | 158900.7 | 181855.8 | 200004.6 |
| `slh_dsa_shake_256s.sign` | 40 | 1873645.7 | 1963084.6 | 2107580.3 | 2139801.5 |
| `slh_dsa_shake_256s.verify_valid` | 1000 | 2268.7 | 2900.9 | 3719.8 | 3919.3 |
| `pair.sign` | 40 | 1873882.8 | 1963385.7 | 2108300.0 | 2140927.1 |
| `pair.verify_valid` | 1000 | 2380.4 | 2667.8 | 3452.1 | 3793.3 |

Worst rejection case: `pair.reject.slh_first.bad_ml`, p50 2695.3, p99 3678.7.

Pair verifications per second on several threads (batch of 512, 5 rounds):

| Threads | min | median | max |
|---:|---:|---:|---:|
| 1 | 333.3 | 357.8 | 362.9 |
| 2 | 665.2 | 714.9 | 738.5 |
| 4 | 1316.3 | 1387.0 | 1422.8 |
| 8 | 1940.9 | 2086.5 | 2533.0 |

Derived for this host, same method as above: one vCPU verifies 374.8
single-signer inputs per second at p50; the 113-input upper bound of a 4 MiB
block takes about 301 ms on one vCPU at p50, about 429 ms at p99, and about
54 ms on all eight at the median batch rate. Producing one pair signature took
1.96 s at p50.

Reading the two hosts together: a full block of signatures verifies in well
under one second on a single core of either machine, against a 60-second
block target. Verification is not the constraint. Block space is: 113
single-signer inputs per block at most.

## Limitations

- **Two machines, one run each.** A desktop i9-13900K and an 8-vCPU cloud
  guest. Hardware weaker than these (older laptops, low-end VPS) is **NOT RUN**.
- **One run.** The full benchmark was run once. There is no run-to-run
  variance estimate.
- **The machine was not idle.** It was not otherwise idle-verified, a miner may
  have been using 4 threads, and 10 to 16 of 32 logical CPUs were seen busy
  around the run. All figures include that noise.
- **Hybrid CPU, threads not pinned in the full run.** Single-thread percentiles
  mix P-core and E-core samples. The pinned diagnostic runs are small and were
  also taken on a busy machine.
- **Not a constant-time analysis.** Nothing here says whether signing or key
  generation leaks secrets through timing.
- **Not a security evaluation.** Neither the algorithms, nor the crates, nor
  the idea of pairing them was evaluated.
- **The crates are not FIPS-validated modules.** `fips204` and `fips205`
  implement the FIPS 204 and FIPS 205 algorithms; they are not validated
  cryptographic modules.
- **Portable build.** No `-C target-cpu=native`; a build that lets the compiler
  use AVX2, or an implementation with hand-written vector code, may be faster.
  Other implementations of the same algorithms were not compared.
- **Signature verification only.** No transaction parsing, sighash
  computation, script execution, database access or network cost.
- **Small samples for slow operations.** SLH-DSA signing and key generation
  have 40 samples; their p99 is the maximum.
- **Warm caches.** Verification loops ran back to back on data already in
  memory. A node verifying a freshly received block may see colder caches.
- **ML-DSA-87 signing is hedged, SLH-DSA signing is deterministic,** matching
  the upstream calls. Other variants were not measured.

## Files

| File | Content |
|---|---|
| `dev-windows-i9-13900k.json` | The full run. Source of every headline number. |
| `diagnostic-pinned-p-core.json` | Reduced run restricted to logical CPU 10 (P-core thread). |
| `diagnostic-pinned-e-core.json` | Reduced run restricted to logical CPU 30 (E-core). |
| `../../../tools/pq-bench/` | The benchmark: `Cargo.toml`, `Cargo.lock`, `build.rs`, `src/`. |

Each JSON file records: schema version, UTC start and end time, host label, CPU
name as given, logical cores, OS, target triple, rustc version (captured at
build time by `build.rs`), crate versions, build profile, sizes, every
measurement (iterations, distinct inputs, min, p50, p95, p99, max, mean), the
multi-thread rounds, correctness counts, and the operator's notes.
