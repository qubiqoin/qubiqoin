# What peers can still see, and Tor (planned)

The DNA Map never shows an address. That protects operators from being listed. It does not make a DNA invisible: the peers it talks to necessarily know where it is. This page is about that difference. DNA is what QUBIQOIN Network calls a node.

## What the transport hides

Connections between DNA are encrypted. The key exchange combines X25519 with ML-KEM-768, so that recorded traffic stays confidential even against a future quantum computer, and keys are replaced at regular intervals.

{{include:docs/spec/p2p.md#3.1 What the transport provides}}

A passive listener on the path sees that two addresses exchange encrypted data, how much and when. It does not see blocks, transactions or which messages are sent.

## What it does not hide

**It is not authenticated.** A DNA does not know who its peer is, and an active attacker on the path can sit in the middle of a connection. This is accepted on purpose: there is nothing secret in the peer-to-peer protocol, and every block and transaction is verified on its own merits. An attacker in the middle can drop or delay messages. It cannot make a DNA accept an invalid block.

## What a peer sees

| A direct peer can see | Why it cannot be avoided |
|---|---|
| Your IP address and port | It is the other end of the connection |
| When you are online | The connection exists or it does not |
| Your software version and the kind of DNA | Announced in the handshake |
| Which transactions you send it, and when | That is relay |
| Which blocks you ask for | That is synchronisation |

## The risk that follows

**A peer can guess which transactions are yours.** A DNA that announces a transaction first, before anyone else has it, is probably where it came from. A well-connected observer with many connections can make that guess with some confidence and link a transaction to an IP address.

A wallet on a Light DNA reveals more to the DNA it asks, depending on how it asks. Compact filters exist so that it does not have to name its addresses. See [compact block filters]({{doc:light-filters}}).

## What your internet provider sees

That you run a QUBIQOIN DNA: the ports and the traffic pattern give it away even though the content is encrypted. In some places that matters.

## What reduces exposure today

- **Run your own Full DNA** and connect your wallet to it, so that no stranger's DNA learns your addresses.
- **Do not accept inbound connections** if you do not want to be reachable. A DNA works with outbound connections only, and then it appears to fewer observers. The network needs some DNA that do accept inbound connections.
- **A VPN** moves the question to the VPN provider. It hides your address from peers and shows it to the provider.

## Tor: planned, not built

Support for running a DNA over Tor is planned and **not implemented**, and nothing about it has been tested. The known limits of the peer-to-peer layer, as its specification lists them:

{{include:docs/spec/p2p.md#9. Known limits}}

Until it exists, nothing on these sites should be read as saying that a DNA can be run anonymously.

## What is not collected

- These websites use no analytics. Signing in to Talks sets a session cookie.
- The public API of a DNA does not return peer addresses.
- The search of this documentation runs in your browser.

A web server sees the address of whoever requests a page, like every web server.

## The honest summary

{{include:docs/spec/node-records-and-network-map.md#7. Honest notes on privacy}}

## Related

- [The DNA Map and the no-IP rule]({{doc:dna-map}})
- [The public ledger]({{doc:public-ledger}})
- [Peer-to-peer wire protocol]({{doc:p2p-spec}})
