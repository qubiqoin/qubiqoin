# QUBIQOIN mempool and relay policy

The rules below describe `qubiqoind` 1.2.9. The implementation lives in
`apps/qubiqoind/src/{mempool,node,mining,rest,cli}.rs`.

## 1. Relay and consensus

Each node decides what to keep in its local pool, relay to peers and offer
in block templates. [Consensus](consensus-v1.md) decides block validity.
A valid block can contain a one-qubit payment, a zero-fee ordinary payment
or a chain of twenty transactions. Older nodes can validate blocks that
include payments they would have declined to relay.

Starting with 1.2.9, the node CLI enables adaptive admission by default on
Mainnet and Devnet. `--legacy-fees` selects the previous 1,000-qubit rate
for all transactions. Embedded users of `mempool::Policy::default()` must
explicitly enable adaptive pricing. Custom relay or dust constants disable
the adaptive schedule. No consensus change or coordinated activation
height is required.

## 2. What is checked, in order

A transaction offered to the pool (by a peer, or by `POST /v1/tx` and
`sendrawtransaction`) goes through these steps. The cheap ones come first;
the expensive one, signature verification, comes last and runs outside the
network loop.

1. It decodes canonically (consensus encoding rules). If not: refused; a
   peer that sent it is scored for invalid data.
2. It is not in the pool already (`already_known`) and not in a block
   (`already_confirmed`).
3. No PAY output is below the dust threshold (`dust`, section 3.2).
4. Conflicts are collected: pool transactions that spend one of the same
   outputs, and pool transactions that operate on the same Q-ID name
   without this transaction building on them (section 4).
5. Full consensus validity for the **next** block, except signatures:
   every input exists and is unspent in the chain state plus the
   transaction's unconfirmed ancestors, reward outputs are mature, the
   policies and branches match, time locks hold, values add up, name
   operations are valid (`consensus`, `missing_inputs`, `conflict`).
6. The fee is at least the minimum relay fee for its size (`fee_too_low`,
   section 3.1).
7. The chain of unconfirmed transactions it would extend is not too long
   (`chain_too_deep`, section 3.5).
8. If it has conflicts: the replacement rules (section 4).
9. Its PQ-DUAL-v1 signatures verify (`invalid_signature`, section 5).
10. It is inserted; if the pool is over its size limit the lowest fee rate
    is evicted, and if that is the new transaction itself it is refused
    (`mempool_full`, section 3.3).

The name in parentheses is the rule a rejection reports: the `code` of the
error of `POST /v1/tx`, and part of the message of `sendrawtransaction`.

## 3. The numbers

| Constant | Default | Meaning |
|---|---:|---|
| `ECONOMY_RATE` | 1 qubit per 1,000 bytes | eligible payments through half the template capacity |
| `STANDARD_RATE` | 10 qubits per 1,000 bytes | eligible payments through full template capacity |
| `MIN_RELAY_FEE_PER_KB` | 1,000 qubits per 1,000 bytes | legacy rate and replacement increment |
| `MAX_ADAPTIVE_OUTPUTS` | 1,001 | PAY outputs including change |
| `FRAME_BYTES` | 4 | length prefix counted toward template capacity |
| `SINGLE_SIGNER_INPUT_BYTES` | 37,156 bytes | what one single-signer input adds to a transaction |
| `DUST_THRESHOLD` | 37,156 qubit | least value of a PAY output |
| `MAX_POOL_BYTES` | 1,073,741,824 bytes (1 GiB; `--max-mempool`) | transactions held |
| `EXPIRY_SECS` | 259,200 s (72 hours) | age at which a transaction is dropped |
| `MAX_CHAIN_DEPTH` | 8 | longest chain of unconfirmed transactions |
| `MAX_REPLACED` | 100 | transactions one replacement may evict |
| `INVALID_SIGNATURE_BAN_AFTER` | 3 | invalid signatures before a peer is banned locally |
| `INVALID_SIGNATURE_BAN` | 3,600 s | how long that local ban lasts |
| peer transaction verifications at once | 4 | bounded concurrency, all peers together |
| transactions of one peer waiting to be verified | 16 | more are dropped unverified |
| `Tx` messages per peer | 120 per minute, burst 60 | more are dropped unread |
| stem embargo | 20 s | how long a local transaction is known to one peer only |

