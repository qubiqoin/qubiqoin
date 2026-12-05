# Fuzzing QUBIQOIN

Every parser of untrusted input has a fuzz target here: bytes and text from
the network, from files, from another wallet, from a remote node, from an
update server. A target does not only look for crashes. It asserts
properties: canonical encodings, round trips, two code paths that must
agree, allocation bounds, and what must never be accepted.

This directory is a Cargo workspace of its own. The root manifest of the
repository does not list it and needed no change.

```
fuzz/
  Cargo.toml          the workspace; the package `qubiqoin-fuzz` holds the libFuzzer binaries
  fuzz_targets/       one libFuzzer binary per target (generated, four lines each)
  harness/            `qbq-fuzz-harness`: the property checks, one `fn(&[u8])` per target
    src/targets/      core_tx, core_block, core_policy, core_misc, crypto, p2p, p2p_net,
                      wallet, client, light, update, node, node_net, store, walletd
    src/bin/seedgen.rs  writes seeds/ from docs/spec/vectors and the crates' own encoders
  stable/             `qbq-fuzz-stable`: the deterministic smoke harness (stable toolchain, CI)
  seeds/<target>/     the seed corpus (committed)
  corpus/<target>/    the minimised corpus of the libFuzzer runs (committed)
  findings/<id>/      the minimised input of every finding, with a note
  targets.tsv         name, critical, needs loopback, timeout, crate (generated)
  docker/             the container the libFuzzer targets run in
  scripts/            sync.ps1 (build against a commit, not the working tree), gen-targets.py
```

The two harnesses call the same functions, so a property is written once.
`qbq_fuzz_harness::targets::ALL` is the list of targets with the entry
point and the properties of each; the audit report
`docs/audit/2026-12-04-fuzzing.md` has the same table with the results.

## The stable harness (everywhere, every push)

Needs only the pinned stable toolchain. For every target, on one thread and
in a fixed order: every seed and the corpus files (all of them; a fixed first part on slow targets); systematic mutations of
every seed (bit flips, byte insertions and deletions, truncation at every
offset, length-field extremes, duplicated sections); pseudo-random inputs
from a fixed seed. The numbers of inputs are fixed, so a run is the same
on every machine.

```
cd fuzz
cargo test --release -p qbq-fuzz-stable                 # all targets, about one minute
cargo test --release -p qbq-fuzz-stable -- psqt         # targets whose name contains "psqt"
```

Environment:

