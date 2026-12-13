# See the space taken by two signatures

Each standard PQ-DUAL authorization includes public keys and two signatures. Both signatures cover the required message. Verification fails if either check fails. The bars below show the encoded sizes of the three large components. Change the number of authorizations to estimate their combined size.

{{visual:signatures}}

## Read one authorization

| Component | Bytes | Purpose |
|---|---|---|
| Public key bundle | {{spec:key_bundle_bytes}} | Contains the public keys and the profile identifier. |
| ML-DSA-87 signature | {{spec:ml_sig_bytes}} | Supplies the lattice-based signature. |
| SLH-DSA-SHAKE-256s signature | {{spec:slh_sig_bytes}} | Supplies the hash-based signature. |
| Framing | 2 | Encodes the remaining authorization fields. |
| Total | {{spec:auth_bytes}} | Witness space for one authorization. |

For two such authorizations, multiply the last row by two. The result is 74,156 bytes. Other transaction fields still have to fit alongside those bytes. A fee estimate must use the final transaction format and the relevant fee policy.

## What changes when you add an input

A payment can draw funds from several previous outputs. Two payments for the same amount can have different sizes because their inputs and authorization requirements differ. Count the authorizations the actual transaction needs. Counting only its recipients misses that cost.

Signature length also says little about how much time a particular processor needs to sign or verify the data. Use the [sizes and measured costs]({{doc:pq-costs}}) page to see the benchmark setup and compare the operations individually.

## What signatures establish

Successful verification establishes that the spending conditions checked by the node were satisfied. It cannot tell you who controls the recipient's device or whether a copied address belongs to the intended person. The [payment review]({{doc:visual-send}}) is where you check that information.
