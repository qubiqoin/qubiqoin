# Choose a connection in QUBIQOIN Wallet for Windows

On a fresh desktop installation, Mainnet opens a connection screen before any chain download. **Full DNA** is selected by default. Closing the window without choosing keeps the screen for next time. Existing installations keep their saved mode, node and peer settings.

| Mode | What runs on your computer | What to expect |
| --- | --- | --- |
| **Full DNA** | A local node downloads the chain and verifies every block, transaction and signature. | Initial sync takes time and storage grows with the chain. Your node can serve peers and provide mining work. |
| **Light DNA** | The wallet verifies the network, genesis block, header chain and proofs for the data it uses. It requests filters and relevant blocks from a node you choose. | Lower storage needs. The remote node can see your IP address and requests, delay responses or withhold data. It can also give an incomplete view of the network. |

Both modes keep wallet keys and transaction signing on your computer. Light DNA relies on proof of work and the chosen node for availability. It skips full validation of unrelated transactions. Wait for the wallet to sync before relying on the displayed balance. A pending transaction can still be dropped.

## Start Full DNA

1. Review the connection options and choose **Start Full DNA**. Your node automatically looks for peers through `seed1.qubiqoin.com:40333`.
2. Keep **Let other nodes connect to mine** enabled to help other nodes sync, or clear it for outbound connections only. Downloading blocks works either way.
3. **Ask my router to open the peer port** is off by default. Enable it only on a network you manage. This allows UPnP or NAT-PMP to request an inbound port mapping.

For connection issues, open **DNA → Connections**. Check that DNS works and outbound TCP to the seed is allowed. **Use seed address** fills the peer field. You can add another known peer as `host:port`. Choosing **Add** saves it and restarts Full DNA. The peer port is separate from the wallet API.

## Start Light DNA

1. Select **Light DNA**. Keep the project API at `https://api.qubiqoin.com` or enter the origin of a trusted Mainnet node. Omit credentials, paths, queries and fragments. HTTP is limited to loopback and private network addresses.
2. Choose **Use Light DNA**. The wallet checks headers and requests wallet data without starting its own node. On a fresh profile this avoids downloading the full chain.
3. The project API supports wallet reads and transaction relay. A custom node must also allow submission for sends. Relay acceptance does not confirm a payment. The public project API provides no mining work. Use Full DNA to mine.

## Change modes or recover a connection

Use **Change connection** on the welcome screen or when an offline node is reported before unlock. After unlocking, open **DNA** and select a mode. To change the Light node, edit its address or choose **Use project node**, then **Save node**. The wallet uses the selected node and does not silently switch to another provider.

Switching to Light stops the local node and leaves existing chain files on disk. Switching back to Full resumes from the saved data. Your wallet files and history stay in place. The desktop setup choice applies to Mainnet. A new headless profile and Devnet retain their existing startup behavior.
