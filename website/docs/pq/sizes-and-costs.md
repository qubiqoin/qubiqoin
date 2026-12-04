# Sizes and measured costs

Post-quantum signatures are large, and the hash-based one is slow to produce. These are the numbers, with where each comes from. Sizes are fixed by the standards and the specification. Times are measurements, each a single run on a named machine.

## Sizes, fixed

| Object | Bytes |
|---|---:|
| ML-DSA-87 public key | {{spec:ml_pk_bytes}} |
| SLH-DSA-SHAKE-256s public key | {{spec:slh_pk_bytes}} |
| Key bundle | {{spec:key_bundle_bytes}} |
| ML-DSA-87 signature | {{spec:ml_sig_bytes}} |
| SLH-DSA-SHAKE-256s signature | {{spec:slh_sig_bytes}} |
| One authorization: key bundle and both signatures, with length prefixes | {{spec:auth_bytes}} |

## What that means for a block

- A block is at most {{spec:block_bytes}} bytes, so it holds at most **{{spec:max_auths_per_block}}** authorizations.
- Measured with real transactions: **{{spec:payments_per_block}}** ordinary one-input, two-output payments fit in a block.
- A transaction is at most {{spec:tx_bytes}} bytes, which is room for 28 authorizations.
- With one block per {{spec:target_spacing}} seconds, that is fewer than two ordinary payments per second.

Multisig multiplies the size: every participant that signs adds a full authorization. A 2-of-3 spend carries two of them, about 74 kB.

## Measured: sizes

{{include:docs/benchmarks/pq-dual-v1/README.md#Sizes}}

## Measured: time on one thread

{{include:docs/benchmarks/pq-dual-v1/README.md#Results: single thread}}

## Measured: rejecting an invalid pair

A DNA must not be made to work hard by garbage. This is what it costs to reject a pair that does not verify. DNA is what QUBIQOIN Network calls a node.

{{include:docs/benchmarks/pq-dual-v1/README.md#Rejection cost of an invalid pair}}

## What follows from the times

- **Signing is felt by the person.** About two seconds for each input. A wallet that spends ten inputs signs for about twenty seconds. Wallets should consolidate small outputs when fees are low rather than at the moment of an urgent payment.
- **Verifying is felt by the network.** A few milliseconds per authorization, so a full block takes well under a second of signature checking on one core, and less on several.
- **Initial synchronisation** is dominated by signature verification once blocks are full.

## Limits of these measurements

{{include:docs/benchmarks/pq-dual-v1/README.md#Limitations}}

## Related

- [Why two signatures]({{doc:pq-why}})
- [The three differences from Bitcoin an integrator must know]({{doc:int-differences}})
- The full report: [docs/benchmarks/pq-dual-v1]({{repo}}/tree/main/docs/benchmarks/pq-dual-v1)
