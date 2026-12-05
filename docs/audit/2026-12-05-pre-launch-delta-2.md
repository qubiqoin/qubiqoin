# Pre-launch delta audit 2, 2026-12-05

Second independent review of the changes in `428f6b2b..HEAD`. It covers the
remainder that the first delta audit
(`docs/audit/2026-12-05-pre-launch-delta.md`, section 3, "Not reviewed")
left open, with the update trust chain first.

## 1. Scope

- **Commit range:** `428f6b2b..db0f01fa` (HEAD), read in the working tree
  between 08:46 and 09:20 (UTC+4) on 2026-12-05.
- **Concurrent work.** Other engineers changed files during the review:
  - `crates/qubiqoin-update`: between 09:07 and 09:14 a staged rollout was
    added (new `src/rollout.rs`; changes to `manifest.rs` (format 4),
    `check.rs` (step 10), `state.rs` (installation id), `lib.rs`, `tests.rs`)
    and `apps/qubiqoin-wallet/src/update.rs`. This report audits the state
    found at 09:15 to 09:18. The work was not finished then: the test
    vector in `rollout.rs` is the placeholder `"SET-BY-FIRST-RUN"`.
  - `crates/qubiqoin-client` (`private_file.rs`, `Cargo.toml`),
    `crates/qubiqoin-wallet-core/src/file.rs`, CI, existing tests and
    `tools/dev/launch*`: not audited.
  - `apps/qubiqoind/src/selfupdate`: no uncommitted change was present at
    09:15. It was not re-audited (the first delta audit covered it).
- **Areas, in priority order:**
  1. `crates/qubiqoin-update`: `rotation.rs`, `trust.rs`, `state.rs`,
     `fetch.rs`, `download.rs`, `source.rs`, `http.rs`, `url.rs`, the
     manifest parser (format 3, and format 4 as found at 09:15), and their
     use in `check.rs` and `lib.rs`.
  2. The desktop wallet: `update.rs`, `install.rs`, `server.rs` (guard,
     routes, links, network, mining, DNA, settings, updates), `miner.rs`
     (arguments), `settings.rs`, and the parts of `lib.rs` and `main.rs`
     that start the server and a second instance.
  3. `apps/qubiqoin-walletd`: `server.rs`, `ledger.rs`, the `rpc.rs` diff,
     `send.rs` lines 190 to 650, `engine.rs` lines 940 to 1130 and the
     address functions, `config.rs` `resolve`. In `qubiqoin-wallet-core`:
     the `state.rs` diff (key table and `issued` flag) and `issued` in
     `wallet.rs`.
  4. `apps/qubiqoind`: `guard.rs` (client address, trusted proxies),
     `reach.rs` (asker), `cache.rs`, `rest.rs` (`tx_proof`, `name_value`,
     `name_history`, `names_list`, `name_sales`, `market_list`), the limits
     of `geo.rs`, `health.rs`. `crates/qubiqoin-p2p`: the whole in-range
     diff.

## 2. Method

- I read the code. I did not take descriptions, comments or earlier audits
  as evidence.
- I proved each suspected defect with a new test in a new file. A test
  that fails today is marked `#[ignore = "QBQ-A3-n: ..."]`. The property
  tests that pass stay enabled.
- Builds used `--target-dir .local\audit3-target -j 6`. The end-to-end
  walletd test ran against release binaries of `qubiqoind` and
  `qubiqoin-miner` built into that directory (`QUBIQOIN_BIN_DIR`).
- I changed no source file, made no commit or push, and touched no server,
  secret, SSH key, Docker setup or release key. I did not edit any file of
  the other engineers.

### Tests added

| File | Test | Result today |
|---|---|---|
| `apps/qubiqoin-walletd/tests/audit3_request_id.rs` | `a_retry_after_a_hang_up_does_not_pay_twice` (QBQ-A3-1, ignored) | FAILED with `--release -- --include-ignored`: "one request id, 2 transactions [...]; the customer received 60000000 qubit for a payment of 30000000" |
| `crates/qubiqoin-update/tests/audit3_state.rs` | `a_planted_update_record_cannot_name_a_release_key` (QBQ-A3-2, ignored) | FAILED with `--ignored`: "a manifest signed by a key the root key never named was accepted (version 9.9.9, key epoch 1) and its file [...] was downloaded and verified" |
| | `a_planted_maximal_epoch_outlives_every_genuine_key_record` (mechanism of QBQ-A3-2) | ok |
| | `rotation_records_move_forward_only_and_need_the_root_key` (property) | ok |
| `crates/qubiqoin-update/tests/audit3_format.rs` | `a_manifest_this_build_cannot_read_is_not_current_release_information` (QBQ-A3-3, ignored) | FAILED with `--include-ignored`: "a mandatory release 9.0.0 exists, but the report counts 1 signed manifest(s) and no release" |

