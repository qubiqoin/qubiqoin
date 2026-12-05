# QUBIQOIN light-client protocol, version 1

Status: **DRAFT.** This describes what a light client (a light wallet, a
"light DNA") verifies, in what order, and what each step proves. It is not
consensus: it changes no rule of `consensus-v1.md`, it only uses them.

The implementation is `crates/qubiqoin-light`. It contains no network code:
where data comes from is a `Source` (section 2), implemented by the wallet.

Derived from Genoryn Krypton's light client (`krypton-light`, upstream
`docs/spec/light-client.md`). Kept: header verification, the FlyClient-style
sampled proof, the memory of the most verified work. Removed with the shielded
system: compact blocks of notes and nullifiers, the note-tree frontier, private
witnesses, trial decryption. New: compact filters, Merkle inclusion proofs,
payout verification, local signature checks, Q-ID name resolution.

## 1. The rule this protocol is built on

**A light client never trusts a server for validity, only for availability.**
A server can refuse to answer, and can show an old or a partial view. It must
not be able to make the client believe something false.

Two things a light client believes without checking them itself:

1. **Its own genesis block.** It is computed from the network parameters
   compiled into the software (`consensus-v1.md` section 13), never received.
2. **That a block with valid proof of work on the heaviest chain is a valid
   block.** A light client holds no set of unspent outputs and validates no
   transaction. For "this transaction was valid", "this filter lists the right
   elements" and "these payouts are the right ones" it relies on the miners who
   built on the block and the full nodes that would have refused it. Section 9
   says exactly where this assumption is used.

Everything else is verified, and section 9 lists what each verification
proves.

## 2. Sources

A `Source` answers these requests. The right column is the node API route it
corresponds to (`api.md`).

| Request | Answer | API |
|---|---|---|
| `tip()` | height and hash of the source's best block. A claim | `GET /v1/info` |
| `headers(from, count)` | up to `count` consecutive headers of its best chain | `GET /v1/headers?from=&count=` |
| `flyclient(heights)` | a sampled proof of its tip (section 5) | `GET /v1/flyclient` |
| `mmr_proof(height, tip)` | MMR inclusion proof of one block under a tip | `GET /v1/mmrproof?height=&tip=` |
| `filters(from, count)` | compact filters of consecutive blocks | `GET /v1/filters?from=&count=` |
| `block(height)` | one serialized block | `GET /v1/rawblock/{height}` |
| `tx_proof(txid)` | a confirmed transaction with its inclusion proof (section 7) | **not in `api.md` yet** |
| `payouts(height)` | the reward payouts of a block | `GET /v1/block/{height}`, field `payouts` |
| `name(name)` | the current record of a name. A claim | `GET /v1/name/{name}` |

Open points against `api.md`, recorded here so they are decided and not
assumed:

- `api.md` names `GET /v1/flyclient` without parameters. The client needs to
  choose the sampled heights itself (a server that chooses them can avoid the
  blocks it faked). This document assumes `GET /v1/flyclient?heights=h1,h2,..`
  returning `{tip, recent, samples: [{header, proof}]}` as in section 5.
- `api.md` has no route that serves a transaction with a Merkle inclusion
  proof. Until one exists a client can fetch the whole block (section 7.3).
  The proof format of section 7.2 is what such a route would return.
- `GET /v1/name/{name}` returns `outpoint`, `registered` and `expiry`; the
  client also needs the height of the block that contains the outpoint's
  transaction (obtainable from `GET /v1/tx/{txid}`).

A source reports a transport failure or a missing object as *unavailable* and
data that fails verification is *invalid*. The difference decides what
happens to the source (section 8).

## 3. Header chain

### 3.1 Every header is verified

Starting from the genesis block, the client verifies **every** header as a
full node does (`consensus-v1.md` section 8.2), with the code the node uses
(`consensus::check_header`):

1. `version & 0xFFFF == 1`;
2. `height == parent.height + 1` and `prev == block_hash(parent)`;
3. `timestamp > mtp`, the median of the last eleven verified timestamps,
   and `timestamp >= parent.timestamp` (rule 2a);
4. `difficulty == next_difficulty(history)`: the value section 8.4 computes
   from the two preceding **verified** headers (the client keeps 91);
5. `mmr_root` equals the header MMR root over all verified blocks before it
   (the client keeps the MMR peaks, so this costs two hashes per header);
