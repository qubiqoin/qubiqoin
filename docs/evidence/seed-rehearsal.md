# Seed host rehearsal on devnet (2026-12-05)

The mainnet deployment of the seed node, rehearsed on the real seed host with
the development network (devnet), from the same package build and the same
script that mainnet will use.

**Result: PASS**, after three fixes to `deploy/server/04-node.sh` (one of them
would have made the mainnet install fail; see "Script changes"). The websites
answered 200 after every step. Mainnet itself was not touched: the node
refuses it until launch, and nothing was configured for it.

| | |
|---|---|
| Host | `qbq-seed1`, root@187.7.72.137, `srv2049689`, Ubuntu 24.04, kernel 6.8.0-151-generic, 8 CPUs, 32 GB, Caddy 2.6.2 |
| Operator machine | Windows 11, PowerShell, Docker Desktop, 32 logical CPUs |
| Time | 2026-12-05 02:22 to 02:55 (UTC+4); host clock UTC (22:22 to 22:55 on 2026-12-04) |
| Network | devnet, chain id `qubiqoin-devnet-1`, genesis `3f34fdb367b81939eaf93d81cfa5ca9c186974ba1f605e09bc24863f85f4d29d` (difficulty rule A), confirmed by both nodes |

## 1. What was built

A snapshot of the working tree, not `git archive`, because the consensus
changes of that night were not committed yet.

| | |
|---|---|
| `git rev-parse HEAD` | `081bfc54d8fb4083abde17ea0ba580accc64363e05260a8ed37bcd6fb1afb25e` ("Web origin: Cloudflare to origin authenticated both ways (QBQ-S-4)", commit time 1796419674) |
| `git status --short \| Measure-Object` at the snapshot | **267** entries (02:24:44 +04:00). Another engineer was committing in the same tree; the count was 287 when this document was written, so the snapshot is the reference, not the tree as it is now |
| Snapshot | `robocopy . %TEMP%\qbq-rehearsal-ctx /E` excluding `target`, `.local`, `.git`, `website\dist`, `fuzz\corpus`, `fuzz\findings`: 105.17 MB, 12 s |
| Line endings | The checkout has CRLF in some text files (`core.autocrlf=false`, `* text=auto`); the build stops at its own toolchain check on CRLF, and the programs embed some files. In the snapshot, 49 files that git lists as text with CRLF in the working tree (`git ls-files --eol`, tracked and untracked) were converted to LF; files marked `-text` were left alone. Afterwards no file under `crates`, `apps`, `docs`, `deploy` held CRLF except binaries |

Build (the existing tooling, `deploy/docker/Dockerfile` target `dist`), in the snapshot:

```powershell
docker build --progress=plain -f deploy/docker/Dockerfile --build-arg CARGO_BUILD_JOBS=12 `
  --build-arg SOURCE_DATE_EPOCH=1796419674 `
  --build-arg VCS_REF=081bfc54d8fb4083abde17ea0ba580accc64363e05260a8ed37bcd6fb1afb25e-dirty `
  --target dist --output "type=local,dest=<repo>\.local\rehearsal-dist" .
