# qbqref: independent reference implementation of the QUBIQOIN consensus byte rules

This directory holds a small Python package, its tests, and a test-vector
generator for `docs/spec/consensus-v1.md` (version 1, DRAFT).

It is **not** a node and it is **not** the production implementation. It was
written from the specification text so that a disagreement between it and the
Rust implementation points at an ambiguity or a bug in one of the three: the
specification, the Rust code, or this code. Where the specification was
unclear, the reading chosen here is listed in
[`SPEC-QUESTIONS.md`](SPEC-QUESTIONS.md) instead of being decided silently.

Standard library only. Developed and tested on Python 3.13; nothing newer
than Python 3.9 is knowingly used, but older versions were not tested.

## Layout

```
tools/refimpl/
  qbqref/            the package
    hashes.py        H, HP (section 1.1), SHA-256 for hash locks
    codec.py         little-endian integers, strict reader (section 1)
    params.py        units, limits, network table (sections 1.2, 2, 14)
    keys.py          KeyBundle, key_id (section 3.1)
    policy.py        policy encode, strict decode, commitment, branch conditions (section 4)
    tx.py            TxIn, TxOut kinds 0-3, Witness, Auth, strict encode/decode, txid, wtxid (section 5)
    sighash.py       DOMAIN, the six flags, P, M and the component message A (sections 2, 6)
    address.py       Bech32m and addresses (section 7)
    header.py        300-byte header, pow_hash, block_hash, version rule, median time past (8.1, 8.2)
    pow.py           epoch, epoch seed, little-endian target comparison (the stated parts of 8.3)
    block.py         block body encoding and body commitments (section 8.5)
    chain.py         in-memory chain: build and connect blocks WITHOUT proof of work (8, 9, 10, 11, 13)
    merkle.py        tx_root, witness_root, share_root, payout_digest, filter_hash (section 8.5)
    namesyntax.py    name syntax (section 9.1)
    names.py         commit hash, name fees, state-transition rules (section 9)
    rewards.py       subsidy, issued, mul_div, reward application, payout outpoints (section 10)
    difficulty.py    relative EMA, written from the text (section 8.4, decision 0004)
    mmr.py           header MMR (section 8.2.1)
    filter.py        SipHash-2-4, Golomb-Rice, compact block filter (section 11)
    genesis.py       38-part genesis prev and genesis header (section 13)
    validate.py      transaction validation against an in-memory UTXO map (5.1, 5.2, with 9)
    synthetic.py     TEST-ONLY deterministic keys, hashes and stub "signatures"
    errors.py        DecodeError / ValidationError with stable rejection codes
  tests/             unittest suite
  gen_vectors.py     writes docs/spec/vectors/ref-*.json
  SPEC-QUESTIONS.md  every ambiguity, gap or contradiction found, the reading implemented,
                     how the revised specification resolved Q1-Q27, and the open questions Q28+
```

## Running the tests

From the repository root:

```
python -m unittest discover -s tools/refimpl/tests -t tools/refimpl
```

The suite contains known answers that do not depend on this code being
right: SHA3-256 and SHA-256 digests, the published BIP-350 Bech32m valid and
invalid strings and segwit address vectors, all 64 SipHash-2-4 reference
vectors (key `00..0f`, messages of length 0..63), the emission total, and the
sizes quoted in section 14. Most layout tests rebuild the expected bytes or
hash by hand with `hashlib` instead of calling the function under test. Where
`docs/spec/vectors/kryptohash.json` is present (it was produced by the
upstream implementation, not by this package), `tests/test_pow.py` uses its
epoch seeds and verify results as known answers for `HP` and for the
little-endian target comparison of section 8.3; without the file those two
tests are skipped.

The upstream-derived MMR, which the specification now writes out in full,
is also checked against the **text**: `tests/test_mmr.py` has a second MMR
written sentence by sentence from section 8.2.1. The difficulty rule of
section 8.4 is not upstream's (decision 0004); `difficulty.py` was written
from the text alone, `tests/test_difficulty.py` checks it against a second
formulation with exact fractions and against every proposal-A vector of
`docs/research/difficulty-adjustment-vectors.json`, and `gen_vectors.py`
repeats that cross-check before it writes `ref-difficulty.json`.

## Regenerating the vectors

```
python tools/refimpl/gen_vectors.py            # write docs/spec/vectors/ref-*.json
python tools/refimpl/gen_vectors.py --check    # compare with the files on disk, exit 1 on a difference
python tools/refimpl/gen_vectors.py --out DIR  # write to another directory
```

The generator is deterministic: no clock, no `os.urandom`, no `random`
module. All synthetic material is `SHAKE256("qbqref/synthetic/v1/" || label)`.
Two runs produce byte-identical files (the test suite checks this, and checks
that the files on disk match the generator). Files are ASCII JSON with LF
line endings; `--check` and the test tolerate a checkout that converted LF to
CRLF.

Files written (16): `ref-hashes`, `ref-keybundle`, `ref-policy`, `ref-tx`,
`ref-sighash`, `ref-address`, `ref-header`, `ref-block`, `ref-merkle`,
`ref-names`, `ref-rewards`, `ref-difficulty`, `ref-mmr`, `ref-filter`,
`ref-genesis`, `ref-chain` (each `.json`). `ref-tx.json` is about 3.8 MB
because every participant authorization is 37,078 bytes.

