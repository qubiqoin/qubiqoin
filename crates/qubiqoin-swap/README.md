# Exchange contracts

These experimental swaps use **QBQ devnet and Bitcoin regtest**.
For new tests see [V3](../../docs/swap-v3.md). A seller-only hold matures
before BTC funding. A watcher can finish the buyer's fixed, pre-signed QBQ
claim without the buyer wallet after the confirmed BTC disclosure. The
desktop diagnostic only observes and exports the transaction. V3 supports
offline reconstruction of mainnet terms but blocks mainnet operations.
There is no independent audit or unattended settlement service.

The remaining instructions cover **legacy V1 tickets**.
Both participants and the full amounts must be agreed before funding. A ticket
is public and links activity on the two ledgers. Share it with the intended
counterparty only. The desktop wallet rejects mainnet trading.

## Funding and settlement

The seller sells QBQ. The buyer pays BTC. Both use fresh contract keys. The
seller creates a random 32-byte secret and shares only its SHA-256 hash.
The desktop wallet saves the secret in its encrypted QBQ wallet file. The
Bitcoin settlement keys are derived locally for the agreed QBQ key IDs.
Bitcoin Core controls deposit funding and the addresses receiving Bitcoin
claims and refunds.

1. Start a full devnet DNA. Start a separate synchronized Bitcoin Core regtest
   node with `-txindex=1` and a loaded wallet named `qubiqoin`. Set
   `QBQ_BITCOIN_REGTEST_COOKIE` to the path of that node's cookie before
   launching the desktop wallet. `QBQ_BITCOIN_WALLET` overrides the wallet
   name. The RPC endpoint is loopback on port 18443.
2. Exchange the public key IDs and compressed Bitcoin public keys. The seller
   creates terms, including the hashlock, and both compare amounts, keys and
   deadlines. Minimums are 100,000 qubits and 2,000 satoshis. Check fees
   before locking a small amount. Each side imports the
   same QBQ descriptor and saves a backup. Never reuse a secret, key or funding
   output for another offer.
3. Fund the QBQ policy and wait for six confirmations. The buyer checks the
   exact output through their local DNA, then creates a Bitcoin PSBT. Check the
   payment and fee before signing and broadcasting from the regtest wallet.
4. Wait for six Bitcoin confirmations. Both import the same ticket containing
   terms, direction and two funding outpoints. The desktop checks its two
   local nodes before it accepts the ticket. Unconfirmed or ambiguous spends
   block settlement. The scheduled start must still be in the future. A missed
   listing can be loaded as a recovery ticket.
5. Selecting an offer records a local decision. After a separate approval the
   seller redeems BTC. Their witness discloses the secret. Provide the confirmed
   BTC spending transaction ID to the buyer for verification. The buyer uses it
   to claim QBQ after the seven-week hold. A swap counts as settled only after
   six confirmations of **both claims**.

### Deadlines

Let T be the scheduled listing time in Unix seconds. A day is 86,400 seconds.

| Time | Effect |
|---|---|
| T minus 2 hours | Earliest preparation of a funding transaction. The desktop starts new listings 90 minutes in the future. |
| T | Funding preparation closes. Both deposits must already be confirmed for a normal listing. The BTC claim window opens. |
| T plus 18 hours | The engine stops signing BTC claims to preserve six hours of margin. |
| BTC median time past strictly greater than T plus 1 day | The buyer can refund an unclaimed BTC output. |
| QBQ median time past at least T plus 49 days | The buyer can spend QBQ with the secret and their paired signatures. |
| QBQ median time past at least T plus 50 days | The seller refund path opens. |

Cancellation hides a local ticket and prevents this wallet from taking it.
**No cancellation shortens either QBQ lock.** Even a party controlling both
sets of keys cannot spend the QBQ early. The extra 24 hours protect the
buyer's first opportunity to claim after the mandatory hold. Once a refund
branch opens, both branches can race for the same output. A late buyer can
lose the QBQ. The chains cannot observe each other's deadlines or undo a
leaked secret. Keep the buyer online, funded for fees and ready to claim at
day 49. Monitor both chains for reorganizations and stale tips.

QBQ compares the parent median time past with the absolute time in QScript.
Bitcoin uses [BIP 65](https://bips.dev/65/) and the lock-time comparison in
[BIP 113](https://bips.dev/113/). A wall-clock countdown is only an estimate.

## Recovery and verification

Keep the public terms, two deposit outpoints, descriptor and spending IDs
alongside independent backups of both wallets. The phrase alone cannot
reconstruct the counterparty's keys or the random seller preimage. Import
the descriptor and let the full DNA rescan before trying a QBQ spend. Use
the recovery option after a missed listing or after a confirmed spend.
Include the spending transaction IDs for legs already spent. For an unfilled
QBQ-only deposit the seller can recover the native output when its refund
branch opens. Never refund a paid sale.

The desktop saves each Bitcoin spend ID before submission. Check the ID
in Core if submission times out. A buyer with a saved ticket can request a
Bitcoin refund without a working QBQ node. Core must confirm the exact
unspent output and deadline. A saved ticket blocks the unfilled QBQ path
even after cancellation. The seller must check both chains for that ticket.

The desktop observer checks confirmed QBQ transactions and witnesses from
blocks matching verified headers. It cross-checks spend status with the
local full DNA. Bitcoin Core supplies validated regtest transactions via
`getrawtransaction`, active block hashes and `gettxout`. The observer checks
both tips for changes and discards snapshots older than 60 seconds.
`check_deposits` alone compares bytes and amounts offline. It cannot prove
chain inclusion, signatures or unspent status. Stored display summaries
are never a substitute for rechecking funds before signing.

## Repeatable tests

```sh
cargo test --locked -p qubiqoin-swap
cargo test --locked -p qubiqoin-wallet --lib -- echange:: observer::
```

The default integration test uses two encrypted-wallet engines on an
in-memory devnet, native consensus validation at synthetic day-49 and day-50
median times, and Bitcoin Core's script interpreter on a synthetic funding
input. To mine and check both Bitcoin paths with a real node, set
`QBQ_REGTEST_BIN` to a directory containing `bitcoind` and `bitcoin-cli` and run

```sh
cargo test --locked -p qubiqoin-swap --test contracts -- --include-ignored
```

The optional standalone desktop API test requires the wallet, DNA and miner
executables in `target/release` or `QUBIQOIN_WALLET_TEST_BIN_DIR`. It starts its
own isolated nodes and temporary wallets. Keep loopback ports 18443, 42746
and 42747 free. It checks the real desktop funding, publication, BTC claim
and recovery flows. The Rust tests exercise the later QBQ deadlines.

```sh
python apps/qubiqoin-wallet/tests/echange_devnet.py
python apps/qubiqoin-wallet/tests/echange_devnet.py --refund
```

Use `--shots` with Microsoft Edge and the `websocket-client` Python package
to save the dark desktop views in `docs/images`. The browser test also
requires loopback port 42783.
