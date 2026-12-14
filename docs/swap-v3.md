# Exchange V3 on QBQ devnet and Bitcoin regtest

**Test coins only. Funds can still be lost.** [V3](../crates/qubiqoin-swap/src/v3.rs)
is a Rust library with an [executable two-chain test](../crates/qubiqoin-swap/tests/v3.rs).
Existing [V1 tickets](spec/echange-protocol.md) keep their original
recovery deadlines. V3 funding, signing and claim completion are restricted
to QBQ devnet and Bitcoin regtest. There is no mainnet swap support.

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

1. Select `NetworkPair::DevnetRegtest` locally. Build a version 3
   `Listing::for_pair` with a fresh seller key, T and a gross amount in
   qubits. Import and back up `Prelock::descriptor` before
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
   `swap.listed_at` means S. Both participants reconstruct `Trade::for_pair`,
   import its descriptor and confirm the separate backup. `rollover`
   spends exactly one prelock into one QBQ output. A changed net amount
   requires new terms. The seller keeps a timed refund branch.
4. After six confirmations of the rollover the buyer calls `presign_claim`.
   Both parties check the resulting `BuyerClaim` with `verify_claim`.
   Save this packet and the agreement before paying and give copies to
   anyone who will monitor the trade. They link the two ledgers.
   `protected_bitcoin_deposit` checks the signature, hold history, rollover, buyer’s
   QBQ role, Bitcoin refund key and absence of an existing matching BTC
   payment. The P2WSH script commits to V3, both genesis hashes, the two
   QBQ outpoints, amounts and spending terms. Bitcoin also enforces the
   opening with `CHECKLOCKTIMEVERIFY`. Independently validate the final BTC
   payment, inputs, change ownership and fees before signing. Repeat the
   checks with fresh snapshots before signing and relay.
5. Record both deposit outpoints and give them to the watcher.
   `protected_claim_btc` verifies the buyer packet and signs a seller
   payout. After six Bitcoin confirmations, any watcher can use
   `complete_claim` to produce the signed QBQ transaction. Bitcoin payouts
   use the participant’s contract key directly. Back up those keys too.
   `legs` reports QBQ and BTC status. Require two confirmed claims before
   counting a trade. A reorganisation can reverse that observation.
6. `refund_btc` needs only Bitcoin observations. For a rolled deposit,
   `refund_qbq` requires a confirmed BTC refund or a complete observation
   finding no matching BTC deposit. Missing history or ambiguous deposits
   block the helper. The native time lock alone cannot enforce this check.

## Buyer authorization and recovery

`claim_plan` fixes one confirmed rollover input, one payment to the
buyer’s key and a 32-byte DATA commitment to the Bitcoin script and fee
rate. The script binds the two genesis hashes, prelock, rollover, prices
and participants. Both buyer signatures cover all outputs. The packet
contains no derivation hints, private keys or preimage. A watcher cannot
redirect the payout or raise the fee.

The watcher needs the agreement, deposit outpoints, packet and a current
verified view of both chains, including the QBQ tip height. It checks the
Bitcoin claim signature, witness and depth, inserts the disclosed secret
and verifies the final QBQ transaction. The caller must relay it and
monitor both legs through confirmation. Store copies independently.
Losing all copies, an offline watcher or an inadequate fixed fee can still
cost the buyer the trade. With the buyer wallet, descriptor and confirmed
Bitcoin spend, `claim_qbq` supports manual recovery while the output remains
unspent. A late claim can race the seller refund.

Older V3 devnet tickets keep their original scripts and recovery paths
through `Trade::new`. The explicit network constructor rejects the old
unprotected BTC methods. Never infer a network from a ticket.
`NetworkPair::MainnetBitcoin` permits offline reconstruction and signature
verification only. Neither an offline proof nor an order listing proves
inclusion, spendability, or the availability of a watcher.

## Desktop diagnostics

The authenticated local endpoint `POST /api/echange/v3-observe` accepts a
JSON object on devnet. It needs no unlocked wallet and cannot sign, fund,
submit or schedule a transaction. Each call takes one snapshot.

