# Devnet soak test in Linux containers (2026-12-05)

A six-node QUBIQOIN development network (devnet) ran for 7 hours 18 minutes
in Linux containers on one computer, through changes of hashrate, a network
partition, hard kills, wiped nodes, continuous wallet traffic and continuous
use of a public API, with invariants checked every minute. Scope: devnet
parameters, private Docker networks, one host. Nothing here ran on mainnet
or touched a public network.

Status words: **PASS** and **FAIL** mean the check was run and that was its
result. **NOT RUN** means it was not run.

> **In short.** 438 samples, one a minute, over 7 h 18 min: the supply
> invariant held in all 2,618 node readings, no node ever reported a local
> ban (2,181 readings), all nodes agreed on the chain whenever they were
> supposed to, and no node, wallet daemon or API client wrote a single line
> at WARN or ERROR level. Every one of 10 kills (11 SIGKILLs, one of them
> during start-up) and 2 wiped nodes came back consistent; the partition
> healed onto the heavier side; every node stopped cleanly at the end. **One invariant violation** was recorded: for six
> minutes after the partition healed, the exchange's books and the wallet
> daemon's `getbalance` differed by 1.57335319 QBQ. Its analysis found
> **defect QBQ-SOAK-2**: `qubiqoin-walletd` counts the change of one of its
> unconfirmed transactions even when another of its unconfirmed transactions
> spends it (reproduced deterministically on HEAD `fd6672f3`). The wallet
> traffic also found **defect QBQ-SOAK-1**: the wallet library's dust rule is
> three times looser than the node's relay rule at the minimum fee rate, so
> the wallets sign payments and change outputs that every node refuses
> (seen 2 times in the soak, reproduced deterministically on HEAD). Neither
> is a consensus fault and neither loses coins. HEAD moved during the run;
> the short checks were repeated on HEAD `fd6672f3` (all passed, both
> defects still present), and again on HEAD `42e69edc`, which by then
> carried commits for both defects: both reproductions now pass, and the
> short checks pass (section 13). The fixes were not soaked.

## 1. What was tested

The soak ran on a snapshot of the working tree, not on a commit: another
engineer was committing in the same tree during the night.

