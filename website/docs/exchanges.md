# Exchange integration: DNA (full node) and wallet daemon RPC

## Who this is for

Engineers adding QBQ deposits and withdrawals to an exchange, a payment processor or a custody system. DNA is what QUBIQOIN Network calls a node; in this guide "DNA (full node)" means the program `qubiqoind`, and "wallet daemon" means `qubiqoin-walletd`.

<!--html-->
<div class="notice warn" role="note"><div><b>Draft.</b> This page follows the draft API contract. <span data-prelaunch>No software has been released yet. </span>QBQ is not listed on any exchange, and publishing an integration guide is not an announcement of a listing.</div></div>
<!--/html-->

## The shape of it

QUBIQOIN is a UTXO coin, and its RPC follows Bitcoin Core wherever the meaning is the same: method names, parameter order and result field names. An existing integration for a UTXO coin needs few changes.

| Component | Program | Default bind | Interface |
|---|---|---|---|
| DNA (full node) | `qubiqoind` | `127.0.0.1:40334` | REST under `/v1`, JSON-RPC 2.0 at `POST /rpc` |
| Wallet daemon | `qubiqoin-walletd` | `127.0.0.1:40335` | JSON-RPC 2.0, loopback only |

Testnet uses ports 41334 and 41335, devnet 42334 and 42335. The DNA's API is safe to publish behind a reverse proxy. The wallet daemon is never published.

**Authentication of the wallet daemon:** HTTP Basic with `rpcuser` and `rpcpassword` from the configuration file, or the contents of a cookie file created at start, exactly as Bitcoin Core does. Requests without valid credentials get `401`.

**Amounts:** JSON-RPC amounts follow Bitcoin Core: decimal QBQ with exactly 8 fractional digits. Parse them as decimals, never as binary floats. REST amounts are integers in qubit (1 QBQ = 100,000,000 qubit).

## The three differences an integrator must know

### 1. Transactions are large

A single-signer input carries two post-quantum signatures and is about 37 kB. A block is limited to 4 MiB and holds at most 113 such inputs; a transaction is limited to 1 MiB.

- Fees are per byte, so they are dominated by the number of inputs. `estimatesmartfee` returns QBQ per 1,000 bytes.
- Consolidating many small deposits is expensive and slow. Prefer fewer, larger outputs, and plan consolidation for quiet times.
- Size your storage and your message limits for transactions of hundreds of kilobytes.

### 2. There is no coinbase transaction

Mining rewards are outputs created by consensus, not by a transaction. They appear in `listtransactions` with category `generate`, or `immature` until they can be spent, which is 100 blocks after the block that paid them.

- Code that looks for a coinbase transaction in a block will not find one.
- A reward output has no creating transaction to fetch with `getrawtransaction`.
- If you accept deposits from miners' payout addresses, treat `immature` as not yet credited.

### 3. Signing an input takes about two seconds

Producing the signature pair for one input takes about 2 seconds on current hardware. `sendtoaddress` and `sendmany` return the transaction id only after every input is signed.

- A withdrawal that spends ten inputs can take about twenty seconds. Set RPC timeouts accordingly and do not retry a call that is still signing.
- Batch withdrawals with `sendmany`: one transaction, many outputs.
- For cold or multi-party signing use the partially signed transaction methods below.

## DNA (full node) JSON-RPC

| Method | Notes |
|---|---|
| `getblockchaininfo` | `chain`, `blocks`, `headers`, `bestblockhash`, `difficulty`, `mediantime`, `verificationprogress`, `initialblockdownload`, `chainwork`, `pruned` |
| `getblockcount`, `getbestblockhash`, `getblockhash height` | |
| `getblock hash [verbosity]` | 0: hex. 1: with transaction ids. 2: with decoded transactions |
| `getblockheader hash [verbose]` | |
| `getrawtransaction txid [verbose]` | verbose: `txid`, `hash` (the witness id), `size`, `vin`, `vout` with `scriptPubKey` `{type, address, hex}`, `blockhash`, `confirmations`, `time`, `blocktime` |
| `sendrawtransaction hex` | returns the transaction id |
| `gettxout txid n [include_mempool]` | |
| `getmempoolinfo`, `getrawmempool [verbose]` | |
| `estimatesmartfee conf_target` | `feerate` in QBQ per 1,000 bytes, `blocks` |
| `validateaddress address` | `isvalid`, `address`, `scriptPubKey` |
| `getnetworkinfo`, `getpeerinfo`, `getconnectioncount` | peer information carries no addresses |
| `getmininginfo`, `getnetworkhashps [nblocks]` | |
| `uptime`, `help [method]` | |
| `name_resolve name`, `name_info name`, `name_history name`, `name_list [owner]` | Q-ID |

