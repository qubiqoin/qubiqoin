# tools/sim: reward scheme simulator

`rewardsim` is a seeded discrete-event simulator of the QUBIQOIN share reward
scheme (docs/spec/consensus-v1.md sections 8.6 and 10, unchanged from Genoryn
Krypton). It was written to measure the two economic findings R-1 and R-2 of
the upstream audit before the reward rules are frozen, and then to measure
one proposed remedy, a shorter share inclusion window (option B, section 9 of
the report). The report is `docs/research/reward-economics.md`; the raw
results are the JSON files in `docs/research/reward-economics/`.

Nothing here is consensus code and nothing here changes a rule. It is a
measuring instrument.

## Requirements

Python 3.13 with numpy. matplotlib only for the optional figures. No other
package is needed (the tests use the standard `unittest`).

All commands below are run from this directory (`tools\sim`) in PowerShell.

## Tests

    python -m unittest discover -s tests -t . -v

Expected last lines: `Ran 79 tests in ...` and `OK` (about a minute and a
half). With pytest installed, `python -m pytest tests` runs the same tests.

What they cover:

| File | Checks |
|---|---|
| `tests/test_reward.py` | `mul_div` against a line-by-line transcription of upstream on 20,000 random inputs and on the shift edge cases; `share_difficulty`; the emission schedule; `apply` against cases computed by hand (single header, 32 shares, the 4x weight cap, proportional scaling with 257 equal shares and with heavy shares, the payout interval, payout order, overflow errors); the four tests of upstream `reward.rs` ported as fixtures (`rewards_follow_hashrate_and_conserve_supply`, `excluding_other_shares_does_not_raise_own_credit`, `payouts_are_bounded_and_ordered`, `extreme_difficulties_do_not_overflow`). |
| `tests/test_difficulty.py` | LWMA by hand (exact spacing, the floor, the 6x clamp, the minimum), `median_time_past`, and the three tests of upstream `difficulty.rs`. |
| `tests/test_crosscheck.py` | The two independent floating-point models agree with the simulator (own-blocks-only withholding, pool timing), and the exact-proportion variant gives the upstream figure. |
| `tests/test_window.py` | The share window as a parameter: 32 is the default and gives the same results as before; a share is credited within the window or never; every candidate strategy of every window builds valid templates and conserves supply; the timing rule (last block means release, gain grows with the window, the rule's own model agrees with the simulator); omission makes shares expire only under a short window; block withholding (never or always winning a race); per-miner chain knowledge (agrees with the default model at short delays, deterministic, slow links); forced long rounds; scripted splits; the block weight cap. |
| `tests/test_sim.py` | Same seed gives the same result; the stream of headers and blocks does not depend on the strategies; supply conservation (`minted = pool + unpaid + paid`) under every strategy, with LWMA, fees and hashrate changes; every template of every strategy passes the consensus share checks (window, difficulty, no duplicate, hash order, at most 256, only shares the finder knows); the 32-block window; invalid templates are rejected; payout spacing; the statistics helpers. |

## Layout

| Path | Content |
|---|---|
| `rewardsim/params.py` | Consensus constants and the subsidy schedule. |
| `rewardsim/reward.py` | Exact integer port of upstream `reward.rs` (`mul_div`, `share_difficulty`, `apply`). |
| `rewardsim/difficulty.py` | Exact integer port of upstream `difficulty.rs` and `median_time_past`. |
| `rewardsim/sim.py` | The simulator (events, templates, measurement). The module docstring lists what is exact and what is modelled. |
| `rewardsim/strategies.py` | Share-release and template policies (honest and strategic). |
| `rewardsim/policy.py` | The release rule of `opt_timing`: timing on the pool balance, computed by dynamic programming for any window. |
| `rewardsim/experiments.py` | Experiment definitions of sections 3 to 7, parallel runner, aggregation with confidence intervals. |
| `rewardsim/window.py` | Experiment definitions of section 9 (option B: windows 2 to 32). |
| `rewardsim/crosscheck.py` | Independent floating-point models used to cross-check the simulator. |
| `rewardsim/compare.py` | Checks that one directory of results reproduces another, value for value. |
| `rewardsim/report.py`, `rewardsim/report_window.py` | Build every table of the report from the JSON files. |
| `rewardsim/plots.py` | Optional PNG figures. |
| `report_template.md` | The report text with `{{table:NAME}}` placeholders. |

## A first look

    python -m rewardsim demo --alpha 0.10 --blocks 5000

runs one seed with a 10 % attacker under a few strategies and prints its
revenue share against its hashrate share and against the honest run with the
same seed.

## Reproducing every table

1. Run the experiments. Each writes `<name>.json` into
   `docs\research\reward-economics\` (override with `--out DIR`).

        python -m rewardsim run all

   About 45 minutes on a 32-thread machine with the default `--procs`
   (CPU count minus 2). Results do not depend on the number of processes:
   every run is determined by its seed (`BASE_SEED + run index` in
   `experiments.py`), and a rerun reproduces every figure exactly. The runner
   stops if supply is not conserved in any run.
   A single experiment: `python -m rewardsim run main_constant`.
   A smoke run with wide intervals: `python -m rewardsim run all --quick --out scratch_out`.

2. Rebuild the report and the table appendix from the JSON files:

        python -m rewardsim report --template report_template.md --out ..\..\docs\research\reward-economics.md
        python -m rewardsim report --out ..\..\docs\research\reward-economics\tables.md

   Every number inside a table of the report is filled in by this step.
   Numbers quoted in the running text of `report_template.md` were copied from
   those tables by hand and must be re-checked if results change.

3. Optional figures:

        python -m rewardsim plots

4. Section 9 (option B). The experiments on the share window are a second
   group:

        python -m rewardsim run window

   About 40 minutes on a 32-thread machine. `window_tune` must run before
   `window_attack` (and `window_weightcap`), which read its ranking from the
   output directory; `run window` runs them in the right order. Then repeat
   step 2. `window_weightcap` (option F on top of a window) is not part of
   `run window`: it was not needed (section 9.5).

5. Checking that a changed simulator still gives the committed numbers:

        python -m rewardsim run all --out scratch_repro
        python -m rewardsim compare ..\..\docs\research\reward-economics scratch_repro

   `compare` reports, for every JSON file of the first directory that also
   exists in the second, whether every value is identical (running times
   excepted). This is how "the default window of 32 reproduces the first
   report exactly" was established (section 9.2).

| Experiment (`<name>.json`) | Report section and tables |
|---|---|
| `main_constant` | 5.1 baseline; 5.2 R-1; 5.3 omission; 5.4 R-2; 5.5 combination; 5.6 honest miners, pool, payouts; appendix |
| `delay_sweep` | 5.2 (delay 1..31) |
| `timing_wait` | 5.2 (pool timing with a bounded wait), used again in section 8 |
| `lwma_constant` | 5.7 real difficulty rule |
| `cycle_half`, `cycle_tenth` | 5.8 difficulty drop and rise |
| `sensitivity` | 5.9 |
| `crowd` | 5.10 |
| `pool_stats` | 3 (pool behaviour) and 6 (mechanism) |
| `crosscheck` | 5.2 (where the upstream 4 to 6 percent comes from) and 5.11 |
| `proportionality` | 7.1, 7.2 |
| `low_difficulty` | 7.3 |
| `join` | 7.4 |
| `invariants` | 5.6 (supply conservation and template validity under every strategy) |
| `window_tune` | 9.2 (ranking of the candidate strategies on tuning seeds; no reported number) |
| `window_attack` | 9.1, 9.3.1 to 9.3.6, 9.5, 9.6 |
| `window_model` | 9.3.1 |
| `window_crowd` | 9.3.7 |
| `window_drop` | 9.3.8 |
| `window_honest` | 9.1, 9.4.1 |
| `window_slow` | 9.1, 9.4.2 |
| `window_burst` | 9.4.3 |
| `window_prop` | 9.4.4 |
| `window_partition` | 9.4.5 |
| `window_launch` | 9.4.6 |

## Using the simulator directly

```python
from rewardsim import SimConfig, run
from rewardsim.experiments import hashrates
from rewardsim.strategies import PoolTiming

cfg = SimConfig(
    hashrates=hashrates(0.10, 5),      # attacker 10 %, five equal honest miners
    blocks=20_000, seed=1,
    mode="constant",                   # or "lwma" for the real difficulty rule
    strategies={0: PoolTiming(1.2)},   # miner index -> strategy; others are honest
    block_delay=2.0, share_delay=1.0,  # seconds
    template_refresh=10.0,             # honest template rebuild interval, seconds
    fee_mean=0,                        # qubit per block; fee_dist="const" or "exp"
    measure_from=301,                  # skip the start-up
    validate=True,                     # check every template against the consensus rules
)
res = run(cfg)
print(res["share_credit"][0] / sum(res["share_credit"]))   # attacker revenue share
```

Switches added for section 9 (all default to the present rules):
`share_window=4` sets the inclusion window; `awareness="chain"` lets every
miner mine on the highest block it has heard of (honest miners, constant
difficulty; needed for delays of 15 s and more); `link_extra=[30.0, 0.0, ...]`
gives one miner a slow link; `burst=(200, 600)` forces every 200th round to
hold 600 shares; `partition=(400, 10, [5, 6, 7, 8, 9])` splits the network
every 400 blocks for 10 blocks with those miners on the losing side;
`max_block_weight=64` is option F. Strategies added: `OptTiming`, `OmitLast`,
`Withhold`.

Other switches: `cycle=[(300, 1.0), (300, 0.5)]` alternates every miner's
hashrate; `schedule=[(500, [h, 9 * h])]` replaces the hashrates after a block
height; `series=True` records the pool, difficulty and credits of every block;
`daily=True` records credits and blocks per 1440-block day.

A new strategy is a subclass of `strategies.Strategy` with three hooks:
`on_share` (broadcast or hold a share it found), `on_tip` (release held shares
when it learns of a new block) and `select` (which known shares go into a block
it found). The simulator refuses, with `validate=True`, any template the
consensus rules would refuse.

## What is exact and what is a model

Exact (ported integer arithmetic, tested against upstream fixtures): `mul_div`,
credits, the 4x weight cap, proportional scaling, the per-share clamp to the
remaining pool, accounts and the payout rule, the 32-block share window, the
256-share limit, the order of shares in a block, LWMA and the timestamp rule.

Modelled: mining as a Poisson process; network delay as two constants; the
honest node's template cache as a fixed refresh interval; block races (the
earliest block wins, the loser counts as a share, as upstream does). No
reorganisations, no transaction-level fee market; block withholding only in
the two stylised forms of section 9.3.6. See sections 9.7 and 10 of the
report.
