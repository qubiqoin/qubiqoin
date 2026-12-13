# Desktop contracts and payment channel tests

**Use devnet test coins only.** The desktop wallet requires Full DNA for
funding and signing. All participants must see the same devnet chain.
Independent private chains can have different deposits even if the addresses
match. To try the workflow on one computer, use separate devnet wallets
connected to the same local DNA.

## Choose the spending rule

| Desktop screen | Who can spend | What to check |
| --- | --- | --- |
| Q-Vault | A chosen threshold of 2 to 16 independent keys, optionally from a future block height. A single key requires a lock. | A 2-of-3 vault remains usable after losing one key. A 3-of-3 vault needs all three. Every signer waits for the lock. |
| Q-Inheritance | The owner can spend at any time. An heir can also claim a deposit confirmed at height H starting at H + the chosen block delay. | Each deposit has its own delay. The owner can restart it by spending back into the contract and paying a fee. Opening the wallet has no effect. There is no death check or automatic payout. |
| Q-Escrow | Any two of buyer, seller and arbiter. The desktop offers a release to the seller or a refund to the buyer. | The chain enforces the threshold. Any two signers can agree on another payout outside the app. Check delivery separately. Swapping roles leaves the address unchanged. |

## Set up and spend

1. On each device, open the matching screen and select **Generate key ID**.
   Exchange only public IDs. Use independently generated wallets. Copies of a
   recovery phrase give the same signing authority.
2. One participant enters all IDs and selects **Review contract**. For
   inheritance this is the owner. For escrow this is the buyer. Everyone else
   uses **Import descriptor**. Compare the entire [descriptor](spec/descriptors-and-recovery.md),
   roles, keys and address through a trusted channel. A checksum catches
   copying mistakes without authenticating the sender.
3. Each participant backs up the descriptor separately and selects **Save
   contract**. Keep it private because it lets others monitor the contract.
   The recovery phrase alone cannot reconstruct the terms.
4. Select **Fund**, review the fee and sign. Wait for a confirmed deposit
   before relying on the payment. A block height is independent of wall time.
5. Choose **Spend** beside one deposit. The payout uses the entire deposit
   less the fee. For multiple signers, the first signer selects **Sign and
   export PSQT** and privately passes the complete Base64 [partially signed
   transaction](spec/psqt.md) to the next signer. Each signer selects the
   same deposit and payout independently and pastes the latest PSQT. Check
   the full address and fee before approving. A shared signature cannot be
   recalled. The final signer reviews and sends the transaction.

## One-way channel experiment

The [channel test](../apps/qubiqoin-wallet/src/channel.rs) runs entirely in
memory with public test seeds. There is no live channel service or wallet
screen. After two funding confirmations, the payer signs successive proposals
spending the same deposit. The merchant verifies each increasing cumulative
amount and credits only the difference. The test rejects tampering and replay,
settles the latest proposal on-chain, and exercises a unilateral payer refund
on a separate fork where settlement never occurred.

The test reserves four blocks for settlement. A merchant who fails to confirm
in time risks a competing refund. A working service would also need durable
state, transport, monitoring and a strategy for fee changes and reorgs.

Use the release profile to run both tests from the repository root.

```sh
cargo test --locked --release -p qubiqoin-wallet --lib plans::
cargo test --locked --release -p qubiqoin-wallet --lib channel:: -- --nocapture
```

In one standalone run on an Intel Core i9-13900K, three 37,419-byte updates
took **1.963 s, 1.911 s and 2.191 s** for local signing plus verification.
Merchant verification alone took **2.683 ms, 2.600 ms and 3.881 ms**.
With other tests running, totals ranged from 3.18 to 3.65 seconds. These
samples exclude transport, funding and settlement. An accepted update still
requires an on-chain transaction for final payment.
