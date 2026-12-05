# Scaling QUBIQOIN without large nodes or weaker signatures

Status: a plan, decided by the project on 2026-12-05. Nothing in sections 4
to 7 is implemented. Section 2 lists what exists today, checked against the
code on that date. Every number below is a calculation from the consensus
limits, not a measurement of a loaded network, unless it says "measured".

Two requirements bound every step:

- **Both post-quantum signatures stay.** Every input is authorized by
  ML-DSA-87 and SLH-DSA-SHAKE-256s (PQ-DUAL-v1), and every node that accepts
  a block checks both. No step trades either away.
- **An ordinary computer can run a DNA.** A plan that needs data-centre
  storage to verify the chain is not acceptable, because it would leave the
  network to the owners of large servers.

## 1. Where the bytes go

An ordinary payment (one input, a payment and change) is 37,244 bytes:

| Part | Bytes |
|---|---:|
| Version, counts | 6 |
| The spent output (outpoint) | 36 |
| Two PAY outputs, 41 each | 82 |
| **The transaction without its authorization** | **124** |
| Authorization: policy, one ML-DSA-87 and one SLH-DSA-SHAKE-256s signature with their public keys | 37,120 |
| **Total** | **37,244** |

99.7 % of a transaction is signature material. It is needed once: when a
DNA checks the transaction. After the block is checked and buried, keeping
the signatures adds no security to the DNA that checked them.

Capacity of one 60-second block (`MAX_BLOCK_BYTES`, `docs/spec/consensus-v1.md`
section 8.5; header and shares left out):

| Block | Ordinary payments per block | Per day (1,440 blocks) |
|---|---:|---:|
| 4 MiB (today) | 112 | 161,280 |
| 8 MiB | 225 | 324,000 |
| 16 MiB | 450 | 648,000 |

A payment to many recipients costs 41 bytes per further recipient, so one
transaction can pay thousands of people; the table counts transactions, not
recipients.

## 2. What exists today (checked 2026-12-05)

- **Batching**: `sendmany` in `qubiqoin-walletd`; one input, many outputs.
- **Parallel verification**: `qubiqoin-core` checks the authorizations of a
  transaction and the transactions of a block on all cores (`rayon`).
  Measured: one PQ-DUAL check 2.3 ms on a fast core, 4.1 ms on a slow one
  (`docs/benchmarks/pq-dual-v1/README.md`).
