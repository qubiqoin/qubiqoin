# Desktop wallet handbook

The desktop wallet keeps the keys on your computer. The [signed downloads]({{org}}/download/) page identifies the stable build. The Exchange tools in version 1.1.2 use private test networks only.

## Install and back up

1. Check the version, file name and checksum before running the Windows installer. See [verify a download]({{doc:rel-verify}}).
2. Create a new wallet or restore an existing one. For a new wallet, write the 24 recovery words in order on paper and complete the wallet’s backup check. Keep the paper separate from your computer.
3. Choose a unique wallet password. Lock the wallet when you finish. Never type recovery words into Talks, a website, the console or a pairing form.

The password protects the local file. Anyone with the recovery words can spend the coins. If you use contracts, save their recovery information separately. A recovery phrase by itself may be insufficient.

## Home and history

Check which wallet and network are selected. Switch wallets before copying an address or preparing a payment. Wait for the wallet to finish syncing. DNA is what QUBIQOIN Network calls a node. Full mode checks the chain locally. A remote data source gives you a different level of verification.

The available balance excludes funds that cannot be spent yet. Mining rewards must mature. Unconfirmed payments may change before inclusion in a block. Open History to inspect the transaction identifier and confirmations. Follow the public transaction in the [explorer]({{com}}/explorer/) if you are comfortable sending that lookup to the site’s API host.

## Receive and share a Q-ID

Use Receive for the public address and QR code. Confirm the network before sharing. A mainnet address starts with `qbq1`, a testnet address with `tqbq1`, and a devnet address with `dqbq1`.

A Q-ID is a renewable name. For a new name, commit first and wait for the required number of blocks before revealing. Monitor the registration until confirmed. Read [the Q-ID guide]({{doc:qid}}) before transferring or renewing a name.

The desktop wallet and the [Q-ID lookup]({{com}}/q-id/) can produce a PNG payment card. The card contains public information. The QR encodes the address at the time the image was created. A name may later change hands, expire or point to another address. Resolve it again before sending.

## Send

Paste an address or enter a Q-ID. Check the network and the full resolved address with the recipient through a trusted channel. Review the amount in QBQ and the fee separately. Coin control lets you choose specific spendable outputs. More inputs mean a larger transaction and more signatures.

Read every warning in the transaction review. Confirm only if you recognise the destination and amount. If broadcasting appears to fail, check History and your node before retrying to avoid paying twice.

## Mining and the network map

Choose an available CPU or GPU in Mining. Confirm the reward address and monitor shares, pending rewards and maturity separately. Stop mining before changing hardware settings. The [calculator]({{com}}/mining/#calculator) estimates expected output from hashrate and network conditions.

The [network map]({{com}}/network/) shows country totals when an observer provides them. Flags indicate countries, and the marks sit at country centres. Individual node locations are not disclosed. An unavailable observer does not mean zero nodes.

## Bitcoin

Choose **Bitcoin → Add Bitcoin** in a backed-up mainnet wallet. Compare the entire address before using the QR code. The built-in account reuses one address. Balance checks and payments share this address and your IP with Blockstream. Review the exact amount, address and fee before approving. The separate Bitcoin Core option requires its own backup. See [Bitcoin and recovery]({{doc:visual-bitcoin}}).

## Exchange

**Test networks only.** Exchange uses QBQ devnet and Bitcoin regtest. It does not provide real-money trading. Check the [swap timeline]({{com}}/echange/) before evaluating an offer.

- Review the exact offer, counterparty keys, amounts on both chains, secret hash and deadlines. A listing alone cannot prove that either chain has a funded contract.
- Verify the funding outputs against the reconstructed contracts and check that both remain unspent and sufficiently confirmed. A secret revealed on Bitcoin is public.
- The buyer’s QBQ claim is locked for 49 days after listing. Cancelling a listing cannot shorten that delay. The seller’s refund path opens one day later, 50 full days from listing.
- Check Refunds for unresolved contracts. Bitcoin’s refund path opens after one day. Refunds require a valid spend, a fee and confirmation. Follow both networks and monitor for reorganisations.

A time lock enables a new spending path when the deadline passes. It does not disable an earlier claim path. Act before the competing path opens. Read about [hash time locks]({{doc:c-htlc}}) and keep test coins separate.

Keep a separate backup for the Bitcoin Core regtest wallet. The [reference price]({{doc:echange-price}}) needs evidence of completed swaps. Always check the actual amount quoted by the selected offer.

## Talks and News

Open **Talks** in the desktop wallet or visit [Talks]({{com}}/talks/) to read the same full-screen public chat. To post, reply or react, register on the website with a unique password. Choose **Link wallet** and enter the single-use code in the wallet’s **Talks** view within three minutes. Signing out on the website ends that session and its linked wallet access. Never post a recovery phrase or linking code.

Read [News]({{com}}/news/) for release announcements. Check the signed manifest before installing stable software. See the [Talks guide]({{doc:visual-talks}}) for replies, moderation and account security.

## Console and preferences

The desktop Console exposes wallet and node diagnostics. Start with `help` to see the available commands. Check the selected network and sync status before interpreting a result. Console output may contain private information. Avoid posting it publicly. For public requests without a wallet use the [Developer Center]({{org}}/developers/).

Use Tab for suggestions and the Up and Down arrows for command history. Enter `clear` to clear the display.

| Question | Commands |
|---|---|
| Which chain and peers am I using? | `getblockchaininfo`, `getblockcount`, `getnetworkinfo`, `getconnectioncount` |
| Is my miner active? | `getmininginfo` |
| Which wallet and balance am I viewing? | `getwalletinfo`, `getaddress`, `getbalance` |
| What are the last ten transactions? | `listtransactions 10` |
| Which names are registered? | `listnames`, `resolve alex.q` |
| Which Exchange features are available? | `getmarketinfo`, `getbtcinfo` |

Settings lets you change appearance and interface sounds. The wallet offers sounds on opening, navigation, button clicks, payment success and locking or closing. Browser audio may require a first click. The extension has a sound button at the top. Chrome can stop playback when closing its popup. Always use the visible transaction status to confirm a payment.

## Chrome wallet

The [Chrome wallet]({{org}}/chrome/) can create its own encrypted wallet, sign payments and watch a public address. Only the first address is supported for signing. Use a separate password. Keep the offline backup safe. Read [the Chrome guide]({{doc:visual-chrome}}) for restoration limits.

Select Chrome in the desktop wallet and choose Create pairing code. Paste the code into Link in your own extension within 90 seconds. Read-only access expires after 15 minutes. Revoke access from the desktop wallet, lock it or switch wallets to disconnect early.