### 3.1 Adaptive admission for ordinary payments

For a signed transaction of `S` bytes, the minimum fee in qubits is
`ceil(S × rate / 1,000)`. Use integer arithmetic and round once for the
whole transaction. The actual fee is the value of all inputs less all
outputs, including change.

To qualify for a rate below 1,000, every spent output must be a PAY.
Each input must reveal the canonical single-owner policy for its one
signing key and have exactly one authorization with `SIGHASH_ALL`.
All outputs must be PAY, with at most 1,001 including change. A payment
to the address resolved from a Q-ID can qualify. A name operation,
a DATA output, a custom input policy or a larger output count requires the
legacy rate. The whole fee, including any required name fee, counts toward
the floor.

Let `U` be the sum of the signed sizes of **all** transactions in this
node's pool plus four bytes per transaction. Let `L` be the smaller of
the configured pool byte limit and the transaction room in a block
template after reserving the header and 256 shares. With the default
limits, `L = 4,117,196` bytes. Count the candidate too, using
`P = U + S + 4`. The four-byte length prefix affects only the space
calculation.

| Projected use | Minimum rate, qubits per 1,000 bytes | Fee on 37,244 bytes |
|---|---:|---:|
| `P ≤ floor(L / 2)` (up to 2,058,598 bytes) | 1 · Economy | 38 qubits |
| `floor(L / 2) < P ≤ L` | 10 · Standard | 373 qubits |
| `P > L`, legacy mode or ineligible payment | 1,000 · Compatible | 37,244 qubits |

For example, the measured 40,000-qubit payment with one input, one
recipient and change uses 37,244 signed bytes. At `U = 2,021,350` it
fits Economy exactly. One more queued byte raises its minimum to Standard.
The smallest payment without change uses 37,203 bytes and can still
qualify at that same queue depth. A quote for the smallest payment alone
cannot establish eligibility for a larger one.

Lower admission fees reduce the cost of filling spare space. Verification,
bandwidth and storage costs remain. The discount applies to a bounded
amount of **local queued space** shared by all senders. Every entry,
including a full-rate transaction, counts. The node rechecks admission
after concurrent changes, and a discounted transaction cannot force an
eviction to fit the pool cap. A newly cleared queue makes space available
again. There is no global quota, guarantee against sustained traffic or
reservation of space in a miner's block. Dust, replacement, expiry,
verification and peer limits remain in force.

### 3.2 Dust threshold for PAY outputs

    DUST_THRESHOLD = SINGLE_SIGNER_INPUT_BYTES * MIN_RELAY_FEE_PER_KB / 1,000
                   = 37,156 * 1,000 / 1,000 = 37,156 qubit      (0.00037156 QBQ)

Through 1.0.1 the threshold was three times this (111,468 qubits).
Version 1.0.2 lowered it so payments of 0.001 QBQ could relay. Check the
node's `dust_threshold` in `/v1/fee` before creating a small output.
Older nodes and other peers can still apply higher limits.

`SINGLE_SIGNER_INPUT_BYTES` is the outpoint (36 bytes), the witness header
(2-byte policy length, a 37-byte single-owner policy, the branch, the
preimage flag and the authorization count) and one authorization (37,078
bytes).

Dust remains tied to the legacy cost of spending one standard input.
This discourages creation of tiny long-lived entries in the unspent-output
set even when today's relay price is low. It applies to each PAY output,
including change. Wallets may require a higher economical change amount
and must disclose any remainder added to the fee. NAME_COMMIT and NAME
outputs are exempt. DATA outputs carry no value and never enter the
unspent-output set.

### 3.3 Pool size: 1 GiB, lowest fee rate evicted first

When the pool holds more than `MAX_POOL_BYTES` of transactions, the entry
with the lowest fee rate is removed together with everything that builds on
it, until the pool fits. Among equal rates the newest goes first. A new
transaction that would itself be the one evicted is refused.

