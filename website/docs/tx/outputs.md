# Output kinds

An output is one of four kinds. Three hold coins or a name and can be spent. One publishes a few bytes and can never be spent.

| Kind | Name | Holds | Spendable | Used for |
|---:|---|---|---|---|
| 0 | PAY | A value and a policy commitment | Yes | Payments, change, every contract |
| 1 | DATA | Up to {{spec:data_bytes}} bytes | Never | A public note attached to a transaction |
| 2 | NAME_COMMIT | A value, a commitment and a hidden name hash | Yes | The first step of registering a Q-ID name |
| 3 | NAME | A value, a commitment and a name record | Yes | A registered Q-ID name |

Kinds 4 to 255 are reserved and rejected until a network upgrade defines them.

## PAY

A PAY output is 41 bytes: the kind, a value in qubit, and the 32-byte commitment of a policy. Whoever can satisfy that policy can spend the value. Every payment, every change output and every contract is a PAY output; a multisig or a time lock differs from an ordinary payment only in the policy behind the commitment.

A value of zero is valid in consensus. Outputs too small to be worth spending are discouraged by relay policy, which sets a dust threshold for PAY outputs. See [mempool and relay policy]({{doc:spec-mempool}}).

## DATA

A DATA output carries a length byte and up to {{spec:data_bytes}} bytes of payload. It has no value, never enters the set of unspent outputs, and costs every DNA nothing after the block is stored. DNA is what QUBIQOIN Network calls a node.

Use it for a short public reference: an invoice number, a hash of a document. Do not use it for anything private. It is published to everyone, forever. The explorer shows the payload as text only when it is printable, and always escapes it.

## NAME_COMMIT

The first half of a name registration. Its `commit_hash` is a hash of the name, a salt, the future owner, the target and the policy that controls this output, and reveals none of them. Only that policy can use it, and only for the registration it names. After the waiting time it is spent by the transaction that creates the NAME output. See [commit and reveal]({{doc:qid-commit}}).

## NAME

A NAME output is the record of a Q-ID name: the operation that produced it (register, update or renew; a transfer is an update that changes the owner), the name, and the address it resolves to. Its commitment is the policy of the owner. Changing anything about a name means spending this output and creating the next one, so every change needs the owner's two signatures. See [Q-ID names]({{doc:qid}}).

## The encoding, from the specification

```
TxOut   = kind u8 || body
  kind 0  PAY          value u64 || commitment Hash32
  kind 1  DATA         len u8 (0..=80) || payload[len]
  kind 2  NAME_COMMIT  value u64 || commitment Hash32 || commit_hash Hash32
  kind 3  NAME         value u64 || commitment Hash32 || op u8 || name_len u8 || name[name_len]
                       || target Hash32 || salt [32] (only when op = 0)
```

## Reward outputs

A mining payout is also an output, but it is not created by a transaction. Consensus creates it when an account is paid, and it can be spent only after it matures: {{spec:maturity.mainnet}} blocks on mainnet. Once mature it is spent like any PAY output. See [eligibility, payout queue and maturity]({{doc:mining-timeline}}).

## What there is no output for

There is no token output, no output that holds a program and no output with a hidden value. See [what QScript v1 deliberately cannot do]({{doc:c-limits}}).

## Related

- [Transaction anatomy]({{doc:tx}})
- [Specification: transactions]({{doc:spec-transactions}})
