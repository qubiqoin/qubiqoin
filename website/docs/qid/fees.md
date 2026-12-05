# Name fees and why they exist

Registering or renewing a Q-ID name has a fee set by consensus. It depends only on the length of the name.

## The fees

| Name length | Fee to register | Fee to renew |
|---|---:|---:|
| 3 characters | {{spec:name_fee_qbq.3}} QBQ | {{spec:name_fee_qbq.3}} QBQ |
| 4 characters | {{spec:name_fee_qbq.4}} QBQ | {{spec:name_fee_qbq.4}} QBQ |
| 5 to {{spec:name_max}} characters | {{spec:name_fee_qbq.5}} QBQ | {{spec:name_fee_qbq.5}} QBQ |

Updating a name's target and transferring a name have no name fee. They pay only the ordinary transaction fee.

## The rule, from the specification

{{include:docs/spec/consensus-v1.md#9.4 Fees}}

## Where the fee goes

The name fee is part of the transaction's fee. Consensus checks that the transaction's fee is at least the name fee, and the whole fee enters the reward pool, from which miners are credited.

- No coins are created by Q-ID.
- No coins are destroyed. Nothing is burned.
- Nobody in particular is paid: not the project, not a registrar, not the founder. There is no registrar.

## Why names cost anything

**Against squatting.** If names were free, one script could register every word in a dictionary in an afternoon. A fee that must be paid again every period makes holding thousands of unused names a running cost.

**Against spam in the state.** Every live name is a record that every Full DNA keeps. A fee prices that. DNA is what QUBIQOIN Network calls a node.

## Why short names cost more

There are few of them: 36 to the power of 3 is 46,656 possible three-character names before the hyphen rules, against a practically unlimited number of longer ones. Short names are scarce and memorable, so they are the ones worth hoarding. Pricing them fifty times higher slows that down. It does not stop someone determined: {{spec:name_fee_qbq.3}} QBQ per name per period is still a price that can be paid.

## What the fee does not do

- **It does not judge who deserves a name.** There is no trademark check and no dispute process in the protocol. First valid registration wins.
- **It does not follow the value of QBQ.** The fee is a number in the consensus rules, in QBQ. If the value of QBQ changes a great deal, the fee becomes cheap or expensive in other terms, and only a network upgrade could change it.
- **It is not a deposit.** It is not returned when a name expires or is transferred.

## The total cost of registering

1. The commit transaction: an ordinary transaction fee for about 37 kB.
2. The registration transaction: an ordinary transaction fee, plus the name fee.

Both transactions also carry a value in their name outputs, which stays yours: the NAME_COMMIT output is spent by the registration, and the NAME output's value moves with the name.

## Renewing

A renewal extends the expiry by one period of {{spec:qid_period}} blocks and costs the same fee as registering. A name can be renewed ahead, but not without limit: after the renewal the expiry may be at most two periods away. See [expiry, grace and renewal]({{doc:qid-expiry}}).

## Before names open

On mainnet, registration opens at block {{spec:qid_open.mainnet}}. Before that height no name can be registered at any price.

## Related

- [Registering a name: commit, wait, reveal]({{doc:qid-commit}})
- [Fair launch and the flow of fees]({{doc:money-fair}})
