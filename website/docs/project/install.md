# Install QUBIQOIN

Choose the software for the job. The Windows desktop wallet includes a Full DNA and a miner. Linux packages include the DNA and miner. A DNA is a network node. A mining rig only needs a public payout address and a connection to a DNA.

## Verify the file

Start at [Downloads]({{org}}/download/). Match the version and filename with the signed release manifest. Follow [Verify a download]({{doc:rel-verify}}) to check the signature and compare the file’s SHA-256. If a check fails, stop before running or extracting the file.

The [Chrome wallet]({{org}}/chrome/) is available separately as an unpacked extension. Check the SHA-256 of `qubiqoin-chrome-1.3.3.zip` against the digest on the Chrome download page. The desktop release manifest excludes the Chrome ZIP.

## Windows desktop

1. Choose the installer for Windows x64. Close any running QUBIQOIN wallet before updating. Keep your backup safe.
2. After verification, run the installer. Review the destination and shortcuts, select Install, then Finish. The [Windows guide]({{org}}/wallet/#install-windows) explains SmartScreen and how to check the file before proceeding.
3. Launch the wallet. After an update, unlock your existing wallet as usual. You never need to import recovery words for an update. On a first installation, choose a network and create a wallet or restore a backup. Review the [wallet handbook]({{doc:wallet-handbook}}) before receiving funds.

The portable ZIP needs no installation. Extract it into its own folder. Keep `qubiqoin-wallet.exe`, `qubiqoind.exe` and `qubiqoin-miner.exe` together and launch `qubiqoin-wallet.exe`. Wallet data lives under `%APPDATA%\QUBIQOIN`, with separate folders per network. Uninstalling the application leaves that data in place.

## Linux and Hive OS

Use the [Linux and Docker guide]({{doc:linux-docker}}) for a Debian package, standalone archive or private test network. To mine on a rig, follow the [Hive OS instructions]({{org}}/wallet/#hiveos). Choose the verified custom miner package and enter a public payout address on the same network as the DNA. Never copy wallet keys or recovery words to the rig.
