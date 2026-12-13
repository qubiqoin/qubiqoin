# Choose a Chrome connection

{{visual:chrome}}

If you want to check whether a public address received QBQ, use **Watch address**. You can do this with the desktop wallet closed. To see wallet labels, balances and history together, open a temporary read-only tab from an unlocked desktop wallet on the same computer.

## Install the companion

1. Open the [Chrome download page]({{org}}/chrome/) and download `qubiqoin-chrome-1.1.0.zip`. This archive is separate from the signed desktop installer. Compare its SHA-256 with the value on the download page. Stop if any character differs.
2. Extract the ZIP into a folder you intend to keep. In Chrome, open `chrome://extensions`, enable **Developer mode** and select **Load unpacked**. Select the folder containing `manifest.json`.
3. Review the permissions. The companion uses local storage and can contact `api.qubiqoin.com`. Pin QUBIQOIN in the Extensions menu and open it.

This is a manual installation. To update, verify the new ZIP, replace the files in the same folder and use **Reload** on the extension page. Chrome Web Store updates are unavailable.

## Watch one address

In **Receive** on the desktop, copy a public mainnet address beginning with `qbq1`. Enter it in **Wallet** in Chrome and select **Watch address**. You can also enter an active Q-ID such as `aurora.q`. This is an example name. Check the complete address in the companion’s **Q-ID** tab against the address you intended to watch.

Suppose a shop changes the destination of its Q-ID after you add it. Chrome continues watching the original address. If the name changes or cannot be checked, Chrome hides the name and shows a warning. To follow the new destination, verify it with the shop, choose **Forget this address** below Activity and add the name again.

| View | What to check |
|---|---|
| Wallet | The confirmed balance and up to five recent entries. Select **Explorer** for more history. |
| Q-ID | The full public address. **Save PNG** creates a card locally. Its QR code carries that address even if a name later moves. |
| Network | The block height, observed nodes and country totals from one public observer. |
| Echange | The test network notice. Desktop swaps use QBQ devnet and Bitcoin regtest only. |
| Link | The one-time code for a restricted desktop session. |

The eye button hides amounts on this screen. The public API still receives balance lookups. If Chrome says **Offline**, a dash means the result is unavailable. Check your connection and refresh before interpreting the balance.

## Open a paired desktop tab

1. On your own computer, unlock the intended wallet. Check the selected wallet and network. Select **Chrome** and then **Create pairing code**.
2. In the extension, select **Link**, paste the code into **Desktop pairing code** and choose **Open paired tab** within 90 seconds. Only use a code you just created. Keep it out of chats and screenshots.
3. The new tab opens at the wallet’s local address on `127.0.0.1`. Check the wallet name and the read-only state before continuing. The tab can show sensitive labels, balances, history, swaps and network details. Use the desktop app to sign payments.

If you create a code at 10:00:00, it expires at 10:01:30. Redeeming it at 10:01:00 consumes the code and starts a separate 15-minute session ending at 10:16:00. A second successful pairing replaces the first session.

## End access

In the desktop wallet, select **Revoke access** or lock the wallet. Switching wallets also ends access. Use this immediately if someone saw the code. Close the tab afterwards. A watched address remains in Chrome until you forget it or remove the extension.

**Never enter recovery words, a wallet password or a private key in the companion.** A Talks linking code belongs in the desktop Talks screen. It cannot open the Chrome tab.
