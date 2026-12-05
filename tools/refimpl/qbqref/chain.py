"""A small in-memory chain: building and connecting blocks WITHOUT proof of work.

This ties the other modules together so that header chaining, the header MMR,
difficulty, transactions, names, rewards, payouts, the compact filter and the
supply invariant can be followed block by block (sections 8, 9, 10, 11, 13).

NOT checked here, by design:

- section 8.2 rule 6 and section 8.3: KryptoHash proof of work (headers built
  here have whatever nonce the caller gives and would not pass it);
- section 8.2 rule 3: the wall-clock rule;
- the ``verify(...)`` line of section 8.6 for shares (the other share rules
  of 8.6 are checked);
- post-quantum signatures: delegated to the ``verify_auth`` callback of
  ``validate.py``.

Written from the specification text; the reward rule and the MMR are the
upstream-derived modules described in the README.
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Dict, FrozenSet, List, Sequence, Tuple

from .block import Block
from .difficulty import next_difficulty
from .errors import SpecError, ValidationError
from .filter import block_filter_elements, build_filter
from .genesis import genesis_header
from .header import Header, median_time_past, version_ok
from .merkle import filter_hash, payout_digest, share_root, tx_root, witness_root
from .mmr import mmr_root
from .names import NameRecord
from .params import SHARE_WINDOW, NetworkParams, initial_difficulty_is_valid, min_initial_difficulty
from .rewards import (
    Payout,
    RewardEffects,
    RewardState,
    apply_rewards,
    block_inflow,
    commit_effects,
    issued_through,
    payout_txid,
)
from .sighash import domain
from .tx import Outpoint, Tx, TxOut
from .validate import (
    BlockContext,
    UtxoEntry,
    VerifyAuth,
    apply_payouts,
    lookup_inputs,
    stub_verify_auth_test_only,
    utxo_total,
    validate_tx,
)


@dataclass(frozen=True)
class ChainState:
    """Everything consensus needs to know after the tip block.

    ``headers[i]`` is the main-chain header at height ``i`` (``headers[0]`` is
    genesis). ``credited_shares`` holds the block hashes of every share
    credited on this chain (section 8.6).
    """

    params: NetworkParams
    initial_difficulty: int
    headers: Tuple[Header, ...]
    utxo: Dict[Outpoint, UtxoEntry]
    names: Dict[bytes, NameRecord]
    rewards: RewardState
    credited_shares: FrozenSet[bytes]

    @property
    def tip(self) -> Header:
        return self.headers[-1]

    @property
    def height(self) -> int:
        return self.tip.height

    def history(self) -> List[Tuple[int, int]]:
        """``(timestamp, difficulty)`` of all blocks ending with the tip (section 8.2)."""
        return [(h.timestamp, h.difficulty) for h in self.headers]

    def domain(self) -> bytes:
        """Section 2: DOMAIN for this chain."""
        return domain(self.params.chain_id, self.headers[0].block_hash())

    def mmr_root(self) -> bytes:
        """Section 8.2.1: the MMR root over blocks ``0 .. tip``, expected in the next header."""
        return mmr_root([(h.block_hash(), h.difficulty) for h in self.headers])

    def next_difficulty(self) -> int:
        """Section 8.4: the difficulty the next block must have."""
        return next_difficulty(self.history(), self.initial_difficulty)

    def issued(self) -> int:
        """Section 10.2: ``issued(h)`` at the tip."""
        return issued_through(self.height)

    def check_supply(self) -> None:
        """Section 10.2: ``issued(h) = pool + sum(accounts) + sum(unspent outputs)``."""
        total = self.rewards.pool + self.rewards.total_accounts() + utxo_total(self.utxo)
        if total != self.issued():
            raise ValidationError("supply-invariant-broken", f"{total} != issued {self.issued()}")


@dataclass(frozen=True)
class BlockEffects:
    """What a block at the next height does, computed from the state and the block body."""

    height: int
    parent_hash: bytes
    difficulty: int
    mtp: int
    mmr_root: bytes
    tx_root: bytes
    witness_root: bytes
    share_root: bytes
    fees: Tuple[int, ...]
    subsidy_and_fees: int
    credits: Tuple[Tuple[bytes, int], ...]
    reward_effects: RewardEffects
    payouts: Tuple[Payout, ...]
    payout_outpoints: Tuple[Outpoint, ...]
    payout_digest: bytes
    filter_elements: Tuple[bytes, ...]
    filter: bytes
    filter_hash: bytes
    utxo: Dict[Outpoint, UtxoEntry]
    names: Dict[bytes, NameRecord]
    rewards: RewardState


def genesis_state(
    params: NetworkParams,
    genesis_time: int,
    initial_difficulty: int,
    anchor: bytes = b"",
) -> ChainState:
    """Section 13: the state after the genesis block (no coins, no names, empty pool).

    Section 2: an initial difficulty below the network's minimum is refused;
    no chain exists under such parameters.
    """
    if not initial_difficulty_is_valid(params, initial_difficulty):
        raise ValidationError(
            "params-initial-difficulty-below-minimum",
            f"{params.name}: initial difficulty {initial_difficulty}, minimum {min_initial_difficulty(params)}",
        )
    return ChainState(
        params=params,
        initial_difficulty=initial_difficulty,
        headers=(genesis_header(params, genesis_time, initial_difficulty, anchor),),
        utxo={},
        names={},
        rewards=RewardState(),
        credited_shares=frozenset(),
    )


def check_shares(state: ChainState, shares: Sequence[Header], difficulty: int) -> None:
    """Section 8.6 for the shares of the next block, except the proof-of-work line.

    ``h`` is ``state.height + 1``, ``p`` the tip hash and ``d`` = ``difficulty``.
    """
    h = state.height + 1
    p = state.tip.block_hash()
    seen = set()
    for s in shares:
        if not version_ok(s.version):
            raise ValidationError("share-bad-version", f"version 0x{s.version:08x}")
        if not 1 <= s.height <= h:
            raise ValidationError("share-bad-height", f"share height {s.height}, block height {h}")
        if not s.height + SHARE_WINDOW > h:
            raise ValidationError("share-too-old", f"share height {s.height}, block height {h}")
        s_hash = s.block_hash()
        if s_hash in state.credited_shares or s_hash in seen:
            raise ValidationError("share-already-credited", s_hash.hex())
        seen.add(s_hash)
        if s.height == h:
            if bytes(s.prev) != p:
                raise ValidationError("share-bad-prev", "a share at the block's height must build on the parent")
            if s.difficulty != difficulty:
                raise ValidationError("share-bad-difficulty", "a share at the block's height must have its difficulty")
        else:
            main = state.headers[s.height]
            if bytes(s.prev) != state.headers[s.height - 1].block_hash():
                raise ValidationError("share-bad-prev", "share does not build on the main chain")
            if s_hash == main.block_hash():
                raise ValidationError("share-is-main-chain-block", "a main-chain block is not a share")
            if s.difficulty != main.difficulty:
                raise ValidationError("share-bad-difficulty", "share difficulty differs from the main-chain block's")


def evaluate_block(
    state: ChainState,
    miner: bytes,
    shares: Sequence[Header] = (),
    txs: Sequence[Tx] = (),
    verify_auth: VerifyAuth = stub_verify_auth_test_only,
    check_witnesses: bool = True,
) -> BlockEffects:
    """Compute everything the next block commits to and causes.

    Transactions are applied in order (section 8.5); the fees and the subsidy
    enter the pool; the block's own header is credited first, then the body's
    shares in body order (section 8.6); due accounts are paid (section 10) and
    their reward outputs created (section 10.1); the filter is built from the
    spent and created outputs and the payout owners (section 11).
    """
    # Section 2: no header is valid under parameters below the minimum
    # initial difficulty (a state can be built by hand without genesis_state).
    if not initial_difficulty_is_valid(state.params, state.initial_difficulty):
        raise ValidationError(
            "params-initial-difficulty-below-minimum",
            f"{state.params.name}: initial difficulty {state.initial_difficulty}",
        )
    h = state.height + 1
    parent_hash = state.tip.block_hash()
    history = state.history()
    difficulty = next_difficulty(history, state.initial_difficulty)
    mtp = median_time_past([t for t, _ in history])
    check_shares(state, shares, difficulty)

    ctx = BlockContext(height=h, mtp=mtp, params=state.params, domain=state.domain())
    utxo: Dict[Outpoint, UtxoEntry] = dict(state.utxo)
    names: Dict[bytes, NameRecord] = dict(state.names)
    fees: List[int] = []
    spent_outputs: List[TxOut] = []
    created_outputs: List[TxOut] = []
    for tx in txs:
        result = validate_tx(tx, utxo, names, ctx, verify_auth, check_witnesses)
        spent_outputs.extend(entry.output for entry in lookup_inputs(tx, utxo))
        created_outputs.extend(tx.outputs)
        utxo, names = result.utxo, result.names
        fees.append(result.fee)

    credits: List[Tuple[bytes, int]] = [(bytes(miner), difficulty)]
    credits.extend((bytes(s.miner), s.difficulty) for s in shares)
    inflow = block_inflow(h, fees)
    fx = apply_rewards(state.rewards, h, difficulty, inflow, credits, state.params.payout_interval)
    rewards = commit_effects(state.rewards, fx)
    utxo = apply_payouts(utxo, parent_hash, h, fx.payouts)
    ptxid = payout_txid(parent_hash, h)

    elements = block_filter_elements(spent_outputs, created_outputs, [p.owner for p in fx.payouts])
    filt = build_filter(elements, parent_hash, h)
    return BlockEffects(
        height=h,
        parent_hash=parent_hash,
        difficulty=difficulty,
        mtp=mtp,
        mmr_root=state.mmr_root(),
        tx_root=tx_root([tx.txid() for tx in txs]),
        witness_root=witness_root([tx.wtxid() for tx in txs]),
        share_root=share_root([s.block_hash() for s in shares]),
        fees=tuple(fees),
        subsidy_and_fees=inflow,
        credits=tuple(credits),
        reward_effects=fx,
        payouts=fx.payouts,
        payout_outpoints=tuple((ptxid, j) for j in range(len(fx.payouts))),
        payout_digest=payout_digest([(p.owner, p.value) for p in fx.payouts]),
        filter_elements=tuple(elements),
        filter=filt,
        filter_hash=filter_hash(filt),
        utxo=utxo,
        names=names,
        rewards=rewards,
    )


def build_block(
    state: ChainState,
    timestamp: int,
    miner: bytes,
    shares: Sequence[Header] = (),
    txs: Sequence[Tx] = (),
    nonce: int = 0,
    version: int = 1,
    verify_auth: VerifyAuth = stub_verify_auth_test_only,
    check_witnesses: bool = True,
) -> Tuple[Block, BlockEffects]:
    """Assemble the next block on ``state`` with every commitment filled in. No proof of work."""
    fx = evaluate_block(state, miner, shares, txs, verify_auth, check_witnesses)
    header = Header(
        version=version,
        height=fx.height,
        prev=fx.parent_hash,
        mmr_root=fx.mmr_root,
        tx_root=fx.tx_root,
        witness_root=fx.witness_root,
        share_root=fx.share_root,
        filter_hash=fx.filter_hash,
        payout_digest=fx.payout_digest,
        miner=bytes(miner),
        timestamp=timestamp,
        difficulty=fx.difficulty,
        nonce=nonce,
    )
    return Block(header=header, shares=tuple(shares), txs=tuple(txs)), fx


def connect_block(
    state: ChainState,
    block: Block,
    verify_auth: VerifyAuth = stub_verify_auth_test_only,
    check_witnesses: bool = True,
) -> Tuple[ChainState, BlockEffects]:
    """Validate ``block`` as the next block of ``state`` and return the new state.

    Checks section 8.2 rules 1, 2, 2a, 4 and 5, the body rules of section 8.5, the
    share rules of 8.6 except proof of work, every transaction (5.1, 5.2, 9),
    the reward and payout commitments (10), the filter commitment (11) and the
    supply invariant (10.2). Does not check rule 3 or rule 6 of 8.2.
    """
    try:
        block.encode()  # body rules of 8.5: share order and count, sizes, context-free tx rules
    except SpecError as exc:
        raise ValidationError(exc.code, exc.detail) from exc
    header = block.header
    if header.height != state.height + 1:
        raise ValidationError("header-bad-height", "height must be parent.height + 1")
    if bytes(header.prev) != state.tip.block_hash():
        raise ValidationError("header-bad-prev", "prev must be block_hash(parent)")

    fx = evaluate_block(state, header.miner, block.shares, block.txs, verify_auth, check_witnesses)
    if not header.timestamp > fx.mtp:
        raise ValidationError("header-timestamp-not-after-mtp", f"timestamp {header.timestamp}, mtp {fx.mtp}")
    if header.timestamp < state.tip.timestamp:
        raise ValidationError("header-timestamp-below-parent", f"timestamp {header.timestamp}, parent {state.tip.timestamp}")
    if header.difficulty != fx.difficulty:
        raise ValidationError("header-bad-difficulty", "difficulty must equal next_difficulty(history)")
    if bytes(header.mmr_root) != fx.mmr_root:
        raise ValidationError("header-bad-mmr-root", "mmr_root mismatch")
    if bytes(header.tx_root) != fx.tx_root:
        raise ValidationError("block-bad-tx-root", "tx_root mismatch")
    if bytes(header.witness_root) != fx.witness_root:
        raise ValidationError("block-bad-witness-root", "witness_root mismatch")
    if bytes(header.share_root) != fx.share_root:
        raise ValidationError("block-bad-share-root", "share_root mismatch")
    if bytes(header.payout_digest) != fx.payout_digest:
        raise ValidationError("block-bad-payout-digest", "payout_digest mismatch")
    if bytes(header.filter_hash) != fx.filter_hash:
        raise ValidationError("block-bad-filter-hash", "filter_hash mismatch")

    new_state = ChainState(
        params=state.params,
        initial_difficulty=state.initial_difficulty,
        headers=state.headers + (header,),
        utxo=fx.utxo,
        names=fx.names,
        rewards=fx.rewards,
        credited_shares=state.credited_shares | {s.block_hash() for s in block.shares},
    )
    new_state.check_supply()
    return new_state, fx
