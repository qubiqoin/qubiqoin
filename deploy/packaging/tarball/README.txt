QUBIQOIN @VERSION@ for Linux (x86_64)
====================================

  qubiqoind         the full node of the QUBIQOIN Network (a "DNA")
  qubiqoin-miner    the miner: CPU, NVIDIA (CUDA) or any GPU (OpenCL)
  systemd/          unit files for both, as the .deb package installs them
  SHA256SUMS        checksums of the two programs
  LICENSE-MIT, LICENSE-APACHE, NOTICE

The programs need glibc 2.34 or later (Debian 12, Ubuntu 22.04 and later)
and nothing else. For GPU mining the miner loads the NVIDIA driver or an
OpenCL loader (libOpenCL.so.1) when it starts; neither is needed otherwise.

THE NETWORK HAS NOT LAUNCHED. There is no mainnet yet, and qubiqoind refuses
to run mainnet until its genesis block is frozen:

  $ ./qubiqoind
  qubiqoind: QUBIQOIN has not been launched: its genesis block is not frozen
  yet, so this software refuses to run it. Use --network testnet or
  --network devnet.
  (exit status 2)

A private development network on this computer (coins have no value):

  ./qubiqoind --network devnet --no-seeds --allow-private-peers \
      --data-dir ./devnet-data
  ./qubiqoin-miner --node http://127.0.0.1:42334 --backend cpu --threads 2 \
      --address <a dqbq1... address>

The node stops cleanly on Ctrl-C or SIGTERM. Its API listens on 127.0.0.1
only; its P2P port is 40333 (mainnet), 41333 (testnet) or 42333 (devnet).

The miner needs a payout address and nothing else. It never needs, reads or
accepts a private key or a recovery phrase.

Check the download:

  sha256sum -c SHA256SUMS

Documentation: https://qubiqoin.org/docs/
Source:        https://github.com/qubiqoin/qubiqoin
License:       MIT or Apache-2.0, at your option
