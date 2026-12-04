# Template: multisig (k-of-n)

Coins that move only when `k` of `n` named participants agree. Each participant signs with both post-quantum algorithms, so a 2-of-3 spend carries four signatures.

{{diagram:multisig}}

## Exact policy

```
Policy  = version 1 || n_branches 1 || Branch
Branch  = flags 0x00 || k || n || key_id[n]        with 1 <= k <= n <= 16, n >= 2
```

One branch. The key ids are in strictly ascending byte order, so the same set of participants always gives the same policy and the same address. The descriptor is `multi(k,K1,..,Kn)`.

## Spend paths

| Path | Needs | Available |
|---|---|---|
| Any `k` of the `n` participants | Both signatures of each of the `k` | At any time |

Exactly `k` authorizations are accepted, in ascending order of key index. More than `k` is invalid.

## Sizes and fees

| Policy | Policy bytes | Witness bytes |
|---|---:|---:|
| 2-of-2 | 69 | 74,230 |
| 2-of-3 | 101 | 74,262 |
| 3-of-5 | 165 | 111,404 |

Each signer adds {{spec:auth_bytes}} bytes. A 2-of-3 input costs about twice the fee of a single-owner input, and a 3-of-5 input about three times. A transaction has room for 28 authorizations, so for 14 inputs of a 2-of-3 or 9 of a 3-of-5.

Signing takes about two seconds per signer and input.

## How signers work together

The signers do not share keys. The transaction is passed between them as a PSQT, a partially signed QUBIQOIN transaction: one creates it, each signer inspects it and adds its authorization, and when `k` are present it is finalized and broadcast. See [PSQT]({{doc:spec-psqt}}).

Each signer should inspect the PSQT on its own device and check the outputs, not trust the screen of whoever sent it.

## What to back up

**Every participant: their own recovery phrase and the descriptor.** The phrase restores a participant's keys. It does not restore the contract: the chain stores only the hash of the policy, and without the other participants' key ids the output cannot even be found.

- Export a recovery bundle after creating the contract and **before funding it**. The reference wallet refuses to pay into a contract until the user has confirmed that its descriptor is backed up outside the wallet file.
- The descriptor contains no secret. Every participant should hold a copy, and copies can be stored where a phrase must never be.

See [contract descriptors and the recovery bundle]({{doc:spec-descriptors}}).

## Failure cases

- **Too many keys lost.** If more than `n - k` participants lose their keys, the coins are unspendable. A 2-of-2 has no margin at all: one lost key freezes everything.
- **Descriptor lost by everyone.** Even with all keys, the policy cannot be rebuilt without every key id in it. One surviving copy of the descriptor is enough.
- **Too many keys stolen.** `k` stolen keys spend everything. Keep the keys in different places and under different people.
- **A participant refuses.** With `k` equal to `n`, any one participant can block a spend forever. There is no timeout unless the policy has a second branch.
- **A wrong key id at creation.** Check each participant's key id through a second channel before funding. A contract built with an attacker's key id in place of a participant's is the attacker's.

## Variants

- A threshold plus a time condition: [timelocked savings]({{doc:c-timelock}}).
- A buyer, a seller and an arbiter: [escrow]({{doc:c-escrow}}), which is a 2-of-3 with named roles.
- A second branch that opens later, for recovery: [inheritance]({{doc:c-inheritance}}).

## Related

- [Policies in QScript v1]({{doc:contracts}})
- [The witness]({{doc:tx-witness}})
