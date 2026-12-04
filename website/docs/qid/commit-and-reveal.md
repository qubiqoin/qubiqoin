# Registering a name: commit, wait, reveal

Registering a Q-ID name takes two transactions with a pause between them. The pause is the point: it makes it impossible for someone watching the network to see the name you want and register it first.

{{diagram:qid-register}}

## The attack it prevents

If registration were one transaction, the name would be visible in the mempool before it was mined. Anyone could copy it into a transaction of their own with a higher fee, and a miner could simply put its own registration into the block. The person who thought of the name would lose it, every time it was worth taking.

## Step 1: commit

You publish a NAME_COMMIT output. It contains a hash and nothing readable:

```
commit_hash = HP("Qubiqoin/qid/commit/v1", name, salt, commitment)
```

- `name` is the name you want.
- `salt` is 32 random bytes your wallet makes, so that nobody can test guesses against the hash.
- `commitment` is the policy commitment of the future owner: your own address.

Nobody can tell which name the hash stands for.

## Step 2: wait

The registration is valid only if the commit is at least {{spec:commit_min}} and at most {{spec:commit_max}} blocks old. At the target block time that is from about six minutes to about three days.

The minimum makes sure the commit is buried before the name is shown. A commit that is deeper than a likely reorganization cannot be pushed aside by someone who sees the reveal.

The maximum stops commits from being stockpiled forever.

## Step 3: reveal

You publish the NAME output with the name, the salt and your commitment, in a transaction that spends your NAME_COMMIT output. Every DNA recomputes the hash and compares. DNA is what QUBIQOIN Network calls a node.

Now the name is visible, and it is too late to take it: anyone who wants to register it must first make a commit of their own and wait at least {{spec:commit_min}} blocks, by which time yours is mined.

## Why copying the reveal does not work

The hash binds the **owner's commitment**. If an attacker copies your revealed name and salt into a transaction of their own, the registration it produces still names you as the owner, because any other owner gives a different hash. A revealed registration cannot be replayed for someone else.

## The rule, from the specification

{{include:docs/spec/consensus-v1.md#9.3 Operations in a block at height h}}

## What can go wrong

- **Losing the salt.** Without the salt the reveal cannot be made, and the commit is worthless. The reference wallet stores open pre-commitments and their salts in the recovery bundle: make a new bundle after committing. See [contract descriptors and the recovery bundle]({{doc:spec-descriptors}}).
- **Waiting too long.** After {{spec:commit_max}} blocks the commit can no longer be used. The coins in the NAME_COMMIT output are not lost: it is an ordinary spendable output.
- **Two people commit to the same name.** The first valid registration in the chain wins. The other's reveal is invalid, and they keep their coins minus the fees they paid for the commit.
- **Revealing too early.** Before {{spec:commit_min}} blocks the registration is invalid and is not mined. Wait and send it again.
- **Names are not open yet.** On mainnet registration opens at block {{spec:qid_open.mainnet}}.

## What it costs

Two transactions, each with at least one input of about 37 kB, plus the name fee in the second. See [name fees]({{doc:qid-fees}}).

## Related

- [Name rules and look-alike names]({{doc:qid-rules}})
- [Expiry, grace and renewal]({{doc:qid-expiry}})
