# Honest claims

Words about security are cheap, and in this field many of them are false. This page lists what the project says about QUBIQOIN's cryptography, what it refuses to say, and why.

## What we say

| Claim | What backs it |
|---|---|
| Every spend needs an ML-DSA-87 signature and an SLH-DSA-SHAKE-256s signature, and consensus requires both. | The consensus specification, section 3, and tests that push single-component forgeries through real mined blocks. |
| There is no single-signature fallback. | The same rule: no mode, flag, version or error path accepts one component. |
| Both algorithms are NIST standards: FIPS 204 and FIPS 205. | The standards themselves. |
| QUBIQOIN is quantum-resistant: it is designed against the known quantum attacks on signatures. | The design of the two algorithms, as stated by their standards. |
| A single-signer authorization is {{spec:auth_bytes}} bytes, and a block holds at most {{spec:max_auths_per_block}}. | The specification and the benchmark report. |
| Internally reviewed, not independently audited. | It is simply the fact. |

## What we refuse to say

- **That it cannot be broken.** Nothing in cryptography earns that word. Both algorithms rest on assumptions, and assumptions fail.
- **That it is safe from quantum computers for all time.** It is designed against the attacks known today.
- **That it is safer than every other coin.** Security is not one number, and a network that has not launched has no track record at all.
- **That it has been audited**, by anyone, until an independent audit has happened and its report is public.
- **That two signatures make a wallet safe.** They protect the rule about who may spend. They do not protect a recovery phrase written in a note-taking app.
- **That standards are a guarantee.** A standard is the result of years of public analysis. It is the best available evidence, and it is not a proof.

## Words we use, and what we mean

- **Post-quantum:** the signature algorithms are from the families designed to resist quantum attacks.
- **Quantum-resistant:** designed against the known quantum attacks. Not immune, and not proven.
- **Quantum-safe crypto:** the same thing, in the words people search for.
- **Draft:** can still change. The specification is frozen only when the genesis block is built.
- **Measured:** someone ran it and wrote down the result, with the machine and the method.
- **Planned:** not built.

## If you find a claim on these sites that goes further

It is a mistake, and it should be reported like a bug: [open an issue]({{repo}}/issues). The build of these sites fails when a page contains one of a list of forbidden phrases, but a list cannot catch every way of overstating something.

## Why this matters more for a coin

A coin's value depends on people believing that its rules will hold. Overstating security borrows that belief against a future in which the claim is tested. The project would rather be believed less and be right.

## Related

- [What PQ-DUAL does not protect]({{doc:pq-limits}})
- [Review status]({{doc:sec-review}})
- [Threat model]({{doc:sec-threat}})
