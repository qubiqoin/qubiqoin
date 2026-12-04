# Template: escrow (2-of-3)

A buyer, a seller and an arbiter. Any two of the three can move the coins. In the normal case buyer and seller agree and the arbiter never signs. In a dispute the arbiter sides with one of them.

{{diagram:escrow}}

## Exact policy

```
Policy  = version 1 || n_branches 1 || Branch
Branch  = flags 0x00 || k 2 || n 3 || key_id[3]
```

It is exactly a 2-of-3 multisig. The descriptor `escrow(B,S,A)` describes the same policy and the same address as `multi(2,..)` of the same three keys, and also records who is buyer, seller and arbiter.

## Spend paths

| Path | Signers | Typical use |
|---|---|---|
| Release | Buyer and seller | The goods arrived; the coins go to the seller |
| Refund by agreement | Buyer and seller | The deal is cancelled; the coins go back |
| Arbiter with seller | Arbiter and seller | Dispute decided for the seller |
| Arbiter with buyer | Arbiter and buyer | Dispute decided for the buyer |

Consensus does not know these names. Any two keys can send the coins anywhere. The roles are an agreement between people, recorded in the descriptor.

## Sizes and fees

| | Bytes |
|---|---:|
| Policy | 101 |
| Witness | 74,262 |

Spending an escrow output costs about twice the fee of an ordinary payment, because two participants sign. Agree beforehand who pays it; usually it is deducted from the amount released.

## What the arbiter can and cannot do

- **Cannot** move the coins alone. One key is never enough.
- **Cannot** be forced to act. If the arbiter disappears, buyer and seller can still settle together.
- **Can** collude with either party to take everything. Choosing an arbiter is choosing someone who could do that. Nothing on the chain prevents it.
- **Does not** hold the coins. They stay in the contract.

## How a deal runs

1. The three exchange key ids and verify them through a second channel.
2. Each builds the same descriptor and checks that the address is identical.
3. Each backs up the recovery bundle.
4. The buyer funds the address.
5. To settle, one party creates a PSQT, a second signs it, and it is broadcast. See [PSQT]({{doc:spec-psqt}}).

## What to back up

**All three: their own recovery phrase and the descriptor**, before the buyer funds the address. A participant with keys and without the descriptor cannot find the output. See [contract descriptors and the recovery bundle]({{doc:spec-descriptors}}).

## Failure cases

- **Two keys lost.** The coins are frozen for good. One lost key is survivable: the other two settle.
- **No time limit.** If buyer and seller disagree and the arbiter is unreachable, the coins wait indefinitely. This template has no branch that opens with time. Parties that want one must build a different policy.
- **A key id substituted at setup.** If the buyer is shown a descriptor in which the arbiter's key id belongs to the seller, the seller holds two keys. Compare the address with each party independently.
- **The arbiter is not neutral.** See above. This is a risk about people, and no policy removes it.
- **Paying the wrong amount.** The contract does not know the price. A second payment to the same address is simply a second output under the same rules.

## Not a marketplace

There is no reputation, no automatic dispute process and no escrow service in the protocol. The template only makes it impossible for any one of three parties to act alone.

## Related

- [Multisig]({{doc:c-multisig}})
- [Policies in QScript v1]({{doc:contracts}})
