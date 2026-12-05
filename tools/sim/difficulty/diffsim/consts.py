"""Constants shared by the simulator. The consensus ones come from qbqref."""

from __future__ import annotations

from .oldrule import WINDOW as OLD_WINDOW
from .refrule import COIN, INITIAL_SUBSIDY, MAX_FUTURE_DRIFT, MTP_WINDOW, TARGET_SPACING

T = TARGET_SPACING  # 60 seconds
FTL = MAX_FUTURE_DRIFT  # 300 seconds: a timestamp may be at most this far ahead of a node's clock
WINDOW = OLD_WINDOW  # 90: the window of the archived rule (oldrule.py) and of the LWMA candidates
MTP_N = MTP_WINDOW  # 11
U64_MAX = 2**64 - 1
U128_MAX = 2**128 - 1

# Subsidy of the first halving period, in QBQ per block (500,000,000 qubit).
SUBSIDY_QBQ = INITIAL_SUBSIDY / COIN

# Genesis time of the test networks (specification section 2). Used as the
# origin of simulated clocks; no result depends on its value.
GENESIS_TS = 1_796_342_400

# Hashrate unit of the stochastic experiments: 1 MH/s. The equilibrium
# difficulty for it is 60,000,000, large enough that integer rounding of the
# difficulty plays no part.
H_UNIT = 1_000_000
D_UNIT = H_UNIT * T

# The project's own measurements (docs/mining/README.md, STANDARD parameters).
RTX4090_HS = 33_762_000
CPU32_HS = 1_739_000
MAINNET_PLACEHOLDER_D0 = 6_000_000_000
