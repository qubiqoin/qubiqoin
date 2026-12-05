# tools/sim/difficulty: difficulty adjustment simulator

`diffsim` is a seeded simulator of the QUBIQOIN difficulty adjustment rule
(docs/spec/consensus-v1.md sections 8.2 and 8.4). It was written to measure
audit finding QBQ-C-2 (docs/audit/2026-12-04-core-and-crypto.md) with random
block times and to compare replacement rules before the genesis block is
frozen. The report is `docs/research/difficulty-adjustment.md`; the raw
results are the JSON files in `docs/research/difficulty-adjustment/`; the
test vectors of the proposed rules are
`docs/research/difficulty-adjustment-vectors.json`.

Nothing here is consensus code and nothing here changes a rule. It is a
measuring instrument. Since decision 0004 the reference implementation
(`tools/refimpl/qbqref`) has proposal A (`wtema-60|nondec`); the simulator
imports `median_time_past` and the reference rule from it, and
`tests/test_rules.py` checks the reference rule against `wtema-60`. The rule
the research measured as the baseline (`current`, LWMA-1) is archived,
unchanged, in `diffsim/oldrule.py`, so the report stays reproducible; the
tests that describe it (marked "the archived rule" below) are about that
copy, not about consensus.

## Requirements

Python 3.13, standard library only. No package has to be installed.

All commands below are run from this directory (`tools\sim\difficulty`) in
PowerShell.

## Tests

    python -m unittest discover -s tests -t . -v

Expected last lines: `Ran 64 tests in ...` and `OK` (about half a minute).

| File | Checks |
|---|---|
| `tests/test_rules.py` | The reference implementation's rule is `wtema-60` (with the floor 1; the rule's own floor raises the result to 1,000,000 when the initial difficulty is at least that); the archived rule (`current`) is `oldrule.py`'s function; the parametrised LWMA with default arguments equals it on 3,000 random histories; every candidate keeps a regular chain's difficulty, stays within `[1, 2^128 - 1]` on extreme inputs and gives the initial difficulty at height 1; the padded window, the floors, the step limits and the signed solve times by hand; the ASERT cubic (endpoints, monotone, error below 0.013 %) and its integer scaling (floor of negative exponents, both saturations, monotone); the EMA formula, its rounding and the proof that no sequence of solve times beats equal spacing; the four timestamp rules. |
| `tests/test_auditmodel.py` | With the archived rule (`current`) the simulator gives the audit report's numbers: the table of finding QBQ-C-2 to the printed digit (11 rows), the line the ignored Rust test prints, the 14 difficulties of the backdated chain from genesis (and 4,567 and 26,086 times at blocks 16 and 20), the 53 strategies (honest 60.00 s, fastest 59.97 s). The Poisson engine with the luck switched off reproduces five rows of the table; with the luck on, the first block after a miner leaves takes `difficulty / hashrate` on average. |
| `tests/test_engine.py` | Same seed, same chain; every block of every strategy satisfies the candidate's timestamp rule, is at most 300 s ahead of the true time and carries the rule's difficulty; a block that cannot be stamped yet is held; exponential solve times (mean, spread, median), finders in proportion to hashrate, a hashrate change inside a block, a hopping miner's gate, clock offsets; the steady state. |
| `tests/test_scenarios.py` | The settling criterion and the other helpers; the statistics (t quantiles, intervals, Wilson, seeds that do not depend on the process); every scenario runs and shows what it should (the finding under the current rule, a launch with a wrong initial difficulty, a genesis-anchored schedule that starts late); the cumulative-work model against the gamma distribution and against plain sampling; the experiment cells are plain data; results do not depend on the number of processes; `compare`; the lowering measure charges a stall; the saw-tooth that makes the present rule run at 57.77 s in the port of the audit's model. |
| `tests/test_vectors.py` | The committed vectors file is what the generator writes; the reference implementation of the proposed text agrees with the simulator's rule classes on random histories; its 128-bit variant agrees with the unbounded one; every chain of the file replays. |

## Layout

| Path | Content |
|---|---|
| `diffsim/refrule.py` | Imports the reference rule (proposal A since decision 0004) and the consensus constants from `tools/refimpl/qbqref`. Computes nothing itself. |
| `diffsim/oldrule.py` | The rule of section 8.4 before decision 0004 (LWMA-1), archived unchanged: the `current` candidate. Not consensus. |
| `diffsim/rules.py` | The candidate difficulty rules (integer arithmetic) and the timestamp validity rules, one interface: `rule.next(ts, d, initial)`, `tsrule.lo(ts)`. |
| `diffsim/strategies.py` | Timestamp strategies of a miner: true time, lowest valid ("median plus one"), parent plus one, as far ahead as allowed, alternating, random, the auditor's 53, and the parametric families of the lowering search (hold and release, blocks, saw-tooth, constant spacing, one- and two-step look-ahead). |
| `diffsim/engine.py` | The mining model: Poisson block discovery, several miners, phases, hopping, clocks, the 300-second rule. The module docstring says what is exact and what is modelled. |
| `diffsim/auditmodel.py` | Line-by-line ports of the auditor's two expectation models, for any rule. |
| `diffsim/scenarios.py` | One run of each scenario and its metrics. |
| `diffsim/workfork.py` | Scenario (i): the chance that a private chain with chosen timestamps out-works the honest chain. |
| `diffsim/experiments.py` | Experiment cells, seeds, the parallel runner (at most 6 processes), the shortlist. |
| `diffsim/recommended.py` | Reference implementation of the proposed specification text, written from that text. |
| `diffsim/vectors.py` | Generates the test vectors. |
| `diffsim/report.py` | Builds every table from the JSON files; `compare`. |
| `diffsim/stats.py` | Means, Student-t intervals, quantiles, Wilson intervals, stable seeds. |
| `report_template.md` | The report text with `{{table:NAME}}` and `{{num ...}}` placeholders. |

