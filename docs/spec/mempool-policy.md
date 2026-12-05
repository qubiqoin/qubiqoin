# QUBIQOIN mempool and relay policy

Status: implemented in `apps/qubiqoind` (`src/mempool.rs`, `src/node.rs`,
`src/mining.rs`). Where this text and the code disagree, that is a bug to be
reported.

## 1. Policy is not consensus

Everything in this document is **policy**: what one node is willing to keep
in its memory pool, relay to its peers and put into the block templates it
hands to miners. None of it decides whether a block is valid.

- A block may contain transactions that this policy would refuse (a payment
  of one qubit, a fee of zero, a chain of twenty transactions). Such a block
  is valid if it follows `docs/spec/consensus-v1.md`, and every node accepts
  it.
- A node operator may change these numbers. Doing so cannot split the chain;
  at worst the node relays or mines differently from its neighbours.
- No number here is committed by the genesis block. The consensus limits
  that are (block size, transaction size, name fees) are listed in section 7
  only so that the two are not confused.

The constants live in one place, `mempool::Policy`, with the defaults below.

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
| `MIN_RELAY_FEE_PER_KB` | 1,000 qubit per 1,000 bytes | least fee rate relayed and mined |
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

### 3.1 Minimum relay fee: 1,000 qubit per 1,000 bytes

    min_fee(size) = ceil(size * 1,000 / 1,000) qubit      (one qubit per byte, rounded up)

Rationale. A transaction costs every node bandwidth, storage and, above all,
signature verification: one PQ-DUAL-v1 authorization is 37,078 bytes and
takes 2 to 4 ms to verify. A fee floor makes filling blocks and pools with
junk cost money. One qubit per byte makes an ordinary single-input payment
(about 37,250 bytes) cost about 0.00037 QBQ, and a full 4 MiB block of them
about 0.042 QBQ. The number is deliberately a round, easily stated rate; it
is a starting point to be revisited with real traffic, and it can be
because it is not consensus.

The whole fee counts, including the part that consensus requires as a name
fee (section 7): a registration that pays its 1 QBQ name fee is far above
the relay floor.

### 3.2 Dust threshold: 37,156 qubit, PAY outputs only

    DUST_THRESHOLD = SINGLE_SIGNER_INPUT_BYTES * MIN_RELAY_FEE_PER_KB / 1,000
                   = 37,156 * 1,000 / 1,000 = 37,156 qubit      (0.00037156 QBQ)

Until 1.0.1 the threshold was three times this (111,468 qubit); 1.0.2 lowered
it so that payments of 0.001 QBQ relay. A wallet uses the larger of this
value and the `dust_threshold` its node reports in `/v1/fee`, so that it
never signs what an older node refuses.

`SINGLE_SIGNER_INPUT_BYTES` is the outpoint (36 bytes), the witness header
(2-byte policy length, a 37-byte single-owner policy, the branch, the
preimage flag and the authorization count) and one authorization (37,078
bytes).

Rationale. An output worth less than the fee needed to spend it will never
be spent, and stays in every node's unspent-output set forever. Bitcoin uses
a margin of three for the same purpose; QUBIQOIN uses the break-even point
itself, because its inputs are so large that a factor of three made ordinary
small payments impossible. Both this threshold and the minimum relay fee are
relay policy, not consensus: a later release can lower them together if a
qubit becomes worth more. A wallet must not create change below the
threshold.

Only PAY outputs are checked. NAME_COMMIT and NAME outputs exist to carry a
name, not value, and commonly hold a small amount; DATA outputs hold none
and never enter the unspent-output set. Consensus allows an output value of
zero.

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
   the minimum relay fee for its own size** (`replacement_fee`).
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

`GET /v1/fee` and `estimatesmartfee` report the minimum relay fee while the
pool fits into the requested number of blocks, otherwise one qubit per
1,000 bytes above the rate at that depth of the backlog. They are read from
the node's own pool at that moment, not from history, and are estimates:
fees are a market.
