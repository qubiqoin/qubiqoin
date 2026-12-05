# Registering a name: commit, wait, reveal

Registering a Q-ID name takes two transactions with a pause between them. The pause is the point: it makes it impossible for someone watching the network to see the name you want and register it first.

{{diagram:qid-register}}

## The attack it prevents

If registration were one transaction, the name would be visible in the mempool before it was mined. Anyone could copy it into a transaction of their own with a higher fee, and a miner could simply put its own registration into the block. The person who thought of the name would lose it, every time it was worth taking.

## Step 1: commit

You publish a NAME_COMMIT output. It contains a hash and nothing readable:

```
commit_hash = HP("Qubiqoin/qid/commit/v1", name, salt, owner, target, committer)
```

- `name` is the name you want.
- `salt` is 32 random bytes your wallet makes for this one commitment, so that nobody can test guesses against the hash.
- `owner` is the policy commitment that will own the name: usually your own address.
- `target` is the address the name will resolve to. It is fixed now, when you commit. To change it later you send an update after the registration, at an ordinary fee.
- `committer` is the policy commitment of the NAME_COMMIT output itself: the policy that controls it, usually your own.

Nobody can tell which name the hash stands for. Your wallet must keep the name, the salt, the owner and the target until it registers.

## Step 2: wait

The registration is valid only if the commit is at least {{spec:commit_min}} and at most {{spec:commit_max}} blocks old. At the target block time that is from about six minutes to about three days.

The minimum makes sure the commit is buried before the name is shown. A commit that is deeper than a likely reorganization cannot be pushed aside by someone who sees the reveal.

The maximum stops commits from being stockpiled forever.

## Step 3: reveal

You publish the NAME output with the name, the salt, the owner and the target, in a transaction that spends your NAME_COMMIT output. Every DNA recomputes the hash from the NAME output's own fields and the spent NAME_COMMIT output's policy commitment, and compares. DNA is what QUBIQOIN Network calls a node.

Now the name is visible, and it is too late to take it: anyone who wants to register it must first make a commit of their own and wait at least {{spec:commit_min}} blocks, by which time yours is mined.

## Why copying does not work

The 32 bytes of your commitment are public as soon as it is broadcast, and anyone can write the same bytes into an output of their own. That gains them nothing:

- **The owner and the target are bound.** A registration with any other owner or any other target gives a different hash. Nobody who sees your reveal can register the name for themselves, or for you with an address of their choosing.
- **The committing policy is bound.** A copied commitment under the copier's own policy matches no registration. A copy under your policy is an output only you can spend. A pre-commitment can be used by nobody but the policy that made it, and only for the registration it names.

Until 2026-12-04 the draft bound only the name, the salt and the owner. The security audit of that date (finding QBQ-C-1) showed that a copier could then register your name for you with its own target, so that payments to the name went to the copier. The target and the committing policy were added to the hash (decision 0003). No network has launched, so no registration under the old rule exists.

## The rule, from the specification

{{include:docs/spec/consensus-v1.md#9.3 Operations in a block at height h}}

## What can go wrong

- **Losing the salt or the target.** Without the salt, the owner and the target the commit was made for, the reveal cannot be made, and the commit is worthless. The reference wallet stores open pre-commitments and their salts in the recovery bundle: make a new bundle after committing. See [contract descriptors and the recovery bundle]({{doc:spec-descriptors}}).
- **Waiting too long.** After {{spec:commit_max}} blocks the commit can no longer be used. The coins in the NAME_COMMIT output are not lost: it is an ordinary spendable output.
- **Two people commit to the same name.** The first valid registration in the chain wins. The other's reveal is invalid, and they keep their coins minus the fees they paid for the commit.
- **Revealing too early.** Before {{spec:commit_min}} blocks the registration is invalid and is not mined. Wait and send it again.
- **Wanting another target.** A registration with a target other than the committed one matches no commitment. The reference wallet refuses it before signing; register with the committed target and send an update afterwards.
- **A majority of the hashrate.** No commit-and-reveal scheme stops miners with most of the hashrate who see a registration from keeping it out of blocks for {{spec:commit_min}} blocks and registering the name themselves.
- **Names are not open yet.** On mainnet registration opens at block {{spec:qid_open.mainnet}}.

## What it costs

Two transactions, each with at least one input of about 37 kB, plus the name fee in the second. See [name fees]({{doc:qid-fees}}).

## Related

- [Name rules and look-alike names]({{doc:qid-rules}})
- [Expiry, grace and renewal]({{doc:qid-expiry}})