| Variable | Effect |
|---|---|
| `QBQ_FUZZ_NET=1` | also run the four targets that open a listener on `127.0.0.1` (`p2p_frame`, `p2p_handshake`, `client_json`, `node_headers`; skipped otherwise) |
| `QBQ_FUZZ_STRICT=1` | known findings (`harness/src/findings.rs`) fail the run instead of being counted |
| `QBQ_FUZZ_SCALE=n` | `n` times the mutations and random inputs |
| `QBQ_FUZZ_FAIL_DIR=dir` | where failing inputs are written (default: the system's temporary directory) |
| `QBQ_FUZZ_SHOW_ALLOC=1` | print the largest allocation seen per decoder |

A failing input is written to a file and its message printed; the exit
status is 1. `findings::KNOWN` lists the findings that are reported and not
fixed yet: their checks count instead of failing, so the suite stays green
until the owner fixes the code. When a fix lands, remove the entry (and the
`#[ignore]` of its regression test).

On Windows, build against a commit rather than the live working tree when
others are editing it:

```
powershell -File fuzz\scripts\sync.ps1 -Refresh     # git archive HEAD -> .local\fuzz\src, mirror fuzz\
cd .local\fuzz\src\fuzz
cargo test --release -p qbq-fuzz-stable --target-dir ..\..\target -j 6
```

## The libFuzzer targets (nightly, Linux container)

cargo-fuzz needs a nightly compiler and works best on Linux, so the targets
run in a container. Everything it creates is named `qbq-fuzz*`.

```
powershell -File fuzz\scripts\sync.ps1 -Refresh     # the commit to fuzz -> .local\fuzz\src
powershell -File fuzz\docker\run.ps1 image          # build the image qbq-fuzz:1 (once)
powershell -File fuzz\docker\run.ps1 up             # container qbq-fuzz-run: --cpus 8 --memory 12g
powershell -File fuzz\docker\run.ps1 sh sync        # copy the read-only sources to /work
powershell -File fuzz\docker\run.ps1 sh build       # cargo fuzz build, all targets

powershell -File fuzz\docker\run.ps1 sh run tx_decode 1200    # one target, 20 minutes
powershell -File fuzz\docker\run.ps1 sh all 8                 # all targets, 8 at a time:
                                                              # 20 min for the critical ones, 5 min for the rest
powershell -File fuzz\docker\run.ps1 sh stats                 # the table of results
powershell -File fuzz\docker\run.ps1 sh cmin tx_decode        # minimise its corpus into out\cmin
powershell -File fuzz\docker\run.ps1 sh stable                # the stable harness, listener targets included
powershell -File fuzz\docker\run.ps1 down
```

The sources are mounted read-only (`.local\fuzz\src`, a `git archive` of
the commit plus a mirror of this directory) and copied to `/work` inside
the container. Corpora, crash artifacts, logs and statistics are written to
`.local\fuzz\out` on the host. After a campaign, copy `out\cmin\<target>`
to `fuzz\corpus\<target>`.

On a Linux machine with a nightly toolchain and `cargo install cargo-fuzz`
the container is not needed:

```
cargo +nightly fuzz run tx_decode fuzz/corpus/tx_decode fuzz/seeds/tx_decode -- -max_total_time=1200
```

A run that crashes is restarted until its time is used (`fuzz.sh run`), so
one bug does not end a campaign. To go on past a finding that was just made
without rebuilding, name it: `QBQ_FUZZ_KNOWN=QBQ-F-7`.

## Reproducing a finding

Every finding has a directory `findings/<id>/` with the minimised input and
a note, and a regression test in the crate it is in
(`crates/<crate>/tests/fuzz_regress_*.rs`; `#[ignore = "QBQ-F-n: ..."]`
while it still fails).

```
# The regression test, on the stable toolchain:
cargo test -p qubiqoin-wallet-core --test fuzz_regress_psqt -- --ignored

# The property check on the stored input, stable toolchain:
cd fuzz
QBQ_FUZZ_STRICT=1 cargo test --release -p qbq-fuzz-stable -- psqt_decode

# The input in the libFuzzer binary (container):
powershell -File fuzz\docker\run.ps1 sh repro psqt_decode /work/fuzz/findings/QBQ-F-1/input
```

The minimised inputs of the findings are also in `seeds/` or `corpus/` of
their target, so both harnesses replay them on every run.

## Adding a target

1. Write `pub fn my_target(data: &[u8])` in a module of
   `harness/src/targets/`. Decode, then assert: use `prop!` and `prop_eq!`
   for properties, `alloc::measured` and `alloc::check` for an allocation
   bound, `findings::known` for a check that is known to fail.
2. Add an entry to `ALL` in `harness/src/targets/mod.rs` (name, crate,
   entry point, properties, function, critical or not, longest random
   input). Wrap it in `net(..)` if it opens a loopback listener, `slow(..)`
   for a longer per-input timeout, `div(..)` if an input costs more than
   about a millisecond.
3. `python3 fuzz/scripts/gen-targets.py` writes the libFuzzer binary and
   its `[[bin]]` entry; `qbq-fuzz-seedgen --list > fuzz/targets.tsv`
   refreshes the table the container scripts read.
4. Add seeds: extend `harness/src/bin/seedgen.rs` and run
   `cargo run --release -p qbq-fuzz-harness --bin qbq-fuzz-seedgen`
   (it rewrites `seeds/` from `docs/spec/vectors` and the crates' own
   encoders; set `QBQ_REPO_DIR` when the vectors are elsewhere).
5. Run the stable harness on the new target, then the libFuzzer target for
   at least five minutes (twenty for a consensus decoder).

## Rules of the harness code

* No `unsafe`. The counting allocator is the `cap` crate.
* A target is deterministic in its verdict: the same input passes or fails
  the same way. (Three targets hold random keys or signatures inside:
  `p2p_frame`, `p2p_handshake`, `wallet_file`.)
* Nothing here is linked into a node or wallet build. The harness enables
  `testutil` of `qubiqoin-core` and `qubiqoin-light` and `test-trust-root`
  of `qubiqoin-update`: test wallets with public keys and the public TEST
  release key.