```

161.9 s, exit 0; toolchain check "rust-toolchain.toml pins 1.98.0; this image has 1.98.0".

| File (`.local/rehearsal-dist/`) | Bytes | SHA-256 |
|---|---:|---|
| `qubiqoin_0.1.0_amd64.deb` | 4,634,300 | `d02911357c3d0c644d43aaba9d67a2d5b5430542e419c94747afce51f6ceb4e2` |
| `qubiqoin-0.1.0-linux-x86_64.tar.gz` | 6,866,064 | `24baaab7e15f130a1c35a65d6228df540cc5519e95e9974544d97e71a7ec0213` |
| `qubiqoind` (in both) | | `08e10be3c97f3827042da732c2138ea73e83f154eb1865779763f51f60dcd350` |
| `qubiqoin-miner` (in both) | | `b6ad467ee050365346dd9d663e50ea2cfc42ee26abe8b729522a978f284c0fa6` |

Windows programs from the same snapshot:
`cargo build --release -p qubiqoind -p qubiqoin-miner -p qubiqoin-wallet-cli --target-dir .local\rehearsal-target -j 8`,
155.8 s, exit 0 (`qubiqoin-wallet-cli` added to make the payout address).

## 2. Install on the seed host (`04-node.sh devnet`)

```powershell
scp .local\rehearsal-dist\qubiqoin_0.1.0_amd64.deb qbq-seed1:/root/qubiqoin_0.1.0_amd64.deb
Get-Content deploy\server\04-node.sh -Raw | ssh qbq-seed1 "tr -d '\r' | bash -s -- /root/qubiqoin_0.1.0_amd64.deb devnet d02911357c3d0c644d43aaba9d67a2d5b5430542e419c94747afce51f6ceb4e2"
```

Before: no `qubiqoin` package, no `/var/lib/qubiqoin`, listening only 22,
443 and the resolver; 24 ufw rules (22 limited, 443 from Cloudflare's 22
ranges); `/etc/caddy/Caddyfile` byte-identical to `deploy/caddy/Caddyfile`
(SHA-256 `188bfb45...56daf`).

| Run | Script | Result | Wall time (incl. ssh) |
|---|---|---|---:|
| 1 | as found | **14 of 14 checks ok**, exit 0; package SHA-256 checked; "starting qubiqoind.service", process 20464, user `qubiqoin`; genesis `3f34fdb367b81939`, height 0. Two defects seen on this host (fixes 1 and 2) | 20.0 s |
| 2 | fixes 1, 2 | 14 of 14 ok; "nothing changed: qubiqoind.service keeps running", **same process 20464**, ufw rule count unchanged (2: v4 and v6), no needrestart output | 11.6 s |
| 3 | fixes 1-3 | another build of 0.1.0 (the same package with one byte appended to `qubiqoind`): "another build of the same version is installed: reinstalling", new process 24067, installed program changed to the other build, 14 of 14 ok | not timed |
| 4 | fixes 1-3 | the rehearsal package again: reinstalled, installed `qubiqoind` back to `08e10be3...`, process 24704, 14 of 14 ok | not timed |
| 5 | fixes 1-3 | "nothing changed", **same process 24704**, 14 of 14 ok, height 635 kept, `dpkg --verify` clean except the conffile the script writes | not timed |

The 14 self-checks of the script, all `ok` in runs 1 to 5: service active,
enabled, runs as `qubiqoin`, API answers on 127.0.0.1:42334 for devnet,
archive mode, P2P 42333 on every address, API 42334 on 127.0.0.1 only, API
NOT reachable on 187.7.72.137, P2P reachable on 187.7.72.137, ufw active,
ufw allows 42333/tcp, no ufw rule for an API port, data directory owned by
`qubiqoin`, chain database in `/var/lib/qubiqoin/devnet`.

From the operator machine (outside), after run 1:

| Check | Result |
|---|---|
| `curl http://187.7.72.137:42334/v1/info` | no answer: curl exit 28 (timeout, 8 s); `Test-NetConnection -Port 42334`: False |
| `Test-NetConnection 187.7.72.137 -Port 42333` | True |
| `https://qubiqoin.com/`, `https://qubiqoin.org/` | 200, 200 |
| Caddy | not restarted (active since 21:27:14 UTC, before the rehearsal) |

Unit in force: `User=qubiqoin`, `ProtectSystem=strict`, `NoNewPrivileges=yes`,
`Restart=on-failure`. Memory of the node at height 635: 20 MB. Archive data
directory at height 635: 15 MB.

## 3. A miner on the operator machine, synchronised through the seed

`qubiqoind --help` has no `--seed` or `--connect`; the option is `--peer host:port`.

```powershell
$env:QUBIQOIN_WALLET_PASSWORD = "<throwaway test password>"
qubiqoin-wallet-cli --network devnet --wallet .local\rehearsal\wallet\wallet.qbq --offline new --phrase-out .local\rehearsal\wallet\phrase.txt --birthday 0
qubiqoin-wallet-cli --network devnet --wallet .local\rehearsal\wallet\wallet.qbq --offline mining-address
#   dqbq1q67qnfzm47jc5u0tcqfp67290mdsqyp4cl32ymjcvlxf0yesyndpsdzwmts   (throwaway; phrase only in the file, never shown; deleted at the end)
qubiqoind --network devnet --data-dir .local\rehearsal\node --no-seeds --peer seed1.qubiqoin.com:42333 `
          --listen 127.0.0.1:42841 --rpc 127.0.0.1:42840 --mode archive
