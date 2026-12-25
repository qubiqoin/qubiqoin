# Exchange on QBQ devnet and Bitcoin regtest

**Experimental, test coins only.** This guide runs a bilateral swap on one
Windows computer. The seller offers 1 QBQ. The buyer deposits 0.001 BTC
(100,000 satoshis). The wallets agree on both participants before funding.
This lab uses no public order relay or automatic settlement.
The separate [mainnet request board](../public-market.md) accepts signed
interest lasting up to 30 days. That expiry cannot fund a swap, extend
a test ticket or change either chain’s refund conditions.
Mainnet swaps are disabled. Use the desktop for funding, signing and recovery.

**The buyer must come back on day 49.** Claiming BTC reveals a secret that
lets the buyer claim QBQ once the seven-week lock expires. On day 50 the
seller's refund path also opens. Missing the first day can cost the buyer
the entire payment. Cancellation cannot release either deposit early.

For a quick automated run, skip to [Repeatable tests](#repeatable-tests).
The manual walkthrough uses real chain clocks.

## 1. Start an isolated lab

Use PowerShell in the repository root, the project's Rust build prerequisites,
and a verified installation of [Bitcoin Core](https://bitcoincore.org/en/download/).
The integration tests ran on Windows with **Bitcoin Core 32.1.0**. Change
`$bin` to your directory containing both executables. Keep this PowerShell
session open. Leave loopback ports 18443, 42746 and 42747 free.

Build the desktop, full node and miner together. Skip this command if you
already have the three executables together in `target\release`.

```powershell
cargo build --release --locked -p qubiqoin-wallet -p qubiqoind -p qubiqoin-miner
```

Start a fresh regtest node with peer connections disabled and transaction
indexing enabled. Save the printed lab directory for restarts.

```powershell
$bin = 'C:\Bitcoin\bin'
$cli = Join-Path $bin 'bitcoin-cli.exe'
$lab = Join-Path $env:LOCALAPPDATA ('QBQ-Exchange-' + [guid]::NewGuid().ToString('N'))
$data = Join-Path $lab 'bitcoin'
$qbq = Join-Path $lab 'qbq'
New-Item -ItemType Directory -Path $data, $qbq | Out-Null
Write-Output $lab
$nodeArgs = @('-regtest', ('-datadir="' + $data + '"'), '-rpcport=18443',
              '-listen=0', '-connect=0', '-dnsseed=0', '-txindex=1',
              '-fallbackfee=0.00002', '-printtoconsole=0')
$node = Start-Process -WindowStyle Hidden -PassThru -FilePath (Join-Path $bin 'bitcoind.exe') -ArgumentList $nodeArgs
$deadline = [DateTime]::UtcNow.AddSeconds(30)
while (-not (Test-Path (Join-Path $data 'regtest\.cookie'))) {
    if ($node.HasExited -or [DateTime]::UtcNow -gt $deadline) {
        throw 'Regtest startup failed. Check the Bitcoin debug log.'
    }
    Start-Sleep -Milliseconds 100
}

function Invoke-ExchangeRegtest {
    $result = & $cli -regtest "-datadir=$data" -rpcport=18443 -rpcwait -rpcwaittimeout=30 @args
    if ($LASTEXITCODE -ne 0) { throw 'Regtest RPC failed' }
    $result
}
if ((Invoke-ExchangeRegtest getblockchaininfo | ConvertFrom-Json).chain -ne 'regtest') {
    throw 'Expected Bitcoin regtest'
}
Invoke-ExchangeRegtest createwallet qubiqoin
Invoke-ExchangeRegtest generatetoaddress 101 (Invoke-ExchangeRegtest getnewaddress) | Out-Null
Invoke-ExchangeRegtest getbalances
```

The initial blocks give the test wallet a spendable mining reward. Both
QBQ wallets in this exercise share one Bitcoin Core wallet. Bitcoin
settlement returns to that same Core wallet. This setup tests the contract
paths and does not simulate independent operators. Separate participants
would each need their own wallet and synchronized nodes following the
same two test chains.

Set the cookie **path** before launching the wallet. Never paste the
cookie contents into the desktop, a ticket or a web page.

```powershell
$env:QBQ_BITCOIN_REGTEST_COOKIE = Join-Path $data 'regtest\.cookie'
$env:QBQ_BITCOIN_WALLET = 'qubiqoin'
& .\target\release\qubiqoin-wallet.exe --network devnet --data-dir $qbq --dna-p2p-port 42746 --dna-api-port 42747
```

1. Check the **Devnet** badge and wait for **Full DNA** to synchronize.
   Keep inbound networking disabled in this local exercise. Light DNA
   cannot validate Exchange deposits.
2. Create a wallet named **Seller**. Record and confirm its test recovery
   phrase. Under **Mining**, select CPU and **Start mining**. Wait until
   the available balance exceeds 1 QBQ plus fees, then stop mining.
3. In the wallet selector choose **Add a wallet**, create **Buyer** and
   complete its backup. Use the selector to switch between roles. Each
   wallet has its own saved tickets. Switching clears unsaved form entries.
4. Open **Bitcoin → Refresh balance** and check for funded regtest BTC.
   **Add Bitcoin** requests a receiving address owned by Core. Ordinary
   **Send Bitcoin** prepares an unsigned payment. Use the contract flow below
   for funding a swap.

## 2. Agree on the terms

1. As **Buyer**, open **Publish an offer → Buy QBQ → Generate public keys**.
   Save the **QBQ key ID** and **BTC public key** for the seller. Ignore the
   buyer's generated seller hash.
2. Switch to **Seller**. Choose **Publish an offer → Sell QBQ → Generate
   public keys**. Enter `1` QBQ, `0.001` BTC and the buyer's two public
   keys. Choose **Build terms** once. Save **Copy terms** and send those
   exact public terms to the buyer through an authenticated channel.
3. On each side, select the correct role, paste the same terms, then
   choose **Inspect terms**. Compare both amounts, all four keys, the
   seller hash, start time, both lock addresses and all deadlines. The
   QBQ address starts with `dqbq1` and the BTC address with `bcrt1`.
   Rebuilding terms changes the time and can change both destinations.
4. Open **Descriptor and refund times**, save **Copy descriptor**, then
   choose **Import descriptor** in each wallet. Allow the rescan to
   finish. Keep the terms, descriptor, encrypted `wallet-<id>.qbqw`
   files from the lab's `qbq\devnet\wallets` directory and a separate
   Bitcoin Core backup. Take a wallet backup after key generation. Quit
   the wallet before copying its files and reopen it with the same
   arguments. Confirm the backup checkbox only after saving the data.

The desktop schedules the start **T** 90 minutes after building terms.
Budget time for **six confirmations on each chain before T**. The seller's
wallet generates and saves a random 32-byte secret. Only its SHA-256
hash belongs in the terms. A recovery phrase alone cannot reconstruct
the secret or the partner's keys. Use fresh keys and a fresh secret for
every contract. Keep unsigned PSBTs private as they can identify accounts.

## 3. Fund QBQ first

As **Seller**, inspect the agreed terms again, confirm the backup and choose
**Review QBQ funding**. Check the lock address, amount, fee and change
before approving the wallet's signing review. Record the transaction ID
from the result or **History**. Mine on devnet until the deposit has at
least six confirmations. Stop mining during the next checks to keep the
local tip stable.

```powershell
$qid = Read-Host 'QBQ funding txid'
$fund = Invoke-RestMethod "http://127.0.0.1:42747/v1/tx/$qid"
$fund.confirmations
$fund.outputs | Format-Table index, address, value, spent, spent_by
```

Find the exact QBQ lock address with value `100000000` qubits. Check
`spent` is false and `spent_by` is empty. Save its **outpoint** as
`txid:index` using the actual zero-based output index. Never assume the
first output is the deposit. Give the buyer this outpoint.

## 4. Prepare and sign the Bitcoin deposit

As **Buyer**, choose **Buy QBQ**, paste the original terms, inspect and
confirm the backup. Enter the seller's **QBQ outpoint** under **Funded
offer**, then choose **Prepare BTC PSBT**. The desktop checks the QBQ
output before asking Core for a partially signed Bitcoin transaction.
It checks the recipient, amount, change ownership and fee using Core's
decoded PSBT v0 or v2 representation. Funding uses 2 sat/vB and rejects
fees above 25% of the payment or 100,000 satoshis.

The desktop records the public terms before showing the funding plan.
It rejects a changed amount, participant key, secret hash or deadline
for an existing draft, and ties the Bitcoin draft to its QBQ outpoint.
If you lose an unsigned file, check the Core wallet and its pending
transactions first. Choose **Replace unsigned PSBT** only when you are
certain no payment was broadcast and all prior copies were discarded.
Creating a replacement cannot invalidate a previous file. Stop funding
once the agreed start time has arrived.

Choose **Copy PSBT** and inspect it locally. In this isolated test the
PowerShell variable holds the unsigned base64 PSBT.

```powershell
$psbt = (Get-Clipboard -Raw).Trim()
Invoke-ExchangeRegtest decodepsbt $psbt
```

Compare the exact BTC contract address and `0.00100000` BTC amount,
fee and any change with your own records. Stop on a discrepancy. Only
after verification, sign with the test Core wallet, finalize, broadcast
and mine six blocks.

```powershell
$signed = Invoke-ExchangeRegtest walletprocesspsbt $psbt | ConvertFrom-Json
if (-not $signed.complete) { throw 'Incomplete Bitcoin signatures' }
$final = Invoke-ExchangeRegtest finalizepsbt $signed.psbt | ConvertFrom-Json
if (-not $final.complete -or !$final.hex) { throw 'Incomplete Bitcoin transaction' }
$bid = Invoke-ExchangeRegtest sendrawtransaction $final.hex
Invoke-ExchangeRegtest generatetoaddress 6 (Invoke-ExchangeRegtest getnewaddress) | Out-Null
$payment = Invoke-ExchangeRegtest getrawtransaction $bid 1 | ConvertFrom-Json
$payment.confirmations
$payment.vout | Select-Object n, value, @{Name='Address'; Expression={$_.scriptPubKey.address}}
Write-Output $bid
```

Find the matching address and amount. Enter `txid:n` as the **BTC outpoint**.
Keep both outpoints and exchange them with the seller. See the Core
references for [decoding](https://bitcoincore.org/en/doc/32.0.0/rpc/rawtransactions/decodepsbt/),
[signing](https://bitcoincore.org/en/doc/32.0.0/rpc/wallet/walletprocesspsbt/)
and [finalizing](https://bitcoincore.org/en/doc/32.0.0/rpc/rawtransactions/finalizepsbt/).

## 5. Publish, select and settle

1. **Seller, before T.** Paste the original terms, choose **Sell QBQ**,
   enter both outpoints and choose **Verify and publish locally**.
   Under **Your swaps → Public ticket and transaction IDs**, copy the
   ticket to the buyer. The ticket includes the original side, `sell`.
2. **Buyer, before T.** Paste the **whole ticket**, inspect it and verify
   the auto-filled outpoints. Choose **Verify and publish locally**.
   Pasting the full ticket preserves its side. Each wallet admits only
   a named participant, requires both deposits to be confirmed and
   refuses a repeated participant key, hashlock or outpoint in its local book.
3. **At T.** Choose **Your swaps → Verify spends** to recheck both
   deposits. The book hides offers whose checks are over five minutes old.
   In **Exchange** or **Quick Swap**, select the whole offer. The book
   groups offers by the maker's side. Quick Swap shows **Buy QBQ** for
   the buyer and **Sell QBQ** for the seller, based on your wallet keys.
   Choose **Review swap → Check both deposits**. Selection is local.
   The seller must select the ticket on the seller's own desktop before
   claiming BTC.
4. **Seller.** In **Your swaps**, choose **Claim Bitcoin → Sign and broadcast**
   only after checking both deposits. This transaction publishes the
   secret. Copy **BTC spend** from the transaction details. Mine six
   regtest blocks with the `generatetoaddress 6` command above. Share
   the spending transaction ID with the buyer. Bitcoin settlement uses
   2 sat/vB, deducted from the contract output.
5. **Both.** Use **Verify spends** with the BTC spending txid. Leave
   **QBQ spend** empty while that output remains unspent. Before day 49
   the expected states are BTC `claimed` and QBQ `locked`.
6. **Buyer, day 49.** Advance the devnet chain by mining current blocks.
   Use **Verify spends** again. When QBQ median time past reaches the
   claim time, choose **Claim QBQ** and complete the signing review.
   Mine six confirmations and share the QBQ spending txid. Both wallets
   should verify both spending IDs. **Trade history** requires both claims
   to have six confirmations.

## Contract and verification rules

The public JSON ticket has exactly three fields, `terms`, `deposits`
and `side`. Use lowercase hex for hashes, transaction IDs and keys.

| Field | Representation |
|---|---|
| `terms.qbq_qubits`, `terms.btc_sats` | Integer amounts, minimum 100,000 qubits and 2,000 satoshis. |
| `terms.listed_at` | T as integer Unix seconds. |
| `terms.hashlock` | SHA-256 digest of the seller secret, 32 bytes. Also the local order ID. |
| `terms.seller_qbq`, `terms.buyer_qbq` | Distinct 32-byte QBQ key IDs. |
| `terms.seller_btc`, `terms.buyer_btc` | Distinct 33-byte compressed Bitcoin public keys. |
| `deposits.qbq_txid`, `deposits.btc_txid` | Funding transaction IDs, 32 bytes each. |
| `deposits.qbq_index`, `deposits.btc_index` | Zero-based unsigned 32-bit output indexes. |
| `side` | `sell` or `buy` from the maker's perspective. |

The [contract builder](../../crates/qubiqoin-swap/src/lib.rs) reconstructs
the scripts from `terms`. The ticket's side is display metadata and
cannot change signing authority. The [desktop](../../apps/qubiqoin-wallet/src/echange.rs)
derives each regtest signing key from that QBQ wallet's seed and key ID.
Core supplies funding inputs and fresh owned payout addresses.

For local API clients, `GET /api/echange` returns stored summaries and a
`role` derived from the active wallet. Expect `seller`, `buyer` or `null`.
The local API paths and stored ticket format are unchanged.
`POST /api/echange/publish` takes a `ticket`. For recovery add
`recovery: true` and any confirmed `qbq_spend` or `btc_spend` txids
**alongside** the ticket. `POST /api/echange/refresh` takes the hashlock
as `id` and the same optional spending IDs. A spending ID has no output
index. Keep the desktop session token local. The
[integration test](../../apps/qubiqoin-wallet/tests/echange_devnet.py)
shows the complete authenticated request sequence.

| Time relative to T | Enforced behavior |
|---|---|
| −2 h | Earliest wallet preparation of the deposits. |
| By T | Funding preparation closes at T. Both deposits must pass admission by then. A later import is recovery only. |
| T through just before +18 h | Wallet can sign a seller BTC claim after selection. It reserves six hours before the BTC refund time. |
| Bitcoin median time past greater than +24 h | Buyer refund becomes valid on Bitcoin. |
| QBQ median time past at least +49 days | Buyer claim becomes valid with the secret and buyer signatures. |
| QBQ median time past at least +50 days | Seller refund becomes valid with seller signatures. |

One day is 86,400 seconds. The QBQ policy uses two absolute-time branches.
Both enforce the full lock. On Bitcoin, P2WSH checks either the 32-byte
preimage and seller signature, or a buyer signature with a timestamp
lock under [BIP 65](https://bips.dev/65/) and [BIP 113](https://bips.dev/113/).
The BTC claim cutoff is wallet policy. The claim branch itself has no
expiry. Once either refund opens, the two branches on that chain can race.

The [observer](../../apps/qubiqoin-wallet/src/observer.rs) retrieves QBQ
blocks matching verified headers and checks the full DNA's output status.
It checks authenticated loopback Core RPC results against the active
regtest chain, recomputes transaction and witness IDs and matches actual
spending inputs. It rechecks both tips and expires observations after
60 seconds. The [settlement engine](../../crates/qubiqoin-swap/src/settlement.rs)
checks both scripts, exact amounts and spending branches. Funding BTC
and revealing the secret require chain clocks within two hours of local
time. If a chain was idle, mine enough new blocks for its median to catch
up. A clock change alone cannot unlock QBQ.

## Cancellation, recovery and risks

| Situation | Action |
|---|---|
| Cancelled locally | **Cancel listing** hides the offer in that wallet. Notify the other participant separately. Keep the ticket and use **Refunds** to monitor deadlines. |
| Both deposits exist but admission was missed or a ticket was lost | Import the descriptor and wait for rescan. Paste the ticket or original terms and both outpoints under **Publish an offer**. Expand **Recovery with existing claims or refunds**, supply any confirmed spending IDs, then choose **Recover ticket**. It is saved as cancelled. For a ticket already present, use **Verify spends** instead. |
| BTC was never claimed | After the Bitcoin deadline, mine current regtest blocks. With a saved ticket, use **Check and refund Bitcoin** as buyer even if Full DNA is unavailable. The desktop checks the exact output, six confirmations, active chain and median time in Core before submission. Confirm and record the refund txid. The unpaid seller can use **Refund QBQ** from day 50. |
| Only QBQ was funded | Under **Refunds → Recover an unfilled deposit**, choose **Sell QBQ**, inspect the original terms, import the descriptor and enter the QBQ outpoint. From day 50, use **Unfilled QBQ refund** only if no BTC was received. This path relies on the seller's declaration and refuses an outpoint or hash linked to a saved ticket, even when cancelled. |
| BTC already paid | Preserve the confirmed BTC claim ID. Verify it and claim QBQ promptly at day 49, even for a recovered ticket. A paid seller must never use the unfilled refund path. |
| Missing or pending transaction | Check the transaction ID saved before the Bitcoin broadcast. An RPC timeout can occur after acceptance. Check Core and its mempool and wait for confirmations. If Core confirms the output is still unspent and no transaction is pending, clear the spend field under **Verify spends** and recheck. Never use the deposit txid in this field. |

No service watches these deadlines. A leaked secret, reorganized claim,
malicious participant, missed claim window, stale chain or lost backup
can cause loss. A BTC claim can disclose the secret before confirmation.
The independent chains cannot reverse that disclosure. An operator of
both test nodes can also control block production. Tickets reveal a link
between ledgers. Keep them private. Local summaries and the
[reference price](echange-price.md) cannot authorize a spend. A single
listing does not establish a price.

To pause, quit the desktop, then run `Invoke-ExchangeRegtest stop`. Keep
the lab directory. To resume, reuse the original paths, restart the node
with the same arguments and check `Invoke-ExchangeRegtest listwallets`.
If needed run `Invoke-ExchangeRegtest loadwallet qubiqoin`. Reopen the
desktop with the same cookie path and QBQ data directory.

## Repeatable tests

From the repository root, with the manual lab stopped and `$bin` pointing
to the Core executables, run the following commands.

```powershell
$env:QBQ_REGTEST_BIN = $bin
cargo test --locked -p qubiqoin-swap --test contracts -- --include-ignored
cargo test --locked -p qubiqoin-wallet --lib -- echange:: observer:: bitcoin:: --include-ignored
node --test apps/qubiqoin-wallet/tests/price.test.mjs
python apps/qubiqoin-wallet/tests/echange_devnet.py
python apps/qubiqoin-wallet/tests/echange_devnet.py --refund
```

The Rust tests validate QBQ spends at simulated day-49 and day-50 median
times and mine both Bitcoin paths on disposable regtest nodes. A separate
native SegWit test checks the built-in account's local signing code on
regtest. It verifies that Core refuses an altered recipient amount and
confirms the original two-input payment and change. The
[desktop test](../../apps/qubiqoin-wallet/tests/echange_devnet.py) uses
two temporary QBQ wallets, mines both deposits, claims BTC, recovers
the ticket and checks early QBQ spends are refused. The second run cancels
both local listings, advances the isolated Bitcoin regtest clock, mines a
real refund and verifies a second refund fails. It uses an abbreviated
listing countdown and does not wait seven weeks. It expects all three
executables in `target\release` or `QUBIQOIN_WALLET_TEST_BIN_DIR`.
Optional `--shots` also needs Edge, Python's `websocket-client` and port
42783. It overwrites the Exchange and swap screenshots under `docs/images`.
