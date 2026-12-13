# QUBIQOIN for Google Play

Version 1.2.2, code 3, package `org.qubiqoin.mobile`. The signed Android App Bundle is private release material. Its SHA-256 is `978e100e423f4cade57189c3959eb2849caade6f5f3a10e732edade8d7b298a1`. Use the AAB in Play Console, never the debug APK, private signing key or recovery words. This build is a non-custodial QBQ wallet. A completed local checklist is not Play approval.

## Publisher checks

1. Use a verified [Organization account](https://support.google.com/googleplay/android-developer/answer/13634885?hl=en) for a cryptocurrency wallet. Check the publisher identity, D‑U‑N‑S record where required, support email, website and public contact details against the [developer account requirements](https://support.google.com/googleplay/android-developer/answer/13628312?hl=en). Do not invent an affiliation or license.
2. In App content, complete the [Financial features declaration](https://support.google.com/googleplay/android-developer/answer/16329703?hl=en). Select **Cryptocurrency wallet**. This release has no exchange, brokerage, asset sales, rewards, mining or custody. Where the country form offers the non-custodial wallet option, document how the user alone controls signing. Confirm every additional applicable feature in the live form. Check each distribution country and its current requirements before enabling it. Leave unresolved regions out.
3. Choose Finance. Complete the content rating questionnaire accurately. The proposed audience is adults. Confirm this reflects the publisher's target audience. This version includes no ads, subscriptions, marketplace, in-app purchases or user-generated feed. The network fee belongs to the QBQ transaction.
4. Use the public [privacy policy](https://qubiqoin.org/privacy/#android) in the store and app. Confirm the named publisher and contact route match the listing. Complete Data safety for the final binary and actual service configuration. Review the notes below with whoever runs the node and any network provider.
5. Upload to internal testing first. Confirm [Play App Signing](https://support.google.com/googleplay/android-developer/answer/9842756) before the first rollout. Play distribution can use a different app signing certificate from the direct APK. Matching only the upload key does not guarantee an in-place upgrade. Check package name, version code and app signing certificate before promising an upgrade. Never uninstall a funded wallet without a verified offline backup.
6. Review the pre-launch report, device coverage, crash reports, 16 KB compatibility and signing fingerprints. Test on an ARM64 phone and an emulator, including install, unlock, revoked permissions, lost connectivity, cancellation, background locking and recovery. Use isolated test funds only. Check [target API requirements](https://support.google.com/googleplay/android-developer/answer/11926878?hl=en) again at submission.

## English store listing

**App name**
QUBIQOIN Wallet

**Short description**
Send and receive QBQ, create QR requests and check confirmations on your phone.

**Full description**

QUBIQOIN Wallet lets you manage QBQ on Android without downloading a full node. Your phone creates your keys and signs your payments. There is no online wallet account.

- Receive QBQ with an address or QR code. View pending payments separately from available funds.
- Send to a QBQ address or resolve a Q-ID. Review each destination, amount and fee before signing.
- Use Q-Pay for a request with an amount and expiry. Scan a QR code or paste the request.
- Pay several recipients together with Q-Split. Check incoming payments with Q-Verify.
- Compare Standard and Q-Express fees. Check confirmations and copy transaction IDs in History.
- See your transaction history and network activity. Choose light or dark mode and optional sounds.
- Use your wallet password or set up a supported strong biometric. Each payment needs a separate approval.

Keep a private offline copy of your recovery words. If you lose them and your phone, the project cannot restore your funds. Network fees apply. Transactions are public and confirmed payments cannot be reversed by the wallet. A pending payment may disappear. The wallet checks chain data through a network node that may omit information.

**Release notes**

See incoming QBQ while your wallet is open. Review each payment and approve it with a fresh biometric check or your wallet password. New wallets use mainnet by default. The Android app now focuses on QBQ. If you used a Bitcoin address in 1.2.0, keep your original recovery phrase offline and read the desktop recovery guide before updating.

Use the [English captions and images](assets/alt-text.md). The displayed balance belongs to an empty test wallet. Review the [store asset requirements](https://support.google.com/googleplay/android-developer/answer/9866151?hl=en) before upload.

## App access notes for reviewers

No external login, region code, invitation, payment or biometric enrollment is needed to open the app. On a clean device, choose **Create wallet**, enter a new local password of at least 16 characters twice, and tap **Generate recovery phrase**. Write the disposable words down offline. Tap **Check my backup** and enter the three requested words. Confirm and allow the automatic sync to complete. Never use a personal wallet or email the words.

Open **Pay → Q-Pay**, enter 0.01 QBQ and create a request. Copy it, then paste it into **Pay → Q-Verify**. An empty wallet has no confirmed payment. No transfer is required. Check **Receive**, **History**, **Network** and **More → Settings**. Lock the app and unlock it with the local password. Camera, alerts and strong biometrics are optional. A real send requires a funded wallet. Do not send funds as part of this review. See the [access requirements](https://support.google.com/googleplay/android-developer/answer/15748846?hl=en).

## Data safety worksheet

Use the [Data safety definitions](https://support.google.com/googleplay/android-developer/answer/10787469?hl=en) and the [User Data policy](https://support.google.com/googleplay/android-developer/answer/10144311?hl=en). A wallet that holds keys locally still transmits data. Avoid a blanket “no data collected” declaration.

| Flow | Data and purpose | Form review |
| --- | --- | --- |
| Open wallet and sync | The selected node sees IP, timing, header, filter, block, output and transaction requests. Addresses are matched locally. | Core app functionality. Review identifiers, network logs and any inferred location. Verify actual retention. |
| Pay or look up a name | A requested Q-ID goes to the node. Approved signed transactions reveal public addresses, inputs and amounts. Confirmed records persist. | Review financial information, user IDs and transaction data. Document the public relay and user-initiated transfer separately from ordinary sync. |
| Open the explorer from History | The external browser connects to qubiqoin.com. The selected transaction ID or block height is used to look up public data. | This action is optional. Copying uses the system clipboard without opening the explorer. |
| Network screen | The project API receives a connection and returns aggregate country counts. | No device location permission. Check operational IP processing and logs with the provider. |
| QR, credentials, biometrics | QR decoding, recovery words and key operations stay on the phone. Android verifies the biometric. The app never receives fingerprint images. | Camera and biometric use are optional. No remote camera or biometric uploads. |
| Images and alerts | User-selected public address card export, clipboard copies and local notifications can be visible to others. | No automatic photo upload or push service. Delete exported copies separately. |

Use HTTPS for the release app. Confirm service-provider contracts, retention and the scope of any sharing exceptions before completing the form. A user's decision to broadcast a specific payment does not describe every background network request. The app creates a local file with no server account. Clearing app data deletes it and may permanently remove access. No one can erase a confirmed transaction from the public chain. Do not claim blockchain deletion or independent security certification.
