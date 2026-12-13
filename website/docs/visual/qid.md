# Register a Q-ID and share its card

{{visual:qid}}

A Q-ID gives people a short name to enter in Send. The chain records who controls the name and which address receives payments. These two roles can belong to different wallets. Check both before you share a card or change a record.

## Look up a name

Open **Q-ID** in the desktop wallet. Enter the part before `.q` in **Find a name**, then select **Look up**. For this walkthrough, enter `aurora`. The name is an example and may already belong to somebody.

Use 3 to 32 lowercase English letters, digits or single internal hyphens. A leading or trailing hyphen is invalid. Read the [name rules]({{doc:qid-rules}}) before choosing a name that resembles a business or a person. A similar spelling can resolve to a completely different address.

Read the status and the network. A name on devnet has no effect on the corresponding mainnet name. If the result says **Registered**, inspect the destination and whether the wallet marks the name as yours. If it says **Available**, another user could still have a registration in progress.

## Budget for both transactions

Select **Register** only for a name you want to claim. Read the name fee and estimated transaction costs before signing. The six letters in `aurora` put it in the {{spec:name_fee_qbq.5}} QBQ name-fee tier. Keep additional QBQ available for the two transactions. The [fee schedule]({{doc:qid-fees}}) explains shorter names and renewals.

The wallet first publishes a commitment. It keeps the information needed to reveal your name later, including a random value called a salt. Keep the local wallet data intact while registration is in progress. Read the [recovery bundle guide]({{doc:spec-descriptors}}) before moving an open commitment to another computer.

## Follow the registration

Watch **Registrations** in the Q-ID screen. Keep the wallet connected, synced and able to sign during the registration. If you quit or lock it, return to the same wallet and check the registration state before trying again.

For a mainnet example, suppose a block includes your commitment at height 8,500. The minimum age is {{spec:commit_min}} blocks.

| Height | What happens |
|---|---|
| 8,500 | The commitment is in the chain. The readable name is still hidden. |
| 8,505 | Five blocks have passed. The commitment is too young for the reveal. |
| 8,506 | The reveal can first be included if all other checks pass. |
| After a valid reveal | Check **Your names** for the active record, its address and expiry height. |

The reveal window also has an upper limit of {{spec:commit_max}} blocks after the commit. The first valid registration included in the chain wins. If a step fails, read its status and check the current record before starting another registration. See [commit and reveal]({{doc:qid-commit}}) for failed or expired commitments.

## Make and check the card

1. Find your active name in **Your names**. Compare **Resolves to** with the address that should receive payments. A name can point to a wallet other than the owner’s.
2. Select **Q-ID card**. Verify the spelling, network and complete address on the card. Scan its QR code with a second device and compare the result.
3. Select **Save PNG**. Where your system supports file sharing, you can also choose **Share**. If sharing fails, send the saved image as a file.
4. Ask the recipient to look up the name again before paying. A copied image keeps its original address even if the record changes.

You can also generate a card for an active name through the [public Q-ID lookup]({{com}}/q-id/). Anyone can do so. Possession of the image proves neither ownership of the name nor control of the receiving address.

## Keep the record current

| Goal | Action | Check afterwards |
|---|---|---|
| Send future payments elsewhere | **Change address** | Confirm the new target on the chain, make a fresh card and retire old copies. |
| Keep the name | **Renew** | Verify that the expiry height increased. The owner can still renew during grace, but the name stops resolving in that period. |
| Give control to another person | **Transfer** | Verify the new owner before signing. Once confirmed, the new owner controls the name. |

Read [expiry and renewal]({{doc:qid-expiry}}) and [transfers and sales]({{doc:qid-sales}}) before changing ownership. If a name has expired or its target differs from the address on a card, pause the payment and contact the recipient.
