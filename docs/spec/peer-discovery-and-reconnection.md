# Peer discovery and reconnection

Status: implemented in `crates/qubiqoin-p2p` (`book.rs`, `backoff.rs`,
`score.rs`, `evict.rs`, `manager.rs`, `net.rs`). Normative where it defines
bytes. Read `p2p.md` first.

## 1. The requirement

The network must keep working, and nodes must keep finding each other, when
every server run by the project's founder is switched off.

What follows from it:

- Seeds (DNS names and built-in fallback addresses) are one source of
  addresses among several, and the least used. A node asks them only when it
  is short of peers. A node that has ever been connected does not need them.
- A node remembers the peers it has worked with, on disk, with their history.
  It reconnects to those first.
- Every node hands out addresses (`GetAddr`/`Addr`) and answers DHT lookups
  (`FindNode`/`Nodes`). Any one reachable node is a complete way into the
  network.
- Nothing a seed says or fails to say removes knowledge from a node. A seed
  that is down, lies or answers with nothing costs a node nothing it already
  had.
- No party has a special role at run time (`p2p.md` section 2).

Section 12 states plainly what a node with no reachable source at all can and
cannot do.

## 2. Sources of addresses

| Source | Meaning | Trust |
|---|---|---|
| `seed` | a built-in fallback address | unverified until a handshake succeeds |
| `dns` | an address from a DNS seed's answer | unverified |
| `peer-exchange` | an entry of a peer's `Addr` message | unverified |
| `dht` | an endpoint of a verified node record | the record is authentic; the endpoint is unverified |
| `manual` | named by the operator | the operator's choice |
| `inbound` | the listening port an inbound peer claimed in `Hello` | unverified |

The source is stored with the address and kept when the address is later
verified.

## 3. Address policy

An address from any untrusted source (everything except `manual`) is accepted
only if:

- its port is 1024 or above, and
- it is a public address.

Not public, and therefore **rejected on a public network**: loopback,
private (RFC 1918, 100.64.0.0/10, IPv6 unique local), link-local, multicast,
unspecified, broadcast, documentation and benchmarking ranges, 0.0.0.0/8,
240.0.0.0/4, and IPv6 addresses whose first 16 bits are zero. An IPv4-mapped
IPv6 address is treated as the IPv4 address it contains.

With `allow_private_addresses` set (development networks only), loopback,
private and link-local addresses are accepted as well. Multicast, unspecified
and reserved addresses are never accepted, on any network.

The policy is applied when an address is offered, when a node record is
checked, and again when the peer book is loaded from disk. An operator may
name any dialable address as a manual peer; such addresses are kept apart and
are never advertised to other nodes.

Units used below:

- **address**: an IPv4 address or an IPv6 /64;
- **network group**: an IPv4 /16 or an IPv6 /32. A non-public address has no
  meaningful group; each such endpoint is its own group.

## 4. The peer book

The peer book replaces upstream's `peers.txt`. It has three parts.

### 4.1 `tried`

Addresses with which this node itself completed a transport handshake and a
`Hello` exchange showing the right chain id and genesis hash, on a connection
this node opened. This is the only way into `tried`. An advertisement never
changes `tried`.

| Limit | Value |
|---|---|
| Entries | 1,024 |
| Entries of one network group | 8 |

When a group is full, a newly verified address replaces the group's worst
entry only if that entry has failed since it last worked; otherwise the new
address stays in `new` as a verified candidate. When the table is full, the
worst entry (most consecutive failures, then longest since its last success)
goes. Anchors are never evicted. A `tried` entry is dropped after 10
consecutive failures once its last success is more than 7 days old.

### 4.2 `new`

Addresses somebody advertised and this node has not verified.

| Limit | Value |
|---|---|
| Entries | 4,096 |
| Entries of one network group | 32 |
| Entries advertised from one network group (the *origin*) | 64 |
| Share of one source: `peer-exchange` | 1/2 (2,048) |
| Share of one source: `dht` | 1/4 (1,024) |
| Share of one source: `dns`, `inbound` | 1/8 (512) each |
| Share of one source: `seed`, `manual` | 1/16 (256) each |

