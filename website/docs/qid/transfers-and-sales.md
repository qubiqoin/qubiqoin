# Transfers and atomic sales

A Q-ID name is owned by a policy, like coins. Giving it to someone else is an update of the record that names a new owner. Selling it is the same update inside a transaction that also pays the seller, so that neither side has to trust the other.

## Transfer

A transfer is a transaction that spends the name record and creates a new NAME output with `op = UPDATE` whose controlling commitment is the new owner's. The name must be active. Expiry does not change.

- It needs the current owner's two signatures, like any spend.
- It costs an ordinary transaction fee and no name fee.
- The new owner controls the name from the block that contains the transfer. The old owner can do nothing with it afterwards.

A transfer can change the target in the same step. After receiving a name, check where it points: the previous owner's target stays until someone changes it.

## Why a sale needs more than a transfer

If the buyer pays first, the seller can keep the money and the name. If the seller transfers first, the buyer can keep both. An intermediary who holds one of them is a third party to trust.

## The atomic sale

One transaction does both:

| Part | Who provides it |
|---|---|
| Input: the name record | Seller |
| Output: payment to the seller | Seller chooses the amount and address |
| Input: coins to pay with | Buyer |
| Output: the NAME record with the buyer as owner | Buyer |
| Output: change | Buyer |

Either the whole transaction is in a block, or none of it is. There is no state in which one side has performed and the other has not.

## How the signatures make it safe

{{include:docs/spec/consensus-v1.md#9.5 Atomic sale}}

The seller signs its input with the flag SINGLE with ANYONECANPAY. That signature commits to the seller's own input and to exactly one output: the payment to the seller. It deliberately leaves the rest open, so the buyer can add funds and the new record without breaking it.

What the seller's signature guarantees to the seller: the name moves only in a transaction that pays this amount to this address. What it leaves to the buyer: who the new owner is.

The buyer then signs with ALL, which commits to the complete transaction.

See [sighash flags]({{doc:tx-sighash}}).

## A listing is a half-signed transaction

A seller can publish that half-signed transaction as an offer. Anyone can complete it. This is what the name market relays. See [the name market and its limits]({{doc:qid-market}}).

## What to check as a buyer

- **The name is active** and not about to expire. A name in grace cannot be transferred.
- **The input really is the current record of that name.** A DNA checks this; a wallet should show it. DNA is what QUBIQOIN Network calls a node.
- **The name, character by character.** Buying `examp1e.q` is not buying `example.q`. See [name rules and look-alike names]({{doc:qid-rules}}).
- **The price output** is what you agreed. Your signature covers it.
- **The expiry.** You buy the remaining time, not a fresh period.

## What to check as a seller

- **Sign only the flag you mean.** A wallet that asks you to sign a name input with NONE is asking for a blank cheque.
- **A published offer stays valid** until the name record is spent or the offer's expiry passes. To withdraw an offer for certain, move the name: an update to yourself spends the record and invalidates every signature made for the old one.
- **The first valid completion wins.** If two buyers complete the same offer, one transaction is mined and the other becomes invalid.

## What a sale cannot do

- It cannot be undone. There is no refund and no dispute process in the protocol.
- It does not transfer anything outside the chain: no website, no trademark, no account.
- It does not hide the price. The payment to the previous owner is public, and the API lists confirmed sales.

## Related

- [Expiry, grace and renewal]({{doc:qid-expiry}})
- [PSQT]({{doc:spec-psqt}})
