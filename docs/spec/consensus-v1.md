# QUBIQOIN consensus specification, version 1

Status: **DRAFT, not frozen.** This is the normative description of what a
valid QUBIQOIN block is. Where this text and the implementation disagree, that
is a bug to be reported, not something to resolve by convenience. Numbers
marked *(frozen at genesis)* become immutable when the genesis block is built.

Derived from Genoryn Krypton. Proof of work, share rewards, emission and
the header MMR follow the upstream rules exactly, with one changed constant
(the share inclusion window, section 8.6); the difficulty rule is not
upstream's (section 8.4, decision 0004); the upstream shielded transaction
system is replaced by the transparent one defined here.

Everything here is consensus. Relay policy, wallet defaults and UI suggestions
are specified elsewhere and never affect block validity.

## 1. Conventions

- All integers are unsigned, fixed width, **little-endian**. `u8`, `u16`,
  `u32`, `u64`, `u128`.
- `Hash32` is 32 raw bytes.
- A decoder MUST reject: truncated input, trailing bytes, any length or count
  outside its stated bound, any reserved bit that is set, any enum value not
  listed. There is exactly one valid encoding of every object.
- No floating point anywhere. All arithmetic is checked and overflow is
  invalid, with three exceptions where the result saturates instead: the
  result of the difficulty rule (8.4), and, kept from upstream, the `4*d`
  and `8*32*d` products of the reward rule (10) and MMR work sums (8.2).
  These can only matter at difficulties far beyond anything reachable (the
  difficulty saturates only above about `0.983 * 2^128`).
- Timestamps are Unix seconds.
- An object that breaks any rule is invalid. Whether an implementation
  reports that from its decoder or from a later validation step is not a
  consensus matter: the reference implementations reject everything that can
  be decided from an object's own bytes while decoding (including an
  undefined `sighash_flag`, SINGLE without a matching output, a key bundle
  profile other than `0x01`, a malformed name, and value overflow). The
  deliberate exception is the witness: its `policy` field is opaque at
  decoding, and `branch`, `n_auth` and the `key_index` values are only
  range-checked against that policy during input validation (5.1).
- The order in which independent checks run decides only which reason is
  reported, never validity.

### 1.1 Hash functions

    H(tag, data)        = SHA3-256( u16(len(tag)) || tag || data )
    HP(tag, p1, .., pn) = SHA3-256( u16(len(tag)) || tag || u64(len(p1)) || p1 || .. || u64(len(pn)) || pn )

`tag` is an ASCII string. These are the upstream `tagged` and `tagged_parts`
functions with QUBIQOIN tags. `SHA-256` (FIPS 180-4) appears only in hash
locks, for Bitcoin interoperability.

The internal domain strings of ML-DSA, SLH-DSA, SHA-3 and KryptoHash are not
changed.

### 1.2 Units

1 QBQ = 100,000,000 qubit. All values in consensus are in qubit.
`MAX_SUPPLY = 2,100,000,000,000,000` qubit.

## 2. Networks

| | Mainnet | Testnet | Devnet |
|---|---|---|---|
| `chain_id` | `qubiqoin-mainnet-1` | `qubiqoin-testnet-1` | `qubiqoin-devnet-1` |
| magic | `QBQ1` | `QBT1` | `QBD1` |
| network id (u8) | 1 | 2 | 3 |
| P2P port | 40333 | 41333 | 42333 |
| API port | 40334 | 41334 | 42334 |
| address HRP | `qbq` | `tqbq` | `dqbq` |
| reward maturity (blocks) | 100 | 20 | 2 |
| payout interval (blocks) | 360 | 360 | 4 |
| PoW parameters | STANDARD | STANDARD | DEVNET |
| Q-ID open height | 1,440 | 20 | 5 |
| Q-ID commit age min / max | 6 / 4,320 | 2 / 4,320 | 2 / 4,320 |
| Q-ID period / grace | 525,600 / 43,200 | 2,000 / 200 | 60 / 20 |
| initial difficulty | 6,000,000,000 | 20,000,000 | 200 |
| genesis time (Unix seconds) | 1,796,488,920 | 1,796,342,400 | 1,796,342,400 |
| Bitcoin anchor | block 978,903, `00000000000000000000f64a8cb7cd7e138008a84e5fcaa2dfbbe04d28d3526c` | none | none |

Mainnet's initial difficulty, genesis time and Bitcoin anchor were set when
genesis was frozen on 2026-12-05 16:42 UTC; its genesis block hash is
`35c24199af6d1cb24224ef879f74d78bd8e28cbbc908db5694a7d89c57fd413d`. There is no checkpoint at launch.

**Minimum initial difficulty.** On every network except devnet the initial
difficulty is at least `MIN_INITIAL_DIFFICULTY = 1,000,000`. On devnet it is
at least 1. A parameter set that breaks this is not a QUBIQOIN network:
implementations refuse it (`ChainParams::validate` in the reference
implementation), and no header is valid under it.

The reason is the share rule of section 8.6, which divides in whole numbers
(audit finding QBQ-C-6). A share must meet the block difficulty divided by
32, rounded down, and at least 1. For a block difficulty below 64 that is 1,
which every header meets: shares then cost no work, and one block can carry
256 of them and be credited the whole reward pool. Close above 64 the ratio
between a block and a share, `d / floor(d / 32)`, is still far from 32. At
1,000,000 it is within 0.004 percent of 32, and the difficulty is more than
15,000 times the range in which shares are free. Devnet is exempt because a
test must be able to mine it in milliseconds; its coins have no value and
its rewards are not expected to be proportional below a difficulty of 64.

The bound also limits the difficulty later: on a network whose initial
difficulty is at least `MIN_INITIAL_DIFFICULTY` the difficulty rule of
section 8.4 never goes below it, so such a chain cannot fall back into the
range where shares are nearly free. On devnet its floor is 1 (section 8.4).

`DOMAIN = HP("Qubiqoin/domain/v1", chain_id, genesis_hash)` binds signatures
to one network and one genesis. `chain_id` is its ASCII bytes and
`genesis_hash = block_hash(genesis)` (8.1). The genesis block has no
transactions, so this is not circular.

Genesis messages (UTF-8 bytes, part of the genesis commitment, section 13):

