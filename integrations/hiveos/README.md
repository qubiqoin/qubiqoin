# QUBIQOIN (QBQ) on Hive OS

A Hive OS custom-miner package for `qubiqoin-miner`, the QUBIQOIN miner
(KryptoHash on NVIDIA through CUDA, on any GPU through OpenCL, or on the CPU).
Derived from the Hive OS integration of Genoryn Krypton; see `NOTICE`.

> **Status.** The network has not launched: there is no mainnet, and the miner
> refuses a mainnet address until the mainnet genesis block is frozen. This
> package has been tested in containers against a development network. **It
> has not been run on a real Hive OS rig**, and not on a GPU under Linux.

There is no mining pool and no pool fee. The miner gets its work from a
QUBIQOIN node, and the chain itself credits the payout address inside every
mined header. In Hive OS terms, the "pool URL" is the API URL of a QUBIQOIN
node.

## What you need

- A QUBIQOIN address: `qbq1...` on mainnet (after launch), `tqbq1...` on
  testnet, `dqbq1...` on devnet. **Never** a recovery phrase, a password or a
  key: mining needs none of them, and nothing here will ever ask for one. A
  Q-ID name (`name.q`) is not accepted: a name can change owner.
- A QUBIQOIN node whose API the rig can reach: your own on the farm's
  network, or one on the rig. There is no public node yet.
- A Hive OS image based on Ubuntu 20.04 or later (the miner needs glibc 2.31).

## Flight Sheet

| Field | Value |
|---|---|
| Coin | `QBQ` (add it under Wallets if Hive OS does not list it) |
| Wallet | your QUBIQOIN address |
| Pool | Configure in miner |
| Miner | Custom |
| Installation URL | the URL of `qubiqoin-<version>.tar.gz` (published with a release, after launch) |
| Hash algorithm | `kryptohash` |
| Wallet and worker template | `%WAL%` |
| Pool URL | the node's API URL, for example `http://192.168.1.10:40334` |
| Pass | (empty) |
| Extra config arguments | optional, for example `--backend cuda --devices 0,1` |

**Extra config arguments** are passed through to the miner, but only these
options; anything else is refused before the miner starts:

| Option | Values |
|---|---|
| `--backend` | `auto` (default: CUDA, else OpenCL, else CPU), `cpu`, `cuda`, `opencl` |
| `--devices` | GPU indices, for example `0,1` (default: all) |
| `--threads` | CPU threads when mining on the CPU |
| `--max-cpu` | upper bound on CPU use in percent, 1 to 100 |
| `--batch` | nonces per GPU launch, at least 256 (auto-tuned on CUDA when omitted) |
| `--report-interval` | seconds between hashrate reports (default 10) |

The node and the address always come from the Flight Sheet's own fields;
`--node`, `--address` and `--address-file` are not accepted as extra
arguments.

**Pool URL.** `https://` to any host, or plain `http://` only to this
computer and to private network addresses (`127.x`, `10.x`, `172.16-31.x`,
`192.168.x`). Default API ports: mainnet 40334, testnet 41334, devnet 42334.
A node listens for its API on 127.0.0.1 unless it is started with
`--rpc <address>:<port>`; keep that port inside the farm's network.

A node limits requests per client address (and per /24 network) when they do
not come from its own computer. One rig asks for work about every two
seconds, which is well inside the limit; a large farm behind one node should
watch the miner log for `rate_limited`.

## What the dashboard shows

From the miner's own `hashrate` event (every 10 seconds while it searches):

- **Hashrate**: the miner's total, in H/s. The miner does not measure each
  GPU separately, so the package reports the total only. Temperatures and
  fans come from Hive OS itself.
- **Accepted / rejected**: shares the node accepted (a found block counts as a
  share too) and shares it rejected. Stale shares are reported separately
  (`stale`); they are not a fault of the rig.
- **Uptime** and **version**.

While the miner is not searching (it waits for its node, or prepares a
dataset) it reports no hashrate, and the package reports 0 with the share
counters of the last report. If the log has been silent for a minute, the
package reports nothing rather than old numbers.

## Safety

- `h-run.sh` starts the miner only if its SHA-256 matches
  `qubiqoin-miner.sha256` in the package, and only if it is the version the
  package says.
- Only one miner runs per rig (a lock file).
- The Flight Sheet's values are checked with fixed patterns and never run as
  shell code. The config file is readable by root only.
- There is no developer fee and no hidden address: the miner refuses work
  from a node that does not pay your own address.

## Updates

Nothing in this package updates itself. Hive OS installs the miner from the
Flight Sheet's Installation URL, and `h-run.sh` refuses a miner whose
checksum or version differs from the package's, so a program replaced
behind Hive OS's back would not run. To update, put the URL of the new
release's `qubiqoin-<version>-hiveos-x64.tar.gz` into the Flight Sheet; Hive
OS downloads and installs it. Check its SHA-256 against the release's
published checksums first. Whether a release is mandatory (a consensus
upgrade) is said in its release notes. A QUBIQOIN node on the rig, installed from
the .deb or the .tar.gz, updates itself as described in
`docs/operations/running-a-dna.md`, section "Automatic updates".

## Building and testing

```sh
# The package and its checksum (Docker only; about two minutes with 12 jobs):
integrations/hiveos/build-package.sh 0.1.0 <out-dir> [<clean checkout>]

# The scripts, with a stand-in miner, in Ubuntu 20.04 (ShellCheck, 60+ checks):
integrations/hiveos/tests/run.sh

# The built package against a real devnet node, in two containers:
integrations/hiveos/tests/live.sh <out-dir>/qubiqoin-0.1.0.tar.gz <node image>
```

Verify a download:

```sh
sha256sum -c qubiqoin-<version>.tar.gz.sha256
```

Release signing with the project's release key is described in
`docs/operations/release-signing.md`; no production key exists yet, so no
package is signed.

## Troubleshooting

| The log says | Do this |
|---|---|
| `the wallet in the Flight Sheet is not a QUBIQOIN address` | Put your `qbq1...` address in the wallet; nothing else |
| `the pool URL is empty` | Put the node's API URL in the pool URL |
| `the pool URL must be https://...` | Use `https://<node>` or `http://<farm node IP>:40334` |
| `has not launched` | The address is a mainnet address and mainnet does not exist yet |
| `checking_node` / `node_unreachable` | The node cannot be reached: check the URL, the network, the node's `--rpc` address |
| `does not match its checksum` | The package is damaged: reinstall it from the official release |
| `another QUBIQOIN miner is already running` | Stop the other miner first |
| `no usable NVIDIA GPU found` | Check the driver (`nvidia-smi`), or use `--backend opencl` / `cpu` |
