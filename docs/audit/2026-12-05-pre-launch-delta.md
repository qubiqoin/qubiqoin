# Pre-launch delta audit, 2026-12-05

Independent review of everything changed after the four audits of
2026-12-04, before the mainnet genesis.

## 1. Scope

- **Commit range:** `428f6b2b..24712db8` (17 commits, `git log --oneline
  428f6b2b..HEAD`), read in the working tree of 2026-12-05 morning. The
  working tree also held uncommitted changes by another engineer (CI, tests,
  `docs/progress.md`, `docs/spec/sync.md`, the internal-findings file). They
  are not part of this review except where noted.
- **Priorities as given:** consensus (difficulty rule A, rule 2a, the floor,
  genesis, Q-ID pre-commitment), network-facing node code, automatic update,
  wallet fixes, the web origin.

## 2. Method

- I read the code. I did not use the authors' descriptions as evidence.
- Rust and Python were compared on adversarial difficulty histories with a new
  differential test. It uses the same driver pattern as the earlier
  `audit_differential.rs`, but its generator and cases are new.
- I proved each suspected defect with a new test that fails today. Those
  tests are marked `#[ignore = "QBQ-A2-n: ..."]`. The property tests that
  pass stay enabled.
- Builds used `--target-dir .local\audit2-target -j 6`. I changed no source
  file, made no commit or push, and touched no server, secrets, SSH keys,
  Docker setup or release keys. I also left alone the files of the other
  engineers: `.github`, the existing tests and `tools\dev\launch*.ps1`.

### Tests added (new files only)

| File | Test | Result today |
|---|---|---|
| `crates/qubiqoin-core/tests/audit2_difficulty.rs` | `rule_a_agrees_with_the_python_reference_on_adversarial_histories` (6,000 cases; 1,439 pass every rule before proof of work) | ok, "Rust and Python agree on all 6000 cases" |
| | `uneven_spacing_never_yields_a_lower_difficulty_than_even_spacing` | ok |
| | `a_parent_at_the_future_limit_makes_every_child_too_early_for_a_slower_clock` (mechanism of QBQ-A2-3) | ok |
| `tools/refimpl/tests/test_audit2_difficulty.py` | 6 property tests (128-bit procedure = definition, bounds, monotonicity, floor, blocks 1 and 2, genesis parts) | `Ran 6 tests ... OK`. The full suite gives `Ran 445 tests ... OK` |
| `crates/qubiqoin-update/tests/audit2_schedule.rs` | `every_node_installs_a_release_within_twenty_minutes` | ok |
| | `a_release_that_is_not_mandatory_reaches_at_most_a_tenth_of_the_fleet_in_its_first_hour` (QBQ-A2-1, ignored) | FAILED with `--include-ignored`: "100.0 % of the fleet installs within the first hour" |
| `apps/qubiqoind/tests/audit2_selfupdate.rs` | `any_listener_on_the_api_port_satisfies_or_fails_the_readiness_check` | ok |
| | `a_process_other_than_the_restarted_node_cannot_confirm_an_update` (QBQ-A2-2, ignored) | FAILED with `--include-ignored`: "an unrelated local process confirmed the update" |

Default runs give these results:
- `audit2_difficulty`: `test result: ok. 3 passed; 0 failed; 0 ignored`.
- `audit2_schedule`: `test result: ok. 1 passed; 0 failed; 1 ignored`.
- `audit2_selfupdate`: `test result: ok. 1 passed; 0 failed; 1 ignored`.

## 3. What was and was not reviewed

**Reviewed (read in full or in the parts named):**

- `crates/qubiqoin-core/src/difficulty.rs` (all), `consensus.rs`
  (`median_time_past`, `check_header`, `build_template` timestamp), `params.rs`
  diff (validate, `MIN_INITIAL_DIFFICULTY`, the 38 genesis parts), `names.rs`
  diff (`registration_commit_hash`, the REGISTER check).
- `tools/refimpl/qbqref/difficulty.py` (all), and the diffs of `header.py`,
  `chain.py`, `params.py`, `genesis.py` and `names.py`.
