# QUBIQOIN for Google Play

This is the publisher guide for QUBIQOIN Wallet 1.2.3, a non-custodial QBQ wallet. The [stable Android release](https://github.com/qubiqoin/qubiqoin/releases/tag/android-v1.2.3) distributes a standalone APK. The signed Android App Bundle stays private for Play Console. This checklist makes no claim of Play submission, approval or availability.

| Build identifier | Value |
| --- | --- |
| Package | `org.qubiqoin.mobile` |
| Version name / version code | `1.2.3` / `4` |
| Private signed AAB SHA-256 | `36361b6b7b04f7f30819d055d118a140c84777bc1e775252afa47190aafa8c14` |
| Standalone APK SHA-256 | `bfbdc2c3fae25ea4beddcd031400cf95ef77fac9fcc9e83bff933b4866bc70a9` |

Check the AAB digest before uploading to Play Console. Never upload the debug APK, private signing key or recovery words. The separate [APK and checksum instructions](../README.md#verify-and-upgrade) apply to direct installation.

## Publisher checks

1. Use a verified [Organization account](https://support.google.com/googleplay/android-developer/answer/13634885?hl=en) for a cryptocurrency wallet. Check the publisher identity, D‑U‑N‑S record where required, support email, website and public contact details against the [developer account requirements](https://support.google.com/googleplay/android-developer/answer/13628312?hl=en). Do not invent an affiliation or license.
2. In App content, complete the [Financial features declaration](https://support.google.com/googleplay/android-developer/answer/16329703?hl=en). Select **Cryptocurrency wallet**. This release has no exchange, brokerage, asset sales, rewards, mining or custody. Where the country form offers the non-custodial wallet option, document how the user alone controls signing. Confirm every additional applicable feature in the live form. Check each distribution country and its current requirements before enabling it. Leave unresolved regions out.
3. Choose Finance. Complete the content rating questionnaire accurately. The proposed audience is adults. Confirm this reflects the publisher's target audience. This version includes no ads, subscriptions, marketplace, in-app purchases or user-generated feed. The network fee belongs to the QBQ transaction.
4. Use the public [privacy policy](https://qubiqoin.org/privacy/#android) in the store and app. Confirm the named publisher and contact route match the listing. Complete Data safety for the final binary and actual service configuration. Review the notes below with whoever runs the node and any network provider.
5. Upload to internal testing first. Confirm [Play App Signing](https://support.google.com/googleplay/android-developer/answer/9842756) before the first rollout. Play distribution can use a different app signing certificate from the direct APK. Matching only the upload key does not guarantee an in-place upgrade. Check package name, version code and app signing certificate before promising an upgrade. Never uninstall a funded wallet without a verified offline backup.
6. Review the pre-launch report, device coverage, crash reports, 16 KB compatibility and signing fingerprints. Test on an ARM64 phone and an emulator, including install, unlock, revoked permissions, lost connectivity, cancellation, background locking and recovery. Use isolated test funds only. Check [target API requirements](https://support.google.com/googleplay/android-developer/answer/11926878?hl=en) again at submission.
7. Test an in-place upgrade from 1.2.2 using disposable wallets and matching signing identities. Verify that **Main wallet** keeps its original address and settings. Create a second wallet, check its independent backup and verify that changing wallets discards previous reviews. Test **Lock all** and background locking with **Keep wallets unlocked** enabled. Check that selecting one funded address cannot draw the fee from another.

## English store listing

**App name**
QUBIQOIN Wallet

**Short description**
Send and receive QBQ, create QR requests and check confirmations on your phone.

**Full description**

QUBIQOIN Wallet lets you manage QBQ on Android without downloading a full node. Your phone creates your keys and signs your payments. There is no online wallet account.

- Create, name and switch between wallets. Only the active wallet syncs.
- Open My addresses to generate a receiving address, save a local label and choose which QR code to share. View pending payments separately from available funds.
- Send to a QBQ address or resolve a Q-ID. Choose one address to fund the entire payment and fee, or let Auto choose inputs from the active wallet. Review the actual funding addresses, destinations and amounts.
- Use Q-Pay for a request with an amount and expiry. Scan a QR code or paste the request.
- Pay several recipients together with Q-Split. Check incoming payments with Q-Verify.
- Compare Standard and Q-Express fees. Check confirmations and copy transaction IDs in History.
- See your transaction history and network activity. Choose light or dark mode and optional sounds.
- Optionally keep up to four wallets unlocked while the app is in the foreground. Lock all or leave the app to lock them together. Each payment needs separate approval with the wallet password or a supported strong biometric.

Keep a separate private offline copy of each wallet’s recovery words. If you lose them and your phone, the project cannot restore your funds. Local names, labels and saved requests do not come back with the words. Network fees apply. Transactions are public and confirmed payments cannot be reversed by the wallet. A pending payment may disappear. The wallet checks chain data through a network node that may omit information.

**Release notes**

Add and switch wallets on one phone. My addresses lets you label addresses and choose which one receives QBQ. Use Auto or select one address to cover a payment and its fee. Check the actual funding addresses before signing. You can keep up to four wallets unlocked until you lock them or leave the app. Back up each wallet separately.

Compare the [English captions and images](assets/alt-text.md) with the current [Wallet](../screenshots/android-home.png), [My addresses](../screenshots/android-addresses.png), [Wallets](../screenshots/android-wallets.png) and [Send from](../screenshots/android-source.png) screens. Check all images for real wallet information before upload. Review the [store asset requirements](https://support.google.com/googleplay/android-developer/answer/9866151?hl=en).

## App access notes for reviewers

No external login, region code, invitation, payment or biometric enrollment is needed to open the app. On a clean device, choose **Create wallet**, enter a new local password of at least 16 characters twice, and tap **Generate recovery phrase**. Write the disposable words down offline. Tap **Check my backup** and enter the three requested words. Confirm and allow the automatic sync to complete. Never use a personal wallet or email the words.

The following checks work with empty wallets. Camera, alerts and strong biometrics are optional. Do not send funds as part of this review. See the [access requirements](https://support.google.com/googleplay/android-developer/answer/15748846?hl=en).

1. Open **Wallet → My addresses → New address**. Add a local label and tap **Save label**. Return to the address list, choose the earlier receiving address and tap **Use for receiving**. Check the address and QR on **Receive**.
2. Open **Pay → Q-Pay**, enter 0.01 QBQ and create a request. Copy it and paste it into **Pay → Q-Verify**. An empty wallet has no confirmed payment. Under **My addresses → Invoices**, find the dedicated invoice address. The default receiving address stays unchanged. Change addresses and invoice addresses cannot be selected as the default for receiving.
3. Open **Pay → Send → Choose address** to inspect the source selector. An empty wallet has no funded address to choose. A funded wallet lets the user pick one address for both the amount and fee or use **Auto**. The payment review lists the actual input addresses.
4. Tap **Switch** beside the wallet name. Turn on **Keep wallets unlocked**, name a second disposable wallet and tap **Add wallet**. Create it and complete its separate backup check. Switch between the two wallets. Use **Lock all** and check that both require unlocking. Repeat with the option enabled and send the app to the background. Both wallets lock again.

## Data safety worksheet

Use the [Data safety definitions](https://support.google.com/googleplay/android-developer/answer/10787469?hl=en) and the [User Data policy](https://support.google.com/googleplay/android-developer/answer/10144311?hl=en). A wallet that holds keys locally still transmits data. Avoid a blanket “no data collected” declaration.

| Flow | Data and purpose | Form review |
| --- | --- | --- |
| Open wallet and sync | The selected node sees IP, timing, header, filter, block, output and transaction requests. Addresses are matched locally. | Core app functionality. Review identifiers, network logs and any inferred location. Verify actual retention. |
| Switch wallets or select an address | Wallet names, address labels, receiving preferences and the list of eligible inputs stay local. Only the active wallet syncs. The phone may retain up to four unlocked sessions in memory while in the foreground. | Check that each wallet has separate settings and credentials. Distinguish local source selection from the public transaction that follows approval. |
| Pay or look up a name | A requested Q-ID goes to the node. Approved signed transactions reveal public addresses, inputs and amounts. Confirmed records persist. | Review financial information, user IDs and transaction data. Document the public relay and user-initiated transfer separately from ordinary sync. |
| Open the explorer from History | The external browser connects to qubiqoin.com. The selected transaction ID or block height is used to look up public data. | This action is optional. Copying uses the system clipboard without opening the explorer. |
| Network screen | The project API receives a connection and returns aggregate country counts. | No device location permission. Check operational IP processing and logs with the provider. |
| QR, credentials, biometrics | QR decoding, recovery words and key operations stay on the phone. Android verifies the biometric. The app never receives fingerprint images. | Camera and biometric use are optional. No remote camera or biometric uploads. |
| Images and alerts | User-selected public address card export, clipboard copies and local notifications can be visible to others. | No automatic photo upload or push service. Delete exported copies separately. |

Use HTTPS for the release app. Confirm service-provider contracts, retention and the scope of any sharing exceptions before completing the form. Review sync traffic separately from user-approved broadcasts. The app creates local wallet files without a server account. Clearing app data deletes all local wallets and settings and may permanently remove access. No one can erase a confirmed transaction from the public chain. Do not claim blockchain deletion or independent security certification.
