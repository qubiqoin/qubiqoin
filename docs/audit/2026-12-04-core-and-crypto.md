# Security audit of the consensus core, 2026-12-04

Independent audit of `crates/qubiqoin-crypto`, `crates/qubiqoin-pow` and
`crates/qubiqoin-core` before the mainnet genesis is frozen. Findings carry
the prefix QBQ-C. Nothing in the source was changed; fixes are for the code
owners after triage.

| Id | Title | Severity |
|---|---|---|
| QBQ-C-1 | A copied `commit_hash` lets a third party register someone else's name with a target of its own | High |
| QBQ-C-2 | Backdated timestamps raise the difficulty beyond the hashrate, and the solve-time clamp keeps it there | Medium |
| QBQ-C-3 | The proof-of-work verifier builds one epoch cache per concurrent caller and keeps only three | Low |
| QBQ-C-4 | A name sale offer can be completed by anyone who sees it | Informational |
| QBQ-C-5 | ASCII look-alike names are distinct valid names | Informational |
| QBQ-C-6 | Below a block difficulty of 64 shares are free and one block can empty the reward pool | Informational |
| QBQ-C-7 | The KEM module leaves copies of secret key material on the stack | Informational |

No critical finding. One high, one medium, one low, four informational.

## 1. Scope and commit

Commit: `c73966163be120beb5bbce14702bb07dcfe53d54ff5ba43f4f4f66e866f38d3a`
(`git rev-parse HEAD`; the repository uses SHA-256 object names). The audit
began on the same tree under another hash, before the history was rewritten
for the author name; the code owners state that the sources of
`qubiqoin-core` and `qubiqoin-crypto` are unchanged since then and that in
`qubiqoin-pow` only `src/cuda.rs` changed, which this audit did not review.
Committed code only; the working tree of other crates was not looked at
beyond what section 3 says.

Platform: Windows 10 x86-64, Rust 1.98.0, release profile, Python 3.13.5.

## 2. Method

1. Read the specification (`docs/spec/consensus-v1.md`), decision 0002,
   `docs/known-reference-findings.md` and the reference implementation's
   `SPEC-QUESTIONS.md`.
2. Read the Rust sources named in section 3, line by line where section 3
   says so, against the specification and against `tools/refimpl/qbqref`.
3. For every suspicion, wrote a test. A test that demonstrates a defect
   passes when the defect is fixed, fails today and is marked
   `#[ignore = "QBQ-C-n: ..."]` (Python: skipped unless
   `QBQ_AUDIT_RUN_OPEN_FINDINGS` is set), so the suites stay green.
4. Built a differential harness: the Rust code and the Python reference
   implementation decide the same generated inputs and must agree
   (`audit_differential.rs`). It found no disagreement.
5. Modelled the difficulty algorithm with the consensus functions themselves
   (`next_difficulty`, `median_time_past`) and confirmed the result on real
   mined devnet blocks.

Two of my own tests were wrong at first and reported defects that do not
exist (a mutation that was the identity; a wrong expectation at
`2^248 * 256`). Both were corrected; neither is a finding. One of my tests
mined 110 backdated blocks and never finished, because the difficulty it
demonstrates grows without bound; it now stops at 14 blocks.

## 3. What was and was not reviewed

Reviewed line by line (the code outside `#[cfg(test)]`):

- `qubiqoin-core/src`: `consensus.rs`, `tx.rs`, `codec.rs`, `policy.rs`,
  `names.rs`, `sighash.rs`, `reward.rs`, `emission.rs`, `difficulty.rs`,
  `mmr.rs`, `filter.rs`, `types.rs`, `lib.rs`, the non-test parts of
  `params.rs` and `address.rs`. The unit tests inside these files were read
  for `consensus.rs`, `types.rs`, `policy.rs`, `names.rs`, `sighash.rs`,
  `reward.rs`, `emission.rs`, `difficulty.rs`, `mmr.rs` and `filter.rs`, and
  not for `params.rs` and `address.rs`.
- `qubiqoin-core/src/testutil.rs`: read in full, because every block-level
  test rests on it. It is not consensus code.
- `qubiqoin-crypto/src`: all seven files, tests included.
- `qubiqoin-pow/src`: `lib.rs`, `cpu.rs`, `blake.rs`.
- `tools/refimpl/qbqref`: `validate.py`, `chain.py`, `rewards.py`,
  `names.py`, `tx.py`, `policy.py`, `block.py`, `sighash.py`, `header.py`,
  `difficulty.py`, `filter.py`, `merkle.py`, `mmr.py`, `address.py`,
  `codec.py`, `keys.py`, `pow.py`, `hashes.py`, `params.py`,
  `namesyntax.py`, `errors.py`.

Read in part:

- `qubiqoin-core/tests`: `common/mod.rs` in full; of `chain.rs` the header,
  share and reward tests; of `chain_parts/names.rs` the fixture and the first
  test; of the others only the test names and module documentation
  (`decode_props.rs`, `ref_vectors.rs`, `supply.rs`, `chain_parts/network.rs`,
  `chain_parts/vectors.rs`).
- `tools/refimpl`: `tests/test_names.py` lines 140 to 255; `genesis.py`
  header only.
- Third-party `fips203` 0.4.3, `fips204` 0.4.6, `fips205` 0.4.1: only that
  the private key types derive `ZeroizeOnDrop` and how `verify` treats the
  context string.

NOT reviewed:

- `qubiqoin-pow/src/cuda.rs`, `src/opencl.rs`, `kernels/*`,
  `examples/bench.rs`, `tests/gpu_agreement.rs`, `tests/vectors.rs`. The GPU
  code paths were neither read nor run.
- `docs/research/reward-economics.md` (153 kB) was not read; I know it only
  through its summary in `known-reference-findings.md` and decision 0002.
  `docs/decisions/0001` was not read.
- `tools/refimpl/qbqref/synthetic.py`, `gen_vectors.py`, and the reference
  implementation's tests other than the part named above.
- Every other crate and application. In `qubiqoin-store`, `qubiqoin-light`
  and `apps/qubiqoind` I only searched for the call sites of the core's
  public functions.
- Not examined at all: timing and other side channels; the internals of the
  three FIPS crates; the design of KryptoHash (shortcuts, hardware
  advantage); the economics of the reward scheme; dependency advisories;
  32-bit and non-Windows builds; coverage-guided fuzzing.

## 4. Findings

### QBQ-C-1: a copied `commit_hash` lets a third party register someone else's name with a target of its own

