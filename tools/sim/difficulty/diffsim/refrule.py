"""The consensus rule, imported from the Python reference implementation.

Nothing in this module computes a difficulty or a median itself. It only
makes `tools/refimpl` importable and re-exports the functions and constants
of `qbqref`, so that the simulator can compare its candidate rules with the
real rule of specification sections 8.2 and 8.4. Since decision 0004 that
rule is proposal A (`wtema-60|nondec`); the rule the research measured as
the baseline (`current`) is archived in `oldrule.py`.
"""

from __future__ import annotations

import os
import sys

_REFIMPL = os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "..", "refimpl"))
if _REFIMPL not in sys.path:
    sys.path.insert(0, _REFIMPL)

from qbqref.difficulty import next_difficulty as ref_next_difficulty  # noqa: E402
from qbqref.header import median_time_past as ref_median_time_past  # noqa: E402
from qbqref.params import (  # noqa: E402
    COIN,
    EMA_N,
    INITIAL_SUBSIDY,
    MAX_FUTURE_DRIFT,
    MTP_WINDOW,
    TARGET_SPACING,
)

REFIMPL_DIR = _REFIMPL

__all__ = [
    "ref_next_difficulty",
    "ref_median_time_past",
    "TARGET_SPACING",
    "EMA_N",
    "MTP_WINDOW",
    "MAX_FUTURE_DRIFT",
    "INITIAL_SUBSIDY",
    "COIN",
    "REFIMPL_DIR",
]
