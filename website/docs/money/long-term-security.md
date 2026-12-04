# Long-term security when the subsidy shrinks

Proof of work is paid for. Today's design pays for it mostly with new coins, and the schedule halves that payment every era until it reaches zero. This page states the problem plainly, because every coin with a capped supply has it and few say so.

## The mechanism

Rewriting the chain costs an attacker about as much as honest miners are paid to extend it. Miners are paid the reward pool's inflow: subsidy plus fees. So the cost of an attack follows:

```
security budget per block  =  subsidy  +  fees
```

measured in whatever QBQ is worth at the time.

## What the schedule does to it

{{eras_table}}

The subsidy halves every {{spec:halving_interval}} blocks, about four years at the target block time, and is zero after block {{spec:last_subsidy_height}}. If the value of a QBQ and the fees per block stayed the same, the security budget would halve with it.

## What can make up for it

- **A higher value of the coin.** If one QBQ is worth more, the same number of coins pays for more hashrate. Nobody can promise this, and these sites do not predict it.
- **Fees.** Every fee goes to the reward pool, including Q-ID name fees. But block space is small: at most {{spec:max_auths_per_block}} authorizations per block. A fee market on a chain with this little capacity means that fees per transaction must be high for fees per block to matter.

Neither is guaranteed. A chain whose blocks are mostly empty and whose subsidy has halved several times is cheaper to attack than it was.

## What is specific to QUBIQOIN

**Fees are large in bytes.** An ordinary payment is about 37 kB, so the same fee rate costs a QUBIQOIN user far more per payment than a Bitcoin user. That limits how much fee income can replace subsidy.

**The reward pool smooths, it does not add.** The pool pays out a fraction of its balance per share, so a block with unusually high fees raises rewards over the following blocks instead of making one block a prize. That removes one known incentive to re-mine a fee-rich block. It does not increase the total.

**CPU and GPU mining.** General-purpose hardware can be pointed at the chain quickly, in both directions. A short attack can rent hashrate more easily than it could for a chain mined by special-purpose machines that exist only for it.

## What the project does not claim

- That fees will be enough.
- That the coin's value will rise.
- That the schedule will be changed. The cap and the schedule are the monetary policy; changing them would be a different coin.

## What follows for users

- For a new or small network, wait for more confirmations than you would elsewhere. See [amounts and confirmations]({{doc:int-amounts}}).
- Watch the measured indicators, not adjectives: hashrate, the share of blocks found by the largest miners, and the depth of recent reorganizations are shown on the network page of qubiqoin.com once the network runs.

## The time scale

The first halving is about four years after launch and the subsidy ends after about 116 years at the target block time. The question is real, and it is not urgent. It is on this page so that nobody can say it was hidden.

## Related

- [Supply schedule]({{doc:money-schedule}})
- [Threat model]({{doc:sec-threat}})
