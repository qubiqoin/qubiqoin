# QUBIQOIN node and wallet API, version 1

Status: **DRAFT until launch.** This is the contract between the node
(`qubiqoind`), the wallet daemon (`qubiqoin-walletd`), the miner, the desktop
wallet, the explorer and the websites. It is not consensus. Sections 1 to 3
and 7 to 8 describe what `qubiqoind` answers and are checked against a
running node by the tests `api::the_api_contract` and `public::*` of
`apps/qubiqoind`; real requests and answers are in
`docs/integration/rpc-examples.md`, which that test writes.

## 1. Conventions

### 1.1 The number rule

**A JSON number in an answer of the node is either an integer that cannot
exceed 2^53 - 1 by construction, or an estimate. An integer that can exceed
2^53 - 1 is a decimal string.** A reader that keeps numbers as
double-precision floats (JavaScript, and many JSON libraries) therefore never
loses a digit. The rule holds for REST, JSON-RPC and the WebSocket events.

Decimal strings (digits only, no sign, no leading `+`, no exponent):

| Field | Where | Range |
|---|---|---|
| `nonce` | `/v1/header`, `/v1/block`, the headers inside `/v1/flyclient`; JSON-RPC `getblock`, `getblockheader` | 64 bits |
| `difficulty` | `/v1/info`, `/v1/header`, `/v1/block`, `/v1/blocks`, `/v1/stats`, `/v1/mining/template`, the headers inside `/v1/flyclient`; the `info` event; JSON-RPC `getblockchaininfo`, `getblock`, `getblockheader`, `getmininginfo` | 128 bits |
| `work` | `/v1/header`, `/v1/block` | 128 bits |
| `share_difficulty` | `/v1/shares`, `/v1/mining/template`; JSON-RPC `getmininginfo` (`sharedifficulty`) | 128 bits |

JSON-RPC `chainwork` is 64 hexadecimal digits, as in Bitcoin Core.

Numbers, and why each kind is safe:

- **Amounts in qubit** (REST and events): the maximum supply is
  2,100,000,000,000,000 qubit, below 2^53 (9,007,199,254,740,992). Every
  amount, fee, balance and total is at most the supply.
- **Heights, counts, sizes, indexes, confirmations, parts per million,
  ports**: bounded by the chain's age and by the size limits of consensus.
- **Times** (Unix seconds): a block's timestamp is at most two hours ahead
  of a validating node's clock.
- **`job_id`**: 52 bits.
- **Estimates** are floating-point numbers and say so below: `hashrate`,
  `block_time_avg`, `block_time`. No amount is ever a float.

In **requests**, a 64-bit value (`nonce` and `job_id` of
`POST /v1/mining/submit`) may be sent as a decimal string or as a number.

JSON-RPC amounts are not covered by the rule above: see the next list.

### 1.2 Everything else

- JSON over HTTP. UTF-8.
- **REST amounts are integers in qubit** (1 QBQ = 100,000,000 qubit).
- **JSON-RPC amounts follow Bitcoin Core**: decimal QBQ with exactly 8
  fractional digits, written from integers. Parse them as decimals, never as
  binary floats.
- Hashes, ids, commitments and raw bytes are lowercase hex. Addresses are
  Bech32m strings. An outpoint is `txid:index`.
- `T?` below means `T` or `null`. A documented field is always present;
  it is `null`, never absent, when it has no value.
- Text that originated from a peer or a transaction (names, DATA payloads,
  user agents) is data, never markup; clients must escape it.
- No answer contains an IP address, a port or a host name of a peer, or
  anything such a thing can be computed from. The node never echoes its
  configuration (seeds, peers, proxies).

**Errors.** HTTP status plus
`{"error": {"code": "...", "message": "..."}}`; some codes add members to
the `error` object, listed with them. `message` is for people and may change;
`code` is the contract.

| Status | `code` | Meaning |
|---:|---|---|
| 400 | `bad_request` | a path, query or body that does not parse |
| 400 | a rule name | `POST /v1/tx`: the rule that refused the transaction (`decode`, `already_confirmed`, `already_known`, `missing_inputs`, `fee_too_low`, `dust`, `invalid_signature`, `mempool_full`, ...; `mempool-policy.md`) |
| 400 | `refused` | `POST /v1/names/market`: the listing does not match the chain |
| 403 | `forbidden` | a page of another website, or a foreign `Host`, on a direct connection (section 7.4) |
| 403 | `disabled_in_public_mode` | the route is turned off on this node (section 7.3) |
| 404 | `not_found` | no such block, transaction, output, job or route |
| 405 | `method_not_allowed` | |
| 408 | `timeout` | the request took more than 30 seconds |
| 409 | `chain_changed` | the block at a height is not the expected one (section 1.4); adds `height` (integer) and `hash` (the hash there now, or `null`) |
| 409 | `already_known` | `POST /v1/names/market`: known already |
| 413 | `payload_too_large` | |
| 429 | `rate_limited` | a budget is spent (section 7.1); `Retry-After: 10` |
| 500 | `internal` | the details are in the node's log, never in the answer |
| 501 | `not_available_in_this_mode` | the node does not keep what the route needs (below) |
| 503 | `busy` | too much work at once; try again |

### 1.3 Modes

`GET /v1/info` says what the node keeps: `mode` is `full`, `archive` or
`pruned`.

