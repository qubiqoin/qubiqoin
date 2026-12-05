# Internal findings, 2026-12-04

Findings of the project's own testing, with what was found, why it happened,
what was changed and how the change is tested. Not an external audit.

| Id | Title | Severity | Status |
|---|---|---|---|
| QBQ-N-1 | A partition does not heal when the heavier branch consists of blocks far below the lighter side's difficulty | Critical, launch-blocking | Fixed, regression tests in place; not yet repeated in the Docker network |
| QBQ-N-2 | The advertised address of a multi-homed node changes with every observation | Low | Fixed, regression tests in place |

Component: `apps/qubiqoind` 0.1.0, `crates/qubiqoin-store`,
`crates/qubiqoin-p2p`, commit `3025586` and earlier. Line numbers below refer
to that commit unless they say otherwise.

---

## QBQ-N-1: a partition does not heal when the heavier branch consists of blocks far below the lighter side's difficulty

### Severity

Critical, launch-blocking. A node on the lighter side of a partition stayed
on its own chain for ever although it was connected to honest peers on a
chain with more work. Two groups of nodes that do not converge are two
ledgers: a payment confirmed on one does not exist on the other. No rule of
consensus was broken and no invalid block was accepted; the defect is in
which valid chain a node fetches and keeps. Nothing an attacker has to do:
an ordinary partition on a young chain was enough.

### How it was found

By a long run of the four-container Docker network
(`tools/devnet/docker_net.py`) that was interrupted after about eight hours.
The short partition test in the same network had passed. The evidence is in
`.local/evidence/long-partition/` (built before the share window changed
from 32 to 4 blocks):

- nodes 3 and 4 (the lighter side) at height 37, `synced: false`,
  `best_peer_height: 577`, reported difficulty 86,375,519; node 1 (the
  heavier side) at height 579, difficulty 170,422,506;
- the lighter side had mined heights 22 to 37 in under three minutes
  (03:39:22 to 03:42:08), so its difficulty had climbed steeply; the heavier
  side went on from the same young chain at a lower rate;
- on nodes 3 and 4, from the reconnect on, one line of this kind every 25 to
  90 minutes for both heavier peers:
  `locally banned peer 172.21.0.2:42333 for 3600s: useless data`;
- once, on both: `peer 11 sent 256/334 uncreditable shares`.

The evidence files do not record the difficulty of each block of the
heavier branch, so the root cause was established by reproduction, not read
from the logs. The logs are consistent with it in every point.

### Reproduction and the smallest failing case

In-process nodes over TCP on the loopback interface, development network
(`apps/qubiqoind/tests/node/partition.rs`), two nodes on each side, each
lighter node connected to both heavier nodes after the partition.

The length of the heavier branch is not what decides. What decides is the
ratio between the difficulty of the lighter node's tip and the difficulty of
the heavier branch's blocks. With both sides at the same difficulty the
store rule below does not apply at any length (the old code then showed
only the third of the secondary defects listed under the root cause):

| Common chain | Lighter side | Lighter tip difficulty | Heavier side | Old code |
|---|---|---|---|---|
| 8 blocks | 12 blocks, as fast as the rules allow | 2,750 | 80 blocks of difficulty 200 | heals in 0.3 s |
| 8 blocks | 13 blocks, as fast as the rules allow | 3,605 | 77 (or 80) blocks of difficulty 200 | **does not heal**; the lighter nodes ban the heavier ones |

The smallest failing case is the second row: 13 own blocks on the lighter
side (difficulty rising from 200 to 3,605, 15,363 of work in all) against 77
on the heavier side (15,400 of work). 3,605 / 16 = 225 is above 200; 2,750 /
16 = 171 is not. The failure starts exactly where 1/16 of the lighter tip's
difficulty exceeds the difficulty of the heavier branch's blocks. On the old
code the 13/77 case did not heal within 60 seconds and the lighter nodes had
banned heavier peers by then; the same case now heals in 0.4 seconds.