Rationale. The pool must be bounded or it is a memory exhaustion attack.
An ordinary transaction is about 37,250 bytes, so upstream's 256 MiB held
only about 7,200 of them, a little over an hour of full blocks. 1 GiB holds
about 28,800, four hours; a deeper backlog is better expressed as a rising
fee than as memory. Evicting by fee rate keeps what miners would choose
first. `--max-mempool <MiB>` (64 to 16384, environment `QUBIQOIN_MAX_MEMPOOL`)
sets another bound, lower for a small computer, higher for a node that
serves an exchange; `getmempoolinfo` reports it as `maxmempool`.

### 3.4 Expiry: 72 hours

A transaction that has been in the pool for 72 hours is dropped, with what
builds on it. Rationale: a transaction that was not mined in three days at
the rate it pays is not going to be; its sender can replace it (section 4)
or send it again. Without expiry, a pool at its size limit would be held by
old low-fee transactions that newer ones must outbid one by one.

### 3.5 Unconfirmed chains: depth 8

A transaction's depth is 1 if all its inputs are confirmed, otherwise one
more than the deepest unconfirmed transaction it spends from. Depth 9 is
refused.

Rationale. Every link of a chain must be re-validated when the tip changes
and evicted together when an ancestor leaves, so long chains make both
costly, and they let one sender occupy a pool cheaply. With 37 kB per
input, eight links are already about 300 kB of the next block. A wallet
that needs more waits for a confirmation.

### 3.6 Templates: highest fee rate first

`POST /v1/mining/template` builds a block with `qubiqoin-core` from the
pool: entries in order of fee rate (fee divided by size, compared exactly
in integers), each preceded by the unconfirmed transactions it spends from,
within the 4 MiB block limit after the header and a full set of 256 shares.
A transaction that no longer validates on top of the ones before it is left
out by the core. There is no priority other than fee rate and no
per-address or per-miner preference.

## 4. Replacement by fee (full RBF)

Every transaction is replaceable; there is no opt-in flag. A transaction
that conflicts with one or more pool transactions replaces them when all of
these hold:

1. It pays a **strictly higher fee rate** than each transaction it directly
   conflicts with (`replacement_fee_rate`).
2. Its **absolute fee** is at least the sum of the fees of everything it
   evicts (the conflicting transactions and all their descendants) **plus
   the legacy increment for its own size** (`replacement_fee`). That
   increment stays at 1,000 qubits per 1,000 bytes even in an empty
   adaptive pool. Replacing a 38-qubit payment with a 37,244-byte
   transaction that displaces only that payment requires at least 37,282
   qubits and must also pass the rate test.
3. It evicts at most `MAX_REPLACED` (100) transactions
   (`too_many_replacements`).
4. It does not spend an output of a transaction it replaces (`conflict`).

Rationale. Rule 1 makes the replacement better for a miner per byte. Rule 2
makes it better in total and makes every relay of a replacement pay for its
own bandwidth, so replacing in a loop is not a free way to make the network
carry data. Rule 3 bounds the work of one message. There is no opt-in flag
because a flag only helps those who rely on unconfirmed transactions, which
nobody should: an unconfirmed transaction is never final.

### Name-operation conflicts

Two pool transactions that carry a NAME output for the same name conflict
unless one builds on the other (an update that spends a pending
registration's output is a chain, not a conflict). In particular, **two
unconfirmed registrations of one name are in conflict, and the one with the
higher fee rate is kept**, under the same four rules as above. Without this
the pool would hold two transactions of which only one can ever be mined.

Both registrations may be perfectly valid (each has its own pre-commitment,
at least two blocks old); the miner of the next block decides, and policy
only predicts that a miner prefers the higher fee.

## 5. Signature verification and peers

Verifying one PQ-DUAL-v1 authorization costs 2 to 4 ms of CPU, and an
invalid one costs the same as a valid one. So:

- Signatures are verified last, after every cheap check, on a worker
  thread, never on the network loop.
- At most 4 verifications of peers' transactions run at once, and at most 4
  of transactions from the node's own API (separately, so peers cannot
  crowd out the local wallet). At most 16 transactions of one peer wait;
  further ones are dropped unverified. `Tx` messages beyond 120 per minute
  from one peer are dropped unread.
