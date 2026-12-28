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

Select and unlock the original Windows wallet. Open **Exchanger → Locks and returns**. Windows 1.3.17 checks its local backup directory for signed BTC and QBQ returns automatically. Choose **Find my returns** to check again. If your deposit appears, open **Details** and compare the deposit and return IDs with your records. You can skip importing a file.

Choose **Save another copy** to keep the encrypted return on a separate offline device. Keep the recovery words separately. For a QBQ deposit made in 1.3.15, record the owner key path in **Details** and the full descriptor in **Vault**.

For both coins, Windows 1.3.15 saved a signed return in `quote-backups/<wallet-id>/QBQ-<deposit-id>.qbqlock` under the selected network’s data directory before attempting to submit a deposit. A saved copy can exist even if the deposit failed. Verify the deposit transaction on its chain. A QBQ ask also has an encrypted `.qbqdesc` file with the descriptor and owner key path. Keep both files.

## Restore a Mainnet deposit return

If the automatic search cannot find a return, check the original wallet on its original computer. To use a separate copy on another computer, restore the same wallet in a verified Windows installation and let it sync. Under **Exchanger → Locks and returns**, expand **Advanced · Import a backup**, choose **Restore return file**, select the matching `.qbqlock` and choose **Restore return**. The importer accepts earlier return files. It cannot use the `.qbqdesc` file, publish a quote or create a new deposit.

Verify both transaction IDs. Keep the original wallet selected, unlocked and online for return checks. QBQ requires synchronized Full DNA. The wallet attempts to submit the signed return once the lock opens. Confirmation can take longer or fail if fees or network conditions change.

### If both return copies are missing

![Find my returns and Restore to Vault in a Windows wallet with a simulated deposit](/s/img/wallet-lock-recovery.png)

*This example uses an invented 2.5 QBQ output. Your wallet will display the amount and time of your own matching output.*

For a QBQ deposit, sync **Full DNA** and choose **Find my returns**. Windows checks public output references against local receive keys and the chain. The public list covers previously listed QBQ outputs through 24 hours after each lock opens. The relay receives no wallet ID, key, address or matched result. It can see your IP address.

If a verified match appears, compare its exact output, amount and unlock time. Choose **Open Vault** or **Restore to Vault**. Restoring a missing descriptor cannot sign a transaction. After maturity, check that no return is pending or confirmed before using **Review return**. If no match appears, check **Vault → Saved contracts** in the original wallet. Keep the original spending software and backup for manually listed outputs. See the [Windows handbook]({{doc:wallet-handbook}}).

## Restore several Android wallets

Keep a separate offline backup for each wallet. On the new phone, restore the first wallet and check a known receiving address. For each additional backup, tap **Switch**, enter a unique name and choose **Add wallet** to start another restore. Check the network and wait for each wallet to sync in turn.

Wallet names and address labels stay on the original phone. Record any labels you need separately and set up biometric access again for each restored wallet. Verify every wallet before clearing data on the old phone.

## Check before replacing a computer

1. Confirm the wallet name, network and a known receiving address. Record the last verified block height.
2. Use the wallet's backup checks. Keep the original installation available while you verify the replacement. Close the app before taking a file copy.
3. Use verified wallet software on a trusted machine. Restore in an isolated profile, select the original network and allow the wallet to synchronize.
4. Compare the recorded address and several old transactions. A wallet still scanning the chain may show an incomplete history.

If there is a test swap in progress, check both chain clocks and the spending records first. Losing the secret or missing the claim window can make recovery impossible. The [ticket recovery guide]({{doc:visual-swap-recovery}}) explains what a ticket can reconstruct. Keep a separate backup of the Bitcoin wallet and any private claim material.
