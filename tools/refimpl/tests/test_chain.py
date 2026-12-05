"""A small chain without proof of work: header chaining, MMR, LWMA, rewards, payouts,
filters, shares (section 8.6 minus proof of work) and the supply invariant."""

from __future__ import annotations

from dataclasses import replace
from typing import List, Tuple

from qbqref.block import Block
from qbqref.chain import BlockEffects, ChainState, build_block, connect_block, genesis_state
from qbqref.errors import ValidationError
from qbqref.filter import build_filter, filter_match
from qbqref.genesis import genesis_header
from qbqref.header import Header
from qbqref.merkle import filter_hash, payout_digest
from qbqref.mmr import Mmr
from qbqref.params import DEVNET
from qbqref.rewards import issued_through, payout_txid, subsidy
from qbqref.synthetic import Spend, build_stub_signed_tx, single_owner_policy, synth_hash
from qbqref.tx import DataOut, PayOut, TxIn
from qbqref.validate import utxo_total

from .util import RefTestCase

GENESIS_TIME = 1_796_342_400
INITIAL_DIFFICULTY = 200
ALICE = single_owner_policy("alice")
BOB = single_owner_policy("bob")
MINERS = (ALICE.commitment(), BOB.commitment())


def mine(state: ChainState, n: int, spacing: int = 60) -> Tuple[ChainState, List[Tuple[Block, BlockEffects]]]:
    """Extend ``state`` by ``n`` empty blocks, miners alternating, fixed spacing."""
    out = []
    for _ in range(n):
        h = state.height + 1
        block, _ = build_block(state, GENESIS_TIME + spacing * h, MINERS[(h - 1) % 2])
        state, fx = connect_block(state, block)
        out.append((block, fx))
    return state, out


class EmptyChain(RefTestCase):
    def setUp(self) -> None:
        self.genesis = genesis_state(DEVNET, GENESIS_TIME, INITIAL_DIFFICULTY)
        self.state, self.blocks = mine(self.genesis, 12)

    def test_genesis_state(self) -> None:
        g = self.genesis
        self.assertEqual(g.headers, (genesis_header(DEVNET, GENESIS_TIME, INITIAL_DIFFICULTY),))
        self.assertEqual((g.height, g.rewards.pool, g.utxo, g.names), (0, 0, {}, {}))
        g.check_supply()

    def test_header_chaining(self) -> None:
        headers = self.state.headers
        self.assertEqual(len(headers), 13)
        for parent, child in zip(headers, headers[1:]):
            self.assertEqual(child.height, parent.height + 1)
            self.assertEqual(child.prev, parent.block_hash())
            self.assertEqual(child.timestamp, parent.timestamp + 60)
            self.assertEqual(len(child.encode()), 300)

    def test_mmr_root_covers_all_blocks_up_to_the_parent(self) -> None:
        m = Mmr()
        for header in self.state.headers:
            # A header commits to the MMR of everything before it.
            self.assertEqual(header.mmr_root, m.root())
            m.push_block(header.block_hash(), header.difficulty)
        self.assertEqual(self.state.mmr_root(), m.root())

    def test_difficulty_stays_at_the_initial_value_with_exact_spacing(self) -> None:
        self.assertTrue(all(h.difficulty == INITIAL_DIFFICULTY for h in self.state.headers))

    def test_credits_and_payouts(self) -> None:
        """Devnet payout interval 4: alice (blocks 1, 3, 5) is paid at 5, bob (2, 4, 6) at 6, and so on."""
        pool = 0
        credits = {}
        paid_heights = {}
        for block, fx in self.blocks:
            h = block.header.height
            pool += subsidy(h)
            credit = pool // 256  # own header only: mul_div(pool, d, 8 * 32 * d)
            pool -= credit
            miner = MINERS[(h - 1) % 2]
            credits[miner] = credits.get(miner, 0) + credit
            self.assertEqual(fx.reward_effects.credited, credit)
            self.assertEqual(fx.rewards.pool, pool)
            if fx.payouts:
                paid_heights[h] = [(p.owner, p.value) for p in fx.payouts]
                for p in fx.payouts:
                    self.assertEqual(p.value, credits.pop(p.owner))
            self.assertEqual({o: a.amount for o, a in fx.rewards.accounts.items()}, credits)
        self.assertEqual(sorted(paid_heights), [5, 6, 11, 12])
        self.assertEqual([o for o, _ in paid_heights[5]], [MINERS[0]])
        self.assertEqual([o for o, _ in paid_heights[6]], [MINERS[1]])
        self.assertEqual([o for o, _ in paid_heights[11]], [MINERS[0]])
        self.assertEqual([o for o, _ in paid_heights[12]], [MINERS[1]])

    def test_reward_outputs(self) -> None:
        block, fx = self.blocks[4]  # height 5
        parent_hash = self.blocks[3][0].header.block_hash()
        self.assertEqual(fx.payout_outpoints, ((payout_txid(parent_hash, 5), 0),))
        entry = self.state.utxo[fx.payout_outpoints[0]]
        self.assertTrue(entry.is_reward)
        self.assertEqual(entry.height, 5)
        self.assertEqual(entry.output, PayOut(fx.payouts[0].value, MINERS[0]))
        self.assertEqual(block.header.payout_digest, payout_digest([(MINERS[0], fx.payouts[0].value)]))

    def test_filters(self) -> None:
        for block, fx in self.blocks:
            h = block.header.height
            if h in (5, 6, 11, 12):
                owner = fx.payouts[0].owner
                self.assertEqual(fx.filter_elements, (owner,))
                self.assertEqual(fx.filter, build_filter([owner], block.header.prev, h))
                self.assertTrue(filter_match(fx.filter, block.header.prev, h, owner))
            else:
                self.assertEqual(fx.filter, b"\x00\x00\x00\x00")
            self.assertEqual(block.header.filter_hash, filter_hash(fx.filter))

    def test_supply_invariant_every_block(self) -> None:
        state = self.genesis
        for block, _ in self.blocks:
            state, _ = connect_block(state, block)
            total = state.rewards.pool + state.rewards.total_accounts() + utxo_total(state.utxo)
            self.assertEqual(total, issued_through(state.height))
            self.assertEqual(state.issued(), 500_000_000 * state.height)

    def test_the_rule_takes_over_at_block_three(self) -> None:
        """With 30 s spacing blocks 1 and 2 keep the initial difficulty; from block 3
        each is ceil(D * 3600 / 3570) of its parent's."""
        state, blocks = mine(self.genesis, 6, spacing=30)
        difficulties = [b.header.difficulty for b, _ in blocks]
        self.assertEqual(difficulties[:2], [INITIAL_DIFFICULTY] * 2)
        # 200 * 3600 / 3570 = 201.68 -> 202; 202 -> 203.70 -> 204; 204 -> 205.71 -> 206; 206 -> 207.73 -> 208
        self.assertEqual(difficulties, [200, 200, 202, 204, 206, 208])