6. KryptoHash: `verify(height, pow_hash, nonce, difficulty)`;
7. `timestamp <= now + 300 + 7200`. The extra two hours are tolerance for
   the clock of the user's machine. A header beyond it is *too early*, not
   invalid: it is looked at again later and its source is not blamed.

A header that fails any of 1 to 6 is invalid, the branch it was offered on is
discarded entirely, and its source is dropped.

This is the rule upstream introduced in 1.0.53 after its audit finding L-1
(critical): the light wallet had verified a sampled proof of the tip and then
applied blocks whose proof of work nobody had checked. **A sampled proof alone
is never enough for a header the client relies on.** Section 5.3 shows a fake
chain that passes the sampled proof and is rejected by this rule.

The cost is one KryptoHash verification per header, computed from the epoch
cache (16 MiB with STANDARD parameters) without the dataset, and 300 bytes of
storage. The time per header with STANDARD parameters has not been measured
for this document.

### 3.2 Checkpoints

There is **no checkpoint at launch** (`checkpoint: None` on every network),
and the client starts at the genesis block.

A later release may carry a checkpoint: `{height, hash, difficulty, work}` of
a main-chain block. It is not consensus; it decides which of two valid chains
this release keeps. When one is set:

- a chain verified from genesis must contain the checkpoint block: the header
  at the checkpoint height must have the checkpoint hash;
- headers above the checkpoint with a difficulty below `difficulty / 16` are
  refused (a release is expected to be replaced before the hashrate has
  fallen sixteen-fold);
- the client may start **at** the checkpoint instead of at genesis. It is
  then given the checkpoint header and the 90 headers before it (all of them
  down to genesis if there are fewer), which must link up to the checkpoint
  by their hashes. They only feed rules 3 and 4 for the first headers after
  the checkpoint; their own proof of work is vouched for by the checkpoint.
  On such a chain rule 5 cannot be checked (the earlier blocks are unknown)
  and is skipped; rules 1 to 4, 6 and 7 are checked for every header.

### 3.3 Fork choice and the memory of verified work

The client's chain is the chain with the **most verified work** it has seen,
where work is the sum of the difficulties of all blocks from genesis to the
tip (for a chain from genesis this is what the header MMR commits to; the
client checks they agree).

- A branch replaces the suffix of the current chain after their last common
  block only if the resulting chain has **strictly more** verified work.
  Equal work does not replace: the chain seen first stays.
- The verified work therefore never decreases, in memory or on disk.
- A valid chain with less work is not an error and its source is not
  dropped; it is simply not followed.

**Persistence.** After a run that adopted a heavier chain, and only then, the
client writes its state file: the verified headers and their total work
(layout in `crates/qubiqoin-light/src/state.rs`; written to a temporary file
and renamed). Nothing that is a claim is ever written: there is no encoding
for one. This is upstream finding L-3: upstream once stored the work a tip
*claimed* before its blocks were checked, and a tip that then failed kept the
wallet away from honest nodes for hours.

On start the file is loaded and the client refuses, from then on, any chain
that does not carry more work than the stored one. Loading checks the
checksum, the network, every link between the stored headers and that the
stored work is the work of the stored headers. It does not repeat the proof
of work by default: the file is trusted like the wallet file beside it, and
whoever can rewrite it can do worse. A full re-verification of every stored
header is available (`state::decode` with a clock).

### 3.4 Synchronisation

For each source that has not been dropped:

1. Ask for its tip. A tip that is already on the client's chain needs no
   further proof (the source agrees with the client, or is behind it).
2. Optional, on by default: ask for a sampled proof of that tip (section 5)
   and verify it. The proof must be for **exactly the tip the source
   reported**, and the result is the total work the source claims.
3. Order the sources by claimed work, heaviest first. Skip a source whose
   claim does not exceed the client's verified work.
4. Find the last block the source's chain shares with the client's (compare
   hashes at a few heights, stepping back in doubling strides and then
   bisecting), download every header after it in batches of at most 2000,
   and verify each (section 3.1) on a branch.
5. Adopt the branch if it has strictly more verified work (section 3.3).

Step 2 changes the order and the cost of a run and never what is accepted:
with it off, every source's headers are downloaded and verified.

A download that breaks off (the source stops answering) keeps the headers
verified so far if they already amount to more work than the current chain:
each of them passed every check, and a long first synchronisation can resume.
A download that hits an invalid header keeps nothing.

**Confirmations** of a block are `verified_tip_height - height + 1`, counted
from the client's verified tip and never from a height a source names
(upstream finding L-4). A block the client has not verified has no
confirmations.

