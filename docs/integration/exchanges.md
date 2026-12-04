# Integrating QUBIQOIN: exchanges, custodians and payment processors

Status: **DRAFT**, written with the node (`qubiqoind`). Mainnet has not
been launched and its genesis block is not frozen; everything below can be
tried on the development network and on testnet. Sections that depend on
the wallet daemon are marked **published with qubiqoin-walletd** and will be
completed when that program is.

The contract for every route and method named here is `docs/spec/api.md`.
Real requests and responses of a running node are in
`docs/integration/rpc-examples.md`.

## 1. What is different from Bitcoin, in one page

QUBIQOIN is a transparent UTXO chain with proof of work, 60-second blocks
and a JSON-RPC interface whose method names, parameter order and result
field names follow Bitcoin Core. An existing integration for a UTXO coin
needs few changes, but these differences matter:

| Topic | Bitcoin | QUBIQOIN |
|---|---|---|
| Signatures | one ECDSA or Schnorr signature, about 70 bytes | two post-quantum signatures per signer (ML-DSA-87 and SLH-DSA-SHAKE-256s), 37,078 bytes together |
| Size of an ordinary input | about 150 bytes | about 37 kB |
| Signing time | microseconds | about two seconds per signer and input |
| Coinbase transaction | first transaction of every block | **none**; rewards are outputs created by consensus |
| Mining rewards | paid by the block that was found | credited per share, paid every 360 blocks to each miner, mature 100 blocks later |
| Scripts | Script | typed policies; `scriptPubKey.hex` is a 32-byte policy commitment |
| Addresses | several formats | one: Bech32m, `qbq1...` (testnet `tqbq1...`, devnet `dqbq1...`) |
| Lock time, sequence | per transaction and input | none; time conditions live in policies |
| Replace-by-fee | opt-in or full, by node | always full (section 7) |
| Amounts over JSON-RPC | decimal BTC, 8 digits | decimal QBQ, 8 digits (1 QBQ = 100,000,000 qubit) |

Parse JSON-RPC amounts as decimals, never as binary floating point. The
node writes them from integers and they always have exactly eight
fractional digits. The REST interface uses integers in qubit instead.

## 2. Running a DNA (a full node)

A QUBIQOIN full node is called a DNA. An exchange runs its own; it should
not rely on anyone else's node for deposit detection.

```
qubiqoind --network testnet --data-dir /var/lib/qubiqoin --mode full
```

- **Data directory**: `chain.redb` (the chain database), `peers.dat` (the
  peer book), `node-identity.key` (the node's network identity; not a
  wallet key and worth nothing to a thief), `node.lock`.
- **Ports**: P2P 40333 (testnet 41333, devnet 42333), open to the internet
  if you want inbound peers. API 40334 (41334, 42334), bound to
  `127.0.0.1` by default. Keep it there, or publish it only behind your own
  reverse proxy that sets `X-Real-IP`; requests that carry that header are
  rate limited per client, requests without it are treated as this
  machine's own software.
- **Modes**: `full` keeps every block and is enough for deposit detection
  by block polling. `archive` adds the address, name-history and rich-list
  indexes (`/v1/address/...`); use it if you want to query balances by
  address. `pruned` keeps recent blocks only and cannot serve old ones; do
  not use it for a service that must re-scan.
- **Stopping**: Ctrl-C or SIGTERM. For scripts on any platform start the
  node with `--stdin-control` and write the line `stop` to its standard
  input; it exits with code 0 after closing its database and saving its
  peer book. There is no remote stop, on purpose.
- **Mainnet**: the binary refuses `--network mainnet` until the mainnet
  genesis is frozen in a release.
- **Health**: `getblockchaininfo` (`initialblockdownload`, `blocks`,
  `headers`) and `GET /v1/info` (`synced`, `peers`, `best_peer_height`).
  Do not credit deposits while `initialblockdownload` is true.
- Run at least two nodes in different networks and compare
  `getbestblockhash` between them and with public nodes; a node that is cut
  off from the network follows a shorter chain without knowing it.
  `GET /v1/health` reports what the node itself can see (stalled tip,
  suspected partition, recent reorganizations).

Nothing and nobody can stop, reconfigure or blacklist your node remotely:
no seed, no key holder, no signed message. That also means nobody can warn
it; watching it is your job.

## 3. Addresses

An address is the Bech32m encoding of a 32-byte policy commitment
(`docs/spec/consensus-v1.md` section 7). `validateaddress` and
`GET /v1/validate/{address}` check one without any state:

