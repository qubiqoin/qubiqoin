# Template: hash time-locked contract

A payment that the recipient can claim only by revealing a secret, and that returns to the sender if the secret is not revealed in time. It is the building block of atomic swaps: two such contracts on two chains, locked to the same secret.

**What the released programs do with it.** Consensus accepts this contract, but no released program carries out a swap: the command-line wallet has no command that makes a secret, takes one in or reveals one, and the desktop wallet has no contracts at all. There is no swap service on these sites or in the wallet. This page describes the template as the protocol defines it.

{{diagram:htlc}}

## Exact policy

```
Policy        = version 1 || n_branches 2 || Claim || Refund
Claim branch  = flags || k 1 || n 1 || key_id(recipient) || hashlock [32]      (flags bit 0)
Refund branch = flags || k 1 || n 1 || key_id(owner)     || after_height u64   (flags bit 1)
```

The hash lock is `SHA-256(secret)`, where the secret is 32 bytes. The descriptor is `htlc(R,O,L,H)`: recipient, owner, lock, refund height.

## Spend paths

| Path | Needs | Available |
|---|---|---|
| Claim | Both signatures of the recipient, and the 32-byte secret | At any time |
| Refund | Both signatures of the owner | From block `H` onwards |

A claim publishes the secret in its witness. That is the mechanism: whoever sees the claim learns the secret and can use it on the other contract.

## Sizes and fees

| | Bytes |
|---|---:|
| Policy | 112 |
| Witness, claim | 37,227 |
| Witness, refund | 37,195 |

Both paths cost about the same as an ordinary payment.

## Why SHA-256 here

Everything else in QUBIQOIN uses SHA3-256. The hash lock uses SHA-256 because the same secret must open a contract on Bitcoin in a BTC/QBQ swap, and Bitcoin's hash locks are SHA-256.

## How a swap uses two of them

1. Alice makes a secret and locks QBQ for Bob: claimable with the secret, refundable to Alice at a late height.
2. Bob sees the hash and locks BTC for Alice with the same hash, refundable to Bob at an **earlier** time.
3. Alice claims the BTC, which reveals the secret on Bitcoin.
4. Bob reads the secret and claims the QBQ.

The party that knows the secret must have the later refund. If the refund times are the wrong way round, one side can take both.

## What to back up

**The owner:** the recovery phrase and the descriptor, and **the secret**, until it has been used. The reference wallet stores secrets it made in the recovery bundle. Make a new bundle after creating the secret and before funding.

**The recipient:** the recovery phrase and the descriptor. Without the descriptor the recipient cannot find the output even when the secret becomes known.

See [contract descriptors and the recovery bundle]({{doc:spec-descriptors}}).

## Failure cases

- **The recipient claims late.** After block `H` both branches are valid. A claim that is still unconfirmed then can be raced by the owner's refund. Claim well before the refund height, and allow for a transaction that takes about two seconds to sign and 37 kB to relay.
- **The owner forgets to refund.** Nothing is lost at height `H`; the refund stays available. But while the coins sit there, a recipient who learns the secret can still claim.
- **The secret leaks early.** Whoever holds the recipient's key and the secret can claim. The secret alone is not enough: the claim branch also needs the recipient's signatures.
- **The secret is lost by its maker.** The maker's own claim on the other chain becomes impossible. They wait for their refund.
- **Refund heights too close.** Block times vary on both chains. Leave a wide margin between the two refunds. If the QUBIQOIN hashrate falls, blocks slow down and a height arrives later than planned.
- **A reused secret.** A secret that was revealed once opens every contract locked to its hash. Use a new random secret for every contract.
- **The Bitcoin side.** It is protected by Bitcoin's own signatures and rules, not by PQ-DUAL.

## Related

- [Policies in QScript v1]({{doc:contracts}})
- [What PQ-DUAL does not protect]({{doc:pq-limits}})
