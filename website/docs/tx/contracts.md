# Contracts: the six policy templates

## Not a smart-contract platform

QUBIQOIN has one coin and no tokens, no NFTs and no general-purpose contracts. What it has is **QScript v1**: a declarative, typed policy that says who may spend an output and when. It is not a stack machine. It has no loops, no state, no arithmetic and no instruction that could succeed without signatures.

**Every branch of every policy contains a signature threshold of at least one.** A spend without paired post-quantum authorisation cannot even be written down.

## What a policy is

A policy is a list of 1 to 8 **branches**. A spend chooses one branch and satisfies all of its conditions.

| Condition | Requirement |
|---|---|
| threshold | exactly `k` valid PQ-DUAL-v1 authorisations from distinct keys of the branch, `1 <= k <= n <= 16` |
| hash lock | the spend shows a 32-byte value whose SHA-256 equals the hash in the branch |
| after height | the spending block's height is at least the given height |
| after time | the median time of the chain is at least the given time |
| older | the output is at least the given number of blocks old |

An address is the Bech32m encoding of the policy's 32-byte commitment. The policy itself is revealed only when the output is spent.

## The six templates

All six are ordinary policies. Wallets build them; consensus does not treat them specially.

| Template | Policy | Typical use |
|---|---|---|
| Single owner | 1 branch, 1-of-1 | An ordinary payment address |
| Multisig | 1 branch, k-of-n | Shared control of funds |
| Timelocked savings | 1 branch, k-of-n, plus after-height or after-time | Funds that cannot move before a date or a height |
| Inheritance | branch A: the owner. Branch B: the heir, plus older (or after-height) | The heir can spend only if the owner has not moved the funds for a set time |
| Escrow | 1 branch, 2-of-3 | Buyer, seller and an arbiter: any two decide |
| Hash time-locked contract | branch claim: the recipient plus a hash lock. Branch refund: the owner plus after-height | Atomic swaps with bitcoin |

## What a contract costs

Every authorisation is one key bundle and two signatures: 37,078 bytes.

- A single-owner spend carries one authorisation per input, about 37 kB.
- A 2-of-3 spend carries two, about 74 kB per input.
- A transaction is limited to 1,048,576 bytes, which leaves room for at most 28 authorisations in one transaction.
- Signing takes about 2 seconds per authorisation.

## Data outputs

A transaction may carry DATA outputs of up to 80 bytes each. They hold no value, are never part of the spendable set and can never be spent. Their content is public and permanent.

## Signature-hash flags

A signer chooses what the signature commits to: all outputs, none, or the one output with the same index, and either all inputs or only its own. Wallets commit to everything unless a protocol needs otherwise. The atomic sale of a Q-ID name is such a protocol: the seller commits only to their own input and the output that pays them.

## Limits

| Limit | Value |
|---|---:|
| Branches per policy | 8 |
| Keys per branch | 16 |
| Policy size | 4,538 bytes |
| Transaction size | 1,048,576 bytes |
| DATA payload | 80 bytes |

There is no transaction-level lock time or sequence number. Time conditions live in policies.

## What cannot be expressed

- A spend that needs no signature.
- A condition on anything but signatures, a hash preimage, heights and times: no prices, no oracles, no calls to other contracts.
- A policy that creates or tracks another asset.

Kinds of output and versions of policy beyond the ones described here are invalid until an upgrade defines them, and an upgrade activates only when miners signal for it.