```
validateaddress "tqbq1..."  ->  {"isvalid": true, "address": "...", "scriptPubKey": "<32-byte commitment, hex>"}
```

Compare addresses by their lower-case form. There are no legacy formats,
no address versions to choose from and no memo or tag field: **use one
deposit address per customer**. Generating addresses is the wallet's job
(*published with qubiqoin-walletd*: `getnewaddress`).

A Q-ID name (`alice.q`) resolves to an address with `name_resolve`. Resolve
at the moment of withdrawal and show the customer the resolved address; a
name can be pointed elsewhere by its owner at any time and expires if it is
not renewed. Never store a name in place of an address.

## 4. Detecting deposits

### 4.1 With the wallet daemon

*Published with qubiqoin-walletd.* The daemon will offer `listsinceblock`,
`listtransactions`, `listunspent` and `gettransaction` with Bitcoin Core's
semantics, including the `removed` array of `listsinceblock` after a
reorganization. An integration that already polls `listsinceblock` will
keep its loop.

### 4.2 With the node alone: block polling

Everything needed is in the node's JSON-RPC today. The loop is the usual
one for a UTXO chain:

```
last = the hash of the last block you processed (stored in your database)

loop:
    tip = getbestblockhash
    if tip == last: sleep a few seconds; continue

    # Walk forward from `last` along the main chain.
    header = getblockheader(last)
    if header.confirmations < 0:
        # `last` is no longer on the main chain: a reorganization.
        handle it (section 6), then continue from the common ancestor
    while header.nextblockhash exists:
        block = getblock(header.nextblockhash, 2)
        for tx in block.tx:
            for out in tx.vout:
                if out.scriptPubKey.address is one of your deposit addresses:
                    record (tx.txid, out.n, out.value, block.height) as pending
        for p in block.payouts:               # see section 5
            if p.address is one of your deposit addresses:
                record (p.txid, p.vout, p.value, block.height) as pending, immature
        last = block.hash; store it together with what you recorded
        header = getblockheader(last)
```

- `getblock <hash> 2` returns every transaction decoded. `vout[n].value` is
  decimal QBQ; `scriptPubKey.type` is `policy` for an ordinary payment,
  `name_commit` or `name` for Q-ID outputs (they carry value too and belong
  to the address in `scriptPubKey.address`), and `nulldata` for a DATA
  output, which has no address and no value.
- Identify a deposit by `(txid, vout)`, never by txid alone: one
  transaction can pay several of your addresses.
- Credit a deposit when its block has enough confirmations (section 6).
  `confirmations` of a block is `tip height - block height + 1`.
- To confirm that an output still exists and is unspent at the tip, use
  `gettxout txid n`. To look a transaction up by id, `getrawtransaction
  txid true` works for confirmed transactions on every non-pruned node (the
  node keeps a transaction index) and for the mempool.
- An archive node also answers `GET /v1/address/{address}/txs` and
  `/utxos`. Use them for support tools and reconciliation, not as the
  primary deposit detector: block polling sees every block exactly once and
  leaves you a cursor.

### 4.3 Unconfirmed deposits

`getrawmempool` and the WebSocket `tx` events show transactions before they
are mined. Show them to the customer if you like; **never credit them**.
Every unconfirmed transaction can be replaced by its sender (section 7).

## 5. There is no coinbase transaction

Mining rewards do not arrive in a transaction. Each block adds its subsidy
and fees to a reward pool; shares and blocks earn credits from the pool for
their payout address; an address with credits is paid in **one output**
once its first credit is 360 blocks old (at most 64 addresses per block,
oldest first). That output is created by consensus, not by a transaction:

- It has an outpoint like any other: `txid` is a hash derived from the
  parent block and the height, `vout` is the payout's number in the block.
  The `txid` does not belong to a transaction; `getrawtransaction` does not
  find it.
- `getblock` lists these outputs in `payouts` (`txid`, `vout`, `address`,
  `value`), separately from `tx`. A block can have payouts and no
  transactions.
- It is **immature for 100 blocks** (testnet 20, devnet 2): it cannot be
  spent before, and if its block is reorganized away it never existed.
  `gettxout` reports such an output with `"coinbase": true`.
- In the wallet daemon these appear in `listtransactions` with category
  `immature` and then `generate`, as Bitcoin Core shows coinbase outputs
  (*published with qubiqoin-walletd*).

