# Desktop contracts and payment channel tests

**Practice on devnet before using real QBQ.** Q-Vault, Q-Inheritance and
Q-Escrow use the existing QBQ consensus rules. The desktop wallet requires
[Full DNA](light-wallet.md) for contract payments. On mainnet the local node
must have a peer, report itself synced and agree with the wallet's recent
verified tip. A disconnected node or an incorrect clock can prevent signing.
These templates do not enable Bitcoin swaps or automatic transfers.

All participants must see the same chain. For a rehearsal, open separate
devnet wallets connected to the same local DNA. Two private chains can have
different deposits even if the addresses match.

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
   Confirm everyone sees their own key beside the correct role before funding.
   A mistyped ID or lost signing quorum can make the deposit inaccessible.
4. Select **Fund**, review the fee and sign. Wait for a confirmed deposit
   before relying on the payment. A block height is independent of wall time.
   Allow time for a deposit to confirm before an absolute lock opens. The
   wallet checks the lock again at signing, but a delayed confirmation can
   leave less protection than intended. Future withdrawal fees can rise.
5. Choose **Spend** beside one deposit. The payout uses the entire deposit
   less the fee. For multiple signers, the first signer selects **Sign and
   export PSQT** and privately passes the complete Base64 [partially signed
   transaction](spec/psqt.md) to the next signer. Each signer selects the
   same deposit and payout independently and pastes the latest PSQT. Check
   the full address and fee before approving. A shared signature cannot be
   recalled. The final signer reviews and sends the transaction.

## Recover a deposit

Restore the participant's wallet using its own recovery phrase and any
original passphrase. Select the original network and let Full DNA sync.
Open the relevant screen and choose **Import descriptor**. Verify the
participants and terms, save the backed-up descriptor and wait for the
rescan. Check the confirmed deposit against its original transaction and
output number. A phrase restores one participant's keys. It cannot recreate
other people's keys, the threshold or the timelocks. A restored wallet still
needs every signature required by the rule.

## Verify the desktop workflows

The Rust tests mine an isolated devnet, exercise lock boundaries, restore a
funded vault and reject signature tampering. Mainnet checks use offline
descriptors and simulated node status. The Python test starts fresh release
binaries on loopback and uses three disposable wallets, a local node and a
CPU miner. It confirms a 2-of-3 vault payout, an arbiter-assisted escrow
refund and an inheritance owner withdrawal. It requires free ports 42766
and 42767. Neither test sends live funds.

```sh
cargo test --locked --release -p qubiqoin-wallet --lib plans::
cargo build --locked --release -p qubiqoin-wallet -p qubiqoind -p qubiqoin-miner
python apps/qubiqoin-wallet/tests/contracts_devnet.py
```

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

Run the separate channel experiment from the repository root.

```sh
cargo test --locked --release -p qubiqoin-wallet --lib channel:: -- --nocapture
```

In one standalone run on an Intel Core i9-13900K, three 37,419-byte updates
took **1.963 s, 1.911 s and 2.191 s** for local signing plus verification.
Merchant verification alone took **2.683 ms, 2.600 ms and 3.881 ms**.
With other tests running, totals ranged from 3.18 to 3.65 seconds. These
samples exclude transport, funding and settlement. An accepted update still
requires an on-chain transaction for final payment.