qubiqoin-miner --node http://127.0.0.1:42840 --address dqbq1q67qnfzm47jc5u0tcqfp67290mdsqyp4cl32ymjcvlxf0yesyndpsdzwmts --backend cpu --threads 4
```

| Check | Result |
|---|---|
| Local node connects to the seed by name | 1 peer within 8 s; both report genesis `3f34fdb3...f4d29d` |
| Mining | **600 blocks in 3 min 47 s** (02:33:45 to 02:37:32 +04:00); 250 in the first 30 s at the starting difficulty, then difficulty rose (143,840 at height 387); 86 kH/s on 4 threads; 0 stale, 0 rejected |
| Same tip on both (miner stopped) | **height 600, tip `9dd747f79f3dbcf9d4bfa2a62981525c881a2259e3741ec4930971072d2e1621` on both** (seed queried with `ssh qbq-seed1 curl -s http://127.0.0.1:42334/v1/info`) |
| Supply invariant at 600 | both: issued 300,000,000,000 = pool 2,553,903,361 + unpaid 0 + utxo 297,446,096,639, and issued = 5 QBQ x 600: **holds** |
| Seed's peer count | 1 (inbound: the operator machine's node, the only other devnet node) |
| During mining | the seed followed at the tip (15 polls over 60 s: same height as its peer every time) |
| Observation | once, during the first burst (about 10 blocks per second), the seed showed `peers 0` and height 182 while the miner's node was at 387; about 20 s later the connection was back and the seed went from 182 to 425 in about 1 s (log: tip 200 at 22:34:41.4, 400 at 22:34:42.4). No warning or error line on either node at log level info. Not seen again at normal block rates |

Restart resilience:

| Test | Result |
|---|---|
| Seed: `systemctl stop` while mining (0.044 s), down 20 s, `systemctl start` | active, new process 21882; caught up from 603 to its peer's height 610 by the first poll, **within 2 s of the start**; then followed every block |
| Seed: `systemctl restart` while mining | **0.06 s**; process 22101; reopened at 626; peer reconnected within 5 s (22:39:29); 628 = peer's height, then 629; `NRestarts=0` (no failure restarts) |
| Local node: miner stopped, local node stopped (TerminateProcess, as hard as SIGKILL), **61 s down** | while it was down, a miner ran on the seed for 40 s (`setpriv` as `nobody`, `nice 19`, 2 threads) and mined 4 blocks, 631 to 635 |
| Local node restarted | "chain loaded height=631", no warning, no repair; **at the seed's tip 635 (`b81aa87b3972abf1e1320c1d99cfbe7384e676a1af00372cb16b9114d8d40529`) 0.8 s after the process started** |
| Supply invariant at 635 | both: issued 317,500,000,000 = pool 2,102,693,177 + unpaid 0 + utxo 315,397,306,823: **holds** |
| Websites after each step | 200, 200 |

## 4. The API reverse proxy (`deploy/caddy/api.Caddyfile.snippet`)

Not installed into the live Caddyfile, no DNS record created. Everything ran
in `/tmp/qbq-caddy-test` on the host (removed afterwards) with throwaway
Caddy processes on 127.0.0.1; the live Caddy stayed as it was (same file
hash, same start time).

Adaptations to Caddy 2.6.2 and to the live Caddyfile (the snippet as found
did not load):

1. `http://api.qubiqoin.com, https://api.qubiqoin.com { tls internal; import https_only ... }`
   became `https://api.qubiqoin.com { import cloudflare_tls ... }`. The live
   Caddyfile has no `(https_only)` snippet and no port 80 (Cloudflare
   redirects plain HTTP at its edge); the API site must present the same
   Cloudflare Origin certificate and require the same Authenticated Origin
   Pulls client certificate (`trusted_ca_cert_file`, which 2.6.2 supports;
   the snippet never used `trust_pool`). First error: "File to import not
   found: https_only".