If your deposit addresses can be used as mining payout addresses (a
customer points a miner at a deposit address), you must scan `payouts` as
well as `tx`, and credit such a deposit only when it is mature **and** has
your confirmation count. If you prefer not to support it, say so; the
chain cannot prevent anyone from mining to an address.

The supply is auditable at any time: `GET /v1/supply` returns `issued`,
`pool`, `unpaid_credits` and `utxo_total`, and
`issued == pool + unpaid_credits + utxo_total` always holds.

## 6. Reorganizations and confirmations

The chain a node follows is the valid chain with the most cumulative work.
There is no checkpoint at launch and no maximum reorganization depth: a
longer reorganization is only less likely, never impossible.

**Detecting one.** In the polling loop, a stored block hash whose
`getblockheader` reports `confirmations: -1` is no longer on the main
chain. Walk back along your stored hashes until you find one that is
(`confirmations >= 1`); everything you recorded above it must be undone,
then scanned again along the new chain. Deposits that were only in the
abandoned blocks either reappear in the new chain (the same `txid`) or are
gone. Reward outputs of abandoned blocks are always gone: their outpoint
includes the parent block's hash, so they differ on every branch. The
node's WebSocket sends a `reorg` event with the depth, and
`GET /v1/health` counts the reorganizations that node went through in the
last 24 hours (since it started) with their greatest depth.

**How many confirmations.** This is guidance with its reasons, not a
guarantee, and the numbers assume the network's hash rate is spread over
many independent miners; they must be raised while it is not.

| Use | Suggested | Reason |
|---|---:|---|
| Showing a deposit as "pending" | 1 | the transaction is valid and in a block |
| Small retail payments | 6 (about 6 minutes) | accidental forks between honest miners are one or two blocks deep; six rules those out |
| Exchange deposits, ordinary amounts | 60 (about 1 hour) | an attacker needs to out-mine the network for an hour; comparable in time to Bitcoin's six blocks, not in cost |
| Large deposits, and any deposit while `GET /v1/health` reports `warning` | 360 or more (about 6 hours) | see below |
| Mining payouts | maturity (100) plus your count | consensus already holds them for 100 blocks |

Why these are higher than on Bitcoin:

1. **A young chain has little hash rate.** The cost of a reorganization is
   the cost of out-mining the honest network for its duration. On a new
   proof-of-work chain that cost is low in absolute terms, whatever the
   block count. Scale your confirmation count with the amount at risk and
   with the hash rate you can observe (`getnetworkhashps`,
   `GET /v1/stats`), and review it as the network grows.
2. **Watch concentration.** `GET /v1/health` reports the share of credited
   work of the largest payout address and of the largest three over the
   last 720 blocks, and marks the network `warning` when one address was
   credited with half of it or more. An address is not a person, and one
   miner can use many addresses, so a low number proves little; a high
   number is a real warning. While it is high, treat every deposit as
   reversible for much longer.
3. **Known open findings.** Two economic findings inherited from the
   upstream reward design (share withholding, and a block finder's excess
   share weight) are open and listed in `docs/known-reference-findings.md`.
   They concern miners' rewards, not the validity of payments, but they
   affect how mining concentrates.

Whatever number you choose, make it configurable, apply it per deposit at
crediting time, and keep the ability to raise it quickly.

## 7. Withdrawals, fees and consolidation

### 7.1 Transactions are large

One participant authorizes one input with two post-quantum signatures and
the public keys that verify them: 37,078 bytes. An ordinary transaction
with one input and two outputs is about 37,250 bytes; every further
single-signer input adds about 37,156 bytes. A k-of-n multisignature input
carries k authorizations, so a 2-of-3 input is about 74 kB.

Consequences:

- **A block holds about 112 ordinary inputs.** The limit is 4 MiB per
  block and there is no witness discount. At 60 seconds per block that is
  under two inputs per second for the whole network.
- **A transaction is at most 1 MiB**: at most 28 single-signer inputs. A
  payment that needs more inputs needs more transactions.
- **Fees are per byte, so they are per input.** The minimum relay fee is
  1,000 qubit per 1,000 bytes (`docs/spec/mempool-policy.md`): about
  0.00037 QBQ per input when blocks are not full. Outputs are 41 bytes and
  practically free; batching many withdrawals into one transaction
  (`sendmany`) costs almost nothing extra.
- **Dust is large.** A node does not relay a payment output below 111,468
  qubit (0.00111468 QBQ): spending it would cost more than a third of its
  value. Set your minimum withdrawal and your minimum deposit well above
  that; a deposit smaller than the fee to move it is a loss.
