# Connect your Bitcoin Core wallet

{{visual:bitcoin}}

The **Bitcoin** page connects to a Bitcoin Core wallet running on your own computer. Core holds the receiving keys and signs ordinary Bitcoin payments. Keep a separate Core backup. The QUBIQOIN recovery phrase cannot restore that wallet.

For an Echange exercise, use **QBQ devnet with Bitcoin regtest**. Regtest coins have no real value. The separate Bitcoin connection on QBQ mainnet can show a balance, request a receiving address and prepare an unsigned payment. Mainnet Echange trading is disabled.

## Choose the matching network

| Desktop network | Local Core connection | Environment variable for the cookie path |
|---|---|---|
| QBQ devnet | Bitcoin regtest on port 18443 | `QBQ_BITCOIN_REGTEST_COOKIE` |
| QBQ mainnet | Bitcoin mainnet on port 8332 | `QBQ_BITCOIN_MAIN_COOKIE` |

1. Start Bitcoin Core on the matching network. Wait for synchronization. For swaps, enable transaction indexing with `-txindex=1` and let the index catch up. The swap tests used Bitcoin Core 32.1.
2. Load a Core wallet named `qubiqoin`. For a different name, set `QBQ_BITCOIN_WALLET` before opening QUBIQOIN. Use only letters, digits, hyphens and underscores.
3. Set the matching variable to the **file path** of Core's `.cookie` file. Never copy its contents into a message, a wallet field or a website. Keep the RPC service on loopback.
4. Start QUBIQOIN from the same environment. Unlock a wallet, open **Bitcoin** and choose **Refresh balance**. Check the displayed network and read the pending amount separately.

For example, if your isolated regtest data directory is `C:\QBQ-Lab\bitcoin`, the cookie path is normally `C:\QBQ-Lab\bitcoin\regtest\.cookie`. In PowerShell, set the path before starting the desktop from that shell.

```powershell
$env:QBQ_BITCOIN_REGTEST_COOKIE = 'C:\QBQ-Lab\bitcoin\regtest\.cookie'
$env:QBQ_BITCOIN_WALLET = 'qubiqoin'
```

## Receive Bitcoin

Choose **Add bitcoin** on the desktop. Core generates a fresh address and QUBIQOIN verifies that the connected wallet owns it. Compare the full address with the one in Core and check the network before sharing the QR code. Regtest receiving addresses generated here start with `bcrt1`.

A newly received payment may appear as pending. Choose **Refresh balance** after confirmation. If you switch between two QBQ wallets in one desktop installation, check which Core wallet is connected. A different QBQ wallet does not automatically select a different Bitcoin wallet.

## Review an unsigned payment

1. Under **Send out**, enter the recipient and the BTC amount. Use a decimal point and at most eight fractional digits. Enter `0.001` for 100,000 satoshis.
2. Choose **Prepare PSBT**. A PSBT is a partially signed Bitcoin transaction. This step produces an unsigned payment for your review. It does not broadcast anything.
3. Use **Copy PSBT** and inspect the transaction independently in Core. Check every input, the destination, the amount, any change address and the total fee. An unsigned PSBT can disclose account details. Keep it private.
4. Sign and broadcast in Core only after the review. Record the transaction ID. If the result is unclear, check Core's transaction history before preparing another payment.

For a payment of **100,000 satoshis** with an illustrative fee of **300 satoshis**, the recipient gets 100,000 and your balance falls by 100,300, or 0.00100300 BTC. The wallet requests 2 satoshis per virtual byte. The actual fee depends on transaction size. A PSBT with a fee above either 25% of the payment or 100,000 satoshis is refused.

## If the connection fails

Check that Core is running, the wallet is loaded, the network matches and the cookie path is readable. Restart QUBIQOIN if you changed its environment. The desktop connects to `127.0.0.1` and does not accept a custom remote RPC address.

To fund an Echange order, use [the contract funding screen]({{doc:visual-swap-funding}}). **Prepare BTC PSBT** there first verifies the seller's locked QBQ deposit. An ordinary **Send out** payment skips that contract check.
