# Transaction anatomy

A QUBIQOIN transaction spends existing outputs and creates new ones. It has two parts: a small **base** that says what moves where, and a large **witness** that proves the right to move it.

{{diagram:tx-anatomy}}

## The base

The base lists the inputs, each a reference to an earlier output, and the outputs, each with a kind and a body.

| Part | Bytes | Content |
|---|---:|---|
| Version | 2 | Always 1 |
| Input count | 2 | At least 1 |
| Each input | 36 | The identifier of an earlier transaction and the index of one of its outputs |
| Output count | 2 | At least 1 |
| Each PAY output | 41 | Kind, value in qubit, and the 32-byte commitment of the policy that guards it |

The transaction identifier, `txid`, is a hash of the base alone. Signatures are not part of it, so the identifier of a transaction cannot be changed by anyone who alters a signature.

## The witness

There is one witness per input, in the same order. It carries the policy of the output being spent, the number of the branch that is used, a preimage if the branch has a hash lock, and one authorization per required signer. An authorization is {{spec:auth_bytes}} bytes. See [the witness]({{doc:tx-witness}}).

A second identifier, `wtxid`, is a hash of the whole transaction, witness included.

## Sizes that follow

| Transaction | Bytes |
|---|---:|
| One single-owner input, two PAY outputs: an ordinary payment with change | 37,244 |
| Each additional single-owner input | 37,156 |
| Each additional PAY output | 41 |
| Largest transaction allowed | {{spec:tx_bytes}} |

A transaction has room for 28 authorizations, because of the size limit. Almost all of a transaction's size is its inputs. Outputs are nearly free, so paying many recipients at once is cheap and collecting many small outputs is expensive.

## The rules, from the specification

{{include:docs/spec/consensus-v1.md#5. Transactions}}

## What is not there

- **No lock time and no sequence numbers.** Time conditions live in policies, not in transactions.
- **No coinbase transaction.** Mining rewards are outputs created by consensus. See [fair launch and the flow of fees]({{doc:money-fair}}).
- **No script.** An output does not carry a program; it carries the hash of a typed policy. See [policies]({{doc:contracts}}).

## The fee

The fee is what the inputs hold minus what the outputs create. All of it goes to the reward pool. Consensus only requires that it is not negative and that it covers the name fee when a transaction registers or renews a name. What a DNA requires before it relays a transaction is policy: see [mempool and relay policy]({{doc:spec-mempool}}). DNA is what QUBIQOIN Network calls a node.

## Related

- [Output kinds]({{doc:tx-outputs}})
- [Sighash flags]({{doc:tx-sighash}})
- [Addresses and Bech32m]({{doc:tx-addresses}})
