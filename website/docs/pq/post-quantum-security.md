# Post-quantum security: PQ-DUAL-v1

## The rule

Every input of every transaction is authorised by **PQ-DUAL-v1**: two signatures by one participant over the same 32-byte message.

| Component | Standard | Family | Public key | Signature |
|---|---|---|---:|---:|
| ML-DSA-87 | FIPS 204 | lattice-based | 2,592 bytes | 4,627 bytes |
| SLH-DSA-SHAKE-256s | FIPS 205 | hash-based | 64 bytes | 29,792 bytes |

An authorisation is valid when the ML-DSA-87 signature verifies **and** the SLH-DSA-SHAKE-256s signature verifies. In the words of the consensus specification: there is no mode, flag, version or error path in which one component is sufficient.

- Both are enforced by consensus, on every spend, by every DNA. DNA is what QUBIQOIN Network calls a node.
- There is no single-signature fallback.
- Both use the pure signing interface (not pre-hash), each with its own context string, so a signature made for one component can never stand in for the other.
- No elliptic-curve signature appears anywhere in a spend.

## Why two different algorithms

ML-DSA rests on the hardness of lattice problems. SLH-DSA rests only on the security of a hash function. These are unrelated assumptions. A spend needs both signatures, so funds stay locked if one of the two families is broken, by a quantum computer or by ordinary cryptanalysis.

## The key bundle

A participant's two public keys travel together:

```
KeyBundle = profile (1 byte, 0x01) || ML-DSA-87 public key (2,592) || SLH-DSA public key (64)     2,657 bytes
key_id    = H("Qubiqoin/keybundle/v1", KeyBundle)
```

Profile `0x01` is the only profile. Any other profile byte is invalid: an unknown profile never verifies. Policies name participants by `key_id`, so an address commits to both public keys at once.

## What is signed

Both components sign the same message `A`. It binds:

- the network and its genesis block, so a signature cannot be replayed on another network;
- the transaction, under the chosen signature-hash flag;
- the output being spent and its policy;
- the branch of the policy that is used;
- the participant's complete key bundle.

Wallets sign with the flag that commits to all inputs and all outputs unless a protocol needs otherwise, such as the atomic sale of a Q-ID name.

## Size

One authorisation in a transaction's witness is the key bundle plus both signatures plus two bytes:

```
2 + 2,657 + 4,627 + 29,792 = 37,078 bytes
```

So a single-signer input is about 37 kB, and the SLH-DSA signature is most of it. Blocks are limited to 4 MiB (4,194,304 bytes) with no discount for witness data, which bounds a block to **at most 113** such authorisations. With ordinary single-owner payments, each with its own input and outputs, 112 fit and the 113th does not. A k-of-n multisig spend carries k authorisations.

## Measured cost

Measured for this project with the same libraries the reference code uses, one run on each of two machines. Median values:

| Operation | Desktop CPU (i9-13900K) | 8-vCPU cloud server |
|---|---:|---:|
| Sign one pair | 1.66 s | 1.96 s |
| Verify one pair | 2.3 ms on a fast core, 4.1 ms on a slow core | 2.7 ms |

In round figures: signing takes about 2 seconds per input, and verifying takes about 2.3 to 4 milliseconds. A block filled with 113 authorisations verifies in well under one second on a single core of either machine, against a 60-second block target. Verification is not the constraint; block space is.

The recommended order of checking is ML-DSA first: an invalid ML-DSA signature is then rejected for about a tenth of the cost of a full verification. An invalid SLH-DSA signature always costs as much as a valid one.

The full report, with its method and limitations, is `docs/benchmarks/pq-dual-v1/README.md` in the [repository]({{repo}}). Those limitations matter: two machines, one run each, on machines that were not idle; hardware weaker than these was not measured.

## What it protects

- **Ownership of QBQ.** Spending an output needs both signatures of every required participant of the policy branch used.
- **Q-ID names.** Updating, renewing, transferring or selling a name spends its record, which needs the owner's paired signatures.
- **Mining rewards.** Rewards are created by consensus without any signature, and are then spent like any other output.

## What it does not protect

- **It is not a proof of security for all time.** ML-DSA and SLH-DSA are standards designed to resist the known quantum attacks. Neither is proven secure.
- **Implementations.** The libraries implement FIPS 204 and FIPS 205 but are not validated cryptographic modules, and no constant-time analysis has been done. QUBIQOIN is internally reviewed, not independently audited.
- **Network links.** Connections between DNA are encrypted opportunistically and are not authenticated. Consensus never depends on who a peer is.
- **Your keys.** A copied recovery phrase or a compromised device defeats any signature scheme.
- **Privacy.** Signatures decide who may spend. Amounts and addresses are public.

## The Bitcoin-swap boundary

A BTC/QBQ atomic swap uses a hash time-locked contract on each chain, both naming the same SHA-256 hash. SHA-256 enables interoperability with Bitcoin. The [Exchanger]({{com}}/exchange/) contract test environment is restricted to test networks. Bitcoin keys do not inherit QBQ’s signature guarantees.

- On QUBIQOIN, claiming or refunding the locked QBQ needs PQ-DUAL-v1 signatures, like any spend.
- On Bitcoin, the locked bitcoin is protected by Bitcoin's own rules and its elliptic-curve signatures. QUBIQOIN cannot change that.
- The hash-lock preimage is not signed and becomes public when it is used. That is how a swap works, on any chain.

During such a swap, the bitcoin would be exactly as safe as bitcoin is.

## Changing algorithms later

Key profiles other than `0x01` are invalid until an upgrade defines them. An upgrade is specified with a signal bit and activates only when miners signal for it; no key held by anyone can activate one. Existing outputs keep the conditions they were created with: moving to a future signature profile is done by spending to a new policy.