Commands and default results:

- `cargo test -p qubiqoin-update --features test-trust-root --test audit3_state --test audit3_format`:
  `audit3_format`: `test result: ok. 0 passed; 0 failed; 1 ignored`;
  `audit3_state`: `test result: ok. 2 passed; 0 failed; 1 ignored`.
  Run at 09:18 against the tree that held the rollout changes.
- `cargo test --release -p qubiqoin-walletd --test audit3_request_id`
  (with `QUBIQOIN_BIN_DIR` pointing at the release binaries):
  `test result: ok. 0 passed; 0 failed; 1 ignored`. The test must run with
  `--release`: see QBQ-A3-7.

## 3. What was and was not reviewed

**Reviewed:** the files and line ranges in section 1.

**Not reviewed:**

- `apps/qubiqoind/src/selfupdate` and node block handling, which another
  engineer is changing for QBQ-A2-1/2/3. The format-4 rollout was reviewed
  as found at 09:15 to 09:18 only.
- In the desktop wallet: `spend.rs`, `qidjobs.rs`, `view.rs`, `vault.rs`,
  `chain.rs`, `dna.rs`, `proc.rs`, `window.rs` and `ui/`. In `server.rs`,
  the bodies of the wallet, send and Q-ID handlers beyond their inputs.
- In walletd: `send.rs` outside lines 190 to 650, `engine.rs` outside the
  ranges named, `signer.rs` beyond `export`, `auth.rs`, `json.rs`.
- `apps/qubiqoind`: the rest of `rest.rs`, `stats.rs`, the `geo.rs` parser
  beyond its limits, `netmap.rs` beyond the in-range P2P fields, WebSocket
  routes.
- `crates/qubiqoin-p2p`: `GetHeaders`/`Headers` and `observed.rs`. They were
  committed in `bd7b8ff8`, before `428f6b2b`, so they are not in the range.
  I checked only that `MAX_HEADERS` (2,000) bounds the count when decoding.
- The release tool (`qubiqoin-release`), the Windows installer
  (`qubiqoin-setup`, beyond confirming it installs per user without
  administrator rights), the packaging, Docker, the websites and the
  cryptography.
- Existing test suites were not run.

## 4. Findings

### QBQ-A3-1: walletd frees a request id when the client hangs up, so the retry pays a second time

- **Severity: high.** An exchange loses funds in a normal situation:
  - its HTTP client times out during the several seconds a send takes, and
  - it retries with the same request id, which is what the request id is
    documented for.

  No attacker is needed.
- **Where:**
  - `apps/qubiqoin-walletd/src/send.rs:456-467`: the `InFlight` guard
    removes the id when it is dropped.
  - `send.rs:480-511`: the guard is created in the `send` handler future.
  - `send.rs:515`: the payment itself runs in `detached(...)`, a separate
    task "so that it finishes even if the client that asked hangs up"
    (`send.rs:444-453`).
  - `apps/qubiqoin-walletd/src/engine.rs:1036`: the request id first
    enters `ledger.requests` in `commit`, which runs after signing.
- **Description:** when the client closes the connection, hyper drops the
  handler future, and with it the `InFlight` guard: the id leaves
  `in_flight` at once. The detached task goes on planning, signing and
  submitting. Its coins are reserved, but the request id is not in the
  ledger until `commit`.

  A retry with the same id in that window passes the `in_flight` check.
  `earlier_attempt` finds no request and answers `Earlier::Nothing`, so
  `plan_payment` builds a second payment from other coins. Both
  transactions are valid and both confirm.

  The window is planning plus signing. The daemon's own log in the test
  shows "signed in 3635 ms" and "signed in 4971 ms" for one input each.
  More inputs or a slow node widen it.
- **Reproduction:** `apps/qubiqoin-walletd/tests/audit3_request_id.rs`
  runs a real devnet node, the miner and the daemon. A proxy delays the
  daemon's node requests by one second.
  1. A raw `sendtoaddress` with id `a3-withdrawal-1` is sent, and the
     connection is closed after 600 ms.
  2. The same call is repeated, retrying while it answers `-4`.
  3. Every transaction is mined.

  Result: two transactions
  (`04c5afa0...5f97`, `ab7b167c...77c4`), and the customer received
  60,000,000 qubit for a payment of 30,000,000.
- **Impact:** a withdrawal is paid twice, possibly many times. Any client
  with a timeout shorter than the send, a proxy that cuts idle requests,
  or a restarted worker triggers it.
- **Fix:** keep the id in `in_flight` until the detached task has finished,
  for example by moving the `InFlight` guard (owning an `Arc<Shared>`)
  into the future passed to `detached`.

  Better still, also record the request in the ledger together with the
  reserved inputs when it is planned (state "planned"). `earlier_attempt`
  then answers "being worked on" or forces those inputs, even across a
  crash.

  Add the test above to CI without `ignore`.

