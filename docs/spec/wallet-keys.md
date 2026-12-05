# QUBIQOIN wallet keys, version 1

Status: **DRAFT.** This describes how a QUBIQOIN wallet turns a recovery
phrase into keys, how it stores them, and how it signs messages that are not
transactions. None of it is consensus: a block is valid whatever wallet made
its transactions. It is the contract between wallets, so that a phrase
written down with one wallet restores in another.

Implementation: `crates/qubiqoin-wallet-core` (`keys.rs`, `file.rs`,
`state.rs`, `wallet.rs`, `message.rs`). Where this text and that code
disagree, that is a bug to be reported.

## 1. Conventions

Integers are little-endian. `H`, `HP` and `DOMAIN` are those of
`consensus-v1.md` (sections 1.1 and 2).

    XOF(tag, data, n) = first n bytes of SHAKE256( u16(len(tag)) || tag || data )

This is `qubiqoin_crypto::hash::shake`. `tag` is an ASCII string.

## 2. The recovery phrase

**The phrase is not BIP-39** and must never be described as such. It borrows
the BIP-39 English word list and nothing else.

    token   = word "-" NN
    word    = one of the 2048 words of the BIP-39 English list
    NN      = two decimal digits, 00 to 63
    phrase  = 24 tokens

A token carries 17 bits: the index of the word (11 bits) followed by the
number (6 bits). 24 tokens carry 408 bits, read most significant bit first:

    bits    = entropy [384 bits] || checksum [24 bits]
    checksum = first 3 bytes of H("Qubiqoin/phrase/v1/checksum", entropy)

The numbers are data. A phrase without them is not a QUBIQOIN phrase.

The canonical text is lower case with one space between tokens. A wallet
shows it for writing down as `1. word-NN`, one token per line.

### 2.1 Parsing

A parser MUST be strict:

- Tokens are separated by any Unicode white space. Nothing else separates
  (no commas, no semicolons).
- Either no token carries a position, or all 24 do, as `1.` to `24.` in
  order: a separate token before each word (`7. word-NN`) or written against
  it (`7.word-NN`). One or two digits, no leading zero, a full stop. The
  styles are not mixed.
- A token is a word of the list in any ASCII case, one hyphen, two digits.
  `word42` (no hyphen) is refused.
- Any character that is not ASCII inside a token is refused. No Unicode
  normalization is applied.
- The checksum must match.

A parser MUST NOT accept a 24-word phrase without numbers, and MUST NOT fall
back to BIP-39 for it. (Upstream Genoryn Krypton has such a legacy path; it
is deliberately not carried over.)

A Genoryn Krypton phrase has the same layout with the checksum computed
under `Krypton/phrase/v2/checksum`. It fails the QUBIQOIN checksum (except
with probability 2^-24) and is refused.

Errors name the position of the wrong token (1 to 24) and never contain a
word, a number or any other part of the input.

### 2.2 Generation

48 bytes from the operating system's random number generator. A failure of
that generator is an error; a wallet MUST NOT fall back to the clock or any
other source. An all-zero result is treated as a failure.

## 3. Derivation

    master   = XOF("Qubiqoin/phrase/v1/seed", entropy || 0x00 || passphrase, 64)
    key_seed = XOF("Qubiqoin/key/v1/{network}/{account}/{purpose}/{index}", master, 128)

- `entropy` is the 48 bytes of the phrase. `passphrase` is the exact UTF-8
  bytes the user typed, possibly empty; it is not normalized. (The entropy
  has a fixed length, so the input is unambiguous.)
- `{network}` is `mainnet`, `testnet` or `devnet`. `{account}` and `{index}`
  are decimal numbers without leading zeros, each below 2^32. `{purpose}` is
  one of the words below.
- The 128 bytes are the argument of `SecretBundle::from_seed`: bytes 0..32
  are the ML-DSA-87 key generation seed; bytes 32..64, 64..96 and 96..128 are
  `SK.seed`, `SK.prf` and `PK.seed` of SLH-DSA-SHAKE-256s. The two
  algorithms never receive the same bytes. (`PK.seed` is public by the
  design of SLH-DSA. It is 32 bytes of XOF output and says nothing about the
  other 96.)

