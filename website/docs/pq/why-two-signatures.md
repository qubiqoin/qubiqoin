# Why two signatures

Every spend in QUBIQOIN carries two signatures over the same message, from two algorithms, and both must verify. This page gives the reasoning and what it costs.

## The problem with one

A signature scheme is safe until someone finds an attack. For elliptic curves the attack is known in principle: a large quantum computer running Shor's algorithm recovers private keys from public keys. Post-quantum schemes are designed against that, but they are young, and their security rests on problems that have been studied for far less time. Several candidates in the NIST process were broken with ordinary computers, late, after years of analysis.

A coin that depends on one such scheme depends on nobody finding a flaw in one family of mathematics for as long as the coins are held.

## Two families that fail differently

| | ML-DSA-87 | SLH-DSA-SHAKE-256s |
|---|---|---|
| Standard | FIPS 204 | FIPS 205 |
| Rests on | Hardness of lattice problems | Security of a hash function only |
| Signature | {{spec:ml_sig_bytes}} bytes | {{spec:slh_sig_bytes}} bytes |
| Signing speed | Fast | Slow: about two seconds |
| Main risk | A structural attack on lattices | Very few assumptions; mostly implementation mistakes |

An advance against lattices does not help against hash-based signatures, and the other way round. With both required, an attacker has to break both to forge a spend.

## Required by consensus, not offered as an option

The rule is in the block validity rules, not in the wallet. Every DNA rejects an authorization in which either signature is missing or wrong. There is no mode, flag, version or error path in which one is enough, and there is no address type that needs only one. DNA is what QUBIQOIN Network calls a node.

That matters more than the choice of algorithms. In an opt-in design the weakest address type decides the security of everyone who used it, and old coins stay exposed until their owners move them. Here nothing weaker was ever valid.

## Why not an elliptic curve as the second signature

A hybrid of one classical and one post-quantum signature protects against an early break of the post-quantum scheme, but only while no quantum computer exists. QUBIQOIN's pair is meant to hold in the case it was built for: both components resist the known quantum attacks.

## The price

- **Size.** One authorization is {{spec:auth_bytes}} bytes, so a block holds at most {{spec:max_auths_per_block}} of them.
- **Time.** Signing takes about two seconds per input. Verifying takes a few milliseconds.
- **Fees.** Fees follow size, so every payment pays for about 37 kB.

The measurements are on [sizes and measured costs]({{doc:pq-costs}}).

## What two signatures do not give

They do not make the coin safe forever, they do not protect a stolen recovery phrase, and they do not fix a bug in an implementation. See [what PQ-DUAL does not protect]({{doc:pq-limits}}) and [honest claims]({{doc:pq-claims}}).
