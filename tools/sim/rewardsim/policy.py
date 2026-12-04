"""Release policy of a small miner that times its shares on the public pool balance,
computed by dynamic programming for any inclusion window.

Model (the honest pool process of section 3 of the report, in units of one block
inflow): the pool the next block credits against is p; c shares are already
waiting for that block; every further public header is the block with
probability beta; a block that carries c shares leaves p * (1 - (c + 1) / 256)
and the next block starts from that plus 1.

A held share with k blocks left (the next block is one of them) can be released
now, which gets it credited at p unless the block arrives before the share has
spread (probability q; it is then credited by the following block, or lost if
there is none), or kept for another header. `timing_policy` returns, for every
k and p, the smallest c at which releasing is the better choice, and for a block
finder (who can include its own share without that risk) whether including it
beats keeping it.

The policy is optimal for a miner too small to move the pool, under this
model. For a large miner it is a heuristic like the others.
"""

from __future__ import annotations

from functools import lru_cache

import numpy as np

P_STEP = 0.05
P_MAX = 24.0
NP = int(round(P_MAX / P_STEP)) + 1
CMAX = 256


@lru_cache(maxsize=None)
def _solve(window: int, q: float, beta: float):
    p = np.arange(NP) * P_STEP
    c = np.arange(CMAX + 1)
    frac = np.minimum(c + 1, 256) / 256.0
    nxt_pool = p[:, None] * (1.0 - frac[None, :]) + 1.0          # pool of the following block
    cstar = np.zeros((window + 1, NP), dtype=np.int16)
    own = np.ones((window + 1, NP, CMAX + 1), dtype=bool)
    v0 = None                                                    # V_{k-1}(p, 0)
    for k in range(1, window + 1):
        if k == 1:
            nxt = np.zeros_like(nxt_pool)                        # not credited by this block: lost
            miss = nxt
        else:
            nxt = np.interp(nxt_pool, p, v0)                     # kept across the block
            miss = nxt_pool                                      # released but too late for this block
        rel = (1.0 - q) * p[:, None] + q * miss
        v = np.empty_like(nxt_pool)
        release = np.zeros(nxt_pool.shape, dtype=bool)
        v[:, CMAX] = rel[:, CMAX]
        release[:, CMAX] = True
        for j in range(CMAX - 1, -1, -1):
            cont = beta * nxt[:, j] + (1.0 - beta) * v[:, j + 1]
            r = rel[:, j]
            take = r >= cont
            v[:, j] = np.where(take, r, cont)
            release[:, j] = take
        cstar[k] = np.argmax(release, axis=1)
        own[k] = p[:, None] >= nxt
        v0 = v[:, 0]
    return cstar, own, v, rel


def timing_policy(window: int, q: float, beta: float):
    """Returns (cstar, own).

    cstar[k][i]: release a share with k blocks left when at least this many shares
                 wait for the next block and the pool is i * P_STEP.
    own[k][i][c]: as the finder of the next block, include the share (True) or keep it.
    """
    return _solve(window, q, beta)[:2]


def timing_value(window: int, q: float, beta: float):
    """Returns (value, at_once) for a share that has just been found, indexed [i][c]
    (pool i * P_STEP, c shares already waiting): its expected credit under the rule,
    and its expected credit if it is released at once. Both in block inflows."""
    return _solve(window, q, beta)[2:]

