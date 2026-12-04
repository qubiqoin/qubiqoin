# Template: inheritance

The owner can spend at any time. A second person, the heir, can spend only after the coins have rested for a chosen number of blocks. If the owner stays active, the heir never gets a turn.

{{diagram:inheritance}}

## Exact policy

```
Policy   = version 1 || n_branches 2 || Branch A || Branch B
Branch A = flags 0x00 || k 1 || n 1 || key_id(owner)
Branch B = flags      || k 1 || n 1 || key_id(heir) || older u32          (flags bit 3)
       or  flags      || k 1 || n 1 || key_id(heir) || after_height u64   (flags bit 1)
```

Two branches. The descriptor is `inherit(O,E,older=N)` or `inherit(O,E,height=H)`. Branches are stored in ascending byte order, which the wallet handles.

## Spend paths

| Path | Needs | Available |
|---|---|---|
| Owner | Both signatures of the owner | At any time |
| Heir, with `older = N` | Both signatures of the heir | Once the output is at least `N` blocks old |
| Heir, with `height = H` | Both signatures of the heir | From block `H` onwards |

## The timer, exactly

This is the part that is most often misunderstood, so it is stated without softening.

- **`older` runs per output, from the block in which that output was created.** It is not a timer on the wallet or on the person. Every output has its own.
- **The timer restarts only when the owner moves the coins.** Logging in, opening the wallet or receiving a new payment does nothing to outputs that already exist. To reset the timer the owner must spend the output and send the coins to the contract again, which creates a new output and costs a fee.
- **A new payment into the contract starts its own timer** and leaves older outputs as they were. A contract can hold outputs with different remaining times.
- **After the delay both branches are valid at once.** The owner does not lose access. From that block on, whoever gets a transaction mined first, owner or heir, takes the output.
- **The heir needs no proof of anything.** Consensus knows nothing about death or absence. It only counts blocks. An heir with the key and the descriptor can spend as soon as the timer allows, whatever the owner's situation.

So an owner who wants to keep the heir out must move the coins before each timer runs out, for as long as they live. A delay of {{spec:qid_period}} blocks is about a year at the target block time.

## Sizes and fees

| | Bytes |
|---|---:|
| Policy | 76 |
| Witness, either branch | 37,159 |

Either branch costs the same as a single-owner spend. Each reset by the owner is one transaction with one input per output being refreshed.

## What to back up

**The owner:** the recovery phrase and the recovery bundle with the descriptor.

**The heir:** their own recovery phrase **and the descriptor.** Without the descriptor the heir cannot find the output, because the chain stores only the hash of the policy and the heir's phrase knows nothing about the owner's key id. Give the heir the descriptor when the contract is created. It contains no secret: holding it lets someone watch the contract, not spend it.

See [contract descriptors and the recovery bundle]({{doc:spec-descriptors}}).

## Failure cases

- **The heir has the key and no descriptor.** The most likely failure. The coins exist and nobody can reach them.
- **The owner forgets to refresh.** The heir can take the coins while the owner is alive and well.
- **The heir's key is stolen.** The thief waits for the timer like the heir would. The owner must move the coins to a new contract.
- **The owner's key is stolen.** The thief spends at once through the owner branch. The heir branch protects nothing against that.
- **The heir loses the key.** The owner branch still works; create a new contract.
- **The owner and the descriptor are both gone, and the heir never received it.** Unrecoverable.
- **Using it as a dead man's switch for secrets.** The delay is public once the output is spent, and the policy reveals both key ids. This template moves coins. It does not keep anything confidential.

## Related

- [Policies in QScript v1]({{doc:contracts}})
- [Timelocked savings]({{doc:c-timelock}}), for an absolute date without a second person
