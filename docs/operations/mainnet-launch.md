# Mainnet launch: the runbook

## One-command launch

`tools\dev\launch.ps1` runs this runbook from the preflight (0.4) to a
running seed (G), the published release (F), the launched website (F.9,
F.10) and the README (F.11), in order, timed, and stops at the first
failed check. Every step logs to `.local\launch\<timestamp>-<mode>\` (no
secret is ever written there) and a stopped run resumes with `-From <step>`.

```powershell
tools\dev\launch.ps1 -DryRun                                   # rehearsal: publishes nothing, changes nothing on the server, commits nothing
tools\dev\launch.ps1 -Launch -Confirm I-LAUNCH-QUBIQOIN-MAINNET -NotBefore <announcement, UTC>
tools\dev\launch.ps1 -Launch -Confirm I-LAUNCH-QUBIQOIN-MAINNET -From <step>    # resume
tools\dev\launch.ps1 -Prewarm                                  # warm the build caches from HEAD (evening before; again if Cargo.lock changed)
```

`-Launch` refuses to run (exit status 3) without exactly
`-Confirm I-LAUNCH-QUBIQOIN-MAINNET`, given only after the owner's explicit
confirmation. `-WaitForCi` waits for CI on the freeze commit before
publishing (about an hour more); `-FullTestGate` waits for the whole test
suite before publishing (about 20 minutes more).

How it differs from the hand procedure below, on purpose:

- The tree is a worktree of `origin/main` with LF line endings in
  `C:\qbq-release\src` (dry run: `C:\qbq-launch-dry\src`, removed at the
  end), never the engineers' working tree. The freeze edits are
  `tools\dev\launch\freeze.py`: B.3 exactly, B.4, the version `1.0.0`
  (workspace, `Cargo.lock`, .deb changelog, maintainer
  `QUBIQOIN <364514518+qubiqoin@users.noreply.github.com>`), and fifteen
  more tests that B.4 missed (they asserted the pre-launch state, the
  placeholder genesis time or a build without release keys). If `release-keys\` is not committed yet, the two
  public keys go into the freeze commit (D.1).
- The commit time is fixed at the freeze, so the three build lanes start at
  once (Windows; Linux and Hive OS in Docker) and the commit and
  tag carry that time, which is the builds' `SOURCE_DATE_EPOCH`. Beside the
  builds the commit is gated on the genesis test (Rust genesis equals the
  reference implementation's, B.2 and B.6), the vectors and every test the
  freeze edits (test profile, `C:\qbq-cache\target-dev`). Clippy and the
  whole workspace suite (release) run in the background and must pass
  before the README says "launched".
- Build caches: `C:\qbq-cache` (`target-win`, `target-test`,
  `target-dev`). Do not delete it. Docker rebuilds the Linux programs from
  nothing every time (the Dockerfile has no cache mounts; adding them is not
  worth the change on launch day).
- Signing (E.4, way 2) is `tools\dev\launch\sign-manifest.ps1` in a console
  window of its own: it reads the release key's passphrase from
  `passphrases.txt` and types it into its own console input, as
  `key-ceremony.ps1` did. The dry run signs with the real key, with a
  signing log of its own, a lifetime of one day, and deletes the signature
  at the end; the owner's signing log is not touched, so the launch signs
  sequence 1.
- Released files: `QUBIQOIN-1.0.0-windows-x64-setup.exe` and
  `-portable.zip` (with `THIRD-PARTY-LICENSES.md`), `qubiqoin_1.0.0_amd64.deb`,
  `qubiqoin-1.0.0-linux-x86_64.tar.gz`, `qubiqoin-1.0.0-hiveos-x64.tar.gz`
  (no clash with GitHub's source archive), `SHA256SUMS`, the manifest and
  its signature. They go to GitHub and to the mirror
  (`/var/www/qubiqoin-updates/mainnet/1.0.0/`, then `latest.manifest` and
  `.sig`, which is where the updater fetches them, `source.rs`). The seed
  gets the .deb downloaded back from GitHub, with `PUBLIC_API=on` and its
  SHA-256.

Measured in the dry run of 2026-12-05 (complete run, exit status 0; HEAD
`0e27cc83`, 32 threads, warm caches). In the dry run the public steps only
print their commands; their times for real are estimates:

| Step | What | Dry run | Launch |
|---|---|---:|---:|
| preflight | 0.4 (warns in the dry run; `-Launch` stops on a `[freeze]` FAIL) | 73 s | 73 s |
| anchor | A.1 and A.2 | 35 s | 35 s |
| worktree, keys | worktree of `origin/main`, D.1 fingerprints | 22 s | 22 s |
| freeze | B.2, `freeze.py`, fmt, reference tests, `-FromParams` | 78 s | 78 s |
| start, commit, wait | C.2 to C.6 in parallel (Windows 294 s, Linux 285 s, Hive OS 215 s) beside the commit gate; B.8 | 322 s | 330 s |
| verify | D.2: keys embedded, fingerprints, genesis from the Windows and the Linux node | 4 s | 4 s |
| manifest, sign | E.2 to E.5 | 11 s | 11 s |
| notes, gate | F.1; Windows lane checks; clippy | 0 s | 0 s |
| publish | F.2 to F.5 (uploads about 62 MB, downloads them back) | 12 s | about 90 s |
| seed | G.3, G.4 | 1 s | about 60 s |
| mirror | F.8 | 0 s | about 45 s |
| website | F.9 build and `check.py`; F.10 | 39 s | about 70 s |
| readme | waits for the whole suite (1,487 s from "start"); F.11 | 1,099 s | about 1,100 s |

From "go" to a published release and a running seed: about 12 minutes;
sites and mirror switched: about 14 minutes; README commit: about 29
minutes. The reproducibility rebuild (C.5) runs in the background (375 s)
and its result goes into `docs/evidence/mainnet-launch-record.md`.

What stays manual: before "go", the snapshot of the seed host (G.1, in
hPanel, with the owner's confirmation), the announcement time for
`-NotBefore`, and telling the team that nobody pushes to `main` until the
tag is pushed; after the script, the first block (H): the owner installs
the released wallet, creates the mining wallet in a console of their own,
starts the node and the miner (the script prints the commands and the
checks), then I; and `docs/progress.md`, the fingerprints in the other
channels (`key-ceremony.md`, section 7) and the packaging test texts of B.4.

The exact procedure that turns the prepared repository into QUBIQOIN
mainnet: choose the Bitcoin anchor, freeze the genesis block, build and sign
the release, publish it, start the seed DNA and mine the first block, then
watch the first 24 hours. Every command is written out. Where a value is
only known at launch it is a placeholder in angle brackets, defined once in
section 0.3; nothing else is left to decide on the day except the open
questions of section 10, which the owner answers before step A.

This document contains no secret and must never contain one. The
passphrases, the secret key files and the wallets' recovery phrases stay in
`$env:USERPROFILE\QUBIQOIN-secrets`; this document only names paths there. No
step puts a passphrase or a recovery phrase on a command line, in an
environment variable, in a log, on the screen or in this repository.

Related documents: `docs/spec/consensus-v1.md` (sections 2 and 13: networks
and genesis), `docs/spec/releases-and-upgrades.md` (manifest format 3, the
updater's sources), `docs/operations/release-signing.md`,
`docs/operations/key-ceremony.md`, `docs/operations/linux-packages.md`,
`docs/operations/cloudflare-dns.md`, `docs/evidence/seed-rehearsal.md`.

Prepared on 2026-12-05 against commit `081bfc54d8fb` plus the working tree of
that night. Nothing in this document has been executed for mainnet. The two
scripts it relies on, `tools/dev/bitcoin-anchor.ps1` and
`tools/dev/launch-preflight.ps1`, were run on that day; their output is in
section 11.

## 0. Before you start

### 0.1 Order of execution and time

The sections are lettered by subject; they are executed in this order.

| # | Step | Who | Estimated time |
|---|---|---|---:|
| 1 | D.1 Public keys into `release-keys\`, commit | owner, launch engineer | 15 min |
| 2 | 0.4 Preflight (`launch-preflight.ps1`): every `[freeze]` item PASS | launch engineer | 5 min |
| 3 | A Choose and check the Bitcoin anchor | launch engineer | 5 min |
| 4 | B Freeze the genesis: edit, compute, test, commit, tag, push | launch engineer | 40 min |
| 5 | C Build every release file (Windows, Linux, Hive OS) | launch engineer | 30 min (CI and the full test run of B.9 in parallel) |
| 6 | D.2 Check the keys and the genesis inside the built programs | launch engineer | 10 min |
| 7 | E Manifest, signature (owner types nothing on a command line), verification | owner, launch engineer | 10 min |
| 8 | F.1 to F.5 GitHub release, downloaded back and verified | launch engineer | 15 min |
| 9 | G Seed DNA on `qbq-seed1` from the released .deb | launch engineer | 10 min |
| 10 | F.6 to F.10 DNS, Caddy (mirror and API), mirror files, website launched | launch engineer, website engineer | 25 min |
| 11 | H Owner's wallets, node and miner; the first block | owner, launch engineer | 20 min |
| 12 | F.11 README status, launch record | launch engineer | 10 min |
| 13 | I The first 24 hours | everybody on call | 24 h |

From the start of step A to the first block: about 2 h 45 min, of which
about 1 h is waiting for builds and tests. The critical path is B.6 (tests
before the commit, 10 min), C (30 min), E (10 min), F.1 to F.5 (15 min), G
(10 min), H (20 min).

### 0.2 Rules for the whole launch

- **Abort rule.** Until the first block exists anywhere (the seed and the
  owner's node both report height 0), any failed check means: stop, do not
  publish or mine, fix, and freeze again (section I.4). Once a block exists,
  the chain is never rewritten; problems are fixed by a new release through
  the update mechanism (section I.5).
- Work in one PowerShell window for the launch (the "launch console") and
  open the other windows named in the steps. Do not close the launch
  console: it holds the variables of 0.3.
- Build output, the release files and scratch data live in `C:\qbq-release`,
  outside OneDrive and outside the repository. Never in
  `$env:USERPROFILE\QUBIQOIN-secrets`.
- Every command that can fail is followed by a check of `$LASTEXITCODE` or
  of its printed result. A step whose check fails is not "probably fine".
- Write each value that is decided or measured into the launch record
  `C:\qbq-release\launch-record.txt` (no secrets in it) with `Add-Content`.

### 0.3 The launch console

```powershell
$Q = "$env:USERPROFILE\OneDrive\Documents\QUBIQOIN" # the repository
$R = 'C:\qbq-release'                                  # build and release work, outside OneDrive
$S = "$env:USERPROFILE\QUBIQOIN-secrets"                 # the owner's secrets folder: only paths are used
$V = '0.1.0'                                           # release version (section 10, question 2)
$FP_RELEASE = '1de4acaa6d0d2c0021239f66c3c65b699470834459faf6b05b3ed4a7e5040009'
$FP_ROOT    = 'ac231b944eeeb45f7aa67b7f74c8b4c94fa7fd97b5f4dde700950d025fc06f94'
if (Test-Path $R) { Rename-Item $R ("$R-old-" + (Get-Date -Format yyyyMMdd-HHmmss)) }
New-Item -ItemType Directory -Force $R, "$R\dist", "$R\check" | Out-Null
Set-Location $Q
"launch record, started $((Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ'))" | Set-Content "$R\launch-record.txt"
```

Placeholders filled during the launch:

| Placeholder | Meaning | Set in |
|---|---|---|
| `<H>` | Bitcoin anchor height | A.4 |
| `<BTC>` | Bitcoin anchor block hash, 64 lower-case hex | A.4 |
| `<T>` | Mainnet genesis time, Unix seconds | A.4 |
| `<G>` | Mainnet genesis block hash, 64 lower-case hex | B.2 |
| `<COMMIT>` | The freeze commit (the one tagged `v<V>`) | B.8 |
| `<EPOCH>` | Commit time of `<COMMIT>`, Unix seconds | C.1 |

### 0.4 Preflight

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File $Q\tools\dev\launch-preflight.ps1 | Tee-Object "$R\preflight.txt"
```

Required: `VERDICT: READY TO FREEZE` (every `[freeze]` item PASS). The
`[publish]` items must be PASS before F.6; their owners can work on them in
parallel with steps A to E. What each item checks and what to do when it
fails:

| Item | If it fails |
|---|---|
| git working tree clean | Every engineer commits or stashes. `git archive` (C.1) builds only what is committed |
| HEAD pushed to origin | `git push origin main` |
| CI green on HEAD | Fix CI first. Do not freeze on a red commit |
| Rust toolchain is 1.98.0 | `rustup show`; the repository pins 1.98.0 |
| mainnet is not frozen yet | The freeze was applied already: find out by whom and with which anchor before anything else |
| no gate marked BLOCKED in `docs\progress.md` | Resolve each gate or have the owner mark it with a decision and evidence. On 2026-12-05 two were listed: the seed host snapshot (take it: G.1) and "Origin certificate and Cloudflare Full (strict)" (the row looks outdated after commit `081bfc5`; the owner of that row updates it) |
| public keys in the secrets folder | The owner checks `$env:USERPROFILE\QUBIQOIN-secrets\release-keys` (only existence is checked here) |
| public keys committed in `release-keys\` | Step D.1 |
| local disk, Docker, Git Bash, gh, clock | Fix locally; the clock must be synchronised (Settings, Time, Sync now) because block timestamps and the manifest's issue time come from it |
| the release tool builds | Read the cargo error; nothing else can proceed |
| sites answer 200 through Cloudflare | `docs/operations/cloudflare-dns.md` |
| seed1 resolves to the server | Cloudflare DNS, zone `qubiqoin.com`: `seed1` A record to the address of `qbq-seed1`, **DNS only** (grey cloud; P2P is not HTTP) |
| ssh, nothing on 40333, server disk | `ssh qbq-seed1`; a listener on 40333 before G means something was started there: find out what |

## A. The Bitcoin anchor

The mainnet genesis commits to a recent Bitcoin block (`consensus-v1.md`,
section 13: `anchor = u64(bitcoin_height) || block hash as 64 lower-case hex
ASCII in display order`). A block hash cannot be known before the block is
mined, so the genesis, and every block on it, cannot have been made before
that block. The anchor is therefore chosen at the moment of the freeze, never
earlier.

**The rule.** The anchor is the most recent Bitcoin block that has at least
6 confirmations on every source at the moment of the freeze:
`height = (lowest tip among the sources) - 6 + 1`. Six confirmations make a
Bitcoin reorganisation that removes it practically impossible; the block is
then about an hour old, which is fresh enough to prove the genesis was not
made before the launch was announced. The block must also be mined after the
public announcement of the launch (`-NotBefore`, section 10, question 3).

A.1 In the launch console, with the announcement time in UTC:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File $Q\tools\dev\bitcoin-anchor.ps1 -Confirmations 6 -NotBefore <ANNOUNCED_UTC, e.g. 2026-12-05T08:00:00Z> | Tee-Object "$R\anchor.txt"
$LASTEXITCODE      # must be 0
```