| | |
|---|---|
| `git rev-parse HEAD` at the snapshot | `db0f01fa18293f9059e904194b208edbd5f095fde01e324fc53d08c4ab5c886a` ("Launch: manifest format 3 on the website, release keys in the Linux build, public API seed, api and updates origins") |
| Snapshot | 2026-12-05 05:21:15 UTC, `robocopy` of the tree without `target`, `.local`, `.git`, `website\dist`, `fuzz\corpus`, `fuzz\findings`; 56 text files with CRLF (or mixed) line endings converted to LF, as in `docs/evidence/seed-rehearsal.md` (the build's toolchain check and the embedded kernels need LF) |
| Uncommitted files in the snapshot (`git status --porcelain`) | modified: `.github/workflows/ci.yml`, `Cargo.lock`, `Cargo.toml`, `apps/qubiqoin-wallet/src/update.rs`, `apps/qubiqoind/tests/node/partition.rs`, `crates/qubiqoin-client/Cargo.toml`, `crates/qubiqoin-client/src/private_file.rs`, `crates/qubiqoin-update/src/{check,lib,manifest,state,tests}.rs`, `crates/qubiqoin-wallet-core/Cargo.toml`, `crates/qubiqoin-wallet-core/src/file.rs`, `docs/audit/2026-12-04-internal-findings.md`, `docs/spec/sync.md`, `tools/dev/bitcoin-anchor.ps1`, `tools/dev/launch-preflight.ps1`; untracked: `apps/qubiqoin-walletd/tests/audit3_request_id.rs`, `apps/qubiqoind/tests/audit2_selfupdate.rs`, `crates/qubiqoin-core/tests/audit2_difficulty.rs`, `crates/qubiqoin-owner-only/{Cargo.toml,src/lib.rs}`, `crates/qubiqoin-update/src/rollout.rs`, `crates/qubiqoin-update/tests/{audit2_schedule,audit3_format,audit3_state}.rs`, `docs/audit/2026-12-05-pre-launch-delta.md`, `tools/dev/launch.ps1`, `tools/dev/launch/{common.ps1,freeze.py,lane-linux.ps1,lane-tests.ps1,lane-windows.ps1,launched.py,sign-manifest.ps1}`, `tools/refimpl/tests/test_audit2_difficulty.py`, and this test's own files under `tools/devnet/soak*`. 18 tracked files changed, 1,478 insertions, 303 deletions |
| Node image | `qbq-soak-node:2`, runtime target of `deploy/docker/Dockerfile`, ID `sha256:b28b5b071ce47d22296e0926ea68ca8d5b108efc1073eea270d0cdea9ed4a2a5`, label `org.opencontainers.image.revision` = `db0f01fa...-dirty`, built with `CARGO_BUILD_JOBS=8` |
| Tools image | `qbq-soak-tools:2` (`tools/devnet/soak/Dockerfile`: the node image plus `qubiqoin-walletd`, `qubiqoin-wallet-cli`, Python 3, the Docker client and the soak helpers), ID `sha256:d351d2b8a7a797bef93036b913a00add6bb795e841ea1055407997eb0a0755d1` |
| Programs (SHA-256) | `qubiqoind` `3a76600d64bacc2518915984a057284c272f5fd699f52aa4459f2e99f294d650`; `qubiqoin-miner` `b6ad467ee050365346dd9d663e50ea2cfc42ee26abe8b729522a978f284c0fa6`; `qubiqoin-walletd` `ee022c8b61e007b1aa5171f85e312bd1197bb1d7c42603ac84d664f13956e2b0`; `qubiqoin-wallet-cli` `99db1173ccf9456f3c207b2089358184619484466c65d126992366654c73317a`; `qubiqoin-healthcheck` `149795d03d59c055bf323dde01f96f99eb768e497877a80f02847506916d0aec` |
| Network | devnet, chain id `qubiqoin-devnet-1`, genesis `3f34fdb367b81939eaf93d81cfa5ca9c186974ba1f605e09bc24863f85f4d29d` (difficulty rule A), the same on all six nodes |
| Host | Windows 11 (10.0.26300), 13th Gen Intel Core i9-13900K (32 logical CPUs), 31 GB, Docker Desktop 28.3.2 with Linux containers on WSL 2. Shared: another engineer's builds and, until about 09:45 UTC, a second soak run of another agent ran on the same host (observations O-7 and O-8) |
| Duration | 05:31:33 to 12:49:37 UTC, 26,284 s (7 h 18 min) |
| Resource limits | sum of all soak containers' limits at most 8 CPUs and 12 GB: 6 nodes x 0.5 CPU / 1 GiB, walletd container 1.0 / 1 GiB, API client 0.2 / 128 MiB, driver 0.5 / 512 MiB, miner1 0.1, miner2 0.2, strong miner up to 3.0 (only during the ramp boost and phase 2), exchange simulator 1.5 / 2 GiB (only while no strong miner ran) |

The image has no update trust root: the working tree has no
`release-keys/` directory, so the build's `COPY release-key[s]` copied
nothing and every node logged "automatic update: this build has no release
key: it never checks for or installs updates". The update path was not part
of this test.

## 2. Setup

```text
   net A (internal):  node1   node2   node3   node4
   net B (internal):                  node3   node4   node5   node6
```

| Node | Networks | Given peers | Role |
|---|---|---|---|
| node1 | A | node2 | hosts miner1 (0.1 CPU, 1 thread), whose rewards go to the customer wallet cust-a |
| node2 | A | node1 | hosts `qbq-soak-x-walletd`: `qubiqoin-walletd` over the exchange's hot wallet and two command-line wallets, all on node2's loopback API |
| node3 | A, B | node1, node2 | bridge |
| node4 | A, B | node1, node3 | bridge; hosts the strong miner |
| node5 | B | node3, node4 | `--public-api --rpc 0.0.0.0:42334`; queried all the time by `qbq-soak-x-apiclient` from net B |
| node6 | B | node4, node5 | hosts miner2 (0.2 CPU, 1 thread), keyless payout address |

Every node: `--network devnet --no-seeds --allow-private-peers`, user
40333, read-only root, all capabilities dropped, `no-new-privileges`, no
published port, both networks `--internal`. The driver
(`tools/devnet/soak.py`) ran detached in its own container with the Docker
socket, so that it did not depend on the session that started it.

**Every minute** the driver read, from every node over its loopback API
(one `docker exec` per node): `/v1/info`, `/v1/supply`, `/v1/node/self`
(not on node5, where `--public-api` turns it off) and the size of the data
directory; checked the supply invariant (issued = pool + unpaid_credits +
utxo_total, and issued = 5 QBQ x height); compared the block at the lowest
height minus two on all nodes (within each side while partitioned) and the
total work of the tip whenever all tips were equal; read `docker stats`;
appended every container's new log lines to `.local/soak/x/logs/`, counted
and classified WARN/ERROR lines; and read the reports of the transaction
generator and the API client. Median time of one sample 3.3 s, maximum
16.5 s; median interval between samples 60.0 s, maximum 66 s.

**Violation rules**: supply invariant false on any node; `local_bans` above
0 or a `locally banned peer` log line; nodes that should agree disagreeing on
a block for 5 samples in a row; a node container not running when it should;
a running node's API silent for 3 samples; a panic; the exchange's books
different from `getbalance` after a second look 20 s later; a payment to the
name going to another address; a confirmed withdrawal missing in the
receiving wallet; any 429 or 5xx in normal public API use; a `--public-api`
rule not holding; a node not back cleanly after SIGKILL or resync; a node not
stopping with exit status 0.

## 3. Phases and results

| Phase | Start (UTC) | Minutes | Blocks | Mean interval (s) | Median (s) | Difficulty first / last |
|---|---|---:|---:|---:|---:|---|
| Ramp (with boost) | 05:31:48 | 13.3 | 605 | 1.3 | 0 | 200 / 4,700,048 |
| 1. Steady, two miners | 05:45:09 | 30.1 | 31 | 57.8 | 46 | 4,775,663 / 4,898,774 |
| 3. Partition of node5, node6 | 06:15:15 | 30.9 | 20 | 95.1 | 48.5 | 4,885,204 / 4,001,258 |
| 4. Kills | 06:46:09 | 30.4 | 32 | 56.7 | 38 | 4,058,758 / 4,140,206 |
| 5. Resync of node4 | 07:16:35 | 0.2 | | | | |
| 1. Steady again (baseline) | 07:16:46 | 20.1 | 22 | 55.6 | 33.5 | 4,196,155 / 4,255,789 |
| 2. Strong miner | 07:36:50 | 30.1 | 150 | 12.0 | 7.5 | 4,326,699 / 31,963,933 |
| 2. Recovery (with kills, burst, resync of node3) | 08:06:59 | 270.9 | 210 | 77.4 | 53.5 | 32,441,545 / 12,430,112 |
| Final steady, then stop | 12:37:50 | 11.8 | 10 | 36.9 | 21.5 | 12,482,121 / 13,320,739 |

Final main chain: height **1,081**, total work 6,086,055,755 on all six
nodes; 418 transactions in 231 blocks (at most 26 in one block). Beyond the
main chain, 11 blocks of node1-node4's side were abandoned at the heal, and
in the first 47 seconds of the chain (see 3.0) competing branches of up to
11 blocks were abandoned.

### 3.0 Ramp

Under rule A the difficulty approaches what the hashrate justifies with a
time constant of 3,600 s, so from devnet's initial difficulty (200) two weak
miners would need about 1.6 hours to reach 60 s blocks. The driver ran the
strong miner for the first 188 s, until the difficulty (4,146,657) passed
95 % of 60 s times the two miners' reported hashrate (65,560 H/s, target
3,933,600), then stopped it and let the chain settle for 10 minutes: 605
blocks in 13.3 minutes. In the first 47 seconds (05:31:49 to 05:32:35), with
several blocks a second at difficulties from 200 up, the six nodes logged 63
reorganizations: 29 of one block and 34 of 2 to 11 blocks. After that no
node reorganized at all for the rest of the run, except at the partition
heal (4 x 11 blocks), not even during the 12-second blocks of phase 2. On
mainnet, with its far higher initial difficulty, this burst does not occur;
devnet's start does it every time.

### 3.1 Phase 1: steady mining with two miners of different strength

miner1 (0.1 CPU) and miner2 (0.2 CPU) reported 28,832 and 56,414 H/s at
the end of steady-1 (ratio 1 : 1.96). Mean block interval 57.8 s over 31
blocks; 55.6 s over 22 blocks in steady-2. All nodes agreed in every sample.

### 3.2 Phase 3: partition of two nodes for 20 minutes, then reconnection: PASS

`docker network disconnect` of node3 and node4 from net B at 06:15:16 left
node5 and node6 alone on net B, with miner2; node1 to node4 kept miner1.
Mining continued on both sides; the miners kept running through the
reconnection.

| | Side A (node1-node4, miner1) | Side B (node5, node6, miner2) |
|---|---|---|
| Last common block | 637 | 637 |
| Own blocks after 1,219 s | 11 (height 648) | 14 (height 651) |
| Total work at the reconnection | 523,668,401 | 541,577,892 (heavier) |
| Each side agreed within itself | yes | yes |

