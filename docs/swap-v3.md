# Exchange V3 on QBQ devnet and Bitcoin regtest

**Test coins only. Funds can still be lost.** [V3](../crates/qubiqoin-swap/src/v3.rs)
is a Rust library with an [executable two-chain test](../crates/qubiqoin-swap/tests/v3.rs).
Existing [V1 tickets](spec/echange-protocol.md) keep their original
recovery deadlines. V3 funding, signing and claim completion are restricted
to QBQ devnet and Bitcoin regtest. There is no mainnet swap support.

The [public Exchanger](public-market.md) accepts existing locked quotes
and reservations with no settlement. V1 requests allow cancellation only.
Those earlier records never reserved coins. The relay cannot turn them
into funded offers. The [buyer deposit](#buyer-pre-funding-on-regtest)
and [reservation journal](#reserving-a-pair-of-outputs) below are separate
library APIs for isolated tests.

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

## Buyer pre-funding on regtest

The [bid module](../crates/qubiqoin-swap/src/bid.rs) supports one full lot per
order. The buyer can set aside regtest BTC before a seller agrees to trade.
The buyer alone can spend this output. A seller must wait for the subsequent
V3 contract payment before disclosing a secret.

For example, the [offline fixture](../crates/qubiqoin-swap/tests/bid.rs)
requests 1 QBQ (100,000,000 qubits) for 0.001 BTC. The buyer adds 0.00001 BTC
for fees and creates an earmark worth 0.00101 BTC. Only 0.001 BTC goes into
the matched contract. Any change goes back to the buyer. The initial
funding transaction also needs its own fee.

| Stage | Required checks and effect |
| --- | --- |
| Prepare | Authenticate the order ID, maker, amounts, keys and times independently. `bid::Earmark::new` accepts a `bid::Listing` valid for 10 minutes to 30 days. The price must be at least 2,000 satoshis and the reserve must be between 500 satoshis and 25% of the price. |
| Set aside BTC | `fund` signs a one-input transaction from a confirmed buyer P2WPKH output to the order-specific P2WSH output at index zero. Protect the dedicated buyer key. It controls change, cancellation and the matched BTC refund. |
| Check availability | `verify_funding` requires the expected script, value, unique outpoint, six confirmations, an active order and a fresh local view. Remove an offer from consideration as soon as a pending or confirmed spend appears. |
| Withdraw before matching | `cancel` signs a return to the buyer using the exact confirmed unspent earmark. It works after expiry and with the QBQ node unavailable. Closing a listing leaves the coins on chain. |
| Move into V3 | `rollover` accepts `bid::Matched` with the authenticated agreement, buyer wallet and signed recovery packet. It checks the full amount, buyer keys, timing and protected V3 funding rules. The seller’s confirmed QBQ rollover must already exist. |

These methods never broadcast. Serialize funding, cancellation and rollover
decisions for each input. A previously signed transaction can remain valid
after the listing expires. Before any rollover, persist the agreement,
buyer packet and recovery keys separately. One synchronized view must
cover **both** the earmark and the matched Bitcoin script histories, including
spent outputs and mempool entries. A single-script adapter must return an
error when the other history is unavailable. After rollover, use the
matched contract’s claim and refund paths.

## Checking both deposits

Use [`escrow::assess`](../crates/qubiqoin-swap/src/escrow.rs) after agreement.
Supply the locally selected network pair, a new validated `v3::View`, the
agreement, both **matched** outpoints, the buyer packet, authenticated
`OrderStatus` and all other reservations. An outpoint identifies a specific
transaction output by its transaction ID and index.

The returned `Report` contains `qbq`, `btc` and `state`. The table uses
the serialized state names.

| State | Interpretation |
| --- | --- |
| `missing`, `confirming`, `claim_required` | At least one output or the verified buyer recovery packet still needs attention. |
| `both_locked` | Both exact outputs have six or more confirmations and remain unspent. The prelock history, buyer packet, deposit uniqueness and timing checks passed for the supplied snapshot and reservations. |
| `cancelled`, `expired` | Stop new admission. The cutoff is the earlier of the authenticated expiry and S + 12 hours. The on-chain refund deadlines still apply. |
| `spending`, `recovery_required` | Check both legs again. A confirmed seller BTC claim can require immediate buyer recovery even after order cancellation. |
| `bitcoin_refund_window`, `qbq_refund_window`, `refund_pending` | Check each spend and chain clock. A deadline alone proves no refund. |
| `refunded`, `settled` | Both refund spends or both claim spends, respectively, reached the confirmation threshold on the observed chains. Recheck after a reorganisation. |

Recovery states take precedence over listing status. Wrong networks,
ambiguous histories, mismatched outputs and conflicting reservations can
return errors. Discard cached eligibility on error. Keep recovery available
independently, especially the Bitcoin-only refund during a QBQ outage.

## Reserving a pair of outputs

The [local journal](../crates/qubiqoin-swap/src/escrow/journal.rs) prevents
cooperating writers from reserving the same authenticated order ID or
either deposit twice. Initialize it once with
`ReservationJournal::create(directory)` in an existing private directory.
On subsequent starts use `open`. All writers must use the same directory
on a local filesystem supporting OS locks and atomic replacement.

This Rust example assumes an existing journal. The application supplies
`read_order_and_chains`, which checks the authenticated order against
the agreement and returns its current status and a fresh validated view.

```rust
use qubiqoin_swap::escrow::{ReservationJournal, State};

let journal = ReservationJournal::open(directory)?;
let report = journal.reserve(order_id, &agreement, &ids, &buyer_claim, || {
    read_order_and_chains(order_id, &agreement)
})?;
assert_eq!(report.state, State::BothLocked);
```

The callback runs inside the exclusive lock. Avoid re-entering the journal
there. The transaction reloads all records, rejects duplicate order IDs
and outpoints, calls `assess` and accepts only `State::BothLocked`. Both
outpoints are committed together by atomic replacement. A reservation gives
no spend authority. Repeat the chain, order and timing checks before each
action.

After a crash or uncertain write, inspect `reservations()` before retrying.
An exact retry of a committed reservation fails. Records survive cancellation,
expiry, refund and settlement. The limit is 4,096 lifetime records. The
file holds only order IDs and outpoints. Back up the agreement and buyer
packet independently. Stop new reservations if the journal is missing,
corrupt or full. Reconcile the original records before continuing. A checksum
can detect corruption but cannot detect an older valid copy restored over
the file. Separate devices and cloud-synced directories cannot provide
this local uniqueness guarantee.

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

With both nodes and a matching deposit pair, the
[desktop observer](../apps/qubiqoin-wallet/src/echange/v3.rs) adds
`collateral`. A ticket with confirmed deposits and no supplied buyer packet
can produce this fragment while the reveal window is open.

```json
{
  "collateral": {
    "scope": "standalone_ticket",
    "other_reservations_checked": false,
    "spend_authority": false,
    "observation": { "qbq": "locked", "btc": "locked", "state": "claim_required" }
  }
}
```

This inspection uses the reveal deadline as its local upper bound. It has
no signed order expiry, cancellation history or cross-order journal.
Even `both_locked` here cannot establish market-wide exclusivity. A failed
supplemental assessment yields `observation: null` and leaves the separate
recovery checks available. Bitcoin-only replies omit `collateral`.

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

Sharing a signed Bitcoin claim can reveal the secret even if the transaction
never confirms. A buyer who learns it can take QBQ and later recover BTC.
If the seller has already claimed BTC, the buyer must get the QBQ claim
confirmed before the seller can win a refund race. From S + 72 hours on
the QBQ chain, both the buyer claim and seller refund can spend the same
unspent output. Only one can confirm. A buyer who loses this race can lose
the entire payment.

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

## Reproduce the offline checks

Run the following from the repository root with dependencies already cached.
These targets use disposable keys, temporary files and synthetic observations.
They start no node, mine no blocks and broadcast no transactions.

```powershell
cargo test --offline --locked -p qubiqoin-swap --lib escrow::
cargo test --offline --locked -p qubiqoin-swap --test bid
cargo test --offline --locked -p qubiqoin-swap --test v3 -- canonical_version_and_chain_ids bitcoin_refund_after_restart_without_qbq_rechecks_the_current_tip --exact
cargo test --offline --locked -p qubiqoin-wallet-core --lib file::tests::an_interrupted_write_leaves_the_old_file_intact -- --exact
cargo test --offline --locked -p qubiqoin-wallet --lib -- echange::v3::tests::strict_observer_input observer::v3::tests::incomplete_history_and_expired_snapshots_are_unusable --exact
```

The bid fixture checks Bitcoin signatures and scripts, a protected full-lot
rollover, journal reopening and recovery from a saved buyer packet after
expiry. The escrow tests cover confirmation changes, refund boundaries,
duplicate reservations, concurrent writers and corrupted records. The
wallet tests cover invalid inputs, stale snapshots and interrupted writes.

Keep the exact filters above. Other [V3 integration tests](../crates/qubiqoin-swap/tests/v3.rs)
build chains or use Bitcoin Core. The offline checks cannot establish real
network propagation, unattended recovery or end-to-end desktop settlement.
