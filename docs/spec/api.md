# QUBIQOIN node and wallet API, version 1

Status: **DRAFT.** This is the contract between the node (`qubiqoind`), the
wallet daemon (`qubiqoin-walletd`), the miner, the desktop wallet, the
explorer and the websites. It is not consensus.

## 1. Conventions

- JSON over HTTP. UTF-8. Errors: HTTP status plus `{"error": {"code": "...", "message": "..."}}`.
- **REST amounts are integers in qubit** (1 QBQ = 100,000,000 qubit). The
  maximum supply is below 2^53, so every amount is exact in a JSON number.
- **JSON-RPC amounts follow Bitcoin Core**: decimal QBQ with exactly 8
  fractional digits. Parse them as decimals, never as binary floats.
- Hashes, ids, commitments and raw bytes are lowercase hex. Addresses are
  Bech32m strings. Heights and counts are integers.
- Lists are paginated with `limit` (default 50, maximum 200) and an opaque
  `cursor`; the response carries `next` (a cursor or `null`).
- No response of a public endpoint contains an IP address of a peer.
- Text that originated from a peer or a transaction (names, DATA payloads,
  user agents) is data, never markup; clients must escape it.

Default binds: node API `127.0.0.1:40334` (testnet 41334, devnet 42334),
wallet daemon `127.0.0.1:40335` (41335, 42335). The node API is safe to
publish behind a reverse proxy. The wallet daemon is never published.

Node capabilities: `full` (always), `archive` (address, name-history and rich
list indexes; required by endpoints marked **[archive]**), `pruned` (serves no
old blocks). An endpoint the node cannot serve answers `501` with code
`not_available_in_this_mode`.

## 2. Node REST API (public, read-mostly)

### Chain

| Method and path | Result |
|---|---|
| `GET /v1/info` | `network`, `chain_id`, `version`, `capabilities`, `height`, `tip`, `genesis`, `median_time`, `difficulty`, `hashrate` (estimate, H/s), `block_time_avg` (last 90 blocks, seconds), `peers` (count), `mempool` `{count, bytes}`, `pool`, `issued`, `subsidy`, `qid_open_height`, `synced` (bool), `best_peer_height` |
| `GET /v1/supply` | `height`, `issued`, `pool`, `unpaid_credits`, `utxo_total`, `immature_rewards`, `max_supply`, `subsidy`, `next_halving_height`. Invariant: `issued == pool + unpaid_credits + utxo_total` |
| `GET /v1/header/{height\|hash}` | decoded header plus `hash`, `work` |
| `GET /v1/headers?from=&count=` | raw headers, hex, up to 2000 |
| `GET /v1/block/{height\|hash}` | header fields, `hash`, `size`, `confirmations`, `shares` (count), `share_miners` (count of distinct), `txs` (array of `{txid, fee, size, inputs, outputs}` summaries), `payouts` (array of `{index, address, value, outpoint}`), `fees`, `subsidy`, `pool_after` |
| `GET /v1/rawblock/{height\|hash}` | `application/octet-stream` |
| `GET /v1/blocks?before=&limit=` | block summaries, newest first |
| `GET /v1/tx/{txid}` | `txid`, `wtxid`, `size`, `fee`, `status` (`mempool`, `confirmed`), `height`, `block`, `confirmations`, `inputs` (array of `{txid, index, value, address, kind, branch, signers}`), `outputs` (array of `{index, kind, value, address, spent_by, name, op, target, data}`) |
| `GET /v1/rawtx/{txid}` | hex of the full transaction |
| `POST /v1/tx` | body `{"hex": "..."}`; result `{txid}` or an error with the rejected rule |
| `GET /v1/utxo/{txid}/{index}` | the unspent output, or 404 |
| `GET /v1/mempool` | `count`, `bytes`, `txs` (summaries, by fee rate) |
| `GET /v1/fee` | `min_relay` (qubit per 1000 bytes), `estimates` `{next, six, day}` |
| `GET /v1/filter/{height\|hash}` | compact filter, hex, and its hash |
| `GET /v1/filters?from=&count=` | up to 500 filters |
| `GET /v1/mmrproof?height=&tip=` , `GET /v1/flyclient` | light-client proofs |

### Addresses **[archive]**

| Method and path | Result |
|---|---|
| `GET /v1/address/{address}` | `address`, `commitment`, `balance` `{confirmed, immature, unconfirmed}`, `utxo_count`, `tx_count`, `first_seen_height`, `mining` `{unpaid, since, next_payout_height}` or `null`, `names` (count) |
| `GET /v1/address/{address}/utxos` | paginated unspent outputs |
| `GET /v1/address/{address}/txs` | paginated history, newest first |
| `GET /v1/validate/{address}` | `{valid, network, commitment}`; works in every mode |
| `GET /v1/richlist` | paginated `{rank, address, balance, share_ppm}`. Addresses, not people |
| `GET /v1/distribution` | balance bands: `{min, max, addresses, total}`; totals of `pool`, `unpaid_credits`, `immature_rewards` |