- **Signing takes time.** Producing one authorization takes about two
  seconds of CPU on one core, per signer and per input. A withdrawal with
  ten inputs signs for twenty seconds on one core; a signer can use
  several cores for several inputs. Plan the hot wallet's throughput around
  this, and do not time out a signing request after a few seconds.
- **Verification is cheap by comparison**: 2 to 4 ms per authorization.

### 7.2 Consolidation

Every deposit creates an output that later costs 37 kB to spend. Left
alone, an exchange accumulates thousands of small outputs that are
expensive to use exactly when blocks are full and fees are high.

- Consolidate continuously, when the mempool is empty and the minimum fee
  applies (`estimatesmartfee`, `GET /v1/fee`): up to 28 inputs into one
  output per transaction.
- Prefer few large outputs for the hot wallet, and choose inputs to
  minimise their number, not their total: with fees per input, "largest
  first" is usually right.
- Do not create change below the dust threshold; add it to the fee or to
  the payment.
- An unconfirmed chain is limited to 8 transactions deep by relay policy.
  Do not build long chains of withdrawals on unconfirmed change; wait for a
  block, or batch.
- Budget block space: consolidating 10,000 deposits is about 360
  transactions and about 90 full blocks' worth of space if nobody else is
  using the chain.

### 7.3 Fee estimation and stuck transactions

`estimatesmartfee <blocks>` returns a rate in QBQ per 1,000 bytes taken
from the node's current mempool: the minimum while the backlog fits into
that many blocks, otherwise just above the rate at that depth. It is an
estimate.

Every transaction can be replaced: a transaction that spends the same
inputs and pays a higher fee rate, and an absolute fee higher by at least
the minimum relay fee for its own size, replaces the earlier one in every
node's mempool. Use this to bump a stuck withdrawal. It also means that an
unconfirmed deposit to you can be replaced by one that pays you nothing.
A transaction not mined within 72 hours is dropped from mempools and can
simply be sent again.

### 7.4 Sending

*Published with qubiqoin-walletd*: `sendtoaddress`, `sendmany`,
`settxfee`, `walletpassphrase`, `backupwallet`, and the partially signed
transaction methods for offline and multi-party signing.

With the node alone you can already broadcast a transaction signed
elsewhere: `sendrawtransaction <hex>` returns the txid, or an error with
Bitcoin Core's code: `-22` (does not decode), `-25` (an input is missing or
spent), `-26` (rejected by relay policy; the message names the rule, for
example `fee_too_low`, `dust`, `replacement_fee`), `-27` (already in a
block).

A transaction's id (`txid`) does not cover its signatures and cannot be
changed by a third party; `hash` in `getrawtransaction` is the `wtxid`,
which does.

## 8. Cold storage and multisignature

Policies are declared, not scripted (`docs/spec/consensus-v1.md` section
4): k-of-n with up to 16 keys, time locks, hash locks, up to 8 alternative
branches. Every branch requires at least one paired signature. An address
commits to the whole policy; nothing about the policy is visible until an
output is spent.

- A 2-of-3 cold wallet is one branch with three keys. Each spend carries
  two authorizations (about 74 kB per input, about four seconds of signing
  in total across the two signers).
- Key generation, backup format, offline signing and the hardware flow are
  *published with qubiqoin-walletd*.

## 9. Reference: methods an integration uses

| Purpose | Method |
|---|---|
| Is the node synchronized | `getblockchaininfo` |
| Tip | `getblockcount`, `getbestblockhash` |
| Walk the chain | `getblockhash`, `getblockheader`, `getblock <hash> 2` |
| Look up a transaction | `getrawtransaction <txid> true` |
| Is an output unspent | `gettxout <txid> <n>` |
| Broadcast | `sendrawtransaction <hex>` |
| Fees | `estimatesmartfee <blocks>`, `getmempoolinfo` |
| Addresses | `validateaddress`, `name_resolve` |
| Network | `getnetworkinfo`, `getconnectioncount`, `getnetworkhashps` |

`help` lists every method; `help <method>` describes one. Peer lists
(`getpeerinfo`, `GET /v1/peers`) never contain addresses.

## 10. What is not available yet

- The wallet daemon and everything marked *published with
  qubiqoin-walletd*.
- Mainnet.
- An independent security review: none has been made of any part of
  QUBIQOIN (`docs/progress.md`).