### QBQ-A3-2: the update record stores the trusted release key itself; whoever can write it chooses the key that installs software

- **Severity: medium.** It contradicts the trust model in `trust.rs`
  ("no ... configuration file through which a caller can hand the updater
  a different key") and defeats the root-key recovery for that machine. It
  needs prior write access to the wallet's data folder, so it is not
  remote.
- **Where:**
  - `crates/qubiqoin-update/src/state.rs:431-437`: a hexadecimal key
    bundle in `update-state` becomes `StoredKey::Replaced`.
  - `crates/qubiqoin-update/src/check.rs:553-579` (`key_in_force`): a
    stored key with an epoch above the build's is used as is.
  - `key_record_digest` is stored, but the record and its root signature
    are not, so nothing can be re-verified.
  - The desktop record is `<data dir>/update-state`
    (`apps/qubiqoin-wallet/src/update.rs`, `FileSequenceStore::new`).
- **Description:** writing `key-epoch N`, `key <any bundle>` and any
  64-digit `key-record-sha3-256` into the record makes every later check
  verify manifests with that key. With `N = u64::MAX`:
  - no genuine key record can ever be newer (`KeyRecordNotNewer`);
  - a later build with a higher compiled-in epoch still loses against it
    (`check.rs`, `record.key_epoch <= trust.epoch()` is false);
  - the file lives in the data folder, so reinstalling the wallet keeps it.
- **Reproduction:** `crates/qubiqoin-update/tests/audit3_state.rs`.
  - The ignored test plants epoch 1 with the second TEST key, which the
    root key never named. A manifest signed by that key is accepted, and
    its file is downloaded and verified.
  - The passing test plants `u64::MAX`. A genuine root-signed record at
    epoch 2 is refused as not newer, the genuine manifest gets
    `BadSignature`, and the planted key stays.
- **Impact:**
  - On the desktop: a one-time file write by code running as the user
    becomes persistent code execution through the wallet's own verified
    update path. It survives reinstallation and the project's key rotation,
    and no program file is modified.
  - On a node with the root updater: the record is in
    `/var/lib/qubiqoin-update` (root, 0700), so root access is needed and
    nothing is gained.
  - Another local account cannot write `%APPDATA%` of the user.
- **Fix:**
  - Store the key record bytes and the root signature in the update record
    instead of the bare key, and verify them under the compiled-in root key
    at every load.
  - Refuse a record whose epoch is not backed by a verified key record.
  - Keep the revocation the same way (the revoke record and its
    signature).
  - Until then, refuse `StoredKey::Replaced` whose epoch exceeds that of
    any record seen in this process.

### QBQ-A3-3: a signed manifest in a format the build cannot read counts as release information; the wallet says "This is the newest release"

- **Severity: low.** Operational, and conditional on the publisher. If the
  first release is built without the format-4 reader and format 4 is then
  published, every installation of that release shows a false "up to
  date" while a newer release, possibly mandatory, exists.
- **Where:**
  - `crates/qubiqoin-update/src/check.rs:670-671`: `signed_manifests` is
    counted before the manifest is parsed.
  - `apps/qubiqoin-wallet/src/update.rs:206-228`: an empty release with
    `signed_manifests > 0` becomes `UpdateState::UpToDate`.
- **Description:** the signature of the unreadable manifest verifies, so it
  is counted. Its parse fails (`UnsupportedFormat`), so it does not raise
  the sequence or the freshness. The older readable manifest at the stored
  sequence keeps `last_fresh` current, so freshness stays `Fresh` until
  that manifest expires (30 days by default, at most 90). Until then the
  page says "This is the newest release".
- **Reproduction:** `crates/qubiqoin-update/tests/audit3_format.rs`. A
  manifest that is valid except for its format field (0x0105), signed by
  the TEST release key, gives `release: None`,
  `Malformed(UnsupportedFormat(0x0105))` and `signed_manifests == 1`.
- **Impact:** wallets of an older format stay silently on an old release
  for weeks.
- **Fix:**
  - Count `signed_manifests` only for manifests that parsed. Add an
    `unreadable_format` count, which the wallet shows as "a newer release
    exists that this version cannot read; download it from the release
    page".
  - Ship the format-4 reader in the first mainnet release, or keep signing
    format 3 for every release line that older builds follow.

### QBQ-A3-4 (informational): the format-4 rollout, as found at 09:15 to 09:18

- A format-3 manifest is still accepted and means "everyone from its issue
  time" (`ManifestDocument::schedule`, `Rollout::immediate`). The staged
  rollout of QBQ-A2-1 therefore protects only while the publisher never
  signs format 3 again. `qubiqoin-release` should refuse to write format 3
  for mainnet once format 4 ships.
- `rollout.rs` `the_bucket_is_the_documented_hash` compares against the
  placeholder `"SET-BY-FIRST-RUN"` and fails until the vector is filled in.
- The rest held on reading:
  - halted rollouts are refused before the version step;
  - steps are strictly increasing in offset and share, at most 8, with
    shares from 1 to 10,000;
  - the start cannot be after expiry;
  - the bucket hash binds the installation id, network and version;
  - an unreadable installation id fails the check after the record is
    stored.

### QBQ-A3-5 (informational): `ledger.json` grows without bound and is rewritten whole on every change

- **Where:** `apps/qubiqoin-walletd/src/ledger.rs:211` (`entries`),
  `done`, `meta`, and `save` at `ledger.rs:338`, which serializes the whole
  ledger and is called after every changed scan step and every send.
- **Impact:** an exchange with a million deposit outputs rewrites a JSON
  file of hundreds of megabytes per change. Latency and disk wear grow
  with history. Integrity is fine: writes are atomic, and the wallet file,
  not the ledger, decides what can be spent.
- **Fix:** an append-only journal with compaction, or the embedded
  database the node already uses.

### QBQ-A3-6 (informational): `/v1/name/{name}/history` loads the whole history before paging

- **Where:** `apps/qubiqoind/src/rest.rs:1518`.
- The cost of one request grows with the number of operations on the name.
  Each operation needs a fee and a block, and the route is rate limited.
- **Fix:** page in the store, as `names_by_owner` does.

### QBQ-A3-7 (informational): a walletd built with debug assertions panics at start

- **Where:** `apps/qubiqoin-walletd/src/config.rs:252` (`is_local_url`,
  called from `resolve` inside the async `run`), and `Core::open`. Both
  build a `reqwest::blocking` client on a Tokio runtime thread.
- **Description:** reqwest's debug-only check panics: "Cannot drop a
  runtime in a context where blocking is not allowed" (backtrace through
  `qubiqoin_client::http::NodeClient::new`). Release builds do not run the
  check. CI runs the walletd suites with `--release`.