- `docs/decisions/0004`, spec sections 2, 8.2 to 8.6, the 13 diff, `sync.md`
  diff.
- `apps/qubiqoind/src/headersync.rs` (all), `powgate.rs` (all),
  `node.rs::pow_gate` and block intake (lines about 1414 to 1570), the
  store's `admit_side_blocks` (store and memstore), `guard.rs` (lines 1 to
  330), `api.rs` (lines 100 to 300: public mode, local-only, CORS for POST).
  I searched `rest.rs` and `rpc.rs` for JSON number encoding and read the
  paging in `rest.rs`.
- `crates/qubiqoin-light/src/flyclient.rs`, the recent-header checks.
- `crates/qubiqoin-update/src/lib.rs`, `check.rs`, `schedule.rs` and
  `build.rs` (all). I read the field list and limits of `manifest.rs`.
- `apps/qubiqoind/src/selfupdate/mod.rs`, `command.rs`, `agent.rs`,
  `probe.rs` and `replace.rs` (all), and `archive.rs::extract_from_tar_gz`.
- `apps/qubiqoin-wallet/src/install.rs` (lines 1 to 290).
- `deploy/systemd/qubiqoin-update.service`, `.timer` and
  `qubiqoind.service`, `deploy/packaging/deb/postinst`,
  `deploy/server/04-node.sh` (lines 1 to 310 and 343 to 361), the
  `03-web.sh` diff, `deploy/caddy/Caddyfile` and `api.Caddyfile.snippet`
  (all).
- `apps/qubiqoin-walletd/src/send.rs` (lines 1 to 600) and `engine.rs`
  (lines 780 to 1160: released coins, commit, settle, abandon).
- `crates/qubiqoin-client/src/source.rs` (`submit`, `tx_seen`).
- In `crates/qubiqoin-wallet-core`: the `qid.rs` diff, the `file.rs` diff,
  `wallet.rs` (key cache, `key_at`, watch-only export and import), the
  `scan.rs` diff (gap-limit restore) and the `psqt.rs` diff.

**Not reviewed:**

- The rest of `rest.rs`, including the bodies of `/v1/txproof`, the name-state
  routes and `stats.rs`.
- `cache.rs`, `geo.rs`, `netmap.rs` and `health.rs`.
- P2P changes (`crates/qubiqoin-p2p`).
- `qubiqoin-update`: `rotation.rs`, `state.rs`, `fetch.rs`, `download.rs`,
  `source.rs` and `trust.rs` (only their uses in `check.rs` were read).
- The wallet's `update.rs`, `server.rs`, `miner.rs`, `spend.rs` and `ui/`.
- `walletd` `rpc.rs`, `server.rs` and `ledger.rs`.
- In `wallet-core`: `state.rs`, `send.rs` and the details of the
  address-reuse fix.
- The Docker files, the packaging scripts other than `postinst`, Hive OS, the
  websites, the crypto (`kem.rs`), the pow crate and the fuzz material.

Of the existing tests I ran only the full `qubiqoin-core` suite and the
Python reference suite. I did not run the node or wallet integration
suites. Results are in section 7.

## 4. Findings

### QBQ-A2-1: no staged rollout. A signed release is installed on every auto-updating node within 20 minutes

- **Severity: medium.** One release mistake that the start-up check cannot
  see becomes a fleet-wide outage or chain split before a person can
  withdraw it. It needs a signed release, so it is not an external attack.
- **Where:** `crates/qubiqoin-update/src/schedule.rs:24-28,56-66`
  (15-minute interval plus 0 to 5 minutes of jitter).
  `apps/qubiqoind/src/selfupdate/agent.rs:110-178` installs at the first
  check that sees the release. `deploy/systemd/qubiqoin-update.timer` is
  enabled by default by `deploy/packaging/deb/postinst` and
  `deploy/server/04-node.sh:343-361`. The default node mode is
  `Mode::Install` (`selfupdate/mod.rs:57-61`). Manifest format 3 has no
  rollout field.
