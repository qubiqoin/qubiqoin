# Ports and firewall

Which ports the QUBIQOIN software uses, which of them should be reachable from the internet, and which must never be. DNA is what QUBIQOIN Network calls a node.

## The ports

{{network_table}}

On mainnet:

| Port | Service | Who should reach it |
|---:|---|---|
| {{spec:p2p_port.mainnet}} | Peer-to-peer: connections between DNA | The internet, if you want to accept inbound peers |
| {{spec:api_port.mainnet}} | DNA API: REST and JSON-RPC | Your own machine. Others only on purpose |
| 40335 | Wallet daemon | **Your own machine only** |

Testnet and devnet use other ports, so that a test DNA and a mainnet DNA can run side by side and cannot be confused.

## Peer-to-peer port

A DNA makes outbound connections without any open port. Opening the peer-to-peer port lets other DNA connect to you.

- **Open it** if you want to help the network. New DNA need someone to connect to.
- **Leave it closed** if you prefer not to be reachable. Your DNA still works fully.
- Behind a home router, opening it means forwarding the port to the machine that runs the DNA.

What is exposed on this port is a protocol with size limits checked before memory is allocated, rate limits per peer and no command that changes a DNA's configuration:

{{include:docs/spec/p2p.md#2. No remote control}}

## API port

The API of a DNA is read-mostly: chain data, the mempool, mining templates, and submitting transactions. It holds no keys.

- By default it listens on loopback: only programs on the same machine can reach it.
- To serve other machines, bind it deliberately and put a firewall rule or a reverse proxy in front. A public API costs bandwidth and CPU, and anyone can use it.
- A miner on another machine needs to reach this port on the DNA it mines against.

The default binds, word for word from the API contract:

{{include:docs/spec/api.md#1. Conventions}}

## Wallet daemon port

The wallet daemon holds keys and can spend. It listens on loopback only, and it should stay that way.

- **Never forward this port.** Never bind it to a public address.
- If another machine must use it, use an authenticated tunnel that you control, not an open port.
- An exchange that needs remote signing should keep the daemon on an isolated machine. See the [exchange integration guide]({{doc:exchanges}}).

The desktop wallet's own local interface is not a public interface either: loopback, a random port, a secret session token, and checks of the `Host` and `Origin` headers.

## A minimal firewall

For a DNA that accepts inbound peers:

| Direction | Port | Rule |
|---|---|---|
| Inbound | {{spec:p2p_port.mainnet}}, TCP | Allow |
| Inbound | {{spec:api_port.mainnet}} and 40335 | Deny from outside |
| Inbound | Everything else | Deny |
| Outbound | Any | Allow |

For a DNA that does not accept inbound peers: deny all inbound, allow outbound.

## Checking from outside

After changing a firewall, test from another network that the peer-to-peer port answers and that the API and wallet ports do not. Do not rely on what the machine says about itself.

## What an open port does not mean

- An open peer-to-peer port does not publish your address on the DNA Map. The map never shows addresses. Your peers know it, as they must. See [what peers can still see]({{doc:dna-privacy}}).
- It does not let anyone control your DNA.
- It does not expose your wallet, as long as the wallet port is closed.

## Not covered here

Exact command-line flags, configuration files and service setup depend on the released software and are published with it, in [Run a Full DNA]({{doc:run-dna}}). NAT traversal and IPv6 sockets have not been tested yet.

## Related

- [DNA (full node) types]({{doc:dna}})
- [Peer-to-peer wire protocol]({{doc:p2p-spec}})
