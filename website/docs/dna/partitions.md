# Partition detection and healing

A partition is a DNA, or a group of DNA, cut off from the rest of the network. A partitioned DNA can go on believing that its small world is the whole chain. This page describes how a DNA notices, what it does, and what it tells its operator. DNA is what QUBIQOIN Network calls a node.

## The rule

{{include:docs/spec/peer-discovery-and-reconnection.md#10. Partition detection}}

## Why it matters

A DNA that is cut off does not see new blocks. Its wallet shows a balance that may be out of date, payments it has "received" may exist only on a branch nobody else has, and a miner behind it wastes its work on blocks that will be thrown away.

Worse is a partition made on purpose: an attacker who controls a DNA's connections can show it a chain of the attacker's choosing. That is an eclipse, and the first defence against it is noticing.

## Signs a DNA can observe

- **Too few outbound peers.** A DNA that cannot keep its outbound slots filled is at least badly connected.
- **All peers from one place.** Peers that share a network group may share an owner.
- **No new block for much longer than expected.** At a 60-second target, a long silence is unlikely on a healthy network. It is not proof: hashrate can fall.
- **Peers that report a lower height than the DNA has**, or all the same height.
- **All peers lost at the same moment.** Usually the DNA's own connection.

No single sign is proof. They are reasons to look for peers elsewhere.

## What a DNA does

When the signs appear, the DNA starts a discovery round: it looks for peers outside the set it has, including from sources it normally leaves for last. It keeps the peers it has. The aim is to add independent connections, not to replace the existing ones.

If the new peers know a chain with more work, the DNA validates it and reorganizes to it like to any better chain. Healing a partition is therefore nothing special: it is ordinary fork choice once the two sides can talk again.

## What it tells the operator

{{include:docs/spec/peer-discovery-and-reconnection.md#10.1 State for display}}

A wallet that runs on such a DNA should show that state plainly, and should not present balances as final while the DNA says it may be isolated.

## When two sides rejoin

- Both sides have valid chains. The one with more accumulated work wins.
- Transactions that were confirmed only on the losing side go back to the mempool if they are still valid, and are otherwise gone.
- Mining rewards paid on the losing side never existed. This is one reason rewards mature only after {{spec:maturity.mainnet}} blocks.
- The longer the partition, the deeper the reorganization on the losing side.

## What a user should take from this

- **Confirmations count for less while a DNA is badly connected.** Six blocks seen by an isolated DNA prove little.
- **Run your own Full DNA with several independent peers** if you accept large payments. The more independent the peers, the harder the eclipse.
- **A sudden deep reorganization is a signal**, not just a nuisance. The network page of qubiqoin.com shows the depth of recent reorganizations once the network runs.

## Limits

- **A DNA cannot prove that it is not partitioned.** It can only fail to find evidence that it is.
- **An attacker who controls the network path** can keep a DNA isolated for as long as they control it. Detection tells the operator; it does not break through.
- **The thresholds are heuristics.** They are constants in the specification and have not been tuned on a real network.
- **Not tested beyond loopback.**

## Related

- [How DNA find each other]({{doc:dna-peers}})
- [Reconnection and backoff]({{doc:dna-reconnect}})
- [Threat model]({{doc:sec-threat}})