`ref-chain.json` is a small devnet chain (genesis and 12 empty blocks) for
replaying header chaining, the MMR, difficulty, rewards, payouts, filters and
the supply invariant block by block. It has **no proof of work** (every nonce
is 0, no KryptoHash was computed), no transactions and no signatures; a node
would reject these headers under rule 6 of section 8.2.

`ref-genesis.json`, `ref-header.json` and `ref-chain.json` use genesis time
1796342400 with initial difficulty 200 (devnet) and 20,000,000 (testnet).
Those values were supplied by the specification author; the specification
text does not state them yet (`SPEC-QUESTIONS.md`, Q28). The mainnet-like
entry of `ref-genesis.json` is a labelled placeholder.

Vector file format:

```
{"spec": "consensus-v1", "generator": "tools/refimpl", "description": "...", "vectors": [ ... ]}
```

Byte strings are lower-case hex. `u64` and `u128` quantities (values, heights,
timestamps, difficulties) are decimal strings because they can exceed 2^53.
`u8`, `u16`, `u32` quantities and counts are JSON numbers. Each file's
`description` explains its entries. Invalid-encoding entries carry a `reason`:
the rejection code of this implementation, each built to contain exactly one
fault.

## The independence rule

Written from the specification text alone, without looking at any Rust
code:

- hashes, key bundle ids, policies, transactions, witnesses, txid/wtxid,
  sighash and the component message, addresses, header encoding and hashes,
  block body encoding, Merkle roots, share root, payout digest, payout
  outpoints, Q-ID name rules, commit hash, name fees and state transitions,
  the compact filter, genesis prev, transaction validation, the epoch and
  target arithmetic of section 8.3, the share rules of section 8.6 (without
  proof of work) and the block connection logic of `chain.py`.

For the filter, "as in BIP-158" was resolved with BIP-158 itself (Golomb-Rice
bit layout, SipHash key split) and the SipHash paper. For addresses, BIP-350
and BIP-173. The published BIP-350 and SipHash test vectors in the tests were
fetched from the BIP repository and the SipHash reference repository.

Written with the upstream Genoryn Krypton source open, read-only, because the
specification says these parts are "unchanged from upstream" / "exactly as
upstream" and does not give the integer behaviour in full:

| Part | Module | Upstream file consulted |
|---|---|---|
| subsidy, issued, `mul_div`, reward application (10) | `rewards.py` | `emission.rs`, `reward.rs` |
| header MMR (8.2 rule 5) | `mmr.py` | `mmr.rs` |
| integer coding conventions | `codec.py` | `codec.rs` (read; the module was written from section 1) |

`payout_txid` / payout outpoints (10.1) in `rewards.py` are from the
specification text. Nothing under `crates/` in this repository was read.

Consequence: for the three upstream-derived parts this implementation is a
port, not an independent derivation. The revised specification now states
all three in full (sections 8.2.1, 8.4 and 10), and the code was checked
against that text: it matches, with the wording issues listed in
`SPEC-QUESTIONS.md` (Q29, Q31, Q33, Q35). The only other file not written by
this package that the tests read is `docs/spec/vectors/kryptohash.json`
(upstream-produced vectors), used read-only as known answers.

## Signatures: what is and is not covered

No post-quantum library is available, so ML-DSA-87 and SLH-DSA-SHAKE-256s are
out of scope. Public keys and signatures are opaque byte strings of the
specified lengths. The package implements everything up to the 32-byte
message `A` that is signed (section 6.3) and every witness rule that does not
need a signature check. `validate.py` takes a `verify_auth(key_bundle, A,
ml_sig, slh_sig) -> bool` callback.

The default callback, `stub_verify_auth_test_only`, is **test only**. It
accepts "signatures" that are a public function of the key bundle and the
message, so anyone can produce them. It exists to test which message is
signed by which key under which flag. It must never be used to accept real
transactions. All keys and signatures in the vector files are synthetic and do
not verify under the real scheme.

## Current limitations

- No ML-DSA / SLH-DSA (section 3.2). The context strings are defined in
  `keys.py` but unused.
- No KryptoHash (section 8.3) and so no proof-of-work check (8.2 rule 6), and
  no wall-clock rule (8.2 rule 3). `pow.py` has only the epoch arithmetic,
  the epoch seed and the target comparison on a given 32-byte output.
- `chain.py` connects a block to a chain state and checks everything else:
  8.2 rules 1, 2, 4 and 5, the body rules of 8.5, the share rules of 8.6
  except their proof-of-work line, transactions, rewards, payouts, the filter
  and the supply invariant. It keeps a single chain: no forks, no
  reorganisation, no orphan handling.
- No upgrade/deployment logic (section 12): none is defined at genesis.
- The initial difficulty, genesis time and anchor are arguments, not
  constants: the specification does not fix them for any network yet
  (`SPEC-QUESTIONS.md`, Q28).
- The state objects are plain dictionaries copied per transaction: correct for
  small tests, not efficient.
- The transaction and block size limits (1,048,576 and 4,194,304 bytes) are
  covered by unit tests, not by vector files, to keep the files small.
- Rejection codes (`reason`) are this implementation's own names. Another
  implementation may detect the same fault at a different stage; section 1
  of the specification says that is not a consensus matter
  (`SPEC-QUESTIONS.md`, Q1 to Q3 and Q30).
