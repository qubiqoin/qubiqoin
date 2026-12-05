# Expiry, grace and renewal

A Q-ID name is registered for a period, not forever. If it is not renewed it first stops resolving, then, after a grace period, becomes available to anyone.

## The three states

| State | When | Resolves | Who can act |
|---|---|---|---|
| Active | Up to and including the expiry height | Yes | The owner: update, transfer, renew |
| Grace | The {{spec:qid_grace}} blocks after expiry | **No** | The owner only: renew |
| Expired | After the grace period | No | Anyone: register it again, with commit and reveal |

In the specification's words, a record is **active** while the height is at most its expiry, and **live** while the height is at most its expiry plus the grace period.

## The numbers on mainnet

- **Period:** {{spec:qid_period}} blocks, about a year at the target of {{spec:target_spacing}} seconds per block.
- **Grace:** {{spec:qid_grace}} blocks, about 30 days.

Both are counted in blocks. If blocks come faster or slower than the target, a period is shorter or longer than a calendar year. Watch the expiry **height**, not a date.

## Renewing

A renewal is a transaction that spends the name record and creates a new one with `op = RENEW`. The new expiry is

```
new_expiry = max(expiry, h) + PERIOD
```

where `h` is the height of the block that contains the renewal.

- **Renewed while active:** the period is added to the old expiry. Nothing is lost by renewing early.
- **Renewed during grace:** the period counts from the renewal block, not from the old expiry.
- **Limit:** after a renewal the expiry may be at most two periods ahead. A name cannot be paid up for decades.

A renewal costs the name fee again: see [name fees]({{doc:qid-fees}}). The owner and the target may be changed in the same transaction.

## What happens in grace

The name **does not resolve** during grace. A wallet must refuse to send to `alex.q` then, and say why, instead of paying anywhere. Updates and transfers are not possible either: only renewal.

Grace protects the owner against a missed renewal. It does not keep the name working.

## What happens after grace

The record no longer has any effect. The name can be registered by anyone through the normal commit and reveal, and the previous owner has no priority.

The old NAME output is then an ordinary output: the previous owner can spend its value like any coin.

## A name that changes hands after expiry

This is the risk every user of names must understand: **a name can point to a different person next year.** If the owner of `shop.q` lets it expire and someone else registers it, payments to `shop.q` go to the new owner.

That is why:

- a wallet shows the resolved address before sending, and an address book stores the address together with the name;
- the miner refuses a name as a payout address and wants the address itself;
- nobody should publish a name as a permanent payment destination without renewing it reliably.

See [sending to a name safely]({{doc:qid-send}}).

## Keeping a name

- Note the expiry height when you register.
- Renew well before expiry. Renewing early costs nothing extra.
- The key that owns the name must be available to renew it. A name owned by a multisig needs its signers.
- The API reports a name's state as `active`, `grace`, `expired`, `available` (never registered) or `opening_soon`, with its expiry, the last block of its grace period (`grace_end`) and whether a registration would be accepted now (`registrable`). See [RPC and REST for names]({{doc:qid-rpc}}).

## Related

- [Transfers and atomic sales]({{doc:qid-sales}})
- [Specification: Q-ID names]({{doc:spec-qid}})
