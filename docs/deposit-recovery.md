# QBQ Windows · Deposit recovery

The original Windows wallet can recover a previous deposit without a public listing. A listing deadline never shortens an on-chain time lock. No one needs a separate payment to unlock a deposit.

1. Select and unlock the original wallet. Open **Deposit recovery**. If a return is already tracked, verify the deposit ID and return ID. Keep an independent encrypted copy using **Save another copy**.
2. If a return is missing, choose **Find my returns**. The wallet checks local encrypted backups for BTC and QBQ. With synchronized Full DNA, it also checks public QBQ output references against the keys in the selected wallet. The service retains each reference until 24 hours after its lock opens. The wallet never sends it the keys or the result of the comparison.
3. If a matching QBQ contract appears, compare the output, amount and time. Choose **Open Vault** or **Restore to Vault**. Restoration saves the contract without signing a payment. Keep a separate copy of your descriptor.
4. A tracked automatic return requires the wallet to be online, selected and unlocked. After maturity, check for a confirmed or pending return before using **Review return** in Vault for an untracked QBQ contract. Check the destination and fee before authorizing. Network time, confirmation delays and fee changes can affect completion.
5. **Advanced · Import a backup** accepts a previously saved encrypted `.qbqlock`. A missing Bitcoin return may need the original encrypted file or the original recovery software. The QBQ Vault cannot spend BTC.

A missing result does not prove a deposit is lost. Check the original device and the correct wallet. Never enter recovery words on a website.