| Purpose | Use |
|---|---|
| `receive` | addresses given to payers; keys used in contracts |
| `change` | change of the wallet's own transactions |
| `mining` | the `miner` commitment of headers and shares |
| `name` | owners of Q-ID names and of their pre-commitments |
| `swap` | keys of atomic swaps |
| `identity` | signed login messages |

The address of a key is the address of its single-owner policy
(`consensus-v1.md`, sections 4 and 7).

Example: the first receiving key of account 0 on testnet is derived under
the tag `Qubiqoin/key/v1/testnet/0/receive/0`.

### 3.1 Hardened only

Every key is a one-way function of the master seed and its full path. There
is **no public derivation**: no extended public key exists, and nobody can
compute the next address from a previous one.

A watch-only wallet is therefore given an explicit list:

    list  = "qbqw" || version u8 (= 1) || network_id u8 || account u32 || wallet_id [32]
            || n u32 || ( account u32 || purpose u8 || index u32 || key_id [32] )[n]

with paths strictly ascending, all of the stated account, and `purpose` as
0 `receive`, 1 `change`, 2 `mining`, 3 `name`, 4 `swap`, 5 `identity`. A key
id is enough to watch and to build unsigned transactions (the policy of a
single-owner address is `single(key_id)`); the 2,657-byte key bundle is
needed only in a witness, which the signing wallet makes.

A watch-only wallet MUST warn before its list is used up (the reference
wallet warns when fewer unused keys remain than its gap limit) and MUST
refuse to hand out an address beyond the list.

### 3.2 Other values derived from the master seed

    wallet_id    = XOF("Qubiqoin/wallet/id/v1/{network}/{account}", master, 32)
    recovery_key = XOF("Qubiqoin/recovery/v1/key", master || salt [32], 32)

`wallet_id` is public. It lets a wallet file notice a wrong passphrase and a
watch-only list name the wallet it belongs to. `recovery_key` encrypts a
recovery bundle (`descriptors-and-recovery.md`, section 5).

## 4. Gap limit and restoring

A restored wallet cannot know which indexes were used. It keeps a
look-ahead of keys beyond the highest index that received something:

| Chain | Look-ahead |
|---|---|
| `receive`, `change` | the gap limit (default 20) |
| `name` | min(gap limit, 5) |
| `mining` | min(gap limit, 2) |
| `swap`, `identity` | none (derived when asked for) |

When a block pays a key near the end of the look-ahead, the wallet extends
it and looks at the same block again.

So that a restore finds everything, a wallet never hands out more unused
addresses in a row than the gap limit: the request fails instead.

A program that hands out addresses for a wallet without that bound (the
wallet daemon does, for an exchange whose customers may never deposit)
needs a look-ahead of its own and a scan that is repeated until a whole
pass adds no key: a payment to a key that was not yet watched when its
block was scanned is found only by scanning that block again
(`Wallet::sync_restore`; `docs/integration/walletd.md` section 16).

What the phrase (and passphrase) restores: every key, every single-owner
output of the wallet, its names, its mining payouts.

