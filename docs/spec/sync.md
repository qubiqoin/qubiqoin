# Chain synchronization and branch switching

Status: implemented in `apps/qubiqoind` (`src/node.rs`, `src/headersync.rs`),
`crates/qubiqoin-store` (`src/chain.rs`) and `crates/qubiqoin-p2p`
(`src/message.rs`). This document is the one place that describes how a node
follows the chain of its peers and how it moves from one branch to another.
It replaces nothing in `consensus-v1.md`: which chain is valid is consensus;
how a node finds and fetches it is described here.

## 1. Principles

1. **Fork choice is by cumulative verified work, strictly greater.** A node
   follows the valid chain with the most cumulative work it has verified
   itself. Equal work never replaces the tip. There is no limit on the depth
   of a reorganization and no other criterion (not length, not arrival time,
   not the peer it came from).
2. **A peer's statement about work is never believed.** The height and tip in
   `Hello`, an announcement, the number of hashes a peer returns: all are
   claims. They decide only what a node asks for, never what it follows.
3. **Storage and memory are bounded** against a peer that sends anything it
   likes, including endless branches (section 6).
4. **An honest peer is never penalised for serving its chain**, whichever
   chain that is. Penalties are local, temporary, and reserved for data that
   is invalid or that nobody asked for (section 7).

## 2. Hash-first download

All blocks are fetched the same way, during the initial download, after a
restart, and after a partition.

1. The node sends `GetHashes(locator, max = 500)`. The locator lists hashes
   of its main chain from the tip backwards (dense near the tip, then
   doubling steps, genesis last; at most 101 entries). When the node is
   fetching a side branch, the last block of that branch it holds leads the
   locator.
2. The peer answers `Hashes`: the hashes of its main chain after the first
   locator entry it has on its main chain, at most 500.
3. The node asks for the blocks it does not have with `GetBlocks`, 32 hashes
   a message. Each hash is asked of one peer at a time: a request is "in
   flight" for 30 seconds, at most 4,096 in total and 1,024 per peer. A hash
   that is in flight is not asked of a second peer; when the 30 seconds pass
   without the block it may be asked again, of anyone.
4. Blocks are handed to the chain store in the order they arrive. A block
   whose parent is not there yet waits in a bounded pool (128 blocks, 32 per
   peer, 64 MiB, 20 minutes) and is offered again when its parent is in.
5. When everything asked of a peer is in and that peer has more (its last
   batch of hashes was full, or it announced a block the node does not have),
   the node asks it for the next batch.

**Who is asked.** When a peer becomes ready it is asked if its claimed height
is above the node's, or if its tip is a block the node does not have and its
height is at most 100 below the node's (a branch of the same length may carry
more work). After that a housekeeping task, every 15 seconds by default:

- asks, of the peers known to be ahead, the one asked longest ago, unless
  blocks asked of it are still in flight (one peer whose chain is of no use
  cannot keep the others from being asked);
- asks every peer that "has more" and is neither busy nor was asked within
  the last two seconds.

A peer "has more" when its last `Hashes` was full or when it announced
(`Inv`) a block the node does not have. This is noted before the rate limit
on announcements is applied, so an announcement dropped by the limit still
leads to the block being fetched. A block that arrives without its parent
raises what the node takes the sender's height to be (capped by what the
time since genesis allows), so the sender is asked for the missing blocks.

## 3. What the chain store does with a block

In this order (`store.md` section 5 has the details):

- parent unknown: `Orphan`, nothing stored;
- header rules and proof of work on the block's own branch, then the body
  commitments: an invalid block is an error and nothing is stored;
- on the tip: validated in full and connected;
- anywhere else: stored as a side-branch block, **if** its own difficulty is
  at least 1/16 of the tip's difficulty **or** the block was admitted
  (section 4); otherwise declined: `SideChain`, nothing stored, not even the
  header;
- when a stored side branch carries strictly more cumulative work than the
  tip, the node reorganizes: every block of the branch is validated in full,
  and the switch is one database transaction. If a block of the branch is
  invalid, nothing changes and the block is remembered as invalid.

