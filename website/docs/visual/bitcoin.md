# Receive and send Bitcoin

{{visual:bitcoin}}

The Windows desktop wallet has two ways to hold BTC. **Built-in** is the default on mainnet. **Bitcoin Core** connects to a separate local wallet and is required for test swaps. Check the account heading every time you switch. Switching does not transfer any coins. Mainnet swaps are disabled.

Windows can fund a Mainnet quote from the built-in account. **Exchanger → Trade → Buy QBQ → Review lock** prepares a time lock that only your key can spend. The other party cannot receive the deposit. A reservation gives you no right to their QBQ. Do not use **Send Bitcoin** to pay a quote or release a lock.

## Receive without a node

1. Unlock your mainnet wallet. Confirm the recovery backup in **Security** and keep all 24 word and number pairs offline.
2. Choose **Bitcoin → Add Bitcoin**. The wallet generates a native SegWit address and QR code locally, even offline. The address starts with `bc1q`.
3. Check the wallet name and network. Scan the QR code with the sending wallet or choose **Copy address**. Compare the entire address on both devices before sending. **Never send funds to an address or QR code in a screenshot.**
4. Send only BTC on Bitcoin mainnet. Do not send QBQ, wrapped Bitcoin or a Lightning payment to this address.

The built-in account has a single address per wallet. Repeated use and change can link your payments. Restoring the original QUBIQOIN words in the desktop wallet restores this address. The key derivation is specific to QUBIQOIN. A generic Bitcoin wallet will normally derive different keys. The built-in account has no access to BTC held in a previous Bitcoin Core wallet.

## Understand the dollar estimate

The wallet can show a USD estimate when a recent conversion rate is available. Your BTC balance comes from a separate address check. Always review the amount and fee in BTC.

## Check a deposit

Balance checks share your public Bitcoin address and IP with Blockstream. The built-in account starts in manual mode. Choose **Enable live balance** on **Bitcoin** or in the deposit window.

- **Refresh balance** on the Bitcoin page or in the deposit window requests an update once.
- **Enable live balance** saves your choice for this wallet. It checks about every 15 seconds while **Bitcoin** or **Exchanger** is visible, including when the QR code is open.
- **Stop live balance** returns to manual checks. You can still refresh when needed.

Check the time beside the balance. If a request fails, **Last known balance** shows the previous result and automatic retries slow down. **Balance unavailable** means the wallet has no result to display. The available amount excludes inputs reserved for a pending lock. Track the locked output separately in **Exchanger → Locks and returns**. Check the transaction ID, amount and confirmations for the specific deposit. Pending BTC can disappear and cannot fund a built-in payment.

## Budget for an Exchanger lock

**Max** uses confirmed, eligible inputs and deducts the funding fee. The wallet can select up to eight inputs. Check both totals and the exact debit before choosing **Lock**. A Bitcoin Core wallet is not required for this path.

With one confirmed input of 0.00100000 BTC, these two examples use the Windows 1.3.15 fee policy. The exact review depends on your inputs and whether the payment needs change.

| Amount in BTC | Lock 0.00050000 | Use Max |
| --- | --- | --- |
| Amount locked | 0.00050000 | 0.00099754 |
| Funding fee | 0.00000308 | 0.00000246 |
| Change to your account | 0.00049692 | 0 |
| Return fee | 0.00000226 | 0.00000226 |
| Return after maturity | 0.00049774 | 0.00099528 |

Check the destination in **Addresses and recovery**. Enter your wallet password once and choose **Lock** only when ready to fund. Before sending, Windows verifies an encrypted return to your own address in the network’s `quote-backups` folder. Use **Locks and returns → Save another copy** to keep the `.qbqlock` file offline. Retain your [original wallet backup]({{doc:visual-backup}}) separately.

A 24-hour quote sets the earliest return threshold at 48 hours from review. Cancellation does not shorten it. Bitcoin's median time must pass the threshold, and the signed return needs network acceptance and confirmation. A fixed fee can delay confirmation. [Bitcoin lock times]({{repo}}/blob/main/docs/security/market-locked-quotes.md).

Follow the [Exchanger guide]({{doc:wallet-handbook}}) to track a deposit or restore a return file. The fee selector below applies to ordinary Bitcoin payments.

## Review and sign

Under **Send Bitcoin**, enter a Bitcoin mainnet destination and an amount in BTC with up to eight decimal places. The minimum payment is 0.00000600 BTC. The separate **Fee rate** field accepts a whole number from 1 to 100 sat/vB. This rate applies to transaction size. The wallet selects at most eight confirmed outputs. Many small deposits may add up to more than the amount available in one payment.

Choose **Review payment**. Compare the complete address, amount, actual network fee, change and total with what you intend to pay. For example, a payment of 0.00100000 BTC with a fee of 0.00000300 BTC costs 0.00100300 BTC in all. Very small change can be included in the fee. The wallet refuses fees above either 0.00100000 BTC or a quarter of the payment.

