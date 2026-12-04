# What a Light DNA verifies, and what it does not

A Light DNA is a wallet-sized participant: it does not download and check every transaction. It checks what it can check cheaply, and for the rest it relies on the proof of work behind the chain. This page states where that line runs. DNA is what QUBIQOIN Network calls a node.

## The rule the protocol is built on

{{include:docs/spec/light-client.md#1. The rule this protocol is built on}}

## What it checks itself

**Every header.** A header is {{spec:header_bytes}} bytes. A Light DNA verifies the proof of work, the difficulty and the timestamps of every header it accepts, from genesis or from a checkpoint. KryptoHash can be verified without the mining dataset, so this is cheap enough for a phone.

{{include:docs/spec/light-client.md#3.1 Every header is verified}}

**That a transaction is in a block.** Given a transaction and a Merkle path, it checks that the path leads to the root in a header it has verified.

**The signatures of a transaction it cares about**, when it chooses to: the specification has a section on checking signatures on the device.

**Which blocks concern its wallet**, using compact filters, without telling anyone its addresses. See [compact block filters]({{doc:light-filters}}).

## What it does not check

- **That every transaction in a block is valid.** It does not see them.
- **That no coins were created out of nothing.** The supply invariant is checked by Full DNA. A Light DNA trusts that a chain with the most work was built by miners who followed the rules, because blocks that break them are rejected by every Full DNA and their work is wasted.
- **That an output it is paid with was not already spent**, beyond what an inclusion proof in the most-work chain implies.

This is the same trust a simplified-payment-verification wallet has in Bitcoin: honest miners in the majority, and at least one honest source of headers.

## What a Light DNA contributes, and what it does not validate

{{include:docs/spec/light-client.md#13. What a light DNA contributes, and what it does not validate}}

## Several sources

A single server can lie by omission: it can hide a block, or show an old tip. Asking several independent sources, and taking the chain with the most verified work, defeats that as long as one of them is honest.

{{include:docs/spec/light-client.md#8. Several sources}}

## Checkpoints

{{include:docs/spec/light-client.md#3.2 Checkpoints}}

A checkpoint compiled into a release saves a new Light DNA from verifying the oldest headers, at the price of trusting that release for that point in the chain.

## Bounds

A Light DNA runs on small devices and talks to strangers, so everything it accepts is bounded.

{{include:docs/spec/light-client.md#11. Bounds}}

## What is not specified or not implemented yet

{{include:docs/spec/light-client.md#14. Not specified or not implemented yet}}

## Choosing

| If you | Use |
|---|---|
| Hold amounts you could not afford to lose, or accept payments as a business | A Full DNA of your own |
| Want a wallet on a phone or a small computer | A Light DNA, with several sources |
| Operate an exchange or an explorer | An Archive DNA |

## Related

- [Verification levels compared]({{doc:light-levels}})
- [Light-client protocol, in full]({{doc:spec-light}})
- [DNA (full node) types]({{doc:dna}})
