# Run a Full DNA (full node): qubiqoind

`qubiqoind` is the program that makes a computer a Full DNA: it validates and stores the chain, relays blocks, transactions and shares, and serves the REST and JSON-RPC API that wallets, miners, the explorer and exchanges use. DNA is what QUBIQOIN Network calls a node. This page keeps the word "node" where the program, its options and its API use it.

See [Install QUBIQOIN]({{doc:install}}) for current packages and [building from source]({{doc:dev-build}}) for a local build. Check the network explicitly before starting the program. The released Full DNA defaults to mainnet.

**Historical example.** The recordings on this page come from an early development build. That build refused mainnet before launch as shown below.

{{recorded:node-mainnet-refused}}

The examples below ran on a **development network** (devnet) on one machine: test coins without value, with shortened waiting periods. Nothing here is a statement about mainnet performance or storage.

## Every option, from the program itself

This is the output of `qubiqoind --help`, unchanged. If an option is not in this list, the program does not accept it.

{{help:qubiqoind}}

## A recorded start

A new DNA is started with an empty data directory and one peer to connect to. The lines below are the command and what the program printed, recorded on 2026-12-04.

{{recorded:node-start}}

What the options did:

| Option | In this run |
|---|---|
| `--network devnet` | The development network. Without it the default is mainnet, which is refused |
| `--data-dir` | Where the chain database, the node identity and the peer book are kept |
| `--listen 127.0.0.1:42712` | The peer-to-peer address. The default is every address of the machine, on the network's port |
| `--rpc 127.0.0.1:42713` | The API address. The default is the loopback address, on the network's API port |
| `--peer 127.0.0.1:42700` | A peer to connect to. Repeatable |
| `--no-seeds`, `--allow-private-peers` | For a private network on one machine: no DNS seeds, and loopback addresses are accepted as peers. The second is for development networks only |
| `--stdin-control` | Stop cleanly on the line `stop`; see below |

The line `qubiqoind ready api=... p2p=...` is printed once, when both ports answer. A script can wait for it.

The new DNA then downloaded and verified the whole chain of its peer. On this run that was:

{{recorded:node-sync-time}}

That is a chain of a few hundred small blocks over the loopback interface. It says nothing about the time a long chain takes over a real network.

## Ask it what it knows

The API answers on the address given with `--rpc`. `GET /v1/info` is the first thing to ask:

{{recorded:node-info}}

`synced` says whether the DNA considers itself caught up with its peers; `best_peer_height` is the highest height a peer has claimed, which is a claim and nothing more. Every route is described in the [REST reference]({{doc:api-rest}}), with recorded answers on the [REST examples]({{doc:rest-examples}}) page.

One route is for the operator alone. `GET /v1/node/self` answers only requests that reach the API directly from the same computer:

{{recorded:node-self}}

It carries no address: only whether the DNA listens, how many peers it has in each direction, the size of its peer book and its storage mode.

## Modes: full, archive, pruned

`--mode` decides what is kept:

- `full` (the default) keeps every block. It serves blocks, transactions and names. It does **not** keep the indexes by address.
- `archive` keeps every block **and** the address, name-history and rich-list indexes. The explorer's address pages, rich list, distribution and name history need it. On a DNA without it those routes answer `501` with the code `not_available_in_this_mode`. This was checked: the explorer was run against one `full` and one `archive` DNA of the same network.
- `pruned` keeps recent blocks only; `--prune-keep` sets how many (default 10,080). The pruned mode was not run for this page.

## Ports

{{network_table}}

- The **peer-to-peer port** is the one to open in a firewall if other DNA should be able to connect to yours. A DNA without an open port still works: it connects outwards.
- The **API port** listens on the loopback address unless you say otherwise. It is safe to publish behind a reverse proxy, as described next. It is not meant to be exposed directly.
- The **wallet daemon port** belongs to another program and is never published. See [the wallet daemon]({{doc:walletd}}).

`--portmap` asks a home router to open the peer-to-peer port, `--relay` accepts many inbound peers, and `--reach` answers the question "can my DNA be reached from outside" for a public DNA behind a proxy. They are listed in the help text above. None of the three was run for this page.

## The API behind a reverse proxy

The API tells two kinds of callers apart, and a proxy has to respect that.

- A request that reaches the API **directly from the same computer** is taken to be the computer's own software: the wallet, the miner. It is not rate-limited. To keep other websites in the same browser out, such a request is refused when its `Origin` or `Host` header names anything but this computer.
- A request that carries the header **`X-Real-IP`** is taken to come through a reverse proxy on the same machine, on behalf of that client address. It is answered whatever its origin, and it is counted against per-client request budgets.

A reverse proxy in front of the API therefore **must set `X-Real-IP` to the client's address**, and must not pass a value the client sent. Recorded from the same DNA, three requests for the same route:

{{recorded:node-headers}}

The first is a page served by this computer. The second is a page of another website, without a proxy: refused. The third is the same request as a proxy would forward it: answered. In every answer the DNA itself sends `Access-Control-Allow-Origin: *` for reading; a proxy does not have to add it.

Writing is narrower than reading. A `POST` that carries an `Origin` header is accepted only from pages of this computer and from the origins named with `--api-origin`. `--api-host` names the host names the API answers to when a proxy passes no `X-Real-IP`; letting the proxy set the header is the better way.

## Stopping

`Ctrl-C` stops the program in order. For a script, start it with `--stdin-control` and write the line `stop` to its standard input. Recorded:

{{recorded:node-stop}}

The peer book is written on the way out, so the next start finds its peers again. During the work on these pages the two DNA of the test network were also killed once without warning, by a fault outside the programs. Both started again from their databases without a repair step, agreed on the same tip, and the supply invariant held. That is one observation, not a test of power loss.

## What was not run for this page

- Testnet and mainnet behaviour in the current release.
- More than one machine, a firewall, a home router, a public address.
- The pruned mode, `--portmap`, `--relay` and `--reach`.
- A chain longer than a few hundred blocks, and the proof-of-work parameters of the real network.
- Packages for Linux and a Docker image. They are being finished and have their own page, which says so: [Linux packages and Docker]({{doc:linux-docker}}).

## Related

- [DNA (full node) types]({{doc:dna}})
- [Ports and firewall]({{doc:dna-ports}})
- [How a DNA stores the chain]({{doc:dna-storage}})
- [Partition detection and healing]({{doc:dna-partitions}})
- [Run the miner]({{doc:mining-run}})
- [REST reference]({{doc:api-rest}})