The script asks mempool.space, blockstream.info and blockchain.info (three
operators, two implementations) for their tip, the hash at the anchor height
and the block itself; it rebuilds the 80-byte header, checks that its double
SHA-256 is the reported hash, that the header's previous block, time and bits
are the reported ones and that the hash meets the proof-of-work target of
its bits. It requires every source that answered to agree and at least two
to have answered. Output: section 11.1 (an example, not the anchor).

A.2 A second path, from another network: the seed host asks two of the
sources itself, so that a manipulated connection of this machine would show:

```powershell
ssh -n qbq-seed1 'curl -fsS https://mempool.space/api/block-height/<H>; echo; curl -fsS https://blockstream.info/api/block-height/<H>; echo'
```

Both lines must be `<BTC>`.

A.3 By eye, in a browser: `https://mempool.space/block/<BTC>` and
`https://www.blockchain.com/explorer/blocks/btc/<H>` show height `<H>` and
hash `<BTC>`.

A.4 Record the three values the script printed:

```powershell
Add-Content "$R\launch-record.txt" "anchor height <H>", "anchor hash <BTC>", "genesis time <T>", "anchor block time (from anchor.txt) <...>"
```

`<T>` is the script's "genesis time" line: the current minute, never before
the anchor block's own time. It is the timestamp of the genesis header. A
block is valid only with a timestamp above the genesis time and at most 300
seconds in the future (section 8.2), so with `<T>` at the freeze minute the
first block can be mined as soon as the release exists and no earlier than
the freeze. If the freeze is delayed by more than 15 minutes after A.1, run
A.1 again and use its new values.

A.5 **If the sources differ** (exit status 1, `RESULT: DISAGREE`):

1. Do not use that block. Wait 10 minutes (one Bitcoin block) and run A.1
   again: a source that was one block behind or briefly on a stale tip will
   have caught up.
2. If one source still disagrees at that height, run A.1 with
   `-Confirmations 12`. The deeper block must be agreed by every source
   that answers.
3. If no height is agreed, or A.2 disagrees with A.1: stop. Something is
   wrong with this machine's network, a source, or Bitcoin itself. Do not
   freeze until the cause is known. Never hand-pick a block that one source
   contradicts.
4. If only one source answers (exit status 2), wait and retry; a single
   source is never enough.

## B. Freeze the mainnet genesis

B.1 Confirm the tree: `git -C $Q status --short` prints nothing,
`git -C $Q log -1 --format='%H %s'` is the commit the team declared final,
and the preflight of 0.4 was READY within the last 30 minutes. Announce in
the team channel: "freezing now; nobody pushes to main until the tag is
pushed".

B.2 Compute the genesis block hash `<G>` with the independent reference
implementation (Python, written from the specification text only), before
the Rust code is touched:

```powershell
Push-Location $Q\tools\refimpl
python -B -c "from qbqref.params import MAINNET; from qbqref.genesis import genesis_header, anchor_bytes; print(genesis_header(MAINNET, <T>, 6000000000, anchor_bytes(<H>, '<BTC>')).block_hash().hex())"
Pop-Location
```

Record it: `Add-Content "$R\launch-record.txt" "genesis hash (refimpl) <G>"`.
`6000000000` is the initial difficulty of B.3 (section 10, question 1); if
the owner chose another value, use it in both places.

With the example anchor of section 11.1 (height 978,799, genesis time
1,796,425,260) this command printed
`f4862558c53203e99e233c9f42256024d2d31ee85c6e1e0a05d675251ead5da0`. That is
an example of the output, **not** the mainnet genesis.

B.3 The change to `crates\qubiqoin-core\src\params.rs`. Apply it by hand in
the editor, replacing `<H>`, `<BTC>`, `<T>`, `<G>`, `<FREEZE_DATE>` (the
UTC date and time of `<T>`, `YYYY-MM-DD HH:MM`) and `<T_UTC>` (`<T>` as
`YYYY-MM-DD HH:MM:SS`). Numbers in Rust are written with `_` every three
digits, as the anchor script prints them. Nothing else in the file changes.

```diff
--- a/crates/qubiqoin-core/src/params.rs
+++ b/crates/qubiqoin-core/src/params.rs
@@ module documentation @@
-//! # Mainnet is not frozen
-//!
-//! The mainnet genesis block does not exist yet. Until it is frozen, mainnet
-//! has no launch anchor and carries [`MAINNET_PLACEHOLDER_GENESIS_TIME`] and
-//! [`MAINNET_PLACEHOLDER_INITIAL_DIFFICULTY`], which are **not** the launch
-//! values. [`ChainParams::is_launched`] returns `false` for it. **Node,
-//! miner and wallet software must refuse to run on a network whose
-//! `is_launched()` is false**: a chain built on the placeholder genesis is not
-//! QUBIQOIN mainnet and will not be compatible with it.
+//! # Mainnet is frozen
+//!
+//! The mainnet genesis block was frozen on <FREEZE_DATE> UTC. Its genesis time
+//! [`MAINNET_GENESIS_TIME`], its initial difficulty
+//! [`MAINNET_INITIAL_DIFFICULTY`] and its launch anchor
+//! [`MAINNET_LAUNCH_ANCHOR`] are the launch values and never change: other
+//! values are another chain. The genesis block hash is
+//! [`MAINNET_GENESIS_HASH`]. **Node, miner and wallet software must refuse
+//! to run on a network whose `is_launched()` is false** (a mainnet without
+//! its anchor).
@@ constants, after GENESIS_MESSAGE and the two other messages @@
-/// NOT the mainnet genesis time. A stand-in until the mainnet genesis is
-/// frozen; see the module documentation.
-pub const MAINNET_PLACEHOLDER_GENESIS_TIME: u64 = 1_796_342_400;
-/// NOT the mainnet initial difficulty. A stand-in until the mainnet genesis
-/// is frozen; see the module documentation.
-pub const MAINNET_PLACEHOLDER_INITIAL_DIFFICULTY: u128 = 6_000_000_000;
+/// Mainnet genesis time: <T_UTC> UTC. Frozen.
+pub const MAINNET_GENESIS_TIME: u64 = <T>;
+/// Mainnet initial difficulty (decision 0004). Frozen.
+pub const MAINNET_INITIAL_DIFFICULTY: u128 = 6_000_000_000;
+/// The Bitcoin block the mainnet genesis commits to (specification section
+/// 13). Frozen. Chosen and checked with tools/dev/bitcoin-anchor.ps1.
+pub const MAINNET_LAUNCH_ANCHOR: LaunchAnchor = LaunchAnchor {
+    bitcoin_height: <H>,
+    bitcoin_hash: "<BTC>",
+};
+/// Hash of the mainnet genesis block, as the independent reference
+/// implementation (tools/refimpl) computed it at the freeze.
+pub const MAINNET_GENESIS_HASH: &str = "<G>";
@@ impl ChainParams { fn is_launched @@
-    /// Whether this network exists. False for mainnet until its genesis is
-    /// frozen with a launch anchor. Software must refuse to run a network
-    /// that is not launched (see the module documentation).
+    /// Whether this network exists: for mainnet, whether it carries its
+    /// launch anchor. Software must refuse to run a network that is not
+    /// launched (see the module documentation).
@@ Network::params, the Mainnet arm @@
-            // NOT FROZEN: no launch anchor, placeholder genesis time and
-            // initial difficulty. `is_launched()` is false.
+            // FROZEN: see the module documentation.
             Self::Mainnet => ChainParams {
                 network: self,
                 name: "QUBIQOIN",
                 chain_id: "qubiqoin-mainnet-1",
                 magic: *b"QBQ1",
                 p2p_port: 40333,
                 api_port: 40334,
                 address_hrp: "qbq",
-                genesis_time: MAINNET_PLACEHOLDER_GENESIS_TIME,
+                genesis_time: MAINNET_GENESIS_TIME,
                 genesis_message: GENESIS_MESSAGE,
-                launch_anchor: None,
-                initial_difficulty: MAINNET_PLACEHOLDER_INITIAL_DIFFICULTY,
+                launch_anchor: Some(MAINNET_LAUNCH_ANCHOR),
+                initial_difficulty: MAINNET_INITIAL_DIFFICULTY,
                 pow: PowParams::STANDARD,
@@ mod tests @@
     #[test]
-    fn mainnet_is_not_launched() {
+    fn mainnet_is_frozen() {
         let m = Network::Mainnet.params();
-        assert!(m.launch_anchor.is_none());
-        assert!(!m.is_launched());
-        assert_eq!(m.genesis_time, MAINNET_PLACEHOLDER_GENESIS_TIME);
-        assert_eq!(m.initial_difficulty, MAINNET_PLACEHOLDER_INITIAL_DIFFICULTY);
+        assert_eq!(m.launch_anchor, Some(MAINNET_LAUNCH_ANCHOR));
+        assert!(m.is_launched());
+        assert_eq!(m.genesis_time, MAINNET_GENESIS_TIME);
+        assert_eq!(m.initial_difficulty, MAINNET_INITIAL_DIFFICULTY);
+        assert_eq!(m.validate(), Ok(()));
         assert_eq!(
             m.genesis_message,
             "QUBIQOIN: open money, built to endure. Two post-quantum signatures on every spend."
         );
         assert!(Network::Testnet.params().is_launched());
         assert!(Network::Devnet.params().is_launched());
-        // With an anchor it would count as launched, and the anchor changes
-        // the genesis commitment.
-        let mut launched = m.clone();
-        launched.launch_anchor = Some(LaunchAnchor {
-            bitcoin_height: 900_000,
-            bitcoin_hash: "000000000000000000010538edbfd2d5b809a33dd83f284aeea41c6d0d96968a",
-        });
-        assert!(launched.is_launched());
-        assert_ne!(launched.genesis_prev(), m.genesis_prev());
-        let mut anchor = 900_000u64.to_le_bytes().to_vec();
-        anchor
-            .extend_from_slice(b"000000000000000000010538edbfd2d5b809a33dd83f284aeea41c6d0d96968a");
-        assert_eq!(launched.anchor_bytes(), anchor);
-        assert_eq!(anchor.len(), 72);
-        assert!(m.anchor_bytes().is_empty());
+        // The anchor: a Bitcoin block hash in display order, lower-case hex.
+        let a = MAINNET_LAUNCH_ANCHOR;
+        assert_eq!(a.bitcoin_hash.len(), 64);
+        assert!(a.bitcoin_hash.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')));
+        let mut anchor = a.bitcoin_height.to_le_bytes().to_vec();
+        anchor.extend_from_slice(a.bitcoin_hash.as_bytes());
+        assert_eq!(m.anchor_bytes(), anchor);
+        assert_eq!(anchor.len(), 72);
+        // The genesis block hash the reference implementation computed.
+        assert_eq!(hex::encode(m.genesis_hash()), MAINNET_GENESIS_HASH);
+        // Without its anchor mainnet is not launched, and the anchor is part
+        // of the genesis commitment.
+        let mut unanchored = m.clone();
+        unanchored.launch_anchor = None;
+        assert!(!unanchored.is_launched());
+        assert!(unanchored.anchor_bytes().is_empty());
+        assert_ne!(unanchored.genesis_prev(), m.genesis_prev());
     }
```

`MAINNET_PLACEHOLDER_*` is used nowhere else in Rust (checked on
2026-12-05; `tools/sim/difficulty` has a Python constant of its own that is
not changed). The test compares the Rust genesis hash with the one the
Python reference implementation computed in B.2: two independent
implementations of section 13 must give the same `<G>`.

B.4 The changes that must go into the same commit, because they assert the
unlaunched state or document the values. Each is small; the engineer who
owns the file makes it, or the launch engineer with their agreement:

| File | Now | After the freeze |
|---|---|---|
| `crates/qubiqoin-light/src/headers.rs`, test `a_network_that_has_not_launched_is_refused` (about line 638) | asserts mainnet is not launched | build the refused network as `let mut p = Network::Mainnet.params(); p.launch_anchor = None;` and drop the `assert!(!p.is_launched(), ...)` line |
| `crates/qubiqoin-core/tests/chain_parts/network.rs` (about line 47) | `assert!(!chains[0].params.is_launched());` | `assert!(chains[0].params.is_launched());` |
| `apps/qubiqoind/src/service.rs`, test `mainnet_is_refused_while_it_is_not_launched` (about line 390) | expects `NotLaunched` for mainnet | rename to `mainnet_passes_the_launch_check` and assert that `check_config(&NodeConfig::new(Network::Mainnet))` does not return `StartError::NotLaunched` |
| `apps/qubiqoind/tests/node/cli.rs` (about lines 55 to 67) | runs mainnet and expects "has not been launched" | remove the mainnet cases (mainnet now starts a real node) |
| `apps/qubiqoin-miner/src/cli.rs`, test near line 413 | asserts mainnet is not launched | assert that a mainnet address is accepted |
| `docs/spec/consensus-v1.md`, section 2 table (lines 77 to 83) | `set at freeze` | initial difficulty `6,000,000,000`; genesis time `<T>`; Bitcoin anchor `block <H>, <BTC>`; and the paragraph below it: "Mainnet's initial difficulty, genesis time and Bitcoin anchor were set when genesis was frozen on <FREEZE_DATE> UTC; its genesis block hash is `<G>`. There is no checkpoint at launch." |
| `deploy/packaging/build-packages.sh` (Description, lines 152 to 154), `deploy/packaging/deb/README.Debian` (line 13), `deploy/packaging/tarball/README.txt` (lines 14 to 18), `deploy/packaging/deb/changelog` (top entry) | say the network has not launched | say it has, with the genesis hash; changelog: a `qubiqoin (<V>)` entry dated now, "Mainnet release." These go into the packages that are built in C |
| `deploy/packaging/tests/systemd-run.sh` (line 61), `deploy/docker/tests/compose-node-test.sh` (line 151), `deploy/docker/compose.node.yml` (comment, lines 7 to 10), `deploy/docker/Dockerfile` (comments and the image description label) | expect or state the refusal | the packaging engineer updates them; they are not run by CI and do not block the commit, but must not ship stale text |
| `docs/progress.md` | "mainnet genesis is not frozen and `is_launched()` is false" | the freeze, with `<G>` and `<H>` |