- **DNA modes**: full, archive and pruned (`--mode`, `--prune-keep`), and a
  light client (`qubiqoin-light`, the wallet daemon's `--mode light`) that
  checks headers, proof of work, filters and inclusion proofs.
- **The pieces payment channels need, in consensus**: k-of-n policies of up
  to 16 keys and 8 branches, hash locks (SHA-256 preimage), absolute locks
  (`after_height`, `after_time`) and relative locks (`older`)
  (`docs/spec/consensus-v1.md`, policies); and a `txid` that does not cover
  the authorization (the block commits to `wtxid`s in a separate
  `witness_root`), so a transaction signed in advance cannot be changed
  under its id.
- **The relay queue**: 1 GiB by default (`--max-mempool`), about 28,800
  ordinary transactions or four hours of full 4 MiB blocks; the lowest fee
  rate is dropped first, and replace-by-fee raises a fee later.

Not present: dropping verified signatures, compact block relay, one
authorization for several inputs, payment channels.

## 3. The order

| Step | Kind of change | Condition |
|---|---|---|
| 4. Verified-history DNA, compact blocks, light wallet by default | DNA software only; no consensus change | after the launch |
| 5. Larger blocks and one authorization per key | consensus upgrade at a height announced in advance, delivered by the automatic update | step 4 released; blocks more than half full for weeks |
| 6. Payment channels, then a payment network | a protocol beside the chain; no consensus change | can start after the launch |
| 7. Aggregated proofs, state proofs | research | none |

## 4. DNA software only

### 4.1 A verified-history DNA

A DNA that has checked a block keeps the block's transactions without their
authorizations and its headers, and drops the authorizations and the shares
once the block is buried (for example 2,880 blocks, two days, as the pruned
mode's minimum). Shares (up to 256 headers of 300 bytes, 77 KB per block)
are needed for the same reason as signatures: to check the rewards of the
block once.

What it keeps per year with every block full:

| Block | Transactions without authorization | Full history with authorizations (archive DNA) |
|---|---:|---:|
| 4 MiB | 7.3 GB | 2.2 TB |
| 16 MiB | 29 GB | 8.8 TB |

It verifies every signature it receives, with both algorithms, exactly as a
full DNA does today. It can serve new blocks, transactions, headers and the
history without authorizations; it cannot serve old blocks in full, as a
pruned DNA cannot. A few archive DNAs (the project's, explorers', exchanges')
keep and serve everything.

The cost that remains is the first synchronization of a new DNA, which must
download the history with its authorizations once to check them. Options,
in the order the project prefers them:

1. Download and check everything, then drop it (full security; time and
   bandwidth grow with the chain).
2. A "checked up to" block hash shipped in each signed release, below which
   signatures are not checked again (what Bitcoin Core does by default with
   `assumevalid`; trusts the release and the proof of work for old blocks).
3. Section 7.2.

### 4.2 Compact block relay

Today a block travels in full even though its peers already hold almost all
of its transactions. Sending the header with short transaction ids and only
the missing transactions (as Bitcoin's BIP 152) halves a DNA's traffic and
lets a block reach the network in about the time of one round trip. Needed
before section 5.

### 4.3 The light client as the ordinary wallet's default

The desktop wallet runs a DNA. For a user who does not want to run one, the
light mode checks headers, proof of work and inclusion proofs itself and
stores megabytes, not gigabytes. Miners use a pruned or verified-history
DNA; explorers and the project use archive DNAs.

## 5. Consensus upgrades

### 5.1 Larger blocks

Only after section 4 is released, and only when blocks are more than half
full for weeks. At 16 MiB, per block: 450 ordinary payments; checking them
takes 1.0 to 1.9 s of processor time, 0.13 to 0.23 s on 8 cores; the block
is about 2.2 Mbit/s of traffic averaged over its minute (compact relay
removes most of the repeat). A verified-history DNA stores about 29 GB a
year. The limit is raised at a height announced in a signed mandatory
release, so every DNA that updates itself switches at the same block.

### 5.2 One authorization for several inputs of the same policy

A wallet with many coins under one address now pays 37,120 bytes for each
coin it spends. If every input of a transaction that spends outputs with the
same policy may point to one authorization, consolidating 28 coins costs one
authorization instead of 28, and exchanges and mining pools gather their
coins for about 1/28 of the bytes. The authorization signs the whole
transaction, all inputs included, so the security of the key is unchanged;
the rule would apply only with the signature flag that covers every input.
It rewards using an address more than once, which costs privacy; the wallet
would offer it for consolidation only.

## 6. Payment channels: instant payments

A block every 60 seconds gives a first confirmation in about a minute. For
an instant payment two parties open a channel with one transaction, pay each
other any number of times off the chain, and close it with one more. The
pieces exist in consensus (section 2), so no consensus change is needed:

- **Funding**: an output under a 2-of-2 policy of the two parties' PQ-DUAL
  keys.
- **Each state**: two commitment transactions signed in advance. A party's
  own output has two branches: its owner after a relative lock (`older`,
  for example 1,440 blocks), or the other party at once with the preimage of
  a hash lock. When a state is replaced, its owner hands over that preimage.
  A party that closes with an old state loses that output to the other.
- **Routing** later: outputs with a hash lock for the recipient and an
  absolute lock for the refund (the HTLC template), as the Lightning
  Network does.
- **Watchtowers**: a party that is offline longer than the relative lock
  needs a service that answers an old state for it.

The cost that is particular to QUBIQOIN: producing one PQ-DUAL signature
took about 1.7 s on the development host (measured; nearly all of it
SLH-DSA-SHAKE-256s), and each state needs signatures from both parties, so a
payment in a channel takes a few seconds, not milliseconds. Signing in
parallel and a faster-signing parameter set for channel keys are research
for this step; a second parameter set would be a consensus upgrade.

The first deliverable is a direct channel between a shop and a customer; a
routed network follows. Bitcoin's Lightning Network took years to mature;
this is months of work at least, with its own audit.

## 7. Research

### 7.1 Many signatures, one proof

A hash-based proof (a STARK) that every authorization of a block is valid
could replace the block's authorizations with one proof of a few hundred
kilobytes. Both signature checks would happen inside the proof; the proof's
soundness rests on hash functions, which stay secure against quantum
computers. This is the largest possible gain and the least mature: proof
sizes, the time to make a proof for 450 signatures each minute, and an
independent review are all open.

### 7.2 State proofs for synchronization

A commitment to the set of unspent outputs in the headers would let a new
DNA start from a proven state instead of the whole history. It is a
consensus change and needs its own specification.
