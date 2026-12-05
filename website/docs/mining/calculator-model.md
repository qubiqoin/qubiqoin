# The calculator's model and its limits

The mining calculator on qubiqoin.com turns a hashrate into an expected amount of QBQ and a range. This page says exactly how, so that nobody has to take the figure on trust, and lists everything the model leaves out.

## What is exact and what is estimated

- **Emission is exact.** The subsidy at a height, the coins issued so far and the next halving are integer arithmetic in qubit, the same as consensus.
- **A mining estimate is a statistical expectation.** It is computed in floating point and rounded down to whole qubit. It is not a ledger amount and not a promise.

## The model

1. **Your fraction of the network.** `s = your hashrate / (network hashrate + your hashrate)`. Your hashrate is added to the network's, because you would be part of it.
2. **Value of a share.** In the long run the pool pays out what flows in, so a share is worth `(subsidy + fees per block) / {{spec:share_ratio}}`. See [shares and the reward pool]({{doc:mining-shares}}).
3. **Shares you expect.** The network finds about {{spec:share_ratio}} shares per block and one block per {{spec:target_spacing}} seconds, so over a period you expect `s × {{spec:share_ratio}} × blocks in the period` shares.
4. **Expected amount.** Expected shares times the value of a share.
5. **Range.** The number of shares you actually find is random. It is modelled as a Poisson variable, and the range shown is the central 90 percent of that distribution: in the model, the real amount falls inside the range nine times out of ten.

For a small miner the range is wide. A miner that expects two shares a day will often find none.

## The inputs

| Input | Source |
|---|---|
| Your hashrate | You type it. Use the figure your own miner reports |
| Network hashrate | Read live from one DNA when available. Otherwise you type it |
| Block subsidy | Read live, or computed from the schedule for the first era |
| Fees per block | Recent average, read live. Otherwise zero |
| Power draw and electricity price | You type them. Optional |

DNA is what QUBIQOIN Network calls a node. Before launch no live input exists. The fields say "unavailable" and the calculator works only with numbers you enter. It never fills in a made-up network hashrate.

## What the model assumes

- **Every miner follows the reference software.** Only then are rewards proportional to hashrate. With the share inclusion window of {{spec:share_window}} blocks, the best timing strategy found in simulation is paid about {{spec:measured_timing_pct}} percent more than its share, and the miners on the reference software pay for it, so they can receive slightly less than the calculator says. See [measured reward economics]({{doc:mining-economics}}).
- **Your shares arrive in time.** A share that no block records within {{spec:share_window}} blocks is lost. A miner whose connection lags by {{spec:measured_slow_link_seconds}} seconds loses about {{spec:measured_slow_link_loss_pct}} percent of its income; the calculator assumes no such loss.
- **The network hashrate stays what it is now.** It will not.
- **One block every {{spec:target_spacing}} seconds.** The difficulty of every block is recomputed from its parent's solve time and steers the average towards that; single blocks vary widely. See [difficulty and block times]({{doc:mining-difficulty}}).
- **Fees stay at the recent average.**
- **The pool is at its long-run level.** Right after launch, or after a jump in hashrate, it is not.

## What is not modelled

- Changes in difficulty, hashrate or fees during the period.
- The state of the reward pool at the moment your shares are recorded.
- Stale shares: shares that arrive too late or on an abandoned branch.
- The payout queue and maturity. The calculator says what you would be credited, not when you can spend it. See [eligibility, payout queue and maturity]({{doc:mining-timeline}}).
- Hardware faults, downtime, and the time spent building the dataset at each epoch.
- The halving, if one falls inside the period. The next halving height is shown.
- The value of QBQ. An amount in another currency appears only when the internal market has a reference price backed by enough verified trades, and it is the price now, not a forecast.

## Electricity

If you enter power draw and price, the calculator shows what the electricity costs for the period. It does not subtract it from anything to produce a "profit", because that would need a price for QBQ that these sites do not predict. Electricity is a cost you pay whatever you mine. Nothing in the calculator says that mining covers it.

## No device list yet

The calculator has a device menu that is empty. A device is added only with a measured hashrate, the date and a source that can be named. The measurements published so far are single runs on one machine, and they are in the [hardware documentation]({{doc:mining-hardware}}), not in the menu.

## Check it yourself

The arithmetic is one small JavaScript module with no dependencies, `website/shared/calc.js`, and its tests run with `node --test`. The same file is meant to be used by the desktop wallet, so that both show the same numbers.

## Related

- [How mining rewards work]({{doc:rewards}})
- [Supply schedule]({{doc:money-schedule}})