**Severity: high.** Any observer can make a newly registered name resolve to
an address of its choice, for the price of the name fee; payments to the
name are then payments to the attacker. The registrant cannot prevent it.

**Affected.** The rule itself: specification section 9.3 ("The
pre-commitment does not bind `target`"). `crates/qubiqoin-core/src/names.rs`
line 44 (`commit_hash`) and lines 201 to 227 (the match in the REGISTER
arm). `tools/refimpl/qbqref/names.py` line 158 implements the same rule, and
its test `test_target_is_not_bound_by_the_commit` asserts the behaviour as
intended.

**Description.** A registration spends a NAME_COMMIT output whose
`commit_hash` equals `HP("Qubiqoin/qid/commit/v1", name, salt, owner)`. The
hash binds the name, the salt and the owner. It does not bind `target`, and
nothing ties a NAME_COMMIT output to whoever computed the hash: the 32 bytes
are public as soon as the registrant's commitment is broadcast, and anyone
can publish a NAME_COMMIT output of their own carrying the same bytes,
without knowing what they commit to. The specification considered replay
"for a different owner" and excluded it; it did not consider replay for a
different target.

The attack:

1. The victim broadcasts a NAME_COMMIT with `commit_hash = HP(.., name, salt, owner_V)`.
2. The attacker creates a NAME_COMMIT of its own with the same `commit_hash`
   (in the same block from the mempool, or later; it needs the minimum age
   by the time of step 4). Zero-value outputs are valid, so this costs a
   transaction fee.
3. The victim broadcasts the registration. It reveals `name`, `salt` and
   `owner_V`.
4. The attacker broadcasts a registration that spends its copy: the NAME
   output has `commitment = owner_V` (the hash demands it), the same salt
   and name, and `target = attacker`. It pays the name fee itself. If this
   transaction is mined first (a higher fee, or the attacker is the miner),
   it is valid.
5. The victim's registration is now invalid ("name is already registered").
   The victim owns the name, and `name.q` resolves to the attacker until the
   victim notices and sends an UPDATE. A wallet that reports "your
   registration failed" or "the name is yours" without comparing the target
   hides this from the user.

**How to reproduce.**

- `crates/qubiqoin-core/tests/audit_names.rs`,
  `qbq_c_1_a_third_party_cannot_choose_the_target_of_someone_elses_registration`
  (ignored). Real devnet blocks, real PQ-DUAL-v1 signatures, `check_block`.
  Today it prints
  `QBQ-C-1: block 44 registered "alice": owner is the victim: true, target is the attacker: true`
  and
  `QBQ-C-1: the victim's own registration is now: Err(Invalid("name is already registered"))`
  and fails with "a third party registered the victim's name with a target
  of its own choosing".
- `tools/refimpl/tests/test_audit_names.py`,
  `test_qbq_c_1_a_third_party_cannot_choose_the_target_of_someone_elses_registration`
  (skipped unless `QBQ_AUDIT_RUN_OPEN_FINDINGS=1`): fails with
  "ValidationError not raised". The defect is in the rule, not in one
  implementation.
- Control, enabled: `a_copied_commitment_cannot_change_the_owner` (the copy
  cannot make the attacker the owner; the victim's own registration is
  valid; once the name is registered the copy is useless).

**Impact.** Theft of payments made to a freshly registered name, for as long
as the owner does not correct the target; longer when the owner policy is
slow to use (cold multisignature, time lock). Every registration is exposed,
including re-registration after expiry. The attacker needs no hashrate and
no prior knowledge of the name. A miner can do it without a fee race.

**Recommended fix.** Bind everything the registrant chooses into the
pre-commitment: `commit_hash = HP(tag, name, salt, commitment, target)`.
Then a copy can only produce the registration the registrant wanted, paid
for by the copier. Optionally also bind the controlling commitment of the
NAME_COMMIT output itself, which proves that the registrant controls the
commitment being spent. This is a consensus change to section 9.3, the Rust
code, the reference implementation (including the test that asserts the
opposite) and the vectors; it is cheap before genesis. When `commit_hash`
gains an argument, the audit test needs the victim's target passed to it
(one line); its assertion stays the same.

### QBQ-C-2: backdated timestamps raise the difficulty beyond the hashrate, and the solve-time clamp keeps it there

**Severity: medium.** Liveness only, and it needs a miner with several times
the hashrate of everyone else; but it is cheapest at launch, the chain stays
slow for ten to a hundred times longer than the attack lasted, and it can
only be changed before genesis.

**Affected.** `crates/qubiqoin-core/src/difficulty.rs` lines 51 and 52 (the
strictly-increasing adjustment and `min(.., 6 * TARGET_SPACING)`) and lines
58 and 59 (the floor `n*n*T/20`); `crates/qubiqoin-core/src/consensus.rs`
line 147 (the only lower bound of a timestamp is the median of the last
eleven). Specification sections 8.2 rule 2 and 8.4. Inherited from upstream
unchanged.

**Description.** Three properties combine.

1. A block may carry any timestamp above the median of the last eleven. A
   miner that stamps every block with "median plus one" produces timestamps
   that advance by one second about every six blocks, however much real time
   passes. No rule calls a block too old.
2. LWMA makes timestamps strictly increasing, so each such block counts as
   solved in one second. The floor `n*n*T/20` then allows the next
   difficulty to be about ten times the average of the window. With a full
   window that is a rise of 9 to 10 percent per block; while the window is
   short it is far more: 11.66 times at block 7, then 2.5 down to 1.5 times
   per block, 4,567 times the initial difficulty at block 16 and 26,086
   times at block 20.
3. An honest block in between carries the true time, and the adjustment
   would hand all the missing time back to it. But a solve time is clamped
   at 360 seconds. Once honest blocks are more than 360 real seconds apart
   the difference is lost for good. That is the case as soon as the
   backdating miner finds more than about 84 percent of the blocks
   (`360 (1 - q) + q < 60`), five times the hashrate of the others. From
   there the difficulty rises without bound while that miner keeps mining.
   The same clamp limits the fall afterwards to a sixth of the window
   average per window.

Numbers from the model (`measure_difficulty_after_a_large_miner_joins_and_leaves`;
honest hashrate 1, a miner with `m` times that joins for some hours of real
time and leaves; honest miners keep finding one block in `m + 1` with true
timestamps; times are expectations, difficulty divided by hashrate):

| m | hours | timestamps | peak difficulty | first block after | next 90 blocks |
|---:|---:|---|---:|---:|---:|
| 5 | 6 | true | 6.0 x | 0.10 h | 3.4 h |
| 5 | 6 | backdated | 6.4 x | 0.10 h | 3.4 h |
| 10 | 2 | true | 10.7 x | 0.18 h | 4.6 h |
| 10 | 2 | backdated | 25.7 x | 0.38 h | 7.0 h |
| 10 | 6 | true | 11.0 x | 0.18 h | 4.8 h |
| 10 | 6 | backdated | 66.1 x | 0.97 h | 15.9 h |
| 10 | 12 | backdated | 124.3 x | 1.94 h | 30.9 h |
| 20 | 2 | backdated | 104.4 x | 1.58 h | 18.4 h |
| 20 | 6 | backdated | 313.7 x | 5.23 h | 56.1 h |
| 100 | 2 | true | 98.5 x | 1.64 h | 32.1 h |
| 100 | 2 | backdated | 1398.6 x | 23.31 h | 155.1 h |

Ninety blocks are an hour and a half of normal operation. The row
"100, true" shows the second half of the problem on its own: no timestamp
is false, a large miner simply leaves, and the chain needs 32 hours for
those ninety blocks.

At launch the first property bites hardest, because the first miner online
has all of the hashrate and the window is short. From the table of rises
above, bringing the difficulty to 1,648 times the initial value takes 14
blocks and 3,639 blocks' worth of work at the initial difficulty: about six
hours for a miner with ten times the hashrate the initial difficulty was
set for. Block 15 then has 2,785 times the initial difficulty whoever mines
it: 46 hours at the hashrate the initial difficulty was set for.

What does not help: requiring `timestamp > parent.timestamp`. "Parent plus
one" is as good as "median plus one" for this purpose.

The opposite direction holds: no choice of timestamps makes blocks come
faster than true timestamps do (`timestamps_cannot_talk_the_difficulty_down`,
53 strategies, fastest 59.97 s per block against 60.00 s).

**How to reproduce.**

- `crates/qubiqoin-core/tests/audit_structures.rs`,
  `qbq_c_2_backdated_timestamps_cannot_raise_the_difficulty_beyond_the_hashrate`
  (ignored). Today it prints
  `QBQ-C-2: ten times the hashrate for six hours: difficulty 11.0 x with true timestamps, 66.1 x with backdated ones; afterwards the first block takes 0.97 h and 90 blocks take 15.9 h`
  and fails with "backdated timestamps raised the difficulty to 66.1 times
  the honest level; the hashrate justifies 11.0". It passes when the
  difficulty under that attack stays within twice what true timestamps give.
- `backdated_blocks_from_genesis_are_valid_and_each_raises_the_difficulty`
  (enabled): 14 really mined devnet blocks with timestamp "median plus one",
  each accepted by `check_block` with the validator's clock eleven days
  ahead; their difficulties are 200 six times, then 2,333, 5,768, 13,079,
  27,629, 55,009, 104,150, 188,832, 329,704, the values the Python
  reference implementation gives.
- `measure_difficulty_after_a_large_miner_joins_and_leaves` (enabled):
  prints the table above.

**Impact.** A miner that can rent or owns several times the network's
hashrate for a few hours can make the chain unusably slow for days. On a
young network that multiple is small in absolute terms. Transactions do not
confirm, payouts do not mature, names cannot be registered in time. No coin
is created or lost. The same clamp makes an ordinary large drop of hashrate
(a big miner leaving after launch) or an initial difficulty set too high
last much longer than necessary.

**Limits of the evidence.** The model uses expected block times, not random
ones, and gives the backdating miner exactly `m` of every `m + 1` blocks.
Hashrate shares between one half and 84 percent, and variance, were not
modelled.

**Recommended fix.** A consensus decision before genesis, with the
simulator the project already has:

- Remove the upper clamp on the solve time, or raise it to hours. In a
  variant of the model that I ran during the audit with the clamp at 3,600
  seconds and with none (a throwaway script, not among the committed tests,
  so treat it as an indication), the same attack with ten times the hashrate
  stayed at 12 times the honest difficulty, and the ninety blocks after a
  hundredfold drop took 13 hours instead of 33.
- Reduce how fast the difficulty may rise, in particular while the window is
  short (the floor `n*n*T/20` with `n = 6` lets block 7 be 11.66 times
  block 6).
- Decide whether a stalled chain needs a rule of its own.

The ignored test states the property independently of which of these is
chosen.

### QBQ-C-3: the proof-of-work verifier builds one epoch cache per concurrent caller and keeps only three

**Severity: low.** Wasted processor time and memory, bounded, no effect on
validity.

**Affected.** `crates/qubiqoin-pow/src/lib.rs` lines 345 to 358
(`Verifier::cache`).

**Description.** `cache` looks for the epoch under the lock, releases the
lock, builds the cache, and inserts it. Callers that miss at the same time
each build their own copy and each return their own copy.
`check_block` verifies up to 256 share proofs of work in parallel
(`consensus.rs` line 909), so the first block after a start, and a block
whose shares belong to another epoch than its header, make every worker
thread build the same 16 MiB cache. Separately, three caches are kept, first
in first out, and a cache is built for whatever height the caller passes
before the proof of work is known to be valid: heights that rotate through
four epochs miss every time.

Measured on the audit machine with the STANDARD parameters
(`measure_the_cost_of_rotating_through_four_epochs`): 188 to 203 ms per
header when its epoch is not cached, 0.97 ms when it is (the module
documentation says "well under a millisecond"), a factor of about 200.

**How to reproduce.** `crates/qubiqoin-pow/tests/audit_verifier.rs`,
`qbq_c_3_concurrent_first_use_of_an_epoch_builds_one_cache` (ignored): eight
threads ask for one epoch at once; today "8 separate caches were built for
one epoch by 8 concurrent callers".

**Impact.** On a 24-thread machine about 380 MiB and 24 times 0.2 s of
processor time for one block, once per epoch change or restart. For the
rotation: `check_header` only verifies a header whose parent is known, so a
sender must extend known blocks of four different epochs with headers that
fail; each costs the receiver 0.2 s. Whether a peer can do that repeatedly
depends on the peer scoring outside the audited crates.

**Recommended fix.** Build under a per-epoch once-cell so that concurrent
first users share one cache, and evict by last use. Let callers refuse
heights far from their tip before asking for a proof-of-work check.

### QBQ-C-4: a name sale offer can be completed by anyone who sees it

**Severity: informational.** The behaviour follows from specification
sections 6.3 and 9.5; the consequence is not stated there.

**Affected.** Specification section 9.5; `sighash.rs` lines 193 to 216.

**Description.** The seller's `SINGLE | ANYONECANPAY` signature covers her
input and the output that pays her, nothing else. The buyer's completed
transaction carries that signature in the open. Anyone who sees it in the
mempool, a miner included, can take the seller's input, output and witness,
add funds and a NAME output of their own, and get the name instead. The
seller is paid in full either way and the first buyer loses nothing but the
name. There is no way to sell to one chosen buyer with this construction.

**How to reproduce.** `audit_names.rs`,
`a_sale_offer_is_open_to_whoever_completes_it_and_always_pays_the_seller`
(enabled): the same seller witness completes a sale to bob and, on another
copy of the chain, to carol; after carol's, bob's transaction is rejected
with `MissingInput` and his funds are untouched; paying the seller one qubit
less voids her signature.

**Recommendation.** Say so in section 9.5 and in the wallet. If sales to a
chosen buyer are wanted, the seller signs with ALL after the buyer has
supplied his input and outputs (two rounds), which needs no consensus
change.

### QBQ-C-5: ASCII look-alike names are distinct valid names

**Severity: informational.**

**Affected.** `names.rs` lines 24 to 38; specification section 9.1.

**Description.** Names are restricted to `a-z`, `0-9` and `-`, so no
Unicode confusable, no upper case, no punycode (`--` is excluded) and no
invisible character is a name: that part holds. ASCII has look-alikes of its
own, and `paypal` / `paypa1`, `google` / `g00gle`, `microsoft` /
`rnicrosoft` are pairs of distinct valid names.

**How to reproduce.** `audit_structures.rs`,
`unicode_confusables_are_not_names_but_ascii_lookalikes_are` (enabled).

**Recommendation.** A display matter: wallets should show a name next to
its target and warn on first payment. Not a consensus change.

### QBQ-C-6: below a block difficulty of 64 shares are free and one block can empty the reward pool

**Severity: informational.** Mainnet's placeholder initial difficulty is
6,000,000,000; devnet's is 200.

**Affected.** `reward.rs` lines 102 to 104 (`share_difficulty`);
specification section 8.6.

**Description.** A share must meet `max(1, d / 32)`. For `d < 64` that is 1,
which every header meets. Shares then cost one hash each, and a block with
256 of them is credited the whole pool (the credits are scaled down to the
pool, section 10 step 3).

**How to reproduce.** `audit_structures.rs`,
`below_difficulty_64_shares_are_free_and_one_block_takes_the_pool`
(enabled), on devnet parameters with an initial difficulty of 40: 256 shares
found with fewer than 512 hashes; pool 1,488,311,739 plus the subsidy,
1,988,311,597 credited to one miner, 142 left.

**Recommendation.** State in section 2 that the initial difficulty of a
network with real value must be far above 64, or define the share target so
that it stays below the block target.

### QBQ-C-7: the KEM module leaves copies of secret key material on the stack

**Severity: informational.** Not consensus; the module is kept for sealed
mailboxes and is not used by payments. Established by reading, not by a
test: residue on the stack cannot be observed portably.

**Affected.** `crates/qubiqoin-crypto/src/kem.rs` lines 73 and 74 (`d` and
`z`, the two halves of the ML-KEM-1024 key generation seed, are copied into
local arrays that are never wiped) and line 107 (`*self.mlkem` copies the
3,168-byte decapsulation key by value into `try_from_bytes`).

**Recommendation.** Hold the copies in `Zeroizing` and pass references where
the API allows.

## 5. Properties checked and found to hold

Evidence is a test of this audit unless it says "existing". All tests named
here are enabled and pass.

Signatures and authorization

- No bit of the ML-DSA-87 signature and no byte of the SLH-DSA signature can
  be changed without invalidating the authorization: 37,016 single-bit flips
  and 30,560 flips respectively, none valid
  (`audit_pqdual.rs`: `every_single_bit_of_the_ml_dsa_signature_matters`,
  `every_byte_of_the_slh_dsa_signature_matters`). A third party therefore
  cannot produce a second witness for a transaction by altering signature
  bytes; every other witness field is bound by the commitment, the key id or
  the signed message (reading of `check_witness`, `sighash.rs`).
- 3,600 garbage bundles, signatures and forged halves: `false`, no panic
  (`garbage_never_verifies_and_never_panics`).
- Both signatures are required, contexts are not interchangeable, a node
  identity signature cannot authorize: existing tests in `pqdual.rs`, read.
- Cross-network replay, signatures for another transaction, branch, key
  index or participant, fewer or more than `k` authorizations, duplicate or
  unordered key indexes: existing tests `d_*` in `tests/chain.rs`, names
  read and suite run.
- The signed message `M` is the same in Rust and in the Python reference for
  every input under each of the six flags of 651 generated transactions
  (`transaction_validation_agrees_with_the_python_reference`). What each flag
  covers: existing unit test `coverage_of_each_flag`, read.
- Secret types print only a key id (`secret_types_print_no_secret`); the
  private key types of `fips204` and `fips205` are wiped on drop (read in the
  crates' `types.rs`); ML-DSA signs hedged with the operating system's random
  generator, SLH-DSA deterministically (read; existing test
  `ml_dsa_signing_is_hedged`).

Consensus splits

- Decoders: 47,145 mutated encodings of the published vectors
  (transactions, outputs, policies, headers, blocks, filters, addresses):
  the same verdict and the same identifiers in Rust and Python, 6,910
  accepted by both, and every accepted object re-encodes to its input
  (`decoders_agree_with_the_python_reference_on_mutated_encodings`).
- Transaction validation without signatures: 4,000 generated states and
  transactions, 651 accepted, 38 distinct outcomes covering policies,
  branches, hash locks, the three time locks at their boundaries, reward
  maturity, fees, and every name operation and its failure modes: the same
  verdict, fee, ids, created outputs and name record
  (`transaction_validation_agrees_with_the_python_reference`).
- Shares, rewards, payouts, difficulty and the header MMR: 90 devnet blocks
  mined here from the genesis block with irregular timestamps (82 distinct
  difficulties, 244 shares credited inside the four-block window, 87
  payouts) and 47 blocks built to be invalid in nine ways (share outside the
  window, already credited, main-chain block as share, wrong difficulty,
  wrong parent, timestamp at the median, wrong payout digest, wrong filter
  hash): identical verdicts and identical pool, accounts, unspent outputs,
  next difficulty and MMR root after every block, and the supply invariant
  holds in both
  (`share_and_reward_rules_agree_with_the_python_reference_on_a_mined_chain`).
- No floating point in consensus code; hash maps are used for lookup only
  and every consensus output is built from ordered logs or ordered maps
  (reading of `TxOverlay`, `assemble_body`, `reward::apply`).
- No `unwrap`, `expect`, indexing or unchecked arithmetic reachable from a
  block or a transaction in the non-test code of `qubiqoin-core` (reading,
  and a search of every such expression); no panic in any of the generated
  cases above. The two `expect` calls in `mmr.rs` concern the local store.

Value and supply

- Reward application conserves value at every size: 4,000 random states
  with up to 257 shares and difficulties up to `2^128 - 1`; pool, accounts
  and payouts always total the inflow; at most 64 payouts, oldest first;
  no zero account (`reward_application_conserves_value_at_every_size`).
- The supply invariant and exact undo over more than 300 blocks with names:
  existing `tests/supply.rs`, documentation read and suite run.

Proof of work and difficulty

- `hash * d < 2^256` is exact at the boundary for difficulties up to
  `2^128 - 1`; the epoch changes exactly at multiples of 16,384 and binds the
  hash (`audit_verifier.rs`).
- No timestamp strategy speeds blocks up (see QBQ-C-2); one step of the
  difficulty is at most 12 times the largest and at least a seventh of the
  smallest difficulty in the window over 20,000 random histories
  (`one_step_of_the_difficulty_is_bounded`).

Merkle structures

- The transaction and witness roots commit to the shape of the tree: over 0
  to 17 leaves, no list with a pair collapsed into its inner node, with whole
  levels collapsed, or with the last leaf repeated has the root of another
  list (`the_merkle_root_commits_to_the_shape_of_the_tree`).
- More than 1,500 mutated header MMR proofs, inner nodes offered as leaves,
  and leaves with altered work: all rejected, no panic
  (`mutated_mmr_proofs_are_rejected`).

Names

- A copied commitment cannot change the owner; a sale always pays the seller
  exactly the signed output (`audit_names.rs`).
- Unicode confusables, upper case, punycode and invisible characters are not
  names (`unicode_confusables_are_not_names_but_ascii_lookalikes_are`).

## 6. Unproven, needs a second look

- Inclusion proofs. Leaves of the transaction root are raw transaction ids,
  not leaf-tagged; the tree is unambiguous only because the root commits to
  the leaf count. A verifier that takes a transaction id without the
  transaction and does not derive the proof's shape from the committed count
  could be shown an inner node. `crates/qubiqoin-light` holds that verifier
  and was not reviewed.
- What the core takes on trust from its caller: that `history` holds the
  last 91 blocks, that `share_seen` covers the whole main chain and is
  undone exactly on a reorganization, that reward accounts are restored on
  undo. `qubiqoin-store` was not reviewed.
- Transactions outside blocks. A transaction with 27 valid authorizations
  and one invalid one costs a node about 80 ms of verification per megabyte
  and is never mined, so it costs its sender nothing. Whether that can be
  repeated is relay policy, outside the audited crates.
- Incentives. A share mined on a parent up to three blocks old is credited
  at full weight, so a miner that does not follow the tip loses only the
  block's own credit (about one part in 33). I could not evaluate this and
  did not read the reward research.
- QBQ-C-2 with random block times and with hashrate shares between one half
  and 84 percent.
- The FIPS 203, 204 and 205 crates: correctness beyond the project's
  vectors, constant-time behaviour, and deterministic SLH-DSA signing under
  fault injection on signing devices.
- Everything ran on one Windows machine. The differential tests need a
  Python interpreter and report `SKIPPED` without one.

## 7. Tests added

All new files; no existing file was edited. They pass `cargo fmt --check`
and `cargo clippy --release -p qubiqoin-core -p qubiqoin-crypto -p qubiqoin-pow --all-targets -- -D warnings`.

| File | Tests | Ignored |
|---|---:|---|
| `crates/qubiqoin-core/tests/audit_names.rs` | 3 | QBQ-C-1 |
| `crates/qubiqoin-core/tests/audit_structures.rs` | 10 | QBQ-C-2 |
| `crates/qubiqoin-core/tests/audit_differential.rs` | 3 | none |
| `crates/qubiqoin-crypto/tests/audit_pqdual.rs` | 4 | none |
| `crates/qubiqoin-pow/tests/audit_verifier.rs` | 4 | QBQ-C-3 |
| `tools/refimpl/tests/test_audit_names.py` | 4 | QBQ-C-1 (skipped) |

Run (release mode is required):

    cargo test --release -p qubiqoin-core -p qubiqoin-crypto -p qubiqoin-pow --target-dir .local\audit-target-core -j 6
    python -m unittest discover -s tools/refimpl/tests -t tools/refimpl

Result lines at the audited commit:

    qubiqoin-core unit tests       test result: ok. 83 passed; 0 failed; 0 ignored
    tests\audit_differential.rs    test result: ok. 3 passed; 0 failed; 0 ignored
    tests\audit_names.rs           test result: ok. 2 passed; 0 failed; 1 ignored
    tests\audit_structures.rs      test result: ok. 9 passed; 0 failed; 1 ignored
    tests\chain.rs                 test result: ok. 57 passed; 0 failed; 0 ignored
    tests\decode_props.rs          test result: ok. 16 passed; 0 failed; 0 ignored
    tests\ref_vectors.rs           test result: ok. 17 passed; 0 failed; 0 ignored
    tests\supply.rs                test result: ok. 2 passed; 0 failed; 0 ignored
    qubiqoin-crypto unit tests     test result: ok. 38 passed; 0 failed; 0 ignored
    tests\audit_pqdual.rs          test result: ok. 4 passed; 0 failed; 0 ignored
    qubiqoin-pow unit tests        test result: ok. 6 passed; 0 failed; 0 ignored
    tests\audit_verifier.rs        test result: ok. 3 passed; 0 failed; 1 ignored
    tests\gpu_agreement.rs         test result: ok. 0 passed; 0 failed; 0 ignored
    tests\vectors.rs               test result: ok. 2 passed; 0 failed; 0 ignored
    python (refimpl)               Ran 418 tests ... OK (skipped=1)

The differential tests did consult the reference implementation in that run
(`decoders: compared 47145 answers with the Python reference (6910 accepted
by it, 0 exceptions in it)`, `transaction validation: compared 4000 answers
... (651 accepted by it, ...)`, `chain: compared 138 answers ... (91
accepted by it, ...)`). The whole run took six minutes, two of them in the
existing `tests\supply.rs`.

The three ignored tests, run with `-- --ignored`, fail today as section 4
quotes. With `QBQ_AUDIT_RUN_OPEN_FINDINGS=1` the Python suite reports
`FAILED (failures=1)`.

`audit_differential.rs` writes two temporary files to the system's temporary
directory, runs `python` on them and removes them. Set `QBQ_AUDIT_PYTHON` to
choose the interpreter and `QBQ_AUDIT_REQUIRE_PYTHON=1` to make a missing
interpreter a failure instead of a skip.

## 8. Resolution

Added by the code owner of the consensus core on 2026-12-04, after triage.
Sections 1 to 7 are the auditor's and are unchanged; where they say "today"
they describe the tree that was audited. The changes below are in the
working tree and are not committed yet.

| Id | Status | What changed | Files | Tests |
|---|---|---|---|---|
| QBQ-C-1 | fixed | The pre-commitment binds the whole registration: `commit_hash = HP("Qubiqoin/qid/commit/v1", name, salt, owner, target, committer)`, where `committer` is the commitment of the NAME_COMMIT output itself. A copy of the hash matches a registration only under the registrant's own commitment, and whoever spends it can only produce the committed owner and target. Tag and genesis unchanged. Decision 0003. | `docs/spec/consensus-v1.md` 9.3; `docs/decisions/0003-...md`; `crates/qubiqoin-core/src/names.rs`; `crates/qubiqoin-crypto/src/domains.rs` (comment); `tools/refimpl/qbqref/names.py`; `tools/refimpl/gen_vectors.py`; `docs/spec/vectors/ref-{names,hashes,tx,filter,merkle}.json` | Enabled: `audit_names.rs` `qbq_c_1_...`, `test_audit_names.py` `test_qbq_c_1_...`. New: `names.rs` `the_pre_commitment_binds_target_and_committer`, `commit_hash_and_fees`; `chain_parts/names.rs` `f_register_with_a_commit_made_for_another_owner` (another target with a valid signature); `test_names.py` (`test_target_is_not_bound_by_the_commit` replaced by ten tests of the new rule, three more of the hash); the name scenario of `ref-names.json` (five new steps), read by `ref_vectors.rs`; `audit_differential.rs` generates commitments with a wrong target and a wrong committer |
| QBQ-C-2 | fixed (2026-12-05, decision 0004) | Section 8.4 is a relative exponential moving average (`next = ceil(D * 3600 / (3540 + s))`, `N = 60`, floor `MIN_INITIAL_DIFFICULTY` except on devnet) and section 8.2 gains rule 2a (`timestamp >= parent.timestamp`); the block template stamps `max(clock, mtp + 1, parent.timestamp)`. The genesis commitment names the new rule, so the devnet genesis changed (now `3f34fdb3...`). | `docs/spec/consensus-v1.md` 8.2, 8.4; `crates/qubiqoin-core/src/difficulty.rs`, `consensus.rs`, `params.rs`; `tools/refimpl/qbqref/difficulty.py`, `header.py`, `genesis.py`; `docs/spec/vectors` | `qbq_c_2_...` enabled and passes; `difficulty.rs` unit tests; `test_difficulty.py`; `ref-difficulty.json` read by `ref_vectors.rs` |
| QBQ-C-3 | fixed in the verifier; one part open with the owners of the node and the store | One cache build per epoch, shared by concurrent callers (`OnceLock` per epoch); eviction by last use, an epoch under construction last; at most three epochs held. New `Verifier::has_cache`. What callers should do about heights far from their tip is below. | `crates/qubiqoin-pow/src/lib.rs` | Enabled: `audit_verifier.rs` `qbq_c_3_...`. New in `lib.rs`: `verifier_builds_one_cache_per_epoch_for_concurrent_callers`, `verifier_evicts_the_epoch_used_least_recently`, `an_epoch_under_construction_is_evicted_last`, `an_evicted_cache_stays_valid_for_whoever_holds_it`. The auditor's measurement `measure_the_cost_of_rotating_through_four_epochs` passes unchanged |
| QBQ-C-4 | accepted; specification text | Section 9.5 states that an open offer can be completed by anyone who sees it, what a wallet must tell seller and buyer, and the two-round sale to a chosen buyer. Wallet work is open with the wallets' owners. | `docs/spec/consensus-v1.md` 9.5 | the auditor's `a_sale_offer_is_open_to_whoever_completes_it_and_always_pays_the_seller` |
| QBQ-C-5 | accepted; specification text | Section 9.1 states that ASCII look-alikes are distinct names and what a wallet must show. Wallet work is open with the wallets' owners. | `docs/spec/consensus-v1.md` 9.1 | the auditor's `unicode_confusables_are_not_names_but_ascii_lookalikes_are` |
| QBQ-C-6 | fixed by a parameter rule; the share rule is unchanged | Section 2: the initial difficulty of every network except devnet is at least 1,000,000. `ChainParams::validate` refuses parameters below it and `check_header` calls it; the Python reference refuses them in `genesis_state` and `evaluate_block`. Devnet (200) is exempt. | `docs/spec/consensus-v1.md` 2; `crates/qubiqoin-core/src/params.rs`, `consensus.rs`; `tools/refimpl/qbqref/params.py`, `chain.py` | New: `params.rs` `initial_difficulty_has_a_minimum_except_on_devnet`; `tests/params_minimum.rs` (a mined block on test-network parameters with an initial difficulty of 40 is refused by `check_header` and `check_block`, the same on devnet is accepted); `test_params_minimum.py`. The auditor's `below_difficulty_64_shares_are_free_and_one_block_takes_the_pool` is unchanged and passes: it runs on devnet parameters, where the behaviour remains |
| QBQ-C-7 | fixed as far as the language allows | `SecretKey` holds both halves on the heap in the libraries' self-wiping types and uses them in place; no key is serialized and parsed per decapsulation; the seed parts and the decapsulation key on the stack frame of `from_seed` are wiped; shared secrets are read by reference. The module documentation states what cannot be guaranteed. | `crates/qubiqoin-crypto/src/kem.rs` | New: `key_generation_and_encapsulation_known_answers` (values recorded with the code before the change), `a_wiped_key_no_longer_decapsulates` |

No finding QBQ-C-8. Item 1 of section 6 (inclusion proofs over leaves without
a leaf tag) was checked for every structure a header commits to; the result
is below.

### QBQ-C-1: why `committer` as well as `target`

The auditor recommended binding `target` and named the commitment of the
NAME_COMMIT output as an option. With owner and target bound, a copier can
still have the registrant's exact registration mined at its own expense.
Nobody loses money by that, but the registrant's own transaction becomes
invalid with everything else in it, a registration that was revealed and
given up can be forced through, and the revealed parts can be used again
after the name lapsed or on another network. Binding `committer` removes
these cases for the cost of one more part in the hash; a wallet remembers
nothing more, because the value is in the output it spends. The analysis
(copies, front-running, fees and timing, reorganizations, re-registration
after expiry, other networks) is in specification section 9.3 and in
decision 0003.

The tag stays `Qubiqoin/qid/commit/v1` and this change left the devnet
genesis hash as it was
(`fabd4908f16cc2b3d5c8003eab493f0db74f630f09eadb3539448a9a01609a37`
before and after): no network has launched, no committed parameter changed,
and a hash over five parts never equals a hash over three. (The difficulty
rule of decision 0004 is committed by the genesis and changed it later; the
devnet genesis is now
`3f34fdb367b81939eaf93d81cfa5ca9c186974ba1f605e09bc24863f85f4d29d`.)

The audit test needed its one line changed as the auditor wrote
(`registration_commit_hash(NAME, &SALT, &a, &a, &a)`: the victim's owner,
target and committing commitment); its assertion is the same.

`qubiqoin_core::names::commit_hash` with three arguments existed for a
while, as `registration_commit_hash(name, salt, c, c, c)`, only so that three
callers in crates the core's owner may not edit kept compiling. They build
fixtures whose owner, target and committer differ, so their name tests
failed until one line each was changed:

- `crates/qubiqoin-store/src/tests/support.rs` line 248:
  `commit_hash: registration_commit_hash(NAME, salt, who, who, &m)`
- `apps/qubiqoind/tests/node/common.rs` line 372:
  `commit_hash: registration_commit_hash(NAME, &NAME_SALT, &me, &w(1).commitment(), &me)`
- `apps/qubiqoind/tests/node/common.rs` line 426:
  `commit_hash: registration_commit_hash(NAME, &NAME_SALT2, &w(1).commitment(), &w(2).commitment(), &me)`
- `fuzz/harness/src/targets/core_misc.rs` line 215 (compiles either way):
  `registration_commit_hash(data, &[3; 32], &[4; 32], &[5; 32], &[6; 32])`

All four were changed, and on 2026-12-05 the three-argument function was
deleted; nothing calls it.

Callers in the wallet stack. The wallet library, the wallet daemon and the
command-line wallet commit for a target and register with it:
`Wallet::plan_name_commit_for(name, target, fee_rate)` stores the target in
the record of the pending commitment, `plan_name_register` uses it and
refuses another one, `name_register` of the daemon and `name commit
--target` of the command-line wallet pass the target to the commitment. On
a real devnet (one node, the real miner, the command-line wallet; loopback
ports 42800 and 42801): a name committed without a target and one committed
with `--target` were registered and resolve to the committed targets; a
registration with another target was refused by the wallet before signing;
16 of 16 checks passed.

### QBQ-C-3: heights far from the tip

The verifier builds the cache of whatever epoch it is asked about, 0.2 s
with the STANDARD parameters, before it can know whether the proof of work
is valid. Evicting by last use keeps the epochs in use, but a sender that
rotates through more epochs than are held still makes the receiver build.
That is not for the verifier to decide; it does not know the chain. It
belongs where a header from a peer is accepted for validation:

- **`apps/qubiqoind` (header and block acceptance from peers) and
  `crates/qubiqoin-store` (the function that validates a header against a
  known parent).** Before calling `check_header`: if the header's epoch is
  not the epoch of the node's tip, the one before or the one after, and
  `Verifier::has_cache(epoch)` is false, treat it as work for a peer that
  has to earn it: accept such headers only inside a header-first
  synchronization the node itself asked for (it requested this range from
  this peer), never unsolicited; and count a header that then fails
  `check_header` for any reason as misbehaviour of that peer, with a score
  that disconnects after very few. `check_header` already makes every check
  that needs no proof of work first (version, parent, median time,
  difficulty, MMR root), so a header reaches the proof of work only if it
  names a known parent and carries exactly the expected difficulty and MMR
  root.
- **`crates/qubiqoin-light`**: the same rule for headers served to a light
  client, which already requires the checkpoint and a minimum difficulty.
- The store and the node should also call `ChainParams::validate` at start,
  next to `is_launched` (QBQ-C-6), to report the reason before any block is
  looked at.

### QBQ-C-6: why a parameter rule and not another share target

The alternative was to make a share always harder than "any header", for
example `max(2, d / 32)`. It was not chosen:

- It moves the floor and leaves the cause. The share rule works in whole
  difficulties; at a difficulty of a few hundred the ratio between a block
  and a share is `d / floor(d / 32)`, anywhere between 32 and 48, and at
  `d = 1` a share with target 2 would be harder than the block. The rule is
  sound when `d` is large, and that is a property of the parameters.
- It would be a second deliberate change to the reward rules inherited from
  upstream, after the measurements of decision 0002 were made with the rule
  as it is, and the miner, the simulator and the website's specification
  reader all state `max(1, d / 32)`.
- Whoever can bring a network with value below a difficulty of 64 mines
  every block and receives every reward anyway.

What the parameter rule does not cover: the difficulty rule of section 8.4
has a floor of 1, so a chain could fall below 64 after its start. Raising
that floor to the same bound on networks other than devnet belongs to the
revision of section 8.4 (QBQ-C-2, with its owner). The auditor's test
expectations did not change because the share rule did not.

### QBQ-C-7: what cannot be guaranteed

In safe Rust, and largely in any language compiled by an optimizer: the
libraries take seeds and keys by value and return keys and secrets by value;
passing or returning an array is a copy whose source the caller cannot reach
afterwards; a moved-from value is not dropped and so not wiped; the
compiler's own temporaries, registers and spills are out of reach; so is
the working memory of the libraries, and what the operating system writes
to swap or to a crash dump. The module guarantees that no copy of key
material outlives the call that made it in a place the module controls. It
does not guarantee that the stack holds no residue.

### Inclusion proofs and domain separation (section 6, first item)

Checked for `tx_root`, `witness_root`, `share_root`, `payout_digest` and the
header MMR: whether an inner node can be presented as a leaf or the reverse,
and whether two lists, in particular a list and the same list with its last
element repeated, can have one root. All five are safe; nothing was changed
in consensus. The argument is now in specification section 8.5 ("Why these
commitments are unambiguous"):

- In the two trees a leaf (`txid`, `wtxid`), an inner node, the root and the
  empty root are hashes under four different tags, so a transaction of 64
  bytes is not an inner node over its halves and an inner node is not the
  id of a transaction. The leaves are not hashed again under a leaf tag;
  that is safe because the root commits to the leaf count, the count fixes
  the shape of the tree, and an unpaired node is promoted and never
  duplicated.
- A verifier of an inclusion proof must take the shape of the path from the
  committed count and must compute the leaf from the transaction. The
  verifier in `crates/qubiqoin-light` does both (`merkle.rs` `root_for`,
  `verify.rs` `verify_tx_inclusion`, read for this check). The test below
  shows that a verifier which did not would accept an inner node, which is
  why the specification now says MUST.
- `share_root` and `payout_digest` are hashes of a count and fixed-size
  elements, not trees.
- The MMR has a tag for each of leaf, node, bagging step and root, binds the
  work in every node and the leaf count in the root.

Tests: `crates/qubiqoin-core/tests/merkle_domains.rs` (seven tests: tags;
the 64-byte transaction; every frontier of every tree of 1 to 20 leaves,
more than 5,000 lists, no two with one root; inner nodes against a verifier
that takes the shape from the count and against one that does not; the
repeated last element in all five structures; the two flat digests by hand;
the MMR) and `tools/refimpl/tests/test_merkle_domains.py` (the same in the
reference implementation, seven tests).

### Verification of the resolution

Windows 10 x86-64, Rust 1.98.0, release profile, Python 3.13, working tree
of 2026-12-04 (not committed):

    cargo test --release -p qubiqoin-core -p qubiqoin-crypto -p qubiqoin-pow -p qubiqoin-wallet-core -p qubiqoin-light

    qubiqoin-core unit tests       test result: ok. 85 passed; 0 failed; 0 ignored
    tests\audit_differential.rs    test result: ok. 3 passed; 0 failed; 0 ignored
    tests\audit_names.rs           test result: ok. 3 passed; 0 failed; 0 ignored
    tests\audit_structures.rs      test result: ok. 9 passed; 0 failed; 1 ignored   (QBQ-C-2)
    tests\chain.rs                 test result: ok. 57 passed; 0 failed; 0 ignored
    tests\decode_props.rs          test result: ok. 16 passed; 0 failed; 0 ignored
    tests\merkle_domains.rs        test result: ok. 7 passed; 0 failed; 0 ignored
    tests\params_minimum.rs        test result: ok. 2 passed; 0 failed; 0 ignored
    tests\ref_vectors.rs           test result: ok. 17 passed; 0 failed; 0 ignored
    tests\supply.rs                test result: ok. 2 passed; 0 failed; 0 ignored
    qubiqoin-crypto unit tests     test result: ok. 40 passed; 0 failed; 0 ignored
    tests\audit_pqdual.rs          test result: ok. 4 passed; 0 failed; 0 ignored
    qubiqoin-pow unit tests        test result: ok. 10 passed; 0 failed; 0 ignored
    tests\audit_verifier.rs        test result: ok. 4 passed; 0 failed; 0 ignored
    tests\vectors.rs               test result: ok. 2 passed; 0 failed; 0 ignored
    qubiqoin-light unit tests      test result: ok. 17 passed; 0 failed; 0 ignored
    tests\light.rs                 test result: ok. 29 passed; 0 failed; 0 ignored
    qubiqoin-wallet-core unit      test result: ok. 58 passed; 0 failed; 0 ignored
    tests\wallet.rs                test result: ok. 17 passed; 0 failed; 0 ignored
    python (refimpl)               Ran 441 tests ... OK
    python gen_vectors.py --check  ok for all sixteen files

(`fuzz_regress_amount.rs` in `qubiqoin-core`, and the audit and regression
test files of `qubiqoin-light` and `qubiqoin-wallet-core`, belong to other
work and passed with their own ignored tests.) The differential tests
consulted the reference implementation with `QBQ_AUDIT_REQUIRE_PYTHON=1`:
47,145 decoder answers, 4,000 transaction validations (643 accepted by
both), 138 chain answers, no disagreement.

### What the owners of the wallets have to implement

From QBQ-C-1 (specification 9.3):

1. Fix owner and target before committing; store the target with the salt
   in the record of the pending commitment; use a fresh random salt per
   commitment.
2. Register with exactly the committed owner and target. Refuse a request
   to register with another target before anything is signed, with a
   message that says why and that the target can be changed afterwards with
   an update.
3. Recompute the hash of a stored pending commitment before registering and
   refuse with "made under an earlier rule, commit again" if it does not
   match (commitments made by software from before this change).
4. Do not hand a registration to anyone before it can be in the next block.
5. Treat NAME_COMMIT outputs the wallet did not make as coins.
6. Wherever a target can be given for a registration (RPC, command line,
   user interface), take it at the commitment, and say in help texts and
   screens that it is fixed from then on.

From QBQ-C-4 (specification 9.5):

7. Before a seller signs an open offer: say that anyone can complete it, at
   exactly this price to exactly this address, that it cannot be addressed
   to one buyer, and that every copy stays usable until the record is spent.
8. Before a buyer signs a completion: say that the purchase is final only
   when confirmed, that until then someone else can complete the same offer
   and get the name, that the buyer then pays nothing and gets nothing, and
   that nothing should be paid or promised outside the transaction before
   the confirmation.
9. Offer the two-round sale to a chosen buyer (the wallet library's bid:
   the buyer builds and signs with ALL, the seller checks and signs with
   ALL) as the way to sell to one person, and show a completed purchase as
   pending, not as owned, until it is confirmed.

From QBQ-C-5 (specification 9.1):

10. Before a payment to a name is signed, show the name together with the
    full address it resolves to, and sign for the address.
11. Warn on the first payment to a name and when its target or owner
    changed recently.
12. Show names in a typeface that tells `l`, `1` and `I`, `0` and `o`, `rn`
    and `m` apart.
13. When an entered name differs from a name in the address book or the
    history only by look-alike characters, say so and show both.
