# Devnet smoke test with the real binaries

First end-to-end run of QUBIQOIN's own `qubiqoind` and `qubiqoin-miner`
together. Scope: one machine, loopback only, devnet parameters. This is not a
test of a real network.

| Field | Value |
|---|---|
| Date | 2026-12-04 |
| Host | Windows 10.0.26300, Intel Core i9-13900K; the machine was under heavy load from other builds |
| Binaries | `cargo build --release -p qubiqoind -p qubiqoin-miner`, rustc 1.98.0 |
| Driver | `python tools/devnet/smoke.py --blocks 30 --threads 2` |
| Network | devnet, chain id `qubiqoin-devnet-1`, genesis `d9de70f5641d2ea7...`, `--no-seeds`, loopback peers only |
| Miner | CPU backend, 2 threads; payout address derived from a public label with no key (unspendable test coins) |
| Result | **20 checks passed, 0 failed**; exit status 0; no process left running |

The driver talks to the nodes only through their public HTTP API and stops
every process with the documented `stop` line on standard input.

## Output

```
[PASS] three nodes answer on devnet: chain_id qubiqoin-devnet-1
[PASS] identical genesis hash: d9de70f5641d2ea7
[PASS] first block mined by the real miner: 0.5 s after miner start
[PASS] 30 blocks produced: 113 s
[PASS] three nodes agree on the tip: node0@30, node1@30, node2@30
[PASS] supply invariant on node0: height 30: issued 15000000000 = pool 4114653305 + unpaid 0 + utxo 10885346695
[PASS] supply invariant on node1: height 30: issued 15000000000 = pool 4114653305 + unpaid 0 + utxo 10885346695
[PASS] supply invariant on node2: height 30: issued 15000000000 = pool 4114653305 + unpaid 0 + utxo 10885346695
[PASS] payouts were made: 6 payouts in 30 blocks
[PASS] miner account is visible
[PASS] restarted node catches up: node0@38, node1@38, node2@38 in 1.0 s
[PASS] mining continues without the first node: node1 at 44
[PASS] survivors agree: node1@44, node2@44
[PASS] a new node syncs from a survivor alone: node1@44, node2@44, node3@44 in 1.6 s
[PASS] supply invariant on node1 after churn: height 44: issued 22000000000 = pool 3966105116 + unpaid 1316508497 + utxo 16717386387
[PASS] supply invariant on node2 after churn: height 44: issued 22000000000 = pool 3966105116 + unpaid 1316508497 + utxo 16717386387
[PASS] supply invariant on node3 after churn: height 44: issued 22000000000 = pool 3966105116 + unpaid 1316508497 + utxo 16717386387
[PASS] /v1/peers carries no address
[PASS] every process stopped cleanly on `stop`: node2 (first stop)=0, miner (first)=0, node0=0, miner (last)=0, node1=0, node2=0, node3=0
[PASS] peer book written on shutdown: nodes with a peer book: [0, 1, 2, 3]
```

## Repeated after the share window changed to 4 blocks

The share inclusion window is part of the genesis commitment, so decision
0002 changed the devnet genesis (now `fabd4908f16cc2b3...`). The same driver
was run again on 2026-12-04 with rebuilt binaries: **20 checks passed, 0
failed**; 30 blocks in 59 s; restart catch-up in 0.6 s; a new node synced from
one survivor in 0.5 s. The miner's log shows 930 accepted and 28 stale or
rejected solutions, so shares are still being included in time with the
shorter window on loopback. Latency on a real network is not covered.

## Repeated under the difficulty rule of decision 0004

The difficulty rule is part of the genesis commitment, so decision 0004
changed the devnet genesis again (now `3f34fdb367b81939...`). The same
driver was run on 2026-12-05 with binaries built from the exported index of
the commits of that day (`--base-port 42450`): **20 checks passed, 0
failed**; 30 blocks in 5 s (the difficulty now rises by at most 1.7 % a
block, so a fresh devnet mines fast for longer); restart catch-up in 1.1 s;
a new node synced from one survivor in 0.5 s; supply invariant on every
node before and after the churn.

## What this shows

- The real miner obtains work from the real node, and its blocks and shares
  are accepted.
- Three nodes stay on one chain, and each node's own accounting satisfies
  `issued = pool + unpaid credits + unspent outputs` with `issued` equal to
  5 QBQ per block.
- Payouts happen on the devnet schedule.
- A stopped node catches up after restart.
- After the node that the others were pointed at is stopped, the rest keep
  mining and agreeing, and a new node given only one survivor's address
  downloads the whole chain.
- Graceful shutdown works and writes the peer book. (The upstream reference
  could not be stopped cleanly from a script on Windows; see
  `reference-devnet.md`.)

## What this does not show

- Anything about a real network: different machines, NAT, latency, DNS seeds.
- Transactions. Every block here was empty; no wallet existed yet.
- Competing miners, forks or reorganizations between nodes.
- GPU mining against the node, or STANDARD (mainnet-size) parameters.
- Q-ID operations through the node.
- Long runs: difficulty had not settled in 44 blocks.