- **Description:** every node checks every 15 to 20 minutes and installs and
  restarts as soon as it sees a newer signed release. Before the restart it
  only checks that the new node starts in an empty scratch folder (60 s), and
  after it, that the API answers within 180 s. These checks cannot see:
  - a consensus difference;
  - a crash triggered by a later block or message;
  - a leak or slow corruption.

  The "mandatory" flag changes only the log line. It does not change the
  schedule.
- **Reproduction:** `crates/qubiqoin-update/tests/audit2_schedule.rs`. In
  `every_node_installs_a_release_within_twenty_minutes` (passes), the last of
  100,000 simulated nodes installs 20.0 minutes after publication. The ignored
  test asserts that at most 10 % of the fleet installs in the first hour of a
  non-mandatory release; today 100 % do.
- **Impact:** a defective release (bad build, wrong key, consensus
  regression) reaches the whole network within one publication window. The
  restarts are also nearly simultaneous across the fleet.
- **Recommended fix:**
  - Spread non-mandatory releases deterministically per installation (for
    example a hash of the installation id mapped onto 24 to 72 hours, or a
    signed `rollout_start` / `rollout_hours` field in the manifest).
  - Keep immediate installation only for manifests flagged mandatory.
  - Have the project's own nodes take releases first.

### QBQ-A2-2: the check after the restart accepts any local listener, and one transient failure blacklists a release for good

- **Severity: low.** It needs a local account on the node host, or a node
  that starts slowly. The effect is a missed or falsely confirmed update, not
  code execution.
- **Where:** `apps/qubiqoind/src/selfupdate/probe.rs:189-208` (`answers_with`
  and `wait_ready` trust whatever answers `GET /v1/info` on
  127.0.0.1:<port>). `command.rs:245-266` rolls back and calls
  `record_failed_version` when the 180-second wait runs out. `agent.rs:150-160`
  and `agent.rs:172-174` refuse a recorded version for good, including after a
  failed scratch probe.
- **Description:** the root updater restarts `qubiqoind.service` and decides
  success only by an HTTP answer on a port above 1024. Any local process can
  bind that port while the node restarts. It can then:
  - confirm a node that is not running; or
  - name the old version, which forces a rollback and blacklists the release
    on that host.

  The same blacklisting follows any honest delay: a database that takes more
  than 180 s to open, a migration, or a loaded host that misses the 60-second
  scratch probe. Mandatory releases are blacklisted the same way.
- **Reproduction:** `apps/qubiqoind/tests/audit2_selfupdate.rs`. The passing
  test shows an impostor listener confirming version 9.9.9, and another
  impostor making `wait_ready` fail. The ignored test asserts that an
  unrelated process cannot confirm an update; it fails today.
- **Impact:** a host can be kept on an old release, a security release
  included, or shown an update as installed when it is not. The node user
  itself, or any local user, can do this.
- **Recommended fix:**
  - Tie readiness to the service itself: `Type=notify` with `sd_notify`, or
    compare `systemctl show -p MainPID` with the owner of the listening
    socket, or have the node write a nonce file that root reads.
  - Record a version as failed only after several failures on separate runs,
    and never for a mandatory manifest. Report instead.

### QBQ-A2-3: rule 2a makes a block dated at the future limit "too early" for every child on slower clocks, and the node drops too-early blocks

- **Severity: low.** The effect is a temporary partition by clock offset that
  heals with time and the next block. The consensus rule is as decided; the
  weakness is how the node handles it.
- **Where:** `crates/qubiqoin-core/src/consensus.rs:154-176` (rule 2a, then
  the future check last). `apps/qubiqoind/src/node.rs:1557-1561`: a block that
  is `Future` is reported as `TooEarly` and not kept, although spec 8.2 rule 3
  says such a block is "reconsidered later". `headersync.rs:359-364`: the
  proof ends, and the verdict is `NotHeavier`.
