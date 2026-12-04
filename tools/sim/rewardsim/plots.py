"""PNG figures from the experiment JSON files (optional; needs matplotlib)."""

from __future__ import annotations

import os

from .report import ALPHAS, _cfg, _load


def make_plots(d) -> list:
    import matplotlib
    matplotlib.use("Agg")
    import matplotlib.pyplot as plt

    paths = []
    main = _load(d, "main_constant")
    if main:
        fig, ax = plt.subplots(figsize=(8, 5))
        names = ["private", "private_release30", "delay1", "pool_timing_1.2", "omit", "dump256_age30_own",
                 "stuff_own_block", "combo_1.25"]
        xs = [a * 100 for a in ALPHAS]
        for nm in names:
            ys, lo, hi = [], [], []
            for a in ALPHAS:
                s = _cfg(main, a, 5)["strategies"][nm]["advantage"]
                ys.append(s["mean"])
                lo.append(s["mean"] - s["lo"])
                hi.append(s["hi"] - s["mean"])
            ax.errorbar(xs, ys, yerr=[lo, hi], marker="o", ms=3, capsize=2, lw=1, label=nm)
        ax.axhline(1.0, color="black", lw=0.8)
        ax.set_ylim(0.75, 1.30)
        ax.set_xscale("log")
        ax.set_xticks(xs)
        ax.set_xticklabels([f"{x:g}" for x in xs])
        ax.set_xlabel("attacker hashrate share (%)")
        ax.set_ylabel("revenue against honest behaviour, same seeds (1.00 = fair)")
        ax.set_title("Advantage by strategy, constant difficulty, 5 honest miners (95 % CI)")
        ax.legend(fontsize=7, ncol=2)
        ax.grid(alpha=0.3)
        p = os.path.join(d, "advantage_by_hashrate.png")
        fig.savefig(p, dpi=130, bbox_inches="tight")
        plt.close(fig)
        paths.append(p)

    sweep = _load(d, "delay_sweep")
    if sweep:
        fig, ax = plt.subplots(figsize=(8, 4.5))
        for a in (0.10, 0.33):
            ds = list(range(1, 32))
            ys = [_cfg(sweep, a)["strategies"][f"delay{k}"]["advantage"] for k in ds]
            ax.errorbar(ds, [y["mean"] for y in ys],
                        yerr=[[y["mean"] - y["lo"] for y in ys], [y["hi"] - y["mean"] for y in ys]],
                        marker="o", ms=3, capsize=2, lw=1, label=f"{a * 100:g} % attacker")
        ax.axhline(1.0, color="black", lw=0.8)
        ax.set_xlabel("blocks by which every share is broadcast late")
        ax.set_ylabel("revenue against honest behaviour (1.00 = fair)")
        ax.set_title("Fixed release delay (95 % CI)")
        ax.legend()
        ax.grid(alpha=0.3)
        p = os.path.join(d, "delay_sweep.png")
        fig.savefig(p, dpi=130, bbox_inches="tight")
        plt.close(fig)
        paths.append(p)

    # pool trajectory: one seed, honest against two strategies
    from .experiments import S0, hashrates
    from .sim import SimConfig, run
    from .strategies import make

    fig, axes = plt.subplots(3, 1, figsize=(9, 7.5), sharex=True)
    cases = [("all honest", 0.33, "honest"),
             ("33 % miner: dump256_age30_own", 0.33, ("dump", {"own_blocks": True})),
             ("5 miners with 50 % together: pool_timing_1.2", None, ("pool_timing", {"theta": 1.2}))]
    for ax, (title, alpha, spec) in zip(axes, cases):
        if alpha is None:
            h = 3_200_000 / 60.0
            rates = [0.1 * h] * 10
            strategies = {i: make(spec) for i in range(5)}
        else:
            rates = hashrates(alpha, 5)
            strategies = {0: make(spec)}
        res = run(SimConfig(hashrates=rates, blocks=700, seed=11, strategies=strategies, series=True))
        y = [x / S0 for x in res["series"]["pool_before"][300:700]]
        ax.plot(range(301, 701), y, lw=0.9)
        ax.axhline(8.0, color="black", lw=0.6, ls="--")
        ax.set_ylabel("pool (subsidies)")
        ax.set_title(title, fontsize=9)
        ax.set_ylim(0, 16)
        ax.grid(alpha=0.3)
    axes[-1].set_xlabel("block height (same seed in all three panels)")
    fig.suptitle("Reward pool before each block's credits; dashed line: 8 subsidies (the rule's target)", fontsize=10)
    p = os.path.join(d, "pool_trajectory.png")
    fig.savefig(p, dpi=130, bbox_inches="tight")
    plt.close(fig)
    paths.append(p)
    return paths