| Field | Meaning |
| --- | --- |
| `agreement` | Required V3 agreement including the prelock transaction ID and output index. |
| `buyer_claim` | Optional signed buyer packet. A supplied packet must pass verification. |
| `recover` | Defaults to false. Set true with the packet and both nodes to request the completed buyer transaction. |
| `bitcoin_only` | Defaults to false. Set true to inspect the regtest side when the QBQ node is unavailable. Incompatible with recovery. |

With both nodes, the reply includes `qbq_height`, `qbq_mtp`,
`prelock_sixth_mtp`, `btc_mtp`, both refund deadlines and any confirmed
`rollover`. The observer derives the only possible rollover ID from the
agreed input, policy and net amount. A local full DNA must confirm the
prelock and provide verified blocks, headers and unspent status. A spender
index can locate a sale spend. Without it the observer searches up to
16,384 verified compact filters from the rollover and checks matching blocks.

`deposits` gives both outpoints when exactly one matching BTC payment
exists. The `qbq` and `bitcoin` fields show observed spend status and
confirmations of each deposit or its spender. `legs` classifies both
when available. Only two confirmed claims yield `settled: true`.
Bitcoin-only mode reconstructs the QBQ outpoint but makes no assertion
about QBQ inclusion, settlement or readiness to claim.

`buyer_claim_verified` covers the supplied packet. A successful recovery
also returns `recovery.txid`, `recovery.hex`, `recovery.buyer_qubits` and
`recovery.submitted` set to false. The bytes include the already disclosed
secret. Handle them privately and recheck both chains before relay.

For a known rollover the observer reads every raw regtest block from
genesis, verifies links, proof of work, transaction and witness commitments,
and checks the current mempool, deposit UTXOs and tip again. The local
Bitcoin Core validates consensus. The scan accepts at most height 4,096,
512 pending transactions and 64 MiB of decoded data. Missing history,
ambiguity, a changing tip or pool, exhausted limits or a snapshot older
than 60 seconds prevent a verified result. A larger chain needs a durable,
reorganisation-aware index before this diagnostic can serve it.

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

Run from the repository root. The default test uses disposable QBQ
wallets, mined devnet blocks with accelerated timestamps and Bitcoin script
verification. The optional test also starts two separate Bitcoin Core
regtest histories, with temporary data directories, isolated loopback RPC
ports and peer connections disabled.

```powershell
cargo test --release --locked -p qubiqoin-swap --test v3
$env:QBQ_REGTEST_BIN = 'C:\Bitcoin\bin'
cargo test --release --locked -p qubiqoin-swap --test v3 -- --include-ignored
cargo test --release --locked -p qubiqoin-wallet --lib -- v3:: --include-ignored
```

Point `QBQ_REGTEST_BIN` at a local directory containing `bitcoind` and
`bitcoin-cli`. The swap fixture supplies observations to the library.
Separate desktop tests exercise the actual regtest observer, including a
pending refund, a mined refund and duplicate funding. An in-memory devnet
test checks spender discovery, rejects tampered filters and witnesses, and
detects a changed tip. A separate headless desktop check with both local
nodes verified the empty regtest response without creating a wallet and
rejected an unknown prelock, mixed networks and a missing authorization.
This does not cover a funded V3 trade through the complete desktop API or
an unattended monitoring service.

On Windows with Bitcoin Core 32.1.0, all three V3 tests passed. Core mined
the seller claim and buyer refund in separate histories. The devnet mined
the corresponding buyer claim and seller refund. The buyer wallet shut
down before BTC funding. A watcher completed the saved authorization and
a restored wallet recognized the payout. Negative checks covered
immature deposits, wrong chains and keys, changed amounts, incomplete
history, duplicate funding, shallow confirmations and expired windows.
The full crate run with `--include-ignored` passed all ten V1, V2 and V3
tests. Those results use accelerated chain times and disposable test coins.
