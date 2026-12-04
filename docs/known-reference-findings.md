# Known findings in the reference

Things observed in Genoryn Krypton at the pinned baseline that QUBIQOIN must
decide about deliberately instead of inheriting by accident.

How to read this file:

- **Source** says how the observation was made. "Read" means the cited code
  was read at the pinned commit. "Upstream report" means it comes from one of
  upstream's own internal audit documents and has **not** been reproduced here.
- Nothing in this file is an independent audit of either project.
- Paths are relative to the upstream repository root.

## Economic findings disclosed by upstream

| ID | Finding | Upstream status | Source | QUBIQOIN decision |
|---|---|---|---|---|
| R-1 | Share withholding: shares are credited at inclusion time, which upstream reports gives a withholding miner roughly a 4-6% advantage. | Scheduled consensus change, not applied at the baseline | Upstream report `docs/audit/2026-11-05-security-audit.md` | **REPRODUCED, and larger than reported. OPEN: owner decision pending.** |
| R-2 | A block finder can inflate its own credit through excess share weight. | Scheduled consensus change, not applied at the baseline | Upstream report, same file | **PARTIALLY REPRODUCED. OPEN: owner decision pending.** |

Measured for QUBIQOIN's rules by simulation (`docs/research/reward-economics.md`,
20 runs of 20,000 blocks per case, 95% intervals; strategies are heuristic, so
these are lower bounds):

- R-1 as upstream words it (a miner includes its shares only in its own
  blocks) is small: 0.974 at 10% of hashrate, 1.018 at 33%. The same cause
  exploited properly is not small: a miner that waits to publish its shares
  until the public pool is full earns about **18% more than its hashrate
  share** (1.181 at 10%, 1.174 at 33%), paid for by the others. It needs only
  modified mining software.
- R-2 as upstream words it gives nothing (1.000). But a miner with roughly a
  quarter of the hashrate can fill its own block with 256 hoarded shares and
  take the whole pool: **1.207 at 33%**, 1.258 at 45%.
- With everyone honest, reward is proportional to hashrate from 0.1% to 50%
  of the network.
- If half of the hashrate times the pool, miners on the reference software
  lose about 15%; at 90%, about 30%.

A second pass with better-tuned strategies found more under the present rule:
**1.257 at 10% and 1.284 at 33%**. The 18% above was a lower bound.

The smallest candidate fix, shortening the share inclusion window
(`SHARE_WINDOW`), was then measured as an actual rule (section 9 of the
report), best attack found per window:

| Window (blocks) | Attacker at 10% | Attacker at 33% | Honest shares that expire (15 s delay) |
|---:|---:|---:|---:|
| 32 (present rule) | 1.257 | 1.284 | 0 |
| 16 | 1.162 | 1.169 | 0 |
| 8 | 1.087 | 1.080 | 0 |
| 6 | 1.061 | 1.055 | 0 |
| **4** | **1.031** | **1.028** | 0 |
| 3 | 1.014 | 1.035 | 0.04% |
| 2 | 1.011 | 1.093 | 4.0% |

Shorter is not simply better: at a window of 2 a large miner can make other
miners' shares expire by leaving them out, which is worse than what it fixes.
At 4, filling a block with hoarded shares no longer works, the residual
timing advantage is about 3%, and a miner on a 30-second-slow link loses
about 3% (on a 120-second-slow link, 59%).

**Decided 2026-12-04: `SHARE_WINDOW = 4`** (`docs/decisions/0002-share-window-is-4-blocks.md`).
R-1 is reduced to a measured residual of about 3%; the stuffing form of R-2
no longer works. Neither is claimed to be eliminated.

## Arithmetic that must be preserved exactly

| Item | Observation | Source | QUBIQOIN decision |
|---|---|---|---|
| `mul_div` | `mul_div(a: u64, b: u128, c: u128)` shifts `b` and `c` right together until both are below 2^63, then computes `a * b / c` in `u128`. It returns 0 when `c` is 0 before or after shifting. An arbitrary-precision `a*b/c` can give a different integer. | Read `crates/krypton-core/src/reward.rs:106-118` | Ported bit-for-bit, with differential vectors against the upstream function. Any correction needs a reviewed consensus decision. |
| Subsidy shift | `subsidy` returns 0 once the era reaches 64 instead of shifting by 64 or more. | Read `crates/krypton-core/src/emission.rs` | Kept. Boundary vectors at eras 28, 29, 63, 64 and beyond. |
| Residual | Integer truncation residue of share credits stays in the pool for later blocks. | Read `reward.rs:149-175` | Kept. Covered by the supply invariant. |

## Protocol observations

