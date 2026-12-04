# Evidence: the websites against a real node

Date: 2026-12-04, in two sessions (18:10 to 19:02 and 20:07 to 22:00 local time, UTC+4).
The first session was cut by a fault of the platform that ran the work, not of
any program under test.

What ran: both static sites (`website/`), built with their API base pointed
at a real `qubiqoind`, served locally and driven in a real browser (headless
Microsoft Edge 158.0.4370.45 over the DevTools protocol) through every view
that shows live data. Until this run the sites had only ever seen the fixture
API `website/dev/mock_api.py`.

Result: **<!--SUMMARY-->50 of 50 live checks passed against the real node. 280 screenshots were taken, 0 with a layout or script problem.<!--/SUMMARY-->**

Nothing was deployed. No commit was made.

## 1. What ran

Binaries: `.local\wt-target\release\`, built from the commit now called
`bad61e6` ("Consensus: share inclusion window is 4 blocks"; `d63c342` before
the history was rewritten for the author name). They were not rebuilt, with
one exception the task named: `qubiqoin-wallet-cli` was built into the same
directory from the worktree `.local\wt-head` while it stood at that commit
with the committed `apps/qubiqoin-wallet-cli`, `apps/qubiqoin-walletd` and
`crates/qubiqoin-client` beside it (byte-identical to the committed files;
`git diff --no-index` reported nothing).

```
cd .local\wt-head
cargo build --release -p qubiqoin-wallet-cli --target-dir ..\wt-target -j 6      (1 min 16 s)
```

| Program | `--version` | SHA-256 of the file used |
|---|---|---|
| `qubiqoind.exe` | qubiqoind 0.1.0 | `d4484c3fc82213c703386c25ff54f5ecb676ef53e0e4c0f70ab1a4ab2c4da6f0` |
| `qubiqoin-miner.exe` | qubiqoin-miner 0.1.0 | `2f877ebdab0ce1b36f2abda3aafccab05facfc771e00969b9a6d3c8b8c137d26` |
| `qubiqoin-wallet-cli.exe` | qubiqoin-wallet-cli 0.1.0 | `00e694b9588744e6a5248869104e170500db6120c07cd151913d89288e1d649f` |
| `qubiqoin-walletd.exe` | qubiqoin-walletd 0.1.0 | `2d192c40b71f5826faadf1540ce0680f106d8e91ccd15c36c20aa3d805e924b5` |

The binaries in `target\release` were never used.

Environment: Windows 10.0.26300, 13th Gen Intel Core i9-13900K, Python
3.13.5, Node 22.18.0. The machine was in use by other work the whole time
(processor load at or near 100 percent), so every time below is an upper
bound for this machine, not a benchmark.

### The network

Development network (`qubiqoin-devnet-1`), loopback only, no seeds. Ports
42700 to 42719 and no others:

| What | Address | Started as |
|---|---|---|
| node0, archive | P2P 127.0.0.1:42700, API 127.0.0.1:42701 | `qubiqoind --network devnet --data-dir .local\devnet\website\node0 --listen 127.0.0.1:42700 --rpc 127.0.0.1:42701 --mode archive --no-seeds --allow-private-peers --stdin-control --api-origin http://127.0.0.1:42706 --api-origin http://127.0.0.1:42707` |
| node1, full | P2P 127.0.0.1:42710, API 127.0.0.1:42711 | the same with `--mode full --peer 127.0.0.1:42700` |
| miner | none | `qubiqoin-miner --node http://127.0.0.1:42701 --address <address of a test wallet> --backend cpu --threads 3 --json --stdin-control` (later 8, then 6 threads) |
| a third node, for the guides | P2P 127.0.0.1:42712, API 127.0.0.1:42713 | started and stopped by `website/dev/record.py node` |
| wallet daemon, for the guides | 127.0.0.1:42715 | started and stopped by `website/dev/record.py walletd` |
| the two sites, API = node0 | 127.0.0.1:42706 (com), 42707 (org) | `website/dev/serve.py` through `website/dev/live.py` |
| the two sites, API = node1 | 127.0.0.1:42708 (com), 42709 (org) | the same |