| After `docker network connect` (06:35:35, 1.5 s for both) | Result |
|---|---|
| node1-node4 on the heavier chain (first poll that saw block 651 of side B) | 31.6 to 31.7 s; all six on one tip 0.1 s later |
| Reorganization logged | node1, node2, node3, node4: `reorganized chain depth=11`, at 06:36:07 |
| Supply invariant on all six afterwards | PASS |
| `local_bans` (node1-4, node6) and ban lines in all logs | 0 and 0 |

Most of the 32 s is the time until a node dials the other side again; the
`docker_net.py` run of section 13 (reconnection with the miners stopped and
peers still in the books) took 2.5 s. One sample (06:35:55, 20 s after the
reconnection) saw the two sides on different blocks, within the grace the
rules give a heal; the next sample agreed.

### 3.3 Phase 4: hard kills and restarts: PASS (10 of 10)

`docker kill` (SIGKILL), down 15 to 120 s (random), `docker start`. The
containers in a killed node's network namespace (its miner, or the walletd
container on node2) were restarted after it.

| # | Node | Why | Down (s) | API back after start (s) | Caught up after start (s) | Height at kill / first answer | Error lines | Database notes | Supply |
|---:|---|---|---:|---:|---:|---|---:|---:|---|
| 1 | node3 | most peers (6) | 17.5 | 0.33 | 0.56 | 657 / 657 | 0 | 0 | PASS |
| 2 | node4 | random | 81.5 | 0.14 | 0.36 | 663 / 664 | 0 | 0 | PASS |
| 3 | node2 | walletd's node | 18.1 | 0.60 | 0.92 | 666 / 666 | 0 | 0 | PASS |
| 4 | node1 | miner1's node | 105.5 | 3.49 | 6.40 | 668 / 668 | 0 | 0 | PASS |
| 5 | node4 | random, plus a second SIGKILL 1.0 s after `docker start` (it lived 1.35 s) | 121.4 | 0.28 | 0.54 | 674 / 677 | 0 | 0 | PASS |
| 6 | node2 | random | 26.7 | 0.92 | 1.19 | 682 / 683 | 0 | 0 | PASS |
| 7 | node3 | recovery phase | 118.9 | 0.33 | 0.57 | 867 / 868 | 0 | 0 | PASS |
| 8 | node5 | the public API node | 73.9 | 0.32 | 0.52 | 872 / 872 | 0 | 0 | PASS |
| 9 | node2 | walletd's node | 87.4 | 0.66 | 0.92 | 874 / 874 | 0 | 0 | PASS |
| 10 | node4 | random | 30.9 | 0.33 | 0.57 | 953 / 953 | 0 | 0 | PASS |

"Caught up" is the first time its tip equalled the highest other node's.
"Database notes" counts `chain database:` lines other than the creation of
a new database: there were none after any kill. The wallet daemon was
restarted three times with its node and continued; miner1 once.

### 3.4 Phase 5: a wiped node resyncs from scratch: PASS (2 of 2)

The container and its volume were deleted and a new one started with the
same arguments and an empty volume.

| Node | When | Blocks to sync | API up (s) | At the target height (s) | Speed (blocks/s) | Peers afterwards | Supply |
|---|---|---:|---:|---:|---:|---:|---|
| node4 | 07:16:36 | 689 | 0.55 | 9.4 | 77.8 | 5 | PASS |
| node3 | 09:22:31 | 889 | 0.44 | 19.7 | 46.1 | 5 | PASS |

node3's sync stood still at height 565 for about 8.5 s (polls at 5.9 s to
14.3 s all read 565), then went on at about 70 blocks/s. Without the pause
the speed would have been about 80 blocks/s. Observation O-2.

### 3.5 Phase 2: a miner with about ten times the hashrate for 30 minutes (rule A)

The strong miner (4 threads; 3.0 CPUs for the first 2 minutes, then its
quota adjusted every 5 minutes towards 10 times the two others' reported
hashrate: 1.22, 1.57, 1.33 CPUs)
mined from 07:36:50 to 08:06:59. On this shared host the miners' reported
hashrates were noisy (the first adjustment saw a ratio of 24.6), so the
effective multiple is taken from the chain itself: the difficulty of the
blocks found over the time they took.

| | Value |
|---|---|
| Baseline (median difficulty of the 30 min before) | 4,126,742 |
| Hashrate the chain implies, 30 min before / during | 80,308 / 1,218,230 H/s: **15.2 times**, not 10 |
| Blocks during the 30 minutes | 150, mean interval 12.0 s |
| Difficulty when it left | 31,963,933 = **7.75 x** baseline (peak; 7.86 x on the first block after) |
| Rule A, continuous model, 15.2 x for 1,800 s from 1 x | 6.6 x (`x(t) = k - (k - 1) exp(-t/3600)`); the measured 7.75 includes the first two minutes at about 24 x |
| **Back within 20 % of the 60 s target** (rolling mean of 20 intervals, all after it left, between 48 and 72 s) | **5,884 s (98 min) after it left**, at height 907 (rolling mean 70.5 s) |

The difficulty curve, in 10-minute bins from the moment it joined ("implied"
is the hashrate the chain shows; "reported" is miner1 + miner2's own
figure):

| Minutes | Blocks | Mean interval (s) | Difficulty at end | x baseline | Implied H/s | Reported H/s |
|---:|---:|---:|---:|---:|---:|---:|
| -10 | 13 | 57.9 | 4,255,789 | 1.03 | 71,771 | 70,200 |
| 0 | 72 | 8.3 | 12,060,826 | 2.92 | 932,481 | |
| 10 | 44 | 13.7 | 21,412,323 | 5.19 | 1,213,663 | |
| 20 | 34 | 17.6 | 31,963,933 | 7.75 | 1,508,076 | |
| 30 | 1 | 324 | 32,441,545 | 7.86 | 100,128 | |
| 40 | 1 | 344 | 30,225,042 | 7.32 | 87,863 | 129,923 |
| 50 | 4 | 263.2 | 22,360,256 | 5.42 | 92,085 | 131,826 |
| 60 | 7 | 90 | 21,368,001 | 5.18 | 241,518 | 131,933 |
| 70 | 2 | 175 | 19,882,040 | 4.82 | 118,061 | 123,908 |
| 80 | 2 | 410 | 17,949,671 | 4.35 | 46,492 | 53,536 |
| 90 | 6 | 110 | 15,284,644 | 3.70 | 146,131 | 174,693 |
| 100 | 9 | 66.7 | 15,520,005 | 3.76 | 230,193 | 200,804 |
| 120 | 14 | 46.3 | 14,266,310 | 3.46 | 298,453 | 202,359 |
| 160 | 12 | 52.4 | 13,810,775 | 3.35 | 260,800 | 202,140 |
| 200 | 7 | 74.1 | 13,203,327 | 3.20 | 181,861 | 188,563 |
| 250 | 14 | 42.1 | 12,735,485 | 3.09 | 299,184 | 200,748 |
| 300 | 12 | 36.9 | 13,320,739 | 3.23 | 348,700 | 199,932 |