## 4. Header MMR

As `consensus-v1.md` section 8.2.1. The header at height `h` commits, in
`mmr_root`, to the MMR over blocks `0..h-1`; every node of the MMR hashes the
work beneath it. An inclusion proof of block `i` against a header at height
`t > i` therefore proves both that the block is the `i`-th block of that
chain and how much work the chain has before block `i` and in total.

A proof is `{leaves, leaf_index, siblings, peaks, peak_index}`; nodes are
`hash [32] || work u128` (48 bytes, hex in JSON). Verification
(`mmr::verify_work`) checks the shape against `leaves` first, recomputes the
peak, bags the peaks and compares the root. Any altered work value changes a
hash on the way and the proof fails. Work sums saturate at `2^128 - 1`.

## 5. Sampled proofs of a tip (FlyClient-style)

### 5.1 What they are used for

**Only to compare the total work that candidate chains claim, before their
headers are downloaded.** The result of verifying one is a *work claim*
`{tip_height, tip_hash, total_work}`. It orders sources and lets the client
skip a source that claims no more than the client has verified. It is never
stored and never stands in for a header.

### 5.2 The proof and its checks

The client draws 48 sample heights below the tip with a density that grows
toward the tip (`x = 1 - delta^u`, `delta = 1 / tip_height`, `u` uniform),
from a seed the server cannot predict, adds height 0 and, when the release
has one, the checkpoint height. The server answers with

    { tip: Header,
      recent: Header[],                 the headers just before the tip, oldest first
      samples: [ { header: Header, proof: MmrProof } ] }

and the client checks, rejecting on the first failure:

1. the tip is the tip the source reported (same height, same hash). This is
   checked before anything else: a server that names a far greater height
   than the tip it proves would have almost every sample fall away;
2. the tip's proof of work, and with a checkpoint that the tip is above it
   and not below the difficulty floor;
3. `recent` holds at least `min(91, tip_height)` headers and at most 64 more;
4. no header in `recent`, nor the tip, is dated more than 300 + 7200 seconds
   after the client's clock;
5. samples: no more than requested, none that was not requested, none twice;
   each has a proof of the shape `leaves = tip_height`, `leaf_index =
   height`; the sample at height 0 hashes to the client's own genesis block,
   every other one has valid proof of work for its own difficulty; each is
   in the tip's MMR; all proofs name the same total work; with a checkpoint,
   the sample at its height has its hash, and every sample above it respects
   the difficulty floor;
6. every requested height was proven, the genesis block included;
7. `recent` followed by the tip link by hash and height and each has valid
   proof of work, and none is dated before its parent; a header with the 91
   headers before it inside the window has the difficulty of section 8.4,
   and one with 11 before it is dated after their median (both for every
   header when the window starts at genesis);
8. with a checkpoint: the work between it and the tip, as the MMR states it,
   is at least `blocks * difficulty / 16`.

The claimed total work is the MMR total (all blocks before the tip) plus the
tip's difficulty.

### 5.3 Why this is not enough for headers

A sample is checked for proof of work **at the difficulty its own header
states**. Whether that difficulty is the one the rule demands can only be
known from the headers before it, which a sample does not come with.

So this chain passes every check of 5.2, for any choice of samples: an honest
prefix, then headers with correct links, correct MMR roots, difficulty 1 and
any nonce (every hash meets difficulty 1), ending in a tip whose difficulty is
what section 8.4 gives after such headers (1 on devnet when they are 60
seconds apart). It costs next to nothing to
produce. It is rejected at its first made-up header by rule 4 of section 3.1
("wrong difficulty"), and that is why every header is verified.

The regression test
`l1_a_chain_with_the_wrong_difficulty_is_rejected_though_its_sampled_proof_passes`
builds exactly this chain, shows that its sampled proof verifies for twenty
different seeds, and requires the client to reject it.

## 6. Compact filters

One filter per block, committed by `filter_hash` (`consensus-v1.md` section
11). For a verified header and served filter bytes:

1. refuse more than 1 MiB (no block's filter is that large);
2. `H("Qubiqoin/filter/v1", bytes) == header.filter_hash`;
3. decode strictly (count, Golomb-Rice values, zero padding, no trailing
   bytes).

A wallet tests its elements against the decoded filter with the key derived
from `header.prev` and `header.height`:

- a **policy commitment** (an address) matches blocks that create an output
  for it, spend an output of it, pay it a reward, or name it as the target
  of a NAME output;
- a **name hash** `H("Qubiqoin/qid/name/v1", name)` matches blocks that
  create a NAME output for the name.

No match is certain. A match may be a false positive, about one in 784,931
per element tested; the block decides.

The filter is fetched by height, for every height, so the server does not
learn which addresses the wallet owns. Fetching a block because its filter
matched tells the server that this block interests the wallet.

## 7. Transactions, blocks and payouts

### 7.1 The Merkle tree

`tx_root` and `witness_root` are roots of the tree of `consensus-v1.md`
section 8.5: pairs are combined left to right with `HP(T + "/node", l, r)`;
**an unpaired last node is promoted unchanged, never duplicated**;
`root = HP(T, r, u64(leaf count))`. `T = "Qubiqoin/txroot"` over `txid`s
gives `tx_root`; the same construction with `T = "Qubiqoin/witnessroot"` over
`wtxid`s gives `witness_root`.

### 7.2 Inclusion proof

    InclusionProof = leaf_count u64 || index u64 || n u8 || Hash32[n]

(JSON: `{leaf_count, index, siblings: [hex]}`.) The siblings run from the leaf
level upwards; a level at which the path node is the promoted last node has
no entry.

Verification, for a leaf `x`:

    require 1 <= leaf_count <= 79,137, index < leaf_count, n <= 17
    width = leaf_count; i = index; acc = x
    while width > 1:
        if not (width is odd and i == width - 1):       # not promoted
            s = next sibling (fail if none is left)
            acc = HP(T + "/node", acc, s)  if i is even
                  HP(T + "/node", s, acc)  if i is odd
        i = i / 2;  width = (width + 1) / 2
    fail if a sibling is left over
    root = HP(T, acc, u64(leaf_count))

Because the root commits to `leaf_count`, the count and the index fix which
levels have a sibling and on which side. A proof with a sibling too many or
too few is rejected by shape, and an inner node cannot be passed off as a
leaf. 79,137 is the most transactions a 4 MiB block can hold.

A transaction is proven to be in a block by: decoding it strictly, computing
its `txid`, and verifying a proof of that `txid` against the verified header's
`tx_root`.

**The witnesses are not covered by this.** `txid` hashes inputs and outputs
only, so the same proof passes for the transaction served with any other
witness bytes. A client that needs the witnesses to be the ones in the block
(to check signatures itself) also verifies a proof of the `wtxid` against
`witness_root`, at the same index.

### 7.3 Whole blocks

A served block is the block of a verified header when it decodes strictly,
its header equals the verified one, and `tx_root`, `witness_root` and
`share_root` recomputed from its body equal the header's. This proves every
transaction of the block, witnesses included, and their order.

### 7.4 Payouts

Reward outputs are not created by transactions. The payouts of a block are
`(owner, value)` pairs committed by `payout_digest`; a served list is right
when it has at most 64 entries and hashes to the header's `payout_digest`.
Payout `j` creates the output at
`( HP("Qubiqoin/payout/v1", header.prev, u64(height)), j )`, spendable from
`height + maturity`.

### 7.5 Checking signatures on the device

Optional. Given a transaction and, for each input, the output it spends
**proven to exist** (by 7.2 or 7.3 for a transaction output, by 7.4 for a
reward output), the client runs the consensus transaction check
(`consensus::check_tx`, then every ML-DSA-87 and SLH-DSA signature) with the
height and median-time-past of the including block.

A transaction a server reports as *pending* is shown by a wallet only after
this check, as a transaction of the next block (upstream finding L-5:
pending payments were shown without any check).

A transaction that updates or renews a name needs the record it spends, which
this check does not have unless the caller supplies it; without it such a
transaction is refused rather than passed.

## 8. Several sources

- All sources are asked for their tip; the heaviest fully verified chain
  wins; the report says for each source whether it **agrees** with the result,
  was **adopted**, is **behind**, is on a **lighter fork**, was
  **unavailable** or was **dropped**.
- Data that is checked against a verified header (filters, blocks,
  transactions, payouts) is taken from the first source whose answer
  verifies. One honest source is enough for the data to be right.
- A source that serves data failing verification is **dropped**: not asked
  again for the life of the client object. This is local: nothing is
  reported to anyone, and the next start asks it again.
- A source that cannot answer, serves a valid but lighter chain, or serves a
  header that is only too early, is not dropped.

What verification cannot give is completeness. A single server can show the
heaviest chain *it chooses to show*, and can stay silent about a name record
or a transaction. Asking several independently operated sources is the
defence, and a wallet should say how many agreed.

## 9. Verification levels

What each check proves and does not prove. "Valid block" means the assumption
of section 1, item 2.

| Level | Proves | Does not prove |
|---|---|---|
| **Work claim** (sampled proof, section 5) | The tip and the sampled and recent headers carry proof of work for the difficulty they state, and the tip's MMR commits to the stated total work. | That any unsampled header has the right difficulty or any work. Not used for anything but ordering sources. |
| **Header verified** (section 3.1) | The header is linked to the genesis block through headers that each satisfy every header rule: proof of work at the difficulty the rule demands, timestamps, MMR root. The stated work was done. | That the block's transactions are valid. That this is the heaviest chain in existence (only the heaviest one shown). |
| **Filter verified** (section 6) | The bytes are the filter the header commits to. | That the filter lists the right elements. `filter_hash` is a consensus rule; a full node vouches for the filter's construction by validating the block. A filter that omitted an element would hide a payment or a name operation from a scan. |
| **Transaction included** (section 7.2) | The transaction's inputs and outputs are in that block, at that position. | That its signatures are valid (valid block assumption). That its witnesses are the block's, unless the `witness_root` proof was checked too. **That its outputs are still unspent**: inclusion is a fact about one block. |
| **Block verified** (section 7.3) | These are exactly the transactions, witnesses and shares the header commits to. | That the block is valid: no signature, input, fee or reward was checked. |
| **Payouts verified** (section 7.4) | These are the reward outputs the header commits to, with their outpoints. | That the amounts follow the reward rule (valid block assumption). That they are unspent. |
| **Signatures checked locally** (section 7.5) | The transaction is well formed and authorized under the policies of the given spent outputs, with both PQ-DUAL-v1 signatures of every required participant valid, at the given height. | That the spent outputs are unspent. For a pending transaction: that it will ever be in a block. |
| **Name: `AbsenceClaimed`** | Nothing. No source served a record and no filter was scanned. | That the name is unregistered. |
| **Name: `RecordIncluded`** | The served record's transaction is in a verified block and creates the NAME output for this name with this owner and target. For a registration, its expiry; for an update or renewal, the expiry is derived when the history back to the registration could be proven and is otherwise the server's claim (flagged). | That the record was not superseded later. |
| **Name: `CurrentSinceRecord`** | As above, and no committed filter from the record's block to the answer's height shows a later operation on the name or a spend of the record (every match was fetched and checked). | Operations hidden by an incorrectly built filter (valid block assumption). Validity of the operations themselves. |
| **Name: `FullScan`** | The state derived from every committed filter since the Q-ID open height, with every matching block fetched and checked, without relying on any served record. The only level that shows a name is **not** registered. | Same two exclusions. |

A wallet must show which level an answer has. In particular a balance built
from included transactions is "received in verified blocks", and becomes
"unspent" only as far as the wallet has scanned every later filter for spends
of its own outputs (the commitment of a spent output is a filter element).

## 10. Name resolution

A name's record changes only by a transaction with a NAME output for it
(`consensus-v1.md` section 9), and every such block has the name's hash in
its filter. While a record is live, spending its outpoint without a NAME
output for the name is invalid.

**From a served record** (`GET /v1/name/{name}`):

1. Prove the record's transaction is in the verified block at the height the
   server names (section 7.2, or 7.3 from a server without proofs), and that
   its output at the stated index is a NAME output for this name. Read owner
   and target from it.
2. Lifetime. A registration at height `h` has `registered = h`,
   `expiry = h + PERIOD`; the served values must equal these. For an update
   or renewal the served values must be possible for that transaction; then
   the client follows the spent record back, transaction by transaction, each
   proven included, to the registration, and replays the operations
   (`UPDATE` keeps the expiry, `RENEW` sets `max(expiry, h) + PERIOD`). If the
   result differs from what was served the source is dropped. If a step
   cannot be served the expiry stays a claim and the answer says so.
3. Scan: apply the transactions after the record's own in its block, then for
   every later height up to the answer's height test the verified filter for
   the name's hash and the commitment that owns the current record; fetch and
   verify each matching block and apply its transactions in order.
4. The state at height `h` is `active` if `h <= expiry`, `grace` if
   `h <= expiry + GRACE`, otherwise `available`. A name resolves to its
   target only while active.

A stale record (the name was transferred since) passes step 1 honestly and is
corrected by step 3. A forged record fails step 1 or 2.

**Without a served record**: step 3 from the Q-ID open height with no record
to start from. This is the only way to show that a name is not registered,
and costs one filter per block since then (a wallet that scans every filter
for its own outputs can test the name hashes it cares about at no extra
download).

Asking a server for a name's record tells the server which name the user
looks up. The full scan does not.

## 11. Bounds

A client never asks for more than 2000 headers or 500 filters at once and
rejects an answer with more items than it asked for. It refuses, by size
alone: a filter above 1 MiB, a block above 4 MiB, an inclusion proof with more
than 17 siblings or a leaf count above 79,137, a payout list above 64 entries,
a sampled proof with more samples than requested or more than 64 surplus
recent headers. Proof shapes are checked before any hash is computed. Work
sums saturate. A transport (the wallet's HTTP client) must stop reading an
answer at a fixed size; 64 MiB is ample. (Upstream finding L-7.)

A malformed answer is an error for that answer and costs its source its
place; it does not stop the client (upstream finding L-6, where a malformed
note-tree frontier made the wallet fail at every sync).

## 12. Upstream audit findings carried over

From upstream's `docs/audit/2026-11-26-system-audit-1.0.53.md`. L-2 concerned
shielded note values and has no counterpart here.

| ID | Upstream finding | Here | Regression tests (`crates/qubiqoin-light/tests/light.rs`) |
|---|---|---|---|
| L-1 | A tip proof could check almost nothing, and applied blocks were not checked for proof of work | Sections 3.1, 5.2 item 1, 5.3 | `l1_a_chain_of_unworked_headers_behind_a_valid_tip_is_rejected`, `l1_a_chain_with_the_wrong_difficulty_is_rejected_though_its_sampled_proof_passes`, `l1_a_tip_proof_must_be_for_the_tip_the_source_reported`, `l1_every_header_is_checked_as_a_node_checks_it`; the checkpoint start in `there_is_no_checkpoint_at_launch_and_the_rules_hold_when_one_is_set` |
| L-3 | Claimed work was remembered before it was verified | Section 3.3 | `l3_nothing_is_remembered_from_a_tip_whose_headers_fail`, `a_malicious_source_cannot_lower_the_remembered_work` |
| L-4 | Confirmations were counted from the height the node named | Section 3.4 | `l4_confirmations_count_from_the_verified_tip` |
| L-5 | Pending payments were shown without any check | Section 7.5 | `l5_a_pending_transaction_is_accepted_only_if_it_verifies` |
| L-6 | A malformed frontier stopped the wallet at every sync | Section 11 | `l6_malformed_answers_do_not_stop_the_client` |
| L-7 | Unbounded responses, unchecked shapes, wrapping work sums | Section 11 | `l7_answers_are_bounded_and_work_sums_do_not_wrap` |

## 13. What a light DNA contributes, and what it does not validate

A DNA is a QUBIQOIN node. A light DNA is one that runs this protocol instead
of validating the chain (`p2p.md`: capability bit 3, `LIGHT`: "verifies
headers, serves nothing").

**What it gives its owner.** A view of the chain no single server can
falsify: headers with real, rule-conforming work behind them, payments and
names proven against those headers, and a refusal to move to a chain with
less work than it has seen.

**What it gives the network.** Very little, and it should not be presented as
more:

- It originates its owner's transactions, which full nodes validate and
  relay.
- It appears on the network map as an observed node of kind `Light`.
- It does not serve headers, blocks, filters or proofs to anyone.
- It does not relay blocks or transactions of others.
- It adds nothing to the security of consensus: it cannot detect an invalid
  block, so it cannot refuse one, and a network of light DNAs alone would
  accept whatever miners produced. The count of light DNAs is not a measure
  of decentralisation.

**What it does not validate.** No transaction (unless asked, section 7.5, and
then without knowing whether the inputs are unspent). No signature in a block.
No fee, no reward, no supply. No Q-ID rule. Not that a filter is correctly
built. Not that a block obeys the size and share rules. It checks the header
rules and what headers commit to, and for the rest it follows proof of work.

Running a full DNA is what contributes validation.

## 14. Not specified or not implemented yet

- The HTTP `Source` (in the wallet) and the missing API routes of section 2.
- A P2P transport for light DNAs.
- A cache of verified filters: the reference client fetches the filters again
  for every scan.
- Pruning of the stored headers behind a checkpoint. From genesis the state
  grows by 300 bytes per block, about 158 MB per year at one block a minute.
- Proofs of non-spend. There is none in this design: unspentness is always
  "no spend seen in the filters scanned".