Data directory: `.local\devnet\website\` (ignored by git).

```
python website\dev\livenet.py run --fresh                 two nodes; owns their standard input
python website\dev\livenet.py ctl miner-start <address> 3
python website\dev\livenet.py ctl node-stop 0             the outage test (done by live.py)
python website\dev\livenet.py ctl node-start 0
python website\dev\livenet.py ctl stop                    stops everything with the line `stop`
python website\dev\live.py                                build, serve, test every feature, the outage, screenshots
python website\dev\record.py all                          --help texts and recorded sessions for the guides
```

`website/dev/livenet.py`, `live.py` and `record.py` are new. `live.py` reads
the node's own answers over HTTP to know what a correct page must show, then
compares what the browser shows with them; it types into the search box and
the Q-ID field with real key events.

### What was put on the chain

With the committed command-line wallet, four throwaway wallets (fixed test
password, in the environment):

<!--CHAIN-->- mining to an address of the first wallet, and for a few blocks to an address of the wallet daemon: 192 blocks when this was written, 39 payouts created by consensus;
- 19 transactions in blocks, 2 of them with two inputs (two authorizations, about 74 kB), 36 outputs in all: payments between the wallets, one to two addresses, pre-commitments, registrations and updates of names;
- names on the chain when this was written: carol-3337.q (active);
- the supply invariant at height 192: 96,000,000,000 = 2,815,508,732 + 723,009,092 + 92,461,482,176 qubit: holds;<!--/CHAIN-->
- Q-ID names: `alice.q` (registered, updated, then left to expire: it was
  seen active, in grace and available again), `devnet-demo.q` (registered
  with another target, later expired), `carol-<n>.q` (registered, updated,
  paid to by name);
- through the wallet daemon: a deposit, a withdrawal and a mining payout to
  an address of the daemon's wallet.

**Recovery phrases.** `qubiqoin-wallet-cli new` shows the phrase on a
terminal or writes it to a new owner-only file; without a terminal there is
no third way. The recordings had no terminal, so each `new` wrote its phrase
file under `.local\devnet\website\wallets\`, and the file was deleted in the
same command, unread. No phrase was printed, logged or kept, and the
recorder refuses to save any text that holds the test password, a daemon
cookie or 12 or more numbered words.

### The interruption

At about 19:02 the session ended without warning; both nodes and the miner
were killed without the line `stop`. At 20:25 both nodes were started again
on the same data directories. Both opened their databases without a repair
step, at height 104 with the same tip, and
`issued == pool + unpaid_credits + utxo_total` held
(52,000,000,000 = 3,347,119,387 + 3,289,352,239 + 45,363,528,374 qubit).
This is one observation of an unclean stop, not a test of power loss.

## 2. Every live feature, against the real node

From `website/dev/shots/live/report.json` of the last complete run. PASS means
the browser showed what the node had answered; the detail is what was compared.

<!--FEATURES-->
| # | Feature | Result | What was compared |
|---:|---|---|---|
| 1 | qubiqoin.com home: live figures (height, hashrate, block time, issued) and the devnet label | PASS | height 183, 1.24 MH/s, block time 2 min, issued 915 QBQ; header pill "Devnet · block 183"; price card: Price forming, no swap board |
| 2 | qubiqoin.org home: live figures (height, hashrate, block time, issued) and the devnet label | PASS | height 183, 1.24 MH/s, block time 2 min, issued 915 QBQ; header pill "Devnet · block 183"; price card: Price forming, no swap board |
| 3 | explorer home: chain figures and the 15 latest blocks with their age | PASS | 15 block rows, 15 with an age; tag "Devnet data" |
| 4 | block list: 50 per page, paging by the node's `before` cursor | PASS | 50 rows; next page #/blocks/134; the older page starts at block 133: True |
| 5 | block page by height: header, exact nonce, rewards, payouts, transactions | PASS | block 180: 1 payouts, 0 transactions, nonce 10089934100317125525 (the JSON number would read 10089934100317124608) |
| 6 | block page by hash | PASS | hash 777ad08f88d1e475... shows block 180 |
| 7 | transaction page: both signatures' sizes, inputs, outputs, fee | PASS | 2 signer(s): ML-DSA-87 9,254 bytes, SLH-DSA-SHAKE-256s 59,584 bytes of a 74,444-byte transaction; 2 inputs, 2 outputs |
| 8 | transaction page: a Q-ID name output with its operation, owner and target | PASS | carol-3337.q, update |
| 9 | transaction page: an input that spends a mining reward is labelled, not linked as a transaction | PASS | tx 763b845407096134... |
| 10 | address page: balances, mining account, unspent outputs, history | PASS | dqbq1qlkakepcq7r2h...: confirmed 772.30500609 QBQ, 31 unspent outputs, 39 history entries (payouts labelled as consensus-created) |
| 11 | address page: the Q-ID names an address owns | PASS | carol-3337.q |
| 12 | rich list | PASS | 20 addresses, first dqbq1qlkakepcq7r2h... with 772.30500609 QBQ |
| 13 | distribution: supply figures, the supply invariant, balance bands, emission chart | PASS | invariant holds at block 183: 91500000000 = 3372677837 + 1490019383 + 86637302780 qubit; 5 non-empty bands |
| 14 | mining statistics: five charts from /v1/stats and the pending shares | PASS | 5 charts over 183 points; share window 4 blocks; share difficulty 2,555,149 |
| 15 | DNA statistics: observed DNA by kind, version, state; the peers; no IP address | PASS | 5 observed, 1 peer row(s), IPv4-like strings on the page: 0; no latency is invented (the node sends none) |
| 16 | DNA Map: table, flat map, globe; never an IP address | PASS | 5 DNA in the table; the node publishes no position, and the flat map says so; IPv4-like strings in the page text, the markup and the three API answers: 0 |
| 17 | network health on /network/: status, reasons, thresholds | PASS | status "warning" with 1 reason(s) from the node |
| 18 | security status page: indicators next to the node's published thresholds | PASS | status "warning", 11 thresholds, top payout address 91.6% |
| 19 | Q-ID search on /q-id/: a registered name | PASS | carol-3337.q: active, expires after block 203 |
| 20 | Q-ID search: a free name is available, with the fee | PASS | nobody-has-this-name.q: available, fee 1 QBQ |
| 21 | Q-ID search: an impossible name is refused before any request | PASS |  |
| 22 | Q-ID name page in the explorer: record and history | PASS | carol-3337.q: 2 operation(s): update, register |
| 23 | mempool on the explorer home: a transaction just sent by the wallet | PASS | tx 422eb389bcbe58cc... listed with its fee and fee rate |
| 24 | transaction page: a transaction in the mempool | PASS | status on the page matches the node: mempool |
| 25 | search box: height, block hash, transaction id, address, name, and five kinds of bad input | PASS | a height: ok; a block hash: ok; a block hash in upper case with spaces: ok; a transaction id: ok; an address: ok; a name with .q: ok; a bare name: ok; a height that does not exist: ok; 64 hex digits that are nothing: ok; an address of another network: ok; garbage: ok; garbage that looks like a number: ok |
| 26 | search by link (/explorer/?q=...) | PASS |  |
| 27 | mining calculator fed by the node's real difficulty, hashrate, subsidy and fees | PASS | difficulty 81,764,799, network hashrate filled in as 1.24745 MH/s, subsidy 5 QBQ, fees 0.01643619 QBQ per block (24 h average); an estimate in QBQ only (no price exists) |
| 28 | market page: no swap board on this node (501), name listings and sales read from the node | PASS | swap board: honest "not running yet"; name market: 0 listings; sales read from /v1/names/sales |
| 29 | full DNA without archive indexes: the address page says so and shows what it can (format, mining account) | PASS |  |
| 30 | full DNA without archive indexes: rich list | PASS |  |
| 31 | full DNA without archive indexes: spent outputs are not shown as unspent | PASS | 0 of 2 outputs are spent according to the archive node; the full node's page checks each with /v1/utxo |
| 32 | outage test: seven pages open with live data before the node is stopped | PASS |  |
| 33 | the node was stopped cleanly (`stop` on standard input, exit status 0) and its API port is closed | PASS | 3.9 s |
| 34 | node stopped: home page network card and header | PASS | after 15 s: "Network data unavailable" shown: True; header pill "Data unavailable"; no zero or old figure shown |
| 35 | node stopped: org home page network card | PASS | after 18 s: "Network data unavailable" shown: True; header pill "Data unavailable"; no zero or old figure shown |
| 36 | node stopped: explorer home | PASS | after 21 s: "Network data unavailable" shown: True; header pill "Data unavailable"; no zero or old figure shown |
| 37 | node stopped: explorer block page | PASS | after 22 s: "Network data unavailable" shown: True; header pill "Pre-launch"; no zero or old figure shown |
| 38 | node stopped: network health and DNA Map | PASS | after 24 s: "Network data unavailable" shown: True; header pill "Data unavailable"; no zero or old figure shown |
| 39 | node stopped: mining calculator live inputs | PASS | after 27 s: "Network data unavailable" shown: True; header pill "Data unavailable"; no zero or old figure shown |
| 40 | node stopped: market page | PASS | after 29 s: "Network data unavailable" shown: True; header pill "Data unavailable"; no zero or old figure shown |
| 41 | node stopped: Q-ID lookup | PASS | "Network data unavailable", the DNA did not answer |
| 42 | the node was started again and answers | PASS | 1.5 s |
| 43 | node back: home page network card and header recovers without a reload | PASS | 13 s after the restart |
| 44 | node back: org home page network card recovers without a reload | PASS | 16 s after the restart |
| 45 | node back: explorer home recovers without a reload | PASS | 19 s after the restart |
| 46 | node back: explorer block page recovers without a reload | PASS | 20 s after the restart |
| 47 | node back: network health and DNA Map recovers without a reload | PASS | 21 s after the restart |
| 48 | node back: mining calculator live inputs recovers without a reload | PASS | 24 s after the restart |
| 49 | node back: market page recovers without a reload | PASS | 27 s after the restart |
| 50 | node back: Q-ID lookup answers again | PASS |  |
<!--/FEATURES-->

Screenshots: <!--SHOTS-->280 captures in the last complete run (every view at 360, 768, 1280 and 1920 px, light and dark), 0 with horizontal overflow, a loader that stayed, a script error or a Content-Security-Policy violation; and 64 more of the documentation pages alone in an earlier pass, 0 with a problem<!--/SHOTS-->. In that run the two home pages were written to the same file name, so
the image folder `website/dev/shots/live/home/` holds the qubiqoin.org home page only; both
were captured and audited, and `live.py` now names them apart. A selection with real devnet
data is in `docs/images/explorer-*.png`; each shows the band "The figures on this page
come from a development network (devnet): test coins without value, not
mainnet", the header pill "Devnet" and the tag "Devnet data".

## 3. What was wrong on the site side, and what was changed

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

## 4. What the node lacks or does differently (nothing was changed in the node)

Listed for the engineers of the node. The site degrades honestly for each.

1. **`GET /v1/block/{id}` and `GET /v1/header/{id}`: `nonce` is a JSON number.**
   It is a `u64`; for most blocks it is above 2^53 (devnet block 3:
   17770428986791297048, which JavaScript reads as ...297000). Needed: a
   decimal string, as `difficulty` and `work` already are. Why: any JSON
   reader with double-precision numbers shows a wrong nonce. Meanwhile the
   explorer parses the raw header.
2. **`GET /v1/info` and `GET /v1/health`: `block_time_avg` counts the wait
   between the genesis timestamp and block 1** for the first 90 blocks
   (observed: 1,845 s at height 28, 646 s at height 82). `GET /v1/stats`
   already leaves that interval out. Because of it `/v1/health` reported
   "blocks arrive every 1845 s on average, above 120 s" from block 20 on.
   Needed: the same exclusion. Why: on the day mainnet starts, the home page,
   the explorer and the health status would show a block time of many
   minutes and a `degraded` status for the first hour and a half.
3. **`GET /v1/address/{address}/txs`: no time.** An entry has `height` and
   `confirmations` only. Needed: the block's timestamp (`time`). Why: an
   address history without dates; the explorer shows the block and the
   confirmations instead.
4. **`GET /v1/tx/{txid}`: `spent_by` is `null` for a spent output on a node
   without the archive index**, exactly as for an unspent one. Needed: a
   field that says whether the output is spent (`spent: true|false`), in
   every mode. Meanwhile the explorer asks `/v1/utxo` per output.
5. **`GET /v1/netmap`: `country`, `lat` and `lon` are always `null`** (by
   design: the node has no geolocation data and does not look addresses up).
   If qubiqoin.com is to show DNA on a map, the observer node needs a source
   of rounded positions for its own peers. Until then the DNA Map is a table
   and a ring around an empty globe, and the pages say so.
6. **`GET /v1/peers`: `latency_ms` is always `null`** (by design), and
   `connected_for` is rounded to the hour. `docs/spec/api.md` still lists
   latency as a field with a value.
7. **`/v1/btc-price` does not exist** (404) and is not in `docs/spec/api.md`.
   The price card uses it only for a line in USD under a BTC/QBQ reference
   price; without it the card says "USD conversion unavailable". Needed: a
   decision whether the node, the proxy or nobody serves a BTC/USD rate.
   `/v1/swap/*` answers 501 as documented; the price card and the market
   page say "the swap board is not running yet".
8. **`GET /v1/health`: `seeds[].seed` is the configured seed text.** With DNS
   seeds that is a host name. If an operator configures a seed by IP
   address, a public route would print an address. The site prints a seed
   only when it is a host name. Needed: the node should not echo numeric
   seeds.
9. **`docs/spec/api.md` does not describe the answers the site depends on**:
   the names of the arrays (`blocks`, `entries`, `utxos`, `txs`, `peers`,
   `listings`, `sales`, `names`, `history`, `points`), the block summary of
   `/v1/blocks` (`time`, not `timestamp`; `next` as a number), the mempool
   entry, the health statuses and threshold names, the extras of `/v1/netmap`
   (`at`, `every_secs`, `nodes_total`, `capabilities`), `/v1/shares`,
   `/v1/miner` (`window`), `miner_address`, the input field `reward`.
   Section 1 says that lists carry `next` as an opaque cursor; `/v1/blocks`
   carries a number.
10. **No `Cache-Control`** on any answer except `/v1/netmap`
    (`public, max-age=30`). Not a defect; see the proxy notes.

Observed on the way, outside the API:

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
the node's behaviour on the devnet; the configuration is not written here.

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

- Nothing to add. The node itself answers every `GET` with
  `Access-Control-Allow-Origin: *` and `Vary: origin,
  access-control-request-method, access-control-request-headers`, and an
  `OPTIONS` preflight with `Access-Control-Allow-Methods: GET`. The proxy
  must pass these through and must not add a second
  `Access-Control-Allow-Origin`.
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

- The node sends `Cache-Control: public, max-age=30` on `/v1/netmap` and no
  cache header on anything else. The pages ask with `cache: "no-store"` and
  poll: `/v1/info` every 30 s on every page, the explorer's first view every
  30 s, the network page and the calculator every 60 s.
- A short shared cache at the proxy takes most of that load: about 2 to 5 s
  for `info`, `blocks`, `mempool`, `shares`, `health`, `stats`, `supply`; 30
  to 60 s for `netmap` (the node rebuilds it once a minute), `richlist` and
  `distribution` (they read every balance). `block/*`, `tx/*` and `headers`
  carry `confirmations` or can change in a reorganization: seconds, not
  hours.
- The cache key must include the query string (`limit`, `before`, `cursor`,
  `range`, `from`, `count`, `owner`). Do not cache 4xx and 5xx answers for
  more than a second: the pages treat 404, 429, 501 and 5xx as different
  states and try again on their own schedule.
- Cloudflare gave the sites' scripts four hours on its own (audit QBQ-S-24).
  The API host must not inherit a rule like that.

**Rate limits**

- With `X-Real-IP` present the node applies its own budgets per client
  address (IPv6 by /64) and per network (IPv4 /24, IPv6 /48, eight clients'
  worth): 3,000 cheap reads a minute (burst 600); 600 a minute (burst 120)
  for reads that scan (`blocks`, `block/*`, `address/*`, `richlist`,
  `distribution`, `names`, `stats`, `health`, `miner`, `mempool`, `headers`);
  30 submitted transactions, 300 JSON-RPC calls, 120 templates and 240 work
  submissions a minute; 16 requests in flight per client and 512 in all; 4
  WebSocket subscriptions per client and 256 in all. Over budget it answers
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

`website/dev/record.py` wrote, from the binaries above and this devnet:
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

- Any browser but Microsoft Edge 158 (headless, software rendering for
  WebGL). No Firefox, no Safari, no phone.
- Mainnet and testnet. Mainnet is not launched; the node refuses it.
- A long chain: this one had 192 blocks. `/v1/stats` therefore
  returned one point per block; grouped points, more than 100 rich-list
  entries, `next` cursors of address lists and a mempool of more than a few
  transactions were not produced by the real node.
- The DNA Map with more than 5 observed DNA, and with DNA that
  carry a position (the node never sends one).
- Statuses other than `warning` from `/v1/health`: a network with one miner
  is always `warning`. `ok` and `degraded` are covered by the fixture only.
- HTTP 429 and 408 from the node (local requests are not limited).
- The public path: no `api.qubiqoin.com`, no reverse proxy, no TLS, no
  Cloudflare, no real latency. The proxy section above is requirements, not
  a tested configuration.
- A reorganization while the explorer is open, and a node that is syncing
  (`synced: false`): the "Stale" states are covered by the fixture only.
- The swap board and a price: the node has no swap board, so the price card
  and the market page were seen only in their "no board" state against the
  real node.
- Name market listings and name sales with entries (both lists were empty).
- The wallet daemon behind anything but loopback; reorganizations through
  the daemon (they are in `docs/evidence/exchange-simulation.md`).

## 8. Stopping

<!--STOP-->
`python website\dev\livenet.py ctl stop` wrote the line `stop` to every process it had started. Every stop of the second session, in order (the first session's processes were killed by the fault described above):

| Process | Stopped at (local time) | Exit status |
|---|---|---:|
| miner | 20:39:19 | 0 |
| miner | 20:50:02 | 0 |
| node0 | 21:06:01 | 0 |
| node0 | 21:19:38 | 0 |
| node0 | 21:42:39 | 0 |
| miner | 21:57:35 | 0 |
| node1 | 21:57:35 | 0 |
| node0 | 21:57:35 | 0 |

Every exit status is 0. After it, no port from 42700 to 42719 accepts a connection (each was tried). The local site servers and the browser belong to `live.py` and end with it. The wallet daemon and the third node of the recordings were stopped by `record.py` with the same line (exit status 0, recorded in `website/data/recorded/walletd-stop.txt` and `node-stop.txt`).
<!--/STOP-->
