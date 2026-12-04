# Sighash flags and when to use each

A sighash flag says which parts of a transaction a signature commits to. Everything a signature commits to cannot be changed without making it invalid. Everything it leaves out can be changed by anyone, so the default commits to everything.

## The six flags

{{include:docs/spec/consensus-v1.md#6.1 Flags}}

## What each one means in practice

| Flag | Signer is saying | Safe to use when |
|---|---|---|
| ALL | "I approve exactly this transaction." | Always. This is the default for every payment |
| NONE | "I approve spending my input; I do not care where the money goes." | Almost never. Anyone who sees it can redirect the outputs |
| SINGLE | "I approve my input and the one output at my position." | A protocol in which each party funds its own output |
| ALL with ANYONECANPAY | "I approve these outputs; others may add inputs." | Crowdfunding-style transactions: fixed outputs, inputs added by several payers |
| NONE with ANYONECANPAY | "I give this input to whoever completes the transaction." | Not for wallets. It is a signed blank cheque |
| SINGLE with ANYONECANPAY | "I approve this input and this one output; the rest is open." | Atomic sales: the seller signs its name input and its payment output, and the buyer adds the rest |

## The case that matters: an atomic name sale

A Q-ID name is sold in one transaction. The seller signs its own input, the name record, together with exactly one output: the payment to the seller. It uses SINGLE with ANYONECANPAY, so that the buyer can add a funding input and the new name record without invalidating the seller's signature. Either the whole transaction is mined and both sides get what they agreed, or none of it is. See [transfers and atomic sales]({{doc:qid-sales}}).

## Rules to remember

- **Wallets sign with ALL** unless a protocol needs otherwise. A wallet should never choose another flag silently, and should say what a non-default flag leaves open before asking for approval.
- **With SINGLE, the input index must have an output at the same index.** An input at a position with no matching output is invalid, rather than signing a constant as in Bitcoin's well-known quirk.
- **The flag is inside the signed message.** Nobody can change the flag of an existing signature.
- **The flag is per authorization.** In a multisig spend each signer has its own flag, and each must be valid.
- **Every flag still commits to the spent outputs and to the branch.** No flag lets a signature be moved to another policy branch or another network.

## What every flag commits to

Whatever the flag, the signed message contains the network's domain, the transaction version, the output being spent, the branch number and the signer's key id. The flag only changes which inputs and which outputs of the transaction are covered. The exact preimage is in [what is signed, step by step]({{doc:pq-signed}}).

## Flags in a PSQT

A partially signed transaction records the flag each signer used. The PSQT specification has a section on flags other than ALL, because combining signatures with different flags changes what may still be edited. See [PSQT]({{doc:spec-psqt}}).

## Related

- [Specification: signature hash]({{doc:spec-sighash}})
- [The witness]({{doc:tx-witness}})