The origin of an advertisement is the network group of the peer that sent it
(for `inbound`, the peer's own; DNS answers have none). All advertisers in
one /16 count as one origin.

Consequences, each covered by a test:

- 100,000 advertisements from one peer add at most 64 entries.
- 100,000 advertisements from any number of peers in one /16 add at most 64.
- 100,000 advertisements from thousands of networks fill `new` to at most the
  `peer-exchange` share, 2,048.
- In every case `tried` is unchanged, byte for byte.

When `new` is full, a new entry that passed the caps may replace:

1. a *terrible* entry: one that failed 3 times without ever succeeding, or
   that nobody has mentioned for 30 days; otherwise
2. the stalest entry of the origin holding the most entries, but only if that
   origin holds at least two more than the newcomer's origin.

Otherwise the newcomer is dropped.

### 4.3 Manual and built-in peers

Manual peers (`host:port` or `ip:port`, from configuration or added at run
time) and built-in fallback addresses are kept in a separate list of at most
256 entries. They are **never evicted**, whatever happens in the tables and
however often they fail; only the operator removes a manual peer. They are
never included in `Addr` messages.

### 4.4 What is stored per entry

| Field | Meaning |
|---|---|
| endpoint | IP address and port |
| source | section 2 |
| origin | network group of the advertiser, if any |
| first seen | Unix seconds |
| last seen | when somebody last vouched for it, rounded to the hour |
| last success | last successful handshake; 0 for never |
| last attempt | Unix seconds |
| failures | consecutive failed attempts |
| backoff-until | no attempt before this time |
| score | local, -100 to 100 (section 9) |
| capabilities | as last seen in `Hello` or an advertisement |
| anchor | one of the two peers to try first after a restart |

### 4.5 There is no way to clear the book

The book has no operation that empties it, and no code path leads from "a
seed failed" or "a DNS answer was empty" to removing an entry. Entries leave
only one at a time, by the eviction rules above, because they themselves
failed or went stale. An empty DNS answer is simply zero advertisements.

## 5. Peer book file

`<data dir>/peers.dat`. Loaded at start, written every 10 minutes and at
shutdown.

```
file :=
    "QBQPEERS" (8)
    format_version u32 (= 1)
    magic[4]                        the network's magic
    saved_at u64
    n_tried u32
    n_new u32
    n_fixed u32
    entry[n_tried]                  sorted by endpoint
    entry[n_new]                    sorted by endpoint
    fixed[n_fixed]
    checksum[32] = H("Qubiqoin/p2p/peerbook/v1", every preceding byte)

entry :=
    endpoint                        p2p.md section 4
    source u8                       0 seed, 1 dns, 2 peer-exchange, 3 dht, 4 manual, 5 inbound
    origin                          0 | 1 ipv4_prefix[2] | 2 ipv6_prefix[4] | 3 ip port_u16
    first_seen u64
    last_seen u64
    last_success u64
    last_attempt u64
    failures u32
    backoff_until u64
    score i32
    capabilities u32
    anchor u8                       0 or 1

fixed :=
    target bytes(255)               "host:port"
    source u8                       4 manual, 0 seed
    first_seen u64
    last_success u64
    last_attempt u64
    failures u32
    backoff_until u64
    score i32
    capabilities u32
```

**Atomic writes.** The image is written to `peers.dat.tmp`, flushed to disk
(`fsync`), and renamed over `peers.dat`; on Unix the directory is flushed as
well. A reader therefore sees the old book or the new one, never a partial
file. A crash between the write and the rename leaves the old book intact;
the leftover temporary file is overwritten by the next save.

**Loading.** In this order: the file must be at most 8 MiB; start with the
file magic; have a supported `format_version`; have a correct checksum; carry
this network's magic; and decode without a byte left over. Every entry is
then put back through the run-time rules: the address policy, the caps of
section 4, at most two anchors. Times in the future are pulled back to the
present, scores are clamped, and a `backoff_until` further away than the
backoff cap plus jitter is shortened to that. A file can therefore neither
make the book exceed its limits nor silence a peer for long. Only manual
peers are restored from the `fixed` part; the built-in list comes from the
running build's configuration.

**A corrupt or unreadable file.** The node starts with an empty book. The
file is renamed to `peers.dat.corrupt-<unix seconds>` (with a counter if that
name is taken) and kept for inspection, and a warning is logged. The same
applies to a file of an unknown format version or of another network. The
node then proceeds as a new node (section 7) and its next save creates a
fresh `peers.dat`.

## 6. Address exchange

- A node sends `GetAddr` to each outbound peer when the peer becomes ready,
  then to its outbound peers every 10 minutes, and to all peers in a
  discovery round. It sends at most 1 request a minute to one peer (burst 2).
- A node answers at most 1 `GetAddr` a minute per peer (burst 3).
- The answer is a random sample of the book: `min(250, max(32, total / 4))`
  entries, never more than the book holds. Unverified entries make up at most
  half of it, unless the node has too few verified entries to fill the rest
  (a young node passes on what it has heard). Failing entries are left out.
  Manual and built-in peers are never included. Nobody learns a large book by
  asking once.
- `last_seen` is rounded down to the hour by the sender; a receiver rejects
  any other value.
- `Addr` is taken only in answer to this node's own request (within 120
  seconds, one list per request). An unsolicited `Addr` is dropped and scored
  (2 points). Entries go to `new` with source `peer-exchange` and the sender's
  network group as origin, through the caps of section 4.2.