`crates/qubiqoin-client/tests/audit_client.rs` (line 300) passes in both
states and needs no change. `crates/qubiqoin-core/tests/ref_vectors.rs`
keeps passing: its placeholder mainnet vector takes the `else` branch.
Adding the frozen mainnet vector to `docs/spec/vectors/ref-genesis.json`
(`tools/refimpl/gen_vectors.py`) is welcome after the launch and is not a
launch step.

B.5 Format and lint, in a target directory of its own (other engineers'
builds use `$Q\target`):

```powershell
$env:CARGO_TARGET_DIR = "$R\target-test"
cargo fmt --all
cargo fmt --all --check                                                   # exit 0
cargo clippy --release --locked -p qubiqoin-core -p qubiqoin-light -p qubiqoind -p qubiqoin-miner --all-targets -- -D warnings
```

B.6 The tests that decide whether the commit is made (about 10 minutes):

```powershell
cargo test --release --locked -p qubiqoin-core --lib params                # mainnet_is_frozen: Rust genesis = refimpl genesis
cargo test --release --locked -p qubiqoin-core --test ref_vectors
cargo test --release --locked -p qubiqoin-light -p qubiqoin-miner
cargo test --release --locked -p qubiqoind
python -B -m unittest discover -s tools/refimpl/tests -t tools/refimpl
python -B tools/refimpl/gen_vectors.py --check
powershell -NoProfile -ExecutionPolicy Bypass -File $Q\tools\dev\bitcoin-anchor.ps1 -FromParams    # RESULT: AGREED, the frozen anchor
```

Every command exits 0. A failure in a test that asserted the unlaunched
state means a row of B.4 was missed: fix it the same way. Any other failure:
stop (section I.4 applies; nothing is published yet).

B.7 The genesis hash from the actual node program, a third implementation
path (the node builds its genesis block through `qubiqoin-store`):

```powershell
cargo build --release --locked -p qubiqoind
$probe = "$env:TEMP\qbq-genesis-probe"
Remove-Item -Recurse -Force $probe -ErrorAction SilentlyContinue
$p = Start-Process -PassThru -WindowStyle Hidden "$R\target-test\release\qubiqoind.exe" -ArgumentList '--network','mainnet','--data-dir',$probe,'--no-seeds','--listen','127.0.0.1:0','--rpc','127.0.0.1:49334'
Start-Sleep -Seconds 6
Invoke-RestMethod http://127.0.0.1:49334/v1/info | Select-Object network, chain_id, height, genesis
Stop-Process -Id $p.Id
Remove-Item -Recurse -Force $probe
Remove-Item Env:\CARGO_TARGET_DIR
```

`network` is `mainnet`, `height` 0 and `genesis` is `<G>`. If the node
refuses with "has not been launched", the build did not pick up B.3.

B.8 Commit, push and tag. Only the files of B.3 and B.4:

```powershell
git -C $Q status --short                       # exactly the files of B.3 and B.4
git -C $Q add crates/qubiqoin-core/src/params.rs <the files of B.4>
git -C $Q commit -m "Mainnet genesis frozen: Bitcoin block <H>, genesis <first 16 hex digits of G>"
git -C $Q push origin main
git -C $Q tag -a "v$V" -m "QUBIQOIN $V: mainnet. Genesis <G>, Bitcoin anchor <H> <BTC>."
git -C $Q push origin "v$V"
$COMMIT = git -C $Q rev-parse HEAD
Add-Content "$R\launch-record.txt" "freeze commit $COMMIT", "tag v$V"
```

From this moment the genesis is public: anyone can build the node from the
tag and mine. That is intended (a fair launch); it also means the abort
window of section I.4 can close before our own first block.

B.9 In a second console, while C runs: the whole test suite on the tag, and
CI:

```powershell
Set-Location $env:USERPROFILE\OneDrive\Documents\QUBIQOIN
$env:CARGO_TARGET_DIR = 'C:\qbq-release\target-test'
cargo test --release --locked --no-fail-fast --workspace 2>&1 | Tee-Object C:\qbq-release\test-workspace.txt
$LASTEXITCODE                                   # 0
gh run list --repo qubiqoin/qubiqoin --commit (git rev-parse HEAD) --json workflowName,status,conclusion
gh run watch --repo qubiqoin/qubiqoin (gh run list --repo qubiqoin/qubiqoin --commit (git rev-parse HEAD) --json databaseId --jq '.[0].databaseId')
```

Gate before F: both are green. Publishing waits for them.

## C. Build the release files

All builds start from one export of the tag, never from the working tree.
The Linux packages are reproducible byte for byte (`linux-packages.md`,
"Reproducibility"); C.5 checks that again. The Windows programs are not
known to be reproducible (`releases-and-upgrades.md`, section 16); their
hashes are recorded and signed.

C.1 The export, with Unix line endings (the programs embed some text files,
and the Linux build stops on CRLF):

```powershell
git -C $Q -c core.autocrlf=false -c core.eol=lf archive --format=tar -o "$R\src.tar" "v$V"
New-Item -ItemType Directory -Force "$R\src" | Out-Null
tar -xf "$R\src.tar" -C "$R\src"
$EPOCH = git -C $Q log -1 --format=%ct "v$V"
(Get-FileHash "$R\src.tar" -Algorithm SHA256).Hash.ToLower()
Test-Path "$R\src\release-keys\production.pub", "$R\src\release-keys\root.pub", "$R\src\deploy\server\04-node.sh"   # True True True
Add-Content "$R\launch-record.txt" "source export sha256 <the hash above>", "SOURCE_DATE_EPOCH $EPOCH"
```

C.2 Windows programs, in a new console (the variables must not leak into
other builds). The release files are linked with the static C runtime so
that they start on a machine without the Visual C++ runtime, and with
`QUBIQOIN_BUILD_NETWORK=mainnet`, which makes every build that contains the
updater fail unless both public keys are there and the test key feature is
off:

```powershell
$R = 'C:\qbq-release'; $V = '0.1.0'
Set-Location "$R\src"
$env:QUBIQOIN_BUILD_NETWORK = 'mainnet'
$env:RUSTFLAGS = '-C target-feature=+crt-static'
$env:CARGO_TARGET_DIR = "$R\target-win"
cargo build --release --locked -p qubiqoind -p qubiqoin-miner -p qubiqoin-wallet -p qubiqoin-wallet-cli -p qubiqoin-walletd -p qubiqoin-release
$LASTEXITCODE                                   # 0
foreach ($p in 'qubiqoind','qubiqoin-miner','qubiqoin-wallet','qubiqoin-wallet-cli','qubiqoin-walletd','qubiqoin-release') { & "$R\target-win\release\$p.exe" --version }   # each prints 0.1.0
```

C.3 The payload, which is also the portable archive (one file, two uses),
and the installer that carries it. The payload's files are at the top of the
archive, because the wallet starts the DNA and the miner from its own
folder, and the archive has no folders (Windows PowerShell's
`Compress-Archive` writes backslashes in nested names, which the installer
refuses):

```powershell
$pay = "$R\payload"
New-Item -ItemType Directory -Force $pay | Out-Null
foreach ($p in 'qubiqoin-wallet','qubiqoind','qubiqoin-miner','qubiqoin-wallet-cli','qubiqoin-walletd') { Copy-Item "$R\target-win\release\$p.exe" $pay }
Copy-Item "$R\src\LICENSE-MIT", "$R\src\LICENSE-APACHE", "$R\src\NOTICE" $pay
Compress-Archive -Path "$pay\*" -DestinationPath "$R\dist\QUBIQOIN-$V-windows-x64-portable.zip" -CompressionLevel Optimal
$env:QUBIQOIN_SETUP_PAYLOAD = "$R\dist\QUBIQOIN-$V-windows-x64-portable.zip"
cargo build --release --locked -p qubiqoin-setup
cargo test --release --locked -p qubiqoin-setup --test loader    # the installer loads DLLs from System32 only, no C runtime DLL
Copy-Item "$R\target-win\release\qubiqoin-setup.exe" "$R\dist\QUBIQOIN-$V-windows-x64-setup.exe"
& "$R\dist\QUBIQOIN-$V-windows-x64-setup.exe" --help             # prints the usage; exit 0
```

Keep this console open for D.2, step 1, and close it afterwards, so that
its variables do not reach other builds. The third-party licence texts are
not in the payload yet (audit finding QBQ-S-18, `docs/third-party-licenses.md`); section
10, question 9.

C.4 Linux: the .deb and the .tar.gz, in Docker from the export. The node
carries the production trust root (section 10, question 6: yes): the
Dockerfile patch of section 12.3 is in the repository since 2026-12-05, and
`$common` passes `QUBIQOIN_BUILD_NETWORK=mainnet`, so the build fails if
the export has no `release-keys\production.pub` and `root.pub` (D.1):

```powershell
Set-Location "$R\src"
$COMMIT = git -C $Q rev-parse "v$V^{commit}"
$common = '--progress=plain','-f','deploy/docker/Dockerfile','--build-arg','CARGO_BUILD_JOBS=12',
          '--build-arg',"SOURCE_DATE_EPOCH=$EPOCH",'--build-arg',"VCS_REF=$COMMIT",
          '--build-arg','QUBIQOIN_BUILD_NETWORK=mainnet'
docker build @common --target dist --output "type=local,dest=$R\linux1" .
$LASTEXITCODE                                   # 0
Get-ChildItem "$R\linux1"                       # qubiqoin_0.1.0_amd64.deb, qubiqoin-0.1.0-linux-x86_64.tar.gz, SHA256SUMS, SHA256SUMS.binaries
```

C.5 The same build again, from nothing, in the launch console (about 4
minutes; C.6 runs meanwhile in another console); the hashes must be
identical:

```powershell
docker build @common --no-cache --target dist --output "type=local,dest=$R\linux2" .
Compare-Object (Get-Content "$R\linux1\SHA256SUMS") (Get-Content "$R\linux2\SHA256SUMS")                   # no output
Compare-Object (Get-Content "$R\linux1\SHA256SUMS.binaries") (Get-Content "$R\linux2\SHA256SUMS.binaries") # no output
```

A difference is not a reason to abort the launch, but it is recorded and the
release notes then do not claim reproducibility.

