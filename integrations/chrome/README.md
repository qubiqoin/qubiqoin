# QUBIQOIN for Chrome

The Manifest V3 companion can follow a public QBQ mainnet address directly.
An optional paired tab opens the desktop wallet running on this computer.
Both features work without importing any private key into Chrome. Never
type recovery words, a wallet password or a GitHub token into the extension.

## Install the preview

1. Download `qubiqoin-chrome-1.1.0-preview.1.zip` from the project's
   [preview release](https://github.com/qubiqoin/qubiqoin/releases/tag/v1.1.0-preview.1).
   Check the published digest before extracting it to a permanent folder.
2. Open `chrome://extensions`. Enable Developer mode and choose **Load
   unpacked**. Pick the extracted folder containing `manifest.json`.
3. Pin QUBIQOIN from the Extensions menu. For an update, replace the
   extracted files with a verified release and reload the extension.

This is an unpacked preview. There is no automatic Chrome Web Store update.

## Watch a balance

Enter a public `qbq1…` address or active name ending in `.q` and choose
**Watch address**. The extension checks the address checksum locally.
For a name it first requests the current target and then pins that address.
If the name expires or moves, the address stays pinned and the card loses
its name. Use **Forget this address** below Activity to remove it or switch
to a different one.

The first tab shows the confirmed balance and up to five recent entries.
Pending amounts and immature payouts are separate from that balance. The
eye hides amounts in the current view. **Explorer** opens the full history.
**Q-ID** renders a 1200 × 700 PNG locally with an address-only QR code.
Check the entire address before sharing the image. A card is a snapshot.

The **Network** map shows counts from one observer. Marks indicate country
centers. The bundled flag font works on Windows. The top sound control
enables short local tones, off by default.

## Connect the desktop app

1. Open the preview desktop wallet and unlock it. In **Chrome**, issue
   a pairing code. Treat the code as private.
2. Open **Link** in this extension. Paste the code and select **Open
   paired tab** within 90 seconds.
3. Chrome opens a tab at the wallet's own IPv4 loopback address. The code
   travels in a URL fragment and the wallet page replaces it with a
   short-lived, restricted session. A new pairing replaces the old one.
   Lock the desktop wallet or revoke pairing to end access early.

The tab expires after 15 minutes. It can inspect wallet data but cannot
sign a payment, reveal private keys or unlock a wallet. Keep the computer
and Chrome profile private. Never link using a code supplied by another
person. **Echange** describes the test-only QBQ devnet and Bitcoin regtest
preview. No mainnet swap or Bitcoin deposit is available in the extension.

## Data and permissions

The extension uses `storage` for the watched public address, optional
Q-ID and sound preference. Only the profile's local storage is used.
Removing the extension removes those preferences. The pairing code is
cleared immediately on submission and is never written to extension
storage. The desktop session lives in the separate local tab.

The only host permission is `https://api.qubiqoin.com/*`. The public
node sees your IP address and any address or name you query. While the
view is visible, it refreshes every 60 seconds. The data comes from this
observer and the extension does not validate blocks itself. When the node
is unavailable the balance is shown as unavailable. The extension has
no content scripts, page-reading permission, analytics, key vault or
background polling. Explicit links open project pages and the DB-IP credit.

## Build and test

The source uses shared project assets. Run these commands at repository
root and load the generated directory, `.local/preview/chrome/`, in Chrome.
The ZIP is its sibling. Packaging requires only Python's standard library.

```sh
python integrations/chrome/build.py
python -m pip install playwright
python -m playwright install chromium
python integrations/chrome/test_chrome.py
```

The test loads the ZIP in a clean Chrome for Testing profile. It exercises
checksum rejection, name resolution, balance, history, address persistence,
PNG export, sound, country rendering, offline handling, pairing navigation
and removal. The default API data is simulated. Two optional switches
enable integration checks.

* `--live` looks up a public address using the project's live API and
  saves the observed network view in `docs/images/chrome.png`.
* `--desktop` starts a disposable Windows devnet wallet with the repository's
  debug UI and release node. Build `qubiqoin-wallet` in debug mode and
  `qubiqoind` and `qubiqoin-miner` in release mode first. The test uses ports
  42960 and 42961 and checks pairing, restricted controls, denial of a
  privileged API, and revocation on lock.
