# QUBIQOIN peer-to-peer protocol

Status: implemented in `crates/qubiqoin-p2p`. This document is normative where
it defines bytes on the wire. Where it and the code disagree, that is a bug to
be reported.

Related documents:

- `peer-discovery-and-reconnection.md`: the peer book, bootstrap, backoff,
  diversity, reputation, partition detection.
- `node-records-and-network-map.md`: node identity, signed node records, the
  DHT, the network map.

The protocol is derived from Genoryn Krypton's `krypton-p2p`. Section 10 lists
every change.

## 1. Scope and non-goals

The peer-to-peer layer moves opaque byte strings between nodes and helps nodes
find each other. It does not validate blocks, transactions or shares: they
travel as byte strings with explicit maximum sizes and the node layer decodes
them. The crate does not depend on `qubiqoin-core`. The network identity is
configuration:

| Item | Type | Use |
|---|---|---|
| magic | 4 bytes | first bytes of every handshake message |
| chain id | 1 to 64 printable ASCII bytes, no space | compared in `Hello` |
| genesis hash | 32 bytes | compared in `Hello`, bound into node records |
| default port | u16 | appended to a DNS seed name without a port |
| DNS seeds | list of names | see `peer-discovery-and-reconnection.md` |
| fallback addresses | list of endpoints | likewise |
| allow private addresses | bool | development networks only |

All integers are little-endian. `H(tag, data)` and `HP(tag, parts...)` are the
tagged SHA3-256 functions of `consensus-v1.md` section 1.1
(`qubiqoin_crypto::hash::tagged`, `tagged_parts`).

## 2. No remote control

This section is a requirement on every implementation and a property of this
one.

1. No party can make a node ban, drop, disconnect or blacklist a peer. Not a
   seed, not the founder, not the holder of any key, not a majority of peers.
2. No party can make a node shut down, stop relaying, change its configuration
   or change its behaviour.
3. The protocol defines no message that carries a ban, a blacklist, a score, a
   kill switch, an alert or a command, and none may be added to the reserved
   message range for that purpose. A message of an unknown type is ignored
   (reserved range) or treated as a protocol error (core range); it is never
   executed.
4. Every score and every ban is formed by a node from what a peer did on that
   node's own connections. Scores are never sent and never received. A ban
   lasts at most 24 hours, is held in memory only, and is gone after a
   restart.
5. A signed node record authenticates one node's statement about its own
   endpoints. It carries no instruction and gives its signer no authority over
   anyone else.
6. Seeds supply addresses and nothing else. A node treats an address from a
   seed like any other unverified address.

In the code: `Handle::ban`, `Handle::disconnect` and `Handle::report` are
callable only by the local node layer; nothing received from the network
reaches them except through the local node's own validation of data that a
peer sent to it. The only inputs to `score.rs` are the local peer session and
the local node layer.

## 3. Transport

### 3.1 What the transport provides

The handshake uses ephemeral keys only. It gives **confidentiality and
integrity against a passive observer**, including one who records traffic now
and owns a quantum computer later (the session key depends on both X25519 and
ML-KEM-768, so breaking one of them is not enough).

It does **not authenticate the peer**. An active attacker in the network path
can run the handshake with each side and read or alter everything. Nothing in
QUBIQOIN relies on knowing who a peer is: **consensus never depends on peer
identity**. Every block, transaction and share is validated on its own merits
whoever delivered it, and a peer that lies is, at worst, a peer that wastes
bandwidth until its local score ends the connection. Node records
(`node-records-and-network-map.md`) authenticate records, not connections.

### 3.2 Handshake bytes

```
initiator -> responder   (1222 bytes)
    magic[4] | version u16 | x25519_public[32] | mlkem768_encapsulation_key[1184]

responder -> initiator   (1126 bytes)
    magic[4] | version u16 | x25519_public[32] | mlkem768_ciphertext[1088]
```

