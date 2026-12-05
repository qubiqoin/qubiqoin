QUBIQOIN @VERSION@ for Linux (x86_64)
====================================

  qubiqoind         the full node of the QUBIQOIN Network (a "DNA")
  qubiqoin-miner    the miner: CPU, NVIDIA (CUDA) or any GPU (OpenCL)
  systemd/          unit files for both, as the .deb package installs them
@GEO@  geo/              the country table of the DNA Map (see below)
@NOGEO@  SHA256SUMS        checksums of the two programs
@GEO@  SHA256SUMS        checksums of the two programs and the country table
  LICENSE-MIT, LICENSE-APACHE, NOTICE

The programs need glibc 2.34 or later (Debian 12, Ubuntu 22.04 and later)
and nothing else. For GPU mining the miner loads the NVIDIA driver or an
OpenCL loader (libOpenCL.so.1) when it starts; neither is needed otherwise.

The QUBIQOIN mainnet launched on 2026-12-05. Its genesis block is
35c24199af6d1cb24224ef879f74d78bd8e28cbbc908db5694a7d89c57fd413d.

  $ ./qubiqoind             a mainnet full node (P2P 40333, API 127.0.0.1:40334)

A private development network on this computer (coins have no value):

  ./qubiqoind --network devnet --no-seeds --allow-private-peers \
      --data-dir ./devnet-data
  ./qubiqoin-miner --node http://127.0.0.1:42334 --backend cpu --threads 2 \
      --address <a dqbq1... address>

The node stops cleanly on Ctrl-C or SIGTERM. Its API listens on 127.0.0.1
only; its P2P port is 40333 (mainnet), 41333 (testnet) or 42333 (devnet).

The miner needs a payout address and nothing else. It never needs, reads or
accepts a private key or a recovery phrase.

@GEO@geo/dbip-country-lite.csv is the DB-IP "IP to Country Lite" table of the
@GEO@month this release was built, unmodified (CC BY 4.0, IP Geolocation by
@GEO@DB-IP, https://db-ip.com). With it the node counts the nodes it observes
@GEO@per country on its network map (GET /v1/netmap); it reads the file once at
@GEO@start and never sends an address anywhere:
@GEO@
@GEO@  ./qubiqoind --geo-db geo/dbip-country-lite.csv \
@GEO@      --geo-attribution "IP Geolocation by DB-IP (https://db-ip.com)"
@GEO@
Check the download:

  sha256sum -c SHA256SUMS

Documentation: https://qubiqoin.org/docs/
Source:        https://github.com/qubiqoin/qubiqoin
License:       MIT or Apache-2.0, at your option
@GEO@               (geo/: CC BY 4.0, https://creativecommons.org/licenses/by/4.0/)