These numbers are those of the difficulty rule of that time (upstream's
LWMA-1). Its replacement (consensus section 8.4, decision 0004) raises the
difficulty by at most 3600/3540 a block, so the same condition now takes
far more blocks. Computed with the reference implementation
(`tools/refimpl`): 160 blocks as fast as the rules allow take the lighter
tip from 200 to 3,246 (178,888 of work), and the heavier side needs 895
blocks of difficulty 200 (179,000) to carry more; 3,246 / 16 = 202 is
above 200. With 159 fast blocks (tip 3,191, 3,191 / 16 = 199) no proof is
needed. Cases that long were too slow for the CI runners, so the regression
tests let the fork lie at the difficulty floor of 1 (one common block dated
1,000,000 seconds after its parent), from where each fast block raises the
difficulty by exactly 1: 32 fast blocks take the lighter tip to 32
(528 of work, 32 / 16 = 2 above the heavier side's 1), and the heavier side
needs 529 blocks; with 31 fast blocks (tip 31, 31 / 16 = 1) no proof is
needed. The regression tests below use these counts.

### Root cause

`crates/qubiqoin-store/src/chain.rs`, `process_locked`, lines 705 to 709:

```rust
if tip.work >= min_work
    && block.header.difficulty
        < (tip.header.difficulty / SIDE_BRANCH_MIN_DIFFICULTY_DIVISOR).max(1)
{
    return Ok((Outcome::SideChain, None));
}
```

A side-branch block whose own difficulty is below 1/16 of the tip's is not
stored. The rule is inherited from upstream and exists so that nobody can
fill a node's disk with branches mined at a low difficulty. It compares one
block with the tip and says nothing about the block's branch. The heavier
branch of the partition had forked where the difficulty was still low; its
first blocks were "cheap" by the standard of the lighter node's tip although
the branch as a whole carried more work. The lighter node declined the first
block after the fork, kept nothing of it, and every later block of that
branch arrived without a parent.

Three things in the node (`apps/qubiqoind/src/node.rs`) then turned a node
that could not switch into a node that banned its honest peers:

1. Lines 1305 and 1148: a declined block was scored as useless data against
   the peer that sent it, also when this node had asked that peer for it,
   and again each time it arrived. The node asked for the branch again at
   every housekeeping round. At one point a block and one point forgiven a
   minute, a peer reached the local ban of 100 points in 25 to 90 minutes:
   the bans in the logs.
2. Line 1068: a peer that had sent more than 256 shares this node could not
   credit was reported for spam and disconnected. Peers on another branch
   send exactly such shares. With the share window at four blocks this would
   have hit more peers, not fewer.
3. The housekeeping task asked only the first peer it knew to be ahead and
   cleared its record of requests in flight, so the same blocks were asked
   of a second peer and arrived twice. A block that arrives twice was scored
   as useless too. In the reproduction this got honest peers banned during
   the download of a 600-block branch of equal difficulty, which healed
   nevertheless.

### Fix

Fork choice is unchanged: the valid chain with the most cumulative work the
node has verified itself, strictly greater, at any depth. The 1/16 rule is
kept as the price of storing a block nobody vouched for. What is new is a
way for a branch to be vouched for by its own proof of work
(`docs/spec/sync.md` section 4):

- When a block the node asked for is declined, the node asks that peer for
  the headers of its chain (new messages `GetHeaders` and `Headers`, types
  16 and 17, `Hello` version 2) and verifies them itself from a block it
  knows: linkage, timestamps, required difficulty, proof of work.
- If the verified headers carry strictly more work than the node's tip, the
  node admits the branch (`Chain::admit_side_blocks`). Admitted blocks are
  stored whatever their difficulty and are not evicted by the side-branch
  bound. They are downloaded, checked and validated like any others, and
  the switch happens by total work as before.
- If they do not, nothing is stored (no body, no header record) and the peer
  is not scored. A header that breaks a rule is invalid data.
- A peer's claim about work is not used anywhere.

Scoring:

- a block this node asked for is never held against the peer that sends it;
- shares this node cannot credit (another branch, a height it has not
  reached, outside the four-block window) are never scored; only a share
  that is creditable here and lacks its work is;
- blocks nobody asked for that lead nowhere are still scored, locally.

Download: the housekeeping task rotates through the peers that are ahead,
leaves requests in flight alone, and keeps asking a peer whose last batch of
hashes was full or that announced an unknown block.

Bounds (`docs/spec/sync.md` section 6): one proof by headers at a time; at
most 1,048,576 headers in a proof at 32 bytes of memory each; one question
per peer per 30 seconds; at most 1,048,576 admitted hashes, in memory.

Files: `crates/qubiqoin-store/src/chain.rs` (`admit_side_blocks`,
`is_admitted`, `branch_history`, `MAX_ADMITTED`; nothing renamed),
`crates/qubiqoin-p2p/src/message.rs` (two message types, `HELLO_VERSION` 2),
`apps/qubiqoind/src/headersync.rs` (new), `apps/qubiqoind/src/node.rs`,
`chain.rs`, `store.rs`, `memstore.rs`. `crates/qubiqoin-core` is untouched.
The HTTP API is unchanged.

### Regression tests

`apps/qubiqoind/tests/node/partition.rs`, run with
`cargo test --release -p qubiqoind -p qubiqoin-p2p -p qubiqoin-store`; the
five long cases (b, c and d) are `#[ignore]`d there and run with
`cargo test --release -p qubiqoind --test node -- --ignored partition::`, in
CI by its partition step on Linux. Times
are from the moment the sides are connected until all four nodes report the
same tip and the same state digest, on the development machine, with the
ten tests of the module running on their own (37 seconds in all, most of it
mining the branches; run of 2026-12-05 under the difficulty rule of
decision 0004).

| | Test | Result |
|---|---|---|
| (a) | `a_heavier_branch_of_much_lower_difficulty_is_adopted` | from a fork at difficulty 1: control 31/497 (tip difficulty 31) heals without a proof in 4.6 s; 32/529 (tip difficulty 32) heals in 4.1 s by a proof; reorganization depth 32; no bans |
| (b) | `thirty_two_blocks_against_six_hundred` | lighter tip difficulty 32 against 1: 5.9 s; equal difficulty (200): 3.4 s; no bans |
| (c) | `forty_blocks_against_twelve_hundred` | 32 fast and 8 paced blocks, lighter tip difficulty 33 against 1: 8.9 s; depth 40; no bans |
| (c) | `a_reorganization_deeper_than_a_thousand_blocks` | 1,001 own blocks against 1,010: one reorganization of depth 1,001; 4.3 s |
| (c) | `one_reorganization_connects_more_than_a_thousand_blocks` | 45 fast blocks (tip difficulty 45) against 1,061: 7.8 s |
| (d) | `the_sides_meet_while_the_heavier_one_is_still_mining` | 33 fast blocks against 567, then 150 more mined on the heavier side while the lighter side proves and fetches; 7.7 s |
| (e) | `transactions_of_the_abandoned_branch_return_to_the_mempool` | two still-valid transactions return and are mined on the new chain; the conflicting one is dropped |
| (f) | `a_long_branch_without_more_work_is_not_stored` | against a tip of difficulty 32 (fork at 1), 60 headers verified once; no body, no header record; nobody banned for offering it; a peer that pushes the blocks unasked is banned locally, the honest peer is not |
| (f) | `invalid_headers_are_penalised` | headers claiming 16 times their work, behind 30 honest headers of a branch below 1/16 of the tip's difficulty: banned locally |
| (g) | `uncreditable_shares_are_not_held_against_a_peer` | 900 shares of another branch, from ahead and from outside the window: score 0, still connected; a share without work: banned |

`crates/qubiqoin-store/src/tests/admit.rs`: `a_cheap_branch_is_declined_until_it_is_admitted`,
`an_admitted_block_is_still_validated`,
`admitted_blocks_are_not_evicted_by_the_side_bound`,
`the_admitted_set_is_bounded`.

Existing tests that changed, none of them weakened:

- `crates/qubiqoin-p2p/src/message.rs`: the tests enumerate the message
  types (18 instead of 16; the first unknown core type is 18).
- `apps/qubiqoind/tests/node/sync.rs`: the exhaustive `match` over messages
  gained the two new ones.
- `apps/qubiqoind/tests/node/sync.rs`,
  `the_network_outlives_the_node_everyone_started_from`: the test waited
  for each of two nodes to have exactly one connection after their common
  first peer had stopped. Two nodes that dial each other at the same moment
  keep both connections (`peer-discovery-and-reconnection.md` section 11),
  and these two learn of each other at the same moment, so the count was
  sometimes two and the test timed out (4 of 8 runs on its own with the
  in-memory backend). It now checks which nodes each is connected to: the
  other one and nobody else. This is unrelated to the finding.

No existing test encoded the faulty behaviour.

### Not covered

- The Docker run itself has not been repeated with the fixed binaries.
- The tests use the development network's proof-of-work parameters.
- A peer that still speaks `Hello` version 1 is never asked for headers. It
  is not penalised, but a node whose only peers on the heavier branch are
  version 1 nodes does not heal in the failing case.
- The admitted set is not persisted: after a restart in the middle of a
  download the branch is proven again.
- An attacker with real hash power at 1/16 or more of the network's
  difficulty can still occupy the generic side-branch storage up to its
  bound (16,384 blocks, 4 GiB). That is unchanged, and bounded.

---

## QBQ-N-2: the advertised address of a multi-homed node changes with every observation

### Severity

Low. No effect on consensus or on funds. Each change signed and published a
new node record and wrote a log line: on the affected node 3,267 lines in
eight hours, which hid everything else in the log, and as many record
updates for its peers to verify and store.

### How it was found

In the same Docker run. Node 4 was attached to two container networks. Its
log (`.local/evidence/long-partition/qbq-dn-node4.log`) has 3,267 lines of
the form `peers see this node at 172.21.0.5; advertising 172.21.0.5:42333`,
alternating between its two addresses.

### Root cause

`crates/qubiqoin-p2p/src/net.rs`, `note_observed`. A node that listens on
all addresses and was not told its public endpoint takes its advertised
address from what its outbound peers report (`observed` in `Nodes`). On a
development network one report was enough, and the address reported last
replaced the one advertised. A node on two networks hears two different
answers, one from the peers of each network, with every lookup, so it
changed its address with every answer. The log line was written on every
change, without a limit.

### Fix

`crates/qubiqoin-p2p/src/observed.rs` (new), used by `note_observed`:

- a report counts for 30 minutes, once per network group of the reporter;
- the first address with enough reports is adopted;
- an adopted address is replaced only by one that more groups report at that
  moment (a tie keeps the current one), and not within 10 minutes of the
  last change;
- the log line is written only when the advertised address changes; the new
  counter `Counters::advertised_changes` counts the changes.

Specified in `docs/spec/node-records-and-network-map.md` section 4.

### Regression tests

- (h) `crates/qubiqoin-p2p/tests/multihomed.rs`,
  `a_node_on_two_networks_keeps_one_advertised_address`: a node listening on
  all addresses with outbound peers on 127.0.0.1 and 127.1.0.1, each
  reporting the address it sees, at least eight times each. The counter is
  1. With the old rule put back the same test counts 13 changes and fails.
- `crates/qubiqoin-p2p/src/observed.rs`, six unit tests, among them 100,000
  alternating reports with exactly one change.

### Not covered

A host whose networks change while the node runs is covered by unit tests
only (votes expire after 30 minutes). The test skips itself on a system that
cannot bind 127.1.0.1.