- **Description:** a miner may date its block up to `now + 300` by the
  clocks of the nodes it targets. Rule 2a then obliges every child, honest
  ones included, to carry that date or a later one. A node whose clock is a
  few seconds behind finds the parent and every possible child "too early"
  until its clock catches up. Before rule 2a, an honest child could use its
  miner's own clock. Decision 0004's measurements assume exact clocks.
  Desktop nodes with clocks off by tens of seconds are realistic.
- **Reproduction:**
  `audit2_difficulty.rs::a_parent_at_the_future_limit_makes_every_child_too_early_for_a_slower_clock`
  (passes; it documents the mechanism). At a clock 5 s behind, children dated
  `p`, `p+1`, `p+60` and `p+10000` are all `Future`, and the child a clock
  without rule 2a would stamp is invalid. The dropping in the node is shown by
  reading `node.rs:1557-1561`.
- **Impact:** a miner can make honest blocks stale more often on nodes with
  slow clocks, and delay their view of the tip by their clock offset plus a
  re-fetch.
- **Recommended fix:**
  - Hold too-early blocks in a small bounded buffer per peer, and re-check
    them when the local clock passes `timestamp - 300`.
  - Optionally, have the template avoid building on a parent dated more than a
    few seconds ahead of the local clock while an alternative exists.

  No consensus change is needed.

### QBQ-A2-4: the origin's client-certificate check uses Cloudflare's shared certificate, and the address lists of Caddy and the firewall can drift apart

- **Severity: low.** The content behind it is public. The weakness is that
  the claim "only Cloudflare in front of our zone reaches the origin" does not
  hold.
- **Where:** `deploy/caddy/Caddyfile:33-40`: `trusted_ca_cert_file` is
  `origin-pull-ca.pem` from `developers.cloudflare.com/ssl/static/`. That is
  global AOP. Cloudflare's own documentation says the certificate is "shared
  across all Cloudflare accounts" and "only guarantees that a request is
  coming from the Cloudflare network". `Caddyfile:155-176` and the snippet
  hard-code the Cloudflare address ranges, while
  `deploy/server/03-web.sh:124-133` fetches them fresh. `03-web.sh:127-129`
  deletes every 80/443 rule before re-adding the new ones.
- **Description:**
  - Any Cloudflare account can point a hostname at the origin's address, and
    its requests pass both the firewall and the client-certificate check. They
    bypass the project zone's Cloudflare WAF and rate rules. The node's own
    per-client budgets still apply.
  - When Cloudflare adds a range, the firewall admits it but Caddy treats it
    as "not Cloudflare". `X-Real-IP` then becomes the Cloudflare edge address,
    so all visitors behind that range share one rate budget.
  - A failure in the middle of the ufw loop leaves port 443 partly closed.
- **Reproduction:** configuration review plus Cloudflare's documentation on
  Authenticated Origin Pulls. No automated test.
- **Impact:** the origin can be reached through other Cloudflare zones; rate
  limiting can be degraded for visitors behind a new range; the web
  deployment is fragile.
- **Recommended fix:**
  - Switch to zone-level or per-hostname AOP with a project-owned client
    certificate.
  - Generate the Caddy `remote_ip` list from the same fetched ranges, or use
    Caddy's `trusted_proxies` with `client_ip_headers CF-Connecting-IP`.
  - Add the new ufw rules before deleting the old ones.

### QBQ-A2-5 (informational): the cold-epoch budget of header-proof sync applies to the first new header only

- **Where:** `apps/qubiqoind/src/node.rs:1428-1431` (`Ok(None) => Gate::Check`
  when the parent is not in the store), called from `headersync.rs:347`. Each
  later header's parent exists only in the proof session.
- **Description:** the comment in `headersync.rs:32-35` says a branch over
  several epochs is proven "one epoch per half minute at worst". In fact
  only the first new header draws on the budget. No amplification follows:
  to reach another epoch a peer needs 16,384 consecutive headers with valid
  proof of work at the rule's difficulty, and a header that fails is
  rejected. Height, linkage and difficulty are checked before proof of work.
- **Fix:** correct the comment, or pass `asked` plus "parent verified in this
  session" to the gate.