- **Fix:** resolve the configuration and open the core before entering the
  runtime, or in `spawn_blocking`.

## 5. Properties checked and found to hold

| Property | Evidence |
|---|---|
| A release build never trusts a TEST key. `test-trust-root` replaces the keys and never adds to them. The build script refuses it with `QUBIQOIN_BUILD_NETWORK=mainnet`. `TrustRoot::permits` refuses mainnet. `HttpTransport::new` fails under the feature, so no network request is made. The wallet's `key_permits` refuses `TestOnly` outside `cfg(test)`. The only crate that enables the feature as a normal dependency, `fuzz/harness`, is in a separate workspace, so Cargo never unifies the feature into a workspace build | `trust.rs:166-177`, `build.rs:64-81`, `http.rs:30-38`, `install.rs:99-108`, root `Cargo.toml` members |
| A production trust root is all or nothing. The release key and root key must differ. A compiled-in record must be a root-signed replace that names the compiled-in key | `trust.rs:114-143` and its unit test |
| Key records are root-signed before they are parsed. The epoch must strictly increase. An older record (replace or revoke) replayed by a mirror is ignored. A record signed by the release key is refused. A record that names the root key is refused. A later build's compiled-in epoch supersedes the stored one | `check.rs` `newest_key_record`, `key_in_force`; `rotation_records_move_forward_only_and_need_the_root_key` |
| The update record is written atomically under a lock file, is at most 16 KiB, and is parsed strictly. A damaged record is an error, never a reset. The epoch, the sequence and the times never go back | `state.rs` `update`, `parse`, `advanced_to` |
| Fetching is HTTPS only (`HttpsUrl` and `https_only`). Redirects are checked hop by hop: same origin, or a listed GitHub asset host on the default port. `http://`, protocol-relative and relative locations are refused. One deadline covers the redirect chain and the body. Reads are cut at limit + 1. The conditional cache is in memory and sanitizes validators. GitHub download URLs are built from strict tags, never copied | `fetch.rs`, `url.rs`, `http.rs`, `source.rs` |
| Downloads: the name is validated twice. The file goes into a new 0700 directory with a 128-bit random name, opened with `create_new`. The stream is cut at the signed length + 1. Both hashes are checked in memory and again from disk. A rejected file is removed. At most one download is kept, and links are removed, not followed. Assets are at most 512 MiB. There is no resume, so partial files are never reused | `download.rs` |
| The installer is started only from `<LOCALAPPDATA>\QUBIQOIN\updates\<32 hex>\<name>`, without links or junctions (checked after canonicalization), while the file is held open for shared reading and re-verified through that handle, with fixed arguments. The install is per user, without elevation | `install.rs:157-221`, `qubiqoin-setup` |
| The wallet's local server answers only its own exact `Host` (DNS rebinding is refused). It refuses any other `Origin` (including `null`) and any `Sec-Fetch-Site` other than `same-origin` or `none`. Every `/api/` route except `ping` needs the 256-bit token in a custom header, which a cross-site page cannot send without a preflight, and the preflight is refused. It sends no CORS header. POSTs must be JSON. Bodies are at most 64 KiB. The CSP is self only. Links open only fixed project URLs | `server.rs:84-176`, `link_for`, `project_link` |
| A modified `settings.json` cannot choose what runs. The miner program is the sibling executable. The backend is from a fixed list, numbers are clamped, node URLs are `https://` or private `http://`, and peers are `host:port`. There is no shell. Update sources and keys cannot be set at all | `settings.rs` `sanitize`, `miner.rs` `args`, `update.rs` test `sources_and_key_cannot_be_given_from_outside` |
| walletd refuses `Origin`, checks that `Host` is local and authenticates before reading the body. Bodies are at most 8 MiB within 60 s. Request heads time out after 30 s. At most 128 connections and 50 requests per batch. Failed authentication is delayed. A request id is bound to a digest of the destinations | `server.rs`, `send.rs:201-293` |
| Address reuse: `getnewaddress` saves the state before it answers. The signer copies the `issued` marks into the wallet file. The key table keeps `issued` across saves | `rpc.rs:433-448`, `signer.rs:185`, `state.rs` key table |
| The node honours `X-Real-IP` only from loopback and the listed proxies. A loopback request with the header is never treated as local. IPv6 budgets are per /64 | `guard.rs:220-252` |
| Cache policy: errors, non-GET answers, unconfirmed transactions, the mempool, health, unspent outputs and node-private routes are `no-store`. ETags only for bodies of at most 256 KiB | `cache.rs` |
| `/v1/txproof` loads the block off the async threads, checks that the index points at the txid, and includes the witness path | `rest.rs:862-903` |
| The in-range P2P diff adds counts, latency rounded up to 10 ms, and a country code from operator data (two upper-case letters). No address leaves the layer | `crates/qubiqoin-p2p` diff |

