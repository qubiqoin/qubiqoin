# Q-ID names

## What a Q-ID is

A Q-ID maps a readable name to an address. It is written `name.q`, for example `alex.q`. Q-ID is part of consensus. It is not a token and not a contract: for every name the chain state holds at most one record, with the output that carries it, its expiry height and the height it was registered at.

## Names

- 3 to 32 characters.
- Only `a-z`, `0-9` and `-`.
- The first and the last character are not `-`, and `--` does not occur.
- Nothing else is a name: no upper case, no Unicode, no dots. The `.q` is how a name is displayed, not part of it.

## States

| State | Meaning |
|---|---|
| available | The name has never been registered. It can be registered. |
| active | The record has not expired. The name resolves to its target. |
| grace | The record has expired but is still held for its owner, who can renew it. The name does not resolve. |
| expired | The grace period is over. The name does not resolve, and anyone can register it again; the API still shows the last record. |
| opening soon | Registration has not opened on this network yet. |

A record is **active** up to its expiry height and **live** for a grace period after it.

## Registering: commit, then reveal

Registration takes two transactions, so that a name cannot be taken by someone who sees your registration before it confirms.

1. **Commit.** Create a name-commitment output. It publishes only a hash of the name, a random salt, the future owner, the target address and the policy that controls the commitment output. The target is fixed at this step.
2. **Reveal.** At least 6 blocks and at most 4,320 blocks later, spend the commitment in a transaction that creates the name output and reveals the name, the salt, the owner and the target.

Because the commitment binds the owner, the target and the policy that made it, nobody who copies it or sees the reveal can register the name for someone else or point it at another address. Only the policy that made a commitment can use it, and only for the registration it names. The record then expires 525,600 blocks later.

## Changing a name

Every change spends the record's output and creates a new name output in the same transaction.

- **Update:** change the target address, the owner, or both. This is also how a name is transferred. Expiry does not change. The record must be active.
- **Renew:** extend the expiry by one period, counted from the current expiry, or from now if it has passed. A name can be renewed at most two periods ahead. The record must be live, so renewal still works during the grace period.

A transaction contains at most one name output. Because the record's output must be spent, every update, renewal and transfer is authorised by the owner's policy with both post-quantum signatures. There is no other authority over names.

## Fees

| Name length | Fee to register or renew |
|---|---:|
| 3 characters | 50 QBQ |
| 4 characters | 10 QBQ |
| 5 or more | 1 QBQ |

The fee is a minimum for the transaction's fee, and like every fee it goes to the mining reward pool. Updating a name has no name fee. Q-ID creates no coins.

## Selling a name

A sale is one transaction: the seller's input spends the record, one output pays the seller, and the new name output names the buyer as owner. The seller can sign only their own input and the output that pays them; the buyer adds the funds and the name output. Either the whole transaction is in a block or none of it is.

Seller and buyer arrange a sale between themselves. The command-line wallet writes the seller's half-signed offer to a file (`name offer`), and the buyer completes it (`name accept`). There is no name market: the wallet and these sites list no names for sale. DNA is what QUBIQOIN Network calls a node. See [transfers and atomic sales]({{doc:qid-sales}}).

## Parameters by network

| | Mainnet | Testnet | Devnet |
|---|---:|---:|---:|
| Registration opens at height | 1,440 | 20 | 5 |
| Reveal after commit, at least (blocks) | 6 | 2 | 2 |
| Reveal after commit, at most (blocks) | 4,320 | 4,320 | 4,320 |
| Registration period (blocks) | 525,600 | 2,000 | 60 |
| Grace period (blocks) | 43,200 | 200 | 20 |

At the 60-second target, 525,600 blocks are about one year and 43,200 blocks about 30 days.

## Using names

- Look a name up on [the Q-ID page]({{com}}/q-id/) or with `GET /v1/name/{name}` on any DNA.
- Wallet software accepts a name wherever an address is accepted, resolves it against the chain it has verified and reports the resolved address.
- Names, their owners and their targets are public, like everything else on the chain.