## 7. Bootstrap order

When the connection manager has a free outbound slot it takes candidates in
this order:

1. **Anchors**: the two outbound peers remembered at the last save.
2. **Tried peers.**
3. **Manual peers.**
4. **DNS seeds**: addresses from DNS answers.
5. **Built-in fallback addresses.**
6. **DHT**: endpoints of node records found by lookups.
7. Everything else in `new` (peer exchange, inbound claims).

Within a class the choice is random, weighted towards higher scores and fewer
failures, so that nodes do not all dial the same peers.

Seeds are a last resort, not a starting point:

- DNS seeds are resolved only when fewer than 2 outbound peers are ready, the
  book has nothing to dial right now, and the *head start* has passed: a
  node that has candidates of its own (any address in its book, or a manual
  peer) gives them 11 seconds from its start before it turns to seeds; a
  node with nothing at all asks at once. And at most once every 5 minutes.
  A discovery round with seeds (section 10) resolves them once regardless.
- All DNS seeds are asked at once, each with a 10 second limit, so a seed
  that does not answer costs no more than that however many are configured.
- Built-in fallback addresses are dialed only under the same conditions
  (fewer than 2 outbound peers ready, and the head start passed) and only
  once the DNS seeds have been asked (answered, failed or timed out), so
  that DNS answers are tried before them; or for 5 minutes after a discovery
  round with seeds.
- A node with two working outbound peers never contacts a seed.

The DHT needs one connected peer to start from. As soon as a node has one, it
looks up its own identifier (the Kademlia join); further lookups follow
whenever slots are free and the book has nothing to offer.

## 8. Connection manager

### 8.1 Outbound

| Parameter | Default |
|---|---|
| Outbound slots | 8 |
| Outbound peers of one network group | at most 2 |
| Outbound peers from one discovery source | at most half the slots (4) |
| Outbound connections to one address | 1 |
| Concurrent dials | 8 |
| Probe connections (lookups, address tests) | at most 4, outside the slots |

**Diversity by network group.** A group holds at most 2 outbound
connections. The rule is relaxed only when the book knows no address at all,
in backoff or not, in a group that still has room: while an alternative
exists the node waits for it rather than give one group a third connection.

**Spread over sources.** At most half the slots go to addresses first learned
through one source. This rule is relaxed whenever it would leave a slot
empty.

Manual peers are the operator's choice. They are exempt from both rules and
do not take outbound slots: a manual peer is dialed whenever it is not
connected and not backing off, whether or not a slot is free (bounded by the
256 entries of the list and the cap on concurrent dials). A node configured
with zero outbound slots dials nobody, manual peers included.

**Anchors.** At each save and at shutdown the node marks up to 2 of its
outbound peers, the longest connected, in different network groups, not
manual. After a restart these are dialed first.

**Feelers.** Every 2 minutes one unverified address is tested by a probe
connection: handshake, `Hello`, close. Success moves it to `tried`.

### 8.2 Inbound

| Parameter | Default |
|---|---|
| Inbound peers | 64; a node with the RELAY capability may be configured higher, up to 4,096 |
| Connections of one address | 8 |
| Inbound peers of one network group | `max(max_inbound / 8, 4)` |

A configuration that raises the inbound limit above 64 without declaring
RELAY is refused.

**Eviction.** When the inbound slots are full and another inbound peer
completes its handshake and a valid `Hello`, one existing inbound peer may be
disconnected to make room, chosen as Bitcoin Core does:

1. Keep the 8 peers that most recently delivered a block this node did not
   have, and the 4 that most recently delivered a new transaction.
2. Keep the longest-connected peer of each of 4 network groups, the groups
   chosen by a keyed hash with a secret of this node.
3. Of the rest, disconnect the most recently connected peer of the network
   group with the most peers.

If every peer is protected, the newcomer is refused instead. Long-lived and
useful peers are therefore never pushed out by a crowd of new connections.

### 8.3 Heartbeat and unresponsive peers

