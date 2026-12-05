# Evidence: the websites against a real node

Date: 2026-12-04 and 2026-12-05, local time (UTC+4). This file records the third run, from
23:58 on 2026-12-04, made after three changes the sites had to follow: the node's HTTP API
(`docs/spec/api.md`, now exact), the Q-ID pre-commitment (decision 0003, audit finding
QBQ-C-1) and the difficulty rule (decision 0004, audit finding QBQ-C-2). Two earlier runs on
2026-12-04 (18:10 to 19:02 and 20:07 to 22:00) used binaries of commit `bad61e6` and a chain
that was discarded; what they found is kept in sections 3 and 4, with what became of each item.

What ran: both static sites (`website/`), built with their API base pointed at a real
`qubiqoind`, served locally and driven in a real browser (headless Microsoft Edge over the
DevTools protocol) through every view that shows live data, and compared with what the node
answered over HTTP at the same time.

Result: **<!--SUMMARY-->53 of 53 live checks passed against the real node. 312 screenshots were taken, 0 with a layout or script problem.<!--/SUMMARY-->**

Nothing was deployed. No commit was made.

## 1. What ran

Binaries: built from the working tree (commit `428f6b2` plus the uncommitted changes present at
23:58) into a separate target directory, so that no earlier build was used:

```
cargo build --release -p qubiqoind -p qubiqoin-miner -p qubiqoin-wallet-cli --target-dir .local\web-target -j 6      (2 min 48 s)
```

| Program | `--version` | SHA-256 of the file used |
|---|---|---|
| `qubiqoind.exe` | qubiqoind 0.1.0 | `9dd9696e266cb0090bd7c62fdc973094186cd360b8e0c16a3ea51e172566a6cd` |
| `qubiqoin-miner.exe` | qubiqoin-miner 0.1.0 | `21c0e9898d03d2dca84b03c9ea46348c0b78f4244d09d2bf4ae77e04f77a6052` |
| `qubiqoin-wallet-cli.exe` | qubiqoin-wallet-cli 0.1.0 | `39612b5a96c382d9bd76e73fcc9d9e1fb4adf77c299501f363cca2b9963311d9` |

These binaries implement the API of `docs/spec/api.md` and the pre-commitment of decision 0003
(`name commit` takes the target). They still implement the LWMA-1 difficulty rule: decision 0004
was not in the Rust code or in section 8.4 of the specification when this ran, so the devnet's
block times below say nothing about the new rule.

Environment: Windows 10.0.26300, 13th Gen Intel Core i9-13900K, Python 3.13.5, Node 22.18.0,
headless Microsoft Edge. The machine was in use by other work, so every time below is an upper
bound for this machine, not a benchmark.

### The network

Development network (`qubiqoin-devnet-1`), loopback only, no seeds. Ports 42700 to 42719 and
no others:

| What | Address | Started as |
|---|---|---|
| node0, archive | P2P 127.0.0.1:42700, API 127.0.0.1:42701 | `qubiqoind --network devnet --data-dir .local\devnet\web2\node0 --listen 127.0.0.1:42700 --rpc 127.0.0.1:42701 --mode archive --no-seeds --allow-private-peers --stdin-control --api-origin http://127.0.0.1:42706 --api-origin http://127.0.0.1:42707 --geo-db .local\devnet\web2\geo-test.csv --geo-attribution "Test table of a development network: every loopback address is counted as DE"` |
| node1, full, public mode | P2P 127.0.0.1:42710, API 127.0.0.1:42711 | the same with `--mode full --peer 127.0.0.1:42700 --public-api` and without the country table |
| miner | none | `qubiqoin-miner --node http://127.0.0.1:42701 --address <address of a test wallet> --backend cpu --threads 6 --json --stdin-control` (16 threads from height 79, to reach the end of a name's grace period sooner) |
| the two sites, API = node0 | 127.0.0.1:42706 (com), 42707 (org) | `website/dev/serve.py` through `website/dev/live.py` |
| the two sites, API = node1 | 127.0.0.1:42708 (com), 42709 (org) | the same |

The country table is a test file of two lines that counts every loopback address as `DE`. It
exists only so that a real node produces `geography: "country"` and a `countries` list; it is
not geography, and the sites show its credit line as the node sends it.

Data directory: `.local\devnet\web2\` (ignored by git).

```
set QBQ_LIVE_BIN=.local\web-target\release      (livenet.py, livechain.py and live.py read both)
set QBQ_LIVE_WORK=.local\devnet\web2
python website\dev\livenet.py run --fresh       two nodes; owns their standard input
python website\dev\livechain.py 6               three wallets, the miner, payments, names (new)
python website\dev\live.py                      build, serve, test every feature, the outage, screenshots
python website\dev\evidence.py                  fills the generated parts of this file
python website\dev\livenet.py ctl stop          stops everything with the line `stop`
```

### What was put on the chain

With the command-line wallet built above, three throwaway wallets (fixed test password, in the
environment; each recovery phrase file was deleted unread in the command that wrote it):

<!--CHAIN-->- mining to an address of the first wallet: 127 blocks when this was written, 25 payouts created by consensus;
- 13 transactions in blocks, 3 of them with two inputs (two authorizations, about 74 kB), 24 outputs in all: payments between three throwaway wallets, pre-commitments made with their target (one for another wallet's address), registrations, an update and a payment to a name;
- names on the chain when this was written: carol-14952.q (active);
- the supply invariant at height 127: 63,500,000,000 = 4,723,071,964 + 2,041,060,582 + 56,735,867,454 qubit: holds;<!--/CHAIN-->
- Q-ID names: `carol-14952.q`, committed by one wallet with another wallet's address as the
  target, registered with that target, then updated to the owner's own address, paid to by
  name, and renewed during its grace period (height 106); `demo-14952.q`, registered and left to
  run out, so that its states active, grace and expired were seen on a real node.

## 2. Every live feature, against the real node

From `website/dev/shots/live/report.json` of the last complete run. PASS means
the browser showed what the node had answered; the detail is what was compared.

<!--FEATURES-->
| # | Feature | Result | What was compared |
|---:|---|---|---|
| 1 | qubiqoin.com home: live figures (height, hashrate, block time, issued) and the devnet label | PASS | height 124, 5.07 MH/s, block time 31 s, issued 620 QBQ; header pill "Devnet · block 124"; price card: Price forming, no swap board |
| 2 | qubiqoin.org home: live figures (height, hashrate, block time, issued) and the devnet label | PASS | height 124, 5.07 MH/s, block time 31 s, issued 620 QBQ; header pill "Devnet · block 124"; price card: Price forming, no swap board |
| 3 | explorer home: chain figures and the 15 latest blocks with their age | PASS | 15 block rows, 15 with an age; tag "Devnet data" |
| 4 | block list: 50 per page, paging by the node's `before` cursor | PASS | 50 rows; next page #/blocks/75; the older page starts at block 74: True |
| 5 | block page by height: header, exact nonce, rewards, payouts, transactions | PASS | block 124: 1 payouts, 0 transactions, nonce 5519113162408968892 (a decimal string in the API, equal to the raw header's; read as a double it would be 5519113162408969216); in_main_chain True, shown as such; chain work 12,220,468,402 |
| 6 | block page by hash | PASS | hash 8e773f128ee646f7... shows block 124 |
| 7 | transaction page: both signatures' sizes, inputs, outputs, fee | PASS | 2 signer(s): ML-DSA-87 9,254 bytes, SLH-DSA-SHAKE-256s 59,584 bytes of a 74,445-byte transaction; 2 inputs, 2 outputs |
| 8 | transaction page: in_main_chain, block time and the spent state of every output, as the node reports them | PASS | 1 of 2 outputs spent; spender index True; time 1796415196 |
| 9 | transaction page: a Q-ID name output with its operation, owner and target | PASS | carol-14952.q, renew |
| 10 | transaction page: an input that spends a mining reward is labelled, not linked as a transaction | PASS | tx d3e6377d37cbd30b... |
| 11 | address page: balances, mining account, unspent outputs, history | PASS | dqbq1qknyj9pp6y68r...: confirmed 184.89075959 QBQ, 9 unspent outputs, 9 history entries (payouts labelled as consensus-created) |
| 12 | address page: the Q-ID names an address owns | PASS | carol-14952.q |
| 13 | rich list | PASS | 12 addresses, first dqbq1qw8ud268zzz0k... with 337.69736772 QBQ |
| 14 | distribution: supply figures, the supply invariant, balance bands, emission chart | PASS | invariant holds at block 124: 62000000000 = 5264132546 + 0 + 56735867454 qubit; 5 non-empty bands |
| 15 | mining statistics: five charts from /v1/stats and the pending shares | PASS | 5 charts over 123 points; share window 4 blocks; share difficulty 9,171,420 |
| 16 | DNA statistics: observed DNA by kind, version, state and country count; the peers with their round trip; no IP address | PASS | 1 observed; countries [('DE', 1)]; 1 peer row(s) (1 inbound, 0 outbound), round trips [10] ms as the node rounded them; IPv4-like strings on the page: 0 |
| 17 | DNA Map: table, flat map by country counts, globe; never an IP address | PASS | 1 DNA in the table, none with a position (the node sends null for every DNA); geography "country": DE 1 drawn at the country centre with the credit "Test table of a development network: every loopback address is counted as DE"; IPv4-like strings in the page text, the markup and the three API answers: 0 |
| 18 | network health on /network/: status, reasons, thresholds | PASS | status "warning" with 1 reason(s) from the node |
| 19 | security status page: indicators next to the node's published thresholds | PASS | status "warning", 14 thresholds, top payout address 55.2% |
| 20 | Q-ID search on /q-id/: a registered name | PASS | carol-14952.q: active, expires after block 169 |
| 21 | Q-ID search: a free name is available, with the fee | PASS | nobody-has-this-name.q: available, fee 1 QBQ |
| 22 | Q-ID search: an impossible name is refused before any request | PASS |  |
| 23 | Q-ID name page in the explorer: record and history | PASS | carol-14952.q: 3 operation(s): renew, update, register |
| 24 | Q-ID name states as the node gives them: state, grace end, last update, whether it can be registered | PASS | carol-14952.q active (registrable False, grace ends after block 189): shown; demo-14952.q expired (registrable True, grace ends after block 121): shown |
| 25 | mempool on the explorer home: a transaction just sent by the wallet | PASS | tx d644a9d4bf455baf... listed with its fee and fee rate |
| 26 | transaction page: a transaction in the mempool | PASS | status on the page matches the node: mempool |
| 27 | search box: height, block hash, transaction id, address, name, and five kinds of bad input | PASS | a height: ok; a block hash: ok; a block hash in upper case with spaces: ok; a transaction id: ok; an address: ok; a name with .q: ok; a bare name: ok; a height that does not exist: ok; 64 hex digits that are nothing: ok; an address of another network: ok; garbage: ok; garbage that looks like a number: ok |
| 28 | search by link (/explorer/?q=...) | PASS |  |
| 29 | mining calculator fed by the node's real difficulty, hashrate, subsidy and fees | PASS | difficulty 293,485,463, network hashrate filled in as 5.06692 MH/s, subsidy 5 QBQ, fees 0.02443869 QBQ per block (24 h average); an estimate in QBQ only (no price exists) |
| 30 | market page: no swap board on this node (501), name listings and sales read from the node | PASS | swap board: honest "not running yet"; name market: 0 listings; sales read from /v1/names/sales |
| 31 | full DNA without archive indexes: the address page says so and shows what it can (format, mining account) | PASS |  |
| 32 | full DNA without archive indexes: rich list | PASS |  |
| 33 | full DNA without archive indexes: spent outputs are not shown as unspent | PASS | 1 of 2 outputs are spent; the full node says so itself (`spent`, spender_index false) and the page shows them as spent without a spender |
| 34 | DNA in public mode (the explorer's node behind the proxy): peer counts shown, no peer listed | PASS | public_api True, mode full: 1 peer(s), 0 inbound, 1 outbound, list empty |
| 35 | outage test: seven pages open with live data before the node is stopped | PASS |  |
| 36 | the node was stopped cleanly (`stop` on standard input, exit status 0) and its API port is closed | PASS | 2.9 s |
| 37 | node stopped: home page network card and header | PASS | after 16 s: "Network data unavailable" shown: True; header pill "Data unavailable"; no zero or old figure shown |
| 38 | node stopped: org home page network card | PASS | after 18 s: "Network data unavailable" shown: True; header pill "Data unavailable"; no zero or old figure shown |
| 39 | node stopped: explorer home | PASS | after 20 s: "Network data unavailable" shown: True; header pill "Data unavailable"; no zero or old figure shown |
| 40 | node stopped: explorer block page | PASS | after 21 s: "Network data unavailable" shown: True; header pill "Pre-launch"; no zero or old figure shown |
| 41 | node stopped: network health and DNA Map | PASS | after 23 s: "Network data unavailable" shown: True; header pill "Data unavailable"; no zero or old figure shown |
| 42 | node stopped: mining calculator live inputs | PASS | after 27 s: "Network data unavailable" shown: True; header pill "Data unavailable"; no zero or old figure shown |
| 43 | node stopped: market page | PASS | after 29 s: "Network data unavailable" shown: True; header pill "Data unavailable"; no zero or old figure shown |
| 44 | node stopped: Q-ID lookup | PASS | "Network data unavailable", the DNA did not answer |
| 45 | the node was started again and answers | PASS | 1.1 s |
| 46 | node back: home page network card and header recovers without a reload | PASS | 14 s after the restart |
| 47 | node back: org home page network card recovers without a reload | PASS | 16 s after the restart |
| 48 | node back: explorer home recovers without a reload | PASS | 18 s after the restart |
| 49 | node back: explorer block page recovers without a reload | PASS | 19 s after the restart |
| 50 | node back: network health and DNA Map recovers without a reload | PASS | 21 s after the restart |
| 51 | node back: mining calculator live inputs recovers without a reload | PASS | 25 s after the restart |
| 52 | node back: market page recovers without a reload | PASS | 27 s after the restart |
| 53 | node back: Q-ID lookup answers again | PASS |  |
<!--/FEATURES-->

Screenshots: <!--SHOTS-->312 captures in the last complete run (every view at 360, 768, 1280 and 1920 px, light and dark), 0 with horizontal overflow, a loader that stayed, a script error or a Content-Security-Policy violation<!--/SHOTS-->.

Looked at by eye, besides the automatic audit: the explorer home (figures, "last 90
intervals" under the block time), block 124 ("In the main chain: Yes", the nonce as the
node's string, the chain work), the renewal of `carol-14952.q` (confirmed "in block 109 of
the main chain", its block time, both outputs "unspent"), `demo-14952.q` after its grace
period ("Expired", "Can be registered now: Yes", "Last owner", "Last target (does not
resolve)"), the network page in dark (health with 14 named thresholds, seeds as counts) and
the flat DNA Map with the test table's one count drawn at the centre of Germany.

## 3. What was changed on the site side

### 3.1 In this run: the API contract of `docs/spec/api.md`

The node's answers changed to follow the number rule (an integer that can exceed 2^53 is a
decimal string) and gained fields. Every change is in `website/shared/`; the fixture
`website/dev/mock_api.py` answers in the same shapes, and `website/tests/api-shapes.test.mjs`
renders them.

| Field or route | What the node sends now | What the site does with it |
|---|---|---|
| `nonce` (`/v1/block`, `/v1/header`) | a decimal string | shown as that string, exactly (a BigInt where arithmetic is needed); the raw header is read only for an answer that still has a JSON number |
| `difficulty`, `work`, `share_difficulty` | decimal strings | formatted from the string with digit grouping, never through a float; charts plot them as estimates |
| `/v1/info` `block_time_avg`, `block_time_window` | `null` below two intervals; the window the average is over, without the wait before block 1 | "not enough blocks yet", or "last N intervals" (it said "last 90 blocks" before) on the home page, the explorer, the security page and the calculator |
| `/v1/info` `mode`, `spender_index`, `public_api` | what the DNA keeps | `mode` decides whether archive views are tried; `spender_index` explains a spent output without a spender |
| `/v1/block` `in_main_chain` | `false` for a block of an abandoned branch (served by hash; no payouts; `fees` and `pool_after` null) | a "Side branch" pill and notice, "In the main chain: No", "not known: the block was never on the main chain" for fees and pool, a link to the main-chain block at that height, no "Next block" |
| `/v1/headers` `first_hash` | the hash of the first header | the raw-header fallback is used only if it belongs to the block shown |
| `/v1/tx` `in_main_chain`, `time`, `spender_index`; outputs `spent`, `salt`, `commit_hash` | as specified | "Confirmed in block N of the main chain", the block time; the spent state from `spent` in every mode (four cases, including "unspent on the chain; spent by a transaction in the mempool"); the salt a registration reveals; a pre-commitment's hash with what it binds. The per-output `/v1/utxo` requests remain only for an answer without `spent` |
| `/v1/address/{a}/txs` `block`, `time` | per entry | a "Time" column; the block linked by its hash |
| `/v1/name` `expired`, `registrable`, `grace_end`, `updated_height`; history `next` | as specified | the states Active, In grace, Expired (with the last record, labelled as not resolving), "Can be registered now", "Only the owner can renew until block N" or "Grace period ended after block N", "Record last written in block N"; "Showing the newest 50 operations" when there are more |
| `/v1/distribution` `height` | the block the bands are for | "at block N (rebuilt at most every 30 seconds)" |
| `/v1/peers` `count`, `inbound`, `outbound`, `latency_ms` | counts always, entries empty in public mode; the round trip rounded up to 10 ms | "N peers: X inbound, Y outbound"; in public mode, that the DNA lists no peer; a "Round trip" column ("at most 140 ms", "10 ms or less", "not measured yet") |
| `/v1/netmap` `geography`, `geography_attribution`, `countries` | counts per country at the country centre in whole degrees; node entries keep null coordinates | the DNA Map draws each count at its country centre, labelled "N DNA counted in XX. The mark is at the centre of the country, not at any DNA"; a table of counts; the credit line next to the map; DNA without a known country on the globe's outer ring; "By country" in the explorer. No DNA is ever shown with a country or a position |
| `/v1/health` `seeds`, `block_time_window`, three thresholds | seeds as `{configured, state, resolutions, answers}`; `block_time_window_blocks`, `block_time_min_intervals`, `concentration_min_blocks` | seeds as counts and a state in words (the old array and its host-name filter are gone); "The block time is not judged yet: it needs 20 intervals", "The concentration of work is not judged before block 20"; the thresholds named with units |
| `Cache-Control`, `ETag` | on every answer | requests use `cache: "no-cache"` (they used `no-store`): the browser revalidates with the ETag and gets 304 for an unchanged answer, and never shows an answer the DNA has not just confirmed |

Every "Network data unavailable" state stays as it was; the outage checks below exercise them.

### 3.2 In the earlier runs

Every item was a difference between what the site's JavaScript expected
(written against `docs/spec/api.md` and the fixture) and what the node
answers. All were fixed in `website/shared/`; the node was not touched. The
fixture `website/dev/mock_api.py` now answers in the node's shapes too.

| # | Route | The node answers | What the site did before | Now |
|---:|---|---|---|---|
| 1 | `GET /v1/blocks` | `{blocks: [...], next: <number>}`; a summary has `time`, `miner` (an address), no `share_miners` | read `items`; "Age" from `timestamp` was empty; a column "Share miners" was empty | reads `blocks`; age from `time`; column "Header found by"; a block list `#/blocks` with paging by `before` |
| 2 | `GET /v1/richlist` | `{entries: [...], next}` | read `items` or `richlist`: the rich list said "No address holds a balance yet" | reads `entries` |
| 3 | `GET /v1/address/{a}/txs` | `{txs: [{height, txid, received, sent, kind, confirmations}]}`; `kind: "reward"` rows are mining payouts whose `txid` is an outpoint id | showed an empty "Time" column and linked payouts as transactions (a link that ends in "Not found") | column "Confirmations"; payouts labelled "mining payout, created by consensus, not a transaction", linked to their block |
| 4 | `GET /v1/address/{a}/utxos` | `{utxos: [...]}` with `reward`, `spendable_height` | read by a fallback; no maturity shown | reads `utxos`; "immature until block N" |
| 5 | `GET /v1/tx/{txid}` | a spent mining reward is `reward: true` with the kind of its output | looked for `kind: "reward"`: reward inputs were linked as transactions | reads `reward`; a card "Signatures" with both sizes per signer |
| 6 | `GET /v1/tx/{txid}` on a node without the archive index | `spent_by: null` for every output, spent or not | showed "unspent" for spent outputs | asks `GET /v1/utxo/{txid}/{index}` for each output; says "spent (this DNA keeps no index of the spender)" |
| 7 | `GET /v1/block/{id}` | `nonce` as a JSON number, above 2^53 for most blocks; `miner_address` | showed a rounded, wrong nonce | reads the exact nonce from the raw header (`GET /v1/headers?from=&count=1`); test with a real header |
| 8 | `GET /v1/mempool` | `txs: [{txid, fee, size, fee_per_kb, added, depth}]` | columns "Inputs" and "Outputs" were empty | columns "Fee per 1,000 bytes" and "Received" |
| 9 | `GET /v1/peers` | `{peers: [...]}`; `latency_ms` always `null`; `connected_for` rounded to the hour | showed "0 ms" for every peer: an invented figure | no latency column; "under 1 h" or "about N h" |
| 10 | `GET /v1/health` | `status` is `ok`, `degraded` or `warning`, with `reasons`; thresholds named `top1_share_warning_ppm` and so on; `seeds: [{seed, state}]` | did not know `warning` (shown raw, unstyled); no reasons; thresholds as raw keys; seeds as dashes | the three states, the node's reasons with ppm as percent, named thresholds with units; a seed is printed only if it is a host name, never a numeric address |
| 11 | `GET /v1/stats` | a point is a group of blocks; `shares`, `txs`, `fees` are sums over the group; `difficulty` is a string | plotted sums as "per block"; the calculator's "recent fees per block" was a sum | divided by the blocks a point covers (on a chain of under 240 blocks a point is one block; the grouped case is covered by the fixture, not by this devnet) |
| 12 | `GET /v1/shares` | `{pending, accepted_since_start, share_difficulty, share_window, recent, miners_last_blocks, window}` | printed whatever integer keys it found | named rows, the inclusion window, the newest pending shares |
| 13 | `GET /v1/netmap` | `country`, `lat`, `lon` always `null`; `capabilities`; `last_seen` rounded to the hour | an empty flat map without a word; a table with "not known" in two columns; "34 min ago" for an hour-rounded time | the flat map says that no DNA can be placed and why; no country and position columns unless an observer sends them; "last seen, to the hour"; the page text no longer promises positions |
| 14 | `GET /v1/distribution` | the last band's `max` is the supply cap; empty bands are listed | "1,000,000 QBQ to 21,000,000 QBQ" and rows of zeros | "and above"; empty bands left out |
| 15 | any, HTTP 429 or 408 | the node's own request budget (`Retry-After: 10`) and its 30 s limit | "Not a valid request" | "The DNA is busy" with a retry button (not produced in this run: local requests are not limited) |
| 16 | `GET /v1/info` on a network that is not mainnet | `network: "devnet"` | switched the whole site to its "launched" wording | launched wording only for mainnet; devnet and testnet fill the widgets, are named in the band, the header and every explorer heading, and every pre-launch statement stays |
| 17 | no answer after an answer | | said "Pre-launch: nothing to measure yet" again, although it had just shown data | once the API has answered, silence reads "The DNA that serves this site did not answer" |
| 18 | no answer, several requests at once | | each failed request doubled the pause: one round of failures reached the 5-minute pause, and the market page had not recovered 234 s after the node was back | one round of failures lengthens the pause once; every widget follows the header's status check |
| 19 | the calculator after an outage | | kept the last live network hashrate in the field as if it were current | the field is cleared and says that the live value is unavailable |

Also changed, from the supply-chain audit (`docs/audit/2026-12-04-supply-chain.md`, QBQ-S-15):
the request timer now runs until the body has been read, a body above 4 MiB is refused,
list items that are not records are dropped, lookups by a key from the API find no
inherited property, and every explorer view runs inside one guard that ends in a state
"The answer could not be read" instead of a loading skeleton that stays.

## 4. What the node lacked or did differently, and what became of it

Listed for the engineers of the node in the earlier runs. Nothing was changed in the node by
this work; the node changed in between, and this run checked the result.

1. **`nonce` was a JSON number** above 2^53 for most blocks. **Fixed in the node:** a decimal
   string. Seen in this run: block 70's nonce `16610821278962680106`, equal to its raw header
   (as a double it would read 16610821278962679808).
2. **`block_time_avg` counted the wait between the genesis timestamp and block 1.** **Fixed:**
   that interval is never counted, the window is published as `block_time_window`, and below
   two intervals the average is `null`.
3. **`/v1/address/{a}/txs` had no time.** **Fixed:** `block` and `time` per entry.
4. **`spent_by` was `null` for a spent output on a node without the archive index.** **Fixed:**
   `spent` is known in every mode, and `spender_index` says whether `spent_by` can be filled.
5. **`/v1/netmap` had no geography.** **By design, with an option now:** node entries still
   carry null coordinates; a node started with `--geo-db` publishes counts per country at the
   country centre (`geography: "country"`), and the sites draw those.
6. **`latency_ms` was always `null`.** **Fixed:** the round trip of the last ping, rounded up to
   10 ms (seen: 10 ms on loopback).
7. **`/v1/btc-price` does not exist.** **Unchanged, and now stated in the contract:** the node
   serves no price of any kind (`docs/spec/api.md` section 2.6). The price card says "USD
   conversion unavailable" and the market page "the swap board is not running yet".
8. **`/v1/health` echoed the configured seed text.** **Fixed:** seeds are counts and a state.
9. **`docs/spec/api.md` did not describe the answers.** **Fixed:** the contract is exact and is
   tested against the node (`api::the_api_contract`).
10. **No `Cache-Control`.** **Fixed:** every answer carries `Cache-Control`, and cacheable
    answers an `ETag` (seen: `public, max-age=5` and a strong tag on `/v1/block/2`,
    `no-store` on `/v1/health`, `public, max-age=30` on `/v1/distribution`).

Seen in this run:

- **The difficulty rule of decision 0004 is not in the node yet.** The node computes LWMA-1, as
  section 8.4 of the specification still states. The sites describe the rule of decision 0004
  and say, on the page that renders section 8.4, that the section is being replaced. When the
  specification changes, `website/specdata.py` reads `N` and `T` from it instead of from the
  decision record, and `dev/check.py` stops printing its note about it.
- On a fresh devnet the first 30 blocks came about one second apart (initial difficulty 200,
  one CPU miner); the node's health status said so in its own words ("the last 32 blocks
  arrived 1 s apart on average, below 30 s"), and the security page showed that sentence.
- In public mode (`--public-api`) `/v1/peers` answered `{"count":1,"inbound":0,"outbound":1,"peers":[]}`
  and `/v1/info` `public_api: true`, as specified.

Observed in the earlier runs, outside the API:

- `qubiqoin-walletd`: the first `getnewaddress` after the first unlock
  returned the address that `qubiqoin-wallet-cli new` had printed for the
  same wallet file (recorded in `website/data/recorded/walletd-start.txt`
  and `walletd-address.txt`).
- `qubiqoin-wallet-cli`: right after a payment the change is `unconfirmed`
  and `available` is 0, so a second payment in the same block interval is
  refused with "insufficient funds" (recorded in
  `website/data/recorded/cli-balance-after-send.txt`). Probably intended;
  the guide says so.
- `docs/integration/exchanges.md` section 6, point 3, still calls the two
  reward findings "open". The site renders that file and replaces the
  passage, and says that it did. `docs/known-reference-findings.md` still has
  "OPEN: owner decision pending" in its table; the same section ends with
  the decision, so the site quotes it unchanged.

## 5. What a reverse proxy in front of the node has to do (`api.qubiqoin.com`)

There is no `api.qubiqoin.com` yet. These are requirements, checked against
the node's behaviour on the devnet. A configuration for them now exists,
`deploy/caddy/api.Caddyfile.snippet` (CORS for exactly the two sites,
`X-Real-IP`, a node with `--public-api`); it is not deployed and was not
tested against a running Caddy in this run. The node behind it should run in
public mode, as node1 did here.

**Addressing and TLS**

- The sites are built with `--api https://api.qubiqoin.com`, and their
  Content-Security-Policy allows `connect-src 'self' https://api.qubiqoin.com`
  and nothing else. The host name must be exactly that, HTTPS only. The two
  sites now redirect HTTP to HTTPS at the origin and at Cloudflare; the API
  host needs the same, and it is not covered by the sites' HSTS header (no
  `includeSubDomains`; audit QBQ-S-24).
