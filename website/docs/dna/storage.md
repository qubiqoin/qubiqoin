# How a DNA stores the chain

A DNA must be able to stop at any moment, by a crash or a power cut, and start again with a consistent chain. It must also notice when its disk returns something other than what was written. This page summarises how the store does both. DNA is what QUBIQOIN Network calls a node.

## One rule above the others

**A block is applied in one database transaction, or not at all.** The unspent outputs it changes, the names, the reward accounts, the filters, the supply totals and the record needed to undo it are committed together. There is no moment at which the disk holds half a block.

{{include:docs/spec/store.md#3. Atomicity}}

## Three modes

{{include:docs/spec/store.md#8. Node modes}}

In short:

| Mode | Keeps | Can serve | Good for |
|---|---|---|---|
| Full | Every block and the current state | Blocks to peers, proofs to light clients | Most operators |
| Archive | Everything, plus history indexes | Address history, name history, the explorer | Explorers, exchanges |
| Pruned | The current state and recent blocks, at least 2,880 | Recent blocks only | Small disks |

All three verify every block and every signature. Pruning discards old block data after it has been verified. It does not lower what the DNA has checked.

## Undo records

To switch to a better branch, a DNA must reverse blocks exactly.

{{include:docs/spec/store.md#4. Undo record}}

Tested: a chain of 1,100 blocks was replaced by a branch of 1,150 blocks and switched back, and the state digest after each switch equalled that of a store built fresh from the same blocks.

## The supply is checked before every commit

{{include:docs/spec/store.md#7. Supply accounting and state digest}}

See [the supply invariant]({{doc:money-invariant}}).

## When the disk lies

{{include:docs/spec/store.md#9. Corruption handling}}

Tested: random single-bit damage across every table never caused a panic and was never missed in consensus data.

## After a crash

{{include:docs/spec/store.md#10. Crash behaviour}}

## Disk space

No figure is published, because none has been measured on a real chain. What can be said from the rules:

- A full block is {{spec:block_bytes}} bytes, and there are 1,440 blocks per day at the target. A chain of always-full blocks would grow by about 5.6 GiB per day. Real blocks are full only when demand fills them.
- Almost all of a block is signatures. A Pruned DNA keeps the current set of unspent outputs, which is small because an output is 41 bytes, and discards old signatures.
- An Archive DNA keeps everything and adds indexes.

## What has not been tested

{{include:docs/spec/store.md#12. Not tested}}

## For operators

- **Do not copy the data directory of a running DNA.** Stop it first, or the copy may be inconsistent.
- **A DNA that reports corruption is doing its job.** Check the disk, then let the DNA rebuild what it says it must.
- **Back up wallets, not chain data.** The chain can be downloaded again from any peer. A wallet cannot.

## Related

- [DNA (full node) types]({{doc:dna}})
- [Chain store specification]({{doc:spec-store}})