- A transaction whose signature failed is remembered by its **wtxid** (the
  hash that covers the signatures; a txid could be poisoned by attaching a
  bad signature to a good transaction), so the same bytes cost nothing a
  second time.
- Each invalid signature from a connection is scored (20 misbehaviour
  points). After **three** on one connection the node bans the peer's
  address **locally** for one hour.

That ban is this node's private decision, made from what the peer did on
this node's own connection, kept in memory only and gone after a restart.
It is never sent to anyone and no message exists that could carry it
(`docs/spec/p2p.md` section 2). An honest node never relays a transaction
whose signatures it did not verify, so an honest peer does not accumulate
these.

A transaction that is refused for any other reason (fee, dust, conflict,
missing inputs) is not held against the peer that sent it: nodes have
different pools and different tips.

## 6. Relay

- A transaction accepted from a peer is announced (`Inv`) to all other
  peers.
- A transaction submitted to this node's API is announced to **one** random
  peer first (stem), and to everyone after a 20-second embargo (fluff), as
  upstream does. This makes the first node to announce a transaction a
  worse guess for its origin; it is not anonymity.
- Unconfirmed transactions are not persisted: a restarted node starts with
  an empty pool.
- There is no orphan pool: a transaction whose parent this node has not
  seen is refused (`missing_inputs`) and must be offered again after its
  parent.

### After a new block and after a reorganization

When the tip changes the pool is rebuilt against the new chain state:
every pool transaction is checked again for the next block, in order of
arrival, so one that was mined, conflicts with the new chain, or builds on
something that left, is dropped. After a reorganization the transactions of
the disconnected blocks are offered to the pool first (their signatures
were verified when their blocks were validated); those still valid on the
new chain return to the pool, those that conflict with it are dropped.

An exact entry retained from this node's verified pool keeps its admission
price when the queue fills. The node still checks spendability, conflicts,
limits and all other rules. Disconnected transactions are fresh candidates.
For discounts the node reserves the prior pool's framed bytes while
evaluating them. A discounted disconnected transaction cannot replace a
spend of an input reserved by the old pool. This prevents repeated
reorganizations from opening a fresh block of discounted capacity or
bypassing replacement costs.

How a node comes to reorganize (hash-first download, proof by headers for a
branch of low-difficulty blocks, the bounds on what is stored) is specified
in `sync.md`; there is no limit on the depth, and the rule above holds for
a reorganization of any depth (tested with 1,001 disconnected blocks).

## 7. For comparison: the consensus limits

These are **not** policy; they are in `docs/spec/consensus-v1.md` and are
committed by the genesis block.

| Limit | Value |
|---|---:|
| Block size | 4,194,304 bytes |
| Transaction size | 1,048,576 bytes |
| Name fee, 3 / 4 / 5 or more characters | 50 / 10 / 1 QBQ |
| Minimum fee of an ordinary transaction | 0 |
| Minimum output value | 0 |
| Depth of spending within one block | unlimited |

## 8. Fee estimates

The top-level `GET /v1/fee` fields and `estimatesmartfee` retain legacy
pricing. A target that fits the current queue returns the legacy minimum.
Otherwise the estimate is at least that minimum and one rate unit above
the integer fee rate at the backlog cutoff. The REST targets are one, six
and 1,440 blocks.

Adaptive nodes also return an `adaptive` object on `GET /v1/fee` and
`getmempoolinfo`. Its tier, floor and estimates assume a 37,203-byte
ordinary payment. Below the legacy floor all three adaptive estimates equal
that floor. Under pressure they follow the legacy estimates. See the
[API fields](api.md) and recalculate section 3.1 for the actual payment.
These observations are local and transient. A peer or miner with a fuller
queue or older software can refuse relay. Refresh before authorizing and
submitting. If the selected rate no longer qualifies, obtain a new review
before paying more.