## 6. Launch recommendation

**Genesis: no blocker found in this scope.** None of the findings touches
consensus or the node's acceptance of blocks.

**Blockers before the first release:**

- **QBQ-A3-1 blocks shipping `qubiqoin-walletd` to exchanges.** The fix is
  small. Until it is merged, do not hand the daemon to an exchange.
  Instructing operators to "never retry on timeout" defeats the purpose of
  request ids and cannot be relied on.

**Before the first automatic update reaches users:**

- **QBQ-A3-2:** fix it in the first release if possible, because the first
  release defines the record format later builds must read. At the latest,
  fix it before any key rotation.
- **QBQ-A3-3:** decide now whether the first release contains the format-4
  reader. If it does not, never publish format-4 manifests on its line.
  Fix the counting either way.
- QBQ-A2-1 (staged rollout) is being addressed by the format-4 work, which
  was unfinished at 09:18. Re-audit it once it is complete, including
  QBQ-A3-4.

## 7. Limits

- One working session. The update crate changed under the review. The
  state audited is the one at 09:15 to 09:18.
- QBQ-A3-1 was reproduced on a loopback devnet with a proxy that slows the
  node by one second. Without the proxy the window is the signing time
  alone, 3.6 to 5 seconds per input as logged by the daemon.

## 8. Resolution

Added on 2026-12-05 by the release and node engineer, for the two findings
in `crates/qubiqoin-update` and the format-4 notes of QBQ-A3-4. The
auditor's text above is unchanged. Not audited again; uncommitted at the
time of writing.