What this shows and does not show:

- The difficulty followed the strong miner up at the rate rule A allows
  (about 1.5 % a block at 5 to 10 s intervals) and came down after it left
  in proportion to the long solve times (blocks of 324 s and 344 s each
  lowered it by about 7 %, the factor 3600 / (3540 + s)), never collapsing: no block came seconds after a
  long one at a difficulty far below the hashrate.
- **The baseline hashrate did not stay constant.** The two weak miners'
  own figure rose from about 70 kH/s to about 200 kH/s between 40 and 100
  minutes after the strong miner joined, as the load of the shared host
  fell (the other soak run ended about then). The chain then settled at
  about 3.2 times the old baseline difficulty with 60 s blocks: that is the
  new equilibrium, not an incomplete recovery. "Within 20 % of the
  baseline difficulty" was never reached, and is not meaningful here; the
  return to 60 s blocks is. With a constant hashrate the continuous model
  gives about 3.5 h from 7.75 x to 1.2 x; with the hashrate rising to about
  2.8 times it gives about 2.2 h; the 98 minutes measured are a single
  noisy run under a changing hashrate and are not a measurement of rule A
  alone.
- Driver defect, in the version that ran: inside the phase-2 loop the name
  `base` was reused for the hashrate, so the run's own record of the
  baseline is 107,657.9 (a hashrate in H/s) and its stop condition for the
  recovery never held; the recovery phase therefore ran to its maximum of
  4.5 h. The numbers above are computed from the final chain by
  `tools/devnet/soak/analyze.py` and do not depend on it. The repository's
  `tools/devnet/soak.py` has the corrected name.

### 3.6 Phase 6: continuous transactions: one violation, two defects

The walletd container ran `tools/devnet/soak/txgen.py`: every 60 s, after
the daemon had reached node2's tip, it polled `listsinceblock` with the
exchange simulator's own books (`tools/exchange-sim`, class `Exchange`:
deposits credited at 3 confirmations, reversed when a reorganization lists
them in `removed`), compared the books with `getbalance`, followed its
withdrawals with `gettransaction`, maintained the Q-ID name, and did one
action in turn: a deposit (cust-a pays a deposit address of one of 10
users, 0.30 to 1.20 QBQ), a withdrawal to a new address of cust-b, a
`sendmany` to 2 or 3 new cust-b addresses, a deposit, a withdrawal to the
name `soakpay.q`. Every withdrawal carried a request id. Every tenth cycle
cust-b's history was checked for every withdrawal with 6 confirmations.

| | Count |
|---|---:|
| Cycles | 424 (2 without the daemon at the tip, while its node was down) |
| Deposits sent by cust-a (CLI wallet) | 164 (plus 2 refused by every node: QBQ-SOAK-1) |
| Deposit credits / reversals by the books | 168 / 6 (6 deposits reversed at the heal and credited again once they were mined again) |
| Withdrawals by walletd: to an address / `sendmany` / to the name | 84 / 83 / 83 (250 in all, 250 request ids) |
| Withdrawals with 6 confirmations at the end / missing at cust-b | 244 / 0 |
| Payments to the name: resolved address = the name's target / verified on chain at the target after 6 confirmations | 83 of 83 / 81 (the last 2 had fewer than 6 confirmations at the end) |
| Q-ID name `soakpay`: commit, registration (height 611), renewals | 1, 1, 8; expiry at the end 1,151; never lapsed |
| Books equal to `getbalance` | 417 of 424 cycles; the 7 others are the one episode below |
| Withdrawals not confirmed after 30 min, rejected, abandoned | 0, 0, 0 |
| Signing time of a one-input withdrawal (37,244 bytes) | 1.7 to 2.3 s, up to 7.1 s while the host was loaded |
| Errors of the generator | 5: 2 dust refusals (QBQ-SOAK-1), 2 name renewals refused after the heal (O-4), 1 transient CLI error (O-5) |
| At the end | books 85.44721160 QBQ = `getbalance` 85.44721160; users' credits 85.42 QBQ; walletd stopped with exit status 0 in 0.3 s |

**The violation (the only one of the run).** From 06:36:54 to 06:42:55 UTC,
the first seven cycles after the reconnection, the books and `getbalance`
differed by exactly **1.57335319 QBQ** (for example ledger 7.38994002,
`getbalance` 8.96329321), the same offset in every cycle while both moved
with new withdrawals; from 06:43:52 on they agreed again. Analysis, from the
transactions' own inputs on node2:

- At 06:36:08 the daemon logged "reorganisation: the wallet went back to
  height 637". Nine withdrawals made on side A during the partition,
  w-19 to w-27, were back in the mempool, and each spends an unconfirmed
  output: w-20, w-21, w-26, w-27 spend deposits that the reorganization had
  made unconfirmed (the books reversed them); w-23, w-24, w-25 spend change
  of those; w-19 spends the change of w-18 (whose own input was a confirmed
  coin of the wallet) and w-22 the change of w-19.
- Their amounts are 0.23 + 0.17 + 0.29 + 0.18 + 0.08 + 0.09 + 0.11 + 0.16 +
  0.26 = 1.57 QBQ and their fees 6 x 37,244 + 3 x 37,285 = 335,319 qubit:
  **1.57335319 QBQ exactly**. `getbalance` did not subtract these nine
  withdrawals; the books did.
- For the seven that descend from reversed deposits (1.16260749 QBQ) this is
  a difference of definitions: the daemon, like Bitcoin Core, does not count
  unconfirmed money from others, so neither the deposit nor what was paid
  out of it is in its balance, while the exchange simulator's formula
  (deposits in the chain minus everything withdrawn) subtracts the payouts.
- For w-19 and w-22 (0.41074570 QBQ) it is a defect of the daemon:
  **QBQ-SOAK-2**, section 4.2. It was reproduced deterministically on HEAD.

Once a block held the transactions again (06:43:52) the two agreed, and the
six reversed deposits were credited again at 3 confirmations (06:46:36).

**Exchange simulator** (`tools/exchange-sim/exchange_sim.py`): it starts its
own two nodes, miner and daemon on loopback and has no option to use an
external network, so it cannot run against the soak's nodes. It ran in its
own container (`--network none`) during steady-1: **64 passed, 0 failed** in
221 s (withdrawals with 1, 2 and 5 inputs in 2.73, 13.80 and 12.99 s; a
send whose answer was lost returned its txid in 4.28 s; a restore from the
phrase had everything after 19.1 s). Its ledger checks were also what the
generator above used against the soak network.