C.6 Hive OS (the miner built against Ubuntu 20.04's C library), in Git Bash,
from a new PowerShell console:

```powershell
$V = '0.1.0'
$EPOCH = git -C $env:USERPROFILE\OneDrive\Documents\QUBIQOIN log -1 --format=%ct "v$V"
& 'C:\Program Files\Git\bin\bash.exe' -c "cd /c/qbq-release/src && CARGO_BUILD_JOBS=12 SOURCE_DATE_EPOCH=$EPOCH integrations/hiveos/build-package.sh $V /c/qbq-release/hiveos /c/qbq-release/src"
$LASTEXITCODE                                   # 0; it ends with "qubiqoin-0.1.0.tar.gz: OK"
```

C.7 The release folder and the checksums. The Linux archive and the Hive OS
package keep the names their build scripts give them; the manifest names
their platforms explicitly (E.2):

```powershell
Copy-Item "$R\linux1\qubiqoin_${V}_amd64.deb", "$R\linux1\qubiqoin-$V-linux-x86_64.tar.gz" "$R\dist\"
Copy-Item "$R\hiveos\qubiqoin-$V.tar.gz" "$R\dist\"
Get-ChildItem "$R\dist" | Select-Object Name, Length      # exactly the five release files
$qr = "$R\target-win\release\qubiqoin-release.exe"
& $qr sums "$R\dist"                                      # writes dist\SHA256SUMS (for people; not signed)
Get-Content "$R\dist\SHA256SUMS" | Add-Content "$R\launch-record.txt"
```

## D. The public keys and the production trust root

D.1 **Before the preflight** (0.4): the two public files go from the owner's
secrets folder into the repository and are committed. The owner, or the
launch engineer at the owner's machine, in the launch console:

```powershell
New-Item -ItemType Directory -Force "$Q\release-keys" | Out-Null
Copy-Item "$S\release-keys\production.pub", "$S\release-keys\root.pub" "$Q\release-keys\"
git -C $Q status --short release-keys          # exactly: ?? release-keys/   (two files, both .pub)
Get-ChildItem "$Q\release-keys"                 # production.pub and root.pub, 5315 or 5316 bytes each, nothing else
$tool = "$env:TEMP\qbq-preflight-target\release\qubiqoin-release.exe"    # built by the preflight
& $tool fingerprint --public "$Q\release-keys\production.pub"   # must print 1de4acaa6d0d2c0021239f66c3c65b699470834459faf6b05b3ed4a7e5040009
& $tool fingerprint --public "$Q\release-keys\root.pub"         # must print ac231b944eeeb45f7aa67b7f74c8b4c94fa7fd97b5f4dde700950d025fc06f94
git -C $Q add release-keys/production.pub release-keys/root.pub
git -C $Q commit -m "Release keys: public halves of the release key and the root key"
$env:QUBIQOIN_BUILD_NETWORK = 'mainnet'
cargo test --release --locked -p qubiqoin-update --target-dir "$env:TEMP\qbq-keys-target"   # the_build_matches_the_key_file passes
Remove-Item Env:\QUBIQOIN_BUILD_NETWORK
git -C $Q push origin main
```

A fingerprint that differs from the published one: stop, do not commit; the
owner finds out which file was copied. Only `.pub` files are ever copied;
nothing else from the secrets folder enters the repository. A separate
target directory is used, so no `cargo clean` is needed in anybody's tree.

D.2 **After C**: the programs carry exactly these keys and this genesis. No
program prints the fingerprint of its compiled-in key, so this is checked
three ways.

1. The trust-root test, in the Windows build console of C.2 (same
   variables, so the same build):

   ```powershell
   cargo test --release --locked -p qubiqoin-update     # the_build_matches_the_key_file, against release-keys\ of the export
   ```

2. The key bundles are inside the programs, byte for byte (the build embeds
   the 2657-byte bundles). In the launch console:

   ```powershell
   New-Item -ItemType Directory -Force "$R\check\linux-bin" | Out-Null
   tar -xzf "$R\dist\qubiqoin-$V-linux-x86_64.tar.gz" -C "$R\check\linux-bin"
   $latin1 = [Text.Encoding]::GetEncoding(28591)
   foreach ($k in 'production', 'root') {
       $hex = ([IO.File]::ReadAllText("$R\src\release-keys\$k.pub")).Trim()
       $bundle = [byte[]]::new($hex.Length / 2)
       for ($i = 0; $i -lt $bundle.Length; $i++) { $bundle[$i] = [Convert]::ToByte($hex.Substring(2 * $i, 2), 16) }
       $needle = $latin1.GetString($bundle)
       foreach ($exe in "$R\target-win\release\qubiqoin-wallet.exe", "$R\target-win\release\qubiqoind.exe", "$R\check\linux-bin\qubiqoin-$V-linux-x86_64\qubiqoind") {
           $found = $latin1.GetString([IO.File]::ReadAllBytes($exe)).IndexOf($needle, [StringComparison]::Ordinal) -ge 0
           '{0,-11} {1,-8} {2}' -f $k, $(if ($found) { 'EMBEDDED' } else { 'MISSING' }), $exe
       }
   }
   ```

   Required: `EMBEDDED` for both keys in `qubiqoin-wallet.exe` (it updates
   itself) and in the Windows `qubiqoind.exe`. For the Linux `qubiqoind`,
   `EMBEDDED` if the Dockerfile patch of section 12.3 was applied, `MISSING`
   otherwise (section 10, question 6).

3. The fingerprints of the files that were built in, with the tool of the
   release build:

   ```powershell
   & $qr fingerprint --public "$R\src\release-keys\production.pub"   # 1de4acaa...e5040009
   & $qr fingerprint --public "$R\src\release-keys\root.pub"         # ac231b94...5fc06f94
   ```

4. The genesis inside the release programs: the probe of B.7 with
   `"$R\target-win\release\qubiqoind.exe"` and, for Linux, in Docker:

   ```powershell
   docker run --rm -v "${R}\check\linux-bin:/b:ro" debian:bookworm sh -c "apt-get update -qq >/dev/null && apt-get install -y -qq curl >/dev/null && (/b/qubiqoin-$V-linux-x86_64/qubiqoind --network mainnet --data-dir /tmp/p --no-seeds --listen 127.0.0.1:0 --rpc 127.0.0.1:49334 >/tmp/log 2>&1 &) && sleep 6 && curl -s http://127.0.0.1:49334/v1/info"
   ```

   Both probes report `network` mainnet, `height` 0 and `genesis` `<G>`.
   The node's own start line (`qubiqoind ready api=... p2p=...`) does not
   name the genesis, so the API is asked.

5. Microsoft Defender finds nothing in any Windows file. On 2026-12-05 it
   removed a devnet 1.0.1 `qubiqoind.exe` as `Trojan:Win32/Bearfoos.A!ml`
   (a machine-learning verdict on one unsigned build; the 1.0.0 build of
   the same code was clean), and killed the running node
   (`docs/evidence/devnet-soak-2026-12-05.md`, D-1):

   ```powershell
   $mp = "$env:ProgramFiles\Windows Defender\MpCmdRun.exe"
   & $mp -SignatureUpdate
   foreach ($f in @(Get-ChildItem "$R\target-win\release\qubiqoin*.exe") + @(Get-ChildItem "$R\dist\*windows*")) {
       & $mp -Scan -ScanType 3 -File $f.FullName -DisableRemediation; "$($f.Name): status $LASTEXITCODE"
   }
   ```

   Required: status 0 and "found no threats" for every file. A file that is
   flagged is not published: submit it at
   <https://www.microsoft.com/wdsi/filesubmission> as a software developer
   and wait for the verdict to be cleared, or rebuild. `launch.ps1` does
   this in its `verify` step.

## E. The manifest and its signature

The format is manifest format 4 (`releases-and-upgrades.md`, section 3):
product `wallet` (the only one; the tool writes it), channel `stable`
(derived from a version without a pre-release part), an issue time, a
lifetime and a staged rollout (section 20 of the specification). The
command line of E.2 is unchanged: without `--rollout` the tool writes the
default rollout from the issue time (for a release that is not mandatory
1 % at once, everybody after 12 hours). For this first release it has no
effect (no installation runs an older version), and it prints no warning.
`sign` refuses a format-3 manifest.

E.1 The sequence number: one above the last mainnet line of the signing log,
or 1 if there is none. The log is not secret; the owner reads it:

```powershell
Select-String -LiteralPath "$S\release-keys\qubiqoin-release.secret.signing-log" -Pattern '^manifest mainnet ' -ErrorAction SilentlyContinue | Select-Object -Last 1
```

No line (or no file): the sequence is `1`. Otherwise the number after
`mainnet` plus one. Never lower, never reused.

E.2 The manifest (issue time: now; lifetime 30 days):

```powershell
& $qr manifest `
  --version $V `
  --network mainnet `
  --mandatory false `
  --notes-url "https://github.com/qubiqoin/qubiqoin/releases/tag/v$V" `
  --min-supported $V `
  --sequence 1 `
  --lifetime-days 30 `
  --out "$R\dist\qubiqoin-mainnet.manifest" `
  "$R\dist\QUBIQOIN-$V-windows-x64-setup.exe" `
  "$R\dist\QUBIQOIN-$V-windows-x64-portable.zip" `
  "$R\dist\qubiqoin_${V}_amd64.deb" `
  "linux-x64-tar=$R\dist\qubiqoin-$V-linux-x86_64.tar.gz" `
  "hiveos-x64=$R\dist\qubiqoin-$V.tar.gz"
$LASTEXITCODE                                   # 0
```

E.3 Read what it printed, and compare: network `mainnet`; version `0.1.0`;
product `wallet`; channel `stable`; min_supported `0.1.0`; mandatory
`false`; sequence as in E.1; created within a minute of now; expires 30 days
later; `format 4`; `rollout staged from` the issue time, six `step` lines
from `1 %` at 0 s to `100 %` after 12 h; five files, one per platform 1 to 5, with the names and sizes of
`dist`. Any `qubiqoin-release: warning:` line is read and understood before
going on. Record the expiry date and put "re-issue the mainnet manifest"
into the calendar for 20 days from now (`release-signing.md`, section 8).

E.4 **Signing. The owner does this step.** The tool asks for the release
key's passphrase on the console and nowhere else: after it has checked the
manifest and the signing log it prints, on the console,

```text
Passphrase of the release key in $env:USERPROFILE\QUBIQOIN-secrets\release-keys\qubiqoin-release.secret:
```

and reads the answer from the console without showing it. It refuses a
pipe or a redirection, and it has no option or environment variable for a
passphrase. There are two ways to give it the passphrase; both keep it off
command lines, out of the environment and out of every log:

- **Way 1, by hand.** The owner opens a new PowerShell window from the Start
  menu (not from a script, not over a remote session) and types:

  ```powershell
  C:\qbq-release\target-win\release\qubiqoin-release.exe sign `
    --secret $env:USERPROFILE\QUBIQOIN-secrets\release-keys\qubiqoin-release.secret `
    --manifest C:\qbq-release\dist\qubiqoin-mainnet.manifest `
    --out C:\qbq-release\dist\qubiqoin-mainnet.manifest.sig
  ```

  At the prompt the owner types the passphrase from the sheet or from
  `passphrases.txt` opened by the owner, by typing, never by copy and paste
  (Windows keeps clipboard history and may synchronise it), and presses
  Enter.

- **Way 2, in the style of `tools\dev\key-ceremony.ps1`.** The owner keeps
  the passphrases in `$env:USERPROFILE\QUBIQOIN-secrets\release-keys\passphrases.txt`
  (the simplified ceremony). The script of section 12.1, saved by the owner
  as `C:\qbq-release\sign-release.ps1`, reads that one line into memory,
  types it into **its own** console's input buffer with
  `WriteConsoleInput` exactly as the ceremony script did, runs `sign`,
  empties the input buffer, and writes only the tool's own output (which
  contains no secret) to `C:\qbq-release\sign-result.txt`. The owner starts
  it in its own window:

  ```powershell
  Start-Process powershell -ArgumentList '-NoProfile','-ExecutionPolicy','Bypass','-File','C:\qbq-release\sign-release.ps1'
  ```

  and then reads `C:\qbq-release\sign-result.txt`.

Either way the tool signs, verifies its own signature, appends a line to the
signing log and writes `qubiqoin-mainnet.manifest.sig` (34,419 bytes). It
prints the manifest again and the fingerprint of the key it used, which must
be `1de4acaa6d0d2c0021239f66c3c65b699470834459faf6b05b3ed4a7e5040009`. A wrong
passphrase signs and logs nothing; run it again.

E.5 Verify with the public key from the export, not from the secrets folder:

```powershell
& $qr verify `
  --public "$R\src\release-keys\production.pub" `
  --expect-fingerprint $FP_RELEASE `
  --manifest "$R\dist\qubiqoin-mainnet.manifest" `
  --sig "$R\dist\qubiqoin-mainnet.manifest.sig" `
  --asset "$R\dist\QUBIQOIN-$V-windows-x64-setup.exe" `
  --asset "$R\dist\QUBIQOIN-$V-windows-x64-portable.zip" `
  --asset "$R\dist\qubiqoin_${V}_amd64.deb" `
  --asset "$R\dist\qubiqoin-$V-linux-x86_64.tar.gz" `
  --asset "$R\dist\qubiqoin-$V.tar.gz"
$LASTEXITCODE                                   # 0; an OK: line for the signature and for every file; no NOTE: line
(Get-Item "$R\dist\qubiqoin-mainnet.manifest.sig").Length    # 34419
```

E.6 The owner copies the signing log to the offline media next to the key
file, if the full ceremony's media are in use (`key-ceremony.md`,
section 5). It holds nothing secret.

## F. Publishing

Release files first, manifest and signature last, so that no wallet sees a
manifest whose files are missing (`release-signing.md`, section 6). There are
no per-file signatures: the one signature covers the manifest, and the
manifest carries every file's exact name, length, SHA-256 and SHA3-256.

Gate: B.9 green (full test suite and CI on the tag), C.5 compared, D.2 and
E.5 passed.

F.1 Release notes, from the template of section 12.5, saved as
`$R\RELEASE-NOTES.md` with every placeholder filled.

F.2 The GitHub release as a draft, with the files and the checksums
(`--verify-tag` refuses if the tag was not pushed):

```powershell
gh release create "v$V" --repo qubiqoin/qubiqoin --draft --verify-tag `
  --title "QUBIQOIN $V (mainnet)" --notes-file "$R\RELEASE-NOTES.md" `
  "$R\dist\QUBIQOIN-$V-windows-x64-setup.exe" `
  "$R\dist\QUBIQOIN-$V-windows-x64-portable.zip" `
  "$R\dist\qubiqoin_${V}_amd64.deb" `
  "$R\dist\qubiqoin-$V-linux-x86_64.tar.gz" `
  "$R\dist\qubiqoin-$V.tar.gz" `
  "$R\dist\SHA256SUMS"
```

F.3 Then the manifest and its signature, then publish:

```powershell
gh release upload "v$V" --repo qubiqoin/qubiqoin "$R\dist\qubiqoin-mainnet.manifest" "$R\dist\qubiqoin-mainnet.manifest.sig"
gh release view "v$V" --repo qubiqoin/qubiqoin --json assets --jq '.assets[] | [.name, .size] | @tsv'    # 8 files, sizes as in dist
gh release edit "v$V" --repo qubiqoin/qubiqoin --draft=false --latest
```

The updater reads non-draft releases only, so nothing is offered before the
last command. Record the publication time.

F.4 Download everything back from GitHub and verify it as a user would:

```powershell
gh release download "v$V" --repo qubiqoin/qubiqoin --dir "$R\check\github"
Push-Location "$R\check\github"
& $qr verify --public "$Q\release-keys\production.pub" --expect-fingerprint $FP_RELEASE `
  --manifest qubiqoin-mainnet.manifest --sig qubiqoin-mainnet.manifest.sig `
  --asset "QUBIQOIN-$V-windows-x64-setup.exe" --asset "QUBIQOIN-$V-windows-x64-portable.zip" `
  --asset "qubiqoin_${V}_amd64.deb" --asset "qubiqoin-$V-linux-x86_64.tar.gz" --asset "qubiqoin-$V.tar.gz"