Cancel to discard the review. To proceed, confirm with the desktop wallet password within two minutes. If you lock the wallet or switch accounts, review the payment again after you return. Signing happens on your computer. Save the transaction ID. A successful broadcast still needs confirmations. **If the result is uncertain, check the transaction ID before retrying.** Sending again could pay twice.

## Trust and recovery

Blockstream supplies the [Esplora service](https://github.com/Blockstream/esplora/blob/master/API.md). It can see the requested address, transaction IDs, IP address and any signed payment it relays. The wallet checks selected previous transactions against their IDs, scripts and amounts locally. The provider supplies the list of unspent outputs and confirmation state. It can be unavailable, omit transactions or report stale information. This account does not independently validate Bitcoin blocks.

Bitcoin uses conventional signatures. The post-quantum protections for QBQ do not extend to BTC. The desktop derives its native SegWit key from the recovery seed using the domain `QBQ/Bitcoin/main/P2WPKH/v1` and the context `account/0/receive/0`. These labels are recovery parameters. Never type your recovery words into a website.

## Optional local Bitcoin Core

On **Bitcoin**, choose **Use Bitcoin Core** to work with an existing Core account. Core holds its own keys. Keep a separate backup. Choose **Use built-in Bitcoin** to return to the mainnet account. On QBQ devnet, the only Bitcoin option is Core regtest.

## Choose the matching network

| Desktop network | Local Core connection | Environment variable for the cookie path |
|---|---|---|
| QBQ devnet | Bitcoin regtest on port 18443 | `QBQ_BITCOIN_REGTEST_COOKIE` |
| QBQ mainnet | Bitcoin mainnet on port 8332 | `QBQ_BITCOIN_MAIN_COOKIE` |

1. Start Bitcoin Core on the matching network. Wait for synchronization. For swaps, enable transaction indexing with `-txindex=1` and let the index catch up. The swap tests used Bitcoin Core 32.1.
2. Load a Core wallet named `qubiqoin`. For a different name, set `QBQ_BITCOIN_WALLET` before opening QUBIQOIN. Use only letters, digits, hyphens and underscores.
3. Standard cookie paths are detected automatically. For a custom directory, set the matching variable to the **file path** of Core's `.cookie` file. Never copy its contents into a message, a wallet field or a website. Keep the RPC service on loopback.
4. Start QUBIQOIN from the same environment. Unlock a wallet, open **Bitcoin** and choose **Refresh balance**. Check the displayed network and read the pending amount separately.

For example, if your isolated regtest data directory is `C:\QBQ-Lab\bitcoin`, the cookie path is normally `C:\QBQ-Lab\bitcoin\regtest\.cookie`. In PowerShell, set the path before starting the desktop from that shell.

```powershell
$env:QBQ_BITCOIN_REGTEST_COOKIE = 'C:\QBQ-Lab\bitcoin\regtest\.cookie'
$env:QBQ_BITCOIN_WALLET = 'qubiqoin'
```

## Receive in Core

Choose **Add Bitcoin** on the desktop. Core generates a fresh address and QUBIQOIN verifies that the connected wallet owns it. Compare the full address with the one in Core and check the network before sharing the QR code. Regtest receiving addresses generated here start with `bcrt1`.

The desktop checks local Core about every 10 seconds while its Bitcoin balance is visible. **Trusted** can include your own change. **Untrusted pending** is shown separately. If you switch between two QBQ wallets in one desktop installation, check which Core wallet is connected. A different QBQ wallet does not automatically select a different Bitcoin wallet.

## Review an unsigned payment

1. Under **Send Bitcoin**, enter the recipient and the BTC amount. Use a decimal point and at most eight fractional digits. Enter `0.001` for 0.00100000 BTC.
2. Choose **Prepare PSBT**. A PSBT is a partially signed Bitcoin transaction. This step produces an unsigned payment for your review. It does not broadcast anything.
3. Use **Copy PSBT** and inspect the transaction independently in Core. Check every input, the destination, the amount, any change address and the total fee. An unsigned PSBT can disclose account details. Keep it private.
4. Sign and broadcast in Core only after the review. Record the transaction ID. If the result is unclear, check Core's transaction history before preparing another payment.

For a payment of **0.00100000 BTC** with an illustrative fee of **0.00000300 BTC**, your balance falls by 0.00100300 BTC. The wallet requests 2 sat/vB. The actual fee depends on transaction size. A PSBT with a fee above either 25% of the payment or 0.00100000 BTC is refused.

## If the connection fails

Check that Core is running, the wallet is loaded, the network matches and the cookie path is readable. Restart QUBIQOIN if you changed its environment. The desktop connects to `127.0.0.1` and does not accept a custom remote RPC address.

To fund a test swap on QBQ devnet and Bitcoin regtest, use [the contract funding screen]({{doc:visual-swap-funding}}). **Prepare BTC PSBT** there first verifies the seller's locked QBQ deposit. An ordinary **Send Bitcoin** payment skips that contract check.
