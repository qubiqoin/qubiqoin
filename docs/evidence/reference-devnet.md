# Reference devnet runtime evidence (upstream software, not QUBIQOIN)

> **Scope label.** Everything in this file is evidence about the **upstream reference
> software "Genoryn Krypton" 1.0.65**, run unmodified from pre-built release binaries on an
> isolated local devnet. It is **not** evidence about QUBIQOIN code, QUBIQOIN parameters or
> any QUBIQOIN network. Nothing here was run on mainnet or testnet.

All values below were observed in this run. Where a statement is an inference (from the
upstream source code or from combining measurements) it is marked as such.

## 1. Run identification

| Item | Value |
|---|---|
| Date of run | 2026-12-04, 00:15:17 to 00:31:45 local time (UTC+4); node logs are in UTC (2026-12-03 20:15 to 20:31) |
| Host OS | Microsoft Windows 11 Pro, version 10.0.26300, 64-bit |
| Host CPU | 13th Gen Intel Core i9-13900K, 24 cores / 32 logical processors |
| Shell | Windows PowerShell 5.1.26100.10068 |
| Network | `devnet`, chain id `genoryn-krypton-devnet-1` (reported by `/v1/info`) |
| Genesis hash (all three nodes) | `0a9f15b437fc8e12fa60bf509a8d06e13052c634ee0ea03d120b522e3fb26394` |
| Upstream source checkout (read-only) | commit `fe3748300b4f80e9ab0d369c65218b70843aac4c`, working tree clean |
| Total time nodes were running | 16 min 28 s |
| Total time a miner was running | 14 min 16 s (two miner processes, one at a time, 6 s gap) |

### Binary versions (step A)

| Binary | `--version` output | SHA-256 of the file used |
|---|---|---|
| `kryptond.exe` | `kryptond 1.0.65` | `A8C7D6C34D751B972DE54DF609FCDB5F71267F2D8CBA2424DB64C5CF792B7B5A` |
| `krypton-miner.exe` | `krypton-miner 1.0.65` | `21199105BAF3823CC244B9C3AF8EABA6902A63B9D2FA770048682580E8D78942` |
| `krypton-wallet-cli.exe` | `krypton-wallet-cli 1.0.65` | `13061A6D0FFDA1EA0DD7DF11192DB23D15E8BB4E776A8F90DDEAB535AEB53B7B` |

The binaries were used as found in `.local\reference-target\release\`. Nothing was rebuilt and
the source checkout was not modified.

## 2. Isolation measures and how they were checked

- Every node was started with `--network devnet --no-seeds --listen 127.0.0.1:<p2p> --rpc 127.0.0.1:<rpc>`
  and only `--peer 127.0.0.1:<port>` values. `--portmap` and `--reach` were never used.
- The miner and the wallet CLI were always given an explicit `--node http://127.0.0.1:<rpc>`;
  the wallet CLI always also got `--network devnet` and an explicit `--wallet` path. No
  `KRYPTON_*` environment variable and no HTTP proxy was set on the host (checked before the run).
- `netstat -ano` was filtered to the process ids of this test twice (3 s after start, and during
  mining with a miner attached). Result both times: every socket of the test processes had
  local address `127.0.0.1` and remote address `127.0.0.1` (or was a loopback listener).
  18 sockets in the first check, 20 in the second, 0 non-loopback.
- The helper scripts refuse any URL or peer that is not `127.0.0.1`.
- After the run, `%APPDATA%\GenorynKrypton\devnet` did not exist, i.e. no default data or wallet
  directory was created.

Not covered by this check: a continuous packet capture was not taken, so "no outbound contact"
rests on the flags, on the upstream source (devnet has an empty built-in seed list and the swap
watcher is inactive unless `KRYPTON_BTC_API` is set) and on the two socket snapshots.

**Pre-existing process.** Before the test started, an unrelated `kryptond.exe` from an installed
copy under the user's `AppData\Local\Programs` folder was already running and listening on the
upstream default ports 30333/30334. It was not started, contacted, or stopped by this test, and it
was still running afterwards. It matters for one reason: the miner's built-in default node URL is
`http://127.0.0.1:30334`, which on this host is that other node, so passing `--node` explicitly
was essential.

## 3. Topology