Pop-Location
```

F.5 The API the updater uses sees it:

```powershell
(Invoke-RestMethod 'https://api.github.com/repos/qubiqoin/qubiqoin/releases?per_page=5')[0] | Select-Object tag_name, draft, @{n='assets';e={$_.assets.name -join ', '}}
```

`tag_name` `v0.1.0`, `draft` False, the manifest and `.sig` among the assets.

**Now run section G**, then continue with F.6.

F.6 DNS, in Cloudflare (dashboard, or the Cloudflare tools of the IDE). Both
records are **proxied** (orange cloud), TTL Auto, pointing to the address of
`qbq-seed1` (`ssh -G qbq-seed1 | Select-String '^hostname '`):

| Zone | Name | Type | Proxy | For |
|---|---|---|---|---|
| `qubiqoin.org` | `updates` | A | proxied | the updater's second source |
| `qubiqoin.com` | `api` | A | proxied | the explorer and the site's live data (G.2) |

Both records exist since 2026-12-05.

The origin certificate already covers `*.qubiqoin.org` and `*.qubiqoin.com`
and Authenticated Origin Pulls is on for both zones
(`docs/evidence/seed-rehearsal.md`, section 4). "Browser Cache TTL: Respect
existing headers" (`cloudflare-dns.md`, section 5). Check:
`Resolve-DnsName updates.qubiqoin.org -Type A -DnsOnly` answers (Cloudflare
addresses, not the origin's).

F.7 The update mirror: what the updater requests. From
`crates/qubiqoin-update/src/source.rs` (`MIRROR_HOST`):

| URL | Server file |
|---|---|
| `https://updates.qubiqoin.org/mainnet/latest.manifest` | `/var/www/qubiqoin-updates/mainnet/latest.manifest` |
| `https://updates.qubiqoin.org/mainnet/latest.manifest.sig` | `/var/www/qubiqoin-updates/mainnet/latest.manifest.sig` |
| `https://updates.qubiqoin.org/mainnet/<version>/<name>` | `/var/www/qubiqoin-updates/mainnet/<version>/<name>` |
| `https://updates.qubiqoin.org/qubiqoin-release-key.rotation` and `.sig` | `/var/www/qubiqoin-updates/qubiqoin-release-key.rotation` and `.sig` (only after a key rotation; a 404 is the normal state) |

The mirror is not under `/var/www/qubiqoin`: `deploy/server/03-web.sh`
replaces that directory as a whole on every site deployment. It is on the
seed host because no other host exists; section 10, question 7.

Since 2026-12-05 the repository's `deploy/caddy/Caddyfile` already holds
the `api.qubiqoin.com` block (adapted from
`deploy/caddy/api.Caddyfile.snippet`) and the `updates.qubiqoin.org` block
of 12.4, and it is the Caddyfile deployed on the host. Do not append the
snippet or 12.4 to it again: a second block for the same host does not
validate. `$R\Caddyfile` is a copy of it:

```powershell
[IO.File]::WriteAllText("$R\Caddyfile", ([IO.File]::ReadAllText("$Q\deploy\caddy\Caddyfile") -replace "`r`n", "`n"))
```

It is installed in F.10 together with the launched site, by `03-web.sh`,
which validates it before it replaces the running one and creates
`/var/www/qubiqoin-updates` (root, 755) if it is missing.

F.8 The mirror's files (release files first, manifest last; each rename is
atomic):

```powershell
ssh -n qbq-seed1 "install -d -m 755 /var/www/qubiqoin-updates/mainnet/$V"
scp "$R\dist\QUBIQOIN-$V-windows-x64-setup.exe" "$R\dist\QUBIQOIN-$V-windows-x64-portable.zip" "$R\dist\qubiqoin_${V}_amd64.deb" "$R\dist\qubiqoin-$V-linux-x86_64.tar.gz" "$R\dist\qubiqoin-$V.tar.gz" "qbq-seed1:/var/www/qubiqoin-updates/mainnet/$V/"
ssh -n qbq-seed1 "cd /var/www/qubiqoin-updates/mainnet/$V && chmod 644 * && sha256sum *"
Get-Content "$R\dist\SHA256SUMS"                # the same five lines
scp "$R\dist\qubiqoin-mainnet.manifest" "qbq-seed1:/var/www/qubiqoin-updates/mainnet/latest.manifest.new"
scp "$R\dist\qubiqoin-mainnet.manifest.sig" "qbq-seed1:/var/www/qubiqoin-updates/mainnet/latest.manifest.sig.new"
ssh -n qbq-seed1 "cd /var/www/qubiqoin-updates/mainnet && chmod 644 latest.manifest.new latest.manifest.sig.new && mv -f latest.manifest.sig.new latest.manifest.sig && mv -f latest.manifest.new latest.manifest && ls -l"
```

F.9 The website, switched to launched with the release listed.

1. `website/release.py` reads manifest format 3: the patch of section 12.2
   was applied to `website/release.py` and `website/tests/test_release.py`
   and committed on 2026-12-05. The download page also shows the date
   until which the manifest is valid (`expires_date`).
2. The state flag is the build option `--launched` of `website/build.py`
   (it sets `launch_state`, the pre-launch band and texts, and `config.js`
   `launched: true`). The download page lists files only from
   `website/data/release/qubiqoin-mainnet.manifest` with its `.sig`, after
   `qubiqoin-release verify` with `release-keys/production.pub` (the tool is
   looked for in `target\release\` of the repository).

```powershell
Set-Location $Q
New-Item -ItemType Directory -Force "$Q\website\data\release" | Out-Null
Copy-Item "$R\dist\qubiqoin-mainnet.manifest", "$R\dist\qubiqoin-mainnet.manifest.sig" "$Q\website\data\release\"
cargo build --release --locked -p qubiqoin-release            # in $Q, so that website\build.py finds target\release\qubiqoin-release.exe
python website\build.py --launched                             # its last line: "state: launched | release: 0.1.0 ..."
python website\dev\check.py                                    # 0 problems
tar -czf "$R\qubiqoin-sites.tar.gz" -C "$Q\website\dist" com org
```

Open `website\dist\org\download\index.html` (or the page the build names for
downloads) and compare the version, every file name, size, SHA-256 and
SHA3-256 with `dist`, and the release key fingerprint with `$FP_RELEASE`.

F.10 Install site and Caddyfile on the host (the script validates the
Caddyfile and swaps the site in only if everything is in order):

```powershell
scp "$R\qubiqoin-sites.tar.gz" "$R\Caddyfile" qbq-seed1:/root/
Get-Content "$Q\deploy\server\03-web.sh" -Raw | ssh qbq-seed1 "tr -d '\r' | bash -s -- /root/qubiqoin-sites.tar.gz /root/Caddyfile"
$LASTEXITCODE                                   # 0
curl.exe -s -o NUL -w "%{http_code}`n" https://qubiqoin.com/          # 200
curl.exe -s -o NUL -w "%{http_code}`n" https://qubiqoin.org/          # 200
curl.exe -fsS -o "$R\check\mirror.manifest" https://updates.qubiqoin.org/mainnet/latest.manifest
curl.exe -fsS -o "$R\check\mirror.manifest.sig" https://updates.qubiqoin.org/mainnet/latest.manifest.sig
curl.exe -fsS -o "$R\check\mirror-setup.exe" "https://updates.qubiqoin.org/mainnet/$V/QUBIQOIN-$V-windows-x64-setup.exe"
curl.exe -s -o NUL -w "%{http_code}`n" https://updates.qubiqoin.org/qubiqoin-release-key.rotation   # 404 (no rotation yet)
curl.exe -s -o NUL -w "%{http_code}`n" https://updates.qubiqoin.org/mainnet/                        # 404 (no listing)
Compare-Object ([IO.File]::ReadAllBytes("$R\check\mirror.manifest")) ([IO.File]::ReadAllBytes("$R\dist\qubiqoin-mainnet.manifest"))   # no output
& $qr verify --public "$Q\release-keys\production.pub" --expect-fingerprint $FP_RELEASE --manifest "$R\check\mirror.manifest" --sig "$R\check\mirror.manifest.sig"
(Get-FileHash "$R\check\mirror-setup.exe" -Algorithm SHA256).Hash.ToLower()   # as in SHA256SUMS
```

If the API block was included: the checks at the end of
`deploy/caddy/api.Caddyfile.snippet`, starting with
`curl.exe -s https://api.qubiqoin.com/v1/info` (200, `"network":"mainnet"`,
`"public_api":true`), and `https://qubiqoin.com/explorer/` in a browser.

F.11 After the first block (H.7): the README and the record. The README is
edited by another engineer; these are the two replacements (the second line
carries the marker `LAUNCH: replace this sentence at mainnet launch`):

```text
line 10, replace with:
  <img alt="Status: mainnet launched" src="https://img.shields.io/badge/status-mainnet%20launched-15803d?style=flat-square">

lines 39 to 43 (the IMPORTANT block), replace with:
> [!IMPORTANT]
> **Status: mainnet launched on <FREEZE_DATE> UTC.** Genesis block `<G>`, anchored to Bitcoin block <H> (`<BTC>`). Release [v<V>](https://github.com/qubiqoin/qubiqoin/releases/tag/v<V>). Release key fingerprint `1de4acaa6d0d2c0021239f66c3c65b699470834459faf6b05b3ed4a7e5040009`, root key fingerprint `ac231b944eeeb45f7aa67b7f74c8b4c94fa7fd97b5f4dde700950d025fc06f94`.
> QUBIQOIN is **internally reviewed, not independently audited**.
```

Commit it together with `website/data/release/` and the launch record copied
to `docs/evidence/mainnet-launch-record.md` (values only, no secrets):
`git add README.md website/data/release docs/evidence/mainnet-launch-record.md`,
`git commit -m "Mainnet launched: release v<V>, genesis <G16>"`, `git push`.
Publish both fingerprints in the other places of `key-ceremony.md`,
section 7 (site download and security pages are built from the key file;
the release notes carry them; one independent channel).

## G. The seed DNA

The procedure rehearsed on devnet, `docs/evidence/seed-rehearsal.md`
("The mainnet deployment, following this rehearsal"), with the released
.deb.

G.1 Snapshot of the host before the change (`docs/progress.md` lists it as
BLOCKED). The host is `srv2049689` at the provider (Hostinger VPS). Take it
in hPanel, VPS, Snapshots, or with the Hostinger VPS tools
(`vps_snapshots_create`); the provider keeps one snapshot per VPS and a new
one replaces the previous, so confirm with the owner first.

G.2 **`--public-api` (settled 2026-12-05).** The API proxy in front of
this node (the `api.qubiqoin.com` block of `deploy/caddy/Caddyfile`) expects
the node to run with `--public-api`. `04-node.sh` adds
`--public-api --trusted-proxy 127.0.0.1` to `QUBIQOIN_EXTRA_ARGS` when it
runs with `PUBLIC_API=on` in its environment; the default (off) is the
ordinary node every other operator runs. With it on, the archive-mode check
reads `/v1/info` (`/v1/node/self` is turned off) and two more checks
confirm the public mode. Do not edit `/etc/qubiqoin/qubiqoind.env` by hand:
`04-node.sh` rewrites it on every run, so every later run for seed1
(G.5, updates by hand) must pass `PUBLIC_API=on` again, or the node
restarts without it.

G.3 Install from the file published on GitHub (the one users get):

```powershell
$deb = "$R\check\github\qubiqoin_${V}_amd64.deb"
$DEB_SHA = (Get-FileHash $deb -Algorithm SHA256).Hash.ToLower()
Select-String -LiteralPath "$R\dist\SHA256SUMS" -SimpleMatch $DEB_SHA      # the .deb line: the same hash
scp $deb "qbq-seed1:/root/qubiqoin_${V}_amd64.deb"
Get-Content "$Q\deploy\server\04-node.sh" -Raw | ssh qbq-seed1 "tr -d '\r' | PUBLIC_API=on bash -s -- /root/qubiqoin_${V}_amd64.deb mainnet $DEB_SHA"
$LASTEXITCODE                                   # 0
```