- `full`: every block; no address, name-history or spender index.
- `archive`: `full` plus those indexes. Routes marked **[archive]** need it
  and answer `501 not_available_in_this_mode` elsewhere.
- `pruned`: validates everything, keeps the last `prune_keep` block bodies;
  a route that needs an older body answers `501`.

`spender_index` (in `/v1/info` and in every `/v1/tx` answer) says whether
the node knows **which** transaction spent an output. Whether an output
**is** spent is known in every mode (`spent`, section 2.1).

### 1.4 Answers addressed by height

The block at a height changes in a reorganization. Every answer for a
height therefore carries the hash of the block it is for, and every such
route accepts an expected hash and fails with `409 chain_changed` (never
with another block's data) when the main chain has another block there.

| Route | The hash in the answer | The expectation |
|---|---|---|
| `/v1/block/{height}`, `/v1/header/{height}`, `/v1/filter/{height}` | `hash` | `?expect_hash=` |
| `/v1/rawblock/{height}` | header `X-Block-Hash` (also the `ETag`) | `?expect_hash=` |
| `/v1/headers?from=`, `/v1/filters?from=` | `first_hash` (headers), `hash` of each filter | `expect_hash=` for the block at `from`; `expect_prev=` for the block at `from - 1` (the last block the caller already holds) |
| `/v1/mmrproof?height=&tip=` | `block`, `tip_hash` | `expect_hash=` (at `height`), `expect_tip_hash=` (at `tip`) |
| `/v1/flyclient` | `tip_hash` | none: the proof is checked against its own tip |
| `/v1/blocks` | `hash` of each entry | none |
| `/v1/address/{a}/txs` | `block` of each entry | none |

With a hash in the path the answer is for that block or `404`; `expect_hash`
that differs from the path is `400`.

### 1.5 Lists

`limit` (default 50, maximum 200) and `cursor`; the answer carries `next`:
a string to pass as `cursor` for the next page, or `null` at the end. A
cursor is opaque. `/v1/blocks` is paged by height instead (`before`).
Every list is bounded; the bound is given with the route.

### 1.6 Binds

Node API `127.0.0.1:40334` (testnet 41334, devnet 42334), wallet daemon
`127.0.0.1:40335` (41335, 42335). The node API may be published behind a
reverse proxy (section 7). The wallet daemon is never published.

## 2. Node REST API

### 2.1 Chain

**`GET /v1/info`**

| Field | Type | |
|---|---|---|
| `network` | string | `mainnet`, `testnet`, `devnet` |
| `chain_id`, `version` | string | `version` is `qubiqoind/x.y.z` |
| `capabilities` | string[] | of `full`, `archive`, `pruned`, `relay`, `mining` |
| `mode` | string | section 1.3 |
| `prune_keep` | integer? | blocks a pruned node keeps |
| `spender_index` | bool | section 1.3 |
| `public_api` | bool | section 7.3 |
| `height` | integer | |
| `tip`, `genesis` | hash | |
| `median_time` | integer | median time past of the tip, Unix seconds |
| `difficulty` | decimal string | of the tip |
| `hashrate` | float | estimate, hashes per second, from the credited shares of the last 60 blocks |
| `block_time_avg` | float? | seconds; see below |
| `block_time_window` | integer | the intervals `block_time_avg` is over |
| `peers` | integer | |
| `mempool` | `{count, bytes}` | integers |
| `pool`, `issued`, `subsidy` | integer | qubit; `subsidy` is the next block's |
| `qid_open_height` | integer | |
| `synced` | bool | |
| `best_peer_height` | integer | a claim of a peer |

`block_time_avg` is the average time between consecutive blocks over the
last `block_time_window` intervals, at most 90. **The interval from the
genesis block to block 1 is never counted**: the genesis timestamp is fixed
when the network is defined, so that interval is the wait before the first
miner started. A chain of height `h` has `h - 1` intervals; below height 2
`block_time_avg` is `null` and `block_time_window` is 0.

**`GET /v1/supply`**: integers. `height`, `issued`, `pool`,
`unpaid_credits`, `utxo_total`, `immature_rewards` (part of `utxo_total`),
`max_supply`, `subsidy`, `next_halving_height`. Invariant:
`issued == pool + unpaid_credits + utxo_total`.

**`GET /v1/header/{height|hash}`**: `version`, `height`, `timestamp`
(integers); `prev`, `mmr_root`, `tx_root`, `witness_root`, `share_root`,
`filter_hash`, `payout_digest`, `miner` (hashes; `miner` is a policy
commitment); `difficulty`, `nonce`, `work` (decimal strings); `hash`. By
hash it also answers for a known header that is not on the main chain.

**`GET /v1/headers?from=&count=`**: `{from, count, first_hash, headers}`;
`headers` are raw 300-byte headers in hex, consecutive from height `from`
(default 0), at most `count` (default and maximum 2,000). `first_hash` is
the hash of the first one (`null` when there is none).

**`GET /v1/block/{height|hash}`**: the header fields, and:

| Field | Type | |
|---|---|---|
| `size` | integer | bytes |
| `confirmations` | integer | 0 when not on the main chain |
| `in_main_chain` | bool | `false` for a block of an abandoned (or not yet adopted) branch, which is served by hash only |
| `miner_address` | address | of `miner` |
| `shares`, `share_miners` | integer | shares in the block; distinct payout commitments among them |
| `txs` | array | `{txid, fee: integer?, size, inputs, outputs}` (the last three are counts); at most what a 4 MiB block holds |
| `payouts` | array | `{index, address, value, outpoint}`: the reward outputs this block created by consensus. Empty when `in_main_chain` is `false`: payouts are known only for blocks of the main chain |
| `fees`, `pool_after` | integer? | `null` for a block that was never on the main chain |
| `subsidy` | integer | |

**`GET /v1/rawblock/{height|hash}`**: `application/octet-stream`, the
serialized block; `X-Block-Hash` names it.

**`GET /v1/blocks?before=&limit=`**: `{blocks, next}`. Newest first, from
height `before - 1` (default: the tip). An entry: `height`, `hash`, `time`,
`difficulty` (decimal string), `miner` (the address the header pays),
`txs`, `shares`, `size`, `fees` (integers, `null` when unknown), `subsidy`.
`next` is the height to pass as `before`, or `null` after the genesis block.

**`GET /v1/tx/{txid}`**: a transaction in the mempool or in a block of the
main chain. (One that is only in a block of an abandoned branch is `404`
until it is back in the mempool.)

| Field | Type | |
|---|---|---|
| `txid`, `wtxid` | hash | |
| `size` | integer | bytes |
| `fee` | integer? | |
| `status` | string | `mempool` or `confirmed` |
| `in_main_chain` | bool | `true` exactly when `confirmed` |
| `height`, `block`, `time` | integer?, hash?, integer? | of the block that holds it; `time` is that block's timestamp |
| `confirmations` | integer | 0 in the mempool |
| `spender_index` | bool | section 1.3 |
| `inputs` | array | `{txid, index, value: integer?, address?, kind: string?, reward: bool?, branch, signers}`; `reward: true` for an input that spends a consensus-created reward output, whose `txid` is then a payout id, not a transaction |
| `outputs` | array | the output object below, plus `spent` and `spent_by` |

The **output object** (also the body of `/v1/utxo` and the entries of
`/v1/address/{a}/utxos`): `index` (integer), `kind` (`pay`, `data`,
`name_commit`, `name`), `value` (integer), `address` (address?: `null` for
`data`), `name` (string?), `op` (`register`, `update`, `renew`; `null`
unless `name`), `target` (address?), `salt` (hash?: the salt a `name`
output reveals when it registers), `commit_hash` (hash?: of a `name_commit`
output), `data` (hex?: the payload of a `data` output).

`spent` (bool): the output was spent by a **confirmed** transaction. Known
in every mode. `spent_by` (hash?): the transaction that spends it: a
pending one from this node's mempool (then `spent` is still `false`), or
the confirmed one when `spender_index` is `true`. So:

| `spent` | `spent_by` | Meaning |
|---|---|---|
| `false` | `null` | unspent |
| `false` | a txid | unspent on the chain; a transaction in the mempool spends it |
| `true` | a txid | spent by that confirmed transaction |
| `true` | `null` | spent; this node does not index the spender (`spender_index: false`) |

**`GET /v1/rawtx/{txid}`**: `{txid, hex}`.

**`GET /v1/txproof/{txid}`**: a confirmed transaction with the proof that
it is in its block; `404` for anything else.

| Field | Type | |
|---|---|---|
| `txid`, `block` | hash | |
| `height`, `index`, `confirmations` | integer | `index`: position in the block |
| `tx` | hex | the serialized transaction |
| `proof` | `{leaf_count, index, siblings: hash[]}` | the path of the `txid` under the header's `tx_root` |
| `witness` | the same shape | the path of the `wtxid` under `witness_root`, at the same index |
| `tx_root`, `witness_root` | hash | as the node's header has them: a convenience, not evidence |

This is `qubiqoin_light::TxProof`; the light client verifies it with
`verify_tx_inclusion` against a header it has verified itself. The tree is
the one of `consensus-v1.md` section 8.5: at a level with an odd number of
nodes the last one moves up unpaired and has no sibling entry.

**`POST /v1/tx`**: body `{"hex": "..."}` (at most 2,052 KiB); answer
`{txid}`.

The public proxy at `api.qubiqoin.com` accepts a narrower request from
the Chrome wallet. It requires the exact path `/v1/tx` without a query, a
Chrome extension origin, `Content-Type: application/json`, the header
`X-QBQ-Wallet: chrome-v1` and a body of at most 600 KiB. The extension
sends a locally signed transaction. The resulting transaction ID indicates
relay acceptance. Use `GET /v1/tx/{txid}` to check confirmation before
considering another payment. Service integrations should submit directly
to their own node.

**`GET /v1/utxo/{txid}/{index}`**: the unspent output: the output object,
plus `txid`, `height` (of the block that created it), `confirmations`,
`reward` (bool: a consensus-created reward output), `spendable_height`.
`404` when the output does not exist or is spent.

**`GET /v1/mempool`**: `{count, bytes, txs}`; `txs` by fee rate, at most
500: `{txid, fee, size, fee_per_kb, added (Unix seconds), depth
(unconfirmed ancestors)}`.

**`GET /v1/fee`** returns rates in integer qubits per 1,000 signed bytes.
The top-level `min_relay` (normally 1,000) and `estimates` (`next`, `six`,
`day` for 1, 6 and 1,440 blocks) retain legacy pricing. `dust_threshold`
is the minimum PAY output in qubits (normally 37,156). Estimates come
from this node's current queue. They cannot guarantee inclusion.

An adaptive 1.2.9 node adds the following object. This example shows an
empty queue with default limits.

```json
{
  "min_relay": 1000,
  "estimates": {"next": 1000, "six": 1000, "day": 1000},
  "dust_threshold": 37156,
  "adaptive": {
    "version": 1,
    "tier": "economy",
    "min_relay": 1,
    "estimates": {"next": 1, "six": 1, "day": 1},
    "economy": 1,
    "standard": 10,
    "legacy": 1000,
    "incremental": 1000,
    "used_bytes": 0,
    "economy_limit_bytes": 2058598,
    "standard_limit_bytes": 4117196,
    "frame_bytes": 4
  }
}
```

- An absent `adaptive` object indicates legacy pricing. Reject malformed
  or inconsistent capabilities and get a fresh quote. Never use a failed
  lookup to raise a fee the sender already authorized.
- `adaptive.tier` is `economy`, `standard` or `legacy`. Its `min_relay` and
  estimates refer to a 37,203-byte single-owner PAY transaction. Apply the
  [eligibility and size rules](mempool-policy.md) to the actual payment.
  Name operations and nonstandard inputs still need legacy fees.
- For a transaction of `S` signed bytes, projected use is `used_bytes + S + 4`.
  Compare against `economy_limit_bytes`, then `standard_limit_bytes`.
  Equality fits. Use the legacy rate beyond both. The fee floor is
  `ceil(S × rate / 1,000)` qubits. `incremental` gives the separate
  replacement increment rate.
- `used_bytes` counts every queued transaction including its length prefix.
  At the same instant it equals `bytes + 4 × count` from `GET /v1/mempool`,
  even when the list is truncated. Separate reads can race. An accepted
  entry can pay below the current admission floor.
- Refresh before signing and submitting. A `fee_too_low` rejection may
  indicate that the queue changed. Get a new authorization before
  increasing the fee.

**`GET /v1/filter/{height|hash}`**: `{height, hash, filter (hex),
filter_hash}`. **`GET /v1/filters?from=&count=`**: `{from, count,
filters}`, at most 500.

**`GET /v1/mmrproof?height=&tip=`**: `{height, tip, root, leaf (hex),
block, tip_hash, proof}`: the block at `height` is in the MMR the header at
`tip` commits to (`tip` defaults to the node's tip; `height < tip`).

**`GET /v1/flyclient?heights=h1,h2,...`**: `{tip, tip_hash, recent,
samples}`. `heights` is a comma-separated list of at most 200 heights the
caller chose (it may be empty); a height at or above the tip is skipped.
`tip` and the entries of `recent` (the up to 100 headers before the tip)
are header objects without `hash` and `work`; a sample is `{header, proof}`.

### 2.2 Addresses **[archive]**

**`GET /v1/address/{address}`**: `address`, `commitment` (hash), `balance`
`{confirmed, immature, unconfirmed}` (`unconfirmed` is the net of pending
transactions and can be negative), `utxo_count`, `tx_count`,
`first_seen_height` (integer?), `mining` (`{unpaid, since,
next_payout_height}` or `null`), `names` (count).

**`GET /v1/address/{address}/utxos`**: `{utxos, next}`; entries as
`/v1/utxo`.

**`GET /v1/address/{address}/txs`**: `{txs, next}`, newest first. An entry:
`height`, `block` (hash), `time` (that block's timestamp), `txid`,
`received`, `sent`, `kind` (`tx`, or `reward` for a mining payout, whose
`txid` is a payout id and not a transaction), `confirmations`.

**`GET /v1/validate/{address}`** (every mode): `{valid, network?,
commitment?}`, and `reason` when not valid.

**`GET /v1/richlist`**: `{entries, next}`; `{rank, address, balance,
share_ppm}`. Addresses, not people.

**`GET /v1/distribution`**: `{height, bands, pool, unpaid_credits,
immature_rewards}`; a band is `{min, max, addresses, total}`. Rebuilt at
most every 30 seconds.

### 2.3 Q-ID names

**`GET /v1/name/{name}`** (every mode; `alice` or `alice.q`):

| Field | Type | |
|---|---|---|
| `name` | string | without `.q` |
| `state` | string | below |
| `registrable` | bool | a REGISTER would be accepted in the next block, as far as the name's state goes |
| `owner`, `target` | address? | |
| `outpoint` | outpoint? | the output that holds the record |
| `registered` | integer? | height of the registration |
| `updated_height` | integer? | height of the block that holds `outpoint`: where the record was last written (registration, update or renewal) |
| `expiry` | integer? | last height at which the record is active |
| `grace_end` | integer? | last height at which only its owner can renew it |
| `fee_to_register` | integer | qubit |

| `state` | Record fields | Meaning |
|---|---|---|
| `opening_soon` | `null` | names cannot be registered yet |
| `available` | `null` | never registered |
| `active` | set | |
| `grace` | set | expired; only the owner can renew it until `grace_end` |
| `expired` | set (the last record) | the grace period is over; anyone can register the name |

**`GET /v1/name/{name}/history`** **[archive]**: `{name, history, next}`,
newest first: `{height, txid, op, owner, target}`.

**`GET /v1/names?owner=`** **[archive]**: `{names, next}`: live names
(`state` is `active` or `grace`) with `name`, `owner`, `target`,
`outpoint`, `registered`, `expiry`.

**`GET /v1/names/market?name=`**: `{listings}`, at most 1,000: `{id, name,
kind (ask, bid), price, expires, psqt (hex), outpoint?, verified}`.
`verified` is `false`: the signatures are not validated by the node yet.
**`POST /v1/names/market`**: body `{name, kind, price, expires, payload,
outpoint?}`; answer `{id, accepted}`.

**`GET /v1/names/sales`** **[archive]**: `{sales, next}`: `{name, height,
txid, price}`.

### 2.4 Mining

Turned off in public mode (section 7.3).

**`POST /v1/mining/template`**: body `{address}`. Answer:

| Field | Type | |
|---|---|---|
| `job_id` | integer | |
| `header` | hex | the whole header, nonce zero |
| `height`, `epoch`, `txs` | integer | `txs`: transactions in the template |
| `difficulty`, `share_difficulty` | decimal string | |
| `seed`, `prev` | hash | `prev`: the tip the template builds on |
| `age_ms` | integer | how long ago the template was built |
| `max_age_ms` | integer | 10,000 |

A template for the same tip and address is handed out again for up to
`max_age_ms` although the mempool or the share pool changed: every template
is a full block, and a polling miner must not make the node build one per
poll. A transaction can therefore wait up to ten seconds before a miner's
work includes it. **A new tip ends every template at once.**

**`POST /v1/mining/submit`**: body `{job_id, nonce}` (section 1.1). Answer
`{accepted: true, kind (share, block), hash, height}` or `{accepted: false,
reason}`.

**`GET /v1/miner/{address}`** (not turned off): `address`, `unpaid`,
`since?`, `next_payout_height?`, `recent_shares`, `recent_blocks`,
`estimated_share_ppm`, `window` (blocks).

**`GET /v1/shares`**: `pending`, `accepted_since_start`, `share_difficulty`
(decimal string), `share_window`, `recent` (at most 20: `{hash, height,
miner (address)}`), `miners_last_blocks`, `window`.

### 2.5 Network

**`GET /v1/peers`**: `{count, inbound, outbound, peers}`. A peer: `id` (8
hex digits of a keyed hash; the key is random per process), `direction`,
`height`, `user_agent`, `capabilities`, `connected_for` (seconds, from a
connection time rounded to the hour), `latency_ms` (integer?: the round
trip of this node's last ping, rounded **up to a multiple of 10 ms**;
`null` before the first pong). In public mode `peers` is empty.

**`GET /v1/netmap`**: what this node observes; at most 1,000 nodes; one
snapshot a minute.

| Field | Type | |
|---|---|---|
| `at` | integer | Unix seconds, rounded to the hour |
| `every_secs`, `nodes_total` | integer | |
| `network`, `observer` | string | `observer` is a note for readers |
| `geography` | string | `none` or `country` (section 8) |
| `geography_attribution` | string? | the credit the source of the country data asks for |
| `nodes` | array | `{id, kind, capabilities, version?, country, lat, lon, state, last_seen}`; `country`, `lat` and `lon` are always `null` |
| `countries` | array | `{country, lat: integer?, lon: integer?, nodes}`, most nodes first; empty when `geography` is `none` |
| `peer_countries` | array | the same shape, counting only this node's own current connections (from 1.0.2): where the blocks and transactions it receives come in from; empty when `geography` is `none` and in public mode (section 7.3) |

`id` is a hash of the node identifier, the same for every observer. `kind`:
`full`, `archive`, `relay`, `light`, `unknown`. `state`: `connected`,
`stale`, `offline`. `last_seen` is rounded to the hour.

**Geography is never per node.** The `country`, `lat` and `lon` of a node
entry are `null` on every node (they are kept so that the entry's shape
does not change). Only a node started with `--geo-db` fills `countries`:
how many of all observed nodes (`nodes_total`, not only the first 1,000)
are in each country. `country` is an ISO 3166-1 alpha-2 code; `lat` and
`lon` are **the centre of that country in whole degrees**, never a
position of a node; both are `null` for a code without a known centre.
Nodes whose country is not known are not counted. No count is tied to an
entry of `nodes`. `peer_countries` follows the same rules for the node's
current connections only; the desktop wallet draws its DNA Map lines to
those countries.

**`GET /v1/stats?range=1h|24h|7d|30d|all`**: `{range, points}`, at most 240
points; a point covers one or more blocks: `height`, `time`, `difficulty`
(decimal string, the average), `hashrate`, `block_time` (floats), `issued`,
`pool`, `miners` (integers), `shares`, `txs`, `fees` (sums over the
point's blocks).

**`GET /v1/health`**: `height`, `hashrate` (float),
`hashrate_change_24h_ppm` (integer?), `block_time_avg` (float?),
`block_time_window`, `top1_share_ppm`, `top3_share_ppm`, `reorgs_24h`
`{count, max_depth}`, `nodes_observed`, `versions` (a map of version to
count), `peers`, `seeds`, `status`, `reasons` (string[]), `thresholds`.

- `seeds` is `{configured, state, resolutions, answers}`: counts and a
  state (`none`, `not_asked`, `resolving`, `answering`, `not_answering`).
  Never a name or an address.
- `status` is `ok`, `degraded` or `warning`; `reasons` says why, one
  sentence per indicator that is off, with its figures. There is no score.
- `thresholds` are the published numbers the status was derived from:
  `block_time_min`, `block_time_max` (seconds), `block_time_window_blocks`,
  `block_time_min_intervals`, `top1_share_warning_ppm`,
  `top1_share_degraded_ppm`, `top3_share_degraded_ppm`,
  `concentration_window_blocks`, `concentration_min_blocks`,
  `reorg_warning_depth`, `reorg_degraded_depth`,
  `hashrate_change_24h_degraded_ppm`, `hashrate_window_blocks`, `peers_min`.
- The block time is judged only when `block_time_window` is at least
  `block_time_min_intervals` (20), and never includes the wait before
  block 1 (section 2.1). The concentration of work is judged from
  `concentration_min_blocks` (20) blocks on.

**`GET /v1/ws`**: a WebSocket. The first message is the `/v1/info` object
with `type: "info"`. Then events, one JSON object each:

| `type` | Fields |
|---|---|
| `block` | `height`, `hash`, `txs` (count), `reorg_depth`, `time` |
| `tx` | `txid`, `size`, `fee` |
| `share` | `hash`, `height`, `miner` (commitment, hex) |
| `reorg` | `depth`, `height`, `tip` |
| `peers` | `count` |

A subscriber only receives; anything it sends is ignored.

**`GET /v1/node/self`**: only for software on the node's own computer
(`404` through a proxy; turned off in public mode): `listening`,
`listen_port`, `state`, `partition_suspected_since`, `outbound`, `inbound`,
`advertised_endpoints` (a count), `portmap`, `peer_book` `{tried, new,
fixed, saves}`, `dht_nodes`, `local_bans`, `mode`, `prune_keep`,
`user_agent`, `uptime`.

**`GET /v1/reach`**: exists only with `--reach`; documented with the
wallet.

### 2.6 Swap board

`/v1/swap/*` answers `501`: the board is specified with the swap module and
is not part of the node yet. **The node serves no price of any kind**: no
fiat rate, no BTC rate, and no route for either. A node that
fetched a price from somewhere would be an oracle, and a website that read
it from the node would depend on the node for something the chain does not
contain.

## 3. Node JSON-RPC (`POST /rpc`)

JSON-RPC 2.0, and Bitcoin Core's legacy form for requests without
`"jsonrpc"`. Positional parameters only. At most 20 requests in a batch.
Method names, parameter order and result field names follow Bitcoin Core
wherever the meaning is the same.

| Method | Notes |
|---|---|
| `getblockchaininfo` | `chain`, `blocks`, `headers`, `bestblockhash`, `difficulty` (decimal string), `time`, `mediantime`, `verificationprogress`, `initialblockdownload`, `chainwork`, `pruned` |
| `getblockcount`, `getbestblockhash`, `getblockhash height` | |
| `getblock hash [verbosity 0\|1\|2]` | 0: hex; 1: with txids; 2: with decoded transactions. `nonce` and `difficulty` are decimal strings. `confirmations` is -1 for a block that is not on the main chain. `payouts`: the reward outputs the block created (`txid`, `vout`, `address`, `value`) |
| `getblockheader hash [verbose]` | as `getblock` without the body |
| `getrawtransaction txid [verbose]` | verbose: `txid`, `hash` (wtxid), `size`, `vin` (`txid`, `vout`, `branch`, `signers`), `vout` (`value`, `n`, `scriptPubKey` `{type, address, hex}`), `fee`, and for a confirmed transaction `blockhash`, `confirmations`, `time`, `blocktime` |
| `sendrawtransaction hex` | returns the txid |
| `gettxout txid n [include_mempool]` | `coinbase: true` marks a reward output |
| `getmempoolinfo`, `getrawmempool [verbose]` | `getmempoolinfo` includes the optional `adaptive` object from `GET /v1/fee` in the same integer units |
| `estimatesmartfee conf_target` | Legacy `feerate` in QBQ per 1,000 bytes, `blocks` |
| `validateaddress address` | `isvalid`, `address`, `scriptPubKey` |
| `getnetworkinfo`, `getconnectioncount` | no address is listed |
| `getpeerinfo` | no addresses; `pingtime_ms` as `latency_ms` above. Refused in public mode |
| `getmininginfo`, `getnetworkhashps [nblocks]` | `difficulty` and `sharedifficulty` are decimal strings |
| `uptime`, `help [method]` | |
| `name_resolve name` | target address of an active name |
| `name_info name` | the fields of `GET /v1/name`, `fee_to_register` in QBQ |
| `name_history name`, `name_list [owner]` | **[archive]**; `name_list` returns at most 200 |

**Differences from Bitcoin Core in types.** `nonce` (64 bits here) and
`difficulty` (an integer of up to 128 bits here, a float there) are decimal
strings, by the number rule. Everything else that Bitcoin Core writes as a
number is a number.

`scriptPubKey.type` is `policy` for PAY, `name_commit`, `name`, or `nulldata`
for DATA. `scriptPubKey.hex` is the 32-byte commitment.

Differences an integrator must know are listed in
`docs/integration/exchanges.md`: transactions are large (about 37 kB per
single-signer input), there is no coinbase transaction (mining rewards are
consensus-created outputs that appear in `listtransactions` with category
`generate` or `immature`), and signing an input takes about two seconds.

## 4. Wallet daemon JSON-RPC (`qubiqoin-walletd`)

Loopback only. HTTP Basic authentication with `rpcuser`/`rpcpassword` from the
configuration file, or the contents of a cookie file created at start, exactly
as Bitcoin Core does. Requests without valid credentials get `401`.

| Method | Notes |
|---|---|
| `getnewaddress [label]` | a fresh single-owner address |
| `getaddressinfo address` | `ismine`, `label`, `iswatchonly` |
| `getbalance [dummy] [minconf]` , `getbalances` | `trusted`, `untrusted_pending`, `immature` |
| `listunspent [minconf] [maxconf] [addresses]` | `txid`, `vout`, `address`, `amount`, `confirmations`, `spendable` |
| `listtransactions [label] [count] [skip]` | categories `send`, `receive`, `generate`, `immature` |
| `listsinceblock [blockhash] [target_confirmations]` | `transactions`, `removed` (after a reorg), `lastblock` |
| `gettransaction txid` | |
| `sendtoaddress address amount [comment] [comment_to] [subtractfeefromamount]` | returns the txid after signing every input |
| `sendmany dummy {address: amount, ..}` | one transaction, many outputs |
| `settxfee amount` | QBQ per 1000 bytes |
| `walletpassphrase passphrase timeout`, `walletlock` | |
| `backupwallet destination` | encrypted wallet file copy |
| `getwalletinfo` | `walletname`, `txcount`, `keypoolsize`, `unlocked_until`, `scanning` |
| `walletcreatefundedpsqt`, `walletprocesspsqt`, `finalizepsqt`, `combinepsqt`, `decodepsqt` | offline and multi-party signing |
| `name_register name [target]`, `name_update name target`, `name_transfer name address`, `name_renew name`, `name_list` | Q-ID |

Addresses may be given as a Q-ID (`name.q`) wherever an address is accepted;
the daemon resolves it against the verified chain and returns the resolved
address in the result.

## 5. Desktop wallet local API

Loopback only, random port, secret session token, `Host` and `Origin` checked.
Not a public interface; it is documented with the wallet.

## 6. Relay of name-market messages

Listings and offers are partially signed transactions plus an expiry. Nodes
validate them against their own chain state (the name is active, the listed
input is the record's outpoint, the signatures present are valid) and relay
valid ones to peers with a size and rate limit. No node is special: the
website shows what its node has received, and a wallet shows the same data
from its own node.

## 7. Limits, caching and the public mode of the node API

### 7.1 Request budgets

A request from this computer's own software (a loopback connection without
`X-Real-IP`) is not limited. Every other request draws on three budgets of
its route's cost class at once and is answered `429 rate_limited` with
`Retry-After: 10` when one of them is empty:

- the **client's** (its address; IPv6 by /64);
- its **network's** (IPv4 /24, IPv6 /48): eight clients' worth;
- the **node's**, for all clients together: the last column.

| Class | Routes | Per minute | Burst | Node-wide (clients' worth) |
|---|---|---:|---:|---:|
| read | `info`, `supply`, `header/*`, `utxo/*`, `fee`, `filter/*`, `validate/*`, `peers`, `netmap`, `shares`, `ws` | 3,000 | 600 | 64 |
| scan | `blocks`, `block/*`, `rawblock/*`, `tx/*`, `rawtx/*`, `txproof/*`, `mempool`, `address/*`, `name/*`, `names*`, `mmrproof`, `stats`, `health`, `miner/*` | 600 | 120 | 32 |
| heavy | `headers`, `filters`, `flyclient`, `richlist`, `distribution` | 60 | 20 | 16 |
| tx | `POST /v1/tx`; JSON-RPC `sendrawtransaction` | 30 | 10 | 32 |
| market | `POST /v1/names/market` | 10 | 5 | 16 |
| template | `POST /v1/mining/template` | 120 | 30 | 32 |
| submit | `POST /v1/mining/submit` | 240 | 60 | 64 |
| rpc | `POST /rpc` (each call; `getblock`, `getrawmempool`, `name_history`, `name_list` also draw on scan) | 300 | 60 | 32 |

Also: 16 requests in flight per client and 512 in all; 4 WebSocket
subscriptions per client and 256 in all; 30 seconds per request (`408`);
at most 4 transactions from the API are verified at once (`503 busy`).

### 7.2 Bounds on what is read and written

| What | Bound |
|---|---|
| A request body | 2,052 KiB (`POST /v1/tx`, `POST /rpc`); 16 KiB for the other POST routes; `413` beyond |
| A page of a list | 200 entries (`limit`) |
| `/v1/headers` | 2,000 headers (about 1.2 MB) |
| `/v1/filters` | 500 filters |
| `/v1/flyclient` | 200 samples |
| `/v1/mempool` | 500 entries |
| `/v1/names/market` | 1,000 listings |
| `/v1/netmap` | 1,000 nodes |
| `/v1/stats` | 240 points |
| `/v1/shares` `recent` | 20 |
| A JSON-RPC batch | 20 requests |
| `/v1/block`, `/v1/rawblock` | one block (at most 4 MiB) |

### 7.3 The public mode: `--public-api`

For a node behind a public reverse proxy. It turns routes off, for every
caller including this computer; it opens nothing, binds nothing and changes
no address the node listens on.

| Off | Answer |
|---|---|
| `POST /v1/mining/template`, `POST /v1/mining/submit` | `403 disabled_in_public_mode` |
| `GET /v1/node/self`, `GET /v1/reach` | `403 disabled_in_public_mode` |
| the entries of `GET /v1/peers` | `peers: []`; the counts stay |
| `peer_countries` of `GET /v1/netmap` | `[]`; `countries` stays |
| JSON-RPC `getpeerinfo` | error -1 |

`GET /v1/info` says `public_api: true`. There is nothing administrative in
this API in any mode: no route stops the node, changes its rules or makes
it ban a peer.

### 7.4 Who is asking: the proxy header

A reverse proxy names the client in `X-Real-IP`. The node honours that
header **only** on a connection from a trusted proxy:

- this computer (a loopback connection): always;
- the addresses given with `--trusted-proxy <address>` (repeatable): for a
  proxy on another machine.

From any other address the header is ignored and the client is the
connection's own address. A trusted proxy must set the header on every
request and overwrite a value the client sent. `X-Forwarded-For` is never
read.

A direct loopback request without the header is this computer's own
software. For such requests a `Host` that is not this computer
(`127.0.0.1`, `localhost`, `[::1]`, or a name given with `--api-host`) and
an `Origin` of another website are refused (`403 forbidden`): a page of
another site in this computer's browser must not read the node.

A POST with an `Origin` header is refused unless the origin is this
computer or was named with `--api-origin`. The node answers every GET with
`Access-Control-Allow-Origin: *`; a public proxy narrows that
(`deploy/caddy/Caddyfile`).

The deployed proxy grants browser pages read-only CORS access. Its sole
transaction route validates the Chrome request shape described in section
2, then removes the extension origin and credentials before forwarding
the request as an API client with the original client IP. Unpacked Chrome
extension IDs vary by installation path. These headers prevent normal web
pages from submitting through this route. Native clients can set headers,
so the relay remains public and relies on the node's rate limits, signature
checks and transaction policy. The proxy rejects all other POST requests.

### 7.5 Cache headers

Every answer carries `Cache-Control`.

| `Cache-Control` | Answers |
|---|---|
| `public, max-age=31536000, immutable` | `header/{hash}`, `rawblock/{hash}`, `filter/{hash}`: decided by the hash alone |
| `public, max-age=5` | everything that follows the tip, and answers about blocks and transactions under fewer than 100 confirmations |
| `public, max-age=60` | `block/*`, `header/{height}`, `rawblock/{height}`, `filter/{height}`, `tx/*`, `rawtx/*`, `txproof/*` once the block has 100 confirmations or more |
| `public, max-age=30` | `netmap`, `richlist`, `distribution` |
| `public, max-age=3600` | `validate/*` |
| `no-store` | adaptive `fee` responses, `mempool`, `health`, `utxo/*`, a transaction in the mempool, `node/self`, `swap/*`, every POST, every answer that is not `200` |

`block/{hash}` and `tx/*` are never immutable: they carry `confirmations`
and `in_main_chain`, and no depth is final.

`ETag`: a cacheable JSON answer of at most 256 KiB carries a strong tag of
its bytes; a raw block's tag is its hash in quotes. A request with a
matching `If-None-Match` is answered `304` without a body.

## 8. Countries on the network map: `--geo-db`

Without this option the network map has no geography (`geography: "none"`),
and the node never asks any service about an address.

`--geo-db <file>` (optional, off by default) gives the node a table of
address ranges by country that the operator supplies, read once at start;
the node makes no network request for it. The map then carries, in
`countries`, **how many observed nodes are in each country**, with the
**centre of that country in whole degrees**: counts only, never the country
of a particular node. Nothing finer is derived from an address: no city,
no region, no coordinates of the address. The lookup happens inside the
network layer, only the two-letter code leaves it, and neither the address
nor the code of a node is logged or written to a file.
`--geo-attribution <text>` is shown as `geography_attribution`.

**Format.** UTF-8 text, one range a line: `first_address,last_address,
country`. Both addresses IPv4 or both IPv6, inclusive; `country` is an
ISO 3166-1 alpha-2 code (`ZZ` and `XX` are skipped as unknown). Fields may
be quoted; further fields are ignored; empty lines and lines starting with
`#` are ignored. A line that does not parse stops the node at start, with
its number. At most 512 MiB and 8,000,000 ranges.

**A free table.** The "IP to Country Lite" database of DB-IP has this
layout (`dbip-country-lite-YYYY-MM.csv`, a few megabytes compressed,
published monthly at `https://db-ip.com/db/download/ip-to-country-lite`).
It is licensed under Creative Commons Attribution 4.0 International, which
requires attribution wherever the data is shown: start the node with
`--geo-attribution "IP Geolocation by DB-IP (https://db-ip.com)"` and show
that text next to the map. The table is not part of the source tree. From
release 1.0.1 the release packages carry the table of the month they were
built, unmodified, as `geo/dbip-country-lite.csv` (Windows, next to the
programs; the `.tar.gz`), or `/usr/share/qubiqoin/geo/dbip-country-lite.csv`
(the `.deb`), and the desktop wallet starts its DNA with it and the
attribution above (`docs/operations/running-a-dna.md`, "Countries on the DNA
Map"). Anyone else downloads the file, checks the licence in force on the
day, and replaces the file when it ages (addresses change hands). The
layout was checked against the release of December 2026 (711,243 ranges).

The country centres are a table inside the node (about 230 codes); a code
it does not know gives a country without a position.
