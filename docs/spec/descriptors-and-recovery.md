# Contract descriptors and the recovery bundle, version 1

Status: **DRAFT.** Not consensus. This is how wallets name a contract, find
out who can spend it and when, and make sure that funds in a contract can
be recovered.

Implementation: `crates/qubiqoin-wallet-core` (`descriptor.rs`,
`contracts.rs`).

## 1. Why this exists

The recovery phrase gives a wallet back its keys and every output under the
single-owner policy of one of them. It does **not** give back a contract.
An output of a multisig, a time lock, an inheritance, an escrow or a hash
time lock commits to a policy (`consensus-v1.md`, section 4) that contains
other people's key ids and lock values. The chain shows only the hash of
that policy. Without the policy bytes the output cannot even be found, let
alone spent.

A **descriptor** is the policy in a form a person can copy. A **recovery
bundle** is every descriptor of a wallet, and the other things the phrase
does not restore, in one encrypted file.

## 2. Descriptors

    descriptor = hrp ":" template "#" checksum

    hrp      = "qbq" | "tqbq" | "dqbq"                    (the address prefix of the network)
    checksum = 8 lower-case hexadecimal characters:
               first 4 bytes of H("Qubiqoin/descriptor/v1/checksum", text before "#")

    template = "single("   KEY ")"
             | "multi("    k "," KEY ("," KEY)+ ")"
             | "timelock(" lock "," k "," KEY ("," KEY)* ")"
             | "inherit("  KEY_owner "," KEY_heir "," delay ")"
             | "escrow("   KEY_buyer "," KEY_seller "," KEY_arbiter ")"
             | "htlc("     KEY_recipient "," KEY_owner "," HASH "," refund_height ")"
             | "raw("      policy bytes in hexadecimal ")"

    lock  = "height=" N | "time=" N
    delay = "older=" N  | "height=" N

`KEY` is a key id, `H("Qubiqoin/keybundle/v1", KeyBundle)`, as 64 lower-case
hexadecimal characters. `HASH` is a SHA-256 hash lock in the same form.
Numbers are decimal without sign, spaces or leading zeros.

| Template | Policy (`consensus-v1.md`, section 4) |
|---|---|
| `single(K)` | one branch, 1-of-1 |
| `multi(k,K1,..,Kn)` | one branch, k-of-n, `n >= 2` |
| `timelock(height=H,k,K..)` | one branch, k-of-n with `after_height = H` |
| `timelock(time=T,k,K..)` | one branch, k-of-n with `after_time = T` |
| `inherit(O,E,older=N)` | branch 1-of-1 `O`; branch 1-of-1 `E` with `older = N` |
| `inherit(O,E,height=H)` | branch 1-of-1 `O`; branch 1-of-1 `E` with `after_height = H` |
| `escrow(B,S,A)` | one branch, 2-of-3 of the three keys |
| `htlc(R,O,L,H)` | branch 1-of-1 `R` with `hashlock = L`; branch 1-of-1 `O` with `after_height = H` |
| `raw(..)` | the canonical policy with exactly these bytes |

The address of a contract is the Bech32m address of
`H("Qubiqoin/policy/v1", policy)` on the descriptor's network.

### 2.1 One text per descriptor

A parser accepts only the canonical text:

- no white space, no upper case;
- the keys of `multi` and `timelock` strictly ascending as byte strings (the
  order the policy has anyway);
- `multi` with one key is written `single`;
- the values must form a valid policy (thresholds, non-zero locks);
- the bytes of `raw` must be a canonical policy;
- the checksum matches. It covers the network prefix, so a descriptor
  copied to another network does not parse.

The roles of `inherit`, `escrow` and `htlc` are part of the descriptor.
(`escrow(B,S,A)` and `multi(2,..)` of the same three keys are two
descriptors of the same policy and the same address; the first also says
who is who.)

A descriptor contains no secret. Anyone who has it can watch the contract.