class HeaderRejections(RefTestCase):
    def setUp(self) -> None:
        self.state, _ = mine(genesis_state(DEVNET, GENESIS_TIME, INITIAL_DIFFICULTY), 4)
        self.block, _ = build_block(self.state, GENESIS_TIME + 300, MINERS[0])

    def reject(self, code: str, **header_fields) -> None:
        bad = replace(self.block, header=replace(self.block.header, **header_fields))
        self.assertRejects(code, connect_block, self.state, bad, exc=ValidationError)

    def test_valid(self) -> None:
        new_state, _ = connect_block(self.state, self.block)
        self.assertEqual(new_state.height, 5)

    def test_each_committed_field(self) -> None:
        self.reject("header-bad-height", height=6)
        self.reject("header-bad-prev", prev=bytes(32))
        self.reject("header-bad-difficulty", difficulty=INITIAL_DIFFICULTY + 1)
        self.reject("header-bad-mmr-root", mmr_root=bytes(32))
        self.reject("block-bad-tx-root", tx_root=bytes(32))
        self.reject("block-bad-witness-root", witness_root=bytes(32))
        self.reject("block-bad-share-root", share_root=bytes(32))
        self.reject("block-bad-payout-digest", payout_digest=bytes(32))
        self.reject("block-bad-filter-hash", filter_hash=bytes(32))
        self.reject("header-bad-version", version=2)

    def test_timestamp_must_exceed_parent_mtp(self) -> None:
        # History timestamps are genesis + 0, 60, 120, 180, 240; the upper median is genesis + 120.
        self.reject("header-timestamp-not-after-mtp", timestamp=GENESIS_TIME + 120)
        # Rule 2a: above the median is not enough, the parent's timestamp (genesis + 240) is the bound.
        self.reject("header-timestamp-below-parent", timestamp=GENESIS_TIME + 121)
        self.reject("header-timestamp-below-parent", timestamp=GENESIS_TIME + 239)
        ok = replace(self.block, header=replace(self.block.header, timestamp=GENESIS_TIME + 240))
        connect_block(self.state, ok)

    def test_miner_is_committed_through_the_payout(self) -> None:
        """At height 5 alice is paid including her credit for block 5; another miner changes the payout."""
        self.reject("block-bad-payout-digest", miner=MINERS[1])

    def test_nonce_and_signal_bits_are_free(self) -> None:
        ok = replace(self.block, header=replace(self.block.header, nonce=12345, version=0xABCD0001))
        connect_block(self.state, ok)

    def test_block_cannot_be_connected_twice(self) -> None:
        new_state, _ = connect_block(self.state, self.block)
        self.assertRejects("header-bad-height", connect_block, new_state, self.block, exc=ValidationError)


