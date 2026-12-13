# DNA (full node) types

## What a DNA is

DNA is what QUBIQOIN Network calls a node: a computer running the software that connects to other DNA, checks blocks and transactions against the consensus rules, and relays what is valid. The network is nothing but its DNA. Nobody needs permission to run one, and no DNA is special.

{{#prelaunch}}
<!--html-->
<div class="notice warn" role="note" data-prelaunch><div><b>The software is not released yet.</b> This page describes the roles a DNA can take. Storage figures, commands and settings are documented from the released software, in the guide <a href="{{org}}/docs/dna/run-a-full-dna/">Run a Full DNA</a>.</div></div>
<!--/html-->
{{/prelaunch}}

## The types

| Type | Verifies | Keeps | Serves |
|---|---|---|---|
| Full DNA | Every block, transaction and signature, from the genesis block | The whole chain and the set of unspent outputs | Blocks and headers to peers, the REST API and JSON-RPC |
| Light DNA | Headers, proof of work, difficulty, time and header proofs; its own outputs through compact block filters | Headers and its own outputs | Nothing to others |
| Archive DNA | Everything a Full DNA does | Additional indexes: by address, name history and the rich list | Address pages, name history, rich list and distribution |
| Pruned DNA | Everything a Full DNA does | Recent blocks and the set of unspent outputs; old blocks are discarded | No old blocks |
| Mining DNA | Everything a Full DNA does | As a Full DNA | Work for miners, and it accepts their shares and blocks |
| Bootstrap DNA | Everything a Full DNA does | As a Full DNA | A well-known first contact that tells new DNA about other peers |
| Relay DNA | The messages it forwards | Documented with the release | Forwards blocks and transactions between peers |

### Full DNA

A Full DNA trusts nothing it is told. It verifies every header, every proof of work, every transaction and both post-quantum signatures of every input, and it checks the supply invariant after every block. This is the reference for what is true on the network. In the API it reports the capability `full`.

### Light DNA

A Light DNA does not download every block. It verifies every header it accepts: linkage, proof of work, the required difficulty and the time rules, and it uses the header commitments (a Merkle mountain range) to check that a block belongs to the chain. It finds its own outputs with compact block filters, which lets it ask for the blocks that matter without telling a server which addresses it owns. Wallets are Light DNA by default.

### Archive DNA

A Full DNA that also keeps indexes that consensus does not need: the history and unspent outputs of every address, the history of every name, and the rich list. Explorer views that depend on them are marked **[archive]** in the [API reference]({{org}}/docs/api/). A DNA without the index answers such a request with `501 not_available_in_this_mode`. Capability: `archive`.

### Pruned DNA

A Full DNA that verifies everything and then discards old blocks to save disk space. It is as secure for its owner as a Full DNA, but it cannot serve old blocks to others. Capability: `pruned`.

### Mining DNA

A Full DNA that miners connect to. It hands out block templates, receives shares and blocks from miners and relays them. The miner software only hashes; the DNA does the validation.

### Bootstrap DNA

Also called a Seed DNA. A new DNA needs one address to find its first peers, and a Bootstrap DNA is such an address. It is a starting point, not an authority: it has no key the network obeys, and a DNA that has found peers no longer depends on it.

### Relay DNA

A DNA whose role is to forward valid blocks and transactions between peers. It appears as kind `relay` in the network map. Its configuration is documented with the released software.

## Tor

Support for reaching and serving DNA over Tor is **planned**. It is not available, and no page here describes it as working.

## Ports

| | Mainnet | Testnet | Devnet |
|---|---:|---:|---:|
| Peer-to-peer | 40333 | 41333 | 42333 |
| REST API and JSON-RPC | 40334 | 41334 | 42334 |
| Wallet daemon | 40335 | 41335 | 42335 |

By default the API listens on the local machine only (`127.0.0.1`). The node API is designed to be safe to publish behind a reverse proxy. The wallet daemon is never published.

## What a DNA tells others about its peers

The public peer list uses temporary keyed identifiers. The [DNA Map]({{com}}/network/#map) reports a node identifier, kind, capabilities, version when available, connection state and last-seen hour. Neither view includes a peer IP address. Individual map entries have no country or coordinates. With a local country database, a DNA can publish separate country totals and draw them at country centres. See [the map’s data rules]({{doc:dna-map}}).

That hides addresses from people who only read the map. It does not hide them from the network: DNA that connect to each other see each other's IP address, as on any internet connection, and a DNA that accepts connections publishes how to reach it in a signed record, as it must for others to find it. Until Tor support exists, someone who needs to hide their IP address from peers has to use their own means, such as a VPN.

Links between DNA are encrypted opportunistically, with a session key that depends on both X25519 and ML-KEM-768. The encryption does not prove who a peer is, and nothing in consensus depends on a peer's identity.

## Which one should I run?

- To use QBQ: the wallet, which is a Light DNA.
- To verify everything yourself, or to mine with your own node: a Full DNA.
- To run an explorer or an exchange integration: an Archive DNA.
- On a small disk: a Pruned DNA.