### Q-ID names

| Method and path | Result |
|---|---|
| `GET /v1/name/{name}` | `name`, `state` (`available`, `active`, `grace`, `opening_soon`), `owner` (address), `target` (address), `outpoint`, `registered`, `expiry`, `fee_to_register`; works in every mode |
| `GET /v1/name/{name}/history` **[archive]** | operations, newest first: `{height, txid, op, owner, target}` |
| `GET /v1/names?owner=` **[archive]** | paginated records |
| `GET /v1/names/market` | listings and offers known to this node (relayed between nodes, section 6): `{name, kind (ask, bid), price, expires, psqt}` |
| `POST /v1/names/market` | publish a listing or offer (a partially signed transaction); validated before relay |
| `GET /v1/names/sales` **[archive]** | confirmed transfers that paid the previous owner in the same transaction: `{name, height, txid, price}` |

### Mining

| Method and path | Result |
|---|---|
| `POST /v1/mining/template` | body `{address}`; result `{job_id, header (hex, nonce zero), height, difficulty, share_difficulty, epoch, seed}` |
| `POST /v1/mining/submit` | body `{job_id, nonce}`; result `{accepted, kind (share, block), hash}` or the rejection reason |
| `GET /v1/miner/{address}` | `unpaid`, `since`, `next_payout_height`, `recent_shares`, `recent_blocks`, `estimated_share_ppm` |
| `GET /v1/shares` | pending shares count, recent share statistics |

### Network

| Method and path | Result |
|---|---|
| `GET /v1/peers` | per peer: `id` (keyed hash, not an address), `direction`, `height`, `user_agent`, `capabilities`, `connected_for`, `latency_ms` |
| `GET /v1/netmap` | observed nodes: `id`, `kind` (`full`, `light`, `archive`, `seed`, `relay`), `version`, `country` or `null`, rounded `lat`/`lon` or `null`, `state` (`connected`, `stale`, `offline`), `last_seen`; plus `observer` note. No addresses |
| `GET /v1/stats?range=1h\|24h\|7d\|30d\|all` | time series: `height`, `time`, `difficulty`, `hashrate`, `block_time`, `issued`, `pool`, `shares`, `miners`, `txs`, `fees` |
| `GET /v1/health` | `hashrate`, `hashrate_change_24h_ppm`, `block_time_avg`, `top1_share_ppm`, `top3_share_ppm` (credited work by payout address over the last 720 blocks), `reorgs_24h` `{count, max_depth}`, `nodes_observed`, `versions` (map), `seeds` (state per seed), `status` and the published thresholds that produced it |
| `GET /v1/ws` | WebSocket events: `block`, `tx`, `share`, `reorg`, `peers` |
| `GET /v1/node/self` | loopback only: listen state, port mapping, peer book summary, mode |

### Swap board

`/v1/swap/*` keeps the upstream board routes (offers, inbox, trade, market,
history, watch). Specified with the swap module.

## 3. Node JSON-RPC (`POST /rpc`)

JSON-RPC 2.0. Method names, parameter order and result field names follow
Bitcoin Core wherever the meaning is the same, so an existing integration for
a UTXO coin needs few changes.

| Method | Notes |
|---|---|
| `getblockchaininfo` | `chain`, `blocks`, `headers`, `bestblockhash`, `difficulty`, `mediantime`, `verificationprogress`, `initialblockdownload`, `chainwork`, `pruned` |
| `getblockcount`, `getbestblockhash`, `getblockhash height` | |
| `getblock hash [verbosity 0\|1\|2]` | 0: hex; 1: with txids; 2: with decoded transactions |
| `getblockheader hash [verbose]` | |
| `getrawtransaction txid [verbose]` | verbose: `txid`, `hash` (wtxid), `size`, `vin` (`txid`, `vout`), `vout` (`value`, `n`, `scriptPubKey` `{type, address, hex}`), `blockhash`, `confirmations`, `time`, `blocktime` |
| `sendrawtransaction hex` | returns the txid |
| `gettxout txid n [include_mempool]` | |
| `getmempoolinfo`, `getrawmempool [verbose]` | |
| `estimatesmartfee conf_target` | `feerate` in QBQ per 1000 bytes, `blocks` |
| `validateaddress address` | `isvalid`, `address`, `scriptPubKey` |
| `getnetworkinfo`, `getpeerinfo` (no addresses), `getconnectioncount` | |
| `getmininginfo`, `getnetworkhashps [nblocks]` | |
| `uptime`, `help [method]` | |
| `name_resolve name` | target address of an active name |
| `name_info name`, `name_history name`, `name_list [owner]` | |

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
