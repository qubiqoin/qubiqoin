# How DNA find each other

A DNA that has just started knows nobody. Within seconds it has to find honest peers, without relying on any single server, and without letting an attacker fill its address book. DNA is what QUBIQOIN Network calls a node.

## The requirement

{{include:docs/spec/peer-discovery-and-reconnection.md#1. The requirement}}

## Where addresses come from

{{include:docs/spec/peer-discovery-and-reconnection.md#2. Sources of addresses}}

## The peer book

A DNA keeps what it has learned in a peer book with two tables.

| Table | Holds | Size |
|---|---|---:|
| `tried` | Addresses this DNA has itself connected to successfully | 1,024 |
| `new` | Addresses it has only heard about | 4,096 |

The distinction matters. Anyone can tell a DNA about a million addresses. Only a real, working peer can get an address into `tried`. Outbound connections prefer `tried`, so a flood of invented addresses cannot push out the peers a DNA already knows to be real.

The exact rules for both tables, with what is stored per entry, are in sections 4 and 5 of the [specification]({{doc:spec-discovery}}).

There is deliberately no command to clear the book. A DNA that could be told to forget its peers could be isolated by whoever tells it.

## Which peers a DNA connects to

- **Eight outbound connections**, chosen by the DNA itself.
- **At most two per network group**, so that one hosting provider cannot supply all of a DNA's peers.
- **Inbound connections** fill separate slots and never replace outbound ones. An attacker who opens many inbound connections does not get to choose a DNA's view of the chain.

## Asking peers for more peers

Connected peers exchange addresses on request, with limits on how many and how often. A DNA does not believe an address until it has connected to it.

A second mechanism spreads signed node records through iterative lookups: a DNA asks the peers closest to a target identifier, then the peers they return, and so on. Records are signed by the DNA they describe, so a third party cannot forge one, and verifying a record is bounded in cost. See [node records and the network map]({{doc:spec-node-records}}).

## Address policy

{{include:docs/spec/peer-discovery-and-reconnection.md#3. Address policy}}

## What an attacker can try

**Eclipse.** Surround a DNA so that all its peers are the attacker's. Then feed it a false chain or hide blocks from it. The peer book's `tried` table, the limit per network group, outbound connections the DNA chooses itself and peers kept across restarts are the defences. They raise the cost; they do not make an eclipse impossible for an attacker who controls the victim's network connection.

**Poisoning.** Flood the book with useless addresses. The separation of `new` from `tried`, and the address policy below it, limit the damage.

**Sybil identities.** Create many DNA. Nothing prevents that. A DNA does not trust peers: it verifies every block and every signature itself, so many dishonest peers can delay it, and cannot make it accept an invalid chain.

## What was tested

Forty DNA on one machine, each knowing only one bootstrap address, all filled their eight outbound slots. After the bootstrap DNA was stopped, all 39 others refilled their connections within about two seconds, and a new DNA that was given the address of one survivor reached nine peers. That is a loopback test. Behaviour across the real internet, with NAT and IPv6, has not been run.

## Related

- [Bootstrap order]({{doc:dna-bootstrap}})
- [Reconnection and backoff]({{doc:dna-reconnect}})
- [Specification: peer discovery and reconnection]({{doc:spec-discovery}})
