# QUBIQOIN consensus specification, version 1

Status: **DRAFT, not frozen.** This is the normative description of what a
valid QUBIQOIN block is. Where this text and the implementation disagree, that
is a bug to be reported, not something to resolve by convenience. Numbers
marked *(frozen at genesis)* become immutable when the genesis block is built.

Derived from Genoryn Krypton. Proof of work, share rewards, emission,
difficulty and the header MMR follow the upstream rules exactly, with one
changed constant (the share inclusion window, section 8.6); the upstream
shielded transaction system is replaced by the transparent one defined here.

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
  invalid, with three exceptions kept from upstream where the result
  saturates instead: the LWMA sums and products (8.4), the `4*d` and
  `8*32*d` products of the reward rule (10), and MMR work sums (8.2). These
  can only matter at difficulties far beyond anything reachable (the LWMA
  products saturate from roughly `2^109`).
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
| initial difficulty | set at freeze | 20,000,000 | 200 |
| genesis time (Unix seconds) | set at freeze | 1,796,342,400 | 1,796,342,400 |
| Bitcoin anchor | set at freeze | none | none |

Mainnet's initial difficulty, genesis time and Bitcoin anchor are set when
genesis is frozen; until then no mainnet genesis exists and software must
refuse to run mainnet. The initial difficulty is at least 1. There is no
checkpoint at launch.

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
ending with the parent (the genesis block is a history entry like any other):

1. `height == parent.height + 1` and `prev == block_hash(parent)`.
2. `timestamp > mtp`, where `mtp` is the median of the last
   `min(11, len(history))` timestamps (the upper median: sort ascending, take
   index `len / 2`).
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

LWMA-1, unchanged from upstream: target spacing `T = 60`, window `N = 90`,
minimum difficulty 1. With fewer than 7 history entries the difficulty is the
network's initial difficulty. Otherwise take the last `n + 1` entries,
`n = min(len - 1, 90)`, numbered `0..n` from oldest to newest (a longer
history is allowed; only these are used):

- timestamps are made strictly increasing: `t_i = max(t_i, t_{i-1} + 1)` for
  `i = 1..n`. If `t_{i-1} + 1` overflows `u64` the history is invalid; an
  implementation must reject it rather than wrap or panic. This cannot
  happen on a valid chain, because rule 3 of 8.2 keeps every timestamp near
  the wall clock;
- `solve_i = min(t_i - t_{i-1}, 360)` for `i = 1..n`;
- `weighted = max( sum over i = 1..n of solve_i * i, n*n*T/20, 1 )`;
- `sum_d = sum over i = 1..n of difficulty_i` (entry 0 contributes only its
  timestamp);
- `next = max(1, sum_d * T * (n + 1) / (2 * weighted))`,

in integer arithmetic, with the sum and the two multiplications saturating at
`2^128 - 1`, exactly as upstream.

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

### 9.2 State

For every name the chain state holds at most one record:
`{ outpoint, expiry, registered }`. A record is **live** at height `h` when
`h <= expiry + GRACE`. It is **active** when `h <= expiry`.

`name_op`: `0 = REGISTER`, `1 = UPDATE`, `2 = RENEW`.

A transaction contains at most one NAME output and spends at most one output
that is the outpoint of a live record.

### 9.3 Operations in a block at height h

**Commit.** A NAME_COMMIT output is an ordinary spendable output that also
publishes `commit_hash`.

**REGISTER.** A NAME output with `op = 0` is valid when all hold:

- `h >= QID_OPEN_HEIGHT`;
- the name is well formed and has no live record;
- at least one input of the transaction spends a NAME_COMMIT output created
  at height `c` with `COMMIT_MIN <= h - c <= COMMIT_MAX` and
  `commit_hash == HP("Qubiqoin/qid/commit/v1", name, salt, commitment)`
  where `salt` and `commitment` are those of the NAME output (other inputs,
  including other NAME_COMMIT outputs, are unconstrained);
- the transaction does not spend a live record.

Result: record `{ this output, expiry = h + PERIOD, registered = h }`.
Binding the owner's commitment into the pre-commitment means a revealed
registration cannot be replayed for a different owner. The pre-commitment
does not bind `target`, which is chosen at registration, and the NAME_COMMIT
output's own controlling `commitment` need not be the future owner's.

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
`pow_parameters`. The parts, in order (37 parts):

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
        u64(90),                          LWMA window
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
        "KryptoHash-v1|PQ-DUAL-v1:ML-DSA-87+SLH-DSA-SHAKE-256s|Policy-v1|Sighash-v1|LWMA-90|Shares-v1|QID-v1|Filter-v1")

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
