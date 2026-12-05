# Devnet soak, release dress rehearsal and final checks, 2026-12-05

Test engineer's record of the last devnet tests before the mainnet launch
decision. Everything was built from commit
`24712db8bd7575b46643dcc76b71508c6cf8c6c162f28ad6d8dfd8e97efad46e`
("Launch: manifest format 3 on the website, release keys in the Linux build,
public API seed, api and updates origins", 2026-12-05 07:22:57 +0400), never
from the working tree, which held another engineer's uncommitted test edits.
No production key, no secrets folder, no SSH and no real server were used on
purpose; one unintended request to the real update sources is recorded in
section 3.6. Only TEST keys, temporary folders, loopback ports 42900 to 42999
and Docker resources named `qbq-soakte-*` / `qbq-soak-dry-*` were used.

## Summary

| Item | Result |
|---|---|
| Long soak, 6 nodes + 3 CPU miners, 7.5 CPUs | **114 passed, 0 failed in 15,317 s (4 h 15 min)**: a 1,201 s long partition meeting rule A's 16x condition (ratio 5,196) healed in 22.2 s; 25 checks at 10-minute intervals, every one with all 6 nodes on one tip, the supply invariant on all 6, no ban, no ERROR or panic line; 23 chaos events (8 SIGKILL, 6 docker stop, 4 partitions of 2 or 3 nodes, 4 miner restarts, 1 binary restart), plus the long partition; clean stop of all 6 at the end |
| Memory and disk | Nodes 24 to 52 MiB (limit 1 GiB), miners 10 to 12 MiB; per-node drift of 4 to 10 MiB over 4 h; disk 15 to 22 KB per block, linear with the chain |
| Dress rehearsal (a) builds 1.0.0 | PASS (Windows programs, installer, .deb and .tar.gz; TEST keys embedded) |
| (b) format-3 manifest, TEST signature | PASS |
| (c) loopback mirror | PASS for serving and verifying files; the running programs cannot use it (no source override exists: gap G-1) |
| (d) silent install into a temporary folder | PASS |
| (e) 1.0.1 detected, downloaded, installed, restarted, data intact | Detection and download by the running programs NOT POSSIBLE (G-1); updater logic PASS in its test suites; manual install of 1.0.1 at a safe moment PASS (same tip, wallet balance unchanged, node kept syncing). **Microsoft Defender then quarantined the 1.0.1 node as `Trojan:Win32/Bearfoos.A!ml` and killed both running 1.0.1 nodes (defect D-1)** |
| (f) negative cases | Other key, tampered file, huge body: refused on the live mirror by the release tool. Expired and older sequence: refused by the updater (test suites); the release tool only warns (expired) or cannot tell (rollback), by design |
| (g) mandatory release sooner | PASS in the wallet's rule and test (20 s quiet time against 120 s); not shown on a live program (G-1) |
| Exchange simulator | **64 passed, 0 failed in 341 s** |
| Smoke | **20 passed, 0 failed** (91 s) |

## 1. Environment

| Item | Value |
|---|---|
| Host | Windows 11 Pro build 26300, 32 logical CPUs, RTX 4090 (not used: all mining was CPU) |
| Docker | Docker Desktop, client and server 28.3.2; the Docker VM has 32 CPUs and 31.2 GiB |
| Rust | rustc 1.98.0 (88d9e12ae 2026-08-18), cargo 1.98.0 |
| Python | 3.13.5 |
| Source for Windows builds | `git worktree add .local\soak-wt HEAD` (detached at `24712db8`); target directories under `.local\` (`soak-target`, `soak-target-rel`, `soak-target-rel101`, `soak-target-tt`), `-j 6` |
| Source for Docker builds | `git -c core.autocrlf=false -c core.eol=lf archive 24712db8` into `.local\soak\src` (SHA-256 of the tar `5d7d5a9d05fc90919a21f424c0a6afc2c3a3d4b5cfbac5bb406466ffb7b09c25`), as runbook C.1 prescribes; see 2.1 |
| Soak image | `qubiqoin:soak-24712db8`, `sha256:58bbfefda0f3a0e68be2bf7e3fbaa3fcc8b46df107df91309755d4293bc60e5d`, label revision `24712db8…`, built in 131 s (`CARGO_BUILD_JOBS=8`); no `release-keys/`, so its node never checks for updates |
| Other activity on the machine | Another engineer's soak (`tools\devnet\soak.py`, uncommitted, containers `qbq-soak-node1..6`, `qbq-soak-walletd`, `qbq-soak-apiclient`) and a launch rehearsal (`qbq-launch-seed`, `qbq-launch-outside`) ran at the same time. They were not touched |

## 2. Long soak (item 1)

### 2.1 Build

`docker build` from the worktree failed at the toolchain check:
`rust-toolchain.toml pins 1.98.0` followed by a mismatch, because the
worktree was checked out with CRLF line endings (`.gitattributes`: `* text=auto`)
and `sed` read `1.98.0\r`. This is the situation runbook C.1 already guards
against ("the Linux build stops on CRLF"); the image was built from an LF
`git archive` export of the same commit instead. Not a code defect.

### 2.2 The soak mode added to `tools\devnet\docker_net.py`

The tool had no timed soak, so a mode was added (only this file was
changed; final SHA-256 `04fee70a8be962f8fd55c5702491e13f2638682138f90670391b272a0c6556b9`,
the file the run used; copied unchanged to `tools\devnet\docker_net.py` of
the repository). `--soak` runs:

- 6 nodes (`--soak-nodes`) on an internal network, each `--cpus 0.75
  --memory 1g`, read-only root, no capabilities, `--no-new-privileges`; node1
  has no `--peer`, node *i* names node1 and node *i-1*;
- 3 CPU miners, 1 thread and `--cpus 1` each, in the network namespaces of
  node1, node3 and node5. CPU limit total: 6 x 0.75 + 3 x 1 = 7.5 CPUs;
- a warm-up of 20 blocks by a miner on 0.1 CPU, then the **long partition**:
  node5 and node6 (with node5's miner) are cut off while difficulty is low,
  for at least 20 minutes and until (a) the island has at least
  `--light-blocks` (170) blocks of its own, (b) the island's tip is more than
  16 times as difficult as the heavier chain's first block after the fork
  (rule A's condition: a side-branch block is kept only with at least 1/16 of
  the tip's difficulty, `SIDE_BRANCH_MIN_DIFFICULTY_DIVISOR`; the tool
  computes the ratio from `/v1/header`), and (c) the main side has more work;
  then the network heals with all miners running and every node must be on
  the heavier chain within 600 s;
- then every 600 s a **check**: all 6 nodes on one tip (up to 180 s to show
  it), the supply invariant `issued == pool + unpaid_credits + utxo_total ==
  5 QBQ x height` on every node, `local_bans` 0 on every node and no `locally
  banned peer` log line, no log line with `ERROR` or `panicked` since the
  previous check; `docker stats` memory of every container and `du -sk` of
  every node's data folder are written to `timeseries.jsonl`;
- after each check one **chaos** event, drawn with a seeded RNG
  (`--chaos-seed 20261205`): SIGKILL of a random node (down 30 to 120 s),
  `docker stop` of a random node (exit status must be 0), a partition of 1
  to 3 random nodes for 120 to 300 s, or a restart of a random miner; a miner
  is restarted whenever its node was. Once, at half time, the **binary
  restart**: node2 is stopped, its container removed and a new one created
  from a second tag of the image (`qubiqoin:soak-24712db8-restart`) on the
  same volume. (Same commit, so the same bytes: this tests replacing the
  program under a live data folder, not a version change. The version change
  is section 3.)
- at the end: a last check, every node stopped with `docker stop` (exit 0
  required), a log summary per container (WARN/ERROR/panic/reorganization
  lines and the last 100 lines), and removal of exactly the resources it
  created, by name.

Command (started 2026-12-05 04:50:14 UTC as a detached process):

```text
python -B -u tools\devnet\docker_net.py --soak --image qubiqoin:soak-24712db8 --name-prefix qbq-soakte --soak-hours 4.25 --work ..\soak\run
```

**Why the prefix `qbq-soakte`.** A 21-minute dry run of the mode with the
prefix `qbq-soak-dry` (26 checks passed, 4 failed) lost all its containers
between 994 s and 1260 s: the other engineer's `tools\devnet\soak.py` started at
08:40:37 local time and its `cleanup()` removes every container and volume whose
name starts with `qbq-soak-` (`docker ps -a --filter name=^qbq-soak-`), not
only its own. The four failures of the dry run are exactly that (no answer
from any node, nothing to stop). The real run therefore uses `qbq-soakte`,
which starts with `qbq-soak` but not with `qbq-soak-`. See defect D-2.

### 2.3 Result: 114 passed, 0 failed in 15,317 s

Start 04:50:14 UTC, end 09:05:32 UTC. Work folder `.local\soak\run`
(`timeseries.jsonl` 25 rows, `result.json`, `logs\*.summary.log`, together
233 KB); console output `.local\soak\run.log`.

Start and long partition:

```text
[PASS]     5.7s 6 nodes answer on devnet with one genesis: version qubiqoind/0.1.0, genesis 3f34fdb367b81939
[note]     5.7s CPU limits: 6 nodes x 0.75 + 3 miners x 1 = 7.5 CPUs
[PASS]    16.7s warm-up: 20 blocks at low difficulty: node1 at 20
[PASS]    17.4s all nodes agree before the long partition: node1@20, node2@20, node3@20, node4@20, node5@20, node6@20 tip d5bcd350607bcef8
[note]    18.8s chaos: long partition: nodes [5, 6] cut off at height 20
[PASS]  1218.4s rule A condition: the island's tip is more than 16 times as difficult as the heavier chain's first block after the fork: fork at 20; island tip 544 difficulty 1480853; heavier chain's block 21 difficulty 285; ratio 5196.0; island +524 blocks
[PASS]  1218.4s the main side has more work than the island: main 569 work 158627160; island 544 work 102760296; partitioned 1201 s
[note]  1220.1s chaos: long partition healed after 1201 s
[PASS]  1242.4s after the long partition all 6 nodes agree within 600 s, on the heavier chain: node1@573, node2@573, node3@573, node4@573, node5@573, node6@573 tip feee0966c0645206; 22.2 s after the heal; island's old tip bab6d4138004f4e6 at 544 is now 21106a0d01009205
[PASS]  1242.5s supply invariant on node1 after the long partition: height 573: issued 286500000000 = pool 3654327767 + unpaid 2000185603 + utxo 280845486630
          (the same line, the same numbers, for node2 to node6)
```

node5 logged `reorganized chain depth=528` at the heal (05:10:52 UTC).

Chaos events (seconds since start):

```text
 1361.3 node4: SIGKILL, down 109 s          8525.3 node6: SIGKILL, down 71 s
 1931.6 node6: SIGKILL, down 80 s           9100.2 miner on node5 restarted (exit 143)
 2507.0 node5: docker stop (exit 0), 53 s   9871.4 partition of nodes [1, 2, 5] for 210 s
 3164.6 node5: SIGKILL, down 113 s         10309.2 node1: docker stop (exit 0), 55 s
 3861.7 partition of nodes [2, 5], 126 s   10893.6 node5: SIGKILL, down 42 s
 4339.6 node4: docker stop (exit 0), 83 s  11483.7 miner on node5 restarted (exit 143)
 4925.9 node2: docker stop (exit 0), 73 s  12158.6 node4: SIGKILL, down 108 s
 5517.4 node2: SIGKILL, down 65 s          12806.9 partition of nodes [2, 4, 6] for 154 s
 6345.2 partition of nodes [5, 6], 292 s   13272.1 miner on node3 restarted (exit 143)
 6742.6 node1: docker stop (exit 0), 91 s  13962.1 node6: SIGKILL, down 111 s
 7356.4 node5: docker stop (exit 0), 102 s 14483.2 miner on node1 restarted (exit 143)
 7866.6 binary restart of node2: stopped with exit 0 in 1.9 s, container recreated from
        qubiqoin:soak-24712db8-restart on the same volume, API back after 2.0 s   [PASS]
```

Every node's API answered within 1.1 s of `docker start`; every `docker
stop` ended with exit status 0 in at most 0.6 s.

The 10-minute checks (`.local\soak\summarize.py run\timeseries.jsonl`;
"Bans" is the sum of `local_bans` over the nodes plus `locally banned peer`
log lines; "Agree" is how long it took until all six showed one tip;
memory from `docker stats`, disk from `du -sk /var/lib/qubiqoin`):

| Check | Time (s) | UTC | Height | Agree (s) | Invariant on all 6 | Bans | ERROR/panic lines | WARN lines | Node memory MiB (min-max) | Miner memory MiB (max) | Disk KiB (min-max) | Check took (s) |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | 1251 | 05:11:06 | 575 | 0.2 | True | 0 | 0 | 0 | 25.9-50.9 | 11.2 | 12588-21916 | 8.0 |
| 2 | 1850 | 05:21:05 | 652 | 0.2 | True | 0 | 0 | 0 | 24.9-51.6 | 11.6 | 14404-22236 | 7.1 |
| 3 | 2452 | 05:31:06 | 678 | 0.5 | True | 0 | 0 | 0 | 23.6-51.0 | 11.6 | 14768-23388 | 8.7 |
| 4 | 3050 | 05:41:04 | 720 | 0.2 | True | 0 | 0 | 0 | 24.9-40.3 | 11.6 | 15716-23740 | 6.7 |
| 5 | 3730 | 05:52:24 | 738 | 9.7 | True | 0 | 0 | 0 | 24.9-40.7 | 11.2 | 16232-23932 | 86.5 |
| 6 | 4255 | 06:01:09 | 764 | 0.2 | True | 0 | 0 | 0 | 26.2-42.2 | 11.3 | 16440-24108 | 11.5 |
| 7 | 4850 | 06:11:04 | 786 | 0.3 | True | 0 | 0 | 0 | 24.2-43.2 | 11.6 | 17180-24220 | 6.5 |
| 8 | 5451 | 06:21:06 | 803 | 0.5 | True | 0 | 0 | 0 | 24.0-43.6 | 11.2 | 18300-24220 | 8.1 |
| 9 | 6050 | 06:31:05 | 825 | 0.2 | True | 0 | 0 | 0 | 27.4-43.9 | 11.1 | 18652-24300 | 7.1 |
| 10 | 6650 | 06:41:04 | 835 | 0.2 | True | 0 | 0 | 0 | 27.5-44.6 | 11.2 | 19000-24732 | 6.5 |
| 11 | 7250 | 06:51:04 | 854 | 0.2 | True | 0 | 0 | 0 | 27.5-45.3 | 11.1 | 19068-24860 | 6.6 |
| 12 | 7859 | 07:01:13 | 862 | 0.6 | True | 0 | 0 | 0 | 27.2-45.0 | 11.1 | 19068-25948 | 15.4 |
| 13 | 8451 | 07:11:06 | 876 | 0.2 | True | 0 | 0 | 0 | 28.9-45.9 | 11.1 | 19068-26140 | 8.0 |
| 14 | 9051 | 07:21:06 | 892 | 0.2 | True | 0 | 0 | 0 | 30.1-40.9 | 11.4 | 19068-26268 | 8.0 |
| 15 | 9656 | 07:31:10 | 903 | 0.8 | True | 0 | 0 | 0 | 29.9-40.0 | 11.1 | 19068-26268 | 12.3 |
| 16 | 10251 | 07:41:05 | 914 | 0.3 | True | 0 | 0 | 0 | 31.2-40.9 | 11.1 | 19316-26268 | 7.7 |
| 17 | 10850 | 07:51:04 | 925 | 0.2 | True | 0 | 0 | 0 | 25.2-42.3 | 11.8 | 19548-26312 | 6.3 |
| 18 | 11450 | 08:01:04 | 933 | 0.2 | True | 0 | 0 | 0 | 29.1-43.3 | 11.3 | 19956-27776 | 6.6 |
| 19 | 12050 | 08:11:04 | 943 | 0.2 | True | 0 | 0 | 0 | 30.6-44.1 | 11.1 | 20216-28048 | 6.1 |
| 20 | 12650 | 08:21:04 | 956 | 0.2 | True | 0 | 0 | 0 | 31.8-45.6 | 11.5 | 20572-28268 | 6.4 |
| 21 | 13250 | 08:31:04 | 969 | 0.2 | True | 0 | 0 | 0 | 32.3-45.6 | 11.1 | 20732-28316 | 6.1 |
| 22 | 13850 | 08:41:04 | 989 | 0.2 | True | 0 | 0 | 0 | 32.5-45.5 | 10.7 | 20848-28316 | 6.6 |
| 23 | 14452 | 08:51:06 | 1007 | 0.3 | True | 0 | 0 | 0 | 32.3-45.5 | 10.4 | 21124-28780 | 8.1 |
| 24 | 15052 | 09:01:06 | 1011 | 0.3 | True | 0 | 0 | 0 | 32.6-45.1 | 11.6 | 21744-29340 | 8.3 |
| 25 | 15308 | 09:05:22 | 1011 | 0.7 | True | 0 | 0 | 0 | 33.0-44.8 | 11.7 | 21744-29340 | 7.8 |

Last check: all six at height 1011, tip `db9b6797dc16d472`, `issued
505500000000 = pool 2386951633 + unpaid 115826225 + utxo 502997222142` (= 5
QBQ x 1011). End: "every node stops cleanly at the end (SIGTERM, exit status
0): node1: exit 0 in 0.6 s, node2: exit 0 in 0.5 s, node3: exit 0 in 0.6 s,
node4: exit 0 in 0.6 s, node5: exit 0 in 0.6 s, node6: exit 0 in 0.6 s". Then
the tool removed its 9 containers, 6 volumes and 2 networks;
`docker ps -a`, `docker volume ls` and `docker network ls` show nothing
named `qbq-soakte` afterwards.

Trends:

- **Agreement**: 25 of 25 checks, in 0.2 to 9.7 s. Check 5 (agreement in
  9.7 s, the whole check 86.5 s) came 7 minutes after node5's SIGKILL and
  restart; a single slow `docker exec` round is the likely reason for the
  check's length. Nothing failed.
- **Supply invariant**: on all 6 nodes at every check, and on all 6 after the
  long partition; `issued` = 5 QBQ x height every time.
- **Bans**: `local_bans` 0 on every node at every check; no `locally banned
  peer` line in any log.
- **Errors**: no line with `ERROR` or `panicked` and no `WARN` line in any
  node or miner log during the whole run. The per-container summaries hold
  only start lines and `reorganized chain` lines (depth 1 to 31 during the
  fast start, 528 on node5 at the long partition's heal, 1 to 2 later).
  Both images log "automatic update: this build has no release key: it
  never checks for or installs updates".
- **Memory**: nodes 23.6 to 51.6 MiB (limit 1 GiB); per node, first to last
  check: node1 28.7 -> 33.0, node2 25.9 -> 44.5 (recreated at 7,867 s),
  node3 32.8 -> 36.6, node4 27.0 -> 37.2, node5 50.9 -> 44.8, node6 42.7 ->
  35.7 MiB. Miners 10.2 to 11.8 MiB. Bounded over 4 hours with a drift of a
  few MiB as the chain grew; 4 hours cannot exclude a very slow leak.
- **Disk**: grows with the chain, 15,313 to 22,434 bytes per block (node1
  13,944 -> 22,928 KiB over 436 blocks); nothing else grows. `redb` grows its
  file in steps, so single checks show flat stretches.
- **Chain**: 1,011 blocks; difficulty 2,458,930 at check 1, 81,115,663 at the
  end; in the last hour about one block a minute.

## 3. Release dress rehearsal with TEST keys (item 2)

Work folder `.local\rehearsal`; installation and data in
`%TEMP%\qbq-rehearsal-run`; keys in `%TEMP%\qbq-rehearsal-keys-20261205082619`.
Both temporary folders were deleted at the end (the public keys and the
signing log were kept in `.local\rehearsal\kept-logs`).

### 3.1 What the update crate allows for a rehearsal (read before building)

- The trust root is compile-time only (`crates\qubiqoin-update\src\trust.rs`):
  `release-keys\production.pub` and `root.pub` at build time, or the feature
  `test-trust-root`, which trusts public TEST keys derived from constants in
  `testkit.rs` (not keys made by `keygen --test-only`).
- **There is no test override of the update source.** The sources are the
  constants `https://api.github.com/repos/qubiqoin/qubiqoin/releases` and
  `https://updates.qubiqoin.org/<network>/latest.manifest`
  (`src\source.rs`); URLs must be `https://` (`src\url.rs`); TLS is rustls
  with its built-in roots (`reqwest` feature `rustls-tls`), so no local
  certificate can be trusted; and a `test-trust-root` build cannot create its
  HTTPS transport at all (`src\http.rs`: "this build trusts the public TEST
  release key and makes no network request"). The node's interval cannot be
  set below 15 minutes (`--update-interval`, `selfupdate\mod.rs`), and the
  node replaces its program only with a production-kind trust root
  (`key_permits`).
- Consequence: a running wallet or node built from this commit can never be
  pointed at a loopback mirror. Steps (c), (e), (f) and (g) were therefore
  done in two halves: the files and manifests were served from a real
  loopback mirror and checked over HTTP with the release tool, and the
  updater's own decision logic (detect, download, verify, install at a safe
  moment, refuse) was run by its test suites with the TEST key over an
  in-memory transport. The install-and-restart part was done by hand with the
  real installer and programs. See gap G-1.

So that the builds follow the runbook as closely as possible, the TEST keys
from `keygen --test-only` were put where the production keys go
(`release-keys\production.pub`, `root.pub` of the rehearsal export) and the
builds used `QUBIQOIN_BUILD_NETWORK=devnet`: the programs then carry a
production-kind trust root holding TEST keys, which mainnet builds can never
do because they need the real files and `QUBIQOIN_BUILD_NETWORK=mainnet`.

### 3.2 Keys

```text
qubiqoin-release keygen --test-only --role release --out-secret <tmp>\test-release.secret --out-public <tmp>\test-release.pub   -> 31e60ec219bde1b486e522174fc106192fd580a69898b30c4cad11da10d16cae
qubiqoin-release keygen --test-only --role root    --out-secret <tmp>\test-root.secret    --out-public <tmp>\test-root.pub      -> 75885edbdee5f7e9e79ad9ba0ab11b4ef6f87ce64e693b75ba2a3f6df188b751
qubiqoin-release keygen --test-only --role release --out-secret <tmp>\test-other.secret   --out-public <tmp>\test-other.pub     -> aee11dd61dff27e87d42f057f43a4743097943a358e71a21fd74c7f1d3155e31   (for the negative case)
```

Each printed "note: this is a TEST release key. It never signs anything for
mainnet." The release tool itself was built from the worktree in 25 s.

### 3.3 (a) Builds of 1.0.0

Sources: two copies of the LF export, `src-1.0.0` and `src-1.0.1`, with the
workspace version set to 1.0.0 / 1.0.1 in `Cargo.toml`, the TEST public keys
in `release-keys\`, `cargo update -w --offline` (the workspace entries of
`Cargo.lock` only) and a `deploy/packaging/deb/changelog` entry for the
version. Each of the three edits is required: without the lock update
`cargo metadata --locked` fails with "cannot update the lock file ... because
--locked was passed" (exit 101), and without the changelog entry the package
build stops with "changelog starts with '0.1.0', not 1.0.0: add an entry"
(first Linux attempt, 250 s, exit 1). See gap G-3.

| Step (runbook) | Command, environment | Result | Time |
|---|---|---|---|
| C.2 Windows programs | `QUBIQOIN_BUILD_NETWORK=devnet`, `RUSTFLAGS=-C target-feature=+crt-static`, `cargo build --release --locked -j 6 -p qubiqoind -p qubiqoin-miner -p qubiqoin-wallet -p qubiqoin-wallet-cli -p qubiqoin-walletd -p qubiqoin-release` | exit 0; all six print `1.0.0` | 4 min 19 s |
| C.3 payload | five programs + licences, `Compress-Archive` | `QUBIQOIN-1.0.0-windows-x64-portable.zip`, 20,526,303 bytes | |
| C.3 installer | `QUBIQOIN_SETUP_PAYLOAD=<zip>`, `cargo build -p qubiqoin-setup`; `cargo test -p qubiqoin-setup --test loader` | exit 0; loader test 2 passed; `--help` exit 0 | 55 s |
| C.4 Linux | `docker build --target dist` with `CARGO_BUILD_JOBS=6`, `SOURCE_DATE_EPOCH` = commit time, `VCS_REF`, `QUBIQOIN_BUILD_NETWORK=devnet` | `qubiqoin_1.0.0_amd64.deb` 5,371,484 bytes (`0ebbf202…3b6bd6`), `qubiqoin-1.0.0-linux-x86_64.tar.gz` 8,257,446 bytes (`02e48f48…eaa89`) | 22 s (builder cached) |
| D.2 keys inside the programs | the runbook's byte search for both 2657-byte bundles | `EMBEDDED` for release and root key in `qubiqoin-wallet.exe`, Windows `qubiqoind.exe` and Linux `qubiqoind` | |

### 3.4 (b) Format-3 manifest and signature

```text
qubiqoin-release manifest --version 1.0.0 --network devnet --mandatory false --notes-url https://github.com/qubiqoin/qubiqoin/releases/tag/v1.0.0 --min-supported 1.0.0 --sequence 1 --lifetime-days 30 --out dist-1.0.0\qubiqoin-devnet.manifest <setup.exe> <portable.zip> <.deb> linux-x64-tar=<tar.gz>
qubiqoin-release sign --secret <tmp>\test-release.secret --manifest ... --out ...\qubiqoin-devnet.manifest.sig     (TEST passphrase on standard input)
```

Manifest: project qubiqoin, network devnet, product wallet, channel stable,
version 1.0.0, sequence 1, mandatory false, created 1796445739 (2026-12-05
04:42 UTC), expires 2027-01-04 04:42 UTC, four files, 543 bytes, SHA3-256
`6d280fd5…5896e`. Signature 34,419 bytes (ML-DSA-87 + SLH-DSA-SHAKE-256s) by
key `31e60ec2…16cae`, signed in 2.1 s. Signing log lines (no secret):

```text
manifest devnet 1 6d280fd5d3539f111dd411cc6ea8ac911618a0d2ad512f5eda8f27250c85896e 1796445739 1.0.0 windows-x64-setup,windows-x64-portable,linux-x64-deb,linux-x64-tar
manifest devnet 2 9ee33ff0d5d9fedf7f34ce32409823bd42944a3659e6072b96a6e0204a24b74e 1796447408 1.0.1 windows-x64-setup,windows-x64-portable,linux-x64-deb,linux-x64-tar
manifest devnet 4 a21e50a8d82d0787ff7f049eb01cd76ba7e097aeb8891c76cdabf142fe4a9b40 1792992013 1.0.1 windows-x64-setup
```

### 3.5 (c) Loopback mirror

`python -m http.server 42901 --bind 127.0.0.1 --directory .local\rehearsal\mirror`,
laid out like the real mirror (runbook F.7): `devnet/latest.manifest`,
`devnet/latest.manifest.sig`, `devnet/<version>/<file>`; files first, then
the manifest by rename. Everything was downloaded back with `curl --noproxy '*'`
and verified:

```text
qubiqoin-release verify --public test-release.pub --expect-fingerprint 31e60ec2...16cae --manifest latest.manifest --sig latest.manifest.sig --asset <4 files>
OK: valid ML-DSA-87 + SLH-DSA-SHAKE-256s signature by key 31e60ec219bde1b486e522174fc106192fd580a69898b30c4cad11da10d16cae
OK: QUBIQOIN-1.0.0-windows-x64-setup.exe (windows-x64-setup): name, length, SHA-256 and SHA3-256 match
OK: QUBIQOIN-1.0.0-windows-x64-portable.zip (windows-x64-portable): name, length, SHA-256 and SHA3-256 match
OK: qubiqoin_1.0.0_amd64.deb (linux-x64-deb): name, length, SHA-256 and SHA3-256 match
OK: qubiqoin-1.0.0-linux-x86_64.tar.gz (linux-x64-tar): name, length, SHA-256 and SHA3-256 match
verify exit 0
```

The running programs could not be pointed at this mirror (3.1).

### 3.6 (d) Installation of 1.0.0 into a temporary folder

```text
QUBIQOIN-1.0.0-windows-x64-setup.exe --silent --dir %TEMP%\qbq-rehearsal-run\install --no-shortcuts --log %TEMP%\qbq-rehearsal-run\setup-1.0.0.log
exit 0 in 2.6 s; log: "ok %TEMP%\qbq-rehearsal-run\install"
```

The installer used was the copy downloaded from the mirror. All five
programs report 1.0.0. The installer writes the per-user uninstall entry
`HKCU\...\Uninstall\QUBIQOINWallet` (it did not exist before); it was
removed by the silent uninstall at the end (3.10). `%APPDATA%\QUBIQOIN` and
`%LOCALAPPDATA%\Programs\QUBIQOIN` did not exist before or after.

Setup for (e): node A = the portable 1.0.0 `qubiqoind.exe` (devnet, data
`data-a`, P2P 127.0.0.1:42910, API 42911); node B = the installed
`qubiqoind.exe` (data `data-b`, 42912/42913, peer node A); a test wallet made
with the installed `qubiqoin-wallet-cli` (`new --birthday 0 --phrase-out`,
password from `QUBIQOIN_WALLET_PASSWORD`, a TEST value); the installed miner,
2 CPU threads, paying the wallet's mining address
`dqbq1qv0x0pf544ht5apq6p6cjgy2yded5m43flv6led9xl5w3hv6qfr6q7q634n`.

**Unintended request to the real update sources.** Node A was first started
without `--auto-update off`. Because the build carries a production-kind
trust root (TEST keys, 3.1), its updater was active by default on devnet,
and it logged:

```text
04:52:52.198698Z INFO automatic update: installation on, checking now and every 15 minutes (plus up to 5 at random)
04:53:03.280446Z INFO automatic update: could not check for a newer release: the source offers no manifest for this network
```

That one check sends HTTPS GET requests to the compiled-in sources (the
GitHub release list and `https://updates.qubiqoin.org/devnet/latest.manifest`),
which is contact with the real update host. Nothing was uploaded and nothing
was changed there; the node was stopped at 04:55:22 UTC, before its second
check, and every later start of a rehearsal node used `--auto-update off`
(logged: "automatic update is off (--auto-update off)"). Node B never checked
("this node is part of the desktop wallet; the wallet's installer updates it").
The wallet GUI was never started. See gap G-2.

### 3.7 (e) 1.0.1: publication, upgrade at a safe moment, data intact

| Step | Result | Time |
|---|---|---|
| Windows programs 1.0.1 (fresh target directory) | exit 0, all print 1.0.1 | 8 min 28 s |
| Installer 1.0.1 | exit 0 | 1 min 59 s |
| Linux 1.0.1 | `qubiqoin_1.0.1_amd64.deb` 5,370,504 bytes (`692e8314…e4c4a`), tar.gz 8,257,124 bytes (`ccfa8595…03ef9`) | 513 s |
| Manifest | version 1.0.1, **sequence 2**, min-supported 1.0.0, mandatory false, created 2026-12-05 05:10 UTC, 543 bytes, SHA3-256 `9ee33ff0…4b74e` | |
| Published on the mirror | files first, manifest last, 05:10:12 UTC; downloaded back; `verify` OK for the signature and all four files, exit 0 | |

The upgrade, done by hand at a safe moment (what the updaters do by
themselves, which cannot be pointed at the mirror):

1. Miner stopped; both nodes at height 519, tip
   `f56b99d8e8ab5955c73750b9a887c85a0b2940b6c719ac28ce112c1726071498`;
   supply on node A `issued 259500000000 = 259500000000`; wallet (1.0.0
   `wallet-cli balance --json`): total `2527.46938862`, available
   `2527.46938862`, immature 0, at height 519.
2. Both nodes stopped with `Stop-Process -Force` (the node has no API stop
   method and Windows has no SIGTERM, so this is a hard kill, harsher than
   the updater's restart).
3. `QUBIQOIN-1.0.1-windows-x64-setup.exe --silent --dir <same folder>
   --no-shortcuts`: exit 0, "ok ..."; the 1.0.1 portable zip extracted over
   node A's folder (what the node's self-update does with the
   `windows-x64-portable` file).
4. Both nodes started again (downtime 17.7 s): both `qubiqoind/1.0.1`,
   "chain loaded height=519 tip=f56b99d8…", same tip, 2 peers each.
5. Wallet with the 1.0.1 `wallet-cli`: total `2527.46938862`, height 519:
   **unchanged**.
6. The 1.0.1 miner started: node A mined 520 to 537 and node B followed
   (537, supply `268500000000 = 268500000000 = 5 QBQ x 537`); after node A
   stopped (below), node B mined on to 551.

### 3.8 Microsoft Defender quarantined the 1.0.1 node (defect D-1)

At 05:12:03 UTC Microsoft Defender (engine 4.18.26100.4, signatures
1.463.604.0) detected `node-portable\qubiqoind.exe` (1.0.1) as
**`Trojan:Win32/Bearfoos.A!ml`** (ThreatID 2147731250, severity 5),
killed the running node (pid 15104, its last log line was "mined block
accepted height=537" at 05:13:09) and removed the file. At 05:16:10 it did
the same to the installed copy (pid 42864, node B, after height 551), to
`payload-1.0.1\qubiqoind.exe` and to the build output
`soak-target-rel101\release\qubiqoind.exe` ("Operation did not complete
successfully because the file contains a virus or potentially unwanted
software"). The node logged nothing: it was terminated from outside. The
1.0.0 build of the same code (`292061f2…`) and the HEAD build (`48624fbf…`)
were not flagged during the session. The `!ml` suffix is a
machine-learning verdict on an unsigned binary, so it can hit any build,
including the mainnet one. Defender settings were not changed and no sample
was submitted.

### 3.9 (f) Negative cases

On the live loopback mirror, with the release tool (`.local\rehearsal\negative.ps1`;
each case changes what the mirror serves, downloads it back with curl,
verifies it, then restores the mirror):

| Case | What the mirror served | Result of `qubiqoin-release verify` |
|---|---|---|
| N1 signed by another TEST key | 1.0.1 manifest (sequence 3) signed by `aee11dd6…` | **refused**, exit 1: "INVALID signature: this key did not sign ... with both ML-DSA-87 and SLH-DSA-SHAKE-256s" |
| N2 expired | manifest issued 40 days ago with a 30-day lifetime (sequence 4), right key | exit 0 with `NOTE: the manifest expired on 2026-11-25 05:20 UTC: every wallet refuses it`. By design the tool warns and does not decide; the refusal is the updater's (below) |
| N3 older sequence (rollback) | the sequence-1 manifest of 1.0.0 after sequence 2 | exit 0 (`sequence 1`). The tool has no memory of sequences by design; the refusal is the updater's (below) |
| N4 tampered file | correct manifest, portable zip with one byte flipped | **refused**, exit 1: "INVALID: SHA-256 of QUBIQOIN-1.0.1-windows-x64-portable.zip does not match the manifest" |
| N5 huge body | a 256 MiB body at the manifest URL | **refused**, exit 1: "latest.manifest is larger than 16384 bytes" (curl downloaded all of it; a bounded download is the updater's job, below) |
| Restored | correct manifest and files | exit 0, signature and file OK, sequence 2 |

With the updater's own code (TEST trust root, in-memory transport, the same
check, download and install functions the programs use), from the worktree
with `--features test-trust-root`:

| Suite | Command | Result | Cases of (e) to (g) it contains (all ok) |
|---|---|---|---|
| update crate | `cargo test --release --locked -p qubiqoin-update --features test-trust-root` | 123 + 3 + 6 (1 ignored, a deliberately disabled timing test) + 4 + 1 doctest passed, 0 failed, 113 s | `tests_keys::an_expired_manifest_is_refused`, `tests::lower_or_equal_sequence_rejected_even_with_a_higher_version_string`, `audit_a_seen_higher_sequence_withdraws_the_older_manifest`, `tests::older_version_rejected`, `tests::oversized_manifest_aborted_at_the_limit`, `tests::oversized_download_aborted_at_the_limit`, `tests::asset_with_wrong_sha256_rejected`, `..._sha3_256_rejected`, `..._length_rejected`, `tests::a_version_below_the_minimum_supported_makes_the_release_mandatory` |
| node self-update | `cargo test --release --locked -p qubiqoind --features test-trust-root --lib selfupdate` | 21 passed, 0 failed, 290 s | `a_node_detects_downloads_verifies_and_installs_into_a_temporary_folder`, `a_tampered_file_or_a_failed_check_installs_nothing`, `a_mandatory_release_says_so`, `a_node_restarts_itself_into_the_new_version_and_back_if_it_does_not_answer`, `the_timer_restarts_the_service_checks_it_and_rolls_back_if_it_does_not_answer`, `a_program_changed_after_its_check_is_not_started` |
| wallet | `cargo test --release --locked -p qubiqoin-wallet --features test-trust-root --lib -- update:: install:: app::` | 26 passed, 0 failed, 146 s | `install::tests::with_the_test_key::the_wallet_installs_a_verified_release_by_itself_at_a_safe_moment`, `update::tests::an_update_is_installed_only_at_a_safe_moment` |

### 3.10 (g) Mandatory release

Shown by the wallet's rule and its test (3.9): an automatic installation
waits for `QUIET_BEFORE_INSTALL` = 120 s without input, a mandatory release
for `QUIET_BEFORE_MANDATORY` = 20 s (`apps\qubiqoin-wallet\src\update.rs`);
the test asserts that 30 s of idle time installs a mandatory release and
not a normal one (`Err(InUse { wait: 90 s })`). A version below
`min_supported` makes a release mandatory (update crate test above). Not
shown on a live program (3.1).

### 3.11 Cleanup

`Uninstall QUBIQOIN Wallet.exe --silent --uninstall --dir <install>`: exit 0,
"ok ..."; the `QUBIQOINWallet` uninstall key is gone, the folder is gone. The
mirror process was stopped, no rehearsal process is left, and both temporary
folders were deleted.

## 4. Exchange simulator and smoke test (item 3)

HEAD binaries built from the worktree (`cargo build --release --locked -j 6
--target-dir .local\soak-target -p qubiqoind -p qubiqoin-miner -p
qubiqoin-walletd -p qubiqoin-wallet-cli`, 3 min 53 s; `qubiqoind 0.1.0`, no
release key).

```text
python -B -u tools\exchange-sim\exchange_sim.py --bin .local\soak-target\release --work .local\soak\exsim --port-base 42940
...
[PASS] every process stopped with exit status 0: {'miner': [0, 0], 'walletd': 0, 'walletd-restored': 0, 'node1': 0, 'node2': 0}
[PASS] no test port is left open
a send with 1 input(s) took 8.57 s (fee 0.00037244 QBQ)
a send with 2 input(s) took 12.75 s (fee 0.00074441 QBQ)
a send with 5 input(s) took 16.33 s (fee 0.00185868 QBQ)
a send whose answer was lost took 5.21 s until the txid was returned
a restore from the phrase scanned 73 blocks and had everything after 5.2 s
[PASS] no log holds a wallet password

64 passed, 0 failed in 341 s
```

```text
python -B -u tools\devnet\smoke.py --bin .local\soak-target\release --work .local\soak\smoke --base-port 42960
...
[PASS] supply invariant on node3 after churn: height 52: issued 26000000000 = pool 3195394550 + unpaid 581183894 + utxo 22223421556
[PASS] /v1/peers carries no address: ? entries
[PASS] every process stopped cleanly on `stop`: node2 (first stop)=0, miner (first)=0, node0=0, miner (last)=0, node1=0, node2=0, node3=0
[PASS] peer book written on shutdown: nodes with a peer book: [0, 1, 2, 3]

20 passed, 0 failed
```

(91 s.)

## 5. Defects and gaps found

**D-1 (launch risk, high): Microsoft Defender flags the Windows node as a
trojan.** Section 3.8: the devnet 1.0.1 `qubiqoind.exe` (static C runtime,
unsigned, built exactly as runbook C.2) was detected as
`Trojan:Win32/Bearfoos.A!ml`, severity 5, by Defender 4.18.26100.4 with
signatures 1.463.604.0. Defender deleted it and killed the running node
twice, without anything in the node's log. A user would see the DNA stop
and its program disappear. The verdict is a machine-learning one about an
unsigned file, so the mainnet build can be hit the same way, and the
in-place update makes it likely that some release will be. Likely cause: an
unsigned, statically linked executable with networking and mining code and
no reputation. Suggested before publishing: scan every Windows release file
with Defender (`MpCmdRun.exe -Scan -ScanType 3 -File <file>`) as a gate in
section D, submit false positives to Microsoft, and plan Authenticode
signing; the release notes should say what to do if Defender removes the
node. Not fixed here.

**G-1 (test gap): the live updater cannot be rehearsed against anything but
the real sources.** Section 3.1: the source URLs are compile-time constants
over HTTPS with built-in roots, a `test-trust-root` build makes no request
at all, and the node's interval is at least 15 minutes. So nobody can show,
before launch, a running wallet or node detecting a release within the
schedule and installing it from a mirror under test control. The decision
logic is covered by the in-memory tests (all pass) and the install, restart
and data steps by hand (pass), but the real HTTPS transport, the schedule and
the wallet's automatic restart were not exercised together. Options: a
test-only loopback source in `test-trust-root` builds, or a release on
testnet through the real mirror path before the first mainnet update.

**G-2 (procedure): a devnet build with keys in `release-keys\` checks the
real update sources by default.** Section 3.6: following the runbook for a
devnet rehearsal gives a node whose automatic update is on by default and
which asks `api.github.com` and `updates.qubiqoin.org` for a devnet manifest
at start. This happened once at 04:53:03 UTC during this rehearsal (one
check; nothing sent beyond the GET requests; stopped before the second). Any
rehearsal with such a build must start every node with `--auto-update off`
(and never start the wallet GUI), or keep the network away from it. This
belongs in the runbook.

**G-3 (runbook): a version change needs more than the runbook says.**
Section 3.3: if the owner chooses 1.0.0 (section 10, question 2), the freeze
commit must also update `Cargo.lock` (the C.2 and C.4 builds use `--locked`
and fail otherwise, exit 101) and add the `deb/changelog` entry (B.4 lists
it; the package build stops without it). Also, a Windows checkout with
`text=auto` produces CRLF files on which the Docker build stops at the
toolchain check: build Linux packages only from the C.1 `git archive` export,
never from a working tree or worktree.

**D-2 (tooling, medium): `tools\devnet\soak.py` removes other runs' Docker
resources.** That file is uncommitted work of another engineer. Its
`cleanup()` deletes every container and volume whose name starts with
`qbq-soak-` (`docker ps -a --filter name=^qbq-soak-`). It destroyed this
record's dry run (section 2.2), and it will do the same to any other run
named `qbq-soak-*`. It should remove only the names it creates, or use a
label it alone sets (it already sets `qbq-soak=1`, which other tools could
set too: a run identifier would be safer).

**Observation (no defect claimed).** A Windows node has no stop method in
its API and no SIGTERM, so the rehearsal could only stop nodes with a hard
kill; both nodes reopened their databases at the same tip afterwards.

No defect was found in consensus, sync, partition handling, the supply
invariant, peer banning, node restarts, the release tool, the manifest and
signature checks, the installer, or the data kept across an upgrade.

## 6. Files

| Path | Content |
|---|---|
| `tools\devnet\docker_net.py` | the tool with `--soak` (only file changed outside `.local` besides this one) |
| `.local\soak\run\` | `timeseries.jsonl`, `result.json`, `summary.md`, `logs\` (per-container summaries) |
| `.local\soak\run.log`, `dry.log` | console output of the soak and of the dry run |
| `.local\soak\exsim.log`, `smoke.log` | item 3 |
| `.local\rehearsal\` | export copies, dist folders, mirror tree, `negative.ps1` and `negative.log`, build and test logs, `kept-logs\` (node logs, balances, setup logs, TEST public keys, signing log) |