## Reproducing every table

1. Run the experiments. Each writes `<name>.json` into
   `docs\research\difficulty-adjustment\` (override with `--out DIR`).

        python -m diffsim run all

   This uses 6 worker processes (`--procs N` for fewer; more than 6 is
   refused down to 6). Results do not depend on the number of processes:
   every run is determined by a seed computed from the experiment, the
   setting and the run number (`stats.stable_seed`), and a rerun reproduces
   every figure exactly. Running times on the machine of the report are in
   its section 2; the whole set took about 45 minutes of wall time there,
   half of it in `lower`.

   One experiment: `python -m diffsim run joinleave`. The two groups:
   `python -m diffsim run screening` (all candidates: `repro screen steady
   lower work`) and `python -m diffsim run battery` (the shortlist: `launch
   joinleave launchattack shares extreme hop split clocks workhash d0 tau`).
   A smoke run with few runs and wide intervals:
   `python -m diffsim run all --quick --out $env:TEMP\diffsim-scratch`.
   `python -m diffsim list` prints the experiments, their sizes and the
   shortlist.

2. Rebuild the report and the table appendix from the JSON files:

        python -m diffsim report

   writes `docs\research\difficulty-adjustment.md` (from
   `report_template.md`) and `docs\research\difficulty-adjustment\tables.md`
   (every table, also those the report only summarises). Every number inside
   a table and every number written as a `{{num ...}}` placeholder in the
   template (in the report: every number with an interval) is filled in by
   this step. Numbers typed into the running text of the template without
   an interval were copied by hand from the tables of the same section and
   must be re-checked if results change.

3. Regenerate the test vectors:

        python -m diffsim vectors

   writes `docs\research\difficulty-adjustment-vectors.json`.

4. Check that a changed simulator still gives the committed numbers:

        python -m diffsim run all --out $env:TEMP\diffsim-repro
        python -m diffsim compare ..\..\..\docs\research\difficulty-adjustment $env:TEMP\diffsim-repro

   `compare` reports for every JSON file of the first directory that also
   exists in the second whether every value is identical (running times
   excepted).

| Experiment (`<name>.json`) | Scenario of the task | Report section |
|---|---|---|
| `repro` | the auditor's table, chain and 53 strategies, current rule | 3.1 |
| `screen` | every candidate in the auditor's expectation model; the chain of lowest timestamps from genesis | 5.1 |
| `steady` | (a) steady state | 5.2 |
| `lower` | (f) lowering the difficulty, more blocks per hour | 5.3 |
| `work` | (i) cumulative work of a private chain | 5.4 |
| `launch` | (b) wrong initial difficulty, growing hashrate, late start | 6.1 |
| `d0` | (b) the mainnet placeholder against the measured hashrates | 6.1, 10 |
| `joinleave` | (c) a large miner joins and leaves | 6.2 |
| `launchattack` | (d) the same at launch | 6.3 |
| `shares` | (e) hashrate shares from 50 to 90 percent | 6.4 |
| `extreme` | (c) with 300 and 1,000 times the hashrate; is an emergency rule needed | 6.5 |
| `hop` | (g) hopping | 6.6 |
| `split` | (h) split and rejoin | 6.7 |
| `clocks` | what each timestamp rule costs honest miners with skewed clocks | 6.8 |
| `workhash` | (i) work per hash | 5.4 |
| `tau` | the constant of the two proposed rules | 7 |

## Using the simulator directly

```python
from diffsim.consts import D_UNIT, H_UNIT
from diffsim.engine import Miner, Sim
from diffsim.rules import parse_candidate
from diffsim.strategies import make_strategy, true_time

rule, tsrule = parse_candidate("current|mtp")          # "difficulty rule|timestamp rule"
sim = Sim(rule, tsrule, initial=D_UNIT, seed=1)        # genesis block only
honest = Miner(0, H_UNIT, true_time)                   # 1 MH/s, stamps its clock
sim.run([honest], blocks=300)                          # warm-up
big = Miner(1, 10 * H_UNIT, make_strategy("lowest"))   # ten times the hashrate, "median plus one"
sim.run([honest, big], seconds=6 * 3600)               # six hours of true time
sim.run([honest], blocks=90)                           # it has left
print(max(sim.d) / D_UNIT, (sim.found[-1] - sim.found[-91]) / 3600)
```

`sim.ts`, `sim.d`, `sim.found` and `sim.who` hold the timestamp, the
difficulty, the true time of discovery and the finder of every block.
Candidate names are listed by `python -m diffsim list` and defined in
`diffsim/rules.py`; strategy specifications are documented in
`strategies.make_strategy`. A new difficulty rule is a subclass of
`rules.Rule` with one method, `next(ts, d, initial)`; a new strategy is a
callable `f(lo, hi, clock, sim) -> timestamp`.

## What is exact and what is a model

Exact: the current difficulty rule and the median (the reference
implementation's own functions), the candidates' integer arithmetic, the
timestamp validity rules, integer timestamps, the 300-second limit.

Modelled: mining as a Poisson process; one chain without propagation delay
or stale blocks; every node's clock is the true time (miners' own clocks may
be offset); a block that is too early is held until it is not. No
transactions, no shares, no reward rule. A network split is two independent
chains and a comparison of their cumulative work. See section 11 of the
report for what was not modelled.