What it does **not** restore: contracts (their policies contain other
people's keys), labels, the address book, salts of name pre-commitments that
were not yet used, hash-lock preimages. Those are in the recovery bundle.

## 5. The wallet file

    file   = header || ciphertext
    header = "qubiqoin-wallet" || version u32 (= 1) || mode u8 (= 1)
             || m_cost_kib u32 || t_cost u32 || p_cost u32
             || salt [32] || nonce [24] || ciphertext_len u64

- Key: Argon2id (version 0x13) of the password with `salt` and the stated
  parameters, 32 bytes.
- Cipher: XChaCha20-Poly1305 with `nonce`. The associated data is the whole
  header, so every byte of the file is authenticated.
- The file ends exactly `ciphertext_len` bytes after the header.
- On open, before any key derivation, the parameters must satisfy
  `1024 <= m_cost_kib <= 1048576`, `1 <= t_cost <= 16`, `1 <= p_cost <= 16`.
  The same bounds apply when a file is created. Real wallets use 262,144 KiB,
  3 passes, 4 lanes.
- A wrong password and a damaged file give the same error.
- Writing: the new file is written to `<name>.<16 random hexadecimal
  characters>.tmp` in the same directory (created exclusively, for its
  owner only), flushed to disk, and renamed over the old one. A crash
  leaves the old file or the new one. No file of another name is touched.
- Files are created for their owner only: mode 0600 on Unix; on Windows
  the access control list is reduced to the current user.
- A container larger than 256 MiB is neither read nor written: a save that
  would produce one fails and leaves the file on disk as it was.

Plaintext:

    plaintext = layout u8 (= 2)
             || has_entropy u8 || entropy [48]
             || n_items u32 || ( id [32] || value [32] )[n_items]
             || json_len u32 || json
             || n_keys u32 || key [42][n_keys]
    key       = account u32 || purpose u8 || index u32 || key_id [32] || flags u8
    flags     = bit 0: used (an output to the key was seen in a block)
                bit 1: issued (the key was handed out); other bits zero

The key table lists every derived key, strictly ascending by path. The
2,657-byte public key bundle of a key is not stored: it is derived from the
phrase when it is needed, and the address is the commitment of
`single(key_id)`. (Layout 1, written by the first version, had no key
table: its `json` listed every key with its bundle, 5,563 bytes per key. A
layout 1 file is still read and is written as layout 2 at the next save.)

The first part holds everything secret: the entropy of the phrase and the
32-byte secrets the wallet made itself, each under a public identifier (the
salt of a name pre-commitment under its `commit_hash`; a hash-lock preimage
under its lock). `json` is the wallet state: network, account, `wallet_id`,
whether a passphrase is used, birthday height, labels, address book, the
wallet's outputs,
history, name pre-commitments, unconfirmed transactions, contracts, stored
PSQTs, settings and the scan position with the last 288 block hashes.

The passphrase is **not** stored. A wallet that uses one needs it on every
open and checks it against `wallet_id`.

A backup is the same container at another path, with the same password or
one of its own. A backup is never written over an existing file: the
destination itself is created exclusively, so a file that is there, or
appears at any moment before, makes the backup fail and is left alone.

## 6. Signed messages ("Sign in with QUBIQOIN")

A service asks the user to prove control of an address. The message binds
the service's domain, the network, the address, a nonce chosen by the
service, the time of issue, an expiry and a statement:

    D = HP("Qubiqoin/signed-message/v1",
           DOMAIN(network), domain, u8(network_id), address [32], nonce,
           u64(issued_at), u64(expires_at), statement, key_id)

    ml_sig  = ML-DSA-87.Sign(sk_ml,  D, ctx = "Qubiqoin/pqdual-v1/ml-dsa-87")
    slh_sig = SLH-DSA-SHAKE-256s.Sign(sk_slh, D, ctx = "Qubiqoin/pqdual-v1/slh-dsa-shake-256s")

- `domain`: 1 to 253 characters of `a-z`, `0-9`, `.`, `-`, `:`.
- `nonce`: 8 to 64 ASCII letters and digits.
- `statement`: at most 512 bytes of UTF-8 without control characters.
- `expires_at > issued_at`, both Unix seconds.
- `address` is the commitment of a single-owner policy and `key_id` is the
  key of that policy. Other policies cannot sign messages in this version.

Encoding:

    "qbqm" || version u8 (= 1) || network_id u8 || address [32]
    || issued_at u64 || expires_at u64
    || u8 len || domain || u8 len || nonce || u16 len || statement
    || KeyBundle [2657] || ml_sig [4627] || slh_sig [29792]

A verifier checks, in this order: the field bounds; that domain, network and
nonce are the ones it expects; `now <= expires_at` and
`issued_at <= now + 300`; that `H("Qubiqoin/policy/v1", single(key_id))`
equals `address`; and that **both** signatures verify over `D`.

### 6.1 Why a signed message can never be a spend

A spend authorization signs `A = HP("Qubiqoin/auth/v1", M, key_id)`
(`consensus-v1.md`, section 6.3). A signed message signs `D` above. Both use
the same keys and the same signature context strings, because those are the
only ones a key bundle signs under. They differ in the message:

`HP` hashes `u16(len(tag)) || tag || ...`. The tag `Qubiqoin/auth/v1` has 16
bytes and `Qubiqoin/signed-message/v1` has 26, so the two hash inputs differ
in their first byte for every possible content. `A == D` would be a
collision of SHA3-256. A signature over `D` is therefore not a signature
over any `A`, and the reverse: a login can never authorize a spend, and a
spend authorization can never be presented as a login.

The reference tests take a real login signature and a real spend
authorization of the same key and show that consensus rejects the first as
an authorization and the verifier rejects the second as a login, for both
components and for every mix of the two.

## 7. Test vectors

**TEST values, publicly known. Never use them for a wallet.** Computed with
an independent implementation (Python `hashlib`) and checked by the
reference tests (`keys.rs`,
`known_answers_from_an_independent_implementation`).

Entropy: the 48 bytes `00 01 02 .. 2f`.

    checksum = 06c8bb

Tokens as (index of the word in the list, number); the first token is
`abandon-02`:

    (0,2) (32,12) (128,40) (385,48) (1028,33) (523,3) (26,7) (60,16)
    (136,36) (305,16) (674,48) (1478,1) (1165,3) (796,7) (572,15) (1152,33)
    (273,6) (578,20) (1220,57) (522,18) (1301,37) (1069,11) (1118,3) (802,59)

Master seed, empty passphrase:

    aa12b944bd1166217a401e8f286caa3f8410f36fced8f4354926c50076c08bfa
    13626c6fcd35e3765fb9c3d1a9c81e4257c225ade2997664321078aee90ce936

Master seed, passphrase `TEST passphrase`:

    73391e9c8f498ec33e04426337229900606b70a05393d93c04495a730bf6c08f
    712b42d6a5ca35b10fd610ad53ce53da2573d9621fb9036c46004cf36f3f6884

Key seed of `Qubiqoin/key/v1/devnet/0/receive/0`, empty passphrase:

    fa5931c817473d955f43a6a6d2eb543721cf1f8a4f9cd95aff2ed9d6d463ef52
    b53a2fa899b08b1bb68908e44ba69931d9faaa00329efa7fd1a1cbe1f4cf3491
    438a21e460a55a2689070a79df9d48289f24c03357ea25e74c19de83b07a83a3
    0087c192deb04b9d164400ba5178ef0872aaf9f4347633dff86d5e78a12a8b78

Key seed of `Qubiqoin/key/v1/mainnet/7/identity/4294967295`, passphrase
`TEST passphrase`:

    4d3c185df70f63833b334106e261ebc7d516a0d00045684ce8767a63defb5586
    1e510a39ce7503ee1cbf7ef7656150387a064e236a773365f78cdf8ef7c0d620
    89de44a8e6e2e65608caa1bfa28f82b8a239433ca109ab29f4cd477ce7c8bc95
    8ccc9b082bd3cd2820192c6d1e5f43ead69db72999e3c6d9f4807763fc9821e4

Wallet id of `Qubiqoin/wallet/id/v1/devnet/0`, empty passphrase:

    f1eda4294ea378adadb7948c770e25bed7df22957cf9ef322454208918b24e21

## 8. Domain tags of the wallet

None of these is a consensus tag.

| Tag | Use |
|---|---|
| `Qubiqoin/phrase/v1/checksum` | checksum of the phrase |
| `Qubiqoin/phrase/v1/seed` | master seed |
| `Qubiqoin/key/v1/...` | key seeds |
| `Qubiqoin/wallet/id/v1/...` | wallet identifier |
| `Qubiqoin/recovery/v1/key` | key of a recovery bundle |
| `Qubiqoin/descriptor/v1/checksum` | checksum of a descriptor |
| `Qubiqoin/signed-message/v1` | signed messages |
| `Qubiqoin/chunk/v1/object`, `Qubiqoin/chunk/v1/checksum` | chunked transfer |
