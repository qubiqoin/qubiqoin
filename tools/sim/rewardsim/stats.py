"""Small statistics helpers: mean with a 95 % Student-t confidence interval."""

from __future__ import annotations

import math

# two-sided 95 % critical values of Student's t for 1..30 degrees of freedom
_T975 = [
    12.706, 4.303, 3.182, 2.776, 2.571, 2.447, 2.365, 2.306, 2.262, 2.228,
    2.201, 2.179, 2.160, 2.145, 2.131, 2.120, 2.110, 2.101, 2.093, 2.086,
    2.080, 2.074, 2.069, 2.064, 2.060, 2.056, 2.052, 2.048, 2.045, 2.042,
]


def t_crit(df: int) -> float:
    """97.5 % quantile of Student's t with df degrees of freedom."""
    if df < 1:
        return float("nan")
    if df <= 30:
        return _T975[df - 1]
    z = 1.959964
    # Cornish-Fisher expansion, accurate to 1e-4 for df > 30
    return z + (z**3 + z) / (4 * df) + (5 * z**5 + 16 * z**3 + 3 * z) / (96 * df * df)


def mean_ci(values) -> dict:
    """Mean, sample standard deviation and 95 % confidence interval of the mean."""
    v = [float(x) for x in values]
    n = len(v)
    if n == 0:
        return {"mean": None, "lo": None, "hi": None, "sd": None, "n": 0}
    m = sum(v) / n
    if n == 1:
        return {"mean": m, "lo": None, "hi": None, "sd": None, "n": 1}
    sd = math.sqrt(sum((x - m) ** 2 for x in v) / (n - 1))
    half = t_crit(n - 1) * sd / math.sqrt(n)
    return {"mean": m, "lo": m - half, "hi": m + half, "sd": sd, "n": n}