### 2.2 Example

    dqbq:htlc(<recipient key id>,<owner key id>,<sha256 of the secret>,700)#1a2b3c4d

## 3. Spend paths

For a contract and a point in the chain (height of the next block, median
time past of the tip, and the height at which a given output was created) a
wallet lists every branch with what is missing to spend through it:

| Blocker | Meaning |
|---|---|
| no own key | none of the branch's keys is this wallet's |
| need cosigners (n) | the wallet's keys are fewer than `k`; `n` more participants must sign |
| preimage unknown | the branch has a hash lock and the wallet does not know its preimage |
| locked until height H | `after_height` not reached by the next block |
| locked until time T | the median time past is below `after_time` |
| too young (spendable at H) | `older` not reached: the output was created less than `older` blocks before the next block |

A branch without blockers can be spent by the wallet alone in the next
block. A branch with "need cosigners" is spent through a PSQT (`psqt.md`).

A wallet may plan and sign a spend through a branch whose lock is still
closed. The transaction is valid only once the lock opens: the wallet's dry
run and the network refuse it before.

## 4. Rules for funding a contract

A wallet MUST refuse to pay into a contract when any of these holds:

1. The policy cannot be parsed as a canonical policy. A wallet does not
   send money to conditions it does not understand.
2. It has no descriptor for the policy.
3. It holds no key in any branch (it could never spend what it pays in).
   A watch-only wallet holds no key.
4. The user has not confirmed that the descriptor is backed up outside the
   wallet file.

Rule 4 is a flag the wallet stores per contract. Importing a contract from
a recovery bundle sets it, since the bundle is such a backup.

A plain payment to an address that happens to be a contract the wallet
knows falls under the same rules.

## 5. The recovery bundle

Contents:

- every contract: its descriptor, its policy bytes and commitment, its
  label, the height from which it may hold coins, the derivation paths of
  the wallet's own keys in it, and the public key bundles of other
  participants where the wallet knows them;
- labels, the address book, watched addresses;
- name pre-commitments that are still open;
- the 32-byte secrets the wallet made itself: salts of name
  pre-commitments and hash-lock preimages, each under its public
  identifier.

It does not contain the recovery phrase or any signing key.

Format: the container of the wallet file (`wallet-keys.md`, section 5) with
the magic `qubiqoin-recovery`:

    header = "qubiqoin-recovery" || version u32 (= 1) || mode u8
             || m_cost_kib u32 || t_cost u32 || p_cost u32
             || salt [32] || nonce [24] || ciphertext_len u64

| Mode | Key |
|---|---|
| 1 | Argon2id of a password of its own, parameters bounded as for the wallet file |
| 2 | `XOF("Qubiqoin/recovery/v1/key", master || salt, 32)`: the master seed of the wallet's phrase and passphrase; the three parameters are zero |

    plaintext = n_items u32 || ( id [32] || value [32] )[n_items] || json

With mode 2, the phrase and the bundle together restore the wallet
completely and nothing else has to be remembered. The bundle alone opens
for nobody.

### 5.1 Restoring

1. Create the wallet from the phrase (and passphrase).
2. Import the bundle.
3. Synchronise.

On import nothing in the bundle is trusted blindly. Every descriptor is
parsed and must give exactly the policy bytes and commitment stored with
it. A key is accepted as the wallet's own only if deriving the stated path
gives exactly the stated key id. If the bundle brings contracts, the wallet
scans again from the earliest height at which one of them may hold coins.

A bundle with a password of its own can be opened by another wallet (for
example by another participant of the same contracts). That wallet gets the
contracts in which it finds keys of its own and watches the rest.

### 5.2 What to back up, and when

- The phrase: once.
- A recovery bundle: after every new contract, and before funding it (rule
  4 above). Also after making a name pre-commitment or a hash-lock secret,
  until it has been used.

A lost bundle does not lose single-owner coins or names. It loses access to
contracts unless another participant still has the descriptor.
