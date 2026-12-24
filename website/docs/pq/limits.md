# What PQ-DUAL does not protect

PQ-DUAL-v1 answers one question: who may spend an output. It answers it against an attacker who can break one of two signature families, including with a quantum computer. Everything outside that question is outside its protection.

## Your keys on your device

Signatures prove possession of keys. They cannot tell the owner from someone who copied the keys.

- A stolen or photographed recovery phrase gives full control. No algorithm changes that.
- Malware on the computer that runs the wallet can read keys while they are in use, or change the address a payment goes to before it is signed.
- A weak password on the wallet file protects it only against a casual look.

## Mistakes in software

A correct algorithm can be implemented wrongly: a bad random number, a missed check, a side channel that leaks key bits through timing. QUBIQOIN is internally reviewed, not independently audited. Tests show that the code rejects what the specification says it must reject. They do not show the absence of every flaw.

## The future

Both algorithms are standards designed against the known quantum attacks. Neither is proven secure. A new mathematical attack on lattices would leave the hash-based signature standing, and the reverse. An attack on both, or a flaw in how they are combined, would not be covered. The design has a path to replace algorithms, described in [algorithm migration]({{doc:pq-migration}}), and that path needs time and a network upgrade.

## Proof of work

Mining is not signed. A quantum computer running Grover's algorithm would get at most a quadratic speed-up in searching for a nonce. Difficulty adjusts to whatever hardware exists. So this is a question about who mines, not about who can steal, and PQ-DUAL does not address it.

## 32-byte hashes

Addresses, transaction identifiers and Merkle roots are 256-bit SHA3 hashes. Against a quantum attacker the collision resistance of a 256-bit hash is lower than its classical 128 bits. What that means, and why the design accepts it, is on [commitments and 32-byte hashes]({{doc:pq-commitments}}).

## The network connection

Connections between DNA are encrypted with a hybrid of X25519 and ML-KEM-768, and they are **not authenticated**: the transport hides traffic from a passive listener, but a DNA cannot know who its peer is, and does not need to. Every block and transaction is verified on its own merits. DNA is what QUBIQOIN Network calls a node.

## The other side of a swap

In a BTC/QBQ atomic swap, the bitcoin side would be protected by Bitcoin's own elliptic-curve signatures. PQ-DUAL protects only the QBQ side. The [Exchanger]({{com}}/exchange/) contract test environment is confined to QBQ devnet and Bitcoin regtest.

## Privacy

Signatures hide nothing. Amounts and addresses on QUBIQOIN are public. See [the public ledger]({{doc:public-ledger}}).

## Old signatures stay on the chain

A signature published today stays public forever. If one algorithm is broken in the future, coins that have **already moved** are not at risk from that, because their outputs are spent. Coins that sit in an output whose key bundle was revealed by an earlier spend from the same address are protected by the second algorithm, and by not reusing addresses in the first place.