- The node stays on `127.0.0.1:40334`. Only the proxy reaches it.

**`X-Real-IP` (required)**

- The proxy must set `X-Real-IP` to the client's address on every request
  and must overwrite a value the client sent. Verified on the devnet node
  (`website/data/recorded/node-headers.txt`): the same request with
  `Origin: https://example.org` is answered `403 forbidden` ("this node
  answers only programs and pages of this computer") without the header and
  `200` with it. Without the header every visitor's request would be refused,
  and with a client-controlled value the node's rate limits could be evaded.
- If Cloudflare is in front, the client address is the one Cloudflare
  reports (`CF-Connecting-IP`), and the origin must accept connections from
  Cloudflare only; otherwise that header can be forged as well (audit
  QBQ-S-4 is the same hop).

**CORS**

- The node answers every `GET` with `Access-Control-Allow-Origin: *`. The
  proxy snippet replaces that with the requesting origin when it is
  `https://qubiqoin.com` or `https://qubiqoin.org`, with nothing otherwise,
  and sends `Vary: Origin` on every answer. The sites need exactly that: they
  read the API from those two origins only. A local preview (an
  `http://127.0.0.1` origin) therefore cannot read `api.qubiqoin.com`, which
  is intended.
- The sites send `Accept: application/json` and no credentials, so a browser
  makes no preflight for them. The proxy must not require cookies or add
  `Access-Control-Allow-Credentials`.

**What to let through**

- `GET`, `HEAD` and `OPTIONS` on `/v1/...`. That is everything both sites
  use: `info`, `supply`, `blocks`, `block/*`, `headers`, `tx/*`, `utxo/*`,
  `mempool`, `address/*`, `validate/*`, `richlist`, `distribution`,
  `name/*`, `names`, `names/market`, `names/sales`, `miner/*`, `shares`,
  `peers`, `netmap`, `stats`, `health`, and `swap/*` (501 today).
- Decide deliberately about the rest; the sites need none of it:
  `POST /v1/tx`, `POST /v1/mining/template`, `POST /v1/mining/submit`,
  `POST /v1/names/market`, `POST /rpc`, and the WebSocket `/v1/ws`. A `POST`
  with an `Origin` header is refused by the node unless the origin is named
  with `--api-origin`.
- `/v1/node/self` answers 404 as soon as `X-Real-IP` is present. `/v1/reach`
  exists only with `--reach`.

**Caching**

- The node now sends `Cache-Control` on every answer and an `ETag` on
  cacheable ones (`docs/spec/api.md` section 7.5): `max-age=5` for what
  follows the tip, 60 s for blocks and transactions with 100 confirmations,
  30 s for `netmap`, `richlist` and `distribution`, `no-store` for `mempool`,
  `health` and `utxo/*`. A shared cache at the proxy should follow those
  headers rather than rules of its own. The pages ask with
  `cache: "no-cache"` (revalidation with the ETag; 304 when unchanged) and
  poll: `/v1/info` every 30 s on every page, the explorer's first view every
  30 s, the network page and the calculator every 60 s.
- The cache key must include the query string (`limit`, `before`, `cursor`,
  `range`, `from`, `count`, `owner`). Do not cache 4xx and 5xx answers for
  more than a second: the pages treat 404, 429, 501 and 5xx as different
  states and try again on their own schedule.
- Cloudflare gave the sites' scripts four hours on its own (audit QBQ-S-24).
  The API host must not inherit a rule like that.

**Rate limits**

- With `X-Real-IP` present the node applies its own budgets per client, per
  network and for all clients together, by cost class (`docs/spec/api.md`
  section 7.1; for example 3,000 cheap reads a minute, 600 that scan, 60
  heavy ones such as `richlist` and `distribution`). Over budget it answers
  `429` with `Retry-After: 10`, and after 30 s of work `408`.
- A limit at the proxy can be looser than that or absent; it should not be
  tighter than about one request a second per visitor, or an open explorer
  tab with the network page next to it runs into it. The pages show "The
  DNA is busy" for 429 and try again.
- One page load of the explorer's first view makes 3 requests, a block page
  2 to 3, an address page 5, the network page 2, every page 1 to 3 for the
  header and the price card.

**Headers**

- `X-Content-Type-Options: nosniff` on the API host. No frame, script or
  cookie concerns: the answers are JSON.
- Do not rewrite or compress in a way that changes the body: the pages
  accept only JSON objects.

## 6. Documentation written from the programs

**Not redone in this run.** The recorded `--help` texts and sessions below were written in the
earlier runs from the binaries of commit `bad61e6`, and `check.py` compares them with those
binaries (`.local\wt-target\release`), not with the ones built for this run. The programs changed
since: for example `qubiqoin-wallet-cli name commit` now takes `--target`, because the
pre-commitment fixes the target (decision 0003). The guides must be recorded again
(`python website\dev\record.py all`) from the release binaries before they are published as
describing them.

In the earlier runs `website/dev/record.py` wrote, from the binaries of that time and that devnet:
42 `--help` texts (`website/data/help/`) and 27 recorded files
(`website/data/recorded/`). The guides include those files; `check.py`
compares every option a guide or a session uses with the recorded `--help`
and the recorded `--help` with what the programs print. Four pages are
written from them: "Run a Full DNA" (it replaces a stub), "Run the miner",
"The command-line wallet" and "Exchanges and integrators: from zero to a
deposit and withdrawal loop". Five more are rendered from repository
documents: the wallet daemon, its recorded examples, the exchange
simulation, the chain synchronization specification and the internal
findings of 2026-12-04.

In recorded files a hexadecimal string of more than 200 characters (a whole
transaction) is cut to 64 characters and the cut is marked with the full
length; program names are written without `.exe` and the directory of the
run as `devnet`. Nothing else is changed.

Recorded, among others: a new node that synchronised the chain of its peer
and stopped on `stop` with exit status 0; the node's refusal to run mainnet
("QUBIQOIN has not been launched", exit status 2); the miner's events; a
wallet daemon session with a deposit credited at two confirmations, a
withdrawal (`sendtoaddress`, one input, 3.67 s from request to response
while six cores were mining) and a mining payout that appears as `immature`
and then `generate` with the id of a payout outpoint and no transaction
behind it.

## 7. What was not tested

- Any browser but headless Microsoft Edge (software rendering for WebGL).
  No Firefox, no Safari, no phone.
- Mainnet and testnet. Mainnet is not launched; the node refuses it.
- The difficulty rule the sites describe (decision 0004): the node does not
  implement it yet. The pages' text is checked against the decision record
  and the research report by `check.py`, not against a running chain.
- A block of a side branch and a transaction off the main chain: no
  reorganization happened on this devnet. The side-branch view is covered by
  the fixture and by `website/tests/api-shapes.test.mjs` only.
- A long chain: this one had a little over 100 blocks. `/v1/stats` therefore
  returned one point per block; grouped points, more than 100 rich-list
  entries, `next` cursors of address lists and of a name's history, and a
  mempool of more than a few transactions were not produced by the real node.
- The DNA Map with more than a few observed DNA, and country counts from a
  real address table: the only table was the two-line test file above.
- Statuses other than `warning` from `/v1/health`: a network with one miner
  is always `warning`. `ok` and `degraded` are covered by the fixture only.
- HTTP 429 and 408 from the node (local requests are not limited).
- The public path: no `api.qubiqoin.com`, no reverse proxy, no TLS, no
  Cloudflare, no real latency. Public mode was tested on node1 directly; the
  Caddy snippet was not run.
- HTTP 304 answers in the browser: the pages now revalidate with the ETag,
  and the outage and recovery checks passed with that, but the number of
  304 answers was not counted.
- A reorganization while the explorer is open, and a node that is syncing
  (`synced: false`): the "Stale" states are covered by the fixture only.
- The swap board and a price: the node has no swap board, so the price card
  and the market page were seen only in their "no board" state against the
  real node.
- Name market listings and name sales with entries (both lists were empty).
- The wallet daemon: it was not run in this run. Reorganizations through the
  daemon are in `docs/evidence/exchange-simulation.md`.

## 8. Stopping

<!--STOP-->
`python website\dev\livenet.py ctl stop` wrote the line `stop` to every process it had started. Every stop of this session, in order:

| Process | Stopped at (local time) | Exit status |
|---|---|---:|
| miner | 00:38:33 | 0 |
| miner | 00:54:40 | 0 |
| node0 | 00:56:11 | 0 |
| miner | 01:05:59 | 0 |
| node1 | 01:05:59 | 0 |
| node0 | 01:05:59 | 0 |

Every exit status is 0. After it, no port from 42700 to 42719 accepts a connection (each was tried). The local site servers and the browser belong to `live.py` and end with it; the wallet commands of `livechain.py` and `live.py` each ran to completion and left no process.
<!--/STOP-->