| Id | Status | Change | Files | Tests |
|---|---|---|---|---|
| QBQ-A3-2 | Fixed | No trust is persisted that cannot be verified again. The update record (format 3) keeps the key record itself with the root key's signature in `update-state.key-record` (`qubiqoin-key-record 1`, `record <hex>`, `signature <hex>`), and its own `key` line is only `builtin` or `record`. The epoch and the key are derived from the record bytes; at every check, before anything else, the stored record is verified with the compiled-in root key over its exact bytes (both components), parsed, and refused if it names the root key, exactly like a fetched record. A record that fails (or a build without a root key) is dropped with the sequence line that belonged to it (`SequenceStore::discard_key_record`, the only way the epoch goes down), the compiled-in keys apply, and the check reports why (`CheckReport::ignored_state`; the wallet logs `update_state_ignored`, the node warns). A format-2 record that names a bare key or a revocation, and a format-3 record whose key record file is missing, damaged, of another hash or another epoch, are read with their key part dropped and the same report. The anti-rollback memory stays unauthenticated; the specification (section 8, "Why the rest of the record may stay unauthenticated") states the argument: raising it can only cause refusals or warnings; lowering it or deleting the file can at worst bring back a manifest the release key genuinely signed, that is unexpired and newer than the running version, which is what deleting the file always allowed; no write to any file can make a key trusted that the root key did not name. | `crates/qubiqoin-update/src/{state,check,lib}.rs`; `apps/qubiqoin-wallet/src/{update,app}.rs`; `apps/qubiqoind/src/selfupdate/agent.rs`; spec sections 8 and 13 | `audit3_state::a_planted_update_record_cannot_name_a_release_key` (the auditor's test, enabled, assertions unchanged); `audit3_state::rotation_records_move_forward_only_and_need_the_root_key` unchanged and passing; the mechanism test `a_planted_maximal_epoch_outlives_every_genuine_key_record` asserted the defect (the planted key stays) and became `a_planted_maximal_epoch_is_dropped_and_the_genuine_key_record_applies` with the fixed property; `state::tests::a_key_is_never_read_from_the_record_itself` and the updated record tests; `tests_keys::the_replaced_key_survives_a_restart` (a tampered signature in the stored record: dropped, reported, the build's key applies) |
| QBQ-A3-3 | Fixed | `signed_manifests` counts only manifests that carry a valid signature **and** parse. A validly signed manifest of a format above 4 is reported as `CheckReport::newer_format`; the wallet shows the state "A newer release exists that this version cannot read" (tone `bad`, banner, install by hand) and never "This is the newest release"; the node logs it. Decision: the first mainnet release ships the format-4 reader (it is built from this code), so no build in use reads format 3 only, and format 4 is what the release tool writes from the first release on; `website/release.py` reads formats 3 and 4. | `crates/qubiqoin-update/src/check.rs`; `apps/qubiqoin-wallet/src/update.rs`; `apps/qubiqoind/src/selfupdate/agent.rs`; `website/release.py`, `website/tests/test_release.py`; spec section 7 | `audit3_format::a_manifest_this_build_cannot_read_is_not_current_release_information` (the auditor's test, enabled, assertions unchanged); `tests::{unsupported_manifest_format_rejected, wrong_project_id_rejected}` (format 5 gives `newer_format`, a malformed manifest counts for nothing); wallet `a_staged_or_halted_release_is_shown_and_not_installed` (the `NewerFormat` state) |
| QBQ-A3-4 | Addressed | The placeholder vector is filled in (`79cbbe263808f44a`, bucket 2927, also in the specification, section 20). `qubiqoin-release manifest` writes format 4 only and `qubiqoin-release sign` refuses a format-3 manifest, so the release key does not sign one again. A format-3 manifest is still read as "everybody from its issue time", which is its meaning as signed. | `crates/qubiqoin-update/src/rollout.rs`; `apps/qubiqoin-release/src/commands.rs` | `rollout::tests::the_bucket_is_the_documented_hash`; release tool `sign_refuses_what_it_should_not_sign` |

## 8. Resolution

Added on 2026-12-05 by the release and node engineer, for the two findings
in `crates/qubiqoin-update` and the format-4 notes of QBQ-A3-4. The
auditor's text above is unchanged. Not audited again; uncommitted at the
time of writing.

| Id | Status | Change | Files | Tests |
|---|---|---|---|---|
| QBQ-A3-2 | Fixed | No trust is persisted that cannot be verified again. The update record (format 3) keeps the key record itself with the root key's signature in `update-state.key-record` (`qubiqoin-key-record 1`, `record <hex>`, `signature <hex>`), and its own `key` line is only `builtin` or `record`. The epoch and the key are derived from the record bytes; at every check, before anything else, the stored record is verified with the compiled-in root key over its exact bytes (both components), parsed, and refused if it names the root key, exactly like a fetched record. A record that fails (or a build without a root key) is dropped with the sequence line that belonged to it (`SequenceStore::discard_key_record`, the only way the epoch goes down), the compiled-in keys apply, and the check reports why (`CheckReport::ignored_state`; the wallet logs `update_state_ignored`, the node warns). A format-2 record that names a bare key or a revocation, and a format-3 record whose key record file is missing, damaged, of another hash or another epoch, are read with their key part dropped and the same report. The anti-rollback memory stays unauthenticated; the specification (section 8, "Why the rest of the record may stay unauthenticated") states the argument: raising it can only cause refusals or warnings; lowering it or deleting the file can at worst bring back a manifest the release key genuinely signed, that is unexpired and newer than the running version, which is what deleting the file always allowed; no write to any file can make a key trusted that the root key did not name. | `crates/qubiqoin-update/src/{state,check,lib}.rs`; `apps/qubiqoin-wallet/src/{update,app}.rs`; `apps/qubiqoind/src/selfupdate/agent.rs`; spec sections 8 and 13 | `audit3_state::a_planted_update_record_cannot_name_a_release_key` (the auditor's test, enabled, assertions unchanged); `audit3_state::rotation_records_move_forward_only_and_need_the_root_key` unchanged and passing; the mechanism test `a_planted_maximal_epoch_outlives_every_genuine_key_record` asserted the defect (the planted key stays) and became `a_planted_maximal_epoch_is_dropped_and_the_genuine_key_record_applies` with the fixed property; `state::tests::a_key_is_never_read_from_the_record_itself` and the updated record tests; `tests_keys::the_replaced_key_survives_a_restart` (a tampered signature in the stored record: dropped, reported, the build's key applies) |
| QBQ-A3-3 | Fixed | `signed_manifests` counts only manifests that carry a valid signature **and** parse. A validly signed manifest of a format above 4 is reported as `CheckReport::newer_format`; the wallet shows the state "A newer release exists that this version cannot read" (tone `bad`, banner, install by hand) and never "This is the newest release"; the node logs it. Decision: the first mainnet release ships the format-4 reader (it is built from this code), so no build in use reads format 3 only, and format 4 is what the release tool writes from the first release on; `website/release.py` reads formats 3 and 4. | `crates/qubiqoin-update/src/check.rs`; `apps/qubiqoin-wallet/src/update.rs`; `apps/qubiqoind/src/selfupdate/agent.rs`; `website/release.py`, `website/tests/test_release.py`; spec section 7 | `audit3_format::a_manifest_this_build_cannot_read_is_not_current_release_information` (the auditor's test, enabled, assertions unchanged); `tests::{unsupported_manifest_format_rejected, wrong_project_id_rejected}` (format 5 gives `newer_format`, a malformed manifest counts for nothing); wallet `a_staged_or_halted_release_is_shown_and_not_installed` (the `NewerFormat` state) |
| QBQ-A3-4 | Addressed | The placeholder vector is filled in (`79cbbe263808f44a`, bucket 2927, also in the specification, section 20). `qubiqoin-release manifest` writes format 4 only and `qubiqoin-release sign` refuses a format-3 manifest, so the release key does not sign one again. A format-3 manifest is still read as "everybody from its issue time", which is its meaning as signed. | `crates/qubiqoin-update/src/rollout.rs`; `apps/qubiqoin-release/src/commands.rs` | `rollout::tests::the_bucket_is_the_documented_hash`; release tool `sign_refuses_what_it_should_not_sign` |

### Resolution: qubiqoin-walletd (QBQ-A3-1, QBQ-A3-5, QBQ-A3-7)

Added on 2026-12-05 by the wallet engineer. The auditor's text and the
rows above are unchanged. Not audited again; uncommitted at the time of
writing. `qubiqoin-wallet-core` was not changed.

| Id | Status | Change | Files | Tests |
|---|---|---|---|---|
| QBQ-A3-1 | Fixed | A request id is reserved on disk before anything is signed and stays bound to one outcome. In one step on the engine's single thread the id is looked up, the payment is planned, and its coins and the id are reserved (state `in_progress`, with the digest of the destinations and amounts and the id of the transaction being made: a transaction id does not cover the signatures); the wallet state and `ledger.json` are then written (each to a new file, flushed with `sync_all`, renamed) before the signer starts. The whole send runs in a spawned task from that first step on, so a client that hangs up stops nothing and frees nothing; the in-memory `in_flight` set and its drop guard are removed. Outcomes: `in_progress` (a send with the id is answered `-4` "is being worked on", naming the transaction, and starts nothing); `sent` (the transaction is bound to the request in the same write that records it; the id returns it and builds nothing; a transaction refused by every node or abandoned is still replaced by one that spends one of its coins); `failed` (it ended before its transaction was recorded, so no node was handed one; a send with the id answers the same code, for good). The same id with another payment is `-8` "used for another payment" in every state. Errors before the reservation (parameters, locked, scanning, funds, fee, Transaction Guard) record nothing. At start, before the port is bound, every request still `in_progress` is decided from the files: `sent` if its transaction is in the wallet state (also when the daemon stopped between writing the wallet state and the ledger), otherwise `failed` ("the daemon stopped before the transaction for this request was recorded") with its coins free; a transaction is handed to a node only after it is recorded, so no other case exists. A failure that cannot be written leaves the request `in_progress` until the next start decides it from disk. New method `getrequest` (state, txid, txids, broadcast, confirmations, error). A send without an id is documented as not idempotent, as in Bitcoin Core, and stays accepted by default; `--require-request-id` (`requirerequestid=1`) refuses it with `-8`. Reason for the default: the daemon's contract is Bitcoin Core's methods and parameters, and a two-parameter `sendtoaddress` must keep working for existing integrations; the integration guides recommend the flag. | `apps/qubiqoin-walletd/src/{send,engine,ledger,rpc,server,config,help}.rs`; `docs/integration/{walletd,exchanges}.md`; `tools/exchange-sim/exchange_sim.py` | `audit3_request_id::a_retry_after_a_hang_up_does_not_pay_twice` (the auditor's test: `ignore` removed, assertion unchanged, layout changed by `cargo fmt` only): `ok. 1 passed`. New `request_ids` (9 tests, 30 checks): two connections with one id that both hang up, a third send during signing `-4`, another amount `-8`, one transaction, the customer paid once; the daemon killed after the reservation, during signing and after signing (each: restarted, `failed`, coins free, the retry answers that failure and builds nothing, a new id pays once), and between writing the wallet state and the ledger, after recording before the broadcast, and after the broadcast before its answer is recorded (each: restarted, `sent`, the retry returns that transaction, the customer paid exactly once); `--require-request-id`. Unit tests `ledger::tests::{a_request_is_bound_to_one_outcome, requests_in_progress_are_decided_from_what_is_on_disk}`, `config::tests::a_request_id_is_optional_unless_the_operator_requires_it`. Exchange simulator: new scenario, a client that gives up after 0.5 s during signing and retries with the same id (`-4` nine times, then the txid; the customer paid exactly once) |
| QBQ-A3-5 | Fixed: the rewrite no longer grows with the history; nothing is dropped | Entries of `ledger.json` whose block has at least 1,000 blocks on top (`ARCHIVE_DEPTH`; the wallet follows reorganisations of up to 288 blocks) move, 10,000 at a time and with their `done` keys, into `ledger-archive/part-NNNNNNNN.json`, written once (atomically, flushed) and never changed. `ledger.json` names each part with its tagged SHA3-256 hash and its counts, and is then version 2, which an older daemon refuses instead of reading it without its archive. At load the parts are put in front of the recent entries, so `listtransactions`, `listsinceblock` (with `removed`) and `gettransaction` see what they saw before; a missing or changed part stops the daemon at start, as a damaged `ledger.json` does. A scan from the birthday, or a reorganisation that would reach an archived entry, takes the archive back first; the parts are removed only after a `ledger.json` that no longer names them is on disk, and a part name is not reused while the ledger on disk may name it. Not changed: the comments and broadcast states of sent transactions (`meta`), the `done` keys of transactions without entries, and memory, which still holds the whole history | `apps/qubiqoin-walletd/src/ledger.rs` | `ledger::tests::deep_entries_go_into_archive_parts_and_come_back_whole` (2,500 entries in parts of 500: three parts, a round trip gives the same ledger, the rewritten file is less than half of the whole one, a changed part is refused); `ledger::tests::a_scan_from_the_birthday_takes_the_archive_back` (parts removed after the rescan, version 2 while parts exist) |
| QBQ-A3-7 | Fixed | The configuration, the lock of the data directory, `Core::open` (the node clients), the port (a standard listener, handed to the runtime later) and the cookie are done in `server::prepare` before the Tokio runtime is built (`server::main_with`); `server::serve` runs inside it. The blocking HTTP client is no longer made or dropped on a runtime thread | `apps/qubiqoin-walletd/src/{server,main}.rs` | `startup::the_daemon_starts_answers_and_stops_in_this_build_profile`, in a debug build (`cargo test --target-dir .local\a3fix-target -j 6 -p qubiqoin-walletd --test startup`: `ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.20s`) and in the release run below |

Verification (Windows 11, Rust 1.98.0, `--target-dir .local\a3fix-target -j 6`,
`QUBIQOIN_BIN_DIR` = `.local\a3fix-target\release`, loopback ports from
`devnet::port`):

- `cargo fmt -p qubiqoin-walletd -p qubiqoin-wallet-core -- --check`: no
  difference.
- `cargo clippy --release -p qubiqoin-walletd -p qubiqoin-wallet-core --all-targets -- -D warnings`:
  no warning.
- `cargo test --release -p qubiqoin-walletd -p qubiqoin-wallet-core`:
  wallet-core lib 59 passed; `audit_wallet_core` 10; `fixes` 3;
  `fuzz_regress_psqt` 2 passed, 1 ignored (unchanged); `fuzz_regress_transfer`
  2; `wallet` 17; walletd lib 20; `audit3_request_id` 1 (77.14 s);
  `audit_walletd` 14; `daemon` 18; `reorg` 5; `request_ids` 9 (59.03 s);
  `resilience` 9; `restore` 4; `startup` 1. No failure.
- `python tools\exchange-sim\exchange_sim.py --bin .local\a3fix-target\release --port-base 47380`:
  `67 passed, 0 failed in 126 s`.

Limits: the crash tests kill the process; a power loss was not run, and on
Windows the rename that replaces a file is not flushed separately. A ledger
large enough to be archived was run in unit tests only. `stop` does not wait
for a send whose client has hung up; such a send is decided at the next
start like a crash. QBQ-A3-6 is outside walletd and was not changed.
