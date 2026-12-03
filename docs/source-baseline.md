# Source baseline

QUBIQOIN is derived from Genoryn Krypton (https://github.com/genoryn/genoryn).
This document pins exactly which upstream source the derivation starts from.
The baseline does not move silently: any later upstream change that is taken
is recorded here with its commit and reason.

## Pinned upstream commit

| Field | Value |
|---|---|
| Repository | `https://github.com/genoryn/genoryn` |
| Commit | `fe3748300b4f80e9ab0d369c65218b70843aac4c` |
| Tree | `302d205ec35029d7414dd7af4057c82bc1c4185e` |
| Position | `v1.0.65-1-gfe37483` (one commit after tag `v1.0.65`) |
| Commit date | 2026-12-03T13:58:31Z |
| Commit subject | Website: Talks opens the live chat, and the home page opens with the live network map |
| Retrieved | 2026-12-03, `git clone` over HTTPS, no credentials |
| Was upstream `main` at retrieval | yes |
| Tracked files | 647 |
| Manifest digest | `6c405fa30d5da383ec31e56d24ddab225a076fa009f51a8010f6016ec939bd11` |

The manifest digest is the SHA-256 of the output of

    git ls-tree -r --full-tree fe3748300b4f80e9ab0d369c65218b70843aac4c

Anyone can reproduce it from a fresh clone of the upstream repository.

## Upstream licenses

| File | SHA-256 |
|---|---|
| `LICENSE-MIT` | `b0294bb89b6d6a66b4ba11a55dc956c53dfd13c8658bffaffc2ae0f6abdc68a8` |
| `LICENSE-APACHE` | `7cfd738c53d61c79f07e348f622bf7707c9084237054d37fbe07788a75f5881c` |

Upstream is `MIT OR Apache-2.0`, copyright "Genoryn Krypton contributors",
workspace author "Zarazi Sokani". Upstream has no `NOTICE` file. QUBIQOIN
keeps `LICENSE-APACHE` byte-identical, keeps the upstream copyright line in
`LICENSE-MIT`, and adds its own `NOTICE`.

## Upstream workspace at the baseline

Workspace version `1.0.65`, Rust edition 2024, `rust-version = "1.89"`, no
`rust-toolchain.toml`.

| Area | Path | Approx. lines |
|---|---|---:|
| Library crates | `crates/` (crypto, zk, pow, core, store, light, wallet-core, p2p, sdk, swap, assets) | 32,500 |
| Applications | `apps/` (kryptond, krypton-miner, krypton-wallet, krypton-wallet-cli, krypton-setup, krypton-release) | 56,400 |
| Website | `website/` | 43,900 |
| Design system | `design/` | 2,100 |
| Docs | `docs/` | 2,800 |
| Integrations | `integrations/` (hiveos, mining-listings) | 700 |

Line counts are of tracked source-like files and are indicative only.

Post-quantum primitives upstream already depends on: `fips203` (ML-KEM),
`fips204` (ML-DSA), `fips205` (SLH-DSA), all at `0.4`.

Talks (live chat): the wallet-side client exists upstream
(`apps/krypton-wallet/src/talks.rs`); no server source is in the repository.

## Baseline build evidence

| Field | Value |
|---|---|
| Result | **PASS**: `cargo build --release --workspace` finished with exit code 0 |
| Date | 2026-12-03 |
| Duration | 4 min 35 s (cold, including dependency download) |
| Host | Windows 10.0.26300, x86_64-pc-windows-msvc |
| CPU / RAM | Intel Core i9-13900K (24 cores / 32 threads), 64 GB |
| GPU | NVIDIA GeForce RTX 4090, driver 581.80 |
| Toolchain | rustc 1.98.0 (88d9e12ae 2026-08-18), cargo 1.98.0 |
| C/C++ | Visual Studio 2022 Community (VC tools x86/x64) |
| CUDA / OpenCL | CUDA toolkit 11.8 present; `OpenCL.dll` present |

Binaries produced: `kryptond`, `krypton-miner`, `krypton-wallet`,
`krypton-wallet-cli`, `krypton-setup`, `krypton-release`.

## Baseline test evidence

| Field | Value |
|---|---|
| Command | `cargo test --release --workspace --no-fail-fast` |
| Result | **PASS**: exit code 0 |
| Tests | 310 passed, 0 failed, 6 ignored, across 34 test binaries |
| Date / host | 2026-12-03, same host and toolchain as the build above |
| Duration | 3 min 7 s |

The 6 ignored tests are ones upstream marks `#[ignore]` (for example the
hybrid-signature test, which upstream notes is slow in debug builds). They
were not run here.

Not yet run at this point (tracked in `docs/progress.md`): the ignored tests,
a local multi-node devnet, wallet and website screenshots, a Linux build.

## Isolation

The reference checkout lives in a git-ignored local directory. Its push URL is
set to an invalid value so nothing can be pushed upstream by accident. No
authenticated request is made against the upstream repository, and none of its
production servers, seeds or keys are used.
