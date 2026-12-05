# Specification questions found while writing the reference implementation

Source: `docs/spec/consensus-v1.md` (DRAFT). Each entry names the section, the
competing readings, and the reading implemented in `tools/refimpl/qbqref`.
Nothing here was resolved by editing the specification.

- Q1 to Q27 were raised against the first draft. Each now ends with a
  `Resolution:` line saying how the revised specification answers it and
  whether the implementation already matched or was changed.
- Q28 onward are **new**, raised by the revised text. They are open.

Severity key:

- **[DIVERGE]** two careful implementers working from the text alone can
  produce different consensus results (different hashes, different validity).
- **[CONTRA]** the text contradicts itself or contradicts the upstream
  behaviour it says it follows.
- **[GAP]** the text is not self-contained; the answer had to come from
  upstream source, from another file, or from an assumption.
- **[CLASS]** only the classification of a rejection differs (decode error
  versus validation error); block validity is the same under every reading.
- **[NOTE]** observation, wording, or a redundant rule.

Numbers checked and found correct: `Auth` is 37,078 bytes; the largest policy
is 4,538 bytes (`2 + 8 * (3 + 16*32 + 32 + 8 + 8 + 4)`); the header is 300
bytes; total issuance is 2,099,999,972,700,000; the last non-zero subsidy is
at height 60,900,000; `4,194,304 / 37,078 = 113` and 113 authorizations do fit
in a block together with the minimum framing (unit test), so the bound in
section 14 is tight; the genesis commitment of section 13 has 37 parts.

## Summary of what the revision changed in the implementation

| Change | Why |
|---|---|
| `genesis.py` rewritten: 37 parts, new argument order; `NetworkParams.genesis_message` added | section 13, section 2 (Q25) |
| `c + older` overflow now reports `older-not-reached` instead of `older-overflow` (validity unchanged) | section 4 (Q26) |
| new `pow.py`: epoch, epoch seed, little-endian target comparison | section 8.3 (Q14) |
| new `chain.py`: block building and connection without proof of work | needed for `ref-chain.json` |
| no change to any other behaviour: every other resolution confirmed the reading already implemented | Q1 to Q24, Q27 |

---

# Part 1: questions against the first draft (Q1 to Q27), with resolutions

## Q1. Section 1, 3.1, 5, 5.1, 6.1, 8.1, 9.1: which rules belong to the decoder  [CLASS]

Section 1 said a decoder MUST reject "any enum value not listed" and "any
length or count outside its stated bound", while section 5.1 rule 8 listed the
profile and flag checks as input validation. Reading A: everything decidable
from the object's own bytes is a decode rule. Reading B: the decoder checks
structure only. **Implemented: A.**

Resolution: answered by section 1 (new bullet): the classification is not a
consensus matter and the reference behaviour is reading A. The implementation
already matched; no change. The new sentence itself raises Q30.

## Q2. Section 5, 5.1 rule 3: is the witness `policy` decoded at transaction-decode time  [CLASS]

Reading A: opaque bytes at decode time, decoded canonically in input
validation. Reading B: a non-canonical witness policy makes the transaction
undecodable. **Implemented: A.**