Expected: apt upgrades the rehearsal build of 0.1.0 that is still
installed (only for the same version does the script print "another build
of the same version is installed: reinstalling from this package"), the
package line with `$DEB_SHA`, "qubiqoind $V, network mainnet: launched;
P2P 40333, API 127.0.0.1:40334", "public API mode: --public-api
--trusted-proxy 127.0.0.1", "starting qubiqoind.service", and no `FAIL`
line; among the `ok` lines "the node serves the public API only
(--public-api)" and "/v1/node/self is turned off". `04-node.sh` opens 40333/tcp in ufw itself
(`ufw allow 40333/tcp comment "qubiqoin p2p (mainnet)"`) and removes any rule
for an API port.

G.4 From outside:

```powershell
$ip = ((ssh -G qbq-seed1) | Select-String '^hostname ').ToString().Split(' ')[1]
(Test-NetConnection seed1.qubiqoin.com -Port 40333).TcpTestSucceeded     # True
(Test-NetConnection $ip -Port 40334 -WarningAction SilentlyContinue).TcpTestSucceeded   # False
ssh -n qbq-seed1 'curl -s http://127.0.0.1:40334/v1/info'                # "network":"mainnet", "height":0, "genesis":"<G>", "public_api":true
ssh -n qbq-seed1 'ufw status | grep -E "^Status|40333"'                  # active; 40333/tcp ALLOW (v4 and v6)
curl.exe -s https://api.qubiqoin.com/v1/info                             # the same through Cloudflare and Caddy: 200, "public_api":true
```

G.5 Idempotency: run the command of G.3 again (with `PUBLIC_API=on`); it
must say "nothing changed: qubiqoind.service keeps running" with the same
process.

## H. The first block

The owner's wallets are made with the released wallet, from the installed
release, here, on this machine. Their recovery phrases are written by the
wallet program straight into files in `$env:USERPROFILE\QUBIQOIN-secrets\wallets\`
and are never shown on a screen, printed, typed into a command line or put
into an environment variable.

H.1 Install the release as a user would (silent install, per-user):

```powershell
& "$R\check\github\QUBIQOIN-$V-windows-x64-setup.exe" --silent
$LASTEXITCODE                                   # 0
Get-Content "$env:TEMP\qubiqoin-setup.log"      # "ok <folder>"
$P = "$env:LOCALAPPDATA\Programs\QUBIQOIN"
& "$P\qubiqoind.exe" --version; & "$P\qubiqoin-miner.exe" --version; & "$P\qubiqoin-wallet-cli.exe" --version
```

H.2 The wallets. **The owner** opens a new PowerShell window from the Start
menu (the wallet password is typed there, at the program's prompt; never
use `QUBIQOIN_WALLET_PASSWORD` for these wallets):

```powershell
$P = "$env:LOCALAPPDATA\Programs\QUBIQOIN"
$W = "$env:USERPROFILE\QUBIQOIN-secrets\wallets"
New-Item -ItemType Directory -Force $W | Out-Null
(Resolve-Path $W).Path                          # must not contain OneDrive, Dropbox, Google Drive or iCloud
& "$P\qubiqoin-wallet-cli.exe" --network mainnet --wallet "$W\mining.qbq" --offline new --birthday 0 --phrase-out "$W\mining.phrase.txt"
& "$P\qubiqoin-wallet-cli.exe" --network mainnet --wallet "$W\dna.qbq"    --offline new --birthday 0 --phrase-out "$W\dna.phrase.txt"
Get-ChildItem $W | Select-Object Name, Length   # four files; the phrase files are not opened here
```

`--phrase-out` writes the phrase to a new file readable by the owner only,
instead of showing it. `--offline --birthday 0` makes the wallet without a
node and scans from the genesis. Each `new` asks for the new wallet's
password on the console.

H.3 In the owner's window of H.2: prove that each phrase file restores its
wallet, without showing the phrase. Restore into a scratch wallet (it asks
for a password for the scratch copy) and compare the mining addresses
(addresses are public):

```powershell
foreach ($n in 'mining', 'dna') {
    $tmp = "$env:TEMP\qbq-restore-$n.qbq"
    & "$P\qubiqoin-wallet-cli.exe" --network mainnet --wallet $tmp --offline restore --phrase-file "$W\$n.phrase.txt" --birthday 0
    $a = & "$P\qubiqoin-wallet-cli.exe" --network mainnet --wallet "$W\$n.qbq" --offline --json mining-address
    $b = & "$P\qubiqoin-wallet-cli.exe" --network mainnet --wallet $tmp --offline --json mining-address
    "$n restored: $($a -eq $b)"                  # True
    Remove-Item $tmp, "$tmp.*" -ErrorAction SilentlyContinue
}
& "$P\qubiqoin-wallet-cli.exe" --network mainnet --wallet "$W\mining.qbq" --offline --json mining-address
```

The last line prints `{"address":"qbq1..."}`. The owner writes that address
(public) into the file the miner reads:

```powershell
Set-Content -NoNewline -Encoding ascii "$W\mining-address.txt" '<the qbq1... address printed above>'
```

Then the owner copies the whole `wallets` folder to the two offline media
(`key-ceremony.md`, section 5) or the place the owner keeps backups, and
notes each wallet's password where the owner keeps passphrases. Nothing of
this goes into the repository, a chat or this document.

H.4 The owner's node, in its own window, connected to the seed:

```powershell
Start-Process powershell -ArgumentList '-NoExit','-Command',"& '$env:LOCALAPPDATA\Programs\QUBIQOIN\qubiqoind.exe' --network mainnet --mode archive --peer seed1.qubiqoin.com:40333"
Start-Sleep -Seconds 10
Invoke-RestMethod http://127.0.0.1:40334/v1/info | Select-Object network, height, genesis, peers, synced
```

`network` mainnet, `height` 0, `genesis` `<G>`, `peers` at least 1 (the
seed). If Windows asks whether `qubiqoind` may accept connections, allowing
private and public networks is fine; outbound to the seed works either way.

H.5 The miner, in its own window (CUDA on the RTX 4090; `--backend auto`
also works):

```powershell
Start-Process powershell -ArgumentList '-NoExit','-Command',"& '$env:LOCALAPPDATA\Programs\QUBIQOIN\qubiqoin-miner.exe' --node http://127.0.0.1:40334 --address-file '$env:USERPROFILE\QUBIQOIN-secrets\wallets\mining-address.txt' --backend cuda"
```

The miner builds the 2 GiB dataset of epoch 0 first (about a minute), then
reports its hashrate every 10 seconds. At the initial difficulty of
6,000,000,000 one RTX 4090 (about 34 MH/s measured) needs about 3 minutes
per block on average; the first block can take 10 minutes without anything
being wrong.

H.6 The first block. Record its time and hash:

```powershell
$l = Invoke-RestMethod http://127.0.0.1:40334/v1/info
$h1 = Invoke-RestMethod http://127.0.0.1:40334/v1/header/1
"height $($l.height) tip $($l.tip) block1 time $($h1.timestamp) (genesis time <T>)"
Add-Content "$R\launch-record.txt" "block 1: $($h1 | ConvertTo-Json -Compress)"
```

H.7 What must hold, each checked:

| Check | Command | Required |
|---|---|---|
| The seed follows | `ssh -n qbq-seed1 'curl -s http://127.0.0.1:40334/v1/info'` | same `height` and `tip` as the local node within a few seconds |
| Supply invariant, local | `$u = Invoke-RestMethod http://127.0.0.1:40334/v1/supply; $u.issued -eq ($u.pool + $u.unpaid_credits + $u.utxo_total)` | `True` |
| Supply invariant, seed | `$u = ssh -n qbq-seed1 'curl -s http://127.0.0.1:40334/v1/supply' \| ConvertFrom-Json; $u.issued -eq ($u.pool + $u.unpaid_credits + $u.utxo_total)` | `True`, and the same numbers as local |
| Issued | `$u.issued` after block `n` | `n * 500000000` (5 QBQ per block) |
| Block 1's time | `$h1.timestamp` | above `<T>`, after the F.3 publication time |
| The reward is the owner's | `& "$P\qubiqoin-wallet-cli.exe" --network mainnet --wallet "$W\mining.qbq" balance` (owner's window) | immature credit grows with blocks (spendable after 100 blocks of maturity, paid every 360 blocks) |
| Explorer | `https://qubiqoin.com/explorer/` | shows the height and block 1 (only once the API is live, G.2) |
| Desktop wallet | start "QUBIQOIN Wallet" from the Start menu, Settings, updates | "Up to date" (it fetched and verified the manifest from GitHub and the mirror) |

Then F.11.

## I. The first 24 hours

I.1 The watch loop, read-only, in its own window (every 60 seconds):

```powershell
while ($true) {
    $t = (Get-Date).ToUniversalTime().ToString('HH:mm:ss')
    try {
        $l = Invoke-RestMethod http://127.0.0.1:40334/v1/info -TimeoutSec 5
        $u = Invoke-RestMethod http://127.0.0.1:40334/v1/supply -TimeoutSec 5
        $s = ssh -n -o BatchMode=yes -o ConnectTimeout=10 qbq-seed1 'curl -s -m 5 http://127.0.0.1:40334/v1/info' | ConvertFrom-Json
        $ok = $u.issued -eq ($u.pool + $u.unpaid_credits + $u.utxo_total)
        '{0} local h={1} {2} peers={3} | seed h={4} {5} peers={6} | invariant={7} | d={8} avg={9}s' -f $t, $l.height, $l.tip.Substring(0, 12), $l.peers, $s.height, $s.tip.Substring(0, 12), $s.peers, $ok, $l.difficulty, $l.block_time_avg
    } catch { "$t ERROR $($_.Exception.Message)" }
    Start-Sleep -Seconds 60
}
```

I.2 What to watch, and when to act:

| What | Normal | Act when |
|---|---|---|
| Time since the last block | about 1 minute once the difficulty has settled; about 3 minutes in the first hour at the initial difficulty with one RTX 4090 | no block for 15 minutes while the owner's miner runs: check the miner window, the node, the dataset |
| Average block time (`block_time_avg`, 90 blocks) | falls towards 60 s within a few hours (each block lowers the difficulty in proportion to its solve time) | outside 30 to 180 s after 6 hours: record it and tell the consensus engineer; no action on the chain |
| Seed height and tip | equal to the local node | seed more than 2 blocks behind for more than 2 minutes: `journalctl -u qubiqoind -n 50` on the host, `peers` on both |
| Forks | none, or one-block races resolved at the next block | the two nodes report different tips at the same height for more than 3 blocks, or a reorganisation deeper than 6 blocks: stop the owner's miner, collect both nodes' logs and `/v1/info`, call the consensus engineer |
| Supply invariant | `True` on both nodes, every minute, same numbers | **once `False`, or different numbers on the two nodes: stop the owner's miner, keep both nodes running, collect logs and `/v1/supply`; critical incident** |
| Seed process | `NRestarts=0` (`systemctl show -p NRestarts qubiqoind`) | any restart: read the journal |
| Seed resources | memory well under 4 GB, disk free above 80 %, load below 4 on 8 CPUs | above those: find the cause before it grows |
| Websites | 200 | not 200 for 5 minutes: `cloudflare-dns.md`, Caddy on the host |
| API (when live) | 200, few 429s | 5xx above 1 % of requests over 10 minutes |
| Update sources | GitHub and the mirror return the manifest (and a 34,419-byte signature) | a 404 or another size: fix the source; wallets use the other one meanwhile |
| Owner's machine clock | within a few seconds | more than 10 s off: synchronise (blocks stamped in the future are refused by peers) |
| Manifest expiry | created + 30 days | re-issue after 20 days at the latest (`release-signing.md`, section 8) |
| Other miners | appear as share credits from other addresses | none: not a problem |

I.3 Hand-over: after 24 hours with no open item, record the height, the
average block time, the number of peers of the seed and the result of the
invariant checks in the launch record and in `docs/progress.md`.

I.4 **Before the first block: abort and freeze again.** Allowed only while
both the seed and the owner's node report height 0 and no block of the new
genesis has been seen anywhere (anyone can mine from the tag once B.8 is
pushed).

1. Stop: the owner's miner and node (close their windows); on the host
   `systemctl stop qubiqoind`.
2. If F.3 has happened, make the release unusable at once: edit the GitHub
   release notes to begin with "WITHDRAWN: do not install; the genesis is
   being frozen again" (`gh release edit "v$V" --notes-file ...`). Do not
   delete or replace files under the same sequence number.
3. Fix the cause. Choose a **new** anchor (section A; the old one is never
   reused), freeze again (section B) with a new version number (`0.1.1`),
   build, and sign with the next sequence number (`2`), `--mandatory true`
   and `--min-supported 0.1.1`, so that every installation that took 0.1.0
   is moved off it. Publish (F) and replace the mirror's `latest.manifest`.
4. On the host, before installing the new package: the old chain is height
   0 and holds nothing, so `systemctl stop qubiqoind` and
   `rm -rf /var/lib/qubiqoin/mainnet` are safe **only in this case**, then
   G.3 with the new package.
5. Say publicly what happened and the new genesis hash.

I.5 **After the first block: never rewrite.** No new genesis, no
replacement of blocks, no checkpoint against honest blocks.

I.6 **Rollouts of later releases: start, ramp, halt** (specification,
section 20). Every manifest the tool writes carries a signed rollout; the
release key holder decides it with three options of `qubiqoin-release
manifest`, the rest of the command line is that of E.2 (next sequence number,
the new version and its files):

- **Start.** Default (`--rollout default`, nothing to type): not mandatory,
  1 % at once, 5 % after 1 h, 10 % after 2 h, 25 % after 4 h, 50 % after
  8 h, everybody after 12 h; with `--mandatory true`, 5 % at once, 10 %
  after 15 min, 25 % after 30 min, 50 % after 1 h, everybody after 2 h. The
  start is the issue time: publish the manifest (F) right after signing it.
  The project's own nodes take each rollout at its first step if they run
  with `QUBIQOIN_UPDATE_FIRST=1` in `/etc/qubiqoin/qubiqoind.env` (the seed
  host: add it once). Watch them and the first share for the first hour
  (I.2), before 5 % have it.
- **Ramp differently.** `--rollout 0=1,30m=10,3h=50,6h=100` (offsets in s,
  m, h or d; percentages with up to two decimals; both strictly ascending;
  at most 8 steps). `--rollout immediate` sends a release to everybody at
  once: only for an emergency fix whose risk of not shipping is larger.
  `--rollout-start <unix seconds>` moves the start (a scheduled release, or
  a re-issue that continues a ramp: keep the original start). A list that
  ends below 100 holds the rollout there.