class Transactions(RefTestCase):
    def setUp(self) -> None:
        # Alice's first payout is created at height 5 and matures at height 7 (devnet maturity 2).
        self.state, blocks = mine(genesis_state(DEVNET, GENESIS_TIME, INITIAL_DIFFICULTY), 5)
        self.reward_op = blocks[4][1].payout_outpoints[0]
        self.reward = self.state.utxo[self.reward_op].output

    def spend(self, state: ChainState, fee: int = 1000):
        return build_stub_signed_tx(
            state.domain(),
            [TxIn(*self.reward_op)],
            [PayOut(self.reward.value - fee, BOB.commitment()), DataOut(b"chain test")],
            [self.reward],
            [Spend(ALICE, 0, ("alice",))],
        )

    def test_immature_reward_cannot_be_spent(self) -> None:
        tx = self.spend(self.state)
        self.assertRejects(
            "reward-immature", build_block, self.state, GENESIS_TIME + 360, MINERS[1], (), (tx,), exc=ValidationError
        )

    def test_spending_a_matured_reward(self) -> None:
        state, _ = mine(self.state, 1)  # height 6
        tx = self.spend(state, fee=1000)
        block, fx = build_block(state, GENESIS_TIME + 420, MINERS[0], (), (tx,))
        before_pool = state.rewards.pool
        new_state, fx2 = connect_block(state, block)
        self.assertEqual(fx, fx2)
        self.assertEqual(fx.fees, (1000,))
        self.assertEqual(fx.subsidy_and_fees, subsidy(7) + 1000)
        self.assertEqual(new_state.rewards.pool, before_pool + subsidy(7) + 1000 - fx.reward_effects.credited)
        self.assertNotIn(self.reward_op, new_state.utxo)
        self.assertIn((tx.txid(), 0), new_state.utxo)
        self.assertNotIn((tx.txid(), 1), new_state.utxo)
        # Filter: the spent commitment (alice) and the created PAY commitment (bob); DATA is not an element.
        self.assertEqual(sorted(fx.filter_elements), sorted({ALICE.commitment(), BOB.commitment()}))
        new_state.check_supply()

    def test_body_must_match_the_header(self) -> None:
        state, _ = mine(self.state, 1)
        tx = self.spend(state)
        block, _ = build_block(state, GENESIS_TIME + 420, MINERS[0], (), (tx,))
        self.assertRejects("block-bad-tx-root", connect_block, state, replace(block, txs=()), exc=ValidationError)
        other = self.spend(state, fee=2000)
        self.assertRejects("block-bad-tx-root", connect_block, state, replace(block, txs=(other,)), exc=ValidationError)

    def test_signature_is_bound_to_this_chain(self) -> None:
        """DOMAIN uses the genesis block hash: a spend signed for another genesis is invalid here."""
        state, _ = mine(self.state, 1)
        foreign = replace(state, headers=(genesis_header(DEVNET, GENESIS_TIME + 1, INITIAL_DIFFICULTY),) + state.headers[1:])
        tx = self.spend(foreign)
        self.assertRejects(
            "auth-invalid", build_block, state, GENESIS_TIME + 420, MINERS[0], (), (tx,), exc=ValidationError
        )