| Network | Message |
|---|---|
| Mainnet | `QUBIQOIN: open money, built to endure. Two post-quantum signatures on every spend.` |
| Testnet | `QUBIQOIN testnet` |
| Devnet | `QUBIQOIN devnet` |

## 3. PQ-DUAL-v1 authorization

### 3.1 Key bundle

    KeyBundle = profile u8 (= 0x01) || ml_pk [2592] || slh_pk [64]         (2657 bytes)
    key_id    = H("Qubiqoin/keybundle/v1", KeyBundle)

`ml_pk` is an ML-DSA-87 public key (FIPS 204). `slh_pk` is an
SLH-DSA-SHAKE-256s public key (FIPS 205). Profile `0x01` is the only profile.
Any other profile byte is invalid; an unknown profile never verifies.

### 3.2 Participant authorization

One participant authorizes one input with two signatures over the same
32-byte message `A` (section 6.3):

    ml_sig  [4627]  = ML-DSA-87.Sign(sk_ml,  A, ctx = "Qubiqoin/pqdual-v1/ml-dsa-87")
    slh_sig [29792] = SLH-DSA-SHAKE-256s.Sign(sk_slh, A, ctx = "Qubiqoin/pqdual-v1/slh-dsa-shake-256s")

Both are the pure (not pre-hash) signing interfaces with a context string.
A signer may use the hedged (randomized) or the deterministic variant of
either algorithm; FIPS 204 and FIPS 205 verification is the same for both, so
this is not a consensus matter. The reference wallet signs ML-DSA hedged and
SLH-DSA deterministically. A byte string of the right length that is not a
well-formed public key is not an error at decoding time; it simply never
verifies.

    ValidAuth = ML-DSA-87.Verify(ml_pk, A, ml_sig, ctx_ml) AND SLH-DSA.Verify(slh_pk, A, slh_sig, ctx_slh)

There is no mode, flag, version or error path in which one component is
sufficient. An implementation may stop at the first failing component. The
recommended order is ML-DSA first.

## 4. Policies (QScript v1)

QScript v1 is a declarative, typed policy, not a stack machine. It has no
loops, no state, no arithmetic and no opcodes that could succeed without
signatures: **every branch contains a signature threshold with k >= 1**, so a
spend without paired authorization cannot be expressed.

    Policy = version u8 (= 1) || n_branches u8 || Branch[n_branches]

    Branch = flags u8 || k u8 || n u8 || key_id[n]
             || hashlock [32]      if flags bit 0
             || after_height u64   if flags bit 1
             || after_time u64     if flags bit 2
             || older u32          if flags bit 3

Rules:

- `1 <= n_branches <= 8`.
- `1 <= k <= n <= 16`.
- `key_id`s within a branch are strictly ascending as byte strings (so they
  are unique and have one order).
- `flags` bits 4-7 are zero.
- `after_height >= 1`, `after_time >= 1`, `older >= 1` when present.
- Branches are strictly ascending by their encoded bytes (so they are unique
  and have one order).

    commitment = H("Qubiqoin/policy/v1", Policy)

A branch is satisfied by a spend in a block at height `h` with parent
median-time-past `mtp` (section 8.2), spending an output created at height
`c`, when all of these hold:

| Condition | Requirement |
|---|---|
| threshold | exactly `k` valid participant authorizations from distinct keys of this branch |
| hashlock | witness carries a 32-byte preimage `s` with `SHA-256(s) == hashlock` |
| after_height | `h >= after_height` |
| after_time | `mtp >= after_time` |
| older | `h >= c + older` (if `c + older` overflows `u64` the condition is not met) |

Standard templates (all are ordinary policies):

| Template | Policy |
|---|---|
| Single owner | 1 branch, 1-of-1 |
| Multisig | 1 branch, k-of-n |
| Timelocked savings | 1 branch, k-of-n + `after_height` or `after_time` |
| Inheritance | branch A: owner; branch B: heir + `older` (or `after_height`) |
| Escrow | 1 branch, 2-of-3 |
| HTLC | branch claim: recipient + `hashlock`; branch refund: owner + `after_height` |

## 5. Transactions

    Tx      = Base || Witness[n_in]
    Base    = version u16 (= 1) || n_in u16 || TxIn[n_in] || n_out u16 || TxOut[n_out]
    TxIn    = prev_txid Hash32 || prev_index u32

    TxOut   = kind u8 || body
      kind 0  PAY          value u64 || commitment Hash32
      kind 1  DATA         len u8 (0..=80) || payload[len]
      kind 2  NAME_COMMIT  value u64 || commitment Hash32 || commit_hash Hash32
      kind 3  NAME         value u64 || commitment Hash32 || op u8 || name_len u8 || name[name_len]
                           || target Hash32 || salt [32] (only when op = 0)

    Witness = policy_len u16 || policy[policy_len] || branch u8
              || has_preimage u8 (0 or 1) || preimage [32] (only when has_preimage = 1)
              || n_auth u8 || Auth[n_auth]
    Auth    = key_index u8 || sighash_flag u8 || KeyBundle [2657] || ml_sig [4627] || slh_sig [29792]

    txid  = H("Qubiqoin/txid/v1",  Base)
    wtxid = H("Qubiqoin/wtxid/v1", Tx)

- `n_in >= 1`, `n_out >= 1`. No two inputs reference the same outpoint.
- `policy_len <= 4538`.
- Any other `kind`, `version` or `op` is invalid. Kinds 4-255 are reserved for
  upgrades and are rejected until an upgrade activates them (section 12).
- Serialized transaction size `<= 1,048,576` bytes.
- `value <= MAX_SUPPLY` for each output, and the sum of output values does not
  overflow and is `<= MAX_SUPPLY`.
- DATA outputs carry no value, are never added to the UTXO set and can never
  be spent.
- An output value of zero is valid in consensus. Discouraging dust is relay
  policy.
- `n_auth` is a `u8`; values other than the branch's `k` (so anything outside
  1 to 16) fail input validation.
- For kinds 0, 2 and 3, `commitment` is the policy commitment that controls
  the output.

There is no transaction-level lock time or sequence number. Time conditions
live in policies.

### 5.1 Input validation

For input `i` spending output `O` (created at height `c`) in a block at height
`h`:

1. `O` exists and is unspent: it is in the UTXO set, or it was created by an
   earlier transaction of the same block.
2. If `O` is a reward output: `h >= c + maturity`.
3. `H("Qubiqoin/policy/v1", witness.policy) == O.commitment` and the policy
   decodes canonically.