- **Halt.** The same version and files, the next sequence number, and
  `--halt` instead of `--rollout`:

  ```powershell
  & $qr manifest --version $V --network mainnet --mandatory false `
    --notes-url "https://github.com/qubiqoin/qubiqoin/releases/tag/v$V" `
    --min-supported $Vmin --sequence $NEXT --lifetime-days 30 --halt `
    --out "$R\dist\qubiqoin-mainnet.manifest" <the same five files as the release>
  ```

  Sign (E.4), verify (E.5), and publish manifest and signature to both
  sources (F.3, F.8) at once. Within 20 minutes every installation that has
  not installed `$V` stops wanting it; those that run it keep running it,
  say that it was halted, and take the corrected release. Resume with a
  further manifest of `$V` (next sequence number, `--rollout-start` of the
  original start to continue the ramp), or publish the fix as a new version
  with its own rollout.
- A node or wallet that failed to start a release here retries it after
  1 h and 6 h and then holds it for 7 days; any newer manifest (also a
  re-issue) ends that at once.

- A defect that does not touch consensus (wallet, node behaviour, API,
  installer): fix it, release `0.1.x` through the update mechanism: next
  sequence number, `--mandatory false` unless old versions misbehave on the
  network, manifest last, both sources (`release-signing.md`, sections 3 to
  7). A faulty release is withdrawn only by a newer manifest.
- A consensus defect: stop the owner's miner only if it makes the defect
  worse, keep the nodes running, and plan the fix as a rule change at a
  future height with its own decision record; announce it. The chain up to
  that height stays as it is.
- A stolen or exposed release key: `key-ceremony.md`, section 9 (revoke),
  then section 8.

## 10. Open questions the owner decides before step A

1. **Initial difficulty.** This runbook prescribes 6,000,000,000 (decision
   0004: "unless the owner knows the hashrate H the project itself will mine
   with in the first hour, in which case 60 * H"). One RTX 4090 at about
   33.8 MH/s gives 60 * H = about 2,000,000,000 and 60-second blocks from
   the start; 6,000,000,000 gives about 3-minute blocks for the first hour
   and more margin if others mine at launch.
2. **Version.** `0.1.0` (the workspace version, the .deb changelog and the
   rehearsal) or `1.0.0` for mainnet. A change means the workspace version
   and the changelog change in the freeze commit.
3. **Announcement and anchor depth.** When and where was (or will be) the
   launch announced? The anchor must be mined after that moment
   (`-NotBefore`). Six confirmations is the prescribed depth.
4. **Genesis time.** Prescribed: the freeze minute (A.4). The alternative,
   a pre-announced future launch time, gives everyone the same start but no
   block can then be mined before it, and the node's templates before that
   time were not tested.
5. **The API node** (`--public-api`, G.2): fix `04-node.sh` before the
   launch, or launch with "Network data unavailable" on the explorer until
   it is fixed.
6. **Trust root in the Linux node.** `qubiqoind` links `qubiqoin-update`
   (its new self-update code uses versions and digests). The Docker build
   copies no `release-keys`, so the Linux node has no trust root. If the
   node's self-update verifies manifests, the Dockerfile patch of 12.3 is
   needed before B.8.
7. **The mirror on the seed host.** One host serves the sites, the API, the
   mirror and the seed DNA. Acceptable for launch (GitHub is the other
   source), or a second host?
8. **The DNA wallet.** What `dna.qbq` is for (H.2), and whether the owner
   prefers to create the wallets in the desktop wallet instead (it shows the
   phrase on screen, which this runbook avoids).
9. **Licences in the Windows payload** (QBQ-S-18): ship 0.1.0 with the
   project's own licence files only, or add the third-party texts first.
10. **Package maintainer address.** The .deb names a placeholder that
    receives no mail (`linux-packages.md`, "Not done"); `QUBIQOIN_DEB_MAINTAINER`
    is not passed through the Dockerfile.
11. **Hive OS file name.** `qubiqoin-0.1.0.tar.gz` is also the name GitHub
    gives the automatic source archive of tag `v0.1.0`. Hive OS needs the
    `<name>-<version>.tar.gz` form; the release notes say which file is
    which.

## 11. Output of the scripts on 2026-12-05 (examples, not the launch values)

### 11.1 `tools\dev\bitcoin-anchor.ps1` (EXAMPLE: this is not the anchor)

```text
QUBIQOIN Bitcoin anchor check (read-only), 2026-12-04T23:01:23Z
rule:  the most recent block with at least 6 confirmations on every source (lowest tip 978804 - 6 + 1)

source                  tip  confs  hash at height 978799
mempool.space        978804      6  00000000000000000001ed66ce3901958fb9d4ce7f38b6e26351ebb13f0f8e51
blockstream.info     978804      6  00000000000000000001ed66ce3901958fb9d4ce7f38b6e26351ebb13f0f8e51
blockchain.info      978804      6  00000000000000000001ed66ce3901958fb9d4ce7f38b6e26351ebb13f0f8e51

ok    mempool.space      header hashes to the hash, previous block, time and bits match, proof of work meets bits 0x1701f0a3
ok    blockstream.info   header hashes to the hash, previous block, time and bits match, proof of work meets bits 0x1701f0a3
ok    blockchain.info    header hashes to the hash, previous block, time and bits match, proof of work meets bits 0x1701f0a3

RESULT: AGREED (3 of 3 sources, every check passed)
anchor height:      978799
anchor hash:        00000000000000000001ed66ce3901958fb9d4ce7f38b6e26351ebb13f0f8e51
block time (UTC):   2026-12-04 21:59:50 (unix 1796421590)
previous block:     00000000000000000000bde0169bf847cfe168ec307a3f3d5b5240904121efec
confirmations:      at least 6 on every source
genesis time rule:  max(this minute, the anchor's time rounded up to a minute)
genesis time:       1796425260 (2026-12-04 23:01:00 UTC), if frozen now

For crates\qubiqoin-core\src\params.rs (docs/operations/mainnet-launch.md, step B):
pub const MAINNET_GENESIS_TIME: u64 = 1_796_425_260;
    bitcoin_height: 978_799,
    bitcoin_hash: "00000000000000000001ed66ce3901958fb9d4ce7f38b6e26351ebb13f0f8e51",
```

Exit status 0. The negative cases were run as well: `-Height 978799 -Hash`
with the previous block's hash printed `RESULT: DISAGREE OR CHECK FAILED`
(exit 1); `-FromParams` on the unfrozen tree printed "has no
MAINNET_LAUNCH_ANCHOR: mainnet is not frozen in this tree" (exit 1);
`-NotBefore 2026-12-04T22:30:00Z` refused the 21:59:50 block (exit 1).

With these example values, B.2 gave the example genesis hash
`f4862558c53203e99e233c9f42256024d2d31ee85c6e1e0a05d675251ead5da0`.

### 11.2 `tools\dev\launch-preflight.ps1` (state at 2026-12-04 23:20 UTC)

```text
FAIL  [freeze]  git working tree clean: 18422 changed and 30 untracked paths
PASS  [freeze]  HEAD pushed to origin: origin/main is HEAD 081bfc54d8fb
FAIL  [freeze]  CI green on HEAD: ci #47428904565 completed/failure
PASS  [freeze]  Rust toolchain is 1.98.0: rustc 1.98.0 (88d9e12ae 2026-08-18)
PASS  [freeze]  mainnet is not frozen yet in params.rs: launch_anchor is still None (expected before step B)
FAIL  [freeze]  no gate marked BLOCKED in docs\progress.md: 2 BLOCKED: Seed host snapshot before changes; Origin certificate and Cloudflare "Full (strict)"
PASS  [freeze]  public keys in the secrets folder: $env:USERPROFILE\QUBIQOIN-secrets\release-keys\production.pub and root.pub exist
FAIL  [freeze]  public keys committed in release-keys\: not copied yet (runbook step D.1): production.pub, root.pub
PASS  [freeze]  local disk has at least 40 GB free: 913 GB free on C:
PASS  [freeze]  Docker engine answers: 28.3.2 Docker Desktop
PASS  [freeze]  Git Bash present (Hive OS package build): C:\Program Files\Git\bin\bash.exe
PASS  [freeze]  gh is signed in and can read the repository: active account qubiqoin, push permission on qubiqoin/qubiqoin: true
PASS  [freeze]  clock within 10 s of an HTTPS Date header: this machine is 0.1 s off (block timestamps and the manifest issue time come from this clock)
PASS  [freeze]  the release tool builds: qubiqoin-release 0.1.0, built in %TEMP%\qbq-preflight-target
PASS  [freeze]  https://qubiqoin.com/ answers 200 through Cloudflare: status 200, via Cloudflare
PASS  [freeze]  https://qubiqoin.org/ answers 200 through Cloudflare: status 200, via Cloudflare
PASS  [freeze]  seed1.qubiqoin.com resolves to the server (qbq-seed1): A 187.7.72.137 = ssh HostName (DNS only, not proxied)
PASS  [freeze]  ssh to qbq-seed1 works: Ubuntu 24.04.5 LTS, Status: active
PASS  [freeze]  the server has nothing listening on 40333 (or 40334) yet: listeners on 40333: 0, on 40334: 0; qubiqoind.service: inactive; ufw rules for 40333: 0
PASS  [freeze]  server has at least 10 GB free on /var/lib: 385 GB free
FAIL  [publish]  updates.qubiqoin.org resolves (Cloudflare-proxied record): no A record (runbook step F.6)
FAIL  [publish]  api.qubiqoin.com resolves (Cloudflare-proxied record): no A record (runbook step F.6)
FAIL  [publish]  website\release.py reads manifest format 3: it reads format 1 only: apply the patch of runbook section 12.2 (step F.9)
PASS  [publish]  docs\evidence\seed-rehearsal.md exists: present

freeze items:  16 PASS, 4 FAIL
publish items: 1 PASS, 3 FAIL
VERDICT: NOT READY TO FREEZE
```

Exit status 1. The four `[freeze]` failures were expected at that time:
other engineers were still committing (a run 13 minutes earlier counted 202
changed and 90 untracked paths; the jump to 18,422 is about 18,000 newly
staged files under `fuzz/`, which their owner should confirm are meant to
be committed), CI was red on HEAD, two progress gates were open and the
public keys had not been copied (D.1).

## 12. Texts to apply

### 12.1 `sign-release.ps1` (Way 2 of E.4; the owner saves it as `C:\qbq-release\sign-release.ps1`)

```powershell
# Signs C:\qbq-release\dist\qubiqoin-mainnet.manifest with the release key.
# Run it in its own console window, never from an existing session:
#   Start-Process powershell -ArgumentList '-NoProfile','-ExecutionPolicy','Bypass','-File','C:\qbq-release\sign-release.ps1'
# The passphrase is read from the owner's passphrases.txt into this process
# only and typed into this console's own input buffer, the way
# tools\dev\key-ceremony.ps1 did it. It is never an argument, never in the
# environment, never printed and never written anywhere. The tool's output,
# which holds no secret, goes to C:\qbq-release\sign-result.txt.
$ErrorActionPreference = 'Stop'
$keys = "$env:USERPROFILE\QUBIQOIN-secrets\release-keys"
$qr = 'C:\qbq-release\target-win\release\qubiqoin-release.exe'
$manifest = 'C:\qbq-release\dist\qubiqoin-mainnet.manifest'
$sig = "$manifest.sig"
$result = 'C:\qbq-release\sign-result.txt'

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class QbqSignInput {
    [StructLayout(LayoutKind.Explicit, CharSet = CharSet.Unicode)]
    public struct KEY_EVENT_RECORD {
        [FieldOffset(0)] public int bKeyDown;
        [FieldOffset(4)] public ushort wRepeatCount;
        [FieldOffset(6)] public ushort wVirtualKeyCode;
        [FieldOffset(8)] public ushort wVirtualScanCode;
        [FieldOffset(10)] public char UnicodeChar;
        [FieldOffset(12)] public uint dwControlKeyState;
    }
    [StructLayout(LayoutKind.Explicit)]
    public struct INPUT_RECORD {
        [FieldOffset(0)] public ushort EventType;
        [FieldOffset(4)] public KEY_EVENT_RECORD KeyEvent;
    }
    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern IntPtr CreateFileW(string name, uint access, uint share, IntPtr sa, uint disp, uint flags, IntPtr tmpl);
    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern bool WriteConsoleInputW(IntPtr h, INPUT_RECORD[] recs, uint n, out uint written);
    [DllImport("kernel32.dll")]
    static extern bool FlushConsoleInputBuffer(IntPtr h);
    [DllImport("kernel32.dll")]
    static extern bool CloseHandle(IntPtr h);
    static IntPtr Open() {
        IntPtr h = CreateFileW("CONIN$", 0xC0000000, 3, IntPtr.Zero, 3, 0, IntPtr.Zero);
        if (h == new IntPtr(-1)) throw new Exception("no console input");
        return h;
    }
    public static void Type(string text) {
        IntPtr h = Open();
        try {
            var recs = new INPUT_RECORD[text.Length * 2];
            for (int i = 0; i < text.Length; i++) {
                char c = text[i];
                ushort vk = (ushort)(c == '\r' ? 0x0D : 0);
                for (int d = 0; d < 2; d++) {
                    var r = new INPUT_RECORD();
                    r.EventType = 1;
                    r.KeyEvent.bKeyDown = d == 0 ? 1 : 0;
                    r.KeyEvent.wRepeatCount = 1;
                    r.KeyEvent.wVirtualKeyCode = vk;
                    r.KeyEvent.UnicodeChar = c;
                    recs[i * 2 + d] = r;
                }
            }
            uint w;
            if (!WriteConsoleInputW(h, recs, (uint)recs.Length, out w) || w != recs.Length) throw new Exception("console input not written");
        } finally { CloseHandle(h); }
    }
    public static void Flush() {
        IntPtr h = Open();
        try { FlushConsoleInputBuffer(h); } finally { CloseHandle(h); }
    }
}
'@

try {
    foreach ($f in $qr, $manifest) { if (-not (Test-Path -LiteralPath $f -PathType Leaf)) { throw "missing: $f" } }
    if (Test-Path -LiteralPath $sig) { throw "$sig exists already; nothing was signed" }
    $m = Select-String -LiteralPath (Join-Path $keys 'passphrases.txt') -Pattern '^release key \(qubiqoin-release\.secret\):\s+(\S+)\s*$'
    if (-not $m) { throw 'passphrases.txt has no release key line; nothing was signed' }
    $pass = $m.Matches[0].Groups[1].Value
    $m = $null
    $ErrorActionPreference = 'Continue'
    [QbqSignInput]::Type("$pass`r")
    $pass = $null
    $out = (& $qr sign --secret (Join-Path $keys 'qubiqoin-release.secret') --manifest $manifest --out $sig 2>&1) -join "`n"
    $code = $LASTEXITCODE
    # If the tool stopped before it read the passphrase, the keystrokes are
    # still queued: discard them so that nothing reaches a prompt.
    [QbqSignInput]::Flush()
    @("exit status: $code", $out, $(if ($code -eq 0) { 'RESULT: SIGNED' } else { 'RESULT: NOT SIGNED' })) | Set-Content -Path $result -Encoding utf8
} catch {
    try { [QbqSignInput]::Flush() } catch { }
    "RESULT: ERROR: $($_.Exception.Message)" | Set-Content -Path $result -Encoding utf8
}
```

### 12.2 Patch for `website/release.py` and `website/tests/test_release.py` (format 3)

Applied and committed on 2026-12-05 (F.9, step 1). Kept here as the record.

Later on 2026-12-05 `website/release.py` was extended to read format 4 as
well (the staged rollout; `FORMAT_VERSIONS = (3, 4)`, the rollout in the
returned dict under `rollout`, `format` 3 or 4), with the format-4 example
of the specification in `website/tests/test_release.py`. The check
"website\release.py reads manifest format 3" of
`tools\dev\launch-preflight.ps1` looks for the text `r.u16() != 3`, which is
no longer in the file; it must look for `FORMAT_VERSIONS = (3, 4)` instead.

`website/release.py`:

```diff
--- a/website/release.py
+++ b/website/release.py
@@
 MAGIC = b"QBQMANIF"
+FORMAT_VERSION = 3
 MAX_BYTES = 16384
 MAX_ASSET_BYTES = 536_870_912
+MIN_LIFETIME = 3600            # one hour
+MAX_LIFETIME = 7_776_000       # 90 days
+DEFAULT_LIFETIME = 2_592_000   # 30 days, what `qubiqoin-release manifest` writes by default
+U64_MAX = (1 << 64) - 1
 NETWORKS = {1: "mainnet", 2: "testnet", 3: "devnet"}
+PRODUCTS = {1: "wallet"}
+CHANNELS = {1: "stable", 2: "beta"}
@@ def name_ok(name):
             and not name.endswith(".") and ".." not in name and not _DEVICE.match(name))
 
 