Resolution: answered by section 1 ("The one deliberate exception is the
`policy` field of a witness"): reading A. Already matched; no change.

## Q3. Section 5: bounds of `n_auth`  [CLASS]

Is `n_auth = 0` or `n_auth > 16` a decode error or a validation error?
**Implemented:** the decoder accepts any `u8`; 5.1 rule 7 rejects.

Resolution: answered by section 5 (new bullet): values other than `k` "fail
input validation". Already matched; no change. See Q30 for the tension with
the new section 1 sentence.

## Q4. Section 5.1, last paragraph: "carries more data than the rules above consume"  [NOTE]

The sentence was redundant with rules 5 and 7.

Resolution: the sentence was removed. No change needed.

## Q5. Section 5: zero-value outputs  [GAP]

**Implemented:** allowed.

Resolution: answered by section 5: "An output value of zero is valid in
consensus." Already matched; no change.

## Q6. Section 2: `genesis_hash` in DOMAIN  [DIVERGE]

**Implemented:** `block_hash(genesis)`; `chain_id` as ASCII bytes.

Resolution: answered by section 2 exactly so. Already matched; no change.

## Q7. Section 6.2: `version u16` in `P`  [NOTE]

**Implemented:** the transaction's version.

Resolution: answered by the annotation in section 6.2. Already matched.

## Q8. Section 6.2: what ANYONECANPAY forms do not commit to  [NOTE]

Resolution: answered by the new last paragraph of section 6.3, which states
the consequence as intended. Already matched (tests
`test_input_position_is_committed_only_without_anyonecanpay`, the atomic sale
test). The cosmetic remark stands: the outputs hash has a `u16(n_out)` prefix,
the prevouts and spent hashes have no count prefix. Unambiguous, so no action
is needed.

## Q9. Section 7: addresses  [NOTE]

Resolution: answered by section 7: lower case is canonical, upper case is
accepted on decoding, and the section is declared an interoperability rule.
Already matched; no change.

## Q10. Section 8.2 rule 5 and section 13: the header MMR was not specified  [GAP][DIVERGE]

Resolution: answered by the new section 8.2.1. The implementation, which had
been taken from upstream `mmr.rs`, was checked against the new **text**: a
second implementation written sentence by sentence from 8.2.1 with `hashlib`
only (`tests/test_mmr.py`, `root_by_the_text`) gives the same root for every
size from 0 to 140 leaves and when the work sums saturate. The text matches
the upstream-derived code exactly; no code change. Two small clarifications
are suggested in Q33.

## Q11. Section 1 versus upstream: checked versus saturating arithmetic  [CONTRA]

Resolution: answered by section 1, which now names the three saturating
places (LWMA sums and products, the `4*d` and `8*32*d` reward products, MMR
work sums). Already matched; no change. The closing remark "near `2^120` and
above" is not accurate for two of the three: see Q31.

## Q12. Section 8.4: LWMA details that the text left open  [DIVERGE]

Resolution: answered by the rewritten section 8.4: the difficulty sum covers
`i = 1..n`, the sum and both multiplications saturate, a longer history is
allowed, and a timestamp overflow must be rejected. The text was compared
with the upstream-derived port step by step, and
`tests/test_difficulty.py::by_the_text` (a second formulation with explicit
lists) agrees with the port on 400 random histories and on the edge cases.
They match exactly; no code change. The wording of the overflow sentence is
not precise: see Q29. Whether the genesis block is a history entry is still
implicit: see Q35.

## Q13. Section 8.1, 8.2, 4: unit of `timestamp`  [GAP]

Resolution: answered by section 1: Unix seconds. No code change.

## Q14. Section 8.3: byte order of the proof-of-work comparison  [GAP]

Resolution: answered by section 8.3: little-endian, and `epoch = height /
16,384`. **Added** `qbqref/pow.py` (epoch, epoch seed, target comparison on a
given 32-byte output; KryptoHash itself is still not implemented). The
little-endian statement and `HP` were verified against
`docs/spec/vectors/kryptohash.json`, which was produced by upstream: all
epoch seeds and all `verify` results reproduce, and a big-endian reading
would get several of them wrong (`tests/test_pow.py`). See Q34.

## Q15. Section 8.5, 8.6: shares and the block's own header  [NOTE]

Resolution: answered by section 8.5 (body shares only; the own header "is
not, and cannot be, among them") and section 8.6 (credit order: own header
first, then body order). Already matched; no change.

## Q16. Section 8.5: transaction framing in the block body  [CLASS]

Resolution: answered by section 8.5: `len` is exact and at most 1,048,576.
Already matched; no change.

## Q17. Section 9.3: results of UPDATE and RENEW  [GAP]

Resolution: answered by section 9.3, which now states both results as
implemented. Already matched; no change.

## Q18. Section 9.3: REGISTER details  [NOTE]

Resolution: answered by section 9.3: "at least one input", other inputs
unconstrained, `target` not bound, the NAME_COMMIT's own commitment free.
Already matched; no change.

Superseded on 2026-12-04 (audit finding QBQ-C-1, decision 0003): section 9.3
now binds `target` and the NAME_COMMIT output's own commitment into the
pre-commitment, `HP(tag, name, salt, owner, target, committer)`. The
NAME_COMMIT's commitment is still free to choose, but the hash names it.
**Changed** `qbqref/names.py` (`commit_hash` takes the five parts;
`apply_name_rules` computes the expected hash for each spent NAME_COMMIT
output from that output's commitment); `test_target_is_not_bound_by_the_commit`
was replaced by tests of the new rule. "At least one input" and "other
inputs unconstrained" are unchanged.

## Q19. Section 9.2: what happens to records that are no longer live  [NOTE]

Resolution: answered by section 9.3: not observable. The implementation keeps
them until the name is registered again; no change.

## Q20. Sections 5.1, 5.2, 9: order of checks  [CLASS]

Resolution: answered by section 1: the order decides only the reported
reason. No change.

## Q21. Section 10 step 4: a credit of zero  [DIVERGE]

Resolution: answered by step 4: "A credit of zero changes nothing". Already
matched; no change.

## Q22. Section 10 step 5: which accounts are due  [DIVERGE]

Resolution: answered by step 5: selected from the state before the block's
credits, paid the balance after them, `(since, owner)` order with `owner` as
bytes, same order in `payout_digest` and in 10.1. Already matched; no change.

## Q23. Section 10.1: "Payout number `j`"  [DIVERGE]

Resolution: answered by 10.1: counted from zero. Already matched; no change.

## Q24. Section 11: compact filter details  [DIVERGE]

Resolution: answered by section 11: key split `k0`/`k1`, only created NAME
outputs contribute target and name hash, the first difference is the first
value, colliding values are both coded. Already matched; no change.

## Q25. Section 13: genesis inputs  [DIVERGE][GAP]

Resolution: answered by sections 2 and 13: the messages are defined per
network, the anchor format is spelled out, every part is labelled, the
empty-block roots are listed, and the formula now has 37 parts with many more
parameters. **Changed:** `genesis.py` was rewritten for the 37-part formula,
`NetworkParams` gained `genesis_message`, the tests rebuild the hash by hand
from the 37 parts for devnet and mainnet, and `ref-genesis.json` was
regenerated. What is still missing is in Q28 and Q32.

## Q26. Section 4: minor points  [NOTE]

Resolution: answered by section 4: if `c + older` overflows the condition is
not met. **Changed** (reason code only): the implementation used to report
`older-overflow`, it now reports `older-not-reached`. A spend was invalid
before and is invalid now.

## Q27. Section 14: wording  [NOTE]

Resolution: now "exactly 37,078 bytes". No change.

---

# Part 2: new questions raised by the revised text (open)

## Q28. Sections 2 and 13: no network's genesis can be computed from the text  [GAP][DIVERGE]

Section 13 now hashes `u128(initial_difficulty)` into `genesis.prev`, and the
genesis header carries the genesis time and the initial difficulty. Section 2
still says "Initial difficulty, genesis time and the Bitcoin anchor are set
when genesis is frozen" and gives no value for any network, including testnet
and devnet. So `genesis.prev`, the genesis block hash, `chain_seed` and
DOMAIN cannot be derived from the specification for any network.

The devnet and testnet values used in `ref-genesis.json`, `ref-header.json`
and `ref-chain.json` (initial difficulty 200 and 20,000,000, genesis time
1796342400, no anchor) were given to me by the specification author in a
message, not by the specification. The vectors say so. If those values are
final, they belong in the table of section 2 (two more rows: "initial
difficulty", "genesis time", plus "anchor: none" for testnet and devnet). Until
then two implementations can agree on every rule and still be on different
devnets.

Related, not stated anywhere: `initial_difficulty >= 1`. "Minimum difficulty
1" in 8.4 is about the LWMA result. With an initial difficulty of 0 the first
six blocks would satisfy `hash * 0 < 2^256` with any nonce.

**Implemented:** initial difficulty, genesis time and anchor are function
arguments; nothing is hard-coded in the package.

## Q29. Section 8.4: the timestamp-overflow sentence is imprecise  [DIVERGE, unreachable in practice]

Text: "`t_i = max(t_i, t_{i-1} + 1)` ... (a timestamp of `2^64 - 1` cannot
occur in a valid chain because of rule 3 of 8.2; an implementation must
reject it rather than wrap or panic)".

What can overflow is `t_{i-1} + 1`, computed on the *adjusted* previous
timestamp. That is not the same as "a timestamp of `2^64 - 1`":

- A history whose entry 0 is `2^64 - 5` followed by smaller timestamps climbs
  `2^64 - 4, .., 2^64 - 1` and overflows on the fifth step. No raw timestamp
  equals `2^64 - 1`. Any raw timestamp within `n` (at most 90) of the maximum
  can do this.
- A history whose *newest* entry is `2^64 - 1` never computes `+ 1` on it.
  The formula is defined and gives a difficulty.

Readings: (a) reject exactly when some `t_{i-1} + 1` does not fit in `u64`;
(b) reject any history that contains the raw value `2^64 - 1`. They disagree
on both cases above. **Implemented: (a)**, which is what "rather than wrap or
panic" protects against (tests
`test_timestamp_overflow_is_refused`,
`test_maximal_timestamp_as_newest_entry_does_not_overflow`).

Also: rule 3 of 8.2 does not make such a block invalid, it makes it "too
early" forever, and the genesis timestamp is not subject to rule 3 at all. A
consensus rule should not rest on the wall-clock rule.

Suggested wording: "if `t_{i-1} + 1` would exceed `2^64 - 1` for any
`i = 1..n`, `next_difficulty` is undefined and a header that needs it is
invalid".

## Q30. Section 1 versus sections 5 and 5.1: "everything that can be decided from an object's own bytes"  [CLASS][CONTRA]

Section 1: "the reference implementations reject everything that can be
decided from an object's own bytes while decoding ... The one deliberate
exception is the `policy` field of a witness".

There are more exceptions, and one of them is stated by the specification
itself:

- `n_auth = 0` or `n_auth > 16` can never be valid and is decidable from the
  bytes, but section 5 says it "fail[s] input validation";
- `branch >= 8` can never be valid (`n_branches <= 8`);
- `key_index >= 16` can never be valid (`n <= 16`);
- `key_index` values that are not strictly ascending within one witness
  (5.1 rule 7) are decidable from the witness alone.

This is not consensus, but the sentence promises a decoder that the same
document then contradicts, and the two reference implementations can easily
classify these four differently. **Implemented:** all four are left to input
validation (5.1 rules 4 and 7), because section 5 says so for `n_auth` and
the other three live in the same rules. Suggested fix: replace "everything
that can be decided" by the explicit list that follows it, and say that the
checks of 5.1 rules 4 and 7 are validation-time.

## Q31. Section 1: "can only matter for difficulties near `2^120` and above" is wrong for two of the three  [NOTE]

- Reward rule: `8*32*d` saturates from `d >= 2^120`. Correct.
- LWMA: the numerator is `sum_d * T * (n + 1)`, at most
  `90 * d * 60 * 91 = 491,400 * d` (about `2^18.9 * d`). It saturates from
  `d` of about `2^109.1`. At `d = 2^110` with exact 60 s spacing the result
  is `(2^128 - 1) / 491,400`, about `2^109.1`, instead of `2^110` (test
  `test_saturation_already_matters_near_2_109`).
- MMR: what saturates is the *cumulative* work. Sixteen blocks of difficulty
  `2^124` reach the cap; so do `2^28` blocks of difficulty `2^100`.

Nothing changes in the rules; the remark should read "near `2^109` and above"
(or be dropped), with a note that MMR work is cumulative.

## Q32. Section 13: "commits to every consensus parameter" overstates  [NOTE]

Committed only through a name or a version label in the last part, not as a
number: the KryptoHash parameter values of the set named `STANDARD` /
`DEVNET` (cache items, dataset sizes and growth), the epoch length 16,384,
64 accesses / 64 parents / 3 cache rounds; the LWMA solve-time clamp (360) and
the 7-entry minimum; the minimum difficulty; the halving cut-off at 64; the
filter parameters `P = 19` and `M = 784,931`; key and signature sizes; the
tags. Policy bytes (4,538) are derived from parts 24 and 25. The genesis time
is in the header only, which is fine because DOMAIN and `chain_seed` use the
block hash.

If the intent is "every number, or the versioned rule set that fixes it", say
that. As written, a reader may conclude that changing `M` or the epoch length
changes `genesis.prev`; it does not unless the label is also changed.

## Q33. Section 8.2.1: complete and correct; two clarifications  [NOTE]

The text reproduces the upstream construction exactly (Q10). Suggestions:

- "Appending a leaf merges equal-height peaks from the right": say that in
  each merge the existing peak is `l` and the newly formed node is `r`, i.e.
  `parent(existing_peak, new_node)`. It follows from "left to right" but a
  reader has to infer it, and swapping them changes every root.
- `difficulty` in `leaf(block)` is the `difficulty` field of that block's
  header, the genesis block included (its initial difficulty).
- Inclusion proofs are not specified. They are not consensus, but light
  clients on both implementations need one format; the upstream layout is in
  `ref-mmr.json`.

## Q34. Section 8.3: KryptoHash is defined by pointing at code  [GAP]

"The algorithm itself is defined by the reference implementation in
`crates/qubiqoin-pow` ... and by the vectors in
`docs/spec/vectors/kryptohash.json`." A consensus specification that defers
its proof of work to a source directory cannot be implemented, or audited,
from the text. That may be a deliberate choice for version 1; if so, pin the
exact upstream commit in the specification (the vector file names one) so the
definition cannot drift. The sentence about the implementation's `Verifier`
function name is an implementation note and reads oddly in a normative text.

Checked from the vector file, without the code: `epoch`, `epoch_seed` and the
little-endian comparison all reproduce (Q14).

## Q35. Sections 8.2 and 8.4: is the genesis block a `history` entry  [DIVERGE]

"`history` = (timestamp, difficulty) of recent blocks ending with the parent".
Nothing says whether the genesis block is one of them. It matters at the
start of the chain:

- counted: block 7 is the first block with an LWMA difficulty (history of 7
  entries: genesis and blocks 1 to 6), and the genesis time takes part in the
  median time past of the first blocks;
- not counted: block 8 is the first, and block 1 has an empty history, for
  which rule 2 of 8.2 (the median of zero timestamps) is undefined.

**Implemented:** counted (section 8.2.1 calls genesis "leaf 0", and block 1
needs a parent timestamp for rule 2). `ref-chain.json` cannot show the
difference because its blocks are exactly 60 s apart, so
`ref-difficulty.json` has `chain-start-30s-block-N` entries where it does
show: block 6 has difficulty 200, block 7 has 400.

---

## Not implemented (so no reading was chosen)

- Section 3.2: ML-DSA-87 and SLH-DSA-SHAKE-256s signing and verification.
- Section 8.2 rule 3 (wall clock) and rule 6; the KryptoHash algorithm of
  section 8.3 (only its epoch arithmetic, epoch seed and target comparison).
- The `verify(...)` line of section 8.6. The other share rules of 8.6 are
  implemented in `chain.py`.
- Section 12 deployments (none defined at genesis).