### QBQ-A2-6 (informational): the light client checks the difficulty of recent headers only behind 91 predecessors

- **Where:** `crates/qubiqoin-light/src/flyclient.rs:295`, the condition
  `complete || history.len() > WINDOW`.
- **Description:** under rule A the difficulty of a header follows from its
  parent and grandparent; this also needs `height >= 3`, or a history that
  starts at genesis. The window inherited from LWMA leaves the first 91
  recent headers of a FlyClient answer unchecked for difficulty. This is not
  a regression, and `headers.rs` checks every header it relies on.
- **Fix:** check from `history.len() >= 2` when `h.height >= 3`.

### QBQ-A2-7 (informational): launch parameters the floor depends on

- `MIN_INITIAL_DIFFICULTY` = 1,000,000 binds whenever the total hashrate is
  below about 16.7 kH/s. If the launch hashrate is lower, blocks come every
  `1e6 / H` seconds; at 5 kH/s that is about 200 s. The chain is then slow,
  not cheap.
- Block 1 must be later than the genesis timestamp and within 300 s of
  every node's clock. A genesis time set after the real start delays block 1
  until then.
- Both are owner settings at freeze (`MAINNET_PLACEHOLDER_INITIAL_DIFFICULTY`
  = 6,000,000,000).

### QBQ-A2-8 (informational): a node that replaces itself under systemd is not rolled back

- **Where:** `selfupdate/agent.rs:437-448`. Under systemd, `finish` installs
  and exits with 75, with no readiness check or rollback; the other two paths
  have both. It applies only to a node whose program folder is writable by
  its own account and that runs under a unit with `RestartForceExitStatus=75`.
- **Fix:** let the next start run the readiness check against
  `pending-restart`, and roll back on failure.

## 5. Properties checked and found to hold

