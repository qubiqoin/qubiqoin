# Building from source and running the tests

The commands on this page are the ones continuous integration runs. Nothing else is claimed to pass.

## What you need

- **Rust 1.98.0.** The toolchain is pinned in `rust-toolchain.toml`; `rustup` installs exactly that version when you run a `cargo` command in the repository.
- **Git.**
- **Python 3**, standard library only, for the independent reference implementation and for building the websites.
- **Node.js**, only to run the calculator tests of the websites. No npm packages are installed.
- For GPU mining: an NVIDIA driver for CUDA, or an OpenCL driver.

## Get the source

```
git clone https://github.com/qubiqoin/qubiqoin
cd qubiqoin
```

## Run the tests

On Windows:

```
cargo test --release --locked --workspace
```

On Linux:

```
cargo test --release --locked --workspace --exclude qubiqoin-setup
```

`qubiqoin-setup` is the Windows installer, so it is left out on Linux.

- `--release` matters. The signature and proof-of-work tests are far too slow in a debug build.
- `--locked` uses exactly the dependency versions in `Cargo.lock`. If it fails because the lock file would change, that is a finding, not something to work around.

## What else continuous integration checks

| Check | Command |
|---|---|
| Formatting | `cargo fmt --all --check` |
| Lints, with warnings as errors | `cargo clippy --release --locked --workspace --all-targets -- -D warnings` |
| Independent reference implementation | `python3 -m unittest discover -s tools/refimpl/tests -t tools/refimpl` |
| Vectors still match the reference implementation | `python3 tools/refimpl/gen_vectors.py --check` |
| No secrets in the tree | `sh tools/secret-scan.sh tree` |

On Linux the lint command also carries `--exclude qubiqoin-setup`. The Rust jobs run on Windows and on Linux.

## Build the programs

```
cargo build --release --locked --workspace
```

The binaries are written to `target/release/`. On Linux add `--exclude qubiqoin-setup`.

**Nothing has been released.** A build from source today gives development software for development networks. The mainnet genesis block does not exist, and the miner refuses a mainnet address.

## One crate at a time

```
cargo test --release --locked -p qubiqoin-crypto
cargo test --release --locked -p qubiqoin-core
```

The names of the crates are on [repository layout]({{doc:dev-repo}}).

## Measurements and recorded examples

Some outputs in the documentation are produced by tests that are not part of the default run:

| Output | How it is produced |
|---|---|
| Miner hashrate tables | `cargo test --release -p qubiqoin-miner --test measure -- --ignored --nocapture --test-threads=1` |
| Recorded API examples | The test `api::the_api_contract` of `qubiqoind`, with the environment variable `QUBIQOIN_WRITE_RPC_EXAMPLES` set to `1` |
| Reward-economics tables | The simulator in `tools/sim/`; see its README |
| PQ-DUAL-v1 benchmark | The tool in `tools/pq-bench/` |

## The websites

```
python website/build.py
python website/dev/check.py
node --test "website/tests/*.test.mjs"
python -m unittest discover -s website/tests -p "test_*.py"
```

The first builds both sites into `website/dist/`. The second checks links, anchors, the content security policy, the documentation portal and the numbers quoted from the specification. The last two run the calculator and release-manifest tests.

## If a test fails

- Check that the toolchain is 1.98.0: `cargo -V`.
- Check that you ran with `--release`.
- Check that the working tree is clean and at a known commit.
- Then it is a finding. Open an issue with the command, the commit and the output, or a private advisory if it looks like a security problem. See [how to report]({{doc:sec-report}}).

## What passing means

It means that the code does what the tests say on the machine that ran them. It does not mean the software is safe to use with money: it is internally reviewed, not independently audited, and several checks have not been run at all. See [review status]({{doc:sec-review}}).

## Related

- [Test vectors and the independent reference implementation]({{doc:vectors}})
- [Contribution rules]({{doc:dev-contrib}})
