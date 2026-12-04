# PSQT: partially signed QUBIQOIN transaction, version 1

Status: **DRAFT.** A PSQT carries an unsigned transaction and everything a
signer needs to decide and to sign without access to the chain. It is how
transactions move between a watch-only wallet and an offline signer, between
the participants of a multisig, and between the two sides of a name sale.
It is not consensus.

Implementation: `crates/qubiqoin-wallet-core` (`psqt.rs`, `transfer.rs`, and
the signing engine in `wallet.rs`).

## 1. What a PSQT holds

- `DOMAIN` of the network (`consensus-v1.md`, section 2). A PSQT is bound to
  one network and one genesis; a wallet of another network refuses it.
- The transaction without witnesses.
- Per input:
  - the output it spends, in full (so the signer sees value and commitment),
    the height of the block that created it and whether it is a reward
    output (needed for relative locks and maturity);
  - the signature hash flag signers are asked to use;
  - the policy of the spent output, or nothing while it is not known;
  - the chosen branch;
  - the hash-lock preimage, once known;
  - derivation hints: which key of the branch is which key of a signer;
  - the authorizations collected so far, **per key index, with the two
    signature components stored separately**.
- Per output: an optional derivation hint saying "this pays the single-owner
  address of that key of yours" (change, or a payment to oneself).

### 1.1 Both components

A PQ-DUAL-v1 authorization is an ML-DSA-87 signature **and** an
SLH-DSA-SHAKE-256s signature over the same message. A PSQT records each
participant as

    key_index, sighash_flag, KeyBundle, ml_sig?, slh_sig?

and a participant is **complete** only when both signatures are present and
verify together. A participant with one component is not complete, cannot be
counted towards the threshold, and a PSQT with such a participant where a
complete one is needed cannot be finalized. There is no state in which one
component stands in for an authorization. (A lone component cannot be
checked at all: verification exists only for the pair.)

## 2. Encoding

All integers little-endian. A decoder rejects truncation, trailing bytes,
any length outside its bound, any flag byte other than 0 or 1 and any
unknown version. There is exactly one encoding of a PSQT. At most 4 MiB.

    PSQT   = "psqt" || 0xff || version u8 (= 1) || DOMAIN [32]
             || base_len u32 || Base                      (consensus section 5; at most 1,048,576 bytes)
             || Input[n_in] || Output[n_out]

    Input  = spent_len u16 || spent (a TxOut)
             || spent_height u64 || reward u8 (0 or 1)
             || sighash u8                                 (one of the six flags of consensus 6.1)
             || policy_len u16 (<= 4538) || policy
             || branch u8
             || has_preimage u8 || preimage [32]
             || n_hints u8 (<= 16) || ( key_index u8 || Path )[n_hints]
             || n_auths u8 (<= 16) || PartialAuth[n_auths]

    PartialAuth = key_index u8 || sighash_flag u8 || KeyBundle [2657]
                  || has_ml u8  || ml_sig [4627]
                  || has_slh u8 || slh_sig [29792]

    Output = has_hint u8 || Path
    Path   = account u32 || purpose u8 || index u32       (wallet-keys.md, section 3)

A field after a `has_` byte is present exactly when that byte is 1.

Validity (checked by every operation, also after decoding):

- The transaction obeys the bounds of `consensus-v1.md` section 5.
- Every spent output is spendable (not DATA).
- `sighash` is a defined flag; with SINGLE the input has a matching output.
- If `policy_len` is 0 the policy is not known yet: then `branch` is 0 and
  there is no preimage, hint or authorization.
- Otherwise the policy is canonical, `H("Qubiqoin/policy/v1", policy)` is the
  commitment of the spent output, and the branch exists.
- A preimage is present only if the branch has a hash lock, and
  `SHA-256(preimage)` equals it.
- Hints and authorizations are strictly ascending by `key_index`, which is
  below the number of keys of the branch.
- The key bundle of an authorization has the key id the branch names at
  that index. Its flag is a defined flag. At least one component is present.
- If every policy is known, the final transaction is at most 1,048,576
  bytes.

### 2.1 Text form

Standard Base64 (RFC 4648) with padding, decoded strictly: no white space
inside, no other alphabet, unused bits zero. A PSQT in text form starts with
`cHNxdP8B`.

### 2.2 Chunks

For QR codes and small files an object is cut into chunks:

    Chunk = "qbqc" || version u8 (= 1) || kind u8 || object_id [16]
            || index u16 || count u16 || total_len u32
            || data_len u16 || data || checksum [4]

    object_id = first 16 bytes of HP("Qubiqoin/chunk/v1/object", u8(kind), object)
    checksum  = first 4 bytes of H("Qubiqoin/chunk/v1/checksum", all bytes of the chunk before it)