The 1/16 rule is the price of storing a block nobody vouched for. Without
it, anyone could mine long branches at a low difficulty and have every node
keep them. It is a rule about storage, not about fork choice.

## 4. Proof by headers and admission

The 1/16 rule compares one block with the tip. It says nothing about a
branch. A branch that left the main chain where the difficulty was low can
carry more work than the node's chain although each of its blocks is far
below the difficulty of the node's tip: for example a node whose side of a
partition mined few blocks quickly (a high difficulty) against a longer
branch mined at the old, low difficulty. Before the fix of finding QBQ-N-1
(`docs/audit/2026-12-04-internal-findings.md`) such a node declined the
first block of the heavier branch, never found a parent for the rest, and
stayed on the lighter chain for ever.

So a declined block is not the end:

1. A block the node **asked for** is declined by the store, or a batch of
   hashes runs into a block declined before. The node fetches nothing more
   of that branch and asks the same peer for its headers:
   `GetHeaders(locator, max = 2,000)`, answered with `Headers` (300 bytes a
   header), the peer's main chain after the first locator entry it has.
2. The node verifies the headers itself, one after the other, starting from
   a block it knows: each header follows the one before; its timestamp,
   version and the difficulty the rules require on that branch are right;
   its proof of work meets that difficulty
   (`qubiqoin_core::consensus::check_header`, the same function the store
   uses). The work of the branch is the work of the known block plus the sum
   of the verified difficulties.
3. As soon as that sum is **strictly greater** than the work of the node's
   tip, the branch is proven. The node admits the verified hashes
   (`Chain::admit_side_blocks`) and goes back to section 2. Admitted blocks
   are stored whatever their own difficulty, are not evicted by the
   side-branch bound, and are otherwise treated like any block: checked on
   arrival, validated in full before the switch, and the switch happens only
   when the stored branch carries strictly more work.
4. If a full batch does not prove it, the node asks for the next batch,
   starting after the last header it verified.
5. If the peer's chain ends without more work, nothing of it is stored and
   nothing is held against the peer. The node keeps the position it verified
   and, when that peer offers the branch again, goes on from there: each
   header is verified once.
6. A header that breaks a rule is invalid data (section 7). A header whose
   time is ahead of the node's clock ends the proof for now, without a score.

What a proof by headers does not show is that the bodies are valid. That is
checked when they arrive, as always. A branch with valid headers and an
invalid body costs the node the download of the branch up to that body; the
proof of work in the headers had to be done for real.

`GetHeaders` and `Headers` are message types 16 and 17, defined by `Hello`
version 2 (`p2p.md` section 4). A node does not send `GetHeaders` to a peer
whose `Hello` version is 1. Such a peer is never penalised for its branch,
but a branch that only it offers cannot be proven; any version 2 peer on the
same branch can.

## 5. A partition that heals

Two sides, A lighter and B heavier, meet again. For a node on side A:

1. A peer of side B becomes ready with a higher height or an unknown tip, or
   announces a block. The node asks it for hashes (section 2).