| Property | Evidence |
|---|---|
| Split 128-bit division of 8.4 equals `ceil(D*3600/(3540+s))`, saturating at 2^128-1, floor applied after saturation; no overflow (`den < 2^65`, `r*3600 < 2^77`, `tail <= 3600`) | reading `difficulty.rs:76-84`; existing 200,000-case unit test; Python `next_difficulty_u128 == next_difficulty` on edge and random inputs (`test_the_128_bit_procedure_is_the_definition`) |
| Rust and Python agree on verdict and prescribed difficulty for adversarial histories, including timestamps decreasing or at the ends of u64, difficulties at 1, the floor and near the overflow boundary, initials 1, 200, 999,999, 1,000,000, 20,000,000, 6e9 and 2^128-1, children at `mtp`, `mtp+1`, `parent`, `parent-1`, 0 and `u64::MAX` | `rule_a_agrees_with_the_python_reference_on_adversarial_histories` (6,000 cases, 0 differences) |
| Blocks 1 and 2 use the initial difficulty. From block 3 only parent and grandparent are read. `s < 0` is rejected in both implementations, never wrapped. Neither implementation reads the genesis time or the initial difficulty after block 2, except through F | reading; Python `test_blocks_one_and_two_and_a_backwards_history` |
| The floor is 1,000,000 exactly when the initial difficulty is at least that (both implementations); it is left again after fast blocks; devnet keeps 1 | `difficulty.rs:38-44`, `difficulty.py:32-35`; `test_the_floor_is_reached_and_left_again` |
| Results are monotone: a longer solve time never raises, a higher parent difficulty never lowers; the largest rise per block is 3600/3540; 60 s keeps the difficulty | `test_bounds_rise_and_fall`, `test_a_higher_parent_difficulty_never_yields_a_lower_one` |
| Timestamp games cannot push the difficulty below even spacing of the same total time (2 blocks, exhaustive up to 400 s) | `uneven_spacing_never_yields_a_lower_difficulty_than_even_spacing` |
| Honest nodes cannot disagree permanently: the only clock-dependent rule (3) is checked last and gives `Future`, not invalid; everything else is a function of headers | `consensus.rs:134-178`; QBQ-A2-3 is a delay, not a split |
| Headers verify from headers alone: rule 2 needs 11 timestamps, rule 4 needs parent and grandparent, rule 5 is deferred to connection in header sync; work is the sum of verified difficulties | `headersync.rs:351-374` |
| The genesis commits to the rule: 38 parts, `u64 N=60`, `u128 1,000,000`, `EMA-60`; Rust and Python have the same order | `params.rs` diff and test; `genesis.py` diff; `test_the_genesis_commits_to_the_rule` |
| The template stamps `max(clock, mtp+1, parent.timestamp)`; the only header rewrite in the miners is in a unit test | `consensus.rs:1028-1030`; search for `.timestamp =` |
| Q-ID pre-commitment: a copy of the 32 bytes in another output is useless. Owner, target and committer are bound in order. An old-rule (3-part) commitment matches nothing. Replay across networks is impossible (separate UTXO sets; the commitment output is spent on registration). Re-registration after expiry needs a new commitment controlled by the registrant's committer. A reorg returns the REGISTER to the mempool, and a copier cannot spend the commitment | `names.rs` diff and its tests; reading |
| Wallets refuse commitments made under the old rule and a target that differs from the committed one, with a clear message | `qid.rs:294-318` |
| Update: the release-key signature (both components) is checked before a manifest byte is parsed, and the root key before a key record is parsed. Network, channel, sequence (monotone, digest-bound), expiry, version and platform are all checked. `download` re-checks the trust root. A mainnet build requires the release and root keys and forbids `test-trust-root` | `check.rs:446-732`, `lib.rs:318-334`, `build.rs:64-196` |
| Root updater: state, downloads and probe scratch live in `/var/lib/qubiqoin-update` (systemd `StateDirectoryMode=0700`, root). Staging is a 0700 directory next to the program in root-owned `/usr/bin`. `/etc/qubiqoin/qubiqoind.env` is written root:644. The unprivileged node user owns nothing the root timer reads, apart from the API answer of QBQ-A2-2 | `qubiqoin-update.service`, `04-node.sh:294-301`, `selfupdate/mod.rs:249-327` |
| Re-verification just before execution: `hold_verified` re-hashes the staged program, refusing links; on Windows the handle denies write and delete; the installer of the desktop wallet is started from a held, re-verified file in `%LOCALAPPDATA%\QUBIQOIN\updates\<32 hex>` with link and junction checks | `replace.rs:130-157`, `install.rs:167-221` |
| Rollback cannot downgrade below the installed version: it restores only `<name>.previous` (the version that ran before), and a new install needs a strictly newer signed version | `replace.rs:48-110`, `check.rs:708-716` |
| Archive extraction takes exactly one regular-file entry of the expected name; it refuses duplicates and entries over 256 MiB | `archive.rs:136-214` |
| Number encoding: u128 difficulty and the u64 nonce are strings; amounts are u64 at most `MAX_SUPPLY` (2.1e15 < 2^53) | search of `rest.rs`, `rpc.rs`, `stats.rs` |
| Forwarded headers: Caddy always overwrites `X-Real-IP` and removes `X-Forwarded-For`. The node honours `X-Real-IP` only from loopback and the listed proxies. A loopback request carrying the header is never treated as local. Public mode turns off template, submit, `node/self` and `reach`, and reduces the peer list | `Caddyfile:155-176`, `guard.rs:220-252`, `api.rs:186-242` |
| Double-payment protection: a request id is bound to a digest of the destinations. Checking a replay follows replacements. A refused-but-relayed transaction's coin is forced into the next payment so the two conflict. An unknown outcome is kept and resubmitted, and is never reported as an error | `send.rs:189-293`, `engine.rs:786-838,1079-1115`, `source.rs:960-994` |
| Wallet file: the whole state, the key cache included, is inside the AEAD with an authenticated header, so editing it to redirect change or to name another index fails to open. Files are created exclusively and owner-only; temporary names are random | `file.rs` diff; `wallet.rs:605-645` |

## 6. Launch recommendation

