# Exchange V3 on QBQ devnet and Bitcoin regtest

**Test coins only. Funds can still be lost.** [V3](../crates/qubiqoin-swap/src/v3.rs)
is a Rust library with an [executable two-chain test](../crates/qubiqoin-swap/tests/v3.rs).
The desktop continues to use [V1 tickets](spec/echange-protocol.md) with
their original recovery deadlines. There is no new desktop mode, order
relay, automatic settlement or mainnet swap support.

## Who locks what

The seller first locks **only QBQ** for 49 days. No buyer or BTC destination
is needed at this stage. Once the lock matures, the seller can recover the
QBQ or negotiate a fresh swap. Buyers have no enforceable right to a
particular price or to a future sale during the hold.

The buyer waits for the seller to move that exact deposit into a new,
confirmed hash time-locked contract (HTLC). The buyer can now redeem the
QBQ with a signature and the seller’s secret as soon as the secret is
available. This removes the seven-week wait *after* BTC payment in V1.
The [V2 timing experiment](swap-v2.md) also tied up a buyer’s BTC for
seven weeks when funded at listing.

## Schedule

Let T be the agreed listing start and S the separate opening of the sale.
S must be at least T plus 49 days. A day is 86,400 seconds. Each chain uses
its own median time past (MTP). For a candidate spend the relevant MTP is
that of its parent block. These deadlines do not promise elapsed wall time.

| Event | Rule |
| --- | --- |
| Original deposit | QBQ MTP at its sixth confirmation must be at or before T. |
| Seller can spend the original QBQ | QBQ MTP reaches T + 49 days. |
| Seller moves the deposit into the sale | Start at S and stop before S + 2 hours. |
| Buyer obtains the BTC funding output | Require six confirmations of the exact QBQ sale output and stop before S + 6 hours. |
| Seller signs the BTC claim | Require six confirmations of both deposits and stop before S + 12 hours. |
| Buyer claims QBQ | The script accepts the buyer’s signature and secret immediately. The library waits for six confirmations of the BTC claim. |
| Buyer can refund BTC | Bitcoin MTP strictly exceeds S + 24 hours. |
| Seller can refund the QBQ sale output | QBQ MTP reaches S + 72 hours. |

For the rollover, BTC funding and seller disclosure, the library checks both
chain identities. QBQ MTP and local time must reach S, Bitcoin MTP must
exceed S and both MTPs must be within two hours of the local clock. The
latest of the three clocks must be before the relevant cutoff. These local
checks leave a nominal 12-hour BTC confirmation margin and a 48-hour gap
between refund deadlines. Skew, congestion and reorganisations consume
that time. Neither chain enforces the other chain’s deadlines.

## Using the library

1. Build a version 3 `Listing::devnet` with a fresh seller key, T and a
   gross amount in qubits. Import and back up `Prelock::descriptor` before
   calling `fund`. Keep the confirmed transaction ID and output index.
   The sole branch needs the seller and the absolute time lock. Even a late
   deposit that fails the admission check can be recovered after maturity.
   Allow room for fees when sizing the original deposit. A small deposit
   may be recoverable but too small for a sale. The net sale amount must
   reach 100,000 qubits and the rollover fee cannot exceed 25% of the gross.
2. Once mature, `Prelock::recover` plans a return to the seller. The amount
   after its fee also quotes the net QBQ for a rollover at the same fee rate.
   Agree on the net amount, satoshis, fresh participant keys, S and a
   fresh SHA-256 hash of a random 32-byte seller secret. Preserve the secret
   in an encrypted backup. Never include the secret in the public agreement.
3. Exchange the authenticated `Agreement` directly. Its embedded
   `swap.listed_at` means S. Both participants reconstruct `Trade::new`,
   import its descriptor and confirm the separate backup. `rollover`
   spends exactly one prelock into one QBQ output. A changed net amount
   requires new terms. The seller keeps a timed refund branch.
4. `bitcoin_deposit` checks the mature deposit’s history, rollover, buyer’s
   QBQ role, Bitcoin refund key and absence of an existing matching BTC
   payment. The P2WSH script commits to V3, both genesis hashes, the two
   QBQ outpoints, amounts and spending terms. Bitcoin also enforces the
   opening with `CHECKLOCKTIMEVERIFY`. Independently validate the final BTC
   payment, inputs, change ownership and fees before signing. Repeat the
   checks with fresh snapshots before signing and relay.
5. `claim_btc` signs a seller payout. `claim_qbq` extracts the secret from
   the confirmed Bitcoin witness and plans the buyer payout. Bitcoin payouts
   use the participant’s contract key directly. Back up those keys too.
   `legs` reports QBQ and BTC status. Require two confirmed claims before
   counting a trade. A reorganisation can reverse that observation.
6. `refund_btc` needs only Bitcoin observations. For a rolled deposit,
   `refund_qbq` requires a confirmed BTC refund or a complete observation
   finding no matching BTC deposit. Missing history or ambiguous deposits
   block the helper. The native time lock alone cannot enforce this check.

## Remaining risks

Signing the Bitcoin claim can reveal the secret even if the transaction is
never mined. A buyer who learns it can take QBQ and later recover BTC.
Conversely, a buyer who misses the QBQ refund window can lose both assets.
The tests demonstrate that the buyer claim and seller refund are each
valid against the same unspent QBQ output after the deadline. Only one wins.

The caller must supply a trustworthy `View` from synchronized, validated
chains. Check previous outputs, witnesses, inclusion, unspent status and
competing spends. The Bitcoin history check must cover the exact script
and amount, including spent and pending deposits. An incomplete index
must return an error. This still cannot detect a privately held signed
transaction. Reserve keys, secrets and outpoints durably across restarts.
Protect all backups and monitor both chains through confirmation and any
reorganisation. Reliable spend discovery, fee replacement, recovery after
outages, duplicate funding protection across devices, independent review
and adversarial testing remain necessary before considering live funds.

## Reproduce the checks

Run from the repository root. The default test uses two disposable QBQ
wallets, mined devnet blocks with accelerated timestamps and Bitcoin script
verification. The optional test also starts two separate Bitcoin Core
regtest histories, with temporary data directories, isolated loopback RPC
ports and peer connections disabled.

```powershell
cargo test --release --locked -p qubiqoin-swap --test v3
$env:QBQ_REGTEST_BIN = 'C:\Bitcoin\bin'
cargo test --release --locked -p qubiqoin-swap --test v3 -- --include-ignored
```

Point `QBQ_REGTEST_BIN` at a local directory containing `bitcoind` and
`bitcoin-cli`. The fixture supplies the chain observations to the library.
It does not test live indexing or a desktop backup and restore workflow.

On Windows with Bitcoin Core 32.1.0, all three V3 tests passed. Core mined
the seller claim and buyer refund in separate histories. The devnet mined
the corresponding buyer claim and seller refund. Negative checks covered
immature deposits, wrong chains and keys, changed amounts, incomplete
history, duplicate funding, shallow confirmations and expired windows.
The full crate run with `--include-ignored` passed all ten V1, V2 and V3
tests. Those results use accelerated chain times and disposable test coins.