`scriptPubKey.type` is `policy` for a payment, `name_commit`, `name`, or `nulldata` for a data output. `scriptPubKey.hex` is the 32-byte policy commitment.

## Wallet daemon JSON-RPC

| Method | Notes |
|---|---|
| `getnewaddress [label]` | a fresh single-owner address |
| `getaddressinfo address` | `ismine`, `label`, `iswatchonly` |
| `getbalance [dummy] [minconf]`, `getbalances` | `trusted`, `untrusted_pending`, `immature` |
| `listunspent [minconf] [maxconf] [addresses]` | `txid`, `vout`, `address`, `amount`, `confirmations`, `spendable` |
| `listtransactions [label] [count] [skip]` | categories `send`, `receive`, `generate`, `immature` |
| `listsinceblock [blockhash] [target_confirmations]` | `transactions`, `removed` (after a reorganisation), `lastblock` |
| `gettransaction txid` | |
| `sendtoaddress address amount [comment] [comment_to] [subtractfeefromamount]` | returns the transaction id after signing every input |
| `sendmany dummy {address: amount, ..}` | one transaction, many outputs |
| `settxfee amount` | QBQ per 1,000 bytes |
| `walletpassphrase passphrase timeout`, `walletlock` | |
| `backupwallet destination` | a copy of the encrypted wallet file |
| `getwalletinfo` | `walletname`, `txcount`, `keypoolsize`, `unlocked_until`, `scanning` |
| `walletcreatefundedpsqt`, `walletprocesspsqt`, `finalizepsqt`, `combinepsqt`, `decodepsqt` | offline and multi-party signing |

An address may be given as a Q-ID (`name.q`) wherever an address is accepted. The daemon resolves it against the verified chain and returns the resolved address in the result. For withdrawals, store and display the resolved address, not only the name.

## Deposits

1. Give each customer an address from `getnewaddress`. Addresses are Bech32m strings that start with `qbq1` on mainnet; check them with `validateaddress`.
2. Poll `listsinceblock` with the last block hash you processed. Credit entries in `transactions` when they reach your confirmation count.
3. Handle `removed`: after a reorganisation it lists transactions that left the chain. Reverse anything you credited from them.

## Confirmations

**This section is guidance, not a rule of the protocol.** The protocol gives no finality: the chain with the most verified work wins, and there is no maximum reorganisation depth.

- **Fixed by consensus:** a mining reward output can be spent only 100 blocks after the block that paid it. That is a rule, not guidance.
- **Guidance:** choose a confirmation count from the value at risk and from how the network looks at the time. On a new or small proof-of-work network, where a few miners hold most of the hashrate, require many confirmations and raise the count for large amounts. A cautious starting point while the network is young is 60 confirmations, about one hour at the 60-second target, with manual review for large deposits. Lower it only on evidence.
- **Evidence to watch:** `GET /v1/health` on your own DNA reports the share of recent work credited to the largest payout address and to the largest three, and the count and maximum depth of reorganisations in the last 24 hours. Raise your count when work concentrates or when reorganisations deepen.

Run your own DNA for this. Do not take confirmations from someone else's API.

## Withdrawals

1. Validate the destination with `validateaddress`.
2. Unlock with `walletpassphrase` for as short a time as the signing needs, remembering that signing takes about 2 seconds per input.
3. Send with `sendtoaddress` or, for several withdrawals at once, `sendmany`.
4. Record the returned transaction id, and confirm it through `gettransaction` or `listsinceblock`.

## Keys and backups

- Back up with `backupwallet`, and keep the recovery phrase offline. The phrase format is QUBIQOIN's own and is not BIP-39.
- Keep the wallet daemon on a host that is not reachable from the internet. It is loopback only by design.
- The software is internally reviewed, not independently audited. Size your exposure accordingly.

The complete contract, including the REST endpoints, is in the [API reference]({{org}}/docs/api/).
