# QUBIQOIN on Linux: build, tests and a multi-container devnet

Runs of QUBIQOIN's node (`qubiqoind`) and miner (`qubiqoin-miner`) on Linux.
Scope: one computer, Linux containers, devnet parameters, private Docker
networks. This is not a test of a real network, and nothing here ran on
mainnet, which does not exist.

Status words: **PASS** and **FAIL** mean the check was run and that was its
result. **NOT RUN** means it was not run.

> **In short.** The first runs on Linux found a defect that split a devnet
> for good after a network partition (QBQ-N-1), a node that kept changing
> its advertised address (QBQ-N-2) and a miner test that failed on machines
> without an NVIDIA driver (M-1). The test that reproduces the partition
> defect was added, the three were fixed in commit `bd7b8ff`, and on the
> current commit every check in this document passes, the long-partition
> test included. Sections 1 to 8 are the current commit; sections 9 and 10
> are how the defects were found, on the commits before the fix.

## Which commit each result is from

All on 2026-12-04. **The commit hashes below are the present ones.** The
repository's history was rewritten that day (author name and commit trailers
only; the files of every commit are unchanged), so the same commits had
other hashes when the earlier runs were made; those are given once, in the
last column, because the images and logs of those runs carry them.

| | Commit | Subject | Hash at the time of the run | What is from it |
|---|---|---|---|---|
| **Current** | `c73966163be120beb5bbce14702bb07dcfe53d54ff5ba43f4f4f66e866f38d3a` | "Deploy: the web origin's self-check expects the HTTPS redirect"; contains the fix `bd7b8ff` "Sync: a heavier branch is proven by headers and adopted (QBQ-N-1); robustness fixes" | the same | **Sections 1 to 8**, the packages, the operations documents |
| Before the fix | `bad61e6898dd8f455768d60d4853e35db33d9f0ee2e1263e221fb8b402ed940e` | "Consensus: share inclusion window is 4 blocks (decision 0002)" | `d63c3426d2c5...` | Section 9: the long-partition test failing, the normal run failing one check |
| Earlier | `59a621a70ec534478b913ff1c1c4f37a53dc6551845dfd660ebfc9789ec0a5e8` | "Spec 10.1: sibling blocks share payout outpoints ..." | `ebeaa4013ed5...` | Section 10: the first four runs and the accident |

The middle commit changed a consensus constant, so the devnet of the first
commit has another genesis block (`d9de70f5641d2ea7...`) than the other two
(`fabd4908f16cc2b3...`). Every check of the packaging work was run on each
of the three commits in turn; only the current commit's figures are given
in sections 1 to 8.

| Field | Value (current commit) |
|---|---|
| Host | Windows 10.0.26300, 13th Gen Intel Core i9-13900K (32 logical CPUs), one NVIDIA RTX 4090, Docker Desktop: engine 28.3.2, Linux engine on WSL 2, kernel 5.15.167.4-microsoft-standard-WSL2, x86_64. Several of the runs below, and other people's builds, were going on at the same time |
| Source | `git archive` of the commit with LF line endings; SHA-256 of the tar `94d01c98fe47484807460ff28424e249725dc0246be0f68bcd6b5fa1de93d9d9` |
| Compiler | rustc 1.98.0 (88d9e12ae 2026-08-18), cargo 1.98.0 (797e8a9bc 2026-08-05), from `rust:1.98.0-bookworm@sha256:82150a52ec202c1b14d7817e14516c392bb7f5cfebd88f1ed531cb37ebd39922` |
| Runtime base | `debian:bookworm-slim@sha256:e67eeead736ff7bbe258ef088bff683635c561b1fcfefad0806c1df4ab49ce0e` |
| `qubiqoind` | 10,638,416 bytes, SHA-256 `886ab61026cb9a627b3cdaa71ca4fa064950470c346eeee8395897a09ab1c832` |
| `qubiqoin-miner` | 5,473,512 bytes, SHA-256 `3be867ff6c3178cba6c7b58c93e8618c1fc66d2afd2e0233526e52dcdfd6a5f2` |
| Runtime image | `qbq-qubiqoin:0.1.0`, ID `sha256:515bf157d25e037ff3155813d6404423de185c5f4939f90124a1a82945ef7bdf`, 137 MB unpacked; label `org.opencontainers.image.revision` = the commit |
| Test image | `qbq-test:0.1.0`, ID `sha256:3ea1830d1b076139236ebc34ec802a2c4b24c8db1907facf5e4bfd2126b4244f` (runtime + Python 3 + `tools/devnet` + `tools/refimpl`) |
| Builder image | `qbq-builder:0.1.0`, ID `sha256:a0a7d19701bdf1dad93147d1e08c8d0cd4bc43dbbc58a47f18cd3342288eed1e` |
| Network | devnet, chain id `qubiqoin-devnet-1`, genesis `fabd4908f16cc2b3d5c8003eab493f0db74f630f09eadb3539448a9a01609a37`, every node with `--no-seeds`, Docker networks created with `--internal` (no route outside) or `--network none` |
| Payout addresses | derived from public labels; no key exists for them |
| Test driver | `tools/devnet/docker_net.py`, SHA-256 `0e9e8dbf651c141aa2cc7109f37f4ce87d4162fdb73e7cb00af5f077bfb72a13`: the same file for every run of sections 4 and 5, and for the failing long-partition run of section 9. It was not changed after the fix |

The images were built locally and not pushed; the IDs are those of the local
image store. How they were built: `docs/operations/linux-packages.md`.

## Summary

All rows: current commit `c739661`.

| # | What | Result | Numbers |
|---|---|---|---|
| 1 | Release build of node and miner on Linux, miner with `cuda` and `opencl` features, no vendor toolkit | PASS | compiled in 62 s with 12 jobs |
| 2 | `cargo test --release --locked --no-fail-fast --workspace --exclude qubiqoin-setup` in the builder image, no GPU | PASS | 814 passed, 0 failed, 4 ignored; 22 min 3 s on 8 CPUs |
| 2' | The same for `-p qubiqoin-pow -p qubiqoin-miner` with an NVIDIA GPU visible | PASS | 58 passed, 0 failed, 4 ignored |
| 3 | `tools/devnet/smoke.py` in a Linux container, unchanged | PASS | 20 of 20 checks |
| 4 | Normal multi-container run, twice: agreement; supply invariant; real partition with 15+ blocks on each side; heal; hard kills; loss of the first node; no ban; stable advertised address; clean stop | PASS | 47 of 47 checks, twice. Reorganization 15 blocks deep, 5.3 to 7.2 s after reconnection. 18 SIGKILLs survived |
| 5a | **Long-partition test, 5 blocks ahead**, the accident's condition | PASS | 27 of 27; all four on the heavier tip 18.6 s after reconnection |
| 5b | **Long-partition test, 150 blocks ahead**, the accident's condition | PASS | 27 of 27; the heavier side 151 blocks ahead after 7,547 s apart; all four on the heavier tip 2.9 s after reconnection |
| 5c | **Long-partition test, 600 blocks ahead**, the accident's condition | NOT FINISHED | still running when this was written |
| 4', 5' | 2026-12-05, after the difficulty rule of decision 0004: normal run and long partition | PASS | 47 of 47 and 27 of 27; section 8a |
| 6 | `docker stop` (SIGTERM) stops the node cleanly | PASS | exit status 0 in every stop (18 stops), 0.6 to 1.9 s |
| 7 | `compose.node.yml` (production-style) on devnet | PASS | 25 of 25 checks |
| 8 | CUDA mining in a container against the real node (devnet) | PASS | RTX 4090, 190 MH/s, 811 shares accepted, 0 rejected |
| 8' | OpenCL on Linux | NOT RUN | no OpenCL platform is available in this environment |
| | Packages: install, remove, purge, lintian, units under systemd, reproducibility, Hive OS, seed-host script | PASS | in `docs/operations/linux-packages.md`; all on this commit |

