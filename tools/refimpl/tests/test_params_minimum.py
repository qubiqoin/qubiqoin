"""Section 2: the minimum initial difficulty (audit finding QBQ-C-6).

Below a block difficulty of 64 the share target of section 8.6 is 1, which
every header meets. A network other than devnet must therefore start at
``MIN_INITIAL_DIFFICULTY`` or above; parameters below it are refused and no
block is valid under them.
"""

from __future__ import annotations

import dataclasses

from qbqref.chain import evaluate_block, genesis_state
from qbqref.errors import ValidationError
from qbqref.params import (
    DEVNET,
    MAINNET,
    MIN_INITIAL_DIFFICULTY,
    SHARE_RATIO,
    TESTNET,
    initial_difficulty_is_valid,
    min_initial_difficulty,
)
from qbqref.rewards import share_difficulty

from .util import RefTestCase

GENESIS_TIME = 1_796_342_400
CODE = "params-initial-difficulty-below-minimum"


class MinimumInitialDifficulty(RefTestCase):
    def test_the_bound_and_why(self) -> None:
        self.assertEqual(MIN_INITIAL_DIFFICULTY, 1_000_000)
        # Shares are free below twice the share ratio ...
        self.assertEqual([share_difficulty(d) for d in (1, 40, 63, 64, 95, 96)], [1, 1, 1, 2, 2, 3])
        self.assertEqual(2 * SHARE_RATIO, 64)
        # ... and at the bound the ratio between a block and a share is
        # within 0.004 percent of 32.
        d = MIN_INITIAL_DIFFICULTY
        self.assertLess(abs(d / share_difficulty(d) - SHARE_RATIO) / SHARE_RATIO, 0.00004)
        self.assertGreater(d, 15_000 * 2 * SHARE_RATIO)

    def test_minimum_per_network(self) -> None:
        self.assertEqual(min_initial_difficulty(MAINNET), MIN_INITIAL_DIFFICULTY)
        self.assertEqual(min_initial_difficulty(TESTNET), MIN_INITIAL_DIFFICULTY)
        self.assertEqual(min_initial_difficulty(DEVNET), 1)
        for params in (MAINNET, TESTNET):
            for d, ok in ((0, False), (1, False), (63, False), (64, False), (200, False), (999_999, False), (1_000_000, True), (2**127, True)):
                self.assertEqual(initial_difficulty_is_valid(params, d), ok, msg=f"{params.name} {d}")
        for d, ok in ((0, False), (1, True), (40, True), (200, True)):
            self.assertEqual(initial_difficulty_is_valid(DEVNET, d), ok)
        # The values the test networks are defined with.
        self.assertTrue(initial_difficulty_is_valid(TESTNET, 20_000_000))
        self.assertTrue(initial_difficulty_is_valid(DEVNET, 200))

    def test_no_chain_exists_below_the_minimum(self) -> None:
        for params, d in ((TESTNET, 200), (MAINNET, 999_999), (DEVNET, 0)):
            self.assertRejects(CODE, genesis_state, params, GENESIS_TIME, d, exc=ValidationError)
        genesis_state(TESTNET, GENESIS_TIME, 1_000_000)
        genesis_state(DEVNET, GENESIS_TIME, 40)

    def test_no_block_is_valid_below_the_minimum(self) -> None:
        # A state put together without genesis_state.
        good = genesis_state(TESTNET, GENESIS_TIME, 1_000_000)
        bad = dataclasses.replace(good, initial_difficulty=63)
        self.assertRejects(CODE, evaluate_block, bad, bytes(32), exc=ValidationError)
        evaluate_block(good, bytes(32))
