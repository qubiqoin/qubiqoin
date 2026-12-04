# Bootstrap order and running without the founder's servers

A network that needs its founder's servers to start is not decentralized, whatever else is true of it. This page describes how a DNA finds its first peers and what happens when every server the project runs is gone. DNA is what QUBIQOIN Network calls a node.

## The order

{{include:docs/spec/peer-discovery-and-reconnection.md#7. Bootstrap order}}

## Read as a ladder

A DNA climbs only as far as it has to.

1. **Anchors and tried peers.** A DNA that has run before starts from the two outbound peers it remembered at its last save, then from the other peers it has connected to itself. No server is involved.
2. **Manual peers**, named by its operator.
3. **DNS seeds**: names that resolve to addresses of running DNA. They are asked only when fewer than two outbound peers are ready and the book has nothing to dial.
4. **Built-in fallback addresses**: a short list compiled into the release, under the same conditions.
5. **Addresses learned from others**: endpoints of node records found by lookups, then what peers have passed on.

Seeds are a last resort, not a starting point. Only steps 3 and 4 depend on infrastructure that someone has to run.

## If the founder's servers disappear

- **A DNA that has run before does not notice.** Its peer book holds up to 1,024 peers it has connected to itself.
- **A new DNA needs one working address.** Any one. From a friend, a forum post, another project's list. With a single honest peer it learns the rest.
- **Anyone can run a seed.** A DNS seed is a list of addresses; it holds no key and has no authority. A wrong seed can waste a new DNA's time, and cannot make it accept an invalid block.
- **The built-in list is a convenience.** It can be replaced by any release, or by an operator's own list.

Tested on loopback: 40 DNA that knew only one bootstrap address kept all their connections after that DNA was stopped, and a newcomer that was given one survivor's address joined normally.

## A brand-new DNA with nothing reachable

{{include:docs/spec/peer-discovery-and-reconnection.md#12. A brand-new node with no reachable source}}

## What a seed can and cannot do

| A seed can | A seed cannot |
|---|---|
| Give a new DNA its first addresses | Decide which chain is valid |
| Give bad or useless addresses | Make a DNA skip verification |
| See which addresses ask it | See what a DNA does afterwards |
| Go offline | Stop DNA that already know peers |

A new DNA that asks a seed reveals its address to that seed. That is the one privacy cost of bootstrapping from a seed, and using a known peer instead avoids it.

## What the project runs today

{{#prelaunch}}Pre-launch, the project runs the web servers of these two sites and nothing of the network, because the network does not exist yet. The seeds of a release are part of its source, where anyone can read them.{{/prelaunch}}{{#launched}}The seeds compiled into a release are listed in its source.{{/launched}}

## Honest limits

- **The very first DNA of a new operator needs some address from somewhere.** No design removes that. The question is only whether there are many independent sources, and after launch there are as many as there are people willing to publish an address.
- **A new DNA cannot tell an honest first peer from a dishonest one.** It can only verify what it is told. Proof of work and full validation mean that a dishonest first peer can show an old or a short chain, and cannot invent a valid one. Checkpoints in a release narrow that further, at the price of trusting the release. See [what a Light DNA verifies]({{doc:light}}).
- **Not tested beyond loopback.** Real DNS seeds have not been exercised.

## Related

- [How DNA find each other]({{doc:dna-peers}})
- [Ports and firewall]({{doc:dna-ports}})