`Ping` every 60 seconds; a `Pong` missing after 20 seconds, or no frame at all
for 180 seconds, makes the peer unresponsive. Its connection is closed, its
address takes a failure (and so backs off), and the next pass of the manager
fills the slot with another candidate. Requests of this crate (`FindNode`)
have a deadline of 15 seconds. Deadlines of the node layer's requests are the
node's; it reports them with `Report::Timeout`.

### 8.4 Reconnection backoff

After the `n`-th consecutive failure of an address (n >= 1):

```
nominal = min(5 s * 2^(n-1), 3600 s)
wait    = nominal * u,   u uniform in [0.8, 1.2]
```

| n | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 | 11 | 12+ |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| nominal (s) | 5 | 10 | 20 | 40 | 80 | 160 | 320 | 640 | 1280 | 2560 | 3600 | 3600 |

So the wait is never longer than 4,320 seconds. A success resets `n` to 0.
The jitter keeps nodes that lost the same peer at the same moment from all
returning at once. A peer that disconnects without a fault is not redialed
before the wait of a first failure has passed, without counting a failure.

Failed addresses are kept, not forgotten.

## 9. Local reputation

Everything in this section is local and temporary (`p2p.md` section 2).

### 9.1 Misbehaviour points (per connection)

| Event | Points |
|---|---|
| A message that does not decode | 100 |
| `Report::InvalidData` from the node layer (an invalid block, transaction or share) | 100 |
| `Report::Spam` | 20 |
| A second `Hello` | 20 |
| A node record that passes the cheap checks and fails its signature | 20 each |
| `Report::Timeout`; a `FindNode` not answered in 15 seconds | 10 |
| An unsolicited `Addr` or `Nodes`; a flood of `Ping`, `NameMarket` or unknown messages | 2 |
| A flood of `GetAddr` or `FindNode`; `Report::Useless` | 1 |
| `Report::UsefulBlock`, `Report::UsefulTx`, `Report::UsefulData` | 0 |
| **`Report::TooEarly`** (a block whose time is ahead of this node's clock) | **0, never scored** |
| **`Report::LocalError`** (this node's own storage or processing failed) | **0, never scored** |

One point is forgiven per minute. At 100 points the peer is banned locally.

What the node layer reports for blocks, headers and shares is listed in
`sync.md` section 7. In short: data that is invalid is `InvalidData`; a
block nobody asked for that leads nowhere is `Useless`; a block the node
asked for, the headers of a branch that turns out not to carry more work,
and a share this node cannot credit (another branch, another height, outside
the four-block window) are never scored. A peer on the other side of a
partition is an honest peer on another branch, and serving that branch is
not misbehaviour (finding QBQ-N-1,
`docs/audit/2026-12-04-internal-findings.md`).

`TooEarly` and `LocalError` exist so that the node layer has something to
call in those cases that provably does nothing: a clock difference is not the
peer's fault, and this node's own failure never is. They change neither the
connection's points nor the book score.

A frame that fails authentication or the frame rules closes the connection
without points: bytes on the wire are not proof of what the peer sent.

### 9.2 Book score (per address)

The score orders this node's own choice of whom to dial. Range -100 to 100.

| Event | Change |
|---|---|
| Successful handshake | +5 |
| Useful block | +2 |
| Useful transaction or other useful data | +1 |
| Failed attempt | -2 |
| Timeout | -5 |
| Spam | -10 |
| Wrong chain behind a `tried` address | -20, on top of the failed attempt |
| Invalid data; local ban | -50 |

Scores move one step towards zero every hour: neither praise nor blame is
permanent. A low score lowers an address's chance of being chosen; it never
excludes it.

### 9.3 Local ban

- Unit: the address (IPv4 address or IPv6 /64). For a non-public address, the
  address together with the node's listening port, so that nodes of a
  development network sharing one loopback address are told apart.
- Duration: 1 hour by default; whatever the caller of `Handle::ban` asks for,
  never more than 24 hours.
- Effect: the connection is closed, inbound connections from the address are
  refused at accept, and the address is not dialed.
- At most 4,096 bans are held; when full, the one closest to its end goes.
- Bans live in memory only. A restart clears them.
- A ban is never sent to, or accepted from, anyone.

## 10. Partition detection

The node layer knows whether the chain is advancing; this layer knows how to
find peers. The interface between them:

```
Handle::report_chain_health(ChainHealth)

ChainHealth::Healthy
ChainHealth::TipStalled { stalled_for }     "the tip has not advanced for T"
ChainHealth::PeersShareStaleTip             "all peers share one stale tip"
```

The node decides what T is.

On `TipStalled` or `PeersShareStaleTip` the manager marks a suspected
partition and runs a **discovery round**, which looks for peers from every
source that does not depend on the current peers being right:

1. `GetAddr` to every connected peer.
2. Three DHT lookups of random identifiers.
3. The DNS seeds are resolved again, and built-in fallback addresses become
   dialable for 5 minutes.
4. While the partition is suspected, the node opens up to 2 outbound
   connections beyond its slots and, for every new connection, prefers
   network groups and discovery sources it has no connection to at all.

Discovery rounds are at least 60 seconds apart. Existing peers are not
dropped: if the node is wrong about the partition it has lost nothing.

`Healthy` clears the suspicion. Surplus connections are not closed; no new
ones are opened beyond the slots.

`Handle::request_addresses()` runs steps 1 and 2 on demand.

### 10.1 State for display

`Handle::status()` returns, among counters:

| State | Meaning |
|---|---|
| `Bootstrapping` | no peer yet since the start |
| `Connected` | at least 2 outbound peers (or as many as configured, if fewer) |
| `Degraded` | some peers, fewer outbound ones than that |
| `PartitionSuspected` | the node reported a stalled chain; with the reason and since when |
| `Isolated` | peers were lost and none is left |

A wallet can show this state directly.

## 11. Self-connections and duplicates

- A `Hello` carrying this node's own nonce means the node dialed itself. The
  connection is closed, the address is removed from the book and not dialed
  again in this run.
- A node does not dial an endpoint it is connected to, including the endpoint
  an inbound peer claims to listen on.
- Two nodes that dial each other at the same moment may end up with two
  connections. Both are kept; neither side can be made to drop the other's by
  a third party claiming a nonce.

## 12. A brand-new node with no reachable source

A node that has never run has an empty peer book. Stated plainly:

**It can** join the network through any one of:

- a DNS seed that resolves to at least one reachable node;
- a built-in fallback address that is reachable;
- one manual peer: the address of *any* node of the network, obtained by any
  means (a friend, a web page, another device). One address is enough: the
  node asks that peer for addresses and looks itself up in the DHT through
  it, and from then on it no longer depends on that peer. The test
  `a_new_node_joins_through_any_survivor_after_the_bootstrap_node_is_gone`
  shows this with the only bootstrap node switched off;
- a peer book file from a node that has run before.

**It cannot** find the network if none of those is available. A program with
no address of any participant, and no service to ask, has no way to locate
one: there is no broadcast on the internet. This is true of every
peer-to-peer network and no design removes it. If all seeds and all built-in
addresses are unreachable and the user supplies no peer, a brand-new node
stays in the state `Bootstrapping`, keeps retrying its seeds with backoff,
and joins as soon as it is given one working address.

**A node that has run before** is not in this position. It holds up to 1,024
verified addresses and 2 anchors, and reconnects from those without any
seed. The founder's servers going away does not affect it, and it is itself
an entry point for others.

What reduces the dependency on any one party for new nodes:

- the fallback list in a release may contain addresses of nodes run by
  different people, and anyone may publish a list of node addresses;
- any node's address works as a manual peer;
- the seed list is configuration, not consensus: a user can replace it.

## 13. Limits and their place in the code

| Constant | Value | Where |
|---|---|---|
| `BACKOFF_BASE`, `BACKOFF_FACTOR`, `BACKOFF_CAP`, `BACKOFF_JITTER_PERCENT` | 5 s, 2, 3600 s, 20 | `backoff.rs` |
| `BookLimits` defaults | section 4 | `book.rs` |
| `TERRIBLE_FAILURES`, `STALE_NEW_SECS` | 3, 30 days | `book.rs` |
| `TRIED_DROP_FAILURES`, `STALE_TRIED_SECS` | 10, 7 days | `book.rs` |
| `MAX_ANCHORS` | 2 | `book.rs` |
| `MAX_BOOK_FILE` | 8 MiB | `book.rs` |
| `MAX_OUTBOUND_PER_GROUP` | 2 | `manager.rs` |
| `MIN_OUTBOUND_BEFORE_SEEDS` | 2 | `manager.rs` |
| `PARTITION_EXTRA_OUTBOUND` | 2 | `manager.rs` |
| `DISCOVERY_LOOKUPS` | 3 | `manager.rs` |
| `BAN_THRESHOLD`, `MAX_BAN_DURATION`, `MAX_BANS` | 100, 24 h, 4,096 | `score.rs` |
| `PROTECT_BLOCK_PEERS`, `PROTECT_TX_PEERS`, `PROTECT_GROUPS` | 8, 4, 4 | `evict.rs` |
| Timing defaults | sections 6 to 10 | `config.rs` |
