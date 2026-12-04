# Local-only reputation

Every DNA keeps its own opinion of its peers and acts on it alone. There is no shared blacklist, no vote and no message by which one DNA can tell another whom to refuse. Nobody can ban a DNA from the network. DNA is what QUBIQOIN Network calls a node.

## Why not a shared list

A network-wide ban is a weapon. If DNA accepted ban announcements, whoever could forge or flood them could cut honest participants off, and whoever maintained the list would decide who may take part. A coin with no admin key in consensus should not have one in its network layer either.

So each DNA judges only what it sees itself, and its judgement binds only itself.

## Three separate things

| Mechanism | About | Lifetime | Effect |
|---|---|---|---|
| Misbehaviour points | One connection | Until it closes | Enough points close the connection |
| Book score | One address | Stored in the peer book | Decides how soon the address is tried again |
| Local ban | One address | At most 24 hours | This DNA refuses that address for that time |

## Misbehaviour points

{{include:docs/spec/peer-discovery-and-reconnection.md#9.1 Misbehaviour points (per connection)}}

## Book score

{{include:docs/spec/peer-discovery-and-reconnection.md#9.2 Book score (per address)}}

## Local ban

{{include:docs/spec/peer-discovery-and-reconnection.md#9.3 Local ban}}

## What the limits are for

**A ban ends.** At most 24 hours. Addresses change hands: the address that misbehaved today may belong to an honest home connection tomorrow. A permanent ban would punish whoever inherits the address.

**A ban is never relayed.** There is no message type for it. A DNA cannot ask its peers whom they have banned, and cannot tell them.

**A ban is about an address, not an identity.** A determined attacker changes address. That is accepted: the purpose is to stop wasting resources on a peer that is misbehaving now, not to exclude anyone.

## What counts as misbehaviour

Things a DNA can verify itself:

- Bytes that do not parse, or messages over the size limits.
- More messages than the rate limits allow.
- Blocks or transactions that are invalid in a way an honest peer could not have missed, for example a bad proof of work.
- Breaking the handshake or the framing rules.

Things that do **not** count:

- Being slow or going offline. That lowers a book score. It is not an offence.
- Sending a transaction this DNA's relay policy rejects but another's might accept.
- Being on another version, or being new.
- What some other DNA says about the peer.

## What an operator can do

An operator decides about its own DNA: which peers to add by hand, whether to accept inbound connections, which ports to open. The limits per peer are in the wire protocol:

{{include:docs/spec/p2p.md#5. Rate limits per peer}}

And the rule that no peer can command a DNA:

{{include:docs/spec/p2p.md#2. No remote control}}

## What reputation is not

- **Not a quality score of a DNA for the public.** The DNA Map shows kind and state, never a rating.
- **Not a defence against a large attacker.** Someone with many addresses is slowed, not stopped. The defence against false data is that every DNA verifies everything.
- **Not consensus.** Two DNA can hold opposite opinions of the same peer and agree on every block.

## Related

- [How DNA find each other]({{doc:dna-peers}})
- [What peers can still see]({{doc:dna-privacy}})
- [Peer-to-peer wire protocol]({{doc:p2p-spec}})