Open: M-2 (the miner has no signal handler), by design so far. Details under
[Defects and observations](#defects-and-observations).

## 1. Build

```text
docker build --progress=plain -f deploy/docker/Dockerfile --target builder
    --build-arg CARGO_BUILD_JOBS=12 --build-arg SOURCE_DATE_EPOCH=1796400366
    --build-arg VCS_REF=c73966163be120beb5bbce14702bb07dcfe53d54ff5ba43f4f4f66e866f38d3a -t qbq-builder:0.1.0 .

rust-toolchain.toml pins 1.98.0; this image has 1.98.0
    Finished `release` profile [optimized] target(s) in 1m 02s
qubiqoind 0.1.0
qubiqoin-miner 0.1.0
```

`readelf -d` on both programs: `libgcc_s.so.1`, `libm.so.6`, `libc.so.6`,
`ld-linux-x86-64.so.2`; `BIND_NOW`, `PIE`. Highest glibc symbol version:
`GLIBC_2.34` (checked on the first of the three commits; the programs'
dependencies are the same). With no GPU library present:

```text
$ docker run --rm --network none qbq-qubiqoin:0.1.0            (the default command: mainnet)
qubiqoind: QUBIQOIN has not been launched: its genesis block is not frozen yet, so this software refuses to run it. Use --network testnet or --network devnet.
default command exit status: 2
$ docker run --rm --network none --entrypoint qubiqoin-miner qbq-qubiqoin:0.1.0 --list-devices
CPU: 32 logical cores
CUDA: unavailable (CUDA: NVIDIA driver library not found)
OpenCL: unavailable (OpenCL: ClError(-2000))
exit status 0; standard error: 0 bytes
```

## 2. Workspace tests on Linux

The command CI runs on Ubuntu, inside the builder image (Debian 12), limited
to 8 CPUs, on a Docker network with no route outside:

```text
docker run -d --name qbq-tests --cpus 8 --memory 16g --network qbq-test-net
    -e CARGO_BUILD_JOBS=8 -e CARGO_NET_OFFLINE=true qbq-builder:0.1.0 sh /s/run-tests.sh

start 2026-12-04T16:15:28Z
rustc 1.98.0 (88d9e12ae 2026-08-18)
cargo 1.98.0 (797e8a9bc 2026-08-05)
+ cargo test --release --locked --no-fail-fast --workspace --exclude qubiqoin-setup
...
cargo test exit status: 0
end 2026-12-04T16:37:31Z
```

`--no-fail-fast` is CI's flag. Every `test result:` line cargo printed, in
order (two crates have a test target named `cli`, two one named `node`):

| Test target | Result | Passed | Failed | Ignored | Time |
|---|---|---:|---:|---:|---:|
| `qubiqoin_client: unittests src/lib.rs` | PASS | 16 | 0 | 0 | 0.04 s |
| `node: tests/node.rs` | PASS | 12 | 0 | 0 | 38.86 s |
| `qubiqoin_core: unittests src/lib.rs` | PASS | 83 | 0 | 0 | 1.37 s |
| `chain: tests/chain.rs` | PASS | 57 | 0 | 0 | 68.01 s |
| `decode_props: tests/decode_props.rs` | PASS | 16 | 0 | 0 | 30.20 s |
| `ref_vectors: tests/ref_vectors.rs` | PASS | 17 | 0 | 0 | 0.10 s |
| `supply: tests/supply.rs` | PASS | 2 | 0 | 0 | 206.82 s |
| `qubiqoin_crypto: unittests src/lib.rs` | PASS | 38 | 0 | 0 | 15.62 s |
| `qubiqoin_light: unittests src/lib.rs` | PASS | 17 | 0 | 0 | 0.05 s |
| `light: tests/light.rs` | PASS | 29 | 0 | 0 | 6.17 s |
| `qubiqoin_miner: unittests src/lib.rs` | PASS | 28 | 0 | 0 | 0.02 s |
| `qubiqoin_miner: unittests src/main.rs` | PASS | 0 | 0 | 0 | 0.00 s |
| `measure: tests/measure.rs` | PASS | 0 | 0 | 4 | 0.00 s |
| `miner: tests/miner.rs` | PASS | 19 | 0 | 0 | 7.32 s |
| `qubiqoin_p2p: unittests src/lib.rs` | PASS | 101 | 0 | 0 | 0.41 s |
| `discovery: tests/discovery.rs` | PASS | 1 | 0 | 0 | 1.13 s |
| `multihomed: tests/multihomed.rs` | PASS | 1 | 0 | 0 | 0.68 s |
| `network: tests/network.rs` | PASS | 12 | 0 | 0 | 16.18 s |
| `protocol: tests/protocol.rs` | PASS | 3 | 0 | 0 | 2.79 s |
| `qubiqoin_pow: unittests src/lib.rs` | PASS | 8 | 0 | 0 | 0.07 s |
| `gpu_agreement: tests/gpu_agreement.rs` | PASS | 1 | 0 | 0 | 0.11 s |
| `vectors: tests/vectors.rs` | PASS | 2 | 0 | 0 | 0.51 s |
| `qubiqoin_release: unittests src/main.rs` | PASS | 8 | 0 | 0 | 0.00 s |
| `cli: tests/cli.rs` | PASS | 12 | 0 | 0 | 13.30 s |
| `qubiqoin_store: unittests src/lib.rs` | PASS | 51 | 0 | 0 | 79.38 s |
| `qubiqoin_update: unittests src/lib.rs` | PASS | 69 | 0 | 0 | 21.00 s |
| `default_build: tests/default_build.rs` | PASS | 2 | 0 | 0 | 0.00 s |
| `test_trust_root: tests/test_trust_root.rs` | PASS | 0 | 0 | 0 | 0.00 s |
| `qubiqoin_wallet_cli: unittests src/main.rs` | PASS | 2 | 0 | 0 | 0.00 s |
| `cli: tests/cli.rs` | PASS | 12 | 0 | 0 | 90.29 s |
| `qubiqoin_wallet_core: unittests src/lib.rs` | PASS | 53 | 0 | 0 | 1.11 s |
| `wallet: tests/wallet.rs` | PASS | 17 | 0 | 0 | 74.86 s |
| `qubiqoin_walletd: unittests src/lib.rs` | PASS | 15 | 0 | 0 | 0.02 s |
| `qubiqoin_walletd: unittests src/main.rs` | PASS | 0 | 0 | 0 | 0.00 s |
| `daemon: tests/daemon.rs` | PASS | 18 | 0 | 0 | 86.91 s |
| `qubiqoind: unittests src/lib.rs` | PASS | 53 | 0 | 0 | 0.02 s |
| `qubiqoind: unittests src/main.rs` | PASS | 0 | 0 | 0 | 0.00 s |
| `node: tests/node/main.rs` | PASS | 37 | 0 | 0 | 67.77 s |
| doc-tests of the twelve crates | PASS | 2 | 0 | 0 | 0.01 s |
| **Total (50 result lines)** | **PASS** | **814** | **0** | **4** | 22 min 3 s wall clock, 8 CPUs |

`miner: tests/miner.rs` includes `list_devices_prints_the_cpu_and_every_gpu`,
which failed on the two earlier commits on a machine without an NVIDIA
driver (M-1) and passes now.

### 2'. The same tests with an NVIDIA driver present

The proof-of-work and miner tests again, in the same build, with `docker run
--gpus all`, which makes the host's NVIDIA driver (`libcuda.so.1`) and its
RTX 4090 visible:

```text
+ cargo test --release --locked --no-fail-fast -p qubiqoin-pow -p qubiqoin-miner
test result: ok. 28 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.02s     (qubiqoin_miner lib)
test result: ok. 0 passed; 0 failed; 4 ignored; 0 measured; 0 filtered out; finished in 0.00s      (measure)
test result: ok. 19 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 7.34s     (miner; includes list_devices_prints_the_cpu_and_every_gpu ... ok)
test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.63s      (qubiqoin_pow lib; includes cuda::tests::gpu_matches_cpu ... ok)
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.09s      (gpu_agreement: gpu_backends_agree_with_cpu ... ok)
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.59s      (vectors)
cargo test exit status: 0
```

The OpenCL tests print `ok` here, but no OpenCL platform exists in this
environment, so they did not exercise a device.

## 3. `smoke.py` on Linux

`tools/devnet/smoke.py` was not changed; it ran on Linux as it is. In the
test image, with no network at all (`--network none`: loopback only), with
the arguments of the Windows run in `devnet-smoke.md`:

```text
docker run -d --name qbq-smoke --network none --cpus 6 --memory 4g qbq-test:0.1.0
    python3 /opt/qubiqoin/tools/devnet/smoke.py --bin /usr/local/bin --work /work/smoke --blocks 30 --threads 2
```

Started 2026-12-04T16:15:28Z, finished 16:29:01Z, exit status 0:

```text
[PASS] three nodes answer on devnet: chain_id qubiqoin-devnet-1
[PASS] identical genesis hash: fabd4908f16cc2b3
[PASS] first block mined by the real miner: 0.5 s after miner start
[PASS] 30 blocks produced: 319 s
[PASS] three nodes agree on the tip: node0@30, node1@30, node2@30
[PASS] supply invariant on node0: height 30: issued 15000000000 = pool 2095824138 + unpaid 0 + utxo 12904175862
[PASS] supply invariant on node1: height 30: issued 15000000000 = pool 2095824138 + unpaid 0 + utxo 12904175862
[PASS] supply invariant on node2: height 30: issued 15000000000 = pool 2095824138 + unpaid 0 + utxo 12904175862
[PASS] payouts were made: 6 payouts in 30 blocks
[PASS] miner account is visible: {"address": "dqbq1qq9382xtgrj80d6h9zkmv2993wh4uquzug27j7yw2nfppm0x4h9gskdkupw", "estimated_share_ppm": 1000000, "next_payout_height": null, "recent_blocks": 30,
[PASS] restarted node catches up: node0@38, node1@38, node2@38 in 0.3 s
[PASS] mining continues without the first node: node1 at 44
[PASS] survivors agree: node1@44, node2@44
[PASS] a new node syncs from a survivor alone: node1@44, node2@44, node3@44 in 0.8 s
[PASS] supply invariant on node1 after churn: height 44: issued 22000000000 = pool 2824668340 + unpaid 546316366 + utxo 18629015294
[PASS] supply invariant on node2 after churn: height 44: issued 22000000000 = pool 2824668340 + unpaid 546316366 + utxo 18629015294
[PASS] supply invariant on node3 after churn: height 44: issued 22000000000 = pool 2824668340 + unpaid 546316366 + utxo 18629015294
[PASS] /v1/peers carries no address: ? entries
[PASS] every process stopped cleanly on `stop`: node2 (first stop)=0, miner (first)=0, node0=0, miner (last)=0, node1=0, node2=0, node3=0
[PASS] peer book written on shutdown: nodes with a peer book: [0, 1, 2, 3]

20 passed, 0 failed
```

The run is long because devnet's difficulty rises towards one block per
minute once the first two dozen blocks are in.

## 4. The normal multi-container run

`tools/devnet/docker_net.py`, driving `deploy/docker/compose.devnet.yml`
with the runtime image:

```text
python3 -u tools/devnet/docker_net.py --image qbq-qubiqoin:0.1.0
```

(On this commit the driver itself ran in a small container with the Docker
command-line client and Python, talking to the host's Docker through its
socket, so that a run does not end when the session that started it does.
On the earlier commits it ran on the Windows host. The driver is the same
file.)

- Four nodes, each in its own container, on the internal Docker network
  `qbq-devnet`; node2, node3 and node4 are given node1 (node3 also node2,
  node4 also node3). One CPU miner (2 threads) in node1's network namespace.
- Every container: user 40333, read-only root filesystem, all capabilities
  dropped, `no-new-privileges`, 2 CPUs, no published port.
- The driver reads each node's API with `docker exec <node>
  qubiqoin-healthcheck --print <path>`, which is a GET to that container's
  loopback.
- **Partition:** node3 and node4 are attached to a second internal network
  (`qbq-devnet-island`) and then removed from `qbq-devnet` with `docker
  network disconnect`. A second miner (4 threads) starts in node3's network
  namespace. Both sides mine until each has 15 blocks of its own.
- **Heal:** both miners are stopped, tips and total work are read, node3 and
  node4 are connected to `qbq-devnet` again. All four must end on the tip of
  the side with more work.
- **Hard kill:** `docker kill` (SIGKILL) on node2 as soon as the driver sees
  a new block on node1; three times. Then five more kills 0 to 2 s after
  `docker start`, while node2 opens its database and catches up.
- **Loss of the first node:** node1 is stopped; a miner starts on node2; a
  fifth container on a new volume is given only `--peer node3:42333`.
- **Bans and addresses:** no node may have banned a peer, since every peer
  is an honest node; and no node may write more than 5 `advertising` lines
  in one process lifetime, which is more than the 4 address changes a node
  can legitimately see in this run.

| | Run 1 | Run 2 |
|---|---|---|
| Checks | **47 passed, 0 failed** | **47 passed, 0 failed** |
| Duration | 894 s | 941 s |
| Four nodes agree before the partition | PASS, height 20 | PASS, height 20 |
| Supply invariant on each of the four | PASS | PASS |
| Last common block | height 20 | height 20 |
| Time partitioned | 499 s | 505 s |
| Side A (node1, node2; 2 threads) at the heal | height 35 (+15), work 43,466,851 | height 35 (+15), work 116,957,274 |
| Side B (node3, node4; 4 threads) at the heal | height 38 (+17), work 119,067,074 | height 43 (+23), work 325,299,016 |
| Different tips, different work | PASS | PASS |
| All four on one tip after the heal, and it is the heavier side's (B) | PASS | PASS |
| Blocks node1 and node2 abandoned | 15 | 15 |
| Convergence, from the nodes' logs | node1 5.49 s, node2 5.29 s | node1 7.16 s, node2 7.04 s |
| Convergence, by polling | 5.7 s | 7.3 s |
| Supply invariant on all four after the reorganization | PASS | PASS |
| Hard kills during mining: API back / caught up, after `docker start` | 0.2 / 0.4 s, 0.1 / 0.3 s, 0.2 / 0.4 s | 0.1 / 0.2 s, 0.1 / 0.3 s, 0.3 / 0.5 s |
| After each kill: database opened, supply invariant, on the main chain, no error line, no repair note | PASS x3 | PASS x3 |
| Kills during start-up (process lifetimes) | PASS: 0.47, 0.68, 1.05, 1.36, 2.35 s | PASS: 0.49, 1.02, 0.93, 1.72, 2.93 s |
| node1 stopped with `docker stop` | exit 0 in 0.6 s | exit 0 in 0.6 s |
| Mining continues, survivors agree | PASS | PASS |
| Fifth node syncs from node3 alone | PASS: 52 blocks, 2.4 s after `docker run` | PASS: 56 blocks, 4.2 s |
| Fifth node's peers 20 s later | 3 | 3 |
| No honest peer banned (logs and `local_bans`) | PASS | PASS |
| At most 5 `advertising` lines per process lifetime | PASS: every node 1 | PASS: every node 1 |
| `docker stop` of node2..node5 | exit 0 in 0.6, 1.0, 1.0, 0.7 s | exit 0 in 0.6, 1.0, 1.1, 0.8 s |
| `peers.dat` on all five volumes | PASS | PASS |

What the numbers mean and do not mean:

- **Convergence** is counted from Docker's own time of the second `network
  connect` to the line `reorganized chain depth=15` in the log of each node
  of the lighter side. Most of it is the wait until a node dials again.
- **The hard kills.** In every kill during mining the node had already
  committed the block that was arriving: it reopened at exactly that height.
  Whether any kill interrupted a write is not known. The start-up kills
  landed after the database was open in every case. No kill produced a
  recovery note or an error line. This is evidence that the node survives
  SIGKILL at these moments, not proof of crash safety in general.

Full output of run 1:

```text
[note]     0.1s image qbq-qubiqoin:0.1.0: sha256:515bf157d25e037ff3155813d6404423de185c5f4939f90124a1a82945ef7bdf, source revision c73966163be120beb5bbce14702bb07dcfe53d54ff5ba43f4f4f66e866f38d3a
[PASS]    11.6s four nodes answer on devnet: chain_id qubiqoin-devnet-1, version qubiqoind/0.1.0
[PASS]    11.6s identical genesis hash: fabd4908f16cc2b3
[PASS]    12.2s containers run as the unprivileged user, read-only root, no capabilities: user ['40333:40333']
[PASS]    12.6s no port is published on the host and the network is internal: port bindings ['{}'], internal=true
[PASS]    13.1s first block mined: 12.5 s after `compose up`
[PASS]    33.5s 20 blocks produced: 33 s after `compose up`
[PASS]    34.1s four nodes agree on the tip: node1@20, node2@20, node3@20, node4@20 tip 9a076436056f8f9d (within 0.6 s)
[PASS]    34.4s supply invariant on node1: height 20: issued 10000000000 = pool 3618831614 + unpaid 0 + utxo 6381168386
[PASS]    34.8s supply invariant on node2: height 20: issued 10000000000 = pool 3618831614 + unpaid 0 + utxo 6381168386
[PASS]    35.3s supply invariant on node3: height 20: issued 10000000000 = pool 3618831614 + unpaid 0 + utxo 6381168386
[PASS]    35.7s supply invariant on node4: height 20: issued 10000000000 = pool 3618831614 + unpaid 0 + utxo 6381168386
[PASS]    35.9s Docker health check reports healthy on all four: {1: 'healthy', 2: 'healthy', 3: 'healthy', 4: 'healthy'}
[PASS]    36.4s every node has at least two peers: node1: 3, node2: 3, node3: 3, node4: 3
[PASS]    40.5s node3 and node4 are off the shared network: node1: ['qbq-devnet'], node2: ['qbq-devnet'], node3: ['qbq-devnet-island'], node4: ['qbq-devnet-island']
[note]    42.2s partition at height about 20; second miner (4 threads) started on node3, first miner (2 threads) still on node1
[note]    42.9s partitioned: node1@20 peers=3, node2@20 peers=3, node3@20 peers=3, node4@20 peers=3
[note]    74.1s partitioned: node1@22 peers=3, node2@22 peers=3, node3@25 peers=3, node4@20 peers=3; fork at 20, own blocks A=2 B=5
[note]   104.3s partitioned: node1@23 peers=1, node2@23 peers=1, node3@26 peers=1, node4@26 peers=1; fork at 20, own blocks A=3 B=6
[note]   135.9s partitioned: node1@25 peers=1, node2@25 peers=1, node3@27 peers=1, node4@27 peers=1; fork at 20, own blocks A=5 B=7
[note]   168.1s partitioned: node1@25 peers=1, node2@25 peers=1, node3@28 peers=1, node4@28 peers=1; fork at 20, own blocks A=5 B=8
[note]   198.3s partitioned: node1@25 peers=1, node2@25 peers=1, node3@29 peers=1, node4@29 peers=1; fork at 20, own blocks A=5 B=9
[note]   229.9s partitioned: node1@26 peers=1, node2@26 peers=1, node3@29 peers=1, node4@29 peers=1; fork at 20, own blocks A=6 B=9
[note]   260.4s partitioned: node1@27 peers=1, node2@27 peers=1, node3@29 peers=1, node4@29 peers=1; fork at 20, own blocks A=7 B=9
[note]   291.0s partitioned: node1@28 peers=1, node2@28 peers=1, node3@31 peers=1, node4@31 peers=1; fork at 20, own blocks A=8 B=11
[note]   323.9s partitioned: node1@29 peers=1, node2@29 peers=1, node3@31 peers=1, node4@31 peers=1; fork at 20, own blocks A=9 B=11
[note]   354.1s partitioned: node1@29 peers=1, node2@29 peers=1, node3@32 peers=1, node4@32 peers=1; fork at 20, own blocks A=9 B=12
[note]   385.3s partitioned: node1@31 peers=1, node2@31 peers=1, node3@32 peers=1, node4@32 peers=1; fork at 20, own blocks A=11 B=12
[note]   415.4s partitioned: node1@31 peers=1, node2@31 peers=1, node3@32 peers=1, node4@32 peers=1; fork at 20, own blocks A=11 B=12
[note]   445.9s partitioned: node1@32 peers=1, node2@32 peers=1, node3@33 peers=1, node4@33 peers=1; fork at 20, own blocks A=12 B=13
[note]   477.4s partitioned: node1@33 peers=1, node2@33 peers=1, node3@34 peers=1, node4@34 peers=1; fork at 20, own blocks A=13 B=14
[note]   509.9s partitioned: node1@33 peers=1, node2@33 peers=1, node3@36 peers=1, node4@36 peers=1; fork at 20, own blocks A=13 B=16
[PASS]   536.7s both sides mined at least 15 blocks of their own while partitioned: last common block at height 20; side A (node1, node2) +15, side B (node3, node4) +17; partitioned for 499 s
[note]   537.4s miners stopped with `docker stop`: first exit 143 in 0.4 s, second exit 143 in 0.2 s
[PASS]   537.9s side A agrees within itself (node1, node2): node1@35, node2@35 tip 4a430514d68499a9
[PASS]   537.9s side B agrees within itself (node3, node4): node3@38, node4@38 tip 616b36727b9ce4cd
[PASS]   538.2s the two sides have different tips: A 35:4a430514d68499a9 work 43466851; B 38:616b36727b9ce4cd work 119067074
[PASS]   538.2s the two sides have different total work: A 43466851, B 119067074
[note]   538.2s peers while partitioned: node1: 1, node2: 1, node3: 1, node4: 1
[PASS]   544.7s after the heal all four nodes are on one tip: node1@38:616b36727b9c, node2@38:616b36727b9c, node3@38:616b36727b9c, node4@38:616b36727b9c
[PASS]   544.7s that tip is the tip of the side with more work: side B (38:616b36727b9ce4cd); nodes [1, 2] abandoned 15 blocks of their own
[PASS]   544.7s convergence time measured by polling: first poll that saw the heavier tip, seconds after the second `docker network connect` returned: node1 5.7 (poll 20), node2 5.6 (poll 20), node3 0.2 (poll 1), node4 0.2 (poll 1); all four within 5.7 s (the two connects took 0.3 s)
[PASS]   544.8s convergence time measured from the nodes' logs: reorganization logged, seconds after Docker's time of the second connect: node1 5.49 (qubiqoin_store::chain: reorganized chain depth=15), node2 5.29 (qubiqoin_store::chain: reorganized chain depth=15)
[PASS]   545.0s supply invariant on node1 after the reorganization: height 38: issued 19000000000 = pool 2060073601 + unpaid 800735979 + utxo 16139190420
[PASS]   545.1s supply invariant on node2 after the reorganization: height 38: issued 19000000000 = pool 2060073601 + unpaid 800735979 + utxo 16139190420
[PASS]   545.4s supply invariant on node3 after the reorganization: height 38: issued 19000000000 = pool 2060073601 + unpaid 800735979 + utxo 16139190420
[PASS]   545.7s supply invariant on node4 after the reorganization: height 38: issued 19000000000 = pool 2060073601 + unpaid 800735979 + utxo 16139190420
[PASS]   545.9s the abandoned blocks are no longer the main chain on the nodes that mined them: node1 height 35: now 7894a7dc4376ef5b, was 4a430514d68499a9
[PASS]   594.7s mining resumes on the healed network: node1 at 39
[PASS]   619.4s hard kill 1: node2 reopens its database, is consistent and catches up: SIGKILL as block 40 (de9b14603493) arrived (status=exited exit=137 oom=false); down for 7 s; API back 0.2 s after `docker start`, first answer height 41, on the main chain: True; height 41: issued 20500000000 = pool 1888834520 + unpaid 1671239081 + utxo 16939926399; agrees with node1 0.4 s after `docker start` (node1@41, node2@41 tip 707823285bcc8edc); 'chain loaded' lines: 1, database notes: 0, error lines: 0
[note]   619.4s node2 after kill 1: 2026-12-04T16:29:34.540192Z  INFO qubiqoind::service: chain loaded height=40 tip=de9b146034930f7930ff6d2e0996dba63f651ede68296f2370a4f471499f0769 genesis=fabd4908f16cc2b3d5c8003eab493f0db74f630f09eadb3539448a9a01609a37 mode="full"
[PASS]   652.6s hard kill 2: node2 reopens its database, is consistent and catches up: SIGKILL as block 42 (0c1dcb3e6b70) arrived (status=exited exit=137 oom=false); down for 32 s; API back 0.1 s after `docker start`, first answer height 43, on the main chain: True; height 43: issued 21500000000 = pool 2029900486 + unpaid 0 + utxo 19470099514; agrees with node1 0.3 s after `docker start` (node1@43, node2@43 tip e8510294c064d41e); 'chain loaded' lines: 1, database notes: 0, error lines: 0
[note]   652.6s node2 after kill 2: 2026-12-04T16:30:08.036414Z  INFO qubiqoind::service: chain loaded height=42 tip=0c1dcb3e6b70de1ee585936d84459a3d470b6967c88ede9c317dd80431562846 genesis=fabd4908f16cc2b3d5c8003eab493f0db74f630f09eadb3539448a9a01609a37 mode="full"
[PASS]   679.6s hard kill 3: node2 reopens its database, is consistent and catches up: SIGKILL as block 44 (331080f7ca16) arrived (status=exited exit=137 oom=false); down for 22 s; API back 0.2 s after `docker start`, first answer height 45, on the main chain: True; height 45: issued 22500000000 = pool 2302503017 + unpaid 727397469 + utxo 19470099514; agrees with node1 0.4 s after `docker start` (node1@45, node2@45 tip e265b109c198de98); 'chain loaded' lines: 1, database notes: 0, error lines: 0
[note]   679.6s node2 after kill 3: 2026-12-04T16:30:34.808829Z  INFO qubiqoind::service: chain loaded height=44 tip=331080f7ca16c278a4a3a014297b688b69cc3a1d27cb27e4d4a4fea0b7a60801 genesis=fabd4908f16cc2b3d5c8003eab493f0db74f630f09eadb3539448a9a01609a37 mode="full"
[note]   749.9s node2 killed during start-up: lived 0.467 s, had opened its database at height 45, API was up; lived 0.678 s, had opened its database at height 45, API was up; lived 1.045 s, had opened its database at height 48, API was up; lived 1.36 s, had opened its database at height 48, API was up; lived 2.349 s, had opened its database at height 49, API was up
[PASS]   751.9s node2 survives 5 more SIGKILLs during start-up and catch-up: it had missed blocks from height 45; lifetimes 0.467 s, 0.678 s, 1.045 s, 1.36 s, 2.349 s; then: first answer height 49, on the main chain: True; height 49: issued 24500000000 = pool 2945213482 + unpaid 33432281 + utxo 21521354237; agrees with node1 1.5 s after the last `docker start` (node1@49, node2@49 tip 400ffa821584533c); database notes: 0, error lines: 0
[PASS]   752.5s all four agree after the kills: node1@49, node2@49, node3@49, node4@49 tip 400ffa821584533c (within 0.6 s)
[note]   753.1s node1 before it is stopped: local_bans 0
[PASS]   753.7s node1 stops cleanly on `docker stop` (SIGTERM): exit status 0 after 0.6 s; its miner exit 143
[PASS]   859.1s mining continues without the first node: node2 at 52
[PASS]   859.4s survivors agree: node2@52, node3@52, node4@52 tip 411c028c255f1560 (within 0.3 s)
[PASS]   861.9s a new node given only node3's address syncs the whole chain: node2@52, node3@52, node4@52, node5@52 tip 411c028c255f1560; 2.4 s after `docker run`
[PASS]   862.2s supply invariant on node2 after churn: height 52: issued 26000000000 = pool 1623789817 + unpaid 2854855946 + utxo 21521354237
[PASS]   862.4s supply invariant on node3 after churn: height 52: issued 26000000000 = pool 1623789817 + unpaid 2854855946 + utxo 21521354237
[PASS]   862.6s supply invariant on node4 after churn: height 52: issued 26000000000 = pool 1623789817 + unpaid 2854855946 + utxo 21521354237
[PASS]   862.8s supply invariant on node5 after churn: height 52: issued 26000000000 = pool 1623789817 + unpaid 2854855946 + utxo 21521354237
[PASS]   883.0s the new node found more peers than the one it was given: node5 peers: 3
[note]   883.1s /v1/peers on node2: {"peers": [{"capabilities": ["full", "mining"], "connected_for": 0, "direction": "outbound", "height": 49, "id": "6b8adc74", "latency_ms": null, "user_agent": "qubiqoind/0.1.0"}, {"capabilities": ["full", "mining"], "connected_for": 0, "direction": "outbound", "height": 49, "id": "ece45faf", "latenc
[PASS]   884.0s no honest peer was banned by any node: `locally banned peer` log lines: 0; local_bans by API: node2: 0, node3: 0, node4: 0, node5: 0
[PASS]   884.0s no node keeps changing its advertised address (at most 5 `advertising` lines per process lifetime): node1: 1, node2: 1, node3: 1, node4: 1, node5: 1
[PASS]   887.8s every node stops cleanly on `docker stop` (SIGTERM, exit status 0): node2: exit 0 in 0.6 s, node3: exit 0 in 1.0 s, node4: exit 0 in 1.0 s, node5: exit 0 in 0.7 s
[PASS]   891.5s peer book written on every volume: node1 volume: ['chain.redb', 'node-identity.key', 'node.lock', 'peers.dat']

47 passed, 0 failed in 894 s
```

## 5. The long-partition test

Added after the accident of section 10, to reproduce it on purpose:

```text
python3 -u tools/devnet/docker_net.py --image qbq-qubiqoin:0.1.0 --long-partition --ahead-blocks 150
```

1. Four nodes; the first blocks are mined slowly (a miner on a tenth of a
   CPU), so that the partition comes while difficulty is still low.
2. node3 and node4 are cut off as in the normal run. Each side gets a
   4-thread miner.
3. The cut-off side (the **lighter** one) mines 14 blocks of its own, and a
   few more if needed until its tip is more than 16 times as difficult as
   the first block after the fork; then its miner stops. That ratio is the
   accident's condition (there it was 55), and the run checks that it holds:
   a run without it does not test what went wrong.
4. The other side (the **heavier** one) keeps mining until it is
   `--ahead-blocks` blocks higher, about a minute per block.
5. The heavier side's miner stops, node3 and node4 are connected to the
   shared network again, and **all four nodes must be on the heavier tip
   within 600 s** (`--converge-timeout`; 300 s was given for the 5-block
   run), each with its supply invariant holding at that tip.
6. Mining resumes on the heavier side, and all four must follow 3 new blocks
   within 300 s.
7. No node may have banned a peer; no node may keep changing its advertised
   address; every node must stop cleanly.

`--keep-mining` leaves the heavier side's miner running through the
reconnection instead (NOT RUN). `--name-prefix` gives a run its own
container, volume and network names; the three runs below went on side by
side, as `qbq-l5`, `qbq-l150` and `qbq-l600`.

| | 5 blocks ahead | 150 blocks ahead | 600 blocks ahead |
|---|---|---|---|
| Checks | **27 passed, 0 failed** | **27 passed, 0 failed** | NOT FINISHED when this was written |
| Duration of the run | 318 s | 7,621 s (2.1 h) |  |
| Last common block | height 14 | height 12 |  |
| Lighter side (node3, node4) when its miner stopped | height 28 (+14), tip difficulty 10,776,995, work 38,835,872 | height 26 (+14), tip difficulty 5,890,509, work 20,050,587 |  |
| The accident's condition (lighter tip more than 16 times as difficult) | PASS: first block after the fork has difficulty 76,659; ratio 141 | PASS: first block after the fork has difficulty 25,773; ratio 229 |  |
| Heavier side (node1, node2) at the reconnection | height 33 (5 ahead), work 126,347,570 | height 177 (151 ahead), work 4,651,189,010 |  |
| Time partitioned | 178 s | 7,547 s |  |
| All four on the heavier tip within the limit (600 s; 300 s for the first) | **PASS**: node3 18.6 s, node4 18.4 s after the reconnection | **PASS**: node3 2.3 s, node4 2.9 s after the reconnection |  |
| Supply invariant on each node, at the heavier tip | PASS x4 | PASS x4 |  |
| Mining resumed: all four follow 3 new blocks within 300 s | PASS: node1@36, node2@36, node3@36, node4@36 | PASS: node1@180, node2@180, node3@180, node4@180 |  |
| No honest peer banned (logs and `local_bans`) | PASS | PASS |  |
| At most 5 `advertising` lines per process lifetime | PASS: node1: 1, node2: 1, node3: 1, node4: 1 | PASS: node1: 1, node2: 1, node3: 2, node4: 3 |  |
| `docker stop` of the four nodes: exit status 0 | PASS: 0.6 s, 0.8 s, 1.0 s, 1.1 s | PASS: 0.8 s, 1.3 s, 1.9 s, 1.6 s |  |

RESULTS INCOMPLETE OR FAILING: see the table.

Full output, 5 blocks ahead:

```text
[note]     0.0s image qbq-qubiqoin:0.1.0: sha256:515bf157d25e037ff3155813d6404423de185c5f4939f90124a1a82945ef7bdf, source revision c73966163be120beb5bbce14702bb07dcfe53d54ff5ba43f4f4f66e866f38d3a
[PASS]     7.1s four nodes answer on devnet: chain_id qubiqoin-devnet-1, version qubiqoind/0.1.0
[PASS]     7.1s identical genesis hash: fabd4908f16cc2b3
[PASS]     7.2s containers run as the unprivileged user, read-only root, no capabilities: user ['40333:40333']
[PASS]     7.3s no port is published on the host and the network is internal: port bindings ['{}'], internal=true
[PASS]     9.5s first block mined: 9.2 s after `compose up`
[PASS]    13.8s 12 blocks produced: 14 s after `compose up`
[PASS]    13.9s four nodes agree on the tip: node1@12, node2@12, node3@12, node4@12 tip 16d466d9f30d89f7 (within 0.1 s)
[PASS]    14.0s supply invariant on node1: height 12: issued 6000000000 = pool 4051409955 + unpaid 344243066 + utxo 1604346979
[PASS]    14.0s supply invariant on node2: height 12: issued 6000000000 = pool 4051409955 + unpaid 344243066 + utxo 1604346979
[PASS]    14.1s supply invariant on node3: height 12: issued 6000000000 = pool 4051409955 + unpaid 344243066 + utxo 1604346979
[PASS]    14.2s supply invariant on node4: height 12: issued 6000000000 = pool 4051409955 + unpaid 344243066 + utxo 1604346979
[PASS]    14.3s Docker health check reports healthy on all four: {1: 'healthy', 2: 'healthy', 3: 'healthy', 4: 'healthy'}
[PASS]    14.4s every node has at least two peers: node1: 3, node2: 3, node3: 3, node4: 3
[PASS]    15.6s node3 and node4 are off the shared network: node1: ['qbq-l5-net'], node2: ['qbq-l5-net'], node3: ['qbq-l5-net-island'], node4: ['qbq-l5-net-island']
[note]    16.4s partition at height about 14 (difficulty 45384; the warm-up miner had 0.1 CPU); the lighter side's miner (4 threads) started on node3, the heavier side's (4 threads) on node1
[note]    17.4s partitioned: node1@15 peers=3, node2@15 peers=3, node3@15 peers=3, node4@15 peers=3; fork at 14, lighter side +1
[PASS]    87.7s the lighter side mined about 14 blocks of its own and stopped: last common block at height 14; node3 and node4 at 28 (+14), tip e7a873146435b650, work 38835872; its miner ended with status 143, 73 s after the partition
[PASS]    87.9s scenario condition, as in the accident: the lighter side's tip is more than 16 times as difficult as the first block after the fork: lighter tip difficulty 10776995; the heavier chain's block 15 has difficulty 76659; ratio 140.6
[note]    88.5s partitioned: node1@28 peers=1, node2@28 peers=1, node3@28 peers=1, node4@28 peers=1; the heavier side needs height 33, difficulty 10776995
[note]   192.1s the heavier side's miner stopped before the reconnection (status 143)
[PASS]   192.8s the heavier side is at least 5 blocks ahead: node1 and node2 at 33 (5 ahead), tip 73b630920ec559cf, work 126347570, difficulty 20116419; node3 and node4 still at 28, work 38835872, difficulty 10776995; partitioned for 178 s
[PASS]   211.9s after the reconnection all four nodes are on the heavier tip within 300 s: seconds after the reconnection: node1 0.2, node2 0.1, node3 18.6, node4 18.4; now node1@33:73b630920ec5 peers=5 synced=True best_peer_height=28, node2@33:73b630920ec5 peers=3 synced=True best_peer_height=33, node3@33:73b630920ec5 peers=4 synced=True best_peer_height=33, node4@33:73b630920ec5 peers=4 synced=True best_peer_height=33
[PASS]   212.2s supply invariant on node1, at the heavier tip: height 33: issued 16500000000 = pool 3746176662 + unpaid 994047801 + utxo 11759775537
[PASS]   212.5s supply invariant on node2, at the heavier tip: height 33: issued 16500000000 = pool 3746176662 + unpaid 994047801 + utxo 11759775537
[PASS]   212.8s supply invariant on node3, at the heavier tip: height 33: issued 16500000000 = pool 3746176662 + unpaid 994047801 + utxo 11759775537
[PASS]   213.1s supply invariant on node4, at the heavier tip: height 33: issued 16500000000 = pool 3746176662 + unpaid 994047801 + utxo 11759775537
[PASS]   306.0s with the heavier side mining again, all four follow 3 new blocks within 300 s: node1@36, node2@36, node3@36, node4@36 tip a42996e936ecaeab (0.2 s after block 36)
[note]   306.7s node1: height 36, peers 5, state Connected, local_bans 0, partition_suspected_since None
[note]   306.9s node2: height 36, peers 3, state Connected, local_bans 0, partition_suspected_since None
[note]   307.2s node3: height 36, peers 5, state Connected, local_bans 0, partition_suspected_since None
[note]   307.5s node4: height 36, peers 5, state Connected, local_bans 0, partition_suspected_since None
[PASS]   308.3s no honest peer was banned by any node: `locally banned peer` log lines: 0; local_bans by API: node1: 0, node2: 0, node3: 0, node4: 0
[PASS]   308.3s no node keeps changing its advertised address (at most 5 `advertising` lines per process lifetime): node1: 1, node2: 1, node3: 1, node4: 1
[PASS]   311.9s every node stops cleanly on `docker stop` (SIGTERM, exit status 0): node1: exit 0 in 0.6 s, node2: exit 0 in 0.8 s, node3: exit 0 in 1.0 s, node4: exit 0 in 1.1 s
[PASS]   315.7s peer book written on every volume: node1 volume: ['chain.redb', 'node-identity.key', 'node.lock', 'peers.dat']

27 passed, 0 failed in 318 s
```

Full output, 150 blocks ahead:

```text
[note]     0.0s image qbq-qubiqoin:0.1.0: sha256:515bf157d25e037ff3155813d6404423de185c5f4939f90124a1a82945ef7bdf, source revision c73966163be120beb5bbce14702bb07dcfe53d54ff5ba43f4f4f66e866f38d3a
[PASS]     7.1s four nodes answer on devnet: chain_id qubiqoin-devnet-1, version qubiqoind/0.1.0
[PASS]     7.1s identical genesis hash: fabd4908f16cc2b3
[PASS]     7.3s containers run as the unprivileged user, read-only root, no capabilities: user ['40333:40333']
[PASS]     7.4s no port is published on the host and the network is internal: port bindings ['{}'], internal=true
[PASS]     9.6s first block mined: 9.3 s after `compose up`
[PASS]    15.0s 12 blocks produced: 15 s after `compose up`
[PASS]    15.1s four nodes agree on the tip: node1@12, node2@12, node3@12, node4@12 tip 1351f9fc15d8b136 (within 0.1 s)
[PASS]    15.1s supply invariant on node1: height 12: issued 6000000000 = pool 3057177082 + unpaid 425938059 + utxo 2516884859
[PASS]    15.2s supply invariant on node2: height 12: issued 6000000000 = pool 3057177082 + unpaid 425938059 + utxo 2516884859
[PASS]    15.3s supply invariant on node3: height 12: issued 6000000000 = pool 3057177082 + unpaid 425938059 + utxo 2516884859
[PASS]    15.4s supply invariant on node4: height 12: issued 6000000000 = pool 3057177082 + unpaid 425938059 + utxo 2516884859
[PASS]    15.5s Docker health check reports healthy on all four: {1: 'healthy', 2: 'healthy', 3: 'healthy', 4: 'healthy'}
[PASS]    15.6s every node has at least two peers: node1: 3, node2: 3, node3: 3, node4: 3
[PASS]    17.5s node3 and node4 are off the shared network: node1: ['qbq-l150-net'], node2: ['qbq-l150-net'], node3: ['qbq-l150-net-island'], node4: ['qbq-l150-net-island']
[note]    18.7s partition at height about 12 (difficulty 13271; the warm-up miner had 0.1 CPU); the lighter side's miner (4 threads) started on node3, the heavier side's (4 threads) on node1
[note]    22.1s partitioned: node1@13 peers=3, node2@13 peers=3, node3@12 peers=4, node4@12 peers=4
[PASS]    55.1s the lighter side mined about 14 blocks of its own and stopped: last common block at height 12; node3 and node4 at 26 (+14), tip 8c0a71c34130b661, work 20050587; its miner ended with status 143, 39 s after the partition
[PASS]    55.3s scenario condition, as in the accident: the lighter side's tip is more than 16 times as difficult as the first block after the fork: lighter tip difficulty 5890509; the heavier chain's block 13 has difficulty 25773; ratio 228.6
[note]    55.7s partitioned: node1@24 peers=3, node2@24 peers=3, node3@26 peers=4, node4@26 peers=4; the heavier side needs height 176, difficulty 3081675
[note]   657.0s partitioned: node1@39 peers=1, node2@39 peers=1, node3@26 peers=1, node4@26 peers=1; the heavier side needs height 176, difficulty 15560320
[note]  1257.8s partitioned: node1@58 peers=1, node2@58 peers=1, node3@26 peers=1, node4@26 peers=1; the heavier side needs height 176, difficulty 21122973
[note]  1858.1s partitioned: node1@81 peers=1, node2@81 peers=1, node3@26 peers=1, node4@26 peers=1; the heavier side needs height 176, difficulty 32381886
[note]  2460.6s partitioned: node1@100 peers=1, node2@100 peers=1, node3@26 peers=1, node4@26 peers=1; the heavier side needs height 176, difficulty 41999178
[note]  3069.9s partitioned: node1@108 peers=1, node2@108 peers=1, node3@26 peers=1, node4@26 peers=1; the heavier side needs height 176, difficulty 43653757
[note]  3668.5s partitioned: node1@117 peers=1, node2@117 peers=1, node3@26 peers=1, node4@26 peers=1; the heavier side needs height 176, difficulty 39523396
[note]  4270.1s partitioned: node1@124 peers=1, node2@124 peers=1, node3@26 peers=1, node4@26 peers=1; the heavier side needs height 176, difficulty 41444233
[note]  4877.0s partitioned: node1@126 peers=1, node2@126 peers=1, node3@26 peers=1, node4@26 peers=1; the heavier side needs height 176, difficulty 32114355
[note]  5483.9s partitioned: node1@135 peers=1, node2@135 peers=1, node3@26 peers=1, node4@26 peers=1; the heavier side needs height 176, difficulty 30775957
[note]  6090.0s partitioned: node1@144 peers=1, node2@144 peers=1, node3@26 peers=1, node4@26 peers=1; the heavier side needs height 176, difficulty 30378735
[note]  6696.3s partitioned: node1@160 peers=1, node2@160 peers=1, node3@26 peers=1, node4@26 peers=1; the heavier side needs height 176, difficulty 35281319
[note]  7297.1s partitioned: node1@169 peers=1, node2@169 peers=1, node3@26 peers=1, node4@26 peers=1; the heavier side needs height 176, difficulty 33631923
[note]  7562.4s the heavier side's miner stopped before the reconnection (status 143)
[PASS]  7563.1s the heavier side is at least 150 blocks ahead: node1 and node2 at 177 (151 ahead), tip 41eb14ed338fb29d, work 4651189010, difficulty 35812145; node3 and node4 still at 26, work 20050587, difficulty 5890509; partitioned for 7547 s
[PASS]  7566.8s after the reconnection all four nodes are on the heavier tip within 600 s: seconds after the reconnection: node1 0.3, node2 0.3, node3 2.3, node4 2.9; now node1@177:41eb14ed338f peers=4 synced=True best_peer_height=26, node2@177:41eb14ed338f peers=1 synced=True best_peer_height=177, node3@177:41eb14ed338f peers=2 synced=True best_peer_height=177, node4@177:41eb14ed338f peers=3 synced=True best_peer_height=177
[PASS]  7567.0s supply invariant on node1, at the heavier tip: height 177: issued 88500000000 = pool 3672829041 + unpaid 241863043 + utxo 84585307916
[PASS]  7567.3s supply invariant on node2, at the heavier tip: height 177: issued 88500000000 = pool 3672829041 + unpaid 241863043 + utxo 84585307916
[PASS]  7567.5s supply invariant on node3, at the heavier tip: height 177: issued 88500000000 = pool 3672829041 + unpaid 241863043 + utxo 84585307916
[PASS]  7567.9s supply invariant on node4, at the heavier tip: height 177: issued 88500000000 = pool 3672829041 + unpaid 241863043 + utxo 84585307916
[PASS]  7602.2s with the heavier side mining again, all four follow 3 new blocks within 300 s: node1@180, node2@180, node3@180, node4@180 tip ce4edb6a0ce74e33 (0.6 s after block 180)
[note]  7603.6s node1: height 180, peers 4, state Degraded, local_bans 0, partition_suspected_since None
[note]  7604.3s node2: height 180, peers 3, state Degraded, local_bans 0, partition_suspected_since None
[note]  7604.9s node3: height 180, peers 3, state Connected, local_bans 0, partition_suspected_since None
[note]  7605.3s node4: height 180, peers 4, state Connected, local_bans 0, partition_suspected_since None
[PASS]  7606.6s no honest peer was banned by any node: `locally banned peer` log lines: 0; local_bans by API: node1: 0, node2: 0, node3: 0, node4: 0
[PASS]  7606.6s no node keeps changing its advertised address (at most 5 `advertising` lines per process lifetime): node1: 1, node2: 1, node3: 2, node4: 3
[PASS]  7612.4s every node stops cleanly on `docker stop` (SIGTERM, exit status 0): node1: exit 0 in 0.8 s, node2: exit 0 in 1.3 s, node3: exit 0 in 1.9 s, node4: exit 0 in 1.6 s
[PASS]  7617.6s peer book written on every volume: node1 volume: ['chain.redb', 'node-identity.key', 'node.lock', 'peers.dat']

27 passed, 0 failed in 7621 s
```

Full output, 600 blocks ahead:

```text
[note]     0.0s image qbq-qubiqoin:0.1.0: sha256:515bf157d25e037ff3155813d6404423de185c5f4939f90124a1a82945ef7bdf, source revision c73966163be120beb5bbce14702bb07dcfe53d54ff5ba43f4f4f66e866f38d3a
[PASS]     6.9s four nodes answer on devnet: chain_id qubiqoin-devnet-1, version qubiqoind/0.1.0
[PASS]     6.9s identical genesis hash: fabd4908f16cc2b3
[PASS]     7.0s containers run as the unprivileged user, read-only root, no capabilities: user ['40333:40333']
[PASS]     7.1s no port is published on the host and the network is internal: port bindings ['{}'], internal=true
[PASS]     8.2s first block mined: 8.0 s after `compose up`
[PASS]    15.8s 12 blocks produced: 16 s after `compose up`
[PASS]    15.9s four nodes agree on the tip: node1@12, node2@12, node3@12, node4@12 tip 4eb9dfd587a7ba5e (within 0.1 s)
[PASS]    15.9s supply invariant on node1: height 12: issued 6000000000 = pool 2795144724 + unpaid 397313428 + utxo 2807541848
[PASS]    16.0s supply invariant on node2: height 12: issued 6000000000 = pool 2795144724 + unpaid 397313428 + utxo 2807541848
[PASS]    16.1s supply invariant on node3: height 12: issued 6000000000 = pool 2795144724 + unpaid 397313428 + utxo 2807541848
[PASS]    16.2s supply invariant on node4: height 12: issued 6000000000 = pool 2795144724 + unpaid 397313428 + utxo 2807541848
[PASS]    16.2s Docker health check reports healthy on all four: {1: 'healthy', 2: 'healthy', 3: 'healthy', 4: 'healthy'}
[PASS]    16.4s every node has at least two peers: node1: 3, node2: 3, node3: 3, node4: 3
[PASS]    18.2s node3 and node4 are off the shared network: node1: ['qbq-l600-net'], node2: ['qbq-l600-net'], node3: ['qbq-l600-net-island'], node4: ['qbq-l600-net-island']
[note]    19.7s partition at height about 12 (difficulty 13474; the warm-up miner had 0.1 CPU); the lighter side's miner (4 threads) started on node3, the heavier side's (4 threads) on node1
[note]    22.7s partitioned: node1@13 peers=3, node2@13 peers=3, node3@12 peers=3, node4@12 peers=3
[PASS]    87.8s the lighter side mined about 14 blocks of its own and stopped: last common block at height 12; node3 and node4 at 26 (+14), tip e67c973563a73147, work 20349442; its miner ended with status 143, 71 s after the partition
[PASS]    87.9s scenario condition, as in the accident: the lighter side's tip is more than 16 times as difficult as the first block after the fork: lighter tip difficulty 5978308; the heavier chain's block 13 has difficulty 26221; ratio 228.0
[note]    88.3s partitioned: node1@28 peers=1, node2@28 peers=1, node3@26 peers=1, node4@26 peers=1; the heavier side needs height 626, difficulty 10937628
[note]   693.1s partitioned: node1@37 peers=1, node2@37 peers=1, node3@26 peers=1, node4@26 peers=1; the heavier side needs height 626, difficulty 11042334
[note]  1299.9s partitioned: node1@61 peers=1, node2@61 peers=1, node3@26 peers=1, node4@26 peers=1; the heavier side needs height 626, difficulty 19692073
[note]  1909.7s partitioned: node1@76 peers=1, node2@76 peers=1, node3@26 peers=1, node4@26 peers=1; the heavier side needs height 626, difficulty 20900113
[note]  2511.7s partitioned: node1@101 peers=1, node2@101 peers=1, node3@26 peers=1, node4@26 peers=1; the heavier side needs height 626, difficulty 34352025
[note]  3114.4s partitioned: node1@113 peers=1, node2@113 peers=1, node3@26 peers=1, node4@26 peers=1; the heavier side needs height 626, difficulty 40645199
[note]  3722.5s partitioned: node1@122 peers=1, node2@122 peers=1, node3@26 peers=1, node4@26 peers=1; the heavier side needs height 626, difficulty 37854713
[note]  4329.7s partitioned: node1@128 peers=1, node2@128 peers=1, node3@26 peers=1, node4@26 peers=1; the heavier side needs height 626, difficulty 37106876
[note]  4939.9s partitioned: node1@134 peers=1, node2@134 peers=1, node3@26 peers=1, node4@26 peers=1; the heavier side needs height 626, difficulty 29472779
[note]  5546.7s partitioned: node1@148 peers=1, node2@148 peers=1, node3@26 peers=1, node4@26 peers=1; the heavier side needs height 626, difficulty 32032219
[note]  6153.4s partitioned: node1@162 peers=1, node2@162 peers=1, node3@26 peers=1, node4@26 peers=1; the heavier side needs height 626, difficulty 36272981
[note]  6760.7s partitioned: node1@178 peers=1, node2@178 peers=1, node3@26 peers=1, node4@26 peers=1; the heavier side needs height 626, difficulty 42307387
[note]  7369.6s partitioned: node1@190 peers=1, node2@190 peers=1, node3@26 peers=1, node4@26 peers=1; the heavier side needs height 626, difficulty 42524743
[note]  7971.3s partitioned: node1@206 peers=1, node2@206 peers=1, node3@26 peers=1, node4@26 peers=1; the heavier side needs height 626, difficulty 49751697
[note]  8577.6s partitioned: node1@226 peers=1, node2@226 peers=1, node3@26 peers=1, node4@26 peers=1; the heavier side needs height 626, difficulty 68982605
```

## 6. SIGTERM, SIGINT, SIGKILL

| Experiment | Result |
|---|---|
| `docker stop -t 30` on a node with one peer (SIGTERM to process 1, which is `qubiqoind`) | exit status 0; the command took 1.2 s; log ends `INFO qubiqoind::cli: shutting down` / `qubiqoind stopped`; `peers.dat` (201 bytes, mode 600) on the volume |
| `docker kill --signal=SIGINT` on a node | exit status 0; same two closing lines |
| `docker stop` on every node of the runs of sections 4 and 5 | exit status 0 every time (18 stops), 0.6 to 1.9 s, peer book on every volume |
| `systemctl stop qubiqoind` (SIGTERM) under systemd, Debian 12 and Ubuntu 24.04 | `Result=success`, exit status 0, 0.06 and 0.04 s |
| `docker stop -t 10` on a miner that is process 1 | **10.8 s, exit status 137**: SIGTERM is ignored, Docker kills it after the grace period (M-2) |
| the same miner behind an init process (`--init`) | 2.3 s, exit status 143 |

**SIGTERM stops the node cleanly.** `STOPSIGNAL SIGTERM` is what the image
declares, and no workaround is needed for the node.

## 7. The production-style compose file

`deploy/docker/tests/compose-node-test.sh qbq-qubiqoin:0.1.0`, on devnet,
with the P2P and API ports published on 127.0.0.1 of the host (42933,
42934): **25 passed, 0 failed.**

| Check | Result |
|---|---|
| Container healthy by the image's health check | PASS |
| User 40333:40333, read-only root, `cap_drop: ALL`, `no-new-privileges`, `restart: unless-stopped`, 512 processes, memory and CPU limits | PASS |
| Root filesystem not writable, data volume writable, `CapEff` empty, `NoNewPrivs` 1 | PASS |
| API answers on the host's 127.0.0.1; `/v1/node/self` is 404 from the host and 200 from inside | PASS |
| `docker compose stop`: exit status 0 within 7 s, clean shutdown logged | PASS |
| `docker compose up -d` again: same height (14) and tip | PASS |
| Upgrade by changing the image tag: healthy, same chain, same node identity | PASS |
| Backup of the stopped volume with `tar`, restore into a new volume, node on it has the same chain and its supply adds up | PASS |
| `docker compose down` keeps the volume | PASS |
| Default (mainnet): refused with exit status 2, restarted by Docker again and again | PASS (that is the documented pre-launch behaviour) |

## 8. GPU

```text
$ docker run --rm --gpus all --network none --entrypoint qubiqoin-miner qbq-qubiqoin:0.1.0 --list-devices
CPU: 32 logical cores
CUDA 0: NVIDIA GeForce RTX 4090 (24563 MiB) - usable
OpenCL: unavailable (OpenCL: ClError(-2000))
```

The miner with `--backend cuda` in the node's network namespace, 25 s on
devnet, while the three long-partition runs were using the CPU:

```text
{"accepted_shares":811,"blocks":20,"device":"CUDA 0 NVIDIA GeForce RTX 4090","event":"hashrate","hashrate_hs":189556096.78610185,"height":21,...,"rejected_shares":0,"stale_shares":0,...}
node /v1/supply: {"height":27,"issued":13500000000,"pool":4302276812,"unpaid_credits":511287735,"utxo_total":8686435453,...}
```

13,500,000,000 = 4,302,276,812 + 511,287,735 + 8,686,435,453: the supply
invariant holds on a chain mined by the GPU. These are devnet parameters (an
8 MiB dataset); 190 MH/s says nothing about mainnet.

OpenCL: with an OpenCL loader added to a test image (`ocl-icd-libopencl1`
and an ICD file for the NVIDIA library) the miner answered `OpenCL:
unavailable (OpenCL: ClError(-1001))`: no platform. The NVIDIA driver for
WSL 2 does not provide OpenCL. OpenCL on Linux is therefore **NOT RUN**.

## 8a. Repeated on 2026-12-05 under the difficulty rule of decision 0004

Image `qbq-qubiqoin:rulea`, runtime target of `deploy/docker/Dockerfile`,
built from a git index exported with `git checkout-index` at about 04:00 on
2026-12-05: the consensus, node, wallet-stack and supply-chain changes of
the commits of that day, but not yet the node's automatic update
(`apps/qubiqoind/src/selfupdate`), the desktop wallet and the Linux
packages, which were committed later the same morning. The image was not
rebuilt with them, so these runs do not cover the automatic update. Devnet
genesis `3f34fdb367b81939...`;
compiled in the builder in 1 min 21 s. Driver: `tools/devnet/docker_net.py`
of the same tree, with the change described below. Same host as above.

| What | Result | Numbers |
|---|---|---|
| Normal multi-container run | **PASS** (third run, see below) | 47 of 47 in 156 s. Partition: fork at 40, side A +43, side B +35 in 6 s; both sides agree within themselves 89.7 s after the cut; heal: all four on the heavier tip 2.4 s after the reconnection, reorganization depth 43 on node3 and node4; three hard kills and five start-up kills of node2 survived; a fifth node synced 307 blocks from node3 alone in 3.3 s; no ban |
| Long partition (`--long-partition --ahead-blocks 5`) | **PASS** | 27 of 27 in 115 s. Fork at 21 (difficulty 290 at block 22); the lighter side mined 184 blocks (tip difficulty 6,805, ratio 23.5, more than 16 as in the accident); the heavier side was 266 blocks ahead at the reconnection (its miner ran while the lighter side mined); all four on the heavier tip 4.8 s after the reconnection; supply invariant on all four; no ban |

The first two normal runs failed one check each, "side B agrees within
itself" (node3 at 73, node4 at 43; then node3 at 73, node4 at 45), and
passed the other 46. Cause, from node4's log at debug level in a fourth
run: the connections of node3 and node4 to each other and to side A had
been opened over the shared network. After `docker network disconnect`
they go silent rather than close, and a node notices only after its ping
interval and ping timeout (60 s and 20 s): node4 logged `disconnected:
Timeout` for all three 69 s after the cut, dialled node3 over the island
network and was at node3's tip within a second. Under the old difficulty
rule each side took minutes to mine its 15 blocks (334 s in a run of the
image of `c739661` on the same day: 47 of 47), so those connections were
gone before the check; under the new rule a side mines them in seconds and
the check's 60 s ended before the 80 s timer. The driver now waits from
the cut for at least 120 s (and at least 60 s after the miners stop)
before it judges agreement within a side; what it asserts is unchanged.
This is a property of the test network (silent connections), not a fault
in the node's sync; that a node can be cut off for up to 80 s by
connections that went silent follows from the ping timers and was not
changed.


Same driver file as above. Image `qbq-qubiqoin:0.1.0` of that build (ID
`sha256:f34c8ab325df...`, labelled with the commit's hash of that time,
`d63c3426d2c5...`).

| Run | Result | What happened |
|---|---|---|
| Normal run, three times | **46 passed, 1 failed**, each time | The partition healed (reorganization 15 deep, 7.5 to 21.7 s after reconnection). The failed check: node4, on two networks, wrote 32, 10 and 14 `advertising` lines; every other node 1 or 2 (QBQ-N-2) |
| Long partition, **5 blocks ahead**, the accident's condition (ratio 176) | **FAIL: 22 passed, 5 failed** | node3 and node4 never adopted the heavier chain: not within 300 s, not after mining had resumed (node1 and node2 at height 56, node3 and node4 still at 27). The driver's note: "node3 does NOT have the heavier chain's first block after the fork (height 14, difficulty 44098); node3's own tip has difficulty 7781449" |
| Long partition, 150 blocks ahead, the accident's condition (ratio 237) | **NOT COMPLETED** | Cut off by an outage of the test platform at height 162 of the 178 the heavier side needed; the reconnection was never reached |
| Long partition, 150 blocks ahead, **without** the condition (fork at height 26, ratio 2.2; an early version of the scenario) | 25 passed, 1 failed | All four on the heavier tip 3.6 s after reconnection, after 9,250 s apart. The failed check is the `advertising` one (node4: 11) |
| Rehearsal, 5 blocks ahead, without the condition (ratio 1.9) | 26 passed, 0 failed | All four on the heavier tip in 1.5 s |
| Workspace tests | **FAIL: 716 passed, 1 failed**, 4 ignored | `list_devices_prints_the_cpu_and_every_gpu` (M-1) |

The two rows in the middle decide the cause: a lead of 150 blocks was
followed at once when the ratio was small, and a lead of 5 blocks was never
followed when the ratio was large. Output of the failing run:

```text
[note]     0.1s image qbq-qubiqoin:0.1.0: sha256:f34c8ab325df083923bc21e8cf2c01f73d037e3157a7873c4cd5356663936396, source revision d63c3426d2c5e08645555a4085289ffb26c9080c832100c6355930cb2bad2d48
[PASS]     9.5s four nodes answer on devnet: chain_id qubiqoin-devnet-1, version qubiqoind/0.1.0
[PASS]     9.5s identical genesis hash: fabd4908f16cc2b3
[PASS]    10.4s containers run as the unprivileged user, read-only root, no capabilities: user ['40333:40333']
[PASS]    10.9s no port is published on the host and the network is internal: port bindings ['{}'], internal=true
[PASS]    13.6s first block mined: 12.1 s after `compose up`
[PASS]    17.3s 12 blocks produced: 16 s after `compose up`
[PASS]    17.6s four nodes agree on the tip: node1@13, node2@13, node3@13, node4@13 tip 3157706671b304f4 (within 0.3 s)
[PASS]    17.8s supply invariant on node1: height 13: issued 6500000000 = pool 4435832945 + unpaid 843245232 + utxo 1220921823
[PASS]    18.1s supply invariant on node2: height 13: issued 6500000000 = pool 4435832945 + unpaid 843245232 + utxo 1220921823
[PASS]    18.2s supply invariant on node3: height 13: issued 6500000000 = pool 4435832945 + unpaid 843245232 + utxo 1220921823
[PASS]    18.4s supply invariant on node4: height 13: issued 6500000000 = pool 4435832945 + unpaid 843245232 + utxo 1220921823
[PASS]    18.8s Docker health check reports healthy on all four: {1: 'healthy', 2: 'healthy', 3: 'healthy', 4: 'healthy'}
[PASS]    19.0s every node has at least two peers: node1: 3, node2: 3, node3: 3, node4: 3
[PASS]    21.0s node3 and node4 are off the shared network: node1: ['qbq-lq-net'], node2: ['qbq-lq-net'], node3: ['qbq-lq-net-island'], node4: ['qbq-lq-net-island']
[note]    22.6s partition at height about 13 (difficulty 24923; the warm-up miner had 0.1 CPU); the lighter side's miner (4 threads) started on node3, the heavier side's (4 threads) on node1
[note]    24.4s partitioned: node1@17 peers=3, node2@17 peers=3, node3@14 peers=4, node4@14 peers=4; fork at 13, lighter side +1
[PASS]    43.5s the lighter side mined about 14 blocks of its own and stopped: last common block at height 13; node3 and node4 at 27 (+14), tip 1da2f810481f7187, work 27264094; its miner ended with status 143, 24 s after the partition
[PASS]    43.6s scenario condition, as in the accident: the lighter side's tip is more than 16 times as difficult as the first block after the fork: lighter tip difficulty 7781449; the heavier chain's block 14 has difficulty 44098; ratio 176.5
[note]    43.9s partitioned: node1@24 peers=3, node2@24 peers=3, node3@27 peers=4, node4@27 peers=4; the heavier side needs height 32, difficulty 2994384
[note]   135.6s the heavier side's miner stopped before the reconnection (status 143)
[PASS]   136.5s the heavier side is at least 5 blocks ahead: node1 and node2 at 32 (5 ahead), tip 916c69d3b91b3f32, work 125689403, difficulty 31397771; node3 and node4 still at 27, work 27264094, difficulty 7781449; partitioned for 117 s
[FAIL]   437.7s after the reconnection all four nodes are on the heavier tip within 300 s: seconds after the reconnection: node1 0.3, node2 0.3, node3 NOT within 300, node4 NOT within 300; now node1@32:916c69d3b91b peers=3 synced=True best_peer_height=27, node2@32:916c69d3b91b peers=3 synced=True best_peer_height=32, node3@27:1da2f810481f peers=3 synced=False best_peer_height=32, node4@27:1da2f810481f peers=3 synced=False best_peer_height=32
[PASS]   438.0s supply invariant on node1, at the heavier tip: height 32: issued 16000000000 = pool 3083012195 + unpaid 678858346 + utxo 12238129459
[PASS]   438.3s supply invariant on node2, at the heavier tip: height 32: issued 16000000000 = pool 3083012195 + unpaid 678858346 + utxo 12238129459
[FAIL]   438.6s supply invariant on node3, at the heavier tip: height 27: issued 13500000000 = pool 6523255499 + unpaid 2027314447 + utxo 4949430054; but node3 is not on the heavier tip
[FAIL]   438.9s supply invariant on node4, at the heavier tip: height 27: issued 13500000000 = pool 6523255499 + unpaid 2027314447 + utxo 4949430054; but node4 is not on the heavier tip
[note]   439.2s node3 does NOT have the heavier chain's first block after the fork (height 14, 6cdd15e2f602be73, difficulty 44098); node3's own tip has difficulty 7781449
[FAIL]   762.2s with the heavier side mining again, all four follow 3 new blocks within 300 s: node1@56, node2@56, node3@27, node4@27
[note]   764.1s node1: height 56, peers 3, state Degraded, local_bans 0, partition_suspected_since None
[note]   764.7s node2: height 56, peers 3, state Connected, local_bans 0, partition_suspected_since None
[note]   765.3s node3: height 27, peers 3, state Degraded, local_bans 0, partition_suspected_since None
[note]   765.7s node4: height 27, peers 3, state Connected, local_bans 0, partition_suspected_since None
[PASS]   769.8s no honest peer was banned by any node: `locally banned peer` log lines: 0; local_bans by API: node1: 0, node2: 0, node3: 0, node4: 0
[FAIL]   769.8s no node keeps changing its advertised address (at most 5 `advertising` lines per process lifetime): node1: 0, node2: 1, node3: 2, node4: 24
[PASS]   774.7s every node stops cleanly on `docker stop` (SIGTERM, exit status 0): node1: exit 0 in 1.3 s, node2: exit 0 in 0.9 s, node3: exit 0 in 1.1 s, node4: exit 0 in 0.9 s
[PASS]   779.1s peer book written on every volume: node1 volume: ['chain.redb', 'node-identity.key', 'node.lock', 'peers.dat']

22 passed, 5 failed in 784 s
```

## 10. The first runs and the accident: commit `59a621a`

Same node code as `bad61e6`, another genesis block. The driver was its first
version: no ban check, no advertised-address check, no long-partition
scenario.

| | Run 1 | Run 2 | Run 3 | Run 4 |
|---|---|---|---|---|
| Checks | 43 passed, 0 failed | 45 passed, 0 failed | 45 passed, 0 failed | **heal failed**; the run was then interrupted |
| Last common block | height 24 | height 22 | height 22 | height 21 |
| Side A (node1, node2; 2 threads) at the heal | height 39 (+15), work 143,397,614 | height 37 (+15), work 163,787,913 | height 37 (+15), work 254,514,692 | height 36 (+15), work 335,679,464, tip difficulty 43,943,467 |
| Side B (node3, node4; 4 threads) at the heal | height 41 (+17), work 189,224,735 | height 38 (+16), work 446,103,325 | height 40 (+18), work 721,549,017 | height 37 (+16), work 463,004,112, tip difficulty 86,375,519 |
| All four on the heavier tip (B) | PASS, within 24 s (coarse: the host was heavily loaded) | PASS: node1 4.99 s, node2 5.05 s | PASS: node1 3.81 s, node2 3.89 s | **FAIL: node1 and node2 stayed on A for 900 s** |
| Hard kills of node2 | 3, all PASS | 3 + 6 during start-up, all PASS | 3 + 6, all PASS | not reached |
| Fifth node syncs from node3 alone | PASS: 56 blocks, 10.1 s | PASS: 51 blocks, 1.3 s | PASS: 54 blocks, 0.9 s | not reached |
| `docker stop` of the nodes | 5 x exit 0 | 5 x exit 0 | 5 x exit 0 | not reached |

**Run 4 and the accident.** In run 4 the first block after the fork (height
22) had difficulty 1,555,339 on both branches. When the network was joined
again, node1 and node2 (tip difficulty 43,943,467; one sixteenth of it is
2,746,466) did not keep that block of branch B, nor the next one
(2,220,682), and so could never connect the rest: 15 minutes later node1
still answered 404 for B's tip header while reporting `best_peer_height:
37`, `synced: false` and four connections to nodes on B. The driver then
went on to its next step and started a miner on node1, and at that point the
machine was paused and the session with it. The containers kept running for
8.5 hours:

- side A (node1, node2), now mining, reached height 579 and overtook B's
  work many times over;
- node3 and node4 stayed at height 37 for the whole time (`synced: false`,
  `best_peer_height: 577`, state `PartitionSuspected`). Their tip difficulty
  was 86,375,519; one sixteenth is 5,398,469; branch A's block 22 (1,555,339)
  is below it. Eight hours later node3 still answered 404 for that block's
  header;
- node3 and node4 banned node1 and node2, which are honest, again and again:
  21 lines `locally banned peer 172.21.0.x:... for 3600s: useless data` in
  their two logs, the first 40 minutes after the reconnection;
- node4, which was on two Docker networks, wrote 3,267 `advertising` lines,
  switching between its two addresses about once a minute.

So the split was permanent in **both** directions: first the side with less
work could not follow, and after it had become the side with more work the
other side could not follow either. The logs and API snapshots of that state
are in `.local/evidence/long-partition/` and
`.local/devnet/linux-evidence/run4-stuck/` on the test host.

## Defects and observations

### QBQ-N-1. After a partition, a node could be unable to follow the heavier chain, ever: FIXED in `bd7b8ff`

- **Cause** (as found here, and as the fix's commit states it): in
  `crates/qubiqoin-store/src/chain.rs` a block that does not extend the tip
  was stored only if its own difficulty was at least one sixteenth of the
  difficulty of the node's **current tip**
  (`SIDE_BRANCH_MIN_DIFFICULTY_DIVISOR = 16`). The rule compared against the
  tip of today, not against the difficulty where the branch began. When the
  difficulty had risen more than 16 times since the fork, the first block of
  the other branch was always "cheap", was never stored, and nothing built
  on it could be connected, whatever the total work of that branch. The node
  stayed on its own chain for good, reported `synced: false`, and after a
  while banned the honest peers that kept offering it the chain it needed.
- **When it happened:** on devnet the difficulty rises about 1.4 times per
  block over the first few dozen blocks of a chain, so a fork about nine
  blocks deep on the node's own side was enough during that rise.
- **Evidence, before and after:**

  | Run | Commit | Fork | First block after the fork | Tip difficulty of the nodes that had to switch | Ratio | Outcome |
  |---|---|---|---:|---:|---:|---|
  | Normal run 4 | `59a621a` | 21 | 1,555,339 | 43,943,467 | 28 | never switched (900 s) |
  | The accident, other direction | `59a621a` | 21 | 1,555,339 | 86,375,519 | 55 | never switched in 8.5 h; honest peers banned |
  | Long partition, 5 ahead | `bad61e6` | 13 | 44,098 | 7,781,449 | 176 | never switched |
  | Long partition, 150 ahead, no condition | `bad61e6` | 26 | 8,127,655 | 18,054,626 | 2.2 | switched in 3.6 s |
  | Long partition, 5 ahead | **`c739661`** | 14 | 76,659 | 10,776,995 | 141 | **switched in 18.6 s** |
  | Long partition, 150 ahead | **`c739661`** | 12 | 25,773 | 5,890,509 | 229 | **switched in 2.9 s** |
  | Long partition, 600 ahead | **`c739661`** |  | | | | not finished |

  In every failing run the node that failed answered 404 for the header of
  the heavier chain's first block after the fork.
- **The fix** (not part of this work): the node asks for headers, verifies
  their work itself and admits a branch that is proven heavier; see
  `docs/spec/sync.md`. What is verified here is the behaviour, from outside,
  on Linux, in the three long-partition runs and the two normal runs of the
  current commit.

### QBQ-N-2. A node on two networks kept changing the address it advertised: FIXED in `bd7b8ff`

- Before: node4, on both Docker networks from the partition on, alternated
  between its two addresses about once a minute for as long as it ran: 3,267
  `advertising` lines in the 8.5 hours of the accident, 10 to 32 in each run
  of section 9.
- Now: every node wrote exactly 1 such line per process lifetime in the two
  normal runs, and see section 5 in the long-partition runs.

### M-1. The miner printed a panic message when no NVIDIA driver was installed, and its own test failed there: FIXED in `bd7b8ff`

- Before: on a Linux machine without `libcuda.so`, every start that probed
  CUDA wrote a Rust panic message from `cudarc` to standard error (the panic
  was caught, the miner went on). The test
  `list_devices_prints_the_cpu_and_every_gpu` asserts an empty standard
  error, so `cargo test --workspace` failed on any Linux machine without an
  NVIDIA driver: 716 passed, 1 failed on both earlier commits.
- Now: `qubiqoin-miner --list-devices` in the runtime image writes 0 bytes
  to standard error, and the workspace tests pass without a GPU (section 2)
  and with one (2').

### M-2. The miner has no signal handler: OPEN

- Listed under "Not done" in `docs/mining/README.md`. What it means in
  practice, measured on the current commit: as process 1 of a container the
  miner ignores SIGTERM, and `docker stop` waits out the grace period and
  kills it (10.8 s with `-t 10`, exit status 137). Behind an init process
  (`--init`, `init: true`) it ends in about 2 s with status 143; under
  systemd at once with `Result=success`. The compose file and the documents
  use an init process. Without `--stdin-control` there is no way to make it
  write its `stopped` event.

### Observations (not defects)

- **O-1. Two nodes can hold two connections to each other.** A node on two
  networks is connected once per address, and after a reconnection two
  single-homed nodes were seen connected in both directions at once (a node
  with 5 peers in a network of 3 other nodes; seen again on the current
  commit). For the node's author to judge whether one peer should be able to
  hold two connection slots.
- **O-2. Colour codes in the log.** When standard error is not a terminal
  the node still writes terminal colour codes. The image and the unit set
  `NO_COLOR=1`, which the node honours.
- **O-3. The API through a published Docker port** is seen by the node as a
  remote client (rate limits apply; `/v1/node/self` is 404). Expected from
  the node's rules; it is in the operator guide.
- **O-4. A data directory is tied to its network.** Starting another network
  on it moves the chain database aside (`chain-<genesis>.redb.retired`) and
  starts an empty one, with a warning in the log; going back does not bring
  the old one back by itself. Mode changes: full to pruned is accepted,
  pruned to full or archive is refused with a clear message.
- **O-5. `git archive` on Windows** writes CRLF text files unless
  `core.eol=lf` is forced. A release built from such an export would not be
  byte-identical to one built on Linux.
- **O-6. Debian's and Ubuntu's container images forbid service actions in
  maintainer scripts** (`/usr/sbin/policy-rc.d` answers 101). With it in
  place the package's `prerm` does not stop a running node on removal. A
  server has no such file; the tests remove it.
- **O-7. Noticing a partition takes about a minute.** After a silent
  disconnect the nodes still counted their lost peers for 60 to 95 s.

## What was not tested

- Anything on a real network: several machines, latency, packet loss, NAT,
  DNS seeds, IPv6. Every node here ran on one computer, and Docker bridge
  networks deliver packets in well under a millisecond.
- Mainnet (does not exist) and testnet with peers.
- Transactions. Every block was empty of user transactions: no wallet was
  part of these runs.
- The long-partition test with `--keep-mining`; a partition with more than
  two sides; a node of the old protocol version among new ones.
- A kill at a moment known to be inside a database write; power loss; a
  full disk; a corrupted file on a real disk.
- STANDARD (mainnet-size) proof-of-work parameters on Linux; later epochs.
- OpenCL on Linux; AMD or Intel GPUs; several GPUs; GPU mining under the
  systemd unit; a GPU in the Hive OS package.
- The Hive OS package on a real Hive OS rig.
- `deploy/server/04-node.sh` on the real seed host: it was run only in
  containers.
- `--portmap`, `--relay`, `--reach`, a reverse proxy in front of the API,
  the per-client rate limits under load, a miner on another machine than
  its node.
- Other CPU architectures, other distributions than Debian 12 and Ubuntu
  24.04 (and Ubuntu 20.04 for the Hive OS miner), musl.
- A second build host for the reproducibility claim.

## Raw material

The complete logs are on the test host, in directories that git ignores:
`.local/devnet/linux-evidence-c739661/` (current commit: every run of
sections 4 and 5 with each container's log and `result.json`),
`.local/devnet/linux-evidence-d63c342/` (commit `bad61e6`, under its hash of
that time), `.local/devnet/linux-evidence/` (commit `59a621a`) and
`.local/evidence/long-partition/` (the accident). This document carries what
matters from them.