### 3.7 Phase 7: a public API node queried continuously: PASS

`apiclient.py normal` on net B sent 4 requests a second to node5
(`--public-api`, API on the network) for the whole run: info, supply,
headers, blocks, transactions, fee, mempool, the name, peers, stats, health.

| | Value |
|---|---|
| Requests | 104,829 |
| 429 (rate limited) / 5xx | **0 / 0** |
| Requests without an answer | 296, all while node5 was killed on purpose (08:43:25 to 08:44:44; DNS of the stopped container); 0 at any other time |
| Answers not of the expected status | 60, all of them the same DNS failures during that kill |
| Latency, per-minute p50 and p95 (medians over the run) | 1 ms and 2 ms; highest per-minute p95 16.8 ms; one request timed out (20 s) during the kill |
| `--public-api` rules (checked every minute: `/v1/node/self` and `POST /v1/mining/template` answer 403 `disabled_in_public_mode`, `/v1/peers` carries no address, `/v1/info` says `public_api: true`) | held in 433 of 433 checks while node5 ran; the 2 others fell in the kill |
| Burst from a second client (1,500 GET `/v1/info`, 8 threads, at 08:27) | 828 x 200, 672 x 429 in 4.6 s (326 requests/s); the same client 15 s later: 20 of 20 answered 200 |

The limit exists and does not touch normal use: the budget of a remote
client for cheap reads (3,000 a minute, burst 600; `apps/qubiqoind/src/guard.rs`)
is far above an explorer's needs.

### 3.8 Phase 8: automatic update: NOT RUN

As specified. The images carry no trust root (section 1).

## 4. Defects

### 4.1 QBQ-SOAK-1. The wallets sign payments and change that every node refuses as dust

- **What**: `crates/qubiqoin-wallet-core/src/send.rs`, `dust_threshold(rate)
  = fee_for(37,156 bytes, rate)`: the wallet accepts a PAY output, and keeps
  change as an output, down to the cost of spending one input at the fee
  rate of the transaction: 37,156 qubit at the minimum rate of 1,000 qubit
  per 1000 bytes. `apps/qubiqoind/src/mempool.rs`, `DUST_THRESHOLD = 3 x
  37,156 x MIN_RELAY_FEE_PER_KB / 1000 = 111,468` qubit: every node refuses
  a transaction with a PAY output below that, whatever its fee rate. So at
  fee rates below 3,000 qubit per 1000 bytes, a payment or a change output
  between `37.156 x rate` and 111,467 qubit makes a signed transaction that
  no node accepts. The node publishes its threshold in `/v1/fee`
  (`"dust_threshold": 111468`); the wallet's planner does not use it.
- **Seen in the soak**: two deposits by the command-line wallet were refused
  with `chain source: rejected: dust: a payment output of 89991 qubit is
  below the dust threshold of 111468 qubit` (08:23:56 and 10:19:39 UTC; the
  payments were 0.30 QBQ or more, so the 89,991 qubit output is the change).
  Once more in a trial run before the soak (98,319 qubit).
- **Reproduced deterministically**, `tools/devnet/soak/repro_dust.py`, one
  node and one miner in a container with no network, fee rate 1,000 qubit
  per 1000 bytes (the node's estimate when the network is quiet, as at
  launch), on the soak's build and again on HEAD `fd6672f3` (output in
  `.local/soak/x/repro-dust.log` and `repro-dust-head.log`):

  ```text
  {"step": "1: pay 50,000 qubit", "exit": 1, "stderr": "qubiqoin-wallet-cli: chain source: rejected: dust: a payment output of 50000 qubit is below the dust threshold of 111468 qubit"}
  {"step": "2: pay 120,000 qubit (control)", "exit": 0, "txid": "03166625668fc786a0ba0edc05cc6a870ed2f7bec76a0fa6428e387012f19625"}
  {"step": "3: pay so that the change is 60,000 qubit", "coin_qubit": 874219248, "payment_qubit": 874122004, "exit": 1, "stderr": "qubiqoin-wallet-cli: chain source: rejected: dust: a payment output of 60000 qubit is below the dust threshold of 111468 qubit"}
  ```

- **Who is affected**: `qubiqoin-wallet-cli` (seen), `qubiqoin-walletd`
  (same planner; a withdrawal whose change falls in the gap answers `-26`
  and, with the same coins, does so again on every retry), the desktop
  wallet (`apps/qubiqoin-wallet/src/spend.rs` line 488 uses the same
  `dust_threshold`; not run here).
- **Severity, as observed**: no consensus effect, nothing lost: the
  transaction is refused before it is anywhere, and the wallet's coins stay
  spendable. A   payment fails with a message a user cannot act on, about one
  payment in 80 in this traffic (2 of 166 deposit attempts, amounts at
  random in steps of 0.01 QBQ). This test did not change the source.
