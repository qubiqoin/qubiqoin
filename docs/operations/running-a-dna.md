# Running a DNA (a QUBIQOIN full node) on Linux

A node of the QUBIQOIN Network is called a DNA. The program is `qubiqoind`.
This guide covers the two ways it is packaged for Linux: a container image
and a `.deb` package for Debian and Ubuntu.

> **Version scope.** The [1.2.9 relay instructions](#relay-fees-in-129)
> apply to current nodes. The Docker and Debian installation examples,
> command output and references to a future launch below record the
> 2026-12-04 prelaunch lab using commit `c73966163be1` and Devnet.
> The 0.1.0 binaries and genesis refusal in those transcripts are historical.
> Use a verified release for the intended network. See the
> [packaging procedure](linux-packages.md) and [Devnet test results](../evidence/linux-devnet.md)
> for the original environment and the QBQ-N-1 partition fix.

## Contents

- [Relay fees in 1.2.9](#relay-fees-in-129)
- [What a node needs](#what-a-node-needs)
- [Ports and firewall](#ports-and-firewall)
- [With Docker](#with-docker)
- [With the .deb package](#with-the-deb-package)
- [On a server: `deploy/server/04-node.sh`](#on-a-server-deployserver04-nodesh)
- [Countries on the DNA Map](#countries-on-the-dna-map)
- [The data directory](#the-data-directory)
- [Modes: full, archive, pruned](#modes-full-archive-pruned)
- [Health check](#health-check)
- [Logs](#logs)
- [Stopping](#stopping)
- [Automatic updates](#automatic-updates)
- [Upgrading](#upgrading)
- [Backups](#backups)
- [What this guide does not cover](#what-this-guide-does-not-cover)

## Relay fees in 1.2.9

The 1.2.9 `qubiqoind` CLI enables adaptive relay on Mainnet and Devnet by
default. Operators of nodes providing mining templates should check the
policy on the node that builds the template. An upgraded wallet alone
cannot make another node relay or mine its discounted payment.

Check a running node locally. Use port 42334 for Devnet or substitute your
configured loopback port.

```sh
curl -fsS http://127.0.0.1:40334/v1/info
curl -fsS http://127.0.0.1:40334/v1/fee
curl -fsS http://127.0.0.1:40334/v1/mempool
```

1. Verify the network, version, sync state and peers. Look for
   `adaptive.version = 1` in the fee response. Top-level `min_relay`
   stays at 1,000 for older wallets. An absent `adaptive` object means
   clients should use legacy pricing. Avoid caching adaptive quotes.
2. Monitor `adaptive.used_bytes` and both limit fields. Count all signed
   transactions plus four bytes per entry, including the candidate.
   Eligible single-owner PAY transactions can pay 1 qubit per 1,000
   signed bytes through half a template, 10 through a full template and
   1,000 beyond that. The reported tier assumes the smallest ordinary
   payment. Larger payments can cross a limit sooner.
3. Compare local queue growth, CPU, bandwidth, memory and rejected
   submissions with your usual load. Lower prices reduce the cost of
   repeatedly filling spare space. They leave signature work unchanged.
   The discount is bounded by one template of queued data. The default
   1 GiB memory pool, eviction, 72-hour expiry, eight-deep chain limit,
   37,156-qubit dust floor, full replacement increment and peer limits
   still apply. See [mempool policy](../spec/mempool-policy.md).

To require the original 1,000-qubit rate for all submissions, append
`--legacy-fees` to the node's normal arguments. With the packaged systemd
unit, append it to the existing `QUBIQOIN_EXTRA_ARGS` value in
`/etc/qubiqoin/qubiqoind.env`. Preserve the network, data directory and
other options. To restore adaptive relay remove only that flag. Plan a
controlled service restart and recheck the local endpoints. A restart
clears the in-memory pool, so monitor pending transactions by ID and
coordinate with services that submit them. Keep other relays available
during a rolling restart.

Legacy mode can reduce propagation of discounted payments and exclude
them from this node's templates. It still accepts valid blocks containing
them. Changing this setting requires no chain migration.

## What a node needs

- Linux on x86_64 with glibc 2.34 or later (Debian 12, Ubuntu 22.04 or
  later). Tested on Debian 12 and Ubuntu 24.04. No other library is needed:
  the programs link only `libc`, `libm` and `libgcc_s`.
- One TCP port reachable from other nodes (the P2P port).
- Disk for the chain. On devnet a chain of 20 blocks took 1.2 MB; there is no
  mainnet figure yet (**after launch**).
- No key and no password. A node holds no coins. The file
  `node-identity.key` in its data directory is its network identity, not a
  wallet key.

## Ports and firewall

| Network | P2P (TCP, other nodes) | API (TCP, this computer only) |
|---|---:|---:|
| mainnet | 40333 | 40334 |
| testnet | 41333 | 41334 |
| devnet | 42333 | 42334 |

- **P2P** listens on `0.0.0.0:<port>` by default. Other nodes must be able
  to reach it: allow it inbound in the firewall. With `ufw` that is
  `ufw allow 40333/tcp` (**NOT RUN** for this guide; the seed host's
  firewall is set up by `deploy/server/01-harden.sh`).
- **The API** listens on `127.0.0.1:<port>` by default and should stay
  there. It has no authentication. It serves REST under `/v1`, JSON-RPC at
  `/rpc` and a WebSocket at `/v1/ws`. If it must be public, put a reverse
  proxy in front of it that sets `X-Real-IP`; the node then applies its
  per-client limits. Do not publish the port itself.
- A node behind a home router can ask the router to open the P2P port with
  `--portmap` (**NOT RUN**: no router was involved in these tests).

## With Docker

### The image

```sh
docker build -f deploy/docker/Dockerfile --target runtime -t qbq-qubiqoin:0.1.0 .
```

(with the build arguments listed in [linux-packages.md](linux-packages.md)).
The build context is a clean checkout of the repository. The image is Debian
12 (slim) with three programs in `/usr/local/bin` and nothing else added:
`qubiqoind`, `qubiqoin-miner` and `qubiqoin-healthcheck` (a small probe that
can only send a GET to the container's own loopback). It runs as the
unprivileged user `qubiqoin` (uid and gid 40333), keeps its data in the
volume `/var/lib/qubiqoin`, and its entry point is `qubiqoind` itself, so the
node is process 1 and receives signals directly.

**After launch** an image will be published; until then build it yourself.
No image has been pushed to any registry.

### A single node (compose)

`deploy/docker/compose.node.yml` runs one node the way a server would: a
named volume, `restart: unless-stopped`, a read-only root filesystem, all
capabilities dropped, `no-new-privileges`, CPU, memory and process limits,
log rotation, the P2P port published and the API published on `127.0.0.1`
of the host only.

**After launch**, on mainnet:

```sh
docker compose -f deploy/docker/compose.node.yml up -d      # NOT RUN on a launched mainnet
```

Today that command starts a node that refuses to run. This was run:

```text
$ docker logs qbq-node-prod-main
qubiqoind: QUBIQOIN has not been launched: its genesis block is not frozen yet, so this software refuses to run it. Use --network testnet or --network devnet.
restart count: 4, last exit status: 2
```

Docker restarts it again and again because of `restart: unless-stopped`.
Until launch, run the file only on devnet. This is what was run (Git Bash on
Windows, Docker Desktop; the same in any POSIX shell):

```sh
export QUBIQOIN_NAME=qbq-node-prod QUBIQOIN_IMAGE=qbq-qubiqoin:0.1.0 \
       QUBIQOIN_NETWORK=devnet QUBIQOIN_P2P_PORT=42933 QUBIQOIN_API_PORT=42934 \
       QUBIQOIN_P2P_BIND=127.0.0.1 \
       QUBIQOIN_EXTRA_ARGS="--no-seeds --allow-private-peers" \
       QUBIQOIN_CPUS=2 QUBIQOIN_MEMORY=1g
docker compose -f deploy/docker/compose.node.yml up -d
docker port qbq-node-prod
#   42933/tcp -> 127.0.0.1:42933
#   42934/tcp -> 127.0.0.1:42934
curl -s http://127.0.0.1:42934/v1/info
#   {"best_peer_height":0,...,"chain_id":"qubiqoin-devnet-1",...,"network":"devnet",...}
```

(`QUBIQOIN_P2P_BIND=127.0.0.1` kept the test's P2P port off the network; a
real node leaves it at the default `0.0.0.0`.)

One thing to know about the API through the published port: inside the
container the node listens on `0.0.0.0` (Docker cannot forward to a
container's loopback), so a request from the host reaches the node from the
Docker bridge address, not from loopback. The node treats it as a remote
client: its per-client rate limits apply, and `/v1/node/self`, which is for
the node's own computer, answers 404. Measured:

```text
$ curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:42934/v1/node/self
404
$ docker exec qbq-node-prod qubiqoin-healthcheck --print /v1/node/self
{"advertised_endpoints":0,"dht_nodes":0,"inbound":0,"listen_port":42933,"listening":true,"local_bans":0,"mode":"full","outbound":0,...}
```

The whole sequence, with stop, restart, upgrade, backup and restore, is
`deploy/docker/tests/compose-node-test.sh` (25 checks, all passed).

### A node by hand (`docker run`)

On a Docker network with no route outside, two nodes that find each other:

```sh
docker network create --internal qbq-sig-net
docker run -d --name qbq-sig-a --network qbq-sig-net --cpus 2 \
    -v qbq-sig-a:/var/lib/qubiqoin qbq-qubiqoin:0.1.0 \
    --network devnet --no-seeds --allow-private-peers
docker run -d --name qbq-sig-b --network qbq-sig-net --cpus 2 \
    -v qbq-sig-b:/var/lib/qubiqoin qbq-qubiqoin:0.1.0 \
    --network devnet --no-seeds --allow-private-peers --peer qbq-sig-a:42333
docker exec qbq-sig-b qubiqoin-healthcheck --print /v1/info
#   {...,"height":0,...,"network":"devnet","peers":1,...,"synced":true,...,"version":"qubiqoind/0.1.0"}
docker inspect -f '{{.State.Health.Status}}' qbq-sig-a
#   healthy
docker stop -t 30 qbq-sig-b        # exit status 0; the command took 1.2 s
docker run --rm --network none qbq-qubiqoin:0.1.0     # the default command: mainnet
#   qubiqoind: QUBIQOIN has not been launched: ... (exit status 2)
```

Everything after the image name is `qubiqoind`'s own command line; see
`qubiqoind --help`. The image sets `QUBIQOIN_NETWORK=mainnet` and
`QUBIQOIN_DATA_DIR=/var/lib/qubiqoin`, which the node reads when `--network`
and `--data-dir` are not given.

### A four-node devnet with a miner

```sh
QUBIQOIN_IMAGE=qbq-qubiqoin:0.1.0 docker compose -f deploy/docker/compose.devnet.yml up -d
docker exec qbq-dn-node1 qubiqoin-healthcheck --print /v1/info
#   after 20 s: {...,"height":21,...,"network":"devnet","peers":3,...,"synced":true,...}
QUBIQOIN_IMAGE=qbq-qubiqoin:0.1.0 docker compose -f deploy/docker/compose.devnet.yml logs --tail 2 miner
QUBIQOIN_IMAGE=qbq-qubiqoin:0.1.0 docker compose -f deploy/docker/compose.devnet.yml down -v
```

Four nodes and one CPU miner on an internal Docker network, nothing
published on the host. `tools/devnet/docker_net.py` drives this file through
a real network partition, hard kills and the loss of the first node, and
with `--long-partition` through the long partition that exposed defect
QBQ-N-1.
A second devnet can run beside the first under other names
(`QUBIQOIN_DEVNET_PREFIX`, `QUBIQOIN_DEVNET_NETWORK`, `docker compose -p`;
the driver's `--name-prefix` sets all three).

### Mining next to a node

The miner is in the same image. It needs the node's API URL and a payout
address, never a key. As process 1 of a container it would ignore SIGTERM
(it has no signal handler), so start it with an init process (`--init`, or
`init: true` in compose):

```sh
docker run -d --name qbq-node-prod-miner --network container:qbq-node-prod --init \
    --cpus 2 --entrypoint qubiqoin-miner qbq-qubiqoin:0.1.0 \
    --node http://127.0.0.1:42934 --address dqbq1qvqdvzn2xfdn9ya5l3f2ewkadhlgwy0txhwxgz2s79js8fz2r25gs7ck39s \
    --backend cpu --threads 2 --json
```

`--network container:<node>` puts the miner in the node's network namespace,
so the node's API is its `127.0.0.1`, as for a miner on the same computer.
The address above is a devnet address derived from a public label; it has no
key.

An NVIDIA GPU works in the container with Docker's `--gpus all` and the
stock image (CUDA; tested on one RTX 4090 through Docker Desktop on WSL 2,
devnet parameters, 190 MH/s while other tests used the CPU). OpenCL does not: the image has no OpenCL loader, and
with one added it still found no platform in that environment.

## With the .deb package

**After launch** the package will be published with a release. Today it is
built locally ([linux-packages.md](linux-packages.md)).

```sh
cp qubiqoin_0.1.0_amd64.deb /tmp/qubiqoin.deb
apt-get update
apt-get install -y --no-install-recommends /tmp/qubiqoin.deb
```

It installs `/usr/bin/qubiqoind` and `/usr/bin/qubiqoin-miner`, two systemd
units, manual pages, and two settings files in `/etc/qubiqoin`. It creates
the system user `qubiqoin` and `/var/lib/qubiqoin`. **It enables and starts
nothing.**

```text
$ systemctl is-enabled qubiqoind.service
disabled
$ systemctl is-enabled qubiqoin-miner.service
disabled
```

### Starting the node

With the packaged settings the node is told to run mainnet and refuses. The
unit then stays stopped; it does not restart in a loop:

```text
$ systemctl start qubiqoind.service
$ systemctl status qubiqoind.service --no-pager -n 3
x qubiqoind.service - QUBIQOIN full node (DNA)
     Loaded: loaded (/lib/systemd/system/qubiqoind.service; disabled; preset: enabled)
     Active: failed (Result: exit-code) since Fri 2026-12-04 16:59:49 UTC; 7s ago
    Process: 216 ExecStart=/usr/bin/qubiqoind --data-dir /var/lib/qubiqoin/${QUBIQOIN_NETWORK} $QUBIQOIN_EXTRA_ARGS (code=exited, status=2)
qubiqoind[216]: qubiqoind: QUBIQOIN has not been launched: its genesis block is not frozen yet, so this software refuses to run it. Use --network testnet or --network devnet.
systemd[1]: qubiqoind.service: Main process exited, code=exited, status=2/INVALIDARGUMENT
systemd[1]: qubiqoind.service: Failed with result 'exit-code'.
```

On devnet, set in `/etc/qubiqoin/qubiqoind.env`:

```ini
QUBIQOIN_NETWORK=devnet
QUBIQOIN_EXTRA_ARGS=--no-seeds --allow-private-peers
```

and then:

```sh
systemctl reset-failed qubiqoind.service
systemctl start qubiqoind.service
curl -s -m 5 http://127.0.0.1:42334/v1/info
systemctl enable --now qubiqoind.service     # start now and at every boot
```

**After launch** the packaged settings (`QUBIQOIN_NETWORK=mainnet`) are the
ones to use, and the last command is all that is needed.

The service runs as `qubiqoin`, with no capabilities, `NoNewPrivileges`, a
seccomp filter, a read-only view of the system and write access to
`/var/lib/qubiqoin` only. `systemd-analyze security` rates it 1.5 (Debian
12) and 1.3 (Ubuntu 24.04), "OK".

### The miner service

`qubiqoin-miner.service` is optional and disabled. It needs a payout address
in `/etc/qubiqoin/miner.env`; without one the miner exits with status 2 and
the unit is not restarted.

```ini
QUBIQOIN_NODE=http://127.0.0.1:42334
QUBIQOIN_MINER_ADDRESS=dqbq1qvqdvzn2xfdn9ya5l3f2ewkadhlgwy0txhwxgz2s79js8fz2r25gs7ck39s
QUBIQOIN_MINER_ARGS=--backend cpu --threads 2
```

```sh
systemctl start qubiqoin-miner.service
systemctl stop qubiqoin-miner.service
```

(`systemctl enable --now qubiqoin-miner.service` starts it at every boot;
**NOT RUN** for the miner unit.)

It runs as a dynamic user that exists only while it runs, and cannot read
the node's data directory. GPU mining under this unit was **NOT RUN**.

### Removing

```sh
apt-get remove -y qubiqoin    # stops the services; KEEPS /var/lib/qubiqoin and /etc/qubiqoin
apt-get purge -y qubiqoin     # deletes both, without asking
```

The system user `qubiqoin` is kept in both cases.

## On a server: `deploy/server/04-node.sh`

For a host set up by `deploy/server/01-harden.sh` (Ubuntu 24.04, ufw
active). Copy a package to the host and send the script to a root shell:

```sh
scp qubiqoin_0.1.0_amd64.deb root@host:/root/                                  # NOT RUN: no real host was used
ssh root@host "bash -s -- /root/qubiqoin_0.1.0_amd64.deb devnet" < deploy/server/04-node.sh   # NOT RUN over ssh
```

What was run is the same thing without ssh: the script on standard input of
`bash -s -- <package> <network> [sha256]` in Ubuntu 24.04 containers with
systemd and ufw (`deploy/packaging/tests/seed-host-test.sh`, 35 checks, all
passed). The arguments are the package (`.deb` or `.tar.gz`), the network
(`mainnet` by default, `testnet`, `devnet`) and, optionally, the package's
published SHA-256, which is then checked first.

The script, in order:

1. Checks the package and runs the node inside it once in a scratch
   directory, as `nobody`, on loopback. **If the node says the network has
   not launched, the script stops and nothing on the host is changed.** That
   is what happens today with `mainnet`:

   ```text
   refusing: qubiqoind 0.1.0 says that mainnet has not launched:
   qubiqoind: QUBIQOIN has not been launched: its genesis block is not frozen yet, so this software refuses to run it. Use --network testnet or --network devnet.
   nothing on this host was changed
   ```

2. Installs the package. From the `.deb`: the programs in `/usr/bin`, the
   user `qubiqoin`, the unit `qubiqoind.service`. From the `.tar.gz`: the
   programs in `/usr/local/bin`, the same user, the same unit in
   `/etc/systemd/system`. The two kinds are not mixed on one host: the
   script refuses the other kind.
3. Writes `/etc/qubiqoin/qubiqoind.env`: the network, `--mode archive`, P2P
   on `0.0.0.0:<port>`, the API on `127.0.0.1:<port>`.
4. Fixes the ownership of `/var/lib/qubiqoin` if it is wrong. Nothing in an
   existing data directory is created, moved or deleted by the script.
5. Allows the P2P port in ufw (`<port>/tcp`, with a comment naming the
   network), removes its own rule for another network's P2P port and any
   rule that allows an API port.
6. Enables the service; starts or restarts it only if the program, the
   settings or the unit changed, or if it is not running.
7. Checks, and ends with status 0 only if all hold: the service is active
   and enabled and runs as `qubiqoin`; the API answers on loopback for the
   right network; the node is in archive mode; the P2P port listens on every
   address and can be reached on each global address of the host; the API
   port listens on 127.0.0.1 only and cannot be reached on any global
   address; ufw is active, allows the P2P port and has no rule for an API
   port; the data directory belongs to `qubiqoin`.

Its output on a devnet install, from the test of 2026-12-04 (recorded before
decision 0004 changed the devnet genesis; it is now `3f34fdb367b81939...`,
and the hash below is the old one):

```text
--- package
qubiqoin_0.1.0_amd64.deb  sha256 cc61615ef5449ee167ea10cc84e8e1e8c9378741d0abb7264753d809772c0ad3
qubiqoind 0.1.0, network devnet: launched; P2P 42333, API 127.0.0.1:42334
starting qubiqoind.service
--- qubiqoind
active
qubiqoind 0.1.0, process 596, user qubiqoin
"genesis":"fabd4908f16cc2b3 "height":0 "network":"devnet" "peers":0 "synced":true
--- checks
ok    the service is active
ok    the service is enabled
ok    it runs as the user qubiqoin
ok    the API answers on 127.0.0.1:42334 for network devnet
ok    the node is in archive mode
ok    the P2P port 42333 is listening on every address
ok    the API port 42334 listens on 127.0.0.1 only
ok    the API port is NOT reachable on 172.27.0.2
ok    the P2P port is reachable on 172.27.0.2
ok    ufw is active
ok    ufw allows 42333/tcp
ok    ufw has no rule for the API ports
ok    the data directory belongs to qubiqoin
ok    the chain database is in /var/lib/qubiqoin/devnet
--- listening
0.0.0.0:42333
127.0.0.1:42334
--- ufw
Status: active
42333/tcp                  ALLOW       Anywhere                   # qubiqoin p2p (devnet)
```

Running it again changes nothing and does not restart the node. Running it
with another network switches the service to that network, with its own
data directory below `/var/lib/qubiqoin` and its own firewall rule; the
first network's data stays where it is. To rehearse on the real host before
launch, use `devnet` or `testnet`. **After launch**, `mainnet`.

Not exercised: the real host; ssh; a host without ufw (the script's check
"ufw is active" then fails, on purpose); IPv6.

## Countries on the DNA Map

The DNA Map (`GET /v1/netmap`, the map in the desktop wallet and on
qubiqoin.com) shows **how many DNAs a node observes in each country**, each
count drawn at the centre of its country. No single DNA is ever shown with a
country or a position, and no address appears anywhere. A node knows
countries only if it is started with a table of address ranges by country:
`--geo-db <file>` (`QUBIQOIN_GEO_DB`) and the credit the table's licence asks
for, `--geo-attribution <text>` (`QUBIQOIN_GEO_ATTRIBUTION`). Without them
the map has no geography. The format is in
[../spec/api.md](../spec/api.md), section 8.

**Where the table comes from.** The DB-IP "IP to Country Lite" database
(https://db-ip.com/db/download/ip-to-country-lite), free under the Creative
Commons Attribution 4.0 licence, attribution "IP Geolocation by DB-IP
(https://db-ip.com)" wherever its data is shown. It is not in the source
repository. Every release fetches the table of its month at build time
(`tools/dev/launch/geo-table.ps1`, with the checks of `05-geo.sh`), ships it
unmodified and names its month and SHA-256 in the release notes; the licence
entry is in [../third-party-licenses.md](../third-party-licenses.md).

**Nothing is sent anywhere.** The node reads the file once at start. The
lookup happens inside its network layer, on this computer; only the
two-letter code of a peer leaves that layer, and only into the per-country
counts. The node never asks a service about an address, since that would
disclose the address to the service.

| Where | The table | How it is used |
|---|---|---|
| Desktop wallet (Windows installer or portable archive) | `geo\dbip-country-lite.csv` next to the programs | The wallet starts its own DNA with `--geo-db` and the attribution whenever the file is there, and shows the attribution under its map. Each release brings that month's table; the installer replaces it and lists it in `installed-files.txt`, and uninstalling removes it. |
| `.deb` | `/usr/share/qubiqoin/geo/dbip-country-lite.csv` | Off until you uncomment the two `QUBIQOIN_GEO_*` lines in `/etc/qubiqoin/qubiqoind.env`, then `systemctl restart qubiqoind`. The automatic update replaces only the programs: install the newest `.deb` for a newer table. |
| `.tar.gz` | `geo/dbip-country-lite.csv` | `./qubiqoind --geo-db geo/dbip-country-lite.csv --geo-attribution "IP Geolocation by DB-IP (https://db-ip.com)"` |
| A public node (seed host) | `/var/lib/qubiqoin/geo/dbip-country-lite.csv` | `deploy/server/05-geo.sh` downloads it, sets both variables and refreshes it monthly with a systemd timer. |

A development build of the wallet has no `geo` folder; its DNA then runs
without geography and the map says so. A table older than a few months
still works but gets more countries wrong, as address blocks change hands.

## The data directory

| | Docker | .deb |
|---|---|---|
| Location | the volume mounted at `/var/lib/qubiqoin` | `/var/lib/qubiqoin/<network>` |

```text
$ docker run --rm --network none --entrypoint ls -v qbq-sig-b:/d:ro qbq-qubiqoin:0.1.0 -la /d
-rw-r--r-- 1 qubiqoin qubiqoin 3686400 Dec  4 16:56 chain.redb          the chain database
-rw------- 1 qubiqoin qubiqoin      72 Dec  4 16:56 node-identity.key   the node's network identity
-rw-r--r-- 1 qubiqoin qubiqoin       0 Dec  4 16:56 node.lock           held while a node runs here
-rw------- 1 qubiqoin qubiqoin     201 Dec  4 16:56 peers.dat           the peer book, written on shutdown
```

- **One directory, one node.** A second node on the same directory ends at
  once: `qubiqoind: the data directory /var/lib/qubiqoin is in use by
  another node` (exit status 1).
- **One directory, one network.** The Docker image uses the volume itself
  as the data directory, for whichever network. Use one volume per network.
  When a node was started on testnet on a directory that held a devnet
  chain, it did not delete anything, but it moved the database aside and
  started an empty one (recorded on 2026-12-04, with the devnet genesis of
  that day):

  ```text
  WARN qubiqoin_store::chain: chain database belonged to genesis fabd4908f16cc2b3...; moved to /var/lib/qubiqoin/chain-fabd4908f16cc2b3.redb.retired and starting fresh
  WARN qubiqoin_p2p::net: the peer book could not be used (peer book belongs to another network); starting with an empty book, the file is kept as Some("/var/lib/qubiqoin/peers.dat.corrupt-1796401743")
  ```

  Starting devnet on it again did the same to the testnet database and
  began at height 0; the earlier devnet database stayed in its `.retired`
  file. Putting a `.retired` file back by hand was **NOT RUN**. The .deb
  avoids all this by using one directory per network.

## Memory for unconfirmed transactions

The node keeps up to 1 GiB of unconfirmed transaction bytes by default,
roughly 28,800 ordinary payments. At capacity it evicts the lowest
fee-rate entries with their descendants. A wallet may rebroadcast later.
`--max-mempool <MiB>` or `QUBIQOIN_MAX_MEMPOOL` sets the bound from 64 to
16,384 MiB. Allow additional memory for indexes, validation and other
node work. Increasing this limit does not enlarge the block template or
the space available at discounted rates.

## Modes: full, archive, pruned

`--mode full` (the default), `--mode archive`, or `--mode pruned`
(`--prune-keep <blocks>`, default 10080, at least 2880). In the compose file
it is `QUBIQOIN_MODE`; in the .deb, `QUBIQOIN_EXTRA_ARGS=--mode archive`.

Three nodes, one of each mode, were run together on devnet for 20 blocks.
All three followed the chain. What differed:

| Mode | Announces | `/v1/address/<address>` and `/v1/address/<address>/txs` |
|---|---|---|
| full | `full`, `mining` | 501 `not_available_in_this_mode`: "ask an archive node" |
| archive | `full`, `archive`, `mining` | answered (balance, transactions) |
| pruned | `pruned`, `mining` | 501 `not_available_in_this_mode` |

Changing the mode of an existing data directory:

| From | To | Result |
|---|---|---|
| full | pruned | accepted: `chain database: the mode changed from full to pruned, keep 10080` |
| pruned | full or archive | refused, exit status 1: `mode change refused: this database was pruned and cannot run as full: the block bodies below its window are gone. Open it as pruned, or synchronize a new full database` |
| any | pruned with `--prune-keep 100` | refused, exit status 2: `a pruned node keeps at least 2880 blocks (--prune-keep)` |

Not run: full to archive, archive to full, and a pruned node that has
actually discarded blocks (20 blocks is far below any prune window).

## Health check

The image has a Docker health check: every 30 seconds
`qubiqoin-healthcheck` asks the node's own API for `/v1/info` on the
container's loopback and is healthy when the answer is 200. The probe finds
the port from the node's command line (`--rpc`, `--network`) or from
`QUBIQOIN_NETWORK`.

```text
$ docker inspect -f '{{.State.Health.Status}}' qbq-dn-node1
healthy
$ docker exec qbq-dn-node1 qubiqoin-healthcheck --print /v1/info
{"best_peer_height":...,"height":...,"network":"devnet","peers":3,"synced":true,...}
```

`/v1/info` says whether the node is alive, at which height, with how many
peers, and whether it considers itself `synced`. `/v1/health` is something
else: the node's opinion on the health of the **chain** (block rhythm,
concentration of work, reorganizations), with the thresholds it used. On a
small devnet it says `warning`, correctly: one address mines everything.

With the .deb: `systemctl is-active qubiqoind` and
`curl -s http://127.0.0.1:<API port>/v1/info`.

## Logs

The node writes its log to standard error, one line per event, and the two
lines `qubiqoind ready api=... p2p=...` and `qubiqoind stopped` to standard
output.

```sh
docker logs --tail 3 qbq-node-prod                          # Docker
journalctl -u qubiqoind.service --no-pager -n 4             # .deb
```

(`docker logs -f` and `journalctl -f` follow the log as it grows.)

`--log-level error|warn|info|debug|trace` (or `QUBIQOIN_LOG_LEVEL`) sets how
much is written; the default is `info`. The image and the unit set
`NO_COLOR=1`: without it the log lines carry terminal colour codes, which
are noise in `docker logs` and in the journal. `compose.node.yml` keeps at
most five log files of 50 MB each.

## Stopping

`qubiqoind` handles SIGTERM and SIGINT (Ctrl-C). It saves the peer book,
closes the chain database, prints `qubiqoind stopped` and exits with status
0. There is no remote stop.

| How | Measured |
|---|---|
| `docker stop` (SIGTERM) | exit status 0 in 0.6 to 1.1 s over 10 stops (two runs of the multi-container test), including the `docker` command itself |
| `docker kill --signal=SIGINT` | exit status 0, in under 1 s |
| `docker compose stop` | exit status 0 within 7 s (the host was busy) |
| `systemctl stop qubiqoind` | Result=success, exit status 0, in 0.04 to 0.06 s (idle devnet node, no peers) |

The grace periods (90 s in `compose.node.yml` and in the unit) were never
reached. A node with a large mainnet database and many peers may take
longer; that is **after launch**.

A node that is killed instead (SIGKILL, power loss) starts again from its
database: in two runs of the multi-container test a node was killed 18
times with SIGKILL, during mining and during start-up, and came back
consistent every time, without a repair note in its log. A real power loss
was not tested.

The miner has no signal handler. Under systemd SIGTERM ends it at once.
In a container it must run behind an init process (see above); as process
1 it ignores SIGTERM and `docker stop` kills it after the grace period
(measured: 10.8 s with `-t 10`, exit status 137; behind `--init`: 2.3 s,
exit status 143).

## Automatic updates

A DNA installs new releases by itself, by default. It accepts only a
release whose manifest is signed by the project's release key compiled into
`qubiqoind`, for its own network, newer than the version it runs, with
every rule of `docs/spec/releases-and-upgrades.md` (rollback protection,
expiry, key rotation). A build without the production release key (a
developer build) never checks and never installs anything. The rules of
this section are sections 17 and 19 of that specification.

**When.** At start (the timer: 2 minutes after boot), then every 15 minutes
plus a random delay of up to 5 minutes, drawn anew each time. After failed
attempts the wait grows: 15, 30, 60, 120, then 240 minutes. A check that
finds nothing new costs a few conditional requests (`If-None-Match`,
`If-Modified-Since`); the sources answer 304 without a body.

**How, by kind of installation.**

| Installation | Who installs | What happens |
|---|---|---|
| `.deb` (`/usr/bin/qubiqoind`), or `04-node.sh` with a `.tar.gz` (`/usr/local/bin/qubiqoind`) | `qubiqoin-update.timer` starts `qubiqoin-update.service`, as root | `qubiqoind self-update --service qubiqoind.service --miner-service qubiqoin-miner.service`: download, verify, take `qubiqoind` (and `qubiqoin-miner`) out of the signed `linux-x64-tar` archive, run the new node once in a scratch folder on loopback (it must print its version and `qubiqoind ready`), replace both programs atomically keeping `<name>.previous`, restart the services that were running, and wait up to 180 s for `GET /v1/info` to answer with the new version. If it does not, the previous programs are put back, the service is restarted again, and that version is not tried again on this host |
| A program the node may replace (unpacked by hand, its folder writable by the account it runs under; Linux or Windows) | the node itself | The same check, download, extraction and trial start, by a thread of the node. Then the node stops cleanly (P2P, API, chain database flushed and closed), replaces its program and, under systemd, exits with status 75, on which the unit restarts it (`RestartForceExitStatus=75`); without systemd it starts the new version with the same arguments, waits until its API answers with the new version, and ends; if the new version does not answer, it is stopped, the previous program is put back and the node starts again in the version it was |
| Part of the desktop wallet on Windows | the wallet's installer | The wallet starts its DNA with `--auto-update off`; the installer replaces wallet, DNA and miner together. A node next to an `installed-files.txt` of the installer never replaces itself |
| Docker image | nobody | The program belongs to root and the node runs as `qubiqoin`: the node says in its log that it cannot replace its own program. Update the image |

The unprivileged node of a `.deb` never gets write access to `/usr/bin`:
only the root-owned update service writes there. `dpkg --verify qubiqoin`
reports the two programs as changed after an automatic update; installing a
newer `.deb` by hand is always possible.

**Seeing it.**

```sh
systemctl list-timers qubiqoin-update.timer     # when the next check runs
journalctl -u qubiqoin-update -n 20             # what each run did, one line each
qubiqoind self-update --check-only              # check now, as root, change nothing
journalctl -u qubiqoind | grep 'automatic update'   # a node that updates itself
```

Each run prints one line, for example `qubiqoind self-update: QUBIQOIN 0.1.0
is the newest release`, `... QUBIQOIN 0.2.0 is installed and
qubiqoind.service answers with it`, or the reason nothing was installed. A
mandatory release (a consensus upgrade) says so: `a mandatory release: a
node that stays on an older version falls behind the network`. When no
current signed release information has been obtained for 7 days, every run
logs the staleness warning of the specification (section 9). A failed
installation leaves `qubiqoin-update.service` in the failed state
(`systemctl --failed`).

**Controlling it.** In `/etc/qubiqoin/qubiqoind.env`, read by both the node
and the update service:

| Setting | Effect |
|---|---|
| (nothing) | Install automatically. The default |
| `QUBIQOIN_AUTO_UPDATE=notify` | Check and log only; install nothing |
| `QUBIQOIN_AUTO_UPDATE=off` | No checks at all |
| `QUBIQOIN_UPDATE_INTERVAL=60` | Minutes between checks of a node that updates itself (at least 15; `off` for none) |

For the timer: `systemctl edit qubiqoin-update.timer` with `[Timer]`,
`OnUnitActiveSec=`, `OnUnitActiveSec=60min` checks less often;
`systemctl disable --now qubiqoin-update.timer` stops it (a package upgrade
keeps it disabled); `AUTO_UPDATE=off bash 04-node.sh ...` installs without
enabling it. On the command line of a node: `--auto-update install|notify|off`
and `--update-interval MINUTES|off`. To go back by hand after an update:
`systemctl stop qubiqoind && mv /usr/bin/qubiqoind.previous /usr/bin/qubiqoind
&& systemctl start qubiqoind`. To let a version that failed be tried again:
`rm /var/lib/qubiqoin-update/failed-version`.

**Hive OS.** The Hive OS package contains the miner only, and Hive OS
installs it from the Installation URL of the Flight Sheet and checks its
checksum before every start. Nothing on a rig updates itself: a new release
is installed by changing that URL (see `integrations/hiveos/README.md`). A
node on the rig follows the rules above for its kind of installation.

What was run, on 2026-12-05: the unit tests of the update path (schedule,
conditional requests, extraction, atomic replacement and rollback in
temporary folders, and the whole path with a TEST-signed release over an
in-memory network); the package's units under a real systemd in a Debian 12
container (`deploy/packaging/tests/systemd-container.sh`: the timer is
enabled and active after installation, and `qubiqoin-update.service` runs
under its hardening and ends with status 0 and the line `this build has no
release key: it never checks for or installs updates`). Not run: an
installation by the timer or by a node under systemd, which needs a build
with the production release key and a published release; neither exists.

## Upgrading

**Docker.** Build or pull the new image and run the same compose file
again; Compose replaces the container and keeps the volume. Run with a
second tag of the same image (there is no second version yet):

```sh
docker tag qbq-qubiqoin:0.1.0 qbq-qubiqoin:0.1.0-upgrade-test
QUBIQOIN_IMAGE=qbq-qubiqoin:0.1.0-upgrade-test docker compose -f deploy/docker/compose.node.yml up -d
```

The node came back healthy at the same height and tip, with the same
`node-identity.key`.

**.deb.** Install the new package over the old one:

```sh
dpkg -i /tmp/qubiqoin.deb
```

A node that was running is restarted on the new program (process 1076, then
1120 in the test) and stays enabled; a miner that was stopped is not
started; the data directory and the settings are untouched.

An upgrade between two different versions, and a change of the database
format between versions, are **after launch**: only one version exists.
Normally nothing has to be done by hand: see
[Automatic updates](#automatic-updates).

## Backups

What is worth keeping is the data directory. A node can always download the
chain again from its peers, so a backup saves time, not coins: **a node
holds no coins and no wallet**. Stop the node first, so that the database
is closed. (The variables of the compose example above are still set; the
test used a temporary directory where `$PWD/backup` stands here.)

```sh
docker compose -f deploy/docker/compose.node.yml stop
docker run --rm --network none --user 0:0 --entrypoint tar \
    -v qbq-node-prod-data:/data:ro -v "$PWD/backup:/backup" qbq-qubiqoin:0.1.0 \
    -C /data -czf /backup/qubiqoin-devnet-data.tar.gz .
docker compose -f deploy/docker/compose.node.yml up -d
```

Restore into a new volume and start a node on it:

```sh
docker volume create qbq-node-prod-restore-data
docker run --rm --network none --user 0:0 --entrypoint tar \
    -v qbq-node-prod-restore-data:/data -v "$PWD/backup:/backup:ro" qbq-qubiqoin:0.1.0 \
    -C /data -xzf /backup/qubiqoin-devnet-data.tar.gz
docker run -d --name qbq-node-prod-restore --network none \
    -v qbq-node-prod-restore-data:/var/lib/qubiqoin qbq-qubiqoin:0.1.0 \
    --network devnet --no-seeds --allow-private-peers
```

The restored node had the same height (14) and tip as the original, and its
supply accounting added up. Do not run the original and a restored copy at
the same time on one network: they share `node-identity.key`.

With the .deb the same applies to `/var/lib/qubiqoin/<network>` after
`systemctl stop qubiqoind` (a `tar` of that directory was **NOT RUN**).
Copying the database of a running node was **NOT RUN** and is not
recommended.

## What this guide does not cover

Not tested, so not described: mainnet and testnet with real peers, DNS
seeds, IPv6, NAT and `--portmap`, `--relay`, `--reach` behind a reverse
proxy, a firewall, disk and memory needs on a long chain, a pruned node that
has pruned, running on a real server rather than in containers on one
computer, ARM, and distributions other than Debian 12 and Ubuntu 24.04.