2. The hashes after the fork arrive. The node asks for the blocks.
3. Either the blocks are stored as a side branch (their difficulty is within
   1/16 of the tip's), or the first one is declined and the headers decide
   (section 4).
4. When the stored branch carries more work, the node reorganizes in one
   step: it disconnects its own blocks back to the fork and connects the
   branch. Transactions of the disconnected blocks that are still valid on
   the new chain return to the mempool (`mempool-policy.md` section 6).
5. The rest of side B's chain follows as ordinary blocks on the tip.

A node on side B does nothing: it is offered a branch with less work, stores
it as a side branch if the blocks pass the 1/16 rule, and stays where it is.

The depth is not limited. Tested at node level: a reorganization that
disconnects 1,001 blocks, one that connects 1,061 in one step, and healing
against 600 and 1,200 blocks with the lighter side's tip difficulty 32 and
33 times the heavier side's (section 9). Under the difficulty rule of
consensus section 8.4 the difficulty rises by at most 3600/3540 a block, so
from the development network's 200 a lighter side needs 160 blocks mined as
fast as the rules allow (to 3,246) before 1/16 of its tip's difficulty
exceeds that of the heavier branch's blocks. The tests therefore let the
fork lie at the difficulty floor of 1: one common block dated 1,000,000
seconds after its parent makes the next block's difficulty 1, and from
there each fast block raises it by exactly 1, so 32 fast blocks reach the
condition and a heavier side of 529 blocks of difficulty 1 carries more
work. The counts are computed with the reference implementation
(`tools/refimpl`).

## 6. Bounds

| What | Bound | Where |
|---|---|---|
| Hashes in one `Hashes` | 2,000 (a node asks for 500) | `message.rs` `MAX_HASHES`, `node.rs` `SYNC_BATCH` |
| Headers in one `Headers` | 2,000, 512 bytes each at most | `message.rs` `MAX_HEADERS` |
| Blocks asked for and not yet received | 4,096 in all, 1,024 per peer, 30 s each | `node.rs` `MAX_IN_FLIGHT`, `MAX_IN_FLIGHT_PER_PEER`, `IN_FLIGHT_TTL` |
| Blocks waiting for a parent | 128, 32 per peer, 64 MiB, 20 min | `node.rs` `MAX_ORPHANS`, `MAX_ORPHANS_EACH`, `MAX_ORPHAN_BYTES`, `ORPHAN_TTL` |
| Declined hashes remembered | 8,192, oldest forgotten first | `node.rs` `MAX_DROPPED` |
| Proofs by headers at a time | 1 | `headersync.rs` |
| Headers in one proof | 1,048,576 (32 bytes of memory each) | `headersync.rs` `MAX_CANDIDATE_HEADERS` |
| `GetHeaders` to one peer | one per 30 s, plus the follow-up batches of a running proof | `NodeOptions::header_retry` |
| Wait for a `Headers` answer | 30 s, then another peer may be asked | `headersync.rs` `HEADER_SYNC_TIMEOUT` |
| `GetHeaders` answered per peer | 60 a minute, burst 30 | `node.rs` `Ask::Headers` |
| Admitted hashes | 1,048,576, oldest forgotten first, in memory, empty after a restart | `chain.rs` `MAX_ADMITTED` |
| Side-branch bodies | 16,384 blocks and 4 GiB by default; lowest cumulative work evicted first | `SideLimits`, `store.md` section 5 |

**Why a malicious peer cannot fill the disk.** A side-branch block is stored
in three cases only:

- its own difficulty is at least 1/16 of the tip's: every such block costs
  at least 1/16 of the work of a block of the main chain, and the total is
  held by the side-branch bound;
- its branch was proven by headers to carry more work than the node's whole
  chain: producing those headers costs more work than the honest network
  has done since the fork; once the bodies are in, the branch either becomes
  the main chain or, if a body is invalid, is remembered as invalid;
- the node's chain has less work than the release checkpoint (it may itself
  be the cheap one).

A branch whose headers do not carry more work costs the node the headers'
verification, once, and 32 bytes of memory a header for as long as the peer
is connected. No body, no header record.

**What the bound on side branches does not evict.** The side branch with the
most cumulative work, and every admitted block. The first is why a long
honest branch of ordinary difficulty survives while it is being fetched; the
second is why a proven branch survives although, until it is complete, its
stored part has less work than other side branches.

## 7. Scoring

Scores are local and temporary (`peer-discovery-and-reconnection.md`
section 9). For blocks, headers and shares:

| Event | Report |
|---|---|
| A block, header or share that does not decode | `InvalidData` (100 points) |
| A block that breaks a consensus rule | `InvalidData` |
| A header in `Headers` that breaks a rule, or headers out of order | `InvalidData` |
| A block whose time is ahead of this node's clock | `TooEarly` (never scored) |
| A block the node **did not ask for** that it has already, that has no parent, or that is declined by the 1/16 rule | `Useless` (1 point); more than 500 in ten minutes: disconnected |
| A block the node **asked for**, whatever becomes of it short of being invalid: known already, without its parent, declined, on a lighter branch | nothing |
| Headers of a branch that does not carry more work | nothing |
| `Headers` nobody asked for | dropped, nothing |
| A share that would be creditable on this node's chain but does not meet the share target | `InvalidData` |
| A share of another branch, for a height above this node's next block, outside the inclusion window (4 blocks), already credited, or a duplicate | nothing |