4. `witness.branch < n_branches`. Let `B` be that branch.
5. `has_preimage == 1` if and only if `B` has a hashlock, and the preimage
   satisfies it.
6. `B`'s `after_height`, `after_time` and `older` hold.
7. `n_auth == B.k` exactly. `key_index` values are strictly ascending and
   `< B.n`.
8. For each Auth: `KeyBundle.profile == 0x01`,
   `H("Qubiqoin/keybundle/v1", KeyBundle) == B.key_id[key_index]`,
   `sighash_flag` is valid (section 6.1), and `ValidAuth` holds for the message
   of section 6.3.

### 5.2 Value

    fee = sum(input values) - sum(output values)      (must not underflow)
    fee >= name_fee(tx)                               (section 9.4)

The whole fee enters the reward pool (section 10).

## 6. Signature hash

### 6.1 Flags

| Value | Meaning |
|---|---|
| `0x01` | ALL: commits to all inputs and all outputs |
| `0x02` | NONE: commits to all inputs, no outputs |
| `0x03` | SINGLE: commits to all inputs and the output with the same index |
| `0x81` | ALL \| ANYONECANPAY: commits to this input only, and all outputs |
| `0x82` | NONE \| ANYONECANPAY |
| `0x83` | SINGLE \| ANYONECANPAY |

Any other value is invalid. With SINGLE, an input index `i >= n_out` is
invalid. Wallets sign with ALL unless a protocol needs otherwise.

### 6.2 Message