`kind`: 1 PSQT, 2 watch-only key list, 3 recovery bundle, 4 signed message.
`data_len` is 1 to 60,000; an object is at most 16 MiB.

A receiver collects chunks in any order. All chunks must carry the same
`kind`, `object_id`, `count` and `total_len`; a chunk of another object is
refused. The same chunk may arrive twice; two different chunks with the same
index are refused. When all `count` chunks are there, the data in index
order must have length `total_len` and hash to `object_id`. So chunks of two
objects cannot be mixed, and a missing, damaged or forged chunk is noticed.

## 3. Operations

### 3.1 Create

The creator (usually an online or watch-only wallet) chooses inputs and
outputs, computes the exact size and fee, and fills in spent outputs,
policies, branches and hints. Sizes are fixed by consensus:

    witness bytes = 5 + policy_len + (32 if the branch has a hash lock) + k * 37078

so the size and the fee of the final transaction are known before anything
is signed. One single-owner input is 37,156 bytes; 28 of them fit into a
transaction.

### 3.2 Inspect

A signer shows the user, from the PSQT alone: the network; every output with
its full address, value and kind (for a NAME output the name, operation and
target; for DATA the payload); which outputs carry a hint that the signer
verified as its own; every input with value, address, required and present
signatures, and the lock conditions of the chosen branch (`after_height`,
`after_time`, `older`, hash lock); total in, total out and the fee (absent
while outputs exceed inputs, as in a sale offer); the consensus name fee
contained in the fee; and the size of the final transaction.

### 3.3 Sign

Before signing, a signer MUST:

1. check that the PSQT is valid (section 2) and carries its own `DOMAIN`;
2. compare the spent output of every input it knows (from its own records
   or from the chain) with the one shown, and refuse if any differs;
3. sign only with the flag the input asks for, and refuse a flag other than
   ALL unless the user chose a protocol that needs it.

Then, for every key of the chosen branch that is the signer's and not yet
complete, while the branch still lacks complete participants, it signs

    A = HP("Qubiqoin/auth/v1", M, key_id)            (consensus sections 6.2, 6.3)

with both components and adds the pair after verifying it.

**Why the amounts shown can be trusted.** `M` commits to the full encoding
of every spent output (with ANYONECANPAY: of this input's). A PSQT that
shows a wrong value or commitment makes the signer sign a message that the
chain does not accept for the real output. A lie about an amount can
therefore not move funds or hide a fee. A signer that knows the output
refuses outright (step 2); one that cannot check signs a signature that is
simply invalid for the real output.

A hint is advice. The signer derives the key at the hinted path and uses it
only if its key id is the one the branch names.

Signing is interruptible: the signatures already made stay in the PSQT and
signing again continues.

### 3.4 Combine

Two PSQTs combine into one that holds what either collected. Refused, with
nothing changed, if they differ in network, transaction, or for any input
in the spent output, its height or reward flag, the requested flag, the
policy, the branch; or if they hold two different preimages, hints or
signature components for the same place. An input whose policy one side
does not know yet takes it from the other.

ML-DSA-87 signing is randomized. Two copies signed independently by the same
key hold different, equally valid signatures and conflict; one of them is
dropped by the user.

### 3.5 Finalize

For every input: the policy is known; the preimage is present if the branch
has a hash lock; and `k` participants are complete, each pair verified. With
more than `k` complete participants the `k` lowest key indexes are used. The
witnesses are built and the whole transaction goes through the consensus
checks of `qubiqoin-core` (`check_tx` and signature verification) against a
view of the chain, in the context of the next block. Any failure leaves the
PSQT unfinalized.

### 3.6 Extract

Returns the transaction of a finalized PSQT. There is no other way to get a
transaction out of a PSQT, so a partially authorized transaction is never
produced. The reference wallet broadcasts only what came out of this path.

## 4. Flags other than ALL

`SINGLE | ANYONECANPAY` (0x83) commits to one input and the output with the
same index. It is used by the seller in the atomic name sale
(`consensus-v1.md`, section 9.5): the offer is a PSQT with one input (the
name record), one output (the payment to the seller) and the seller's
complete authorization. The buyer verifies it against the chain, appends
inputs and outputs after it, and signs with ALL. Changing the seller's
output invalidates the seller's signature, which the buyer checks before
signing.

In a bid the buyer builds the whole transaction, leaves the policy of the
record input unknown (a policy is public only once it was spent from), and
signs the funding inputs with ALL. The owner fills in the policy and signs.

## 5. What a PSQT does not do

- It does not prove that an input exists or is unspent. The signature
  commits to the spent outputs; existence is checked by whoever finalizes
  against the chain.
- It carries no previous transactions. They are not needed: see 3.3.
- It does not carry name records, so a transaction with a NAME output is
  finalized by a wallet with chain access.