+def name_carries_version(name, version):
+    """Section 4: the version is a delimited part of the name (manifest::name_carries_version)."""
+    at = name.find(version)
+    while at >= 0:
+        before = at == 0 or name[at - 1] in "-_"
+        rest = name[at + len(version):]
+        after = (rest == "" or rest.startswith("_")
+                 or (len(rest) > 1 and rest[0] == "." and not rest[1].isdigit())
+                 or any(rest.startswith("-" + os) for os in ("windows", "linux", "hiveos")))
+        if before and after:
+            return True
+        at = name.find(version, at + 1)
+    return False
+
+
 def _host_ok(host):
@@ class _Reader:
     def u16(self):
         return struct.unpack("<H", self.take(2))[0]
 
+    def u32(self):
+        return struct.unpack("<I", self.take(4))[0]
+
     def u64(self):
@@ def parse(data):
-    if r.u16() != 1:
+    if r.u16() != FORMAT_VERSION:
         raise ManifestError("unknown manifest format version")
     if r.text(1) != "qubiqoin":
         raise ManifestError("manifest of another project")
     network = r.u8()
     if network not in NETWORKS:
         raise ManifestError("unknown network")
+    product = r.u8()
+    if product not in PRODUCTS:
+        raise ManifestError("unknown product")
+    channel = r.u8()
+    if channel not in CHANNELS:
+        raise ManifestError("unknown channel")
     version, min_supported = r.text(1), r.text(1)
     if not version_ok(version) or not version_ok(min_supported):
         raise ManifestError("version is not a canonical version text")
+    if channel != (2 if "-" in version else 1):
+        raise ManifestError("the channel does not agree with the version")
     if version_key(min_supported) > version_key(version):
         raise ManifestError("min_supported is newer than version")
-    sequence, created, mandatory = r.u64(), r.u64(), r.u8()
+    sequence, created, lifetime, mandatory = r.u64(), r.u64(), r.u32(), r.u8()
     if sequence < 1:
         raise ManifestError("sequence must be at least 1")
+    if not MIN_LIFETIME <= lifetime <= MAX_LIFETIME:
+        raise ManifestError("lifetime must be one hour to 90 days")
+    if created + lifetime > U64_MAX:
+        raise ManifestError("created + lifetime does not fit in 64 bits")
     if mandatory not in (0, 1):
@@
-        if version not in name:
+        if not name_carries_version(name, version):
             raise ManifestError("an asset name does not contain the version")
@@
     try:
         date = datetime.datetime.fromtimestamp(created, datetime.timezone.utc).date().isoformat()
+        expires_date = datetime.datetime.fromtimestamp(created + lifetime, datetime.timezone.utc).date().isoformat()
     except (OverflowError, OSError, ValueError):
         raise ManifestError("created is not a time") from None
-    return {"network": NETWORKS[network], "version": version, "min_supported": min_supported, "sequence": sequence, "created": created,
-            "date": date, "mandatory": bool(mandatory), "notes_url": notes_url, "assets": assets}
+    return {"network": NETWORKS[network], "product": PRODUCTS[product], "channel": CHANNELS[channel], "version": version,
+            "min_supported": min_supported, "sequence": sequence, "created": created, "lifetime": lifetime,
+            "expires": created + lifetime, "date": date, "expires_date": expires_date, "mandatory": bool(mandatory),
+            "notes_url": notes_url, "assets": assets}
@@ def encode(m):
     network = {v: k for k, v in NETWORKS.items()}[m["network"]]
-    out = MAGIC + struct.pack("<H", 1) + text("qubiqoin", 1) + bytes([network]) + text(m["version"], 1) + text(m["min_supported"], 1)
-    out += struct.pack("<QQ", m["sequence"], m["created"]) + bytes([1 if m["mandatory"] else 0]) + text(m["notes_url"], 2) + bytes([len(m["assets"])])
+    product = {v: k for k, v in PRODUCTS.items()}[m.get("product", "wallet")]
+    channel = {v: k for k, v in CHANNELS.items()}[m.get("channel", "beta" if "-" in m["version"] else "stable")]
+    out = (MAGIC + struct.pack("<H", FORMAT_VERSION) + text("qubiqoin", 1) + bytes([network, product, channel])
+           + text(m["version"], 1) + text(m["min_supported"], 1))
+    out += (struct.pack("<QQI", m["sequence"], m["created"], m.get("lifetime", DEFAULT_LIFETIME))
+            + bytes([1 if m["mandatory"] else 0]) + text(m["notes_url"], 2) + bytes([len(m["assets"])]))
```

`encode` keeps accepting the dicts of the existing fixtures
(`website/dev/shots.py`, `website/tests/audit_release_parity.py`): product,
channel and lifetime default to what `qubiqoin-release manifest` writes.

`website/tests/test_release.py`: the example becomes the format-3 example of
the specification (191 bytes):

```diff
-# The example of section 3 of the specification, byte for byte (185 bytes).
+# The example of section 3 of the specification, byte for byte (191 bytes).
 SPEC_EXAMPLE = (
     bytes.fromhex("51 42 51 4d 41 4e 49 46".replace(" ", ""))            # magic "QBQMANIF"
-    + bytes.fromhex("0100")                                               # format_version 1
+    + bytes.fromhex("0300")                                               # format_version 3
     + bytes.fromhex("08") + b"qubiqoin"                                   # project_id
     + bytes.fromhex("02")                                                 # network testnet
+    + bytes.fromhex("01")                                                 # product wallet
+    + bytes.fromhex("01")                                                 # channel stable
     + bytes.fromhex("05") + b"1.2.3"                                      # version
     + bytes.fromhex("05") + b"1.0.0"                                      # min_supported
     + bytes.fromhex("0700000000000000")                                   # sequence 7
     + bytes.fromhex("00d2496b00000000")                                   # created 1800000000
+    + bytes.fromhex("008d2700")                                           # lifetime 2592000
     + bytes.fromhex("01")                                                 # mandatory
@@ test_the_documented_example_parses_to_the_documented_values
-        self.assertEqual(len(SPEC_EXAMPLE), 185)
+        self.assertEqual(len(SPEC_EXAMPLE), 191)
         m = R.parse(SPEC_EXAMPLE)
         self.assertEqual(m["network"], "testnet")
+        self.assertEqual((m["product"], m["channel"], m["lifetime"]), ("wallet", "stable", 2592000))
+        self.assertEqual(m["expires"], 1800000000 + 2592000)
@@ test_anything_else_is_refused
             "format version 2": SPEC_EXAMPLE[:8] + b"\x02\x00" + SPEC_EXAMPLE[10:],
+            "format version 1": SPEC_EXAMPLE[:8] + b"\x01\x00" + SPEC_EXAMPLE[10:],
+            "unknown product": SPEC_EXAMPLE[:20] + b"\x02" + SPEC_EXAMPLE[21:],
+            "beta channel for a final version": SPEC_EXAMPLE[:21] + b"\x02" + SPEC_EXAMPLE[22:],
@@ test_rules_of_section_3, cases
             "sequence 0": variant(sequence=0),
+            "lifetime under an hour": variant(lifetime=3599),
+            "lifetime over 90 days": variant(lifetime=7_776_001),
+            "stable channel for a pre-release": variant(version="1.2.3-rc.1", min_supported="1.0.0", channel="stable",
+                                                        assets=[dict(asset, name="qubiqoin_1.2.3-rc.1_amd64.deb")]),
+            "version only as a substring": variant(assets=[dict(asset, name="qubiqoin_11.2.3_amd64.deb")]),
```

`website/build.py` needs no change for format 3; it may show
`release["expires_date"]` next to "published" if the website engineer wants.

Checked on 2026-12-05 on a copy outside the repository (the website files
themselves were not changed): with both patches applied,
`test_release.py` and `audit_release_parity.py` pass (8 tests, the known
QBQ-S-17 case skipped as before), and the patched `release.py` parses a
devnet manifest written by the real `qubiqoin-release manifest` (product
`wallet`, channel `stable`, lifetime 2,592,000, a `hiveos-x64=` asset named
`qubiqoin-9.9.9.tar.gz`). The unpatched file refuses that manifest.

### 12.3 Dockerfile patch (only if section 10, question 6 is answered "yes")

Question 6 was answered yes; applied on 2026-12-05 with one difference: the
source is `release-key[s]`, a wildcard, so that a context without
`release-keys\` still builds (the node then reports "this build has no
release key: it never checks for or installs updates"). C.4 passes the
build argument.

```diff
--- a/deploy/docker/Dockerfile
+++ b/deploy/docker/Dockerfile
@@ builder stage
 COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
 COPY crates ./crates
 COPY apps ./apps
 COPY docs ./docs
+# The public release keys. With QUBIQOIN_BUILD_NETWORK=mainnet the build
+# fails unless both are here (crates/qubiqoin-update/build.rs).
+COPY release-keys ./release-keys
+ARG QUBIQOIN_BUILD_NETWORK=
+ENV QUBIQOIN_BUILD_NETWORK=${QUBIQOIN_BUILD_NETWORK}
```

Then C.4 adds `'--build-arg','QUBIQOIN_BUILD_NETWORK=mainnet'` to
`$common`, and D.2 requires `EMBEDDED` for the Linux node as well.

### 12.4 Caddy block for `updates.qubiqoin.org` (saved as `C:\qbq-release\updates.Caddyfile`)

In `deploy/caddy/Caddyfile` and deployed since 2026-12-05 (F.7), with an
explicit Content-Type per release file type and a `no-store` error
handler. Do not append it again.

```text
# QUBIQOIN update mirror: the updater's second source
# (crates/qubiqoin-update/src/source.rs, MIRROR_HOST). Static files only.
# Uses (cloudflare_tls) and (security_headers) of deploy/caddy/Caddyfile.
# Not under /var/www/qubiqoin, which deploy/server/03-web.sh replaces.
https://updates.qubiqoin.org {
	import cloudflare_tls
	import security_headers
	root * /var/www/qubiqoin-updates

	# Exactly what the updater asks for. It follows no redirect to another
	# host or port, so this site never redirects.
	@manifest path_regexp manifest ^/(mainnet|testnet|devnet)/latest\.manifest(\.sig)?$
	@keyrecord path /qubiqoin-release-key.rotation /qubiqoin-release-key.rotation.sig
	@asset path_regexp asset ^/(mainnet|testnet|devnet)/[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?/[A-Za-z0-9][A-Za-z0-9._+-]*$

	# A new manifest (a release, a re-issue, a withdrawal) must reach
	# wallets within minutes.
	handle @manifest {
		header Cache-Control "public, max-age=60"
		header Content-Type "application/octet-stream"
		file_server
	}
	handle @keyrecord {
		header Cache-Control "public, max-age=60"
		header Content-Type "application/octet-stream"
		file_server
	}
	# A release file never changes under its name.
	handle @asset {
		header Cache-Control "public, max-age=31536000, immutable"
		file_server
	}
	handle {
		header Cache-Control "no-store"
		respond 404
	}
}
```

Validate on the host before F.10 if in doubt:
`ssh -n qbq-seed1 'caddy validate --config /root/Caddyfile --adapter caddyfile'`
after copying `$R\Caddyfile` there (03-web.sh validates again).

### 12.5 Release notes template (`C:\qbq-release\RELEASE-NOTES.md`)

```text
QUBIQOIN <V>: mainnet

The first release of the QUBIQOIN mainnet.

Genesis
- Genesis block hash: <G>
- Genesis time: <T> (<T_UTC> UTC)
- Bitcoin anchor: block <H>, <BTC>. The genesis commits to this Bitcoin block
  hash, so no mainnet block can have been made before that block was mined.
- Initial difficulty: 6,000,000,000
- Source: tag v<V>, commit <COMMIT>

Keys
- Release key fingerprint: 1de4acaa6d0d2c0021239f66c3c65b699470834459faf6b05b3ed4a7e5040009
- Root key fingerprint:    ac231b944eeeb45f7aa67b7f74c8b4c94fa7fd97b5f4dde700950d025fc06f94

Files
- QUBIQOIN-<V>-windows-x64-setup.exe     Windows installer (wallet, DNA, miner, command-line wallet, wallet daemon)
- QUBIQOIN-<V>-windows-x64-portable.zip  the same programs without installer
- qubiqoin_<V>_amd64.deb                 Debian and Ubuntu: qubiqoind and qubiqoin-miner with systemd units
- qubiqoin-<V>-linux-x86_64.tar.gz       the same for other Linux systems
- qubiqoin-<V>.tar.gz                    Hive OS custom miner package (not the source archive GitHub adds below)
- qubiqoin-mainnet.manifest, .sig        the signed manifest: names, sizes, SHA-256 and SHA3-256 of every file
- SHA256SUMS                             checksums for comparing by eye (not signed)

Verify a download
  qubiqoin-release verify --public release-keys/production.pub \
    --expect-fingerprint 1de4acaa6d0d2c0021239f66c3c65b699470834459faf6b05b3ed4a7e5040009 \
    --manifest qubiqoin-mainnet.manifest --sig qubiqoin-mainnet.manifest.sig --asset <file>

SHA-256
<the five lines of SHA256SUMS>

Known limits
- Internally reviewed, not independently audited.
- The Windows installer is not Authenticode-signed; SmartScreen warns about an unknown publisher.
- The Windows programs are not reproducible builds; the Linux packages were rebuilt byte for byte (<yes/no from C.5>).
```