| Node | P2P listen | API listen | `--peer` flags | Data dir (under `.local\devnet\reference\`) |
|---|---|---|---|---|
| node1 | 127.0.0.1:32333 | 127.0.0.1:32334 | none | `node1` |
| node2 | 127.0.0.1:32343 | 127.0.0.1:32344 | 127.0.0.1:32333 | `node2` |
| node3 | 127.0.0.1:32353 | 127.0.0.1:32354 | 127.0.0.1:32333, 127.0.0.1:32343 | `node3` |

Wallet: `.local\devnet\reference\wallet\wallet.krypton` (throwaway, devnet only).

## 4. Exact commands used

`<BIN>` = `<repo>\.local\reference-target\release`,
`<DEV>` = `<repo>\.local\devnet\reference`,
`<EV>` = `<repo>\.local\evidence\reference-devnet`.

Help and version (step A), for each of the three binaries:

```
<BIN>\kryptond.exe --version            <BIN>\kryptond.exe --help
<BIN>\krypton-miner.exe --version       <BIN>\krypton-miner.exe --help
<BIN>\krypton-wallet-cli.exe --version  <BIN>\krypton-wallet-cli.exe --help
<BIN>\krypton-wallet-cli.exe <new|address|balance|status|sync> --help
```

Wallet (step B). The password was passed through the `KRYPTON_WALLET_PASSWORD` environment
variable of the calling shell only and removed afterwards:

```
$env:KRYPTON_WALLET_PASSWORD = '<test-password>'
<BIN>\krypton-wallet-cli.exe --wallet <DEV>\wallet\wallet.krypton --node http://127.0.0.1:32334 --network devnet new      > <DEV>\wallet\new-output.txt 2> <DEV>\wallet\new-stderr.txt
<BIN>\krypton-wallet-cli.exe --wallet <DEV>\wallet\wallet.krypton --node http://127.0.0.1:32334 --network devnet address  > <DEV>\wallet\address-output.txt 2> <DEV>\wallet\address-stderr.txt
Remove-Item Env:KRYPTON_WALLET_PASSWORD
```

Nodes (step C), each via `Start-Process -WindowStyle Hidden` with stdout and stderr redirected to
`kryptond.run<N>.stdout.log` / `kryptond.run<N>.stderr.log` inside the node's data dir:

```
<BIN>\kryptond.exe --network devnet --data-dir <DEV>\node1 --listen 127.0.0.1:32333 --rpc 127.0.0.1:32334 --no-seeds
<BIN>\kryptond.exe --network devnet --data-dir <DEV>\node2 --listen 127.0.0.1:32343 --rpc 127.0.0.1:32344 --no-seeds --peer 127.0.0.1:32333
<BIN>\kryptond.exe --network devnet --data-dir <DEV>\node3 --listen 127.0.0.1:32353 --rpc 127.0.0.1:32354 --no-seeds --peer 127.0.0.1:32333 --peer 127.0.0.1:32343
```

Restarts in step F used exactly the same command line and data dir as the first start of that node.

Miner (step D), started by a small wrapper script that keeps the miner's standard input open so
that the line `stop` can be written to it later:

```
<BIN>\krypton-miner.exe --node http://127.0.0.1:32334 --address-file "<DEV>\wallet\address.txt" --backend cpu --threads 4 --json --stdin-control
```

and, for resilience check F2 and until the end of the run:

```
<BIN>\krypton-miner.exe --node http://127.0.0.1:32344 --address-file "<DEV>\wallet\address.txt" --backend cpu --threads 4 --json --stdin-control
```

Wallet checks at the end (all nodes local):

```
$env:KRYPTON_WALLET_PASSWORD = '<test-password>'
<BIN>\krypton-wallet-cli.exe --wallet <DEV>\wallet\wallet.krypton --node http://127.0.0.1:32334 --network devnet status
<BIN>\krypton-wallet-cli.exe --wallet <DEV>\wallet\wallet.krypton --node http://127.0.0.1:32334,http://127.0.0.1:32344,http://127.0.0.1:32354 --network devnet balance
<BIN>\krypton-wallet-cli.exe --wallet <DEV>\wallet\wallet.krypton --node http://127.0.0.1:32334 --network devnet notes
Remove-Item Env:KRYPTON_WALLET_PASSWORD
```

Stopping:

```
miner:  the line "stop" written to the miner's standard input (--stdin-control)
nodes:  Stop-Process -Id <pid of the kryptond started by this test> -Force
```

Local HTTP API calls (step E), all against `http://127.0.0.1:32334`, `:32344`, `:32354`:

```
GET  /v1/info            GET /v1/supply         GET /v1/blocks?count=100    GET /v1/peers
GET  /v1/stats?range=1h  GET /v1/shares         GET /v1/miner/<owner hex>   GET /v1/block/<height>
GET  /v1/address-info/<full devnet address>     (node1 only, once, to obtain the owner id)
POST /rpc   {"jsonrpc":"2.0","id":1,"method":"getblockchaininfo","params":[]}
```

Helper scripts (PowerShell, saved with the raw evidence in `<EV>\scripts\`): `common.ps1`,
`run-miner.ps1`, `poller.ps1` (samples `/v1/info` of all three nodes and `/v1/miner/<owner>` every
2 s), `snapshot.ps1`, `restart-and-measure.ps1`, `final-collect.ps1`, `analyze-timeline.ps1`,
`make-block-table.ps1`. Read-only git commands (`rev-parse`, `log -1`, `status --porcelain`,
`check-ignore`) were used for provenance; no commit or push was made.

## 5. Result table

Status meaning: PASS = the step was carried out and the stated expectation was observed;
FAIL = carried out and the expectation was not met; NOT RUN = not carried out.

| Step | What was checked | Status | Measured values |
|---|---|---|---|
| A | `--help` and `--version` of all three binaries | PASS | All three report 1.0.65. Flags used later were confirmed in the help output: `--network`, `--data-dir`, `--listen`, `--rpc`, `--peer`, `--no-seeds` (node); `--node`, `--address-file`, `--backend cpu`, `--threads`, `--json`, `--stdin-control` (miner); `--wallet`, `--node`, `--network` (wallet CLI). |
| B | Create devnet wallet, get address | PASS | Wallet created in 2.6 s while no node was running (the CLI's only network attempt was to 127.0.0.1:32334, where nothing listened). Full address starts with `dgnr1` and is 2645 characters long; short form `dgnrs1lmvvdkmmgcrfoapq4mlypntog56bfmpk6v6b6f3rpzkyvw2nwk7a`; owner id `86274f14e5992d54e63f44fb55234bbb6c7e8803dcd71e9d3ed1909b6a308939`. Node1 later reported the address as `valid: true`, `network: devnet`. |
| C | Three nodes on loopback, peered | PASS | node1's API answered within 108 ms of the launch call returning; node2 and node3 within 515 ms of theirs. All three reported the same genesis hash at height 0. `/v1/info` showed `peers=2` on each node 3 s after start and `peers=4` from then on (see section 6.1). stdout/stderr captured per node and per run. |
| D | One CPU miner on node1 paying the devnet address | PASS | Miner banner: `krypton-miner 1.0.65 | CPU x4 threads | node http://127.0.0.1:32334`. First block accepted by node1 2.6 s after the miner process started. 0 rejected solutions in the whole run. |
| E1 | Time to first block, first ~40 blocks | PASS | Block 1 accepted at 20:16:28.929 UTC. 51 blocks were mined in total; all 51 are listed in section 6.2. Block 1 to block 40: 630 s. Block 1 to block 51: 834.5 s. Mean interval between block header timestamps 16.7 s (median 12 s, min 0 s, max 83 s), about 3.6 blocks per minute. |
| E2 | Same tip hash at same height on all three nodes | PASS | 9 scripted snapshots with three nodes up (heights 3, 11, 12, 23, 34, 43, 46, 51, 51): identical height and tip in all 9, each on the first read. Background poller: 318 samples with three nodes answering, 317 identical; the single exception is node1 in the middle of catching up after its restart (section 6.4). After the miner was stopped, the hash of every block 0..51 was read from each node: 0 mismatches. |
| E3 | Shares per block, reward pool, first payout | PASS | Shares included per block: mean 31.4, median 21, min 0, max 165, total 1603 (the API reports `share_ratio` 32). Reward pool as sampled: between 4.98046875 and 47.73714838 coins; 21.80262860 coins at the final tip. First payout: in block 5 (accepted 20:17:55.290 UTC, 89 s after the miner process started), value 9.33947647 coins. Further payouts in blocks 10, 15, 20, 25, 30, 35, 40, 45, 50. Each matched the `next_payout_height` the API announced beforehand (5, 10, 15, ... = `since` + 4). |
| E4 | Issued supply versus schedule; accounting identity | PASS | `/v1/supply` `issued` equalled 500000000 x height in every one of the 457 poller samples and in every snapshot; at height 51: 25500000000 base units = 255 coins. Identity at height 51 on each of the three nodes: reward pool 2180262860 + unpaid account 401952324 + paid outputs 22917784816 = 25500000000. The wallet independently reported a total of 229.17784816 coins in 10 notes, equal to the paid outputs. See section 6.3 for a caveat on the first of these two checks. |
| F1 | Stop node3, mine 10+ blocks, restart, catch up | PASS | node3 terminated at height 12 and was down for 179.5 s while blocks 13 to 23 (11 blocks) were mined. On restart its log showed `chain loaded height=12` with the same tip it had before the stop; it reported the same tip hash as node1 at height 23 at 764 ms after process launch (about 0.2 s after its own first log line). |
| F2 | Stop node1, miner re-pointed to node2, node2/node3 keep agreeing, node1 rejoins | PASS | The first miner was stopped cleanly, node1 was terminated at height 34 and stayed down for 101.7 s. A new miner process was pointed at node2; blocks 35 to 41 (7 blocks) were mined via node2 in that time. node2 and node3 each reported `peers=2` and identical tips at heights 34, 37 and 41 and in all 50 poller samples of that period. node1, restarted with its original command line (no `--peer` flag), loaded height 34 and reported node2's tip (height 41) 634 ms after launch; it was back at `peers=4` no later than 8.3 s after launch, and all three nodes agreed at height 43 at that point. Blocks 42 to 51, mined via node2, were then present on node1 with identical hashes. |
| F3 | `peers.txt` in node2/node3 data dirs | PASS (check carried out; finding: no file) | No `peers.txt` existed in any of the three data dirs, neither during the run nor after the nodes were stopped. Each data dir contained only `chain.redb` plus the log and pid files created by this test. See section 6.5 for why this is the expected outcome with `--no-seeds`. |
| G | Stop miner cleanly, stop nodes, verify | PASS, with one limitation | Miner: `stop` on standard input ended the first miner with exit code 0 after 482 ms and the second with exit code 0 after 35 ms; both printed `{"event":"stopped"}`. Nodes: terminated with `Stop-Process -Force` (not a graceful shutdown, see section 7). Verification: `Get-Process kryptond,krypton-miner` showed no process from the release folder used by this test; the three helper PowerShell processes had exited; no listener remained on ports 32333/32334/32343/32344/32353/32354. |

## 6. Details

### 6.1 Peering as observed

- Three seconds after start every node reported `peers=2`; afterwards `peers=4` whenever all
  three nodes were up, and `peers=2` on each of the two remaining nodes while a third was down.
- `/v1/peers` on each node listed four entries, two with `inbound: true` and two with
  `inbound: false`, and `netstat` showed two TCP connections between each pair of nodes (one
  opened from each side). This includes node1, which had no `--peer` flag: it held outbound
  connections to the P2P ports of node2 and node3. Inference, not verified in detail: nodes
  learn a peer's listen port from its handshake message and dial it back.
- After node1 was terminated and restarted without any `--peer` flag, it was connected again
  within a second, without any action from the test. Inference: node1 had no configured peer
  and no address book on disk, so the first connection must have been opened by node2 or node3,
  which list node1 as `--peer`; the upstream source retries such peers in a dial loop that runs
  every 8 seconds.

### 6.2 Blocks 1 to 51

Header timestamps are the values inside the block headers (whole seconds, set when the block
template was made). "Accepted" is the time of the node log line `mined block accepted height=N`
on the node the miner was attached to, in UTC on 2026-12-03 (local date 2026-12-04, UTC+4).
All blocks had 0 transactions and 0 fees. Payouts are in base units (1 coin = 100000000).

| Height | Header timestamp (unix) | Seconds since previous block | Accepted by mining node (UTC) | Mined via | Difficulty | Shares in block | Payout in block (base units) | Hash (first 16 hex) |
|---:|---:|---:|---|---|---:|---:|---:|---|
| 1 | 1796328986 |  | 20:16:28.929 | node1 | 200 | 0 |  | 2f4edd515aae6b7c |
| 2 | 1796329019 | 33 | 20:17:07.084 | node1 | 200 | 64 |  | 54a54b1153be1101 |
| 3 | 1796329037 | 18 | 20:17:23.155 | node1 | 200 | 35 |  | 522e4a09592f7ced |
| 4 | 1796329053 | 16 | 20:17:34.203 | node1 | 200 | 31 |  | 58274c3a9523c3b6 |
| 5 | 1796329074 | 21 | 20:17:55.290 | node1 | 200 | 41 | 933947647 | 87599e1123917b3d |
| 6 | 1796329095 | 21 | 20:18:21.899 | node1 | 200 | 41 |  | 34f3390b79f7645b |
| 7 | 1796329101 | 6 | 20:18:24.412 | node1 | 325 | 12 |  | 6e646fadcb584638 |
| 8 | 1796329114 | 13 | 20:18:40.981 | node1 | 447 | 24 |  | a95eb50e48c90276 |
| 9 | 1796329120 | 6 | 20:18:44.499 | node1 | 578 | 12 |  | 447e225189fab884 |
| 10 | 1796329124 | 4 | 20:18:48.018 | node1 | 784 | 6 | 846178659 | 77ca8a536020d243 |
| 11 | 1796329128 | 4 | 20:18:52.038 | node1 | 1083 | 6 |  | da9a3ce5c18515eb |
| 12 | 1796329152 | 24 | 20:19:15.136 | node1 | 1501 | 47 |  | 01fe58f754ec9fba |
| 13 | 1796329235 | 83 | 20:20:38.464 | node1 | 1713 | 165 |  | 15bd0f9b21e7f113 |
| 14 | 1796329238 | 3 | 20:20:39.975 | node1 | 1321 | 5 |  | 3cbc0a0811ed66c3 |
| 15 | 1796329239 | 1 | 20:20:43.995 | node1 | 1632 | 2 | 3419102355 | 9058d97848fabe59 |
| 16 | 1796329243 | 4 | 20:20:52.031 | node1 | 2046 | 7 |  | cd4787e5e529f2dd |
| 17 | 1796329272 | 29 | 20:21:13.131 | node1 | 2528 | 55 |  | 0443524d7d28115c |
| 18 | 1796329293 | 21 | 20:21:40.229 | node1 | 2692 | 41 |  | af9ccf4bbf0bb7dd |
| 19 | 1796329310 | 17 | 20:21:50.770 | node1 | 2976 | 33 |  | 2213e83b6806df80 |
| 20 | 1796329310 | 0 | 20:21:58.300 | node1 | 3340 | 0 | 1646927183 | e5ad30ba79124283 |
| 21 | 1796329328 | 18 | 20:22:11.858 | node1 | 4048 | 34 |  | b3a7772fd806d6af |
| 22 | 1796329331 | 3 | 20:22:15.877 | node1 | 4521 | 6 |  | e39af58f5f5fa57d |
| 23 | 1796329345 | 14 | 20:22:26.426 | node1 | 5398 | 27 |  | 1ffc77865b25759f |
| 24 | 1796329396 | 51 | 20:23:20.653 | node1 | 6093 | 100 |  | cc32ecb346207d71 |
| 25 | 1796329410 | 14 | 20:23:34.217 | node1 | 5788 | 27 | 2965602967 | fc0ca8837865dba0 |
| 26 | 1796329434 | 24 | 20:24:01.337 | node1 | 6416 | 46 |  | f665e29155dca357 |
| 27 | 1796329441 | 7 | 20:24:04.354 | node1 | 6818 | 13 |  | 6445f581e7111287 |
| 28 | 1796329444 | 3 | 20:24:08.875 | node1 | 7707 | 5 |  | 9d6bb9db106778fd |
| 29 | 1796329448 | 4 | 20:24:13.397 | node1 | 8847 | 8 |  | 6d64316bc7b20466 |
| 30 | 1796329453 | 5 | 20:24:20.430 | node1 | 10125 | 8 | 1065376256 | bc2c2767e9ea3cb8 |
| 31 | 1796329480 | 27 | 20:24:41.018 | node1 | 11546 | 53 |  | 430ef12d4ad838a8 |
| 32 | 1796329491 | 11 | 20:24:52.064 | node1 | 12056 | 20 |  | ba399602c8d2a8b9 |
| 33 | 1796329502 | 11 | 20:25:07.124 | node1 | 13329 | 21 |  | 33db218f74cd8d3a |
| 34 | 1796329507 | 5 | 20:25:12.149 | node1 | 14712 | 9 |  | 4bef5dfe50c0a165 |
| 35 | 1796329545 | 38 | 20:25:47.040 | node2 | 16580 | 62 | 2982390499 | f1f1976f2f4b7610 |
| 36 | 1796329547 | 2 | 20:25:54.077 | node2 | 16590 | 3 |  | 2f1b0b76881099db |
| 37 | 1796329554 | 7 | 20:25:57.598 | node2 | 18709 | 13 |  | 2528a82a4c114fa2 |
| 38 | 1796329557 | 3 | 20:26:04.633 | node2 | 20753 | 6 |  | cf80bf5777894ba2 |
| 39 | 1796329584 | 27 | 20:26:31.751 | node2 | 23334 | 53 |  | 073de1f4264bb9b3 |
| 40 | 1796329611 | 27 | 20:26:58.910 | node2 | 24170 | 53 | 2458021121 | 462ccc67ace8b17f |
| 41 | 1796329618 | 7 | 20:27:00.925 | node2 | 25005 | 13 |  | 30abbcfcbeb6f034 |
| 42 | 1796329620 | 2 | 20:27:04.445 | node2 | 27451 | 3 |  | 025e084c8c288a29 |
| 43 | 1796329624 | 4 | 20:27:05.957 | node2 | 30600 | 6 |  | 2d43ad0f6cfa8e07 |
| 44 | 1796329646 | 22 | 20:27:33.077 | node2 | 33921 | 42 |  | 167587937af67bb0 |
| 45 | 1796329653 | 7 | 20:27:34.086 | node2 | 35541 | 13 | 1546728186 | 4f509bea5cb78568 |
| 46 | 1796329664 | 11 | 20:27:49.655 | node2 | 38888 | 21 |  | 172e507bdd6ad8ca |
| 47 | 1796329719 | 55 | 20:28:44.393 | node2 | 42018 | 110 |  | 97148a4988d4b97a |
| 48 | 1796329734 | 15 | 20:28:55.445 | node2 | 40077 | 28 |  | 9fb64dbecbb0e86e |
| 49 | 1796329745 | 11 | 20:29:13.019 | node2 | 42504 | 21 |  | 013b0f6c4990713d |
| 50 | 1796329803 | 58 | 20:30:12.863 | node2 | 45491 | 114 | 5053509943 | 1d02103a4ab0ebee |
| 51 | 1796329822 | 19 | 20:30:23.450 | node2 | 43441 | 38 |  | 4c16e403c0426149 |

Observations on the block rate:

- Difficulty stayed at 200 for blocks 1 to 6 and then rose in almost every block to 45491
  (block 50); it was 43441 at the tip. It had not settled when the run ended, so this run says
  nothing about where the block time ends up.
- The miner's own status lines reported 9.6 H/s ten seconds after start and about 2757 H/s in the
  last status line before the end, while the block rate stayed roughly the same.
- The number of shares in a block was close to twice the number of seconds since the previous
  block (for example 83 s and 165 shares, 58 s and 114 shares, 27 s and 53 shares).
- Inference from these three points and from the upstream miner source (its search loop wakes
  every 500 ms to pick up a found solution): at these difficulties a single miner process was
  limited to about two accepted solutions per second by that loop, not by hash power, which
  with a share ratio of 32 gives about one block per 16 s. The observed mean was 16.7 s. This
  explanation was not tested separately.
- Solutions reported by the two miner processes: 1703 accepted (51 of them blocks), 0 rejected.
  1703 - 51 = 1652 shares; 1603 were included in blocks and `/v1/shares` reported 49 still
  pending at the final tip, which accounts for all of them.

### 6.3 Rewards and supply

Scripted snapshots (all values from `/v1/info`; identical on every node that was up):

| Local time | Label | Nodes up | Height | Tip (first 16 hex) | Reward pool (base units) | Issued (base units) | Difficulty |
|---|---|---|---:|---|---:|---:|---:|
| 00:17:24 | S1 | 1,2,3 | 3 | 522e4a09592f7ced | 1069609579 | 1500000000 | 200 |
| 00:19:08 | S2 | 1,2,3 | 11 | da9a3ce5c18515eb | 3642228740 | 5500000000 | 1083 |
| 00:19:27 | S3 | 1,2,3 | 12 | 01fe58f754ec9fba | 3397102747 | 6000000000 | 1501 |
| 00:22:30 | F1 after node3 restart | 1,2,3 | 23 | 1ffc77865b25759f | 3667460652 | 11500000000 | 5398 |
| 00:25:19 | F2 before node1 stop | 1,2,3 | 34 | 4bef5dfe50c0a165 | 4303578508 | 17000000000 | 14712 |
| 00:25:24 | F2 node1 down (a) | 2,3 | 34 | 4bef5dfe50c0a165 | 4303578508 | 17000000000 | 14712 |
| 00:26:00 | F2 node1 down (b) | 2,3 | 37 | 2528a82a4c114fa2 | 4351887155 | 18500000000 | 18709 |
| 00:27:01 | F2 node1 down (c) | 2,3 | 41 | 30abbcfcbeb6f034 | 3960817824 | 20500000000 | 25005 |
| 00:27:09 | F2 after node1 restart | 1,2,3 | 43 | 2d43ad0f6cfa8e07 | 4773714838 | 21500000000 | 30600 |
| 00:28:22 | S4 | 1,2,3 | 46 | 172e507bdd6ad8ca | 4696100396 | 23000000000 | 38888 |
| 00:30:47 | S5 | 1,2,3 | 51 | 4c16e403c0426149 | 2180262860 | 25500000000 | 43441 |
| 00:30:52 | S6 (miner stopped) | 1,2,3 | 51 | 4c16e403c0426149 | 2180262860 | 25500000000 | 43441 |

Payout timing as recorded by the poller through `/v1/miner/<owner>`:

- After block 1 the account showed `since=1`, `next_payout_height=5`, unpaid 1953125 base units.
- When block 5 arrived the account was empty (`unpaid=0`, no `since`), and block 5 carried one
  payout of 933947647 base units to the test wallet's owner id.
- With block 6 a new account opened (`since=6`, `next_payout_height=10`), and so on. The same
  pattern repeated ten times: payouts in blocks 5, 10, 15, 20, 25, 30, 35, 40, 45, 50; no payout in
  any other block. So with one miner that mines continuously, a payout appeared every 5 blocks
  (payout interval 4, counted from the block of the first credit).
- All ten payouts went to the owner id of the test wallet.

Wallet view at tip 51 (`balance`, light sync against the three local nodes, output
`synced 0 -> 51 (10 new notes, 0 spent, reorg 0)`):

```
spendable  178.64274873 GNR
pending    0.00000000 GNR
immature   50.53509943 GNR (mining rewards mature after 2 blocks)
total      229.17784816 GNR
```

The nine notes from blocks 5 to 45 were spendable; the note from block 50 (one block below the
tip) was shown as immature. The exact height at which it would have become spendable was not
observed, because mining had been stopped.

Accounting at height 51, identical on all three nodes:

| Quantity | Base units |
|---|---:|
| Schedule: 5 coins x 51 blocks | 25500000000 |
| `/v1/supply` issued | 25500000000 |
| Reward pool (`/v1/info`) | 2180262860 |
| Unpaid account of the only miner (`/v1/miner/<owner>`) | 401952324 |
| Sum of payouts in blocks 1..51 (`/v1/block/<h>`) | 22917784816 |
| Pool + unpaid + payouts | 25500000000 |
| Wallet total (10 notes) | 22917784816 |

Caveat on the supply figure: according to the upstream source, the node computes `issued`
directly from the height with the emission formula, so "issued equals 5 coins x height" is true
by construction and is not an independent measurement. The independent check is the identity in
the table (pool, account and payouts come from chain state and blocks) and the wallet total,
which was derived by the wallet from the notes it found.

### 6.4 Tip agreement

- Poller (2 s period, the three nodes read one after another): 457 samples between 00:16:26 and
  00:31:42.
  - 318 samples with three nodes answering: 317 with identical height and tip.
  - 139 samples with two nodes answering: 139 identical (89 with node3 down, heights 12 to 22;
    50 with node1 down, heights 34 to 40).
  - The one differing sample (00:27:01.3) is node1 immediately after its restart: it answered
    with `uptime=0`, height 38, `best_peer_height=41`, while node2 and node3 were at 41. The tip
    it reported is the hash of block 38 of the final chain, so it was on the same chain and
    still catching up. The restart script's own read at 00:27:02.08 showed height 41.
- For every height, the time between the first sample in which any node had it and the first
  sample in which every running node had it was at most one sampling period (2 s resolution).
- Final check with the miner stopped: block hashes 0..51 read from each node, 0 mismatches.

### 6.5 Resilience checks

**F1, node3 stop and catch-up.** Terminated 00:19:27.92 at height 12 (tip `01fe58f754ec9fba...`).
Relaunched 00:22:26.84 with the same data dir when node1 was at height 23. Log of the second run:
`chain loaded height=12 tip=01fe58f754ec9fba...`, i.e. the state on disk after a hard
termination was the tip it had before. First API answer 640 ms after launch showed height 15;
identical tip with node1 (height 23) at 764 ms after launch. Three seconds later all three nodes
agreed at height 23 with `peers=4`.

**F2, node1 stop.** First miner stopped cleanly at 00:25:18.68. node1 terminated 00:25:19.78 at
height 34. node2 and node3 then each reported `peers=2`. Second miner started against node2 at
00:25:24.87; its first block (35) was accepted by node2 at 00:25:47. node2 and node3 agreed at
heights 34, 37 and 41. node1 relaunched 00:27:01.45 with its original command line;
`chain loaded height=34`; at 634 ms after launch it reported height 41 with node2's tip; the
poller caught it once at height 38 in between. `peers=4` on node1 no later than 00:27:09.76; all
three agreed at height 43 at 00:27:09.80.

**F3, peers file.** No `peers.txt` in any data dir, at 00:27:41 (all nodes running, after both
restarts) and again after all nodes were stopped. Explanation from the upstream source, not
tested here: the node loads and saves its address book only when `--no-seeds` is absent; the
book is saved every 600 s and on a graceful shutdown; only public addresses are written, and an
empty list is never written. With `--no-seeds`, a loopback-only network, a 16-minute run and hard
termination, none of the conditions for writing the file were met. Running without
`--no-seeds` was excluded by the safety rules, so the persistence feature itself was not
exercised.

## 7. What did not work, limitations and deviations

1. **Nodes were not shut down gracefully.** `kryptond` only reacts to Ctrl-C on Windows. The
   nodes ran as hidden background processes and no safe way to deliver a console Ctrl-C to them
   without risking the controlling shell was available, so every node stop in this run (two in
   step F and three in step G) was a hard `Stop-Process -Force`. Consequences: the log line
   `shutting down` never appeared, the graceful-shutdown path (which is also where the address
   book would be saved) was not exercised, and steps F1/F2 are in effect crash-restart tests.
2. **The miner cannot be re-pointed while running.** For F2 the first miner was stopped cleanly
   and a second miner process was started against node2. There was a 6 s period with no miner.
3. **Block time did not reach a steady state.** Difficulty was still rising when the run ended
   at height 51; see section 6.2.
4. **`peers.txt` could not be exercised** under the mandatory `--no-seeds` flag (section 6.5).
5. **Recovery phrase handling.** `krypton-wallet-cli new` prints the recovery phrase to standard
   output. That output was redirected to a file inside `.local\devnet\reference\wallet\`
   and was never displayed. An automated check found no fragment of the phrase and no copy of the
   test password in the evidence folder; neither appears in this report.
6. **Cosmetic defects in the raw evidence.** (a) The `unix` field in `timeline.jsonl` is wrong by
   the local UTC offset (a Windows PowerShell 5.1 quirk); the `t` field is correct and is the
   only one used. (b) `wallet-balance.stderr.txt` contains PowerShell's error-record wrapper
   around the CLI's two progress lines. (c) An intermediate line in `events.log` counted 452
   sockets on the devnet ports right after shutdown; a follow-up line records that these were
   closed loopback connections in TIME_WAIT left by the HTTP polling (79 remained a minute
   later, 0 listeners, 0 non-loopback).
7. **`Get-NetTCPConnection` failed to load** in the test shell once strict error handling was
   on; `netstat -ano` was used for the socket checks instead.
8. No safety rule was knowingly violated. `--list-devices` was deliberately not run because it
   probes GPUs.

## 8. What was NOT tested

- Mainnet and testnet; the built-in seed nodes; any contact with a public host.
- Any non-loopback networking: LAN or WAN peers, NAT, `--portmap`, `--reach`, inbound limits,
  bans, peer eviction, address gossip, and the `peers.txt` address book.
- Graceful node shutdown (Ctrl-C) and what it writes.
- More than one miner, competing miners, forks, reorganisations, orphaned blocks, or a network
  split in which both sides mine. All blocks in this run came from a single miner process at a
  time.
- GPU mining (CUDA, OpenCL), `--backend auto`, CPU mining with more or fewer than 4 threads,
  real hash-rate limits of the miner.
- Long-run behaviour: difficulty convergence towards the target spacing, halving, epoch change,
  database growth, memory use, runs longer than 16 minutes, heights above 51.
- Transactions of any kind: transfers, fees, the mempool, shielded proofs, payment proofs,
  consolidation, Krypton coins (assets), atomic swaps, the swap board. Every block had 0
  transactions.
- Payout behaviour with several miners, the per-block payout cap, and the exact maturity
  boundary of a payout note.
- Wallet restore from a recovery phrase, wallet behaviour across a reorganisation, address
  publication and short-address resolution.
- The WebSocket API, API rate limits, API access rules for non-loopback clients, and most REST
  and JSON-RPC methods other than those listed in section 4.
- Restarting node2, stopping two nodes at once, restarting a node while it is syncing, disk-full
  or corrupted-database conditions, clock skew between nodes.
- Any security property (consensus rules under attack, malformed peers or blocks, light-client
  verification strength).
- Whether the binaries match the source commit named in section 1 (they were used as provided;
  the build was not reproduced).

## 9. Raw evidence

Folder (git-ignored): `<repo>\.local\evidence\reference-devnet\`

| Path | Content |
|---|---|
| `help\` | `--help` and `--version` output of the three binaries, SHA-256 list |
| `events.log` | Timestamped log of every action of the test (starts, stops, snapshots, measurements) |
| `timeline.jsonl`, `timeline-summary.json` | 457 poller samples and their analysis |
| `api\` | 275 saved API answers: `<label>-node<N>-{info,supply,peers,stats,shares,miner,blocks,rpc-getblockchaininfo}.json` for each snapshot, socket listings, data-dir listing, `final-consistency.json`, `final-node<N>-block-summary.json` |
| `api\final-node1-blocks-raw\` | Full `/v1/block/<h>` answers of node1 for heights 0..51 |
| `block-table.md`, `block-stats.json` | Source of the table and figures in section 6.2 |
| `miner.m1.*`, `miner.m2.*` | Miner JSON output, banner, stop status of the two miner processes |
| `node-logs\` | Copies of each node's stdout/stderr logs per run (originals remain in the data dirs) |
| `wallet-*.txt` | Output of the wallet `status`, `balance`, `notes` commands (no secrets) |
| `scripts\` | The PowerShell helper scripts used |

Node data dirs and the test wallet remain under `<repo>\.local\devnet\reference\`.
