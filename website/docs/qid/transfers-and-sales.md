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

## An offer is a half-signed transaction

The seller's half-signed transaction is an offer: anyone who has it can complete it. The command-line wallet writes one to a file with `name offer`, and a buyer completes it with `name accept`, which refuses to pay more than the buyer's `--max-price`. Seller and buyer hand the file over themselves. There is no name market: the wallet and these sites neither list nor publish offers. DNA is what QUBIQOIN Network calls a node.

## An open offer can be completed by anyone who sees it

The seller's signature names no buyer (security audit finding QBQ-C-4). Once a buyer has completed an open offer, the completed transaction shows that signature in the open, and anyone who sees it, in the mempool or as a miner, can take the seller's input and signed payment, add funds and a NAME output of their own, and have that transaction mined first. The seller is paid exactly the signed amount either way. The first buyer's transaction becomes invalid, the first buyer's coins stay where they were, and the name goes to the other party. This follows from the construction; no rule of consensus prevents it.

So the specification requires a wallet to tell the seller, before an open offer is signed, that whoever completes it first gets the name for exactly this price, that it cannot be addressed to one buyer, and that every copy stays usable until the seller spends the record. It requires a wallet to tell the buyer that the purchase is final only when it is confirmed, and that nothing should be paid or promised outside the transaction before then.

## A sale to a chosen buyer: two rounds

When the buyer matters, the sale takes one round trip more and needs no change to consensus:

1. **The buyer builds the whole transaction**: the name record as an input, the output that pays the seller the agreed price, the NAME output that names the buyer as owner, the buyer's funding inputs and change. The buyer signs the funding inputs with ALL and gives the partly signed transaction to the seller.
2. **The seller checks** that it spends the record and nothing else of the seller's, pays the agreed price to an address of the seller, and contains exactly one NAME output, an update of this name; then signs the record input with ALL and broadcasts it.

Every signature then covers all inputs and all outputs. Nobody can put in another buyer, another price or another destination, and neither the buyer's coins nor the name can move without the other. The seller decides whether the sale happens; until it is confirmed, the buyer can withdraw by spending one of the funding inputs.

## What to check as a buyer

- **The name is active** and not about to expire. A name in grace cannot be transferred.
- **The input really is the current record of that name.** A DNA checks this; a wallet should show it. DNA is what QUBIQOIN Network calls a node.
- **The name, character by character.** Buying `examp1e.q` is not buying `example.q`. See [name rules and look-alike names]({{doc:qid-rules}}).
- **The price output** is what you agreed. Your signature covers it.
- **The expiry.** You buy the remaining time, not a fresh period.

## What to check as a seller

- **Sign only the flag you mean.** A wallet that asks you to sign a name input with NONE is asking for a blank cheque.
- **An offer you gave away stays valid** until the name record is spent or the offer's expiry passes. To withdraw an offer for certain, move the name: an update to yourself spends the record and invalidates every signature made for the old one.
- **An open offer goes to whoever completes it first**, and that can be someone who copied another buyer's completion. You are paid the signed amount either way. To sell to one particular buyer, use the two-round sale above.

## What a sale cannot do

- It cannot be undone. There is no refund and no dispute process in the protocol.
- It does not transfer anything outside the chain: no website, no trademark, no account.
- It does not hide the price. The payment to the previous owner is public on the chain.

## Related

- [Expiry, grace and renewal]({{doc:qid-expiry}})
- [PSQT]({{doc:spec-psqt}})