`spent[j]` is the `TxOut` encoding of the output input `j` spends. A reward
output is encoded as a PAY output. ACP means bit `0x80` is set; `base` is the
low 7 bits.

    P =  DOMAIN
      || sighash_flag u8
      || version u16                                   (the transaction's version)
      || if not ACP:      H("Qubiqoin/sighash/prevouts/v1", TxIn[0] || .. || TxIn[n_in-1])
                       || H("Qubiqoin/sighash/spent/v1",    spent[0] || .. || spent[n_in-1])
      || if base = ALL:    H("Qubiqoin/sighash/outputs/v1", u16(n_out) || TxOut[0] || .. || TxOut[n_out-1])
      || if base = SINGLE: H("Qubiqoin/sighash/output/v1",  TxOut[i])
      || if ACP:           TxIn[i] || H("Qubiqoin/sighash/spent1/v1", spent[i])
         else:             u32(i)
      || commitment of the spent output [32]
      || branch u8

    M = H("Qubiqoin/sighash/v1", P)

### 6.3 Component message

    A = HP("Qubiqoin/auth/v1", M, key_id)

Both components of one participant sign the same `A`, each under its own
context string (section 3.2). `A` binds the network, the genesis, the
transaction intent under the chosen flag, the spent output and its policy, the
selected branch, and the participant's complete key bundle.

The hash-lock preimage is not signed.

Intended consequence of the ANYONECANPAY forms: they commit neither to the
input's index nor to the number of inputs, and `SINGLE | ANYONECANPAY` commits
to the bytes of `TxOut[i]` but not to its position. A signed input and its
output can therefore be placed at any common index of a larger transaction.
This is what makes the atomic sale of section 9.5 possible; a signer who uses
these flags accepts it.

## 7. Addresses

An address encodes a 32-byte policy commitment with Bech32m (BIP-350
checksum constant, BIP-173 character set):

    address = bech32m( hrp, [0] || convertbits(commitment, 8 -> 5, pad = true) )

The leading 5-bit value `0` is the program type "policy commitment". Other
values are invalid. Decoding requires lower case or upper case (not mixed), a
valid checksum, the expected HRP for the network, type `0`, exactly 32 payload
bytes and zero padding bits. The canonical form, which every encoder emits, is
lower case.

Addresses never appear in blocks: blocks carry commitments. This section is
the interoperability rule for wallets and services, kept here so there is one
definition.

A Q-ID name is written `name.q` and resolves to the `target` commitment of the
name's record while that record is **active** (section 9.2). A name in its
grace period does not resolve: its owner can still renew it, but nobody should
be paying to it.

## 8. Blocks

### 8.1 Header

    Header = version u32 || height u64 || prev Hash32 || mmr_root Hash32 || tx_root Hash32
             || witness_root Hash32 || share_root Hash32 || filter_hash Hash32
             || payout_digest Hash32 || miner Hash32 || timestamp u64 || difficulty u128 || nonce u64

Exactly 300 bytes.

    pow_hash   = H("Qubiqoin/header/pow", Header without the final nonce)
    block_hash = H("Qubiqoin/block", Header)

- `version & 0xFFFF == 1`. The upper 16 bits are signal bits (section 12) and
  are otherwise unconstrained.
- `miner` is the policy commitment that receives this header's reward credit.
  It is inside the proof-of-work input, so it cannot be changed after mining.
  Any 32 bytes are accepted.

### 8.2 Header validity

Given the parent and `history` = (timestamp, difficulty) of recent blocks
ending with the parent (the genesis block is a history entry like any other;
the rules read at most the last eleven entries):

1. `height == parent.height + 1` and `prev == block_hash(parent)`.
2. `timestamp > mtp`, where `mtp` is the median of the last
   `min(11, len(history))` timestamps (the upper median: sort ascending, take
   index `len / 2`); and

   2a. `timestamp >= parent.timestamp`.

   A miner whose clock is below `max(mtp + 1, parent.timestamp)` uses that
   value. Rule 2a does not make rule 2 redundant: equal timestamps are
   allowed by 2a, and rule 2 forces the timestamp forward by a second after
   at most six blocks. Without 2a, timestamps stamped below the parent's
   could make the difficulty of section 8.4 rise or fall at will.
3. `timestamp <= now + 300`. A block failing only this rule is "too early",
   not invalid, and is reconsidered later.
4. `difficulty == next_difficulty(history)` (section 8.4).
5. `mmr_root` equals the MMR root over all blocks from the genesis block
   (leaf 0) up to and including the parent (section 8.2.1).
6. KryptoHash: `verify(height, pow_hash, nonce, difficulty)`.

#### 8.2.1 Header MMR

A work-weighted Merkle mountain range, as upstream. A node is a pair
`(hash, work)`; work sums saturate at `2^128 - 1`.

    leaf(block)   = ( HP("Qubiqoin/mmr/leaf", block_hash, u128(difficulty)), work = difficulty )
    parent(l, r)  = ( HP("Qubiqoin/mmr/node", l.hash, r.hash, u128(l.work + r.work)), l.work + r.work )

In `parent(l, r)`, `l` is the subtree over the earlier blocks. Appending a
leaf merges equal-height peaks from the right (the existing peak is `l`, the
new node is `r`), so the peaks, left
to right, correspond to the set bits of the leaf count from high to low. The
peaks are bagged from right to left, starting with the rightmost peak as the
accumulator `acc`:

    acc = ( HP("Qubiqoin/mmr/bag", p.hash, acc.hash, u128(p.work + acc.work)), p.work + acc.work )

for each further peak `p` going left. With no leaves the bagged node is
`(0^32, 0)`.

    mmr_root = HP("Qubiqoin/mmr/root", acc.hash, u128(acc.work), u64(leaf count))

### 8.3 Proof of work

KryptoHash v1, unchanged from upstream: epoch length 16,384 blocks;
STANDARD parameters: cache `2^18` items (16 MiB), dataset 2 GiB growing 4 MiB
per epoch to a cap of 12 GiB; DEVNET parameters: cache `2^12` items, dataset
8 MiB growing 1 MiB to 32 MiB. 64 accesses, 64 dataset parents, 3 cache rounds.

    epoch      = height / 16,384                      (integer division)
    epoch_seed = HP("KryptoHash/v1/epoch-seed", chain_seed, u64(epoch))
    chain_seed = block_hash(genesis)

The input to KryptoHash is the 32-byte `pow_hash` of section 8.1 together with
the 64-bit nonce. (The implementation's `Verifier` has a function of the same
name that returns the KryptoHash *output*; in this document `pow_hash` always
means the input digest.) The algorithm itself is defined by the reference
implementation in `crates/qubiqoin-pow`, which is the upstream code unchanged,
and by the vectors in `docs/spec/vectors/kryptohash.json`, which were produced
by the upstream implementation and are reproduced by ours on CPU, CUDA and
OpenCL.

A hash is valid for difficulty `d` iff `hash * d < 2^256`, the 32 hash bytes
read as a little-endian 256-bit integer.

### 8.4 Difficulty

A relative exponential moving average with target spacing `T = 60` and
averaging constant `N = 60`, retargeted every block.

`history` holds (timestamp, difficulty) of the blocks before the one being
validated, oldest first, ending with the parent; the genesis block is an
entry like any other. Only its last two entries are used.

- If `history` has fewer than 3 entries (blocks 1 and 2), the difficulty is
  the network's initial difficulty.
- Otherwise let `D` be the parent's difficulty and
  `s = parent.timestamp - grandparent.timestamp`, where the grandparent is
  the entry before the parent. By rule 2a of 8.2, `s >= 0` on a valid chain;
  a history with `s < 0` is invalid and an implementation must reject it
  rather than wrap. Then

      next = ceil( D * 3600 / (3540 + s) )

  limited to the range `[F, 2^128 - 1]`, where `F = MIN_INITIAL_DIFFICULTY`
  (1,000,000, section 2) if the network's initial difficulty is at least
  `MIN_INITIAL_DIFFICULTY`, and `F = 1` otherwise. By section 2 that is
  1,000,000 on mainnet and testnet and 1 on devnet.

`ceil` is the exact quotient rounded up. `D * 3600` can need 140 bits and
`3540 + s` 65 bits. In 128-bit arithmetic: let `den = 3540 + s` (computed
in at least 65 bits), `q = D / den` and `r = D mod den` (integer division);
`tail = ceil(r * 3600 / den)`, where `r * 3600 < 2^77` and `tail <= 3600`;
if `q > (2^128 - 1 - tail) / 3600` (integer division) the result is
`2^128 - 1`; otherwise it is `max(F, q * 3600 + tail)`.

There is no other case: no window, no clamp, no saturating sum. Neither the
genesis timestamp nor (except through `F`) the initial difficulty is read
after block 2. `3600 = N * T` and `3540 = (N - 1) * T`.

Properties (not normative): a solve time of 60 leaves the difficulty
unchanged; 0 raises it by 1/59; 3,660 halves it; the largest rise per block
is the factor 3600/3540; there is no largest fall, but one block lowers the
difficulty only in proportion to its own solve time. Rounding up means no
difficulty is a trap: 1 rises to 2 after a solve time under 60. Test
vectors: `docs/spec/vectors/ref-difficulty.json`.

**The floor.** A floor below a network's minimum initial difficulty would
let the difficulty fall back into the range where shares are nearly free
(section 2, audit finding QBQ-C-6), so a network that starts at or above
`MIN_INITIAL_DIFFICULTY` never goes below it. The floor binds only while the
whole network's hashrate is below about 16,700 hashes per second
(1,000,000 / 60); the chain then runs slow instead of cheap. It does not
hinder recovery after a stall: the rule's fall per block is unchanged above
the floor, and from the floor a block found in under 60 seconds raises the
difficulty again. Devnet, which must be minable in milliseconds at its
initial difficulty of 200 and is exempt from the bound of section 2, keeps
the floor 1.

**What changed and why.** Until decision 0004 this section was upstream's
LWMA-1 (a window of 90 solve times made strictly increasing, each clamped at
360 seconds, a floor `n*n*T/20` on the weighted sum), and section 8.2 had
no rule 2a. Audit finding QBQ-C-2 showed that a miner with several times
everybody else's hashrate could stamp its blocks "median plus one", make
each count as solved in one second, and raise the difficulty far beyond the
hashrate, while the clamp kept the chain slow for many hours after the miner
left. Under this rule and rule 2a the same attack in the audit's model
raises the difficulty to 1.19 times what true timestamps give (LWMA-1:
6.01 times). See `docs/decisions/0004-difficulty-adjustment.md` and
`docs/research/difficulty-adjustment.md`. The genesis commitment (section
13) names the rule, so the change gave every network a new genesis hash and
`DOMAIN` (section 2).

### 8.5 Body

    Block = Header || u32 n_shares || Header[n_shares] || u32 n_txs || ( u32 len || Tx )[n_txs]

- Serialized block size `<= 4,194,304` bytes (4 MiB), everything included.
  There is no witness discount: a byte is a byte.
- `n_shares <= 256`. Shares are strictly ascending by `block_hash`.
- `tx_root` and `witness_root` are Merkle roots over the transactions' `txid`s
  and `wtxid`s respectively:
  - no leaves: `H(T + "/empty", "")`;
  - otherwise combine pairs left to right with `HP(T + "/node", l, r)`; an
    unpaired last node is promoted unchanged, never duplicated; repeat to one
    node `r`; root = `HP(T, r, u64(leaf count))`;
  - `T = "Qubiqoin/txroot"` for `tx_root`, `"Qubiqoin/witnessroot"` for
    `witness_root`.
- `share_root = H("Qubiqoin/shares", u32(n_shares) || block_hash(share_0) || ..)`.
- `payout_digest = H("Qubiqoin/payouts", u32(n) || (owner Hash32 || value u64)*)`.
- `filter_hash = H("Qubiqoin/filter/v1", filter)` (section 11).

In the body, `len` is exactly the length of the transaction that follows and
at most 1,048,576. `share_root` covers the share headers of the body only; the
block's own header is not, and cannot be, among them.

**Why these commitments are unambiguous.** No inner node can stand for a leaf
or a leaf for an inner node, and no two lists have one root:

- In `tx_root` and `witness_root` there are four kinds of value and each has
  a tag of its own: a leaf is a `txid` (`H("Qubiqoin/txid/v1", Base)`) or a
  `wtxid`, an inner node is `HP(T + "/node", l, r)`, the root is
  `HP(T, r, u64(leaf count))`, and the root of no leaves is
  `H(T + "/empty", "")`. `H` and `HP` prefix the tag with its length, so no
  tag is a prefix of another, and a value of one kind equals a value of
  another kind only through a SHA3-256 collision. In particular a
  transaction whose `Base` is 64 bytes long (one input and a DATA output of
  20 bytes, for example) does not hash like an inner node over its two
  halves, and an inner node is not the `txid` of any transaction.
- The leaves are not hashed again under a leaf tag. That is safe because the
  root commits to the leaf count and the count fixes the shape of the tree:
  the number of levels, which nodes are promoted, and so the length and the
  sides of the path of every index. With different counts the roots differ
  in their last step. With the same count, equal roots force equal nodes at
  every position, down to the leaves. An unpaired node is promoted, never
  duplicated, so a list with its last element repeated is a list with one
  more leaf and has another root.
- A verifier of an inclusion proof MUST therefore take the shape of the path
  from the leaf count and the index, MUST compute the root with that count,
  and, when it is shown a transaction, MUST compute the leaf from the
  transaction's bytes itself. A verifier that accepted a path of any length
  for a bare 32-byte value would accept an inner node as a leaf; that would
  be a defect of the verifier, not of the root.
- `share_root` and `payout_digest` are not trees. Each is one hash over a
  count followed by elements of a fixed size (32 and 40 bytes), which is an
  injective encoding: there are no inner nodes, and another list, a repeated
  last element included, has another count or other bytes.
- In the header MMR (8.2.1) a leaf, an inner node, a bagging step and the
  root each have a tag of their own; a leaf binds the block hash and its
  difficulty, every node above it binds the work beneath it, and the root
  binds the leaf count, which fixes the peaks and the path of every leaf.

Transactions are applied in order. A transaction may spend outputs created by
an earlier transaction in the same block.

### 8.6 Shares

As upstream, with one changed constant: the inclusion window is 4 blocks
where upstream has 32 (decision 0002; a long window lets a miner time the
release of its shares against the public pool balance). A share `s` credited
by a block at height `h` with parent hash `p` and difficulty `d`:

- `s.version & 0xFFFF == 1`; `1 <= s.height <= h`; `s.height + 4 > h`.
- Not credited before on this chain, and not the block's own header.
- If `s.height == h`: `s.prev == p` and `s.difficulty == d`.
- Otherwise: `s.prev` is the main-chain block at `s.height - 1`, `s` is not
  itself the main-chain block at `s.height`, and `s.difficulty` equals the
  difficulty the main-chain block at `s.height` had.
- `verify(s.height, pow_hash(s), s.nonce, max(1, s.difficulty / 32))`.
- Weight of the share = `s.difficulty`.

For the reward calculation the block's own header counts as one more share
with weight `d`, credited to `header.miner`. The order of credits is: the
block's own header first, then the body's shares in body order.

## 9. Q-ID names

Q-ID is part of consensus. It is not a token and not a contract.

### 9.1 Names

A name is 3 to 32 bytes from `a-z`, `0-9` and `-`; the first and last byte are
not `-`; `--` does not occur. Nothing else is a name: no upper case, no
Unicode, no dots. The displayed form appends `.q`.

Names that differ in one byte are different names, however alike they look.
The character set leaves no room for non-ASCII look-alikes, upper case,
punycode (it needs `--`) or invisible characters, but ASCII has look-alikes
of its own: `paypal` and `paypa1`, `google` and `g00gle`, `microsoft` and
`rnicrosoft`, `vv-bank` and `w-bank` are pairs of distinct valid names, each
of which anyone can register (audit finding QBQ-C-5). Consensus does nothing
about this and cannot: which names look alike depends on the typeface and
on the reader. It is the wallet's task. A wallet MUST:

- before a payment to a name is signed, show the name together with the
  full address it resolves to, and sign for that address, never for the
  name;
- warn when the user pays a name for the first time, and when the target or
  the owner of the name changed recently;
- show names in a typeface in which `l`, `1` and `I`, `0` and `o`, and `rn`
  and `m` can be told apart;
- when a name the user enters differs from a name in the address book or in
  the payment history only by such look-alike characters, say so and show
  both names before anything is signed.

### 9.2 State

For every name the chain state holds at most one record:
`{ outpoint, expiry, registered }`. A record is **live** at height `h` when
`h <= expiry + GRACE`. It is **active** when `h <= expiry`.

`name_op`: `0 = REGISTER`, `1 = UPDATE`, `2 = RENEW`.

A transaction contains at most one NAME output and spends at most one output
that is the outpoint of a live record.

### 9.3 Operations in a block at height h

**Commit.** A NAME_COMMIT output is an ordinary spendable output that also
publishes `commit_hash`, the pre-commitment of one registration:

    commit_hash = HP("Qubiqoin/qid/commit/v1", name, salt, owner, target, committer)

    name       the name to be registered (its bytes, without ".q")
    salt       32 bytes the registrant chooses at random for this commitment
    owner      the `commitment` of the future NAME output: the policy that will own the name
    target     the `target` of the future NAME output: what the name will resolve to
    committer  the `commitment` of this NAME_COMMIT output: the policy that controls it

`owner`, `target` and `committer` are 32 bytes each and may be equal or
different. Nothing is checked when the output is created, because nothing is
revealed: a NAME_COMMIT output with any other 32 bytes is a valid output that
can never register a name.

**REGISTER.** A NAME output with `op = 0` is valid when all hold:

- `h >= QID_OPEN_HEIGHT`;
- the name is well formed and has no live record;
- at least one input of the transaction spends a NAME_COMMIT output `C`
  created at height `c` with `COMMIT_MIN <= h - c <= COMMIT_MAX` and
  `C.commit_hash == HP("Qubiqoin/qid/commit/v1", name, salt, commitment, target, C.commitment)`
  where `name`, `salt`, `commitment` and `target` are those of the NAME
  output and `C.commitment` is the controlling commitment of that
  NAME_COMMIT output (other inputs, including other NAME_COMMIT outputs,
  are unconstrained);
- the transaction does not spend a live record.

Result: record `{ this output, expiry = h + PERIOD, registered = h }`.

*What the pre-commitment binds, and why.* It binds everything the registrant
chooses about the registration, and the output that carries it:

- `name` and `salt`: the commitment hides the name until the registration,
  and nobody can register another name with it.
- `owner`: a revealed registration cannot be repeated for another owner.
- `target`: it cannot be repeated with another target either. Without this
  the owner would be the registrant and the name would resolve to an address
  chosen by whoever completed the registration.
- `committer`: the 32 bytes of `commit_hash` are public as soon as the
  commitment is broadcast and anyone can write them into an output of their
  own. Such a copy matches the rule only if its controlling commitment is
  the registrant's `committer`, and then only that policy can spend it. So a
  pre-commitment can be used by nobody but the policy that made it.

The `value` of the NAME output is not bound. It is the registrant's own
money under the owner's policy and no other party can set it. The NAME_COMMIT
output's controlling commitment need not be the future owner's: a wallet may
commit from one key for a name that another policy will own.

*What a third party can still do.* The cases that were examined:

- Copy the commitment. A copy under the copier's own commitment is an
  ordinary coin of the copier and matches no registration. A copy under the
  registrant's `committer` is a gift to the registrant.
- Get the registrant's registration mined first, or pay for it: not
  possible, the registration must spend an output only `committer` controls.
  (With `owner` and `target` bound but not `committer`, a copier could have
  had the identical registration mined at its own expense. That harms nobody
  directly, but it invalidates the registrant's own transaction together
  with anything else that transaction does, and it lets a registration the
  registrant revealed and then gave up be forced through. Binding
  `committer` removes the whole case and costs nothing: the value is read
  from the spent output and a wallet has nothing more to remember.)
- Fees and timing: a third party cannot make the registrant pay more, and
  cannot move the height of the registration, which fixes the expiry.
  What remains is what any transaction is exposed to: miners may leave it
  out, and a commitment that is not registered within COMMIT_MAX blocks is
  an ordinary coin again.
- A reorganization. If the block holding the NAME_COMMIT is removed after
  the registration was revealed, the name is public and everybody starts
  again: the registrant's commitment can be mined again, anyone else can
  commit to the same name, and after COMMIT_MIN blocks the first
  registration mined wins. A registration is valid only when its commitment
  is COMMIT_MIN blocks deep, so this needs a reorganization of at least
  COMMIT_MIN blocks (6 on mainnet). That is what COMMIT_MIN is for, and no
  choice of what the hash binds changes it. A wallet MUST NOT hand a
  registration to anyone before it can be in the next block.
- After the name has lapsed (expiry and grace over), `name`, `salt`,
  `owner` and `target` of the old registration are long public. Nobody but
  the old `committer` can use them again; everyone else registers the lapsed
  name like any free name, with a commitment and a salt of their own.
- On another network. `commit_hash` does not contain `DOMAIN`. A preimage
  revealed on one network is useless to third parties on another for the
  same reason, and the registration itself is signed for one network.

What no commit-and-reveal scheme prevents: a majority of the hashrate that
sees a registration can keep it out of blocks for COMMIT_MIN blocks and
register the name itself.

*What a wallet must do.* Choose owner and target before committing and store
them with the salt; use a fresh random salt for every commitment; register
with exactly the committed owner and target, and refuse any other target
before anything is signed (a change of target after the registration is an
UPDATE); treat NAME_COMMIT outputs it did not make as coins.

*What changed and why.* Until 2026-12-04 this draft bound only the name, the
salt and the owner, `HP("Qubiqoin/qid/commit/v1", name, salt, commitment)`,
and stated that the target was not bound. The security audit of that date
(finding QBQ-C-1, `docs/audit/2026-12-04-core-and-crypto.md`) showed that
anyone could copy the 32 bytes of a pending commitment into a NAME_COMMIT
output of their own and, once the registrant revealed name and salt,
register the name for the registrant with a target of the copier's choosing:
the registrant owned the name and payments to it went to the copier. The
parts `target` and `committer` were added. The tag was kept and no genesis
commitment changed, because no network has launched and a hash over five
parts never equals a hash over three (decision 0003).

**UPDATE** (change target and/or owner; this is also how a name is transferred
or sold). A NAME output with `op = 1` is valid when the transaction spends the
outpoint of this name's record, the record is active, and the name is
identical. Result: the record's outpoint becomes this output; expiry and
registered height are unchanged.

**RENEW.** A NAME output with `op = 2` is valid when the transaction spends
the outpoint of this name's record, the record is live, the name is identical,
and `new_expiry - h <= 2 * PERIOD` where
`new_expiry = max(expiry, h) + PERIOD`. Owner and target may also change.
Result: the record's outpoint becomes this output, `expiry = new_expiry`,
registered height unchanged.

A record that is no longer live has no effect on any rule. Whether an
implementation deletes it or keeps it until the name is registered again is
not observable.

**Spending a record.** If a transaction spends the outpoint of a live record
it MUST contain a NAME output for the same name with `op = 1` or `op = 2`
satisfying the rules above. A NAME output whose record is no longer live, or
that is no longer the record's outpoint, is an ordinary coin output and may be
spent freely.

A NAME output with `op` 1 or 2 without the matching spent record is invalid.

Because the record's outpoint must be spent, every update, renewal and
transfer is authorized by the owner's policy with PQ-DUAL-v1 like any other
spend. There is no other authority over names.

### 9.4 Fees

    name_fee(tx) = 0                         if the tx has no NAME output with op 0 or 2
                 = 50 QBQ                    name length 3
                 = 10 QBQ                    name length 4
                 =  1 QBQ                    name length 5 or more

for both REGISTER and RENEW. The fee is part of the transaction fee and so
goes to the reward pool. Q-ID creates no coins.

### 9.5 Atomic sale

A sale is one transaction: the seller's input spends the name record, one
output pays the seller, the NAME output (`op = 1`) names the buyer as owner.
A seller can sign their input with `SINGLE | ANYONECANPAY`, committing only to
the output that pays them; a buyer who adds funds and the NAME output completes
it. Either the whole transaction is in a block or none of it is.

Such a signed offer has no expiry of its own. It stays usable until the
record's outpoint is spent, so a seller withdraws an offer by spending the
record (for example an UPDATE to themselves), which costs an ordinary
transaction fee. Expiry shown in a market listing is relay policy, not
consensus.

**An open offer can be completed by anyone who sees it** (audit finding
QBQ-C-4). The seller's `SINGLE | ANYONECANPAY` signature covers the seller's
input and the output that pays the seller, and nothing else (section 6.3).
It names no buyer. The completed transaction carries that signature in the
open, so anyone who sees it, in the mempool or as a miner, can take the
seller's input, output and witness, add funds and a NAME output of their
own, and have that transaction mined instead of the first buyer's. The
seller is paid the signed output in full either way. The first buyer's
transaction becomes invalid, the first buyer's coins stay where they were,
and the name goes to the other party. This follows from the construction;
no rule of consensus prevents it and none is meant to.

A wallet MUST tell

- the seller, before the offer is signed: that the offer is open; that
  whoever completes it first gets the name, for exactly this price paid to
  exactly this address; that it cannot be addressed to one buyer; and that
  every copy of it stays usable until the seller spends the record;
- the buyer, before the completion is signed: that the purchase is final
  only when it is confirmed; that until then anyone who sees the
  transaction can complete the same offer and get the name instead; that in
  this case the buyer pays nothing and gets nothing; and that the name is
  not the buyer's, and nothing should be paid or promised outside this
  transaction, before the confirmation.

**Sale to a chosen buyer.** Two rounds, no consensus change:

1. The buyer builds the whole transaction: the name record as an input, the
   output that pays the seller the agreed price, the NAME output (`op = 1`)
   that names the buyer as owner, the buyer's funding inputs and change.
   The buyer signs the funding inputs with ALL and gives the partly signed
   transaction to the seller.
2. The seller checks that the transaction spends the record and nothing else
   of the seller's, pays the agreed price to an address of the seller, and
   contains exactly one NAME output, an UPDATE of this name; then signs the
   record input with ALL and broadcasts.

Every signature now commits to all inputs and all outputs. Nobody can put
another buyer, another price or another destination into the transaction,
and neither the buyer's coins nor the name can move without the other. The
buyer's signatures are worth nothing without the seller's, so the seller
decides whether the sale happens; until the transaction is confirmed the
buyer withdraws by spending one of the funding inputs. The price of choosing
the buyer is a round trip between the two parties, which an open offer does
not need.

### 9.6 What a header does not commit

Headers commit to transactions, witnesses, shares, payouts and the compact
filter, not to the UTXO set or the name table. A client that does not
validate blocks cannot check a server's bare statement "this output is
unspent" or "this is the current record of that name"; it establishes these
by inclusion proofs and by scanning later filters (see
`docs/spec/light-client.md`), and must show which level of verification it
reached.

## 10. Rewards and supply

    subsidy(0) = 0
    subsidy(h) = 0                                   if (h - 1) / 2,100,000 >= 64
               = 500,000,000 >> ((h - 1) / 2,100,000) otherwise

Total issuance is 2,099,999,972,700,000 qubit (20,999,999.727 QBQ). The last
non-zero subsidy is at height 60,900,000.

Per block, exactly as upstream (`reward::apply`, `mul_div` bit for bit):

1. `pool += subsidy(h) + sum(fees)`.
2. For each credited share (own header first) with weight `w`:
   `c = mul_div(pool, min(w, 4*d), 8*32*d)` with `d = max(1, difficulty)`.
3. If the credits sum to more than `pool`, each becomes
   `mul_div(pool, c, total)`.
4. Credits are assigned in order, each capped by what remains of the pool, and
   added to the account of the share's `miner` commitment. An account records
   the height of its first credit since its last payout (`since`). A credit
   of zero changes nothing: it creates no account and sets no `since`.
5. If `h >= payout_interval`: the due accounts are selected from the state
   **before** this block's credits: those with
   `since <= h - payout_interval`, ordered by `(since, owner)` with `owner`
   compared as bytes, at most 64. Each selected account is paid its balance
   **after** this block's credits and removed. So a credit earned in the
   block that pays an account is included in that payment, and an account
   created by this block is never paid by this block. The payouts keep this
   order in `payout_digest` and in the numbering of 10.1.

`mul_div(a: u64, b: u128, c: u128)`: return 0 if `c == 0`; while
`b >= 2^63` or `c >= 2^63` shift both right by one; return 0 if `c == 0`;
return `a * b / c` in 128-bit arithmetic.

### 10.1 Reward outputs

Payout number `j` (counted from zero) of the block at height `h` with parent
hash `p` creates the output:

    outpoint = ( HP("Qubiqoin/payout/v1", p, u64(h)), j )
    output   = PAY { value, commitment = owner }

flagged as a reward output created at height `h`. It can be spent from height
`h + maturity`, under its commitment's policy with PQ-DUAL-v1, like any other
output. Including the parent hash makes the outpoint differ between blocks
with different parents. Two competing blocks on the **same** parent use the
same payout outpoints; only one of them can be on a chain, so an outpoint is
never created twice within a chain. Their payout values may differ, because
each block credits its own shares. A spend signed on one branch is valid on
the other only if the spent output is identical there, since the signed
message commits to the spent output's value and commitment (section 6.2).

The payout list is not part of the block body: it is recomputed by every
validator and committed by `payout_digest`. A client that is handed the list
by a server checks it against that digest.

There is no coinbase transaction and no miner signature in mining.

### 10.2 Supply invariant

After every block:

    issued(h) = pool + sum(account balances) + sum(values of all unspent outputs)

where `issued(h) = sum of subsidy(1..h)`. Unspent outputs include immature
reward outputs, NAME_COMMIT and NAME outputs. DATA outputs have no value, so
nothing is ever burned by consensus.

## 11. Compact block filter

One filter per block, committed by `filter_hash`, so light clients can find
their outputs without telling a server which addresses they own.

Elements (each 32 bytes), duplicates removed:

- the `commitment` of every output spent by the block's transactions;
- the `commitment` of every PAY, NAME_COMMIT and NAME output created;
- the `owner` commitment of every payout of the block;
- for every NAME output **created** by the block: its `target`, and
  `H("Qubiqoin/qid/name/v1", name)`. (A spent NAME output contributes only its
  `commitment`, by the first rule.)

Construction (Golomb-coded set as in BIP-158, with these parameters):

    k      = first 16 bytes of HP("Qubiqoin/filter/key/v1", prev, u64(height))
             used as the SipHash key  k0 = LE64(k[0..8]),  k1 = LE64(k[8..16])
    N      = number of distinct elements
    P = 19,  M = 784,931,  F = N * M
    value  = ( SipHash-2-4(k, element) * F ) >> 64        (128-bit product)
    filter = u32(N) || Golomb-Rice coding with parameter P of the ascending
             differences of the sorted values, bits written most significant
             first, final byte padded with zero bits

The first coded difference is the first sorted value itself. Two distinct
elements that map to the same value are both coded (the second as a
difference of zero) and `N` still counts both. With `N = 0` the filter is
`u32(0)`. The key depends only on the parent hash and the height, never on
the block's own hash.

## 12. Upgrades

- The upper 16 bits of `header.version` are signal bits. No deployment is
  defined at genesis, so validation ignores them.
- A future change is specified with a signal bit, a start height, a window and
  a threshold of signalling blocks. It activates only when miners signal it.
  No key held by anyone can activate, block or alter a rule.
- Output kinds 4-255, transaction versions other than 1, policy versions other
  than 1 and key profiles other than `0x01` are invalid until an upgrade
  defines them. An unknown value never passes by default.
- Existing outputs keep the conditions they were created with. Moving to a
  future signature profile is done by spending to a new policy.

## 13. Genesis

`genesis.prev` commits to the consensus parameters, so a chain with a
different rule has a different genesis. Numeric parameters are committed by
value; fixed algorithms and their internal constants (the KryptoHash
parameter sets and epoch length, the filter's P and M, the hash and signature
algorithms) are committed by the versioned names in the final string and in
`pow_parameters`. The parts, in order (38 parts):

    genesis.prev = HP("Qubiqoin/genesis/v1",
        chain_id,                         ASCII bytes
        message,                          UTF-8 bytes (section 2)
        anchor,                           see below
        u8(network id),                   1, 2 or 3
        pow_parameters,                   ASCII "STANDARD" or "DEVNET"
        u128(initial_difficulty),
        u64(500,000,000),                 initial subsidy
        u64(2,100,000),                   halving interval
        u64(MAX_SUPPLY),
        u64(maturity),
        u64(payout_interval),
        u128(32),                         share ratio
        u64(4),                           share window
        u128(8),                          pool spread
        u128(4),                          maximum share weight
        u64(256),                         shares per block
        u64(64),                          payouts per block
        u64(60),                          target spacing
        u64(60),                          averaging constant N (8.4)
        u128(1,000,000),                  MIN_INITIAL_DIFFICULTY (2, 8.4)
        u64(11),                          median-time window
        u64(300),                         maximum future drift
        u64(4,194,304),                   block bytes
        u64(1,048,576),                   transaction bytes
        u64(8),                           branches per policy
        u64(16),                          keys per branch
        u64(80),                          DATA payload bytes
        u64(QID_OPEN_HEIGHT),
        u64(COMMIT_MIN),
        u64(COMMIT_MAX),
        u64(PERIOD),
        u64(GRACE),
        u64(3),                           minimum name length
        u64(32),                          maximum name length
        u64(5,000,000,000),               name fee, length 3
        u64(1,000,000,000),               name fee, length 4
        u64(100,000,000),                 name fee, length 5 and more
        "KryptoHash-v1|PQ-DUAL-v1:ML-DSA-87+SLH-DSA-SHAKE-256s|Policy-v1|Sighash-v1|EMA-60|Shares-v1|QID-v1|Filter-v1")

`EMA-60` names the difficulty rule of section 8.4 with timestamp rule 2a of
section 8.2 (decision 0004); until then the string had `LWMA-90` and the
part after the target spacing was the LWMA window `u64(90)`, and
`MIN_INITIAL_DIFFICULTY` was not a part.

`anchor` is `u64(bitcoin_height)` followed by the Bitcoin block hash as 64
lower-case hexadecimal ASCII characters in the usual display order (as block
explorers show it), or the empty string on networks without an anchor.

The genesis header has `version = 1`, `height = 0`, `prev = genesis.prev`,
`mmr_root` of the empty MMR, `tx_root` and `witness_root` of no leaves,
`share_root` of no shares, `filter_hash` of the filter `u32(0)` (its key is
not needed because there are no elements), `payout_digest` of no payouts,
`miner = 0^32`, `nonce = 0`, the network's genesis time and initial
difficulty. It has no shares and no transactions, its proof of work is not
checked, and it creates no coins.

## 14. Limits summary *(frozen at genesis)*

| Limit | Value |
|---|---:|
| Block bytes | 4,194,304 |
| Transaction bytes | 1,048,576 |
| Policy bytes | 4,538 |
| Branches per policy | 8 |
| Keys per branch | 16 |
| Shares per block | 256 |
| Payouts per block | 64 |
| DATA payload bytes | 80 |
| Name length | 3-32 |

Every participant authorization occupies exactly 37,078 bytes of witness, so
the block size limit alone bounds signature verification to at most 113 pair
verifications per block (measured with ordinary single-owner payments, each
with its own inputs and outputs: 112 fit and the 113th does not). No separate
signature-operation budget exists or is needed.