2. `header Origin https://qubiqoin.com https://qubiqoin.org` (two values in one
   header matcher) is not accepted by 2.6.2 ("malformed header matcher:
   expected field"): one `header Origin <value>` line per value, in
   `@site_origin` and `@preflight`; matchers on the same field are OR'ed.
3. Comments: the header names `(cloudflare_tls)` and the test date; the
   check list says 301 from Cloudflare's edge instead of 308 from the origin.

Results:

| Check | Result |
|---|---|
| `caddy validate --adapter caddyfile` of the live `/etc/caddy/Caddyfile` + the snippet | **exit 0, "Valid configuration"** (with "enabling strict SNI-Host enforcement because TLS client auth is configured") |
| `curl --resolve api.qubiqoin.com:443:127.0.0.1 https://api.qubiqoin.com/v1/info` against the live Caddy | refused: curl exit 60 (the Cloudflare Origin certificate is not in curl's trust store; the api block is not installed) |
| The combined config in a throwaway Caddy on 127.0.0.1:18443, plain curl with SNI `api.qubiqoin.com` | TLS 1.3 handshake with the certificate `CN=CloudFlare Origin Certificate`, SAN `*.qubiqoin.com, *.qubiqoin.org, qubiqoin.com, qubiqoin.org`; the server asks for a client certificate from `CN=origin-pull.cloudflare.net`; **"tlsv13 alert certificate required"**, curl exit 56. As expected, client auth refuses a local curl |

Because of that, the routes were tested with the proxy's equivalent request:
the same api block with only the TLS line removed, on
`http://api.qubiqoin.com:18480` bound to 127.0.0.1, in front of the devnet
node (`127.0.0.1:40334` replaced by `127.0.0.1:42334`), with
`curl --resolve api.qubiqoin.com:18480:127.0.0.1`:

| Request | Result |
|---|---|
| `GET /v1/info` | 200, devnet, height 635 (`public_api: false`: the devnet node does not run with `--public-api`); `Strict-Transport-Security: max-age=31536000`, `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer`, `Vary: Origin`, `Cache-Control: public, max-age=5` from the node, no `Server`, no `Access-Control-Allow-Origin` |
| `Origin: https://qubiqoin.com` / `https://qubiqoin.org` | `Access-Control-Allow-Origin` echoes that origin |
| `Origin: https://example.org` | no `Access-Control-Allow-Origin` (the node's `*` removed) |
| `HEAD /v1/info` | 200 |
| What the node receives (a capture listener in place of the node), client sent `X-Real-IP: 203.0.113.9` and `X-Forwarded-For: 198.51.100.7` | `X-Real-Ip: 127.0.0.1` (the client's value replaced), no `X-Forwarded-For` |
| `POST /rpc`, `POST /v1/mining/template`, `GET /nope` | 404 `{"error":{"code":"not_found","message":"no such endpoint"}}` from Caddy |
| `POST /v1/tx` with an invalid body | the node's own 422 `bad_request` (passed through) |
| `POST /v1/tx` with 3 MiB | 413 |
| `OPTIONS /v1/tx` from `https://qubiqoin.com` | 204, `Access-Control-Allow-Methods: GET, POST`, `-Headers: Content-Type`, `-Max-Age: 600`, `Access-Control-Allow-Origin: https://qubiqoin.com` |
| `OPTIONS /v1/tx` from `https://example.org` | 404 |
| `GET /v1/ws` with WebSocket upgrade headers | `101 Switching Protocols` |
| `GET /v1/node/self` directly on the node without `X-Real-IP` / with any `X-Real-IP` | 200 / 404: the node answers it only to its own computer and treats every proxied request as remote |

Not tested: requests from Cloudflare's address ranges (the
`CF-Connecting-IP` branch); a real browser; the node in `--public-api`
mode. Open points found, for the API go-live (not for the mainnet node):

- **The API node must run with `--public-api`** (the snippet says so). With
  the settings `04-node.sh` writes it does not, and `GET /v1/*` (for example
  the peer list) would pass the proxy. `04-node.sh` has no option for it
  yet, and its check "the node is in archive mode" reads `/v1/node/self`,
  which `--public-api` turns off. Decide before the api block goes live.
- `encode` adds `Vary: Accept-Encoding` and the deferred `Vary "Origin"`
  then replaces it: a gzip answer carried `Vary: Origin` only. Harmless
  behind Cloudflare, which fetches from the origin with compression and
  serves each client itself; the one-line correction, if wanted, is
  `Vary "Origin, Accept-Encoding"` in `(api_cors)`. Not changed: not a
  2.6.2 adaptation.
- A 2 KiB body on `GET /v1/info` got 200, not 413: the 1 KiB limit only
  acts when the body is read, and the node ignores the body of a GET.
- A page's `POST /v1/tx` with an `Origin` header through the proxy was not
  tested against a node; the node's `--api-origin` option governs such POSTs.

The final block to add to `/etc/caddy/Caddyfile` (after the existing sites)
when the API goes live is the whole of `deploy/caddy/api.Caddyfile.snippet`
as it is now: the snippets `(api_cors)` and `(api_upstream)` and the site
`https://api.qubiqoin.com { import cloudflare_tls ... }`, which proxies to
`127.0.0.1:40334`. The DNS record needed then, in the `qubiqoin.com` zone:

```text
api.qubiqoin.com.  A  187.7.72.137   proxied (orange cloud), TTL Auto
```

Proxied, unlike `seed1`: the origin admits 443 only from Cloudflare and
only with Cloudflare's client certificate; Authenticated Origin Pulls is on
for the zone, so it covers the new name. No record was created.

## 5. Clean-up

On the host (`systemctl disable --now qubiqoind`, `rm -rf /var/lib/qubiqoin/devnet`,
`ufw --force delete allow 42333/tcp`, scratch files removed):

| What is left | State |
|---|---|
| Package `qubiqoin` 0.1.0 (the rehearsal build) | installed; `/usr/bin/qubiqoind` `08e10be3...`, `/usr/bin/qubiqoin-miner` `b6ad467e...`; `dpkg --verify` clean. Kept by design: `04-node.sh mainnet` replaces it with the release package (fix 3) |
| Units | `/usr/lib/systemd/system/qubiqoind.service` and `qubiqoin-miner.service`: both **inactive and disabled** |
| `/etc/qubiqoin/qubiqoind.env` | back to the package's default (`QUBIQOIN_NETWORK=mainnet`, `QUBIQOIN_EXTRA_ARGS=` empty); `04-node.sh` rewrites it |
| User `qubiqoin` (uid 106), `/var/lib/qubiqoin` | kept (the package's); the directory is **empty** |
| Firewall | 24 rules, exactly those before the rehearsal; no rule for 40333, 41333, 42333 or an API port; 42333 closed from outside (`Test-NetConnection`: False) |
| Listening | 22, 443 and the local resolver only; no qubiqoin process |
| Removed | `/root/qubiqoin_0.1.0_amd64.deb`, `/tmp/qbq-caddy-test`, the devnet chain and node identity |
| Not removable | the devnet lines in the systemd journal |

On the operator machine: the local node and miner stopped (no process from
`.local\rehearsal-target` left); the throwaway wallet, its phrase file and
the local chain deleted; the snapshot in `%TEMP%` deleted. Kept (ignored by
git): `.local/rehearsal-dist/` (the packages), `.local/rehearsal-target/`
(the Windows programs), `.local/rehearsal/logs/` (build, install, proxy and
node logs). No container was left: the only one created, `qbq-shellcheck`,
ran with `--rm`. The `qbq-l600-*` containers and others that predate the
rehearsal were not touched.

## Script changes (`deploy/server/04-node.sh`)

1. **`export NEEDRESTART_SUSPEND=1`** next to `DEBIAN_FRONTEND`. On the real
   host, `apt-get install` ran Ubuntu's needrestart hook ("Restarting
   services... Service restarts being deferred ..."). This time it restarted
   nothing that matters, but on a host with outdated libraries it restarts
   services on its own, Caddy or sshd among them, in the middle of a node
   install. The containers of the earlier test have no needrestart.
2. **The ufw listing at the end shows the status and the node's rules**
   (`grep -E '^Status:|qubiqoin|^(40334|41334|42334)(/tcp)? '`) instead of
   the first 14 lines: on this host the 24 ssh and Cloudflare rules come
   first, and the rule the script had just added was not shown. Output only.
3. **A package of the version already installed is now actually
   installed.** `apt-get install ./qubiqoin_0.1.0_amd64.deb` over an
   installed 0.1.0 of another build answers "qubiqoin is already the newest
   version (0.1.0)" and installs nothing (shown with `apt-get install -s` on
   the host). With the rehearsal build installed, the mainnet run would have
   probed the release program (launched), kept the rehearsal program in
   `/usr/bin` (refuses mainnet), switched the settings to mainnet and opened
   40333, and then failed its checks. Now, after `apt-get install`, the
   script compares `/usr/bin/qubiqoind` and `/usr/bin/qubiqoin-miner` with
   the package's; if they differ it runs `apt-get install --reinstall`, and
   it stops with an error if they still differ. A rerun with the same
   package does not reinstall, so it stays idempotent (runs 3 to 5 above).

ShellCheck 0.12.0: nothing in the changed lines. It reports SC2337 (a race
in `cmd | grep -q` under `pipefail`) on three older lines (94, 118, 132),
which the 0.9.0 of the earlier test does not know. They were not changed:
the inputs are a few hundred bytes, and they behaved correctly on the host.

The snapshot built above contains the script as it was before these fixes;
the script is not part of the packages, so the packages are not affected.

## Timings

| | |
|---|---:|
| Snapshot of the tree | 12 s |
| .deb and .tar.gz (Docker, 12 jobs) | 162 s |
| Windows programs (8 jobs) | 156 s |
| First install on the host, ssh included | 20.0 s |
| Second run (nothing changed) | 11.6 s |
| 600 blocks mined and synchronised to the seed | 3 min 47 s |
| Seed catch-up after 20 s down | under 2 s from start |
| `systemctl restart` of the seed | 0.06 s; peer back within 5 s |
| Local catch-up after 61 s down (4 blocks) | 0.8 s from process start |

## The mainnet deployment, following this rehearsal

Placeholders: `<VERSION>`, `<RELEASE_DIR>` (the published release files),
`<DEB_SHA256>` (the published SHA-256 of the .deb), `<MAINNET_GENESIS>`
(the published genesis hash). The mainnet program must be the release
build, in which the genesis block is frozen. The rehearsal package is
still installed on the host, so the first run reports a reinstall when
`<VERSION>` is 0.1.0.

```powershell
cd $env:USERPROFILE\OneDrive\Documents\QUBIQOIN
$deb = "<RELEASE_DIR>\qubiqoin_<VERSION>_amd64.deb"
(Get-FileHash $deb -Algorithm SHA256).Hash.ToLower()          # must equal <DEB_SHA256>
scp $deb qbq-seed1:/root/qubiqoin_<VERSION>_amd64.deb

# install: expect 14 "ok" lines, exit 0, network mainnet, P2P 40333, API 127.0.0.1:40334
Get-Content deploy\server\04-node.sh -Raw | ssh qbq-seed1 "tr -d '\r' | bash -s -- /root/qubiqoin_<VERSION>_amd64.deb mainnet <DEB_SHA256>"

# from outside
Test-NetConnection 187.7.72.137 -Port 40334                   # False: the API is not reachable
Test-NetConnection seed1.qubiqoin.com -Port 40333             # True: P2P open
curl.exe -s -o NUL -w "%{http_code}`n" https://qubiqoin.com/  # 200
curl.exe -s -o NUL -w "%{http_code}`n" https://qubiqoin.org/  # 200

# the node: network mainnet, genesis <MAINNET_GENESIS>, synced
ssh qbq-seed1 "curl -s http://127.0.0.1:40334/v1/info"

# idempotency: expect "nothing changed: qubiqoind.service keeps running", same process
Get-Content deploy\server\04-node.sh -Raw | ssh qbq-seed1 "tr -d '\r' | bash -s -- /root/qubiqoin_<VERSION>_amd64.deb mainnet <DEB_SHA256>"

# a node elsewhere joins through the seed by name
qubiqoind --network mainnet --peer seed1.qubiqoin.com:40333
```

Later, separately: the API proxy (section 4: `--public-api` first, then
the snippet into `/etc/caddy/Caddyfile`, `caddy validate`, `systemctl
reload caddy`, the proxied `api` record, and the checks at the end of the
snippet).
