# Template: timelocked savings

Coins that nobody can move before a chosen block height or a chosen time, not even their owner. After that moment the usual threshold of signers applies.

{{diagram:timelocked-savings}}

## Exact policy

```
Policy  = version 1 || n_branches 1 || Branch
Branch  = flags || k || n || key_id[n] || after_height u64      (flags bit 1)
     or   flags || k || n || key_id[n] || after_time u64        (flags bit 2)
```

One branch with a threshold and one absolute lock.

| Lock | Condition | Compared with |
|---|---|---|
| `after_height = H` | The spending block's height is at least `H` | Block height |
| `after_time = T` | The median time past of the parent block is at least `T` | Unix time in seconds |

The descriptor is `timelock(height=H,k,K..)` or `timelock(time=T,k,K..)`.

## Spend paths

| Path | Needs | Available |
|---|---|---|
| The `k` signers | Both signatures of each | From the lock onwards |

Before the lock there is no path at all.

## Sizes and fees

| Policy | Policy bytes | Witness bytes |
|---|---:|---:|
| 1-of-1 with a lock | 45 | 37,128 |
| 2-of-3 with a lock | 109 | 74,270 |

The lock costs eight bytes. The fee is practically the same as for the same threshold without a lock.

## Choosing the lock

**Height** is exact in blocks and approximate in time. Blocks target {{spec:target_spacing}} seconds, so 525,600 blocks are about a year, but the real duration depends on how hashrate changes. If the hashrate falls sharply, blocks slow down until difficulty adjusts, and a height lock opens later than planned.

**Time** is compared with the median time past, the median of the timestamps of recent blocks, not with the clock on your wall. It lags real time, typically by a few blocks, so a time lock opens a little after the stated moment. It cannot be pulled forward by one miner writing a false timestamp.

A wallet may prepare and sign the spend before the lock opens. The network refuses the transaction until it is valid.

## What to back up

**The recovery phrase and the descriptor.** The lock value is part of the policy, and the chain stores only the policy's hash. With the keys and without the lock value, the output cannot be found or spent.

Back up the recovery bundle before funding, and keep the descriptor where you will find it after years. A savings lock is exactly the case in which a backup is needed long after it was made. See [contract descriptors and the recovery bundle]({{doc:spec-descriptors}}).

## Failure cases

- **No early exit.** There is no way to shorten the lock, for anyone. An emergency does not open it. If that is unacceptable, add a second branch with other signers when the contract is created, which makes it a different policy.
- **A mistyped lock.** A height with one digit too many locks the coins for decades. Convert the height to an approximate date yourself and read it twice before funding.
- **Keys lost during the wait.** Time does not stop for backups. Test restoring the wallet from the phrase and the bundle while the amount at risk is still small.
- **Descriptor lost.** The keys alone do not find the output.
- **Confusing absolute and relative locks.** This template uses an absolute moment. A lock that counts from the time the coins arrive is `older`, used by [inheritance]({{doc:c-inheritance}}).

## Related

- [Policies in QScript v1]({{doc:contracts}})
- [Multisig]({{doc:c-multisig}})
