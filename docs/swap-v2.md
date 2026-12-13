# Swap timing experiment on QBQ devnet and Bitcoin regtest

**The experiment still permits loss of funds.** It lives entirely in
[`timing_v2.rs`](../crates/qubiqoin-swap/tests/timing_v2.rs). It creates no
wallet mode, ticket format, public service, consensus rule or mainnet path.
The [existing swap](../crates/qubiqoin-swap/README.md) and its recovery
deadlines are unchanged. All keys and the secret in this test are public.

## What changes

The seller offers QBQ and chooses a 32-byte secret. The buyer offers BTC.
Both deposits commit to the same SHA-256 hash of the secret. Each spend
requires the corresponding participant's signature. Neither chain needs a
third signer or an exchange operator.

The existing design lets the seller receive BTC long before the buyer can
spend QBQ. This experiment keeps the full seven-week lock on **every** QBQ
path and puts a lower time bound on the seller's BTC claim too. The trade-off
is that a buyer who funds at listing also commits BTC for about seven weeks.
The seller can still choose whether to exercise the trade after seeing prices
change. No payment happens automatically.

Let T be the agreed listing timestamp. Each day is 86,400 seconds. The
deadlines compare the parent block's median time past (MTP) on the indicated
chain. They do not measure elapsed wall time or time since deposit.

| Spend of an unspent deposit | Earliest valid MTP | Authorization |
| --- | --- | --- |
| Buyer claims QBQ | QBQ ≥ T + 49 days | Buyer key and secret |
| Seller claims BTC | BTC > T + 49 days + 4 hours | Seller key and secret |
| Buyer refunds BTC | BTC > T + 50 days + 4 hours | Buyer key |
| Seller refunds QBQ | QBQ ≥ T + 52 days + 4 hours | Seller key |

Bitcoin's two P2WSH branches each enforce their own absolute timestamp using
`OP_CHECKLOCKTIMEVERIFY`. A non-final input sequence enables the transaction
lock. A signed transaction can expose the secret **before** it is eligible
for inclusion. The script can delay a successful claim but cannot keep that
secret private.

## Assumptions and remaining failures

The example assumes each MTP is within two hours of the same local clock.
Under that assumption Bitcoin can lead QBQ by at most four hours. When the
seller's BTC claim first becomes eligible, the QBQ claim time has therefore
passed. The example local guard also stops signing twelve hours before the
BTC refund, using the latest of the three clocks. These are illustrative
values. They have no enforcement across chains and provide no guarantee
of inclusion. The two refund timestamps are 48 hours apart. A four-hour
QBQ lead reduces that gap to 44 hours at the nominal BTC threshold. Late
blocks, confirmation waits or a stalled chain can consume that margin.

Two failure cases remain even with correct signatures.

- A buyer with a leaked witness can spend QBQ when its lock opens. If the
  Bitcoin claim never confirms or is reorganized out, the buyer may also
  recover BTC. The QBQ test extracts the secret from a signed Bitcoin
  transaction that was never sent.
- Neither claim expires when its refund opens. A buyer who misses the QBQ
  deadline can lose the race to a seller who already took BTC. An unattended
  BTC output may also remain claimable after the seller has recovered QBQ.
  The first confirmed spend consumes its output on that chain only.

So changing the schedule alone cannot justify a mainnet release. Further
work would need to address exposure to late or disconnected claims, monitor
both confirmed outpoints and competing transactions, test reorgs, fee bumps
and recovery, and bind a new protocol version to both chains. Any future
design must preserve the original recovery rules for existing deposits.

## Repeat the tests

From the repository root, run the three offline tests.

```sh
cargo test --locked --release -p qubiqoin-swap --test timing_v2
```

They exercise clock skew, Bitcoin script validation with freshly signed
invalid lock times and sequences, and native QBQ consensus with two test
wallets, a confirmed in-memory deposit and synthetic MTP values. An overlay
checks both orderings of conflicting spends.

For the fourth test, set `QBQ_REGTEST_BIN` to the directory containing
`bitcoind` and `bitcoin-cli`.

```sh
cargo test --locked --release -p qubiqoin-swap --test timing_v2 -- --include-ignored
```

The harness starts four disposable regtest histories with private data
directories, separate loopback RPC ports and peer connections disabled.
Bitcoin Core checks early claims and refunds as non-final, mines each
alternative separately and checks each competing spend individually after
both deadlines. These histories use mock times and fresh deposits. They do
not simulate seven weeks of live chain behavior.

All four tests passed in a local release build with Bitcoin Core 32.1.0.
Core rejected both early spends as `non-final` and mined the claim and
refund in separate histories. At the late snapshot it would admit either
spend against the same unspent output. The devnet also accepted either
alternative after its refund deadline and rejected a second spend once
the first had been applied.
