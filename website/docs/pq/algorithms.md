# ML-DSA-87 and SLH-DSA-SHAKE-256s

The two signature algorithms of PQ-DUAL-v1, with their exact parameter sets. Both are NIST standards. QUBIQOIN uses them unmodified; what it defines itself is how they are combined.

## ML-DSA-87

- **Standard:** FIPS 204, Module-Lattice-Based Digital Signature Algorithm. [The standard at NIST](https://csrc.nist.gov/pubs/fips/204/final).
- **Parameter set:** ML-DSA-87, the largest of the three, aimed at NIST security category 5.
- **Rests on:** the hardness of the Module Learning With Errors and Module Short Integer Solution problems.
- **Public key:** {{spec:ml_pk_bytes}} bytes. **Signature:** {{spec:ml_sig_bytes}} bytes.
- **Speed:** fast. Almost all of the time it takes to produce a pair of signatures is spent in the other component.

## SLH-DSA-SHAKE-256s

- **Standard:** FIPS 205, Stateless Hash-Based Digital Signature Algorithm. [The standard at NIST](https://csrc.nist.gov/pubs/fips/205/final).
- **Parameter set:** SLH-DSA-SHAKE-256s: SHAKE256 as the hash, 256-bit security parameter, the "small" variant, which makes signatures smaller and signing slower. Aimed at NIST security category 5.
- **Rests on:** the security of the hash function. No number-theoretic or lattice assumption.
- **Public key:** {{spec:slh_pk_bytes}} bytes. **Signature:** {{spec:slh_sig_bytes}} bytes.
- **Speed:** slow to sign. Producing a pair of signatures was measured at about 1.7 seconds, and verifying a pair at 2.3 to 4.1 milliseconds. See [sizes and measured costs]({{doc:pq-costs}}).
- **Stateless:** a signer keeps no counter. Signing the same message twice is safe, which older hash-based schemes could not offer.

## Together

| | Bytes |
|---|---:|
| Key bundle: version byte, ML-DSA public key, SLH-DSA public key | {{spec:key_bundle_bytes}} |
| ML-DSA-87 signature | {{spec:ml_sig_bytes}} |
| SLH-DSA-SHAKE-256s signature | {{spec:slh_sig_bytes}} |
| One participant's authorization, complete | {{spec:auth_bytes}} |

## How consensus uses them

The exact rule, word for word from the specification:

{{include:docs/spec/consensus-v1.md#3.2 Participant authorization}}

## What "category 5" means, and does not

NIST's category 5 means that breaking the scheme should be at least as hard as a key search on AES-256, by the best attacks known when the standard was written. It is a design target stated by the standard, not a proof and not a promise about attacks that have not been found.

## Choices QUBIQOIN did not make

- **A smaller parameter set.** ML-DSA-44 or SLH-DSA-128 would make transactions several times smaller. The coin is meant to be held for decades, so the largest sets were chosen and the size is paid.
- **The "fast" SLH-DSA variant.** It signs faster and has signatures of about 50 kB. The small variant was chosen because signature bytes are paid for by every DNA forever, and signing time only by the signer, once.
- **A pre-hash mode.** The message that is signed is already a 32-byte hash made by the protocol. See [what is signed]({{doc:pq-signed}}).

## Implementations

The reference software is written in Rust and checks its PQ-DUAL-v1 code against test vectors kept in the repository, including negative cases for each single-component forgery. A second, independent implementation in Python reproduces the consensus vectors. See [test vectors]({{doc:vectors}}).
