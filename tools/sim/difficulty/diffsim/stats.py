"""Summary statistics without third-party packages."""

from __future__ import annotations

import math
import zlib
from typing import Dict, Iterable, List, Optional, Sequence

# Two-sided 95 % quantiles of Student's t distribution.
_T975 = {
    1: 12.706, 2: 4.303, 3: 3.182, 4: 2.776, 5: 2.571, 6: 2.447, 7: 2.365, 8: 2.306, 9: 2.262, 10: 2.228,
    11: 2.201, 12: 2.179, 13: 2.160, 14: 2.145, 15: 2.131, 16: 2.120, 17: 2.110, 18: 2.101, 19: 2.093, 20: 2.086,
    21: 2.080, 22: 2.074, 23: 2.069, 24: 2.064, 25: 2.060, 26: 2.056, 27: 2.052, 28: 2.048, 29: 2.045, 30: 2.042,
    40: 2.021, 60: 2.000, 120: 1.980,
}  # fmt: skip


def t975(df: int) -> float:
    """97.5 % quantile of Student's t with `df` degrees of freedom (table,
    interpolated in 1/df above 30; 1.960 in the limit)."""
    if df < 1:
        return float("nan")
    if df in _T975:
        return _T975[df]
    if df > 120:
        lo_df, lo_v, hi_v = 120, 1.980, 1.960
        return hi_v + (lo_v - hi_v) * (lo_df / df)
    keys = sorted(_T975)
    below = max(k for k in keys if k < df)
    above = min(k for k in keys if k > df)
    w = (1 / df - 1 / above) / (1 / below - 1 / above)
    return _T975[above] + w * (_T975[below] - _T975[above])


def quantile(sorted_values: Sequence[float], q: float) -> float:
    """Linear-interpolation quantile of an ascending sequence."""
    n = len(sorted_values)
    if n == 0:
        return float("nan")
    if n == 1:
        return sorted_values[0]
    pos = q * (n - 1)
    lo = int(math.floor(pos))
    hi = min(lo + 1, n - 1)
    return sorted_values[lo] + (sorted_values[hi] - sorted_values[lo]) * (pos - lo)


def summarize(values: Iterable[Optional[float]]) -> Dict[str, float]:
    """Mean with a 95 % Student-t confidence interval, spread and quantiles.

    `None` and non-finite values are counted in `missing` and left out; the
    caller decides what a missing value means (for example "did not settle
    within the horizon")."""
    xs: List[float] = []
    missing = 0
    for v in values:
        if v is None or isinstance(v, float) and (math.isnan(v) or math.isinf(v)):
            missing += 1
        else:
            xs.append(float(v))
    n = len(xs)
    out: Dict[str, float] = {"n": n, "missing": missing}
    if n == 0:
        return out
    mean = math.fsum(xs) / n
    out["mean"] = mean
    if n > 1:
        var = math.fsum((x - mean) ** 2 for x in xs) / (n - 1)
        sd = math.sqrt(var)
        half = t975(n - 1) * sd / math.sqrt(n)
        out["sd"] = sd
        out["lo"] = mean - half
        out["hi"] = mean + half
    s = sorted(xs)
    out["median"] = quantile(s, 0.5)
    out["p05"] = quantile(s, 0.05)
    out["p95"] = quantile(s, 0.95)
    out["min"] = s[0]
    out["max"] = s[-1]
    return out


def wilson(successes: int, n: int) -> Dict[str, float]:
    """A proportion with its 95 % Wilson score interval."""
    if n == 0:
        return {"n": 0}
    z = 1.959964
    p = successes / n
    den = 1 + z * z / n
    centre = (p + z * z / (2 * n)) / den
    half = z * math.sqrt(p * (1 - p) / n + z * z / (4 * n * n)) / den
    return {"n": n, "k": successes, "mean": p, "lo": max(0.0, centre - half), "hi": min(1.0, centre + half)}


def stable_seed(*parts) -> int:
    """A seed that depends only on `parts` (not on the process or the run
    order): CRC-32 of their text form, widened."""
    text = "|".join(str(p) for p in parts).encode()
    return (zlib.crc32(text) << 20) ^ zlib.adler32(text)


__all__ = ["t975", "quantile", "summarize", "wilson", "stable_seed"]