**Consensus (before genesis): no blocker found.**
- Rule A, rule 2a, the floor, heights 0 to 3, the 38-part genesis
  commitment and the Q-ID pre-commitment hold in both implementations.
- On 6,000 adversarial cases Rust and Python agree exactly.
- QBQ-A2-3 and QBQ-A2-7 need no consensus change.

**First release (before automatic updates reach users):**
- **QBQ-A2-1 should be fixed, or explicitly accepted by the owner,** before
  the first update is published through the automatic channel. As shipped,
  every node in the default mode installs any signed release within 20
  minutes.
- QBQ-A2-2 and QBQ-A2-4 should be fixed soon after launch.
- QBQ-A2-3 belongs in the first node update.
- None of them blocks the genesis or the first binary release itself.

## 7. Limits

- The review covered the areas and lines listed in section 3, within one
  working session. No live network, server, Cloudflare account or systemd
  host was used.
- QBQ-A2-4 rests on configuration and vendor documentation.
- The full `qubiqoin-core` test suite, run in `.local\audit2-target` with
  the new file included, passed: 207 tests, 0 failed, 1 ignored (an earlier
  audit's).

## 8. Resolution

Added on 2026-12-05 by the release and node engineer. The auditor's text
above is unchanged. Nothing here was audited again; the changes are
uncommitted at the time of writing.

| Id | Status | Change | Files | Tests |
|---|---|---|---|---|
| QBQ-A2-1 | Fixed | Manifest format 4: format 3 plus a signed rollout after the last asset (`rollout_state` staged or halted; `rollout_start`; 1 to 8 steps of offset and share per ten thousand, both strictly ascending). Each installation has a random 32-byte identifier kept next to its update record and never sent; its bucket for a release is `floor(u64_le(SHA3-256("QBQ-ROLLOUT-BUCKET-1" ‖ id ‖ network ‖ len ‖ version)[0..8]) × 10000 / 2^64)`. A release is installed automatically only once the share at `max(clock, newest-created, created)` is above the bucket (step 10); otherwise it is reported as deferred, with the time. Defaults written by `qubiqoin-release manifest`: not mandatory 1 % at once, then 5 %, 10 %, 25 %, 50 %, 100 % after 1, 2, 4, 8, 12 h; mandatory 5 % at once, then 10 %, 25 %, 50 %, 100 % after 15 min, 30 min, 1 h, 2 h; everybody at once only if the signed rollout says so (`--rollout immediate`, or a step of 100 % at its start). Halt: a newer manifest of the same release with `--halt`; installations that have not installed it do not (refused before the version step; the earlier manifest falls to the sequence rule), those that run it keep it and are told (`withdrawn`). `--update-first` puts the project's own nodes at the first step. A format-3 manifest still means everybody at once, so `sign` refuses to sign one. The check schedule is unchanged, so a halt reaches every installation within 20 minutes. | `crates/qubiqoin-update/src/{manifest,rollout,check,state,lib}.rs`; `apps/qubiqoin-release/src/{cli,commands,main}.rs`; `apps/qubiqoin-wallet/src/{update,app}.rs`; `apps/qubiqoind/src/selfupdate/{agent,command}.rs`, `cli.rs`; `website/release.py`; spec sections 3, 7, 8, 16, 19, 20 | `audit2_schedule` (the auditor's test, enabled), `every_node_still_installs_a_release_within_half_a_day`; `manifest::tests::{format_4_is_format_3_with_the_documented_rollout_bytes, rollout_rules, who_may_install_when}`; `rollout::tests::*`; `tests::{a_staged_release_reaches_each_installation_at_its_step, a_halted_rollout_installs_nowhere_and_keeps_what_runs, a_rollout_held_at_a_share_waits_and_resumes}`; `state::tests::the_installation_id_is_made_once_kept_and_replaced_only_when_damaged`; release tool `the_rollout_is_what_the_command_line_says`, `sign_refuses_what_it_should_not_sign`; wallet `a_staged_or_halted_release_is_shown_and_not_installed`; `website/tests/test_release.py::test_format_4_carries_the_rollout` |
| QBQ-A2-2 | Fixed | The confirmation after a restart is bound to the restarted process. The restarter arms a `Restart` (version, process id, optional one-time token) and only a proof from that process counts, on the new local-only route `GET /v1/node/restart-proof?challenge=` (`{"version","pid","proof"}`, `proof = SHA3-256("QBQ-RESTART-PROOF-1" ‖ token ‖ challenge)`). A node that restarts itself passes a 32-byte token in `QUBIQOIN_RESTART_TOKEN` and requires the child's id. The root updater requires a new `MainPID` of the unit after `systemctl restart`, that id in the answer, and on Linux every socket listening on the API port owned by that process (`/proc/net/tcp*`, `/proc/<pid>/fd`); without a token and without that check nothing confirms. Failures: a failed trial start or an unconfirmed restart is an attempt of that manifest in `failed-version` (format 2: version, manifest hash, count, time); retried after 1 h and 6 h, then held for 7 days; a newer manifest (a re-issue included) or a success ends it; a mandatory release is retried every 6 h. No change to the systemd units. | `apps/qubiqoind/src/selfupdate/{probe,agent,command,mod}.rs`, `api.rs`; spec section 19 | `audit2_selfupdate::a_process_other_than_the_restarted_node_cannot_confirm_an_update` (the auditor's test, enabled); the auditor's other test, renamed `only_the_restarted_process_satisfies_the_readiness_check`, keeps its `wait_ready` assertion; its `answers_with(impostor) == true` assertion described the defect and was replaced by the fixed property; `probe::tests::{only_the_armed_restart_is_confirmed, the_proof_and_the_tables_of_linux_are_read_exactly}`; `selfupdate::tests::{a_failed_attempt_is_retried_and_held_only_for_a_while, the_timer_confirms_only_the_new_main_process_of_the_service}` and the updated finish and apply tests |
| QBQ-A2-3 | Fixed | A block refused only as `Future` is kept (`early::EarlyBlocks`) and offered again, once a second, as soon as `timestamp - 300 <= clock`. Bounds: kept only if due within 600 s; at most 32 blocks, 4 per peer, 16 MiB; when full, a block due sooner displaces the one due last. A retried block is handled as one the node asked for, so it is not held against the peer. No consensus change. | `apps/qubiqoind/src/{early,node,service,lib}.rs` | `early::tests::early_blocks_are_kept_until_due_and_bounded`; `tests/node/sync.rs::an_early_block_is_kept_and_connected_when_it_is_due` (the block is sent once by a raw peer that never sends it again) |
| QBQ-A2-4 | Open | Not in this change (Caddy, firewall). | | |
| QBQ-A2-5 | Fixed (comment) | The comment now says that only the first new header of a proof draws on the cold-epoch budget, and why that is no amplification. | `apps/qubiqoind/src/headersync.rs` | none needed |
| QBQ-A2-6 | Fixed | Recent headers of a FlyClient answer are checked for their difficulty as soon as three headers before them are known (rule A reads parent and grandparent; `next_difficulty` needs three history entries), instead of after 91. | `crates/qubiqoin-light/src/flyclient.rs` | existing `qubiqoin-light` suites pass |
| QBQ-A2-7 | Accepted, informational | Owner settings at freeze; no code change. | | |
| QBQ-A2-8 | Open | A node that replaces itself under systemd still exits 75 without a readiness check. It applies only to a node whose program folder is writable by its own account; package installations use the root updater, which is now checked. | | |

Commands (Windows 11, `--target-dir .local\a2fix-target -j 6`), all passing
at the end of the change: `cargo fmt --all --check`; `cargo clippy
--all-targets -- -D warnings` for `qubiqoin-update` (with and without
`test-trust-root`), `qubiqoind` (with and without), `qubiqoin-wallet` (with
and without), `qubiqoin-release` and `qubiqoin-light`; `cargo test` for the
same packages and features; `python -m unittest discover -s website/tests
-p "test_*.py"`.
