# What QScript v1 deliberately cannot do

QScript v1 is a typed policy, not a programming language. It can say who must sign, how many of them, after what time and with which secret. It cannot say anything else, and that is the design.

## The decision

{{include:docs/decisions/0001-qscript-is-a-typed-policy.md#Decision}}

## Why

{{include:docs/decisions/0001-qscript-is-a-typed-policy.md#Why}}

## What cannot be expressed

| Not possible | What it rules out |
|---|---|
| Loops, jumps, arithmetic | Programs whose cost or result depends on their input |
| State that persists between transactions | Applications that live on the chain |
| Reading other outputs, the block or the transaction's amounts | Covenants: conditions on where coins may go next |
| A branch without a signature threshold | "Anyone can spend" outputs, puzzles, coins guarded by a secret alone |
| Custom opcodes or user-defined functions | Anything the specification does not list |
| Tokens, NFTs, other assets | A second kind of value on the chain |
| More than {{spec:branches_per_policy}} branches or {{spec:keys_per_branch}} keys per branch | Very large federations in one policy |

Every branch contains a threshold with at least one signer. A spend without a pair of post-quantum signatures cannot be written down, so there is no way to create an output that bypasses PQ-DUAL.

## What that buys

- **A policy can be read.** A wallet can show, for any policy, exactly who can spend and when. There is nothing to simulate. See the spend-path table in [contract descriptors]({{doc:spec-descriptors}}).
- **Validation cost is known in advance.** The work to check an input is bounded by its size: a few hash comparisons and at most {{spec:keys_per_branch}} pairs of signatures.
- **One encoding.** Keys and branches are sorted, so a policy has exactly one byte string and one address.
- **Little to audit.** The whole language fits in one section of the specification.

## What it costs

- **No programmable applications.** No decentralized exchange contract, no lending, no on-chain games.
- **No vaults or spending limits.** A policy cannot restrict the destination or the amount of a spend, so "at most this much per day" cannot be enforced by consensus.
- **No complex conditions.** There are four: a hash lock, an absolute height, an absolute time and a relative age. They are combined with "and" inside a branch and "or" between branches. Nothing else.
- **Changing your mind means moving coins.** A policy cannot be edited. A different condition is a different address.

## What can still be built

The six standard templates cover the common needs: [single owner]({{doc:c-single}}), [multisig]({{doc:c-multisig}}), [timelocked savings]({{doc:c-timelock}}), [inheritance]({{doc:c-inheritance}}), [escrow]({{doc:c-escrow}}) and [hash time-locked contracts]({{doc:c-htlc}}). Any other combination of branches within the limits is also valid and has a `raw` descriptor.

Atomic sales of Q-ID names use these parts. The [Windows wallet]({{doc:wallet-handbook}}) can submit signed returns for existing single-owner timestamp locks. Windows 1.3.16 blocks new market deposits. The [public QBQ/BTC book]({{com}}/exchange/) checks confirmed time locks. A V2 reservation changes two relay records without altering either output or granting a new spending right. Earlier V1 requests created no on-chain lock. Bitcoin swap contracts are restricted to private test networks.

## Could a later version add more

Policy and output kinds carry versions, and unknown versions are rejected today. A network upgrade could define a new one. Nothing of the kind is planned, and the project does not describe QUBIQOIN as a platform that will grow one. See [algorithm migration and upgrades]({{doc:pq-migration}}).

## Consequences recorded with the decision

{{include:docs/decisions/0001-qscript-is-a-typed-policy.md#Consequences}}
