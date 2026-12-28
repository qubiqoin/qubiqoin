# Linux packages and Docker

The Linux packages include a Full DNA and a miner for x86_64 with glibc 2.34 or newer. Debian 12 and Ubuntu 22.04 support the systemd services. Check the [download]({{org}}/download/) and [verify the release]({{doc:rel-verify}}) before installation.

## Debian or Ubuntu

Run the following in the folder containing the verified package. Replace the example filename with the exact filename of your release.

```sh
sudo apt install ./qubiqoin_1.3.15_amd64.deb
sudo systemctl enable --now qubiqoind
journalctl -u qubiqoind -f
```

Press Ctrl+C to stop following the log. The Full DNA continues running. It stores data under `/var/lib/qubiqoin`. Check the settings in `/etc/qubiqoin/qubiqoind.env` before exposing any service. The mainnet peer port is TCP 40333. Keep the local API on `127.0.0.1:40334`.

For mining, put your public mainnet payout address in `QUBIQOIN_MINER_ADDRESS` in `/etc/qubiqoin/miner.env`. Check the address character by character and wait for the node to sync.

```sh
sudo systemctl enable --now qubiqoin-miner
journalctl -u qubiqoin-miner -f
```

Stop mining and disable automatic startup with `sudo systemctl disable --now qubiqoin-miner`. For a standalone installation, extract the verified Linux archive, start `./qubiqoind` in the foreground and press Ctrl+C to shut it down.

## Private development network

From the root of a verified [source checkout]({{doc:dev-build}}), build a local container image with Docker and start the devnet Compose project.

```sh
docker build -f deploy/docker/Dockerfile --target runtime -t qubiqoin:local .
QUBIQOIN_IMAGE=qubiqoin:local docker compose -f deploy/docker/compose.devnet.yml up -d
docker exec qbq-dn-node1 qubiqoin-healthcheck --print /v1/info
```

This starts four development nodes and a CPU miner on an internal network with no published host ports. The default test payout address has no private key. Use your own devnet address in `QUBIQOIN_MINER_ADDRESS` before startup if you need spendable test coins.

Stop the project and keep its volumes with this command.

```sh
QUBIQOIN_IMAGE=qubiqoin:local docker compose -f deploy/docker/compose.devnet.yml down
```
