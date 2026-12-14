# QUBIQOIN Mobile 1.2.3 for Android

**Stable Android release** · `android-v1.2.3` · Version code `4`

[Download the APK](https://github.com/qubiqoin/qubiqoin/releases/download/android-v1.2.3/QUBIQOIN-1.2.3-android.apk) · [Android-SHA256SUMS](https://github.com/qubiqoin/qubiqoin/releases/download/android-v1.2.3/Android-SHA256SUMS) · [Android guide](../../integrations/android/README.md)

You can now keep several QBQ wallets on one phone, label your addresses and choose exactly which address pays. This release updates Android only. The desktop and node versions are unchanged.

| Wallet | My addresses | Wallets | Send from |
| --- | --- | --- | --- |
| ![Active wallet and balance](../../integrations/android/screenshots/android-home.png) | ![Find an address by type or label](../../integrations/android/screenshots/android-addresses.png) | ![Switch wallets on one phone](../../integrations/android/screenshots/android-wallets.png) | ![Choose a payment source](../../integrations/android/screenshots/android-source.png) |

## Choose a receiving address

Open **Wallet → My addresses**. Tap **New address** to generate a receiving address and make it the default. To return to an earlier address, select it and tap **Use for receiving**. You can search by address or label, check the available balance and copy the full address. Use **Save label** to keep a name on this phone.

Q-Pay uses a dedicated address for each invoice. Change from a payment goes to the wallet’s change addresses. You can inspect these separately under **Invoices** and **Change**. Neither kind replaces your default receiving QR.

## Decide which funds to spend

Use **Pay from here** on a funded address or **Choose address** under **Send from** in Send or Q-Split. A selected address must cover every recipient and the full network fee. If it falls short, the wallet asks you to choose again. **Auto** can combine spendable coins from several addresses in the active wallet.

Check **Paying from** on the review screen. It lists the actual input addresses, which become publicly linked when used together. The wallet rechecks those inputs before signing and submission. Available funds can include eligible change from your earlier payments. Incoming funds from other wallets still need confirmation.

## Switch wallets

Tap **Switch** beside the wallet name or go to **More → Wallets**. Use **Add wallet** to create or restore another wallet. Only the active wallet syncs and checks incoming payments. The app checks for duplicate backups on this phone before restoring. Complete unfinished backups from older versions before adding a wallet. Switching clears the previous review.

Switching normally locks the wallet you leave. **Keep wallets unlocked** lets you switch between up to four individually unlocked wallets while the app stays in the foreground. Every payment still needs separate approval. Tap **Lock all** or move the app into the background to lock them together.

**Back up each new wallet’s 24 recovery tokens separately.** A new address in the same wallet uses the existing phrase. A phrase restores keys for that wallet. Names, labels, saved requests, default receiving choices and biometric setup stay on the device.

## Verify and install

The standalone APK supports Android 9 or later on `arm64-v8a` and `x86_64`. [Verify the file and signing certificate](../../integrations/android/README.md#verify-and-upgrade) before installing.

| Check | Expected value |
| --- | --- |
| Package | `org.qubiqoin.mobile` |
| File | `QUBIQOIN-1.2.3-android.apk` |
| APK SHA-256 | `bfbdc2c3fae25ea4beddcd031400cf95ef77fac9fcc9e83bff933b4866bc70a9` |
| Signing certificate SHA-256 | `0e86279ac55c8b7806df83460cddf1bbc52c9827d6c7888ffeaaa1cc1ce96029` |

Check your offline backup before updating. Install the verified APK over the previous standalone release. The existing wallet appears as **Main wallet** and keeps its original files and settings. If Android refuses the upgrade, keep the existing app and its data intact. Uninstalling or clearing storage removes every local wallet.

The native tests checked session locking, address restrictions and a 1,000-recipient payment funded by verified change on a private devnet. The public mainnet check was read-only. The software has no independent audit.