A block is "asked for" when the node sent `GetBlocks` with its hash to that
peer and has not received it from that peer since; the node keeps that per
peer (at most 2,048 hashes), independent of the 30-second in-flight time, so
a block that arrives late is still a block that was asked for.

Shares are judged this way because a peer cannot know which shares this node
can credit: the peer may be on the other side of a partition, a block ahead
or a block behind, and with an inclusion window of four blocks a share is
out of date within minutes. Counting such shares against the sender
disconnected honest peers of the heavier branch (finding QBQ-N-1). A node
does not pool or relay a share it cannot credit, and it sends its own
pending shares only to a peer on its own chain within the window.

## 8. What changed with finding QBQ-N-1

| Before | Now |
|---|---|
| A declined block was scored as useless, also when the node had asked for it; it was asked for again at every housekeeping round, and each delivery was scored again, until the peers of that branch were banned for an hour | A declined block that was asked for is never scored; the branch is not fetched again until its headers prove it |
| A branch whose blocks were below 1/16 of the tip's difficulty could not be adopted, whatever its work | Proof by headers, then admission |
| A peer that sent more than 256 uncreditable shares was reported for `Spam` and disconnected | Uncreditable shares are never scored |
| The housekeeping task asked only the first peer known to be ahead, and forgot what was in flight | It rotates through the peers ahead and leaves requests in flight alone |
| A full batch of hashes was followed up only while a peer's claimed height was above the node's | A peer whose batch was full, or that announced an unknown block, is asked until it has nothing more |

## 9. Tests

`cargo test --release -p qubiqoind --test node partition::` (in-process
nodes over real TCP on the loopback interface, development network). The
five long cases (`thirty_two_blocks_against_six_hundred`,
`forty_blocks_against_twelve_hundred`, the two of more than 1,000 blocks and
`the_sides_meet_while_the_heavier_one_is_still_mining`) are `#[ignore]`d in
that run; `-- --ignored partition::` runs them, as the partition step of CI
does on Linux. The minimal case and its control run on every platform.

| Test | What it shows |
|---|---|
| `a_heavier_branch_of_much_lower_difficulty_is_adopted` | the minimal failing case of QBQ-N-1 (from a fork at difficulty 1: 32 fast blocks, tip difficulty 32, against 529) and its control (31 fast blocks, tip difficulty 31, against 497) |
| `thirty_two_blocks_against_six_hundred` | 32 against 600, with a high and with an equal difficulty on the lighter side |
| `forty_blocks_against_twelve_hundred` | 40 (32 of them fast) against 1,200, lighter tip difficulty 33 against 1 |
| `a_reorganization_deeper_than_a_thousand_blocks` | 1,001 blocks disconnected in one reorganization |
| `one_reorganization_connects_more_than_a_thousand_blocks` | a branch of 1,061 blocks proven in several rounds of headers (500 a round in the tests) and connected in one step |
| `the_sides_meet_while_the_heavier_one_is_still_mining` | the proof and the download against a branch that keeps growing |
| `transactions_of_the_abandoned_branch_return_to_the_mempool` | still-valid transactions return; a conflicting one does not |
| `a_long_branch_without_more_work_is_not_stored` | no body and no header record of a longer, lighter branch; nobody banned for offering it; unasked blocks are scored |
| `invalid_headers_are_penalised` | headers that claim more work than they did |
| `uncreditable_shares_are_not_held_against_a_peer` | 900 shares of another branch, from ahead and outside the window: no score; a share without work: banned |

`crates/qubiqoin-store/src/tests/admit.rs`: a cheap branch is declined until
admitted; an admitted block is still validated; admitted blocks survive the
side-branch bound; the admitted set is bounded.

Not tested: a real multi-host network; the standard proof-of-work parameters
(the tests use the development network's); a proof longer than a few
thousand headers; a version 1 peer as the only peer on the heavier branch;
competing proofs from many peers at once.