`version` is 2. An implementation accepts the versions `MIN_PROTOCOL_VERSION`
to `PROTOCOL_VERSION` (both 2 today) and uses the lower of its own and the
peer's.

Both X25519 keys and the ML-KEM-768 key pair are generated freshly for each
connection from the operating system's random number generator.

### 3.3 The six-byte prefix

The first six bytes of each handshake message are the magic and the version.
The receiver of a handshake message MUST:

1. read exactly six bytes, under a short timeout (default 3 seconds for the
   responder; the initiator's wait is covered by the handshake timeout);
2. compare the magic, then check the version;
3. on a wrong magic or an unsupported version, close the connection at once,
   without sending anything;

and it MUST do this before it reads any further byte of the message, before it
allocates a buffer for key material, and before any cryptographic operation.
The responder therefore performs no ML-KEM operation for a peer on another
network; the initiator performs key generation (it must, to send its message)
but no decapsulation.

### 3.4 Key derivation

```
ss_m       = ML-KEM-768 shared secret
ss_x       = X25519(own ephemeral secret, peer ephemeral public)
transcript = initiator message (1222 bytes) || responder message (1126 bytes)

base       = HP("Qubiqoin/p2p/X25519-MLKEM768/v2", ss_m, ss_x, transcript)
key_i2r    = HP("Qubiqoin/p2p/i2r/v2", base)
key_r2i    = HP("Qubiqoin/p2p/r2i/v2", base)
session_id = HP("Qubiqoin/p2p/session-id/v2", base)
```

The whole transcript, both prefixes included, is bound into the keys. An
X25519 result that is not contributory (a peer public key of low order) fails
the handshake. `session_id` is public, equal on both ends, and is not an
authentication.

`key_i2r` encrypts frames from the initiator to the responder, `key_r2i` the
other direction.

### 3.5 Frames

```
frame := length u32 | ciphertext[length - 16] | tag[16]
```

- `length` counts the ciphertext and the tag. `16 <= length <= max_frame + 16`.
- Cipher: ChaCha20-Poly1305 (RFC 8439).
- Nonce: four zero bytes, then the direction's frame counter as u64.
- Associated data: the four bytes of `length`.
- `max_frame`: 1,024 bytes until the peer's `Hello` has been accepted; after
  that the largest message the configured payload limits allow, never above
  8,388,608 bytes (8 MiB).

The receiver checks `length` against the limit after reading only those four
bytes. It then reads the body into a buffer that grows as bytes arrive: a peer
that announces a large frame and sends nothing causes no allocation. A frame
that fails authentication, is too long or too short closes the connection. It
is not scored against the peer (the bytes on the wire are not proof of what
the peer sent). After any error a session half refuses every further use.

### 3.6 Rekeying

Each direction counts the frames processed under its current key. After every
`2^20` (1,048,576) frames:

```
key     = H("Qubiqoin/p2p/rekey/v1", key)
counter = 0
```

Both ends compute this from the frame count alone; no message announces it.
The sender rekeys after encrypting its `2^20`-th frame under a key, the
receiver after successfully decrypting it. The two directions are independent.
A counter therefore stays below `2^20` and can never wrap; an implementation
MUST fail the session rather than let a counter or the rekey count overflow.
The old key is erased.

### 3.7 Limits checked before allocation

| Limit | Value | Checked |
|---|---|---|
| Inbound handshakes in progress, total | 64 | at accept, before a task exists |
| Inbound handshakes in progress, per address | 2 | at accept |
| Connections of one address | configuration, default 8 | at accept |
| Inbound peers of one network group | `max(max_inbound / 8, 4)` | at accept |
| Handshake prefix timeout | 3 s | section 3.3 |
| Handshake timeout | 10 s | whole handshake |
| `Hello` timeout | 10 s | after the handshake |
| Idle timeout | 180 s | no frame received |
| Frame length | section 3.5 | after 4 bytes |
| Send queue per peer | 1,024 messages, 128 MiB | on enqueue; over it the peer is dropped |

"Address" means an IPv4 address or an IPv6 /64. "Network group" means an IPv4
/16 or an IPv6 /32. On a network that allows private addresses, non-public
addresses are exempt from the per-address and per-group limits (many nodes of
a development network share one loopback address); the totals always apply.

## 4. Messages

A frame's plaintext is one message: a type byte followed by the body. Lengths
and counts are `u32` unless stated. A decoder MUST reject a length or count
above its bound before allocating, MUST reject a message with bytes left over,
and MUST NOT panic on any input.

`hash` is 32 bytes. `bytes(max)` is a `u32` length followed by that many
bytes, at most `max`. `endpoint` is `4 | ipv4[4] | port u16` or
`6 | ipv6[16] | port u16`; an IPv4-mapped IPv6 address MUST be encoded as
IPv4.

| Type | Name | Body | Bounds |
|---|---|---|---|
| 0 | `Hello` | `version u32, chain_id bytes(64), genesis hash, height u64, best hash, user_agent bytes(64), listen_port u16, nonce u64, capabilities u32` | chain id: 1 to 64 printable ASCII bytes |
| 1 | `Ping` | `nonce u64` | |
| 2 | `Pong` | `nonce u64` | |
| 3 | `GetHashes` | `count, hash[count], max u32` | count <= 128 |
| 4 | `Hashes` | `count, hash[count]` | count <= 2,000 |
| 5 | `GetBlocks` | `count, hash[count]` | count <= 256 |
| 6 | `Block` | `bytes(max_block_bytes)` | default 4 MiB + 1,024 |
| 7 | `Inv` | `count, hash[count], count, hash[count]` (blocks, transactions) | each count <= 2,000 |
| 8 | `GetTxs` | `count, hash[count]` | count <= 2,000 |
| 9 | `Tx` | `bytes(max_tx_bytes)` | default 4 MiB |
| 10 | `GetAddr` | empty | |
| 11 | `Addr` | `count, (endpoint, capabilities u32, last_seen u64)[count]` | count <= 250 |
| 12 | `Shares` | `count, bytes(max_share_bytes)[count]` | count <= 256; default 512 bytes each |
| 13 | `FindNode` | `target[32]` | |
| 14 | `Nodes` | `observed, responder, n u8, record[n]` | n <= 16; see `node-records-and-network-map.md` |
| 15 | `NameMarket` | `expiry u64, bytes(8192)` | |
| 16 | `GetHeaders` | `count, hash[count], max u32` | count <= 128; `Hello` version 2 |
| 17 | `Headers` | `count, bytes(max_share_bytes)[count]` | count <= 2,000; a block header each (300 bytes); `Hello` version 2 |
| 18 to 63 | unassigned core types | | an error |
| 64 to 255 | reserved | any | ignored when unknown |

`max_block_bytes`, `max_tx_bytes` and `max_share_bytes` are configuration,
supplied by the node from its consensus parameters; the largest message they
allow must fit into a frame.

### 4.1 Unknown message types

Types 64 to 255 are reserved for extensions. A node that receives a message of
a reserved type it does not know ignores it; more than 60 such messages a
minute from one peer count as a flood. Types 18 to 63 are reserved for future
versions of this specification; a node must not send one to a peer whose
`Hello` version does not define it, and receiving an unknown one is a protocol
error. No extension may carry a command (section 2).

### 4.2 Hello

Both sides send `Hello` as the first message after the handshake. Until a
valid `Hello` has been received, no other message is accepted and frames are
limited to 1,024 bytes.

- `version`: 2. A peer below `MIN_HELLO_VERSION` (1) is disconnected.
  Version 2 defines `GetHeaders` and `Headers` (types 16 and 17); a node
  sends neither to a peer whose `Hello` says version 1, and a version 1
  node treats them as an unknown core type. Everything else is unchanged
  between the two versions.
- `chain_id`, `genesis`: must equal the receiver's. Otherwise the peer is
  disconnected, and an unverified address that led to it is forgotten.
- `height`, `best`: the sender's tip, for the node layer. Claims, not facts.
- `user_agent`: at most 64 bytes. The receiver replaces every byte that is not
  an ASCII letter, a digit or one of `` /.-_+:()`` and space by `?`. Public
  views show it only when it has the form `name/x.y.z` and `other` otherwise.
- `listen_port`: the port the sender accepts connections on, 0 if none.
- `nonce`: random per process. A node that receives its own nonce has
  connected to itself; it closes the connection and does not dial that address
  again.
- `capabilities`: a bit set. Unknown bits are carried and ignored.

| Bit | Name | Meaning |
|---|---|---|
| 0 (1) | FULL | validates and stores the chain |
| 1 (2) | ARCHIVE | keeps every block and serves old ones |
| 2 (4) | PRUNED | validates everything, keeps only recent blocks |
| 3 (8) | LIGHT | verifies headers, serves nothing |
| 4 (16) | RELAY | accepts many inbound peers and relays for them |
| 5 (32) | MINING | takes part in mining, relays shares |

A second `Hello` on a connection is scored (20 points).

### 4.3 Ping and Pong

A node sends `Ping(nonce)` to each ready peer every 60 seconds (never more
often than every 5) and expects `Pong` with the same nonce within 20 seconds.
A peer that does not answer is unresponsive: the connection is closed, the
address backs off, and the slot is refilled. A node answers at most 12 pings a
minute per peer, with a burst of 6.

### 4.4 GetAddr and Addr

See `peer-discovery-and-reconnection.md` section 6. `last_seen` MUST be a
multiple of 3,600 (rounded down to the hour); a decoder rejects any other
value. `Addr` is accepted only in answer to a `GetAddr` this node sent, within
120 seconds, one list per request.

### 4.5 FindNode and Nodes

See `node-records-and-network-map.md` section 4.

### 4.6 NameMarket

`NameMarket` relays one opaque name-market payload. This layer bounds and
deduplicates it; the node layer validates it and decides whether to relay.

- `payload`: at most 8,192 bytes.
- `expiry`: Unix seconds. A payload that has expired, or expires more than 7
  days ahead, is dropped without a score (clocks differ).
- A node accepts at most 30 payloads a minute from one peer, with a burst of
  30. Beyond that the payload is dropped and scored (2 points).
- A payload seen before (same `expiry` and bytes) is dropped. The last 8,192
  payload identifiers `HP("Qubiqoin/p2p/name-market-id/v1", expiry, payload)`
  are remembered.

### 4.7 Messages for the node layer

`GetHashes`, `Hashes`, `GetBlocks`, `Block`, `Inv`, `GetTxs`, `Tx`, `Shares`,
`GetHeaders`, `Headers` and accepted `NameMarket` messages are handed to the
node layer unchanged. Their semantics are those of the upstream protocol and
are specified with the node; `sync.md` describes how blocks, hashes and
headers are used to follow the chain. This layer enforces only their bounds.

## 5. Rate limits per peer

Token buckets, per connection.

| What | Per minute | Burst | Over the limit |
|---|---|---|---|
| `Ping` answered | 12 | 6 | dropped, 2 points |
| `GetAddr` answered | 1 | 3 | dropped, 1 point |
| `FindNode` answered | 16 | 16 | dropped, 1 point |
| `NameMarket` accepted | 30 | 30 | dropped, 2 points |
| Unknown reserved types tolerated | 60 | 60 | 2 points |
| Node record signatures verified for the peer | 34 | 34 | records dropped unverified |
| `GetAddr` sent to the peer | 1 | 2 | not sent |
| `FindNode` sent to the peer | 12 | 12 | not sent |

The last two rows are a node's limits on itself. They sit below what a peer
answers, so an honest node never runs into a peer's limit.

## 6. Local score and local ban

See `peer-discovery-and-reconnection.md` section 9 for the full table. In
short: a connection collects misbehaviour points; one point is forgiven per
minute; at 100 points the node closes the connection and refuses the address
for one hour (configurable, never more than 24 hours). A message that
authenticates as a frame but does not decode is 100 points at once.

## 7. Events and commands of the crate

`start(config, handler) -> Handle`.

Events to the handler: `PeerConnected { peer, info }` (direction,
capabilities, `Hello` version, claimed height and tip, sanitised user agent),
`PeerDisconnected { peer, reason }`, `Message { peer, message }`. Events of one
peer are delivered in order, one at a time.

Commands: `send`, `broadcast`, `disconnect`, `ban(peer, reason, duration)`,
`report(peer, Report)`, `request_addresses`, `report_chain_health`,
`publish_name_market`, `add_manual_peer`, `remove_manual_peer`, `shutdown`.

Snapshots: `status`, `public_peers` (no addresses), `detailed_peers(requester)`
(addresses; refused unless `requester` is a loopback address), `network_map`
(no addresses).

## 8. Domain tags of this layer

None of these is a consensus tag. They are defined in
`crates/qubiqoin-p2p/src/tags.rs`; they should be added to the registry in
`qubiqoin-crypto::domains` when that crate is next changed.

| Tag | Use |
|---|---|
| `Qubiqoin/p2p/X25519-MLKEM768/v2` | session key derivation |
| `Qubiqoin/p2p/i2r/v2`, `Qubiqoin/p2p/r2i/v2` | directional frame keys |
| `Qubiqoin/p2p/session-id/v2` | public session identifier |
| `Qubiqoin/p2p/rekey/v1` | rekeying |
| `Qubiqoin/node-id/v1` | node id, and ML-DSA-87 context of node signatures (registered) |
| `Qubiqoin/node-record/v1` | message signed by a node record |
| `Qubiqoin/p2p/peerbook/v1` | peer book file checksum |
| `Qubiqoin/p2p/node-key-file/v1` | node identity file checksum |
| `Qubiqoin/netmap/node/v1` | node name in map observations |
| `Qubiqoin/netmap/peer/v1` | peer name in the public peer list |
| `Qubiqoin/p2p/name-market-id/v1` | duplicate suppression of name-market payloads |

## 9. Known limits

- The transport is unauthenticated (section 3.1).
- A directly connected peer sees this node's IP address. See
  `node-records-and-network-map.md` section 7.
- Message types 3 to 9 and 12 are bounded here but rate-limited by the node
  layer, as upstream.
- A probe connection (a DHT query or an address test) is a new connection with
  fresh per-connection rate limits on the far side. What bounds it is the cost
  of a handshake and the far side's per-address connection limit.

## 10. Changes from Genoryn Krypton

| Upstream | Here |
|---|---|
| Protocol version written, never checked | Checked in the six-byte prefix; unsupported versions refused |
| Magic compared after the whole hello, ML-KEM key included, was read | Magic and version read alone and checked before any further read, allocation or cryptography |
| One key per direction for the life of the connection | Deterministic rekey every `2^20` frames |
| Length prefix not authenticated; body buffer allocated up front | Length is associated data; buffer grows as bytes arrive |
| KDF tag `Krypton/p2p/X25519-MLKEM768/v1` | `Qubiqoin/p2p/X25519-MLKEM768/v2`, plus a session id |
| `Hello` handled by the node; no capabilities | Handled here; capability bit set; user agent sanitised |
| `Addr` is a list of strings | Typed entries with capabilities and an hour-rounded time |
| Any unknown message type is fatal and bans | Reserved range ignored; core range a protocol error |
| First malformed message bans the address for 24 hours | Local score; ban of 1 hour by default, 24 hours at most |
| Fixed 8-second redial; failed addresses forgotten | Randomized exponential backoff; history kept |
| `peers.txt`, a bare address list | Versioned peer book with provenance, written atomically |
| No reputation, no outbound diversity rule, no DHT | See the two companion documents |