| Item | Observation | Source | QUBIQOIN decision |
|---|---|---|---|
| Handshake version unchecked | Both sides write `PROTOCOL_VERSION` into the handshake, and neither compares the peer's value. | Read `crates/krypton-p2p/src/session.rs:99-172` | Version is validated; unknown versions are refused. |
| Magic checked after reading key material | The responder reads the whole hello, including the ML-KEM-768 encapsulation key, before comparing the 4-byte network magic. | Read `session.rs:146-150` | Magic is read and checked first, before any larger read or cryptographic work. |
| No rekeying | Session keys are used with a 64-bit counter for the life of the connection. | Read `session.rs` | Rekey after a byte and time budget. |
| Transport is not authenticated | The handshake is ephemeral X25519 + ML-KEM-768. It gives confidentiality and integrity against a passive observer, not proof of who the peer is. | Read `session.rs` | Documented as opportunistic encryption. Consensus never depends on peer identity. |
| No reorg depth limit | Fork choice is strictly greater cumulative work; there is no maximum reorg depth. | Read `crates/krypton-store/src/lib.rs` (reorg path) | Kept as the rule. Side-branch storage is bounded instead. |
| Fixed 8-second redial, no backoff | The dial loop retries on a fixed interval and drops failed non-seed peers from the book. | Read `crates/krypton-p2p/src/lib.rs` | Replaced by scored peer book with randomized exponential backoff. |
| Peer persistence is a plain list | `peers.txt` holds addresses only: no last-seen, source or failure history. | Read `apps/kryptond/src/main.rs` | Replaced by an atomic peer book with provenance and history. |
| Hybrid signature shares one context | Both components of the hybrid signature sign the same message under the same context string. | Read `crates/krypton-crypto/src/sign.rs:83-108` | PQ-DUAL-v1 gives each component its own domain-separated context that binds the full key bundle. |
| Wallet local server has no Origin check | The loopback server checks `Host` and a secret session token, not `Origin`. | Read `apps/krypton-wallet/src/main.rs:655-693` | Origin is checked as well. |

## Light client

| Item | Observation | Source | QUBIQOIN decision |
|---|---|---|---|
| Every-header verification | Since upstream 1.0.53 the light client checks linkage, proof of work, required difficulty and time for every header after the checkpoint. Before that, a sampled proof could be satisfied by a fake chain (upstream finding L-1, critical, fixed). | Upstream report `docs/audit/2026-11-26-system-audit-1.0.53.md`; read `crates/krypton-light/src/lib.rs` | Kept. A regression test builds a fake chain and requires rejection. |
| Most-work memory | Verified work is persisted only after verification succeeds. | Read `crates/krypton-light` | Kept. |

## Recovery phrase

| Item | Observation | Source | QUBIQOIN decision |
|---|---|---|---|
| Format is not BIP-39 | 24 tokens of the form `word-NN`: a BIP-39 English word plus a two-digit suffix 00-63. 17 bits per token, 408 bits total: 384 bits of entropy and a 24-bit checksum. The suffixes are data. | Read `crates/krypton-wallet-core/src/keys.rs` | Kept with QUBIQOIN domains. Never described as BIP-39. A Genoryn phrase is not accepted by QUBIQOIN. |
| Legacy path | A 24-word phrase without suffixes is treated as legacy BIP-39. | Read `keys.rs` | Not carried over. |

## Market price

| Item | Observation | Source | QUBIQOIN decision |
|---|---|---|---|
| `gnr-price-2` is not a simple average | Weighted median with time decay, factor and MAD outlier rules, per-trade and six-hour bucket caps, adaptive windows (24h, 72h, 7d, 30d), hourly smoothing limited to 10% per hour, and a confidence/status calculation. | Read `crates/krypton-swap/src/price.rs` | Ported as a versioned derivative with golden vectors. |
| Inputs use board-recorded time | Trade times are the board's clock, not on-chain settlement time, and each board has its own history. | Read `price.rs`, `apps/kryptond/src/swapboard.rs` | Stated in the UI. On a transparent chain the QBQ leg is verified from chain data instead of trusted reports. |

## Atomic swaps

| Item | Observation | Source | QUBIQOIN decision |
|---|---|---|---|
| Offline completion depends on lock notes | Upstream lets a third party finish the coin side of a swap while both wallets are closed, because a lock note can be spent by anyone who knows its openings and its outputs are pinned by consensus. An ordinary signed HTLC does not have that property. | Read `crates/krypton-core/src/lock.rs`, `crates/krypton-wallet-core/src/swap.rs`, `crates/krypton-swap/src/watch.rs` | QUBIQOIN HTLCs need the claimant's or refunder's paired signatures. Offline completion uses pre-signed transactions with fixed outputs, held by a watcher that has no keys. This is a redesign and is tested as one. |

## Spec and code disagreements seen upstream

Recorded so the code, not the prose, is what gets ported.

| Topic | Spec says | Code does |
|---|---|---|
| Address checksum | version 1, 6-byte checksum | version 2, 16-byte checksum |
| Max connections per IP | 4 | 8 |
| Light-client checkpoint height | 14,800 | 31,000 |
| Seller's BTC claim margin | at least 6 blocks | 10 blocks |
| BTC lock length | "about 6 hours" | 18 blocks, about 3 hours |

## Reward timing wording

Payouts become **eligible** 360 blocks after an account's first credit and
are then paid oldest-first, at most 64 per block, and mature 100 blocks later.
That is not a promise of payment every six hours. QUBIQOIN's wallet and sites
show eligibility, queue position, maturity and spendable balance separately.
