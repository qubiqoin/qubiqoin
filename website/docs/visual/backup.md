# What a wallet backup restores

A successful restore should give you control of the same addresses on the same network. A familiar wallet name or a copied balance alone tells you very little. Record a receiving address privately before moving a wallet so you can compare it afterwards.

{{visual:backup}}

## Separate the records

| Record | What it helps recover | How to handle it |
|---|---|---|
| Recovery words | The keys derived from those words | Keep the exact order offline and away from cameras. |
| Chrome wallet backup | Account 0, first receive address, no extra passphrase | Record all 24 word-number pairs offline. Use the verified extension to restore a Chrome wallet, and the desktop app for a desktop backup. |
| Encrypted wallet and password | Access to the saved wallet file | Store an offline copy and protect the password separately. |
| Labels and contacts | Your own interpretation of old payments | Keep a private copy of records you rely on. |
| Built-in Bitcoin | The same mainnet address derived from your QUBIQOIN words | Restore the original wallet in QBQ Desktop. |
| Bitcoin Core backup | Control of your separate Core wallet | Follow the backup procedure for that Core wallet. |
| Mainnet Exchanger lock | Encrypted `.qbqlock` file for one signed return | Keep the file, the deposit and return IDs, and the original wallet backup. For a QBQ sale also save the complete descriptor and owner key path. |
| Test swap records | The two deposits, deadlines and claim paths | Keep the full ticket and required secrets safe throughout the contract. |

Wallet recovery words are never a website sign-in. A public Q-ID card, a Talks account and a read-only desktop pairing code cannot restore spending keys. Treat any request to send your words to a support agent as unsafe.

## Find a Mainnet return backup

When you approve **Lock** in Windows 1.3.15, the wallet writes and verifies an encrypted return before submitting the deposit. In the data directory for the selected network, look under `quote-backups/<wallet-id>/`. The file name is `QBQ-<deposit-id>.qbqlock` for both coins. A QBQ sale also saves a separate encrypted `.qbqdesc` file with the descriptor and owner key path. Keep both files. The restore button takes the `.qbqlock` file.

Use **Exchanger → Locks and returns → Save another copy** to keep the return on a separate offline device. Write down both IDs from **Details**. For a new QBQ sale, **Details** also shows the owner key path. Keep the recovery words separately. A backup alone cannot tell you whether a deposit reached the network.

## Restore a Mainnet deposit return

Open the original Windows wallet or restore its recovery words in a verified Windows installation. Wait for the wallet to sync. A QBQ lock needs Full DNA. In **Exchanger → Locks and returns**, choose **Restore return file** and select the correct `.qbqlock` file. Choose **Restore return**. Check the deposit and return IDs against your records. Importing the file cannot publish a quote or send another deposit.

Windows 1.3.15 can import earlier return files. Use 1.3.15 or newer for new QBQ locks and their recovery. New files include the owner key path (`owner_path`) so the wallet can find the correct key after restoring from recovery words. Keep the original wallet, descriptor and key path for earlier backups.

Keep the wallet selected, unlocked and connected to resume checks. The file cannot shorten the lock or guarantee confirmation. Preserve it until you have verified the return on the correct chain. For an older lock listed manually, use its original descriptor or script and recovery tools. See the [Windows handbook]({{doc:wallet-handbook}}).

## Restore several Android wallets

Keep a separate offline backup for each wallet. On the new phone, restore the first wallet and check a known receiving address. For each additional backup, tap **Switch**, enter a unique name and choose **Add wallet** to start another restore. Check the network and wait for each wallet to sync in turn.

Wallet names and address labels stay on the original phone. Record any labels you need separately and set up biometric access again for each restored wallet. Verify every wallet before clearing data on the old phone.

## Check before replacing a computer

1. Confirm the wallet name, network and a known receiving address. Record the last verified block height.
2. Use the wallet's backup checks. Keep the original installation available while you verify the replacement. Close the app before taking a file copy.
3. Use verified wallet software on a trusted machine. Restore in an isolated profile, select the original network and allow the wallet to synchronize.
4. Compare the recorded address and several old transactions. A wallet still scanning the chain may show an incomplete history.

If there is a test swap in progress, check both chain clocks and the spending records first. Losing the secret or missing the claim window can make recovery impossible. The [ticket recovery guide]({{doc:visual-swap-recovery}}) explains what a ticket can reconstruct. Keep a separate backup of the Bitcoin wallet and any private claim material.
