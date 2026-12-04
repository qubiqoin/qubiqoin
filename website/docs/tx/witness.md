# The witness

The witness of an input is the proof that the spender may spend it. It reveals the policy behind the output's commitment, picks one branch of it, and supplies exactly what that branch demands.

## What it contains

```
Witness = policy_len u16 || policy[policy_len] || branch u8
          || has_preimage u8 (0 or 1) || preimage [32] (only when has_preimage = 1)
          || n_auth u8 || Auth[n_auth]
Auth    = key_index u8 || sighash_flag u8 || KeyBundle [2657] || ml_sig [4627] || slh_sig [29792]
```

| Field | Meaning |
|---|---|
| policy | The full policy. Its hash must equal the commitment of the output being spent |
| branch | Which branch of the policy this spend uses |
| preimage | The secret of a hash lock, only when the branch has one |
| Auth | One per required signer: which key of the branch, the sighash flag, the complete key bundle, and both signatures |

One Auth is {{spec:auth_bytes}} bytes. A policy is at most {{spec:policy_bytes}} bytes.

## How a DNA checks an input

In this order, word for word from the specification. DNA is what QUBIQOIN Network calls a node.

{{include:docs/spec/consensus-v1.md#5.1 Input validation}}

## Points that are easy to miss

**Exactly k, not at least k.** A 2-of-3 branch is satisfied by exactly two authorizations. A third is not a bonus; it makes the input invalid. That keeps one valid encoding per spend.

**Signers in ascending order.** The `key_index` values must rise. Two signers cannot be listed in either order, and the same key cannot sign twice.

**The whole key bundle is revealed.** A policy stores only key ids, 32 bytes each. The spender reveals each signer's full bundle, and its hash must equal the key id in the branch. That is why an authorization is large, and why keys stay unpublished until the first spend.

**The other branches are revealed too.** The witness contains the whole policy, so spending through one branch shows every other branch: the heir's key id in an inheritance, the refund height of a hash time-locked contract.

**Cheap checks come first.** A DNA compares hashes and reads integers before it verifies a signature, so a malformed witness is rejected before the expensive step.

## Witness sizes of the standard templates

| Template and branch | Policy bytes | Witness bytes |
|---|---:|---:|
| Single owner | 37 | 37,120 |
| Multisig or escrow, 2-of-3 | 101 | 74,262 |
| Timelocked savings, 1-of-1 with a height | 45 | 37,128 |
| Inheritance, either branch | 76 | 37,159 |
| HTLC, claim with the preimage | 112 | 37,227 |
| HTLC, refund | 112 | 37,195 |

The policy bytes hardly matter. The number of signers does: each one adds {{spec:auth_bytes}} bytes.

## Identifiers

`txid` hashes the base only. `wtxid` hashes the base and every witness. Two transactions with the same base and different valid witnesses have the same `txid` and move the same coins the same way.

## Building a witness with several signers

When the signers are different people, or one key is on an offline device, the transaction travels between them as a PSQT, a partially signed QUBIQOIN transaction. Each signer adds its authorization, and the last step assembles the witness. See [PSQT]({{doc:spec-psqt}}).

## Related

- [Policies in QScript v1]({{doc:contracts}})
- [What is signed, step by step]({{doc:pq-signed}})