class Shares(RefTestCase):
    """Section 8.6 without the proof-of-work line."""

    def setUp(self) -> None:
        self.state, _ = mine(genesis_state(DEVNET, GENESIS_TIME, INITIAL_DIFFICULTY), 3)
        self.carol = synth_hash("chain/share-miner")

    def share_at_tip(self, state: ChainState, nonce: int = 7, **over) -> Header:
        """A share at the next block's height: same parent and difficulty, another miner."""
        fields = dict(
            version=1,
            height=state.height + 1,
            prev=state.tip.block_hash(),
            mmr_root=state.mmr_root(),
            tx_root=bytes(32),
            witness_root=bytes(32),
            share_root=bytes(32),
            filter_hash=bytes(32),
            payout_digest=bytes(32),
            miner=self.carol,
            timestamp=GENESIS_TIME + 999,
            difficulty=state.next_difficulty(),
            nonce=nonce,
        )
        fields.update(over)
        return Header(**fields)

    def test_share_is_credited_after_the_own_header(self) -> None:
        share = self.share_at_tip(self.state)
        block, fx = build_block(self.state, GENESIS_TIME + 240, MINERS[1], (share,))
        self.assertEqual(fx.credits, ((MINERS[1], 200), (self.carol, 200)))
        new_state, _ = connect_block(self.state, block)
        self.assertIn(self.carol, new_state.rewards.accounts)
        self.assertIn(share.block_hash(), new_state.credited_shares)
        pool = self.state.rewards.pool + subsidy(4)
        # Each credit depends only on the pool and the share's own weight: both get pool / 256.
        self.assertEqual(new_state.rewards.accounts[self.carol].amount, pool // 256)
        new_state.check_supply()

    def test_share_cannot_be_credited_twice(self) -> None:
        share = self.share_at_tip(self.state)
        block, _ = build_block(self.state, GENESIS_TIME + 240, MINERS[1], (share,))
        new_state, _ = connect_block(self.state, block)
        # The same header is still inside the 4-block window at the next height.
        self.assertRejects(
            "share-already-credited", build_block, new_state, GENESIS_TIME + 300, MINERS[0], (share,), exc=ValidationError
        )

    def test_older_share_must_fork_from_the_main_chain(self) -> None:
        # A competitor of main-chain block 3: builds on block 2, has block 3's difficulty.
        uncle = self.share_at_tip(replace(self.state, headers=self.state.headers[:3]))
        self.assertEqual(uncle.height, 3)
        block, fx = build_block(self.state, GENESIS_TIME + 240, MINERS[1], (uncle,))
        connect_block(self.state, block)
        self.assertEqual(fx.credits[1], (self.carol, 200))

    def test_share_rules(self) -> None:
        def reject(code: str, share: Header) -> None:
            self.assertRejects(
                code, build_block, self.state, GENESIS_TIME + 240, MINERS[1], (share,), exc=ValidationError
            )

        good = self.share_at_tip(self.state)
        reject("share-bad-prev", replace(good, prev=bytes(32)))
        reject("share-bad-difficulty", replace(good, difficulty=201))
        reject("share-bad-height", replace(good, height=5))
        reject("share-bad-height", replace(good, height=0))
        reject("share-bad-version", replace(good, version=2))
        reject("share-is-main-chain-block", self.state.headers[3])
        reject("share-is-main-chain-block", self.state.headers[1])
        uncle = self.share_at_tip(replace(self.state, headers=self.state.headers[:3]))
        reject("share-bad-difficulty", replace(uncle, difficulty=199))
        reject("share-bad-prev", replace(uncle, prev=self.state.headers[1].block_hash()))

    def test_share_window_is_4_blocks(self) -> None:
        uncle = self.share_at_tip(replace(self.state, headers=self.state.headers[:2]))  # height 2
        state, _ = mine(self.state, 2)  # tip 5
        self.assertEqual(state.height, 5)
        # Block 5 was the last that could credit a height-2 share (2 + 4 > 5); block 6 cannot.
        self.assertRejects(
            "share-too-old", build_block, state, GENESIS_TIME + 60 * 6, MINERS[1], (uncle,), exc=ValidationError
        )
        earlier, _ = mine(self.state, 1)  # tip 4, next block 5
        block, _ = build_block(earlier, GENESIS_TIME + 60 * 5, MINERS[0], (uncle,))
        connect_block(earlier, block)

    def test_shares_must_be_ascending_in_the_body(self) -> None:
        a = self.share_at_tip(self.state, nonce=1)
        b = self.share_at_tip(self.state, nonce=2)
        lo, hi = sorted((a, b), key=lambda s: s.block_hash())
        good, _ = build_block(self.state, GENESIS_TIME + 240, MINERS[1], (lo, hi))
        connect_block(self.state, good)
        bad, _ = build_block(self.state, GENESIS_TIME + 240, MINERS[1], (hi, lo))
        self.assertRejects("block-shares-not-ascending", connect_block, self.state, bad, exc=ValidationError)