- **After the run**: commit `3354ae52` ("Wallets: no payment or change below
  the nodes' relay dust threshold (QBQ-SOAK-1)") appeared on HEAD. On a
  build of HEAD `42e69edc` the reproduction gives: step 1 refused by the
  wallet before signing, `invalid: output 0 is dust: 50000 qubit is less
  than 111468 qubit, the smallest payment the nodes relay at this fee
  rate`; step 2 accepted; step 3 accepted (no 60,000 qubit output), txid
  `766647ebddda8638126c0d578a92cf86107a3abbce258ffe398e5ad0b09fbfdf`
  (`.local/soak/x/repro-dust-head4.log`). **Not reproduced any more.**

### 4.2 QBQ-SOAK-2. walletd counts change that its own unconfirmed transaction already spends

- **What**: `apps/qubiqoin-walletd/src/engine.rs`, `pending_own_outputs()`
  adds the outputs of every unconfirmed own transaction whose inputs are
  all confirmed coins of the wallet, without checking whether another
  unconfirmed own transaction spends those outputs. `coins()` excludes
  confirmed coins spent by pending transactions (`spent_by_pending`);
  nothing does the same for pending outputs. `balances()` (used by
  `getbalance` with minconf 0 and by `getbalances.mine.trusted`) and
  `listunspent 0` (`rpc.rs` line 621) take these outputs as they are. When
  a transaction T spends the change of an unconfirmed own transaction S,
  the balance counts S's change in full and T not at all: it is too high by
  T's amount plus T's fee, and `listunspent 0` lists S's change as unspent.
- **When it happens**: the daemon spends only confirmed coins, so it does not
  build such chains itself; a reorganization that sends a chain of its
  confirmed transactions back to the mempool does. In the soak, after an
  11-block reorganization: 0.41074570 QBQ for six minutes (section 3.6).
- **Reproduced deterministically on HEAD `fd6672f3`**,
  `tools/devnet/soak/repro_pending_balance.py` (two nodes in a container
  with no network; output in `.local/soak/x/repro-pending-balance-head.log`):
  the hot wallet holds one coin of 5 QBQ; on node A the daemon sends S
  (1 QBQ) and, after S is in a block, T (1 QBQ), which spends S's change;
  node B mines a heavier chain without them; A rejoins and reorganizes.

  ```text
  {"step": "on A: S and T confirmed", "t_spends_s_output": true, "fee_s": 37244, "fee_t": 37244, "getbalance": "2.99925512", "expected": "2.99925512"}
  {"step": "after the reorganization", "s_confirmations": 0, "s_broadcast": "accepted", "t_confirmations": 0, "t_broadcast": "accepted", "node_has_s": "mempool", "node_has_t": "mempool", "getbalance": "3.99962756", "trusted": "3.99962756", "expected": "2.99925512", "over_reported": "1.00037244", "t_amount_plus_fee": "1.00037244", "listunspent0": [["dab6ada9ff173fd1", 1, "3.99962756", 0]]}
  {"step": "after one more block", "getbalance": "2.99925512", "expected": "2.99925512"}
  ```

- **Severity, as observed**: no consensus effect, no coin spent twice was
  seen (the node had T in its pool; whether the daemon would offer S's
  change to a new send while T is pending was not tested). An exchange that
  reconciles with `getbalance` or `listunspent 0` after a reorganization
  sees money that is already paid out, until the next block. This test did
  not change the source.
- **After the run**: commit `ec344911` ("walletd: the balance follows chains
  of its own unconfirmed transactions (QBQ-SOAK-2)") appeared on HEAD. On a
  build of HEAD `42e69edc` the same reproduction gives, after the
  reorganization, `getbalance` and `trusted` 2.99925512 = expected,
  over-reported 0.00000000, and `listunspent 0` lists only T's change
  (`591ce54af7da018a`, vout 1, 2.99925512)
  (`.local/soak/x/repro-pending-balance-head4.log`). **Not reproduced any
  more.**

## 5. Invariant violations

| # | When (UTC) | Phase | Rule | Duration | Cause |
|---:|---|---|---|---|---|
| 1 | 06:36:54 to 06:42:55 | partition (after the heal) | the exchange's books equal walletd `getbalance` | 7 cycles (6 min) | 1.16260749 QBQ: difference of definitions (unconfirmed deposits after a reorganization); 0.41074570 QBQ: QBQ-SOAK-2 |

No other rule was broken at any time: supply invariant (2,618 readings),
`local_bans` (2,181 readings, all 0; no `locally banned peer` line in any
log), agreement (457 checks; 1 single-sample difference 20 s after the
heal, inside the heal's grace), total work of equal tips (453 checks, all
equal), node containers running, APIs answering, no panic, every SIGKILL and
resync back cleanly, payments to the name at the name's target, no confirmed
withdrawal missing, no 429 or 5xx, `--public-api` rules.

At the end (12:39 to 12:49 UTC): miners stopped (exit 143 behind their
init process); all six on height 1,081 within 0.2 s, total work
6,086,055,755 on each; supply on each: issued 540,500,000,000 = pool
4,766,428,674 + unpaid 1,461,901,083 + utxo 534,271,670,243, and 5 QBQ x
1,081; `local_bans` 0; at most 2 `advertising` lines in any process
lifetime (node3), 1 elsewhere; `docker stop` of every node: exit status 0 in
0.4 to 0.8 s; `peers.dat` on every volume.

## 6. WARN and ERROR lines

**None.** Over the 7 h 18 min no node (6, at the default `info` level),
neither the wallet daemon nor the API client wrote a line at WARN or ERROR
level; the driver's classifier counted 0 for every container. The node logs
hold only INFO lines: start-up, `chain loaded`, `new tip` with
`reorg_depth`, `reorganized chain depth=N` (the 63 of the first 47 seconds
and the 4 of the heal), mined blocks, address advertising, and "a new chain
database was created" (at the start and at the two resyncs). The miners'
JSON `error` events are their reports while their node was killed on
purpose ("the node cannot be reached ... Connection refused") and are not
log levels.

## 7. Memory and disk

Container memory as `docker stats` reports it, MiB, mean / maximum per hour
of the run (hour 0 starts at 05:31 UTC; restarts reset a node's figure):

| Hour | node1 | node2 | node3 | node4 | node5 | node6 | walletd container | Data directory (MiB) | Height |
|---:|---|---|---|---|---|---|---|---:|---:|
| 0 | 25 / 31 | 23 / 26 | 23 / 26 | 30 / 33 | 22 / 24 | 27 / 30 | 23 / 28 | 16.6 | 646 |
| 1 | 47 / 76 | 34 / 44 | 31 / 36 | 37 / 45 | 32 / 40 | 39 / 46 | 33 / 117 | 32.6 | 702 |
| 2 | 49 / 61 | 49 / 53 | 42 / 46 | 48 / 51 | 42 / 46 | 53 / 65 | 77 / 319 | 32.6 | 864 |
| 3 | 63 / 64 | 52 / 55 | 51 / 57 | 54 / 61 | 41 / 47 | 64 / 69 | 71 / 328 | 32.6 | 893 |
| 4 | 66 / 67 | 59 / 61 | 52 / 54 | 63 / 66 | 61 / 68 | 68 / 70 | 78 / 79 | 64.8 | 949 |
| 5 | 67 / 71 | 80 / 98 | 54 / 55 | 53 / 60 | 65 / 67 | 67 / 67 | 85 / 268 | 64.8 | 1,006 |
| 6 | 68 / 69 | 102 / 104 | 57 / 60 | 62 / 66 | 68 / 70 | 67 / 68 | 106 / 348 | 64.8 | 1,062 |
| 7 | 69 / 70 | 105 / 106 | 61 / 61 | 66 / 66 | 71 / 71 | 68 / 68 | 89 / 115 | 64.8 | 1,081 |

- Five nodes level off at 60 to 71 MiB (growth in the last three hours 0 to
  4 MiB an hour). **node2**, which serves the wallet daemon (a poll a second)
  and about five command-line wallet runs a minute, rose from 59 to 105 MiB
  between hours 4 and 7 (its last restart was at 08:50), 3 MiB in the last
  hour. Bounded so far, but 1.5 times the others: observation O-6. Limit
  1 GiB; no out-of-memory event.
- The walletd container's peaks (up to 348 MiB) coincide with the
  command-line wallet runs that sign; between them the container (daemon
  plus generator) used 70 to 106 MiB on average per hour.
- The data directory is the same on every node: 16.6 MiB at height 646, 32.6
  MiB, then 64.8 MiB from height about 940 on: the chain database file grows
  in steps that double. 66.3 MiB at height 1,081, about 61 KB a block on
  average with 418 transactions of about 37 KB each (post-quantum
  signatures) in 231 of the blocks.

## 8. Observations (not defects)

- **O-1. Devnet's first minute** reorganizes up to 11 blocks deep while
  blocks come several a second (section 3.0). Not relevant to mainnet's
  initial difficulty.
- **O-2. A resync paused 8.5 s** at height 565 (node3, 09:22), then went on.
  Height 565 lies in the ramp's fast blocks. Not repeated in the other
  resync.
- **O-3. Healing a partition with the miners running took about 32 s**,
  mostly the wait until the bridge nodes dialled the other side again
  (2.5 s with the miners stopped, section 13).
- **O-4. A name renewal after the heal was refused twice** by the node with
  `replacement_fee_rate: a replacement must pay a higher fee rate than the
  transaction it replaces`: the renewal of 06:30:44, made on side A, was
  back in the mempool, its effect on the name's expiry was undone, and the
  command-line wallet built a second renewal of the same name. The first one
  was mined again; the name never lapsed.
- **O-5. One transient command-line wallet error**: at 11:24:57 cust-b's
  `history` ended with `chain source: unavailable: no source served a
  verifiable block`. No block, reorganization or restart happened then; the
  next check passed. Once in about 2,000 wallet runs; not explained.
- **O-6. node2's memory**, section 7.
- **O-7. Hashrate on a shared host.** A miner's hashrate per CPU share
  varied about fourfold with the host's load (miner1 at 0.1 CPU: 11.7 to
  61 kH/s). Block intervals and the phase-2 multiple were affected; section
  3.5 shows the chain's own figures.
- **O-8. Two soak runs on one host.** Another agent ran a soak of its own on
  the same Docker host with the same container names (`qbq-soak-node1` ...)
  and the same `.local/soak` directory. At 04:40 UTC a trial of this test's
  driver removed every `qbq-soak-*` container, including that run's nodes;
  its dry run's failures at "soak check 4" ("no answer from node1 ...
  node6") were caused by that, not by the node (note in
  `.local/soak/NOTE-two-soak-runs.txt`). From 04:52 on this test used only
  `qbq-soak-x-*` names and `.local/soak/x/`; the other run moved to
  `qbq-soakte-*`. That run's report is `docs/evidence/devnet-soak-2026-12-05.md`,
  and it modified `tools/devnet/docker_net.py` in the working tree (not
  used by the HEAD checks of section 13, which ran HEAD's own copy).
- **O-9. `qbq-l600-*`**: no container, network or volume of that name
  existed when this test started. The exited container `qbq-drv-l600` (the
  driver of that run, image `qbq-driver:1`) does not match the name and was
  left alone; its log was copied to `.local/soak/old-l600/`.

## 9. Driver and method

- `tools/devnet/soak.py` (driver, standard library; reuses `docker_net.py`'s
  helpers), `tools/devnet/soak/txgen.py` (transactions, reuses the exchange
  simulator's `Exchange` and `Walletd`), `tools/devnet/soak/apiclient.py`
  (public API client and burst), `tools/devnet/soak/analyze.py` (numbers of
  this report), `tools/devnet/soak/Dockerfile` (tools image),
  `tools/devnet/soak/repro_dust.py` and `repro_pending_balance.py`
  (sections 4.1, 4.2), `tools/devnet/soak/compose.devnet-1cpu.yml`
  (section 13).
- Three compressed trial runs (scale 0.05) before the soak found and fixed
  driver bugs (a false "different total work" alarm when one header read
  failed, the deliberately stopped miners counted as failures, a JSON key
  named `self`); their output is in `.local/soak/x/trials/`.
- The phase-2 strong miner's quota was adjusted from the miners' own
  reports, which were noisy on this host (O-7); the chain's implied
  multiple (15.2) is the one to read.

## 10. What was not covered

- A real network: several machines, latency, loss, NAT, DNS seeds, IPv6.
  Docker bridges deliver in well under a millisecond.
- Mainnet parameters: the STANDARD proof-of-work, mainnet's initial
  difficulty, reward maturity of 100 blocks, the 360-block payout interval,
  the Q-ID periods. Devnet's are far shorter.
- More than 7 hours; a partition longer than 20 minutes or with more than
  two sides; nodes of different versions. (A partition in which the side
  with the wallet daemon was the heavier one happened only in the 125 s
  partition of the compressed run on HEAD, section 13.)
- The automatic update (no trust root in the build; excluded by the task).
- The WebSocket event stream (`/v1/ws`), the network map, `--relay`,
  `--portmap`, `--reach`, a reverse proxy in front of the public API.
- A SIGKILL known to land inside a database write; power loss; a full disk;
  clock skew between nodes.
- The desktop wallet; GPU mining.
- The 7-hour soak itself on HEAD `fd6672f3`: it ran on the 05:21 snapshot
  of `db0f01fa`. HEAD got the short checks of section 13.

## 11. Raw material

On the test host, in directories git ignores: `.local/soak/x/` (this run:
`samples.jsonl` one line a minute, `events.jsonl`, `violations.jsonl`,
`violations/` with API snapshots and log tails, `logs/` every container's
log, `chain.jsonl` the final main chain, `summary.json`, `analysis.json`,
`driver.log`, `txgen_errors.jsonl`, the reproductions' output, `build/`,
`build3/` and `build4/` the git state and build logs of the three
snapshots, `head-checks/` section 13, `trials/` the trial runs). `.local/soak/old-l600/`: the old driver's log.

## 12. Assessment

From what was observed, the node (`qubiqoind`) did everything this test
asks of it, on the soak's build for 7 h 18 min and on HEAD in the short
checks: consensus state identical on every node at every check, the supply
invariant never broken, a partition healed onto the heavier chain without
a ban, every SIGKILL and every wipe recovered without a repair, difficulty
rule A followed a hashrate that rose about fifteenfold and fell again
without collapsing, the public API was never rate limited in normal use,
and no WARN or ERROR line in 7 hours. No finding points at the node.

The one invariant violation (the task's rule: any violation blocks launch)
is a wallet-side reporting fault, QBQ-SOAK-2, plus a difference of
definitions between the exchange simulator's books and a trusted balance;
it lasted until the next block and moved no coin. QBQ-SOAK-1 makes about
one payment in 80 fail at the minimum fee rate, which is the rate at
launch; a payer can avoid it with a fee rate of at least 0.00003 QBQ per
1000 bytes, at which the wallet's threshold is at least the node's. Neither
is a consensus or custody fault. Both have commits on HEAD `42e69edc` that
make the reproductions pass; those wallet changes went through the short
checks only (section 13), not through a soak.

## 13. HEAD moved during the run: the short checks on HEAD

HEAD moved from `db0f01fa` to `fd6672f3` ("Launch: a Bitcoin source that
times out is left out, not a failure"), nine commits, among them changes to
the node (`early.rs`: blocks dated ahead of the clock are kept until due;
`node.rs`, `headersync.rs`, `api.rs`), to walletd (`engine.rs`,
`ledger.rs`, `send.rs`, `server.rs`: request ids bound to one outcome on
disk) and to the update path. A new snapshot of the tree was taken at
09:58:35 UTC (uncommitted then: `tools/devnet/docker_net.py` modified by
the other agent, its report, and this test's files) and built:
`qbq-soak-node:3` `sha256:e249120f48b71c664ec4085ac923ab5d293a493b6cc1c67936e30a4c2db42d1e`,
`qbq-soak-tools:3` `sha256:cc4585abc4123dac78ce1ae0a99c5ab988ccedfbd5c0014f8264b327b791f8d2`;
`qubiqoind` `6487e674fed6c89e9a51624204e340505674fd6ac7e5b4222e9fdbc9d525f5b6`,
`qubiqoin-walletd` `16131acfd0aa342eda2d395a0a05f02aa5a78adbb75aa3116228cca4fcd12e48`,
`qubiqoin-wallet-cli` `f0cca6356eba1ee91601269936d1f994a7db7f6bd7a549cced6cd4cd89ec8391`,
`qubiqoin-miner` unchanged.

| Check on HEAD `fd6672f3` | Result |
|---|---|
| `tools/devnet/docker_net.py` normal run, HEAD's own copy of the script, with `tools/devnet/soak/compose.devnet-1cpu.yml` (one CPU per node instead of two, to stay within 8 CPUs; `--threads-b 2 --threads-after 2`) | **PASS: 47 passed, 0 failed** in 153 s. Fork at 52, side A +37, side B +29; all four on the heavier tip within 2.5 s of the reconnection, reorganization depth 52 logged 0.14 and 0.38 s after Docker's connect; 3 hard kills and 5 start-up kills of node2 survived; a fifth node synced 352 blocks in 2.9 s from one address and found 4 peers; no ban; at most 1 `advertising` line per lifetime; every `docker stop` exit 0 |
| Exchange simulator (own devnet, no network) | **PASS: 67 passed, 0 failed** in 118 s |
| QBQ-SOAK-1 reproduction | **still present** (section 4.1) |
| QBQ-SOAK-2 reproduction | **still present** (section 4.2) |
| Compressed soak (`soak.py --scale 0.1 --sample 30`, every phase, 13:37:44 to 14:25:55 UTC, 2,891 s, output in `.local/soak/x/head-checks/soak-short/`) | **PASS on every node invariant**: 96 samples; supply invariant 572 of 572; `local_bans` 0 in 477 of 477; agreement 100 of 100 checks; partition of 125 s, fork at 590, this time node1-node4's side (with the wallet daemon) was the heavier one (274,576,856 against 270,381,858) and node5 and node6 followed it; 10 kills (one during start-up) back in 0.36 to 2.05 s with no error line; resyncs of 611 and 668 blocks at 104.6 and 92.8 blocks/s; strong miner 3 min (difficulty 4.50 M to 11.48 M); public API 11,374 requests, 0 x 429, 0 x 5xx (60 without answer, all during node5's kill); burst 790 x 200, 710 x 429, then 20 of 20; transactions: 35 deposits, 50 withdrawals (17 / 17 / 16), 46 with 6 confirmations, 0 missing, books equal to `getbalance` in every cycle; no WARN or ERROR line; all six on one tip at the end, `docker stop` exit 0 everywhere. **One recorded violation, a driver race, not the node**: at 13:47:30 a sample had read node3's state (exited, 137) while the kill phase had it down on purpose and judged it after the phase had marked it back; the next sample cleared it. `tools/devnet/soak.py` now looks at the container again before it reports |

### 13.1 HEAD moved again: `42e69edc`

While this report was being written, HEAD moved to
`42e69edc787685dd5936164fa35974a8f643cab6a6661dd10095d3ddaf2eabe6`
("Launch: Microsoft Defender scans every Windows file before signing; home
paths as USERPROFILE"), with `3354ae52` (QBQ-SOAK-1:
`crates/qubiqoin-wallet-core/src/send.rs`, `apps/qubiqoin-wallet/src/spend.rs`
and tests) and `ec344911` (QBQ-SOAK-2: `apps/qubiqoin-walletd/src/engine.rs`
and a test) before it. These fixes were not made by this test. A snapshot
of the tree was taken at 14:30:14 UTC (uncommitted:
`tools/devnet/docker_net.py` of the other agent, the two soak reports, this
test's files) and built as `qbq-soak-node:4`
(`sha256:0c606b7220a9335818578d2a660085a7c851d96623a6079e7f3c46e38815b389`)
and `qbq-soak-tools:4`
(`sha256:22187f5b4f95c613c49819562268ac1ca7298e32fc8f264e059e87ef1545cbd9`).
`qubiqoind` is byte-identical to the `fd6672f3` build
(`6487e674fed6c89e9a51624204e340505674fd6ac7e5b4222e9fdbc9d525f5b6`);
`qubiqoin-walletd` `e827c28eeb003f99ebc68faac8dfa80829bdf97580b5c14154f5b92c68ea5d0a`,
`qubiqoin-wallet-cli` `f642bc3e88c2af721837d9b5c31edf6e1e2251048284f055489aa10dc8465971`.
Images named `qbq-soak-node:fix` and `qbq-soak-builder:fix`, built by
someone else at 14:28 UTC, were not used and not touched.

| Check on HEAD `42e69edc` | Result |
|---|---|
| `docker_net.py` normal run, as above | **PASS: 47 passed, 0 failed** in 92 s; all four on the heavier tip within 2.8 s; a fifth node synced 267 blocks in 2.6 s |
| Exchange simulator | **PASS: 67 passed, 0 failed** in 127 s |
| QBQ-SOAK-1 reproduction | **passes**: the wallet refuses the 50,000 qubit payment before signing; the payment that left 60,000 qubit of change is accepted (section 4.1) |
| QBQ-SOAK-2 reproduction | **passes**: `getbalance` 2.99925512 = expected after the reorganization (section 4.2) |
| Soak of these wallet changes | NOT RUN |
