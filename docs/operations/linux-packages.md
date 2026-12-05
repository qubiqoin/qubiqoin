# Linux packages: how they are built and checked

What is produced for Linux (x86_64), from one build:

| Artifact | What it is |
|---|---|
| container image | `qubiqoind`, `qubiqoin-miner` and a health probe on Debian 12 slim |
| `qubiqoin_<version>_amd64.deb` | the two programs, the node and miner units, and the automatic update (`qubiqoin-update.service` and `.timer`), for Debian and Ubuntu |
| `qubiqoin-<version>-linux-x86_64.tar.gz` | the two programs, licenses, a README, the unit files |
| `qubiqoin-<version>.tar.gz` (Hive OS) | the miner built for older systems, with the Hive OS scripts |

> **Status.** Pre-launch. Nothing here has been published, pushed to a
> registry or signed: no production release key exists
> ([release-signing.md](release-signing.md)). The numbers below are from one
> build host on 2026-12-04, commit
> `c73966163be120beb5bbce14702bb07dcfe53d54ff5ba43f4f4f66e866f38d3a`,
> which contains the fix of the partition defect QBQ-N-1.
> How to run the results: [running-a-dna.md](running-a-dna.md). Test
> evidence: [../evidence/linux-devnet.md](../evidence/linux-devnet.md).
>
> The same build and the same checks had been run on two earlier commits
> that day (`59a621a` and `bad61e6`), with the same results in every
> packaging check, byte-identical rebuilds included. Their artifacts are
> superseded and not described here.

## Where things are

| Path | Contents |
|---|---|
| `deploy/docker/Dockerfile` | the build: stages `builder`, `runtime`, `test`, `packager`, `dist` |
| `deploy/docker/healthcheck.rs` | the health probe (standard library only) |
| `deploy/docker/compose.node.yml`, `compose.devnet.yml` | one production-style node; a four-node devnet |
| `deploy/systemd/` | `qubiqoind.service`, `qubiqoin-miner.service` |
| `deploy/packaging/build-packages.sh` | makes the .deb and the .tar.gz from built programs |
| `deploy/packaging/deb/` | maintainer scripts, settings files, changelog, copyright header |
| `deploy/packaging/tests/` | lintian, install/remove/purge, the units under a real systemd, the seed-host script |
| `deploy/server/04-node.sh` | installs the node from the .deb or the .tar.gz on a server (Ubuntu 24.04) |
| `integrations/hiveos/` | the Hive OS package, its build and its tests |

## The build

Everything is built inside Docker. The host needs Docker and git only.

### 1. A clean export of the commit

The build context is never the working tree. It is `git archive` of one
commit, with Unix line endings forced, because a checkout on Windows turns
text files into CRLF and the programs embed some of them:

```powershell
git -c core.autocrlf=false -c core.eol=lf archive --format=tar -o $env:TEMP\qbq-head-lf.tar c73966163be120beb5bbce14702bb07dcfe53d54ff5ba43f4f4f66e866f38d3a
tar -xf $env:TEMP\qbq-head-lf.tar -C $env:TEMP\qbq-linux-ctx
```

SHA-256 of that archive: `94d01c98fe47484807460ff28424e249725dc0246be0f68bcd6b5fa1de93d9d9`.

The first attempt, without `-c core.eol=lf`, produced CRLF files and the
build stopped at its own toolchain check. On Linux a plain `git archive` is
enough.

The files of this work (`deploy/docker`, `deploy/packaging`,
`deploy/systemd`, `tools/devnet/docker_net.py`, `integrations/hiveos`) were
not committed yet when this was run; they were copied over the export. Once
they are committed, the export alone is the context.

### 2. Programs, image and packages

```powershell
cd $env:TEMP\qbq-linux-ctx
$common = '--progress=plain','-f','deploy/docker/Dockerfile','--build-arg','CARGO_BUILD_JOBS=12',
          '--build-arg','SOURCE_DATE_EPOCH=1796400366',
          '--build-arg','VCS_REF=c73966163be120beb5bbce14702bb07dcfe53d54ff5ba43f4f4f66e866f38d3a'
docker build @common --target builder -t qbq-builder:0.1.0 .       # compiles; 132 s with 12 jobs
docker build @common --target runtime -t qbq-qubiqoin:0.1.0 .      # the image
docker build @common --target test    -t qbq-test:0.1.0 .          # image + Python 3 + devnet drivers
docker build @common --target dist --output "type=local,dest=<out>" .   # the .deb and the .tar.gz
```

`SOURCE_DATE_EPOCH` is the commit time (`git log -1 --format=%ct`).
`CARGO_BUILD_JOBS=12` only limits how many compilations run at once.

What the builder stage does:

- starts from `rust:1.98.0-bookworm`, pinned by digest
  `sha256:82150a52ec202c1b14d7817e14516c392bb7f5cfebd88f1ed531cb37ebd39922`
  (rustc 1.98.0, 88d9e12ae 2026-08-18), and stops if `rust-toolchain.toml`
  names another version;
- copies only `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `crates/`,
  `apps/` and `docs/`;
- `cargo fetch --locked`, then
  `cargo build --release --locked --offline -p qubiqoind -p qubiqoin-miner`;
- compiles the health probe with `rustc`.

The runtime image starts from `debian:bookworm-slim`, pinned by digest
`sha256:e67eeead736ff7bbe258ef088bff683635c561b1fcfefad0806c1df4ab49ce0e`.
Nothing is installed into it with `apt`.

### GPU support at build time

The miner is built with its default features, `cuda` and `opencl`. Neither
needs a vendor toolkit, a header or a library when building on Linux:

- CUDA: the kernel is shipped as PTX text inside the program
  (`crates/qubiqoin-pow/kernels/kryptohash.ptx`), and `cudarc` is used with
  `dynamic-loading`: the NVIDIA driver library (`libcuda.so`) is opened with
  `dlopen()` when the miner starts.
- OpenCL: `opencl3` 0.12 loads `libOpenCL.so.1` with `dlopen()` as well.

So the programs depend on `libc`, `libm` and `libgcc_s` only (`readelf -d`),
and their highest glibc symbol version is `GLIBC_2.34`. Without a GPU
library the miner reports `CUDA: unavailable` and `OpenCL: unavailable` and
mines on the CPU. With `docker run --gpus all` the stock image found and
used an RTX 4090 through CUDA. OpenCL on Linux was not verified: see the
evidence document.

### 3. The .deb and the .tar.gz

The `packager` stage runs `deploy/packaging/build-packages.sh` in Debian 12
with `dpkg-dev` and `help2man`. It takes the two programs from the builder
stage, the very files that go into the image.

The .deb, built with `dpkg-deb` directly (no debhelper):

| | |
|---|---|
| Package, version | `qubiqoin` `0.1.0` (the workspace version; the build stops if the programs or the changelog say otherwise) |
| Depends | `libc6 (>= 2.34), libgcc-s1 (>= 4.2), adduser` (the first two computed by `dpkg-shlibdeps`) |
| Suggests | `ocl-icd-libopencl1` (OpenCL mining) |
| `/usr/bin` | `qubiqoind`, `qubiqoin-miner` |
| `/usr/lib/systemd/system` | `qubiqoind.service`, `qubiqoin-miner.service` |
| `/etc/qubiqoin` (conffiles) | `qubiqoind.env`, `miner.env` |
| `/usr/share/man/man1` | `qubiqoind.1.gz`, `qubiqoin-miner.1.gz`, generated from `--help` |
| `/usr/share/doc/qubiqoin` | `copyright`, `changelog.gz`, `NOTICE`, `README.Debian` |

Maintainer scripts:

- `postinst`: creates the system user `qubiqoin` (if missing) and
  `/var/lib/qubiqoin` (if missing; an existing one is never touched). It
  does not enable or start anything. On an upgrade it restarts a service
  that was running.
- `prerm`: on removal, stops the services.
- `postrm`: on `remove`, deletes nothing. On `purge`, deletes
  `/var/lib/qubiqoin`, what is left of `/etc/qubiqoin` and enable links,
  without a question. The user `qubiqoin` is kept.

The units are described in [running-a-dna.md](running-a-dna.md). In short:
`qubiqoind.service` runs as `qubiqoin` with `ProtectSystem=strict`,
`ProtectHome`, `PrivateTmp`, `PrivateDevices`, `NoNewPrivileges`, an empty
capability set, `RestrictAddressFamilies=AF_INET AF_INET6 AF_UNIX
AF_NETLINK`, a system-call filter, `StateDirectory=qubiqoin`,
`LimitNOFILE=65536`, `Restart=on-failure` (but not on exit status 2, a
refused configuration), and stops on SIGTERM, which the node handles.
`qubiqoin-miner.service` is disabled, uses `DynamicUser`, and needs an
address in `/etc/qubiqoin/miner.env`. `qubiqoind.service` also restarts on
exit status 75, a clean stop for an update. `qubiqoin-update.timer` is
enabled and started by `postinst` (kept disabled on upgrades if the
operator disabled it; masked on `remove`, purged on `purge`) and runs
`qubiqoin-update.service`, as root, `qubiqoind self-update`
([running-a-dna.md](running-a-dna.md), "Automatic updates").

The .tar.gz holds a directory `qubiqoin-0.1.0-linux-x86_64/` with the two
programs, `LICENSE-MIT`, `LICENSE-APACHE`, `NOTICE`, `README.txt`,
`SHA256SUMS` and `systemd/` (the four unit files).

### 4. The Hive OS package

```sh
CARGO_BUILD_JOBS=12 SOURCE_DATE_EPOCH=1796400366 \
integrations/hiveos/build-package.sh 0.1.0 .local/dist/linux/hiveos <the clean export>
```

`integrations/hiveos/Dockerfile` compiles the miner in Ubuntu 20.04 (pinned
by digest), with the Rust toolchain copied out of the same pinned Rust
image, so that the miner needs only `GLIBC_2.30` and starts on Hive OS
images based on Ubuntu 20.04. The build took 175 s with 8 jobs. See
`integrations/hiveos/README.md`.

## Results

Output directory: `.local/dist/linux/` (ignored by git).

| File | Bytes | SHA-256 |
|---|---:|---|
| `qubiqoind` (in the image, the .deb and the .tar.gz) | 10,638,416 | `886ab61026cb9a627b3cdaa71ca4fa064950470c346eeee8395897a09ab1c832` |
| `qubiqoin-miner` (same) | 5,473,512 | `3be867ff6c3178cba6c7b58c93e8618c1fc66d2afd2e0233526e52dcdfd6a5f2` |
| `qubiqoin-healthcheck` (image only) | 382,752 | `149795d03d59c055bf323dde01f96f99eb768e497877a80f02847506916d0aec` |
| `qubiqoin_0.1.0_amd64.deb` | 4,570,280 | `cc61615ef5449ee167ea10cc84e8e1e8c9378741d0abb7264753d809772c0ad3` |
| `qubiqoin-0.1.0-linux-x86_64.tar.gz` | 6,778,360 | `d60105315451b8076fe93453dc98eacb31ca833b0aeeba7a208cb6001bb7350e` |
| `qubiqoin-0.1.0.tar.gz` (Hive OS) | 1,996,088 | `14c2938c09e80ea9f40a0e4d9fc73e7262b93fafb6eb9aeee4776b3035e8ad37` |
| `qubiqoin-miner` inside the Hive OS package | 4,440,736 | in `qubiqoin-miner.sha256` inside the package |

| Image (local tag) | Image ID | Size |
|---|---|---|
| `qbq-qubiqoin:0.1.0` (runtime) | `sha256:515bf157d25e037ff3155813d6404423de185c5f4939f90124a1a82945ef7bdf` | 137 MB unpacked (`docker images`), 35,431,778 bytes of layers (`docker image inspect`) |
| `qbq-test:0.1.0` (runtime + Python 3 + drivers) | `sha256:3ea1830d1b076139236ebc34ec802a2c4b24c8db1907facf5e4bfd2126b4244f` | 201 MB unpacked, 51,013,220 bytes of layers |
| `qbq-builder:0.1.0` (toolchain, source, build) | `sha256:a0a7d19701bdf1dad93147d1e08c8d0cd4bc43dbbc58a47f18cd3342288eed1e` | 3.97 GB unpacked, 949,599,243 bytes of layers |

The images were not pushed, so they have no registry digest; the IDs are
those of the local image store. The local tags carry the prefix `qbq-`
because of a naming rule on the build host; the compose files default to
`qubiqoin:0.1.0`.

## Reproducibility

**Result: two builds gave byte-identical programs and byte-identical
packages.**

- Build 1: the commands above.
- Build 2: `docker build --no-cache ... --target dist --output ...`, which
  runs every step again: downloads the crates, compiles, packages. 244 s with 8 jobs.

| | Build 1 | Build 2 |
|---|---|---|
| `qubiqoind` | `886ab610...1c832` | identical |
| `qubiqoin-miner` | `3be867ff...6a5f2` | identical |
| `qubiqoin_0.1.0_amd64.deb` | `cc61615e...c0ad3` | identical |
| `qubiqoin-0.1.0-linux-x86_64.tar.gz` | `d6010531...7350e` | identical |

What makes this hold: the compiler image is pinned by digest; `Cargo.lock`
pins every crate with its checksum; the source is a `git archive` of one
commit; the build path is always `/build`; the release profile uses one
codegen unit; the packages get every timestamp from `SOURCE_DATE_EPOCH`,
root ownership, sorted names, and single-threaded `xz` and `gzip -n`.

What this does **not** show:

- Both builds ran on the same machine, with the same Docker, within the same
  hour. A build on another machine, another CPU or another Docker version
  was not made.
- The packaging tools (`dpkg-dev`, `help2man`) and the compiler's C helper
  (`gcc`, for the one C dependency) come from Debian 12's package mirror or
  the pinned image, not from a snapshot: a later Debian point release can
  change `help2man`'s output and with it the manual pages in the .deb. The
  programs themselves do not depend on those tools.
- The container images were not compared between builds.
- The Hive OS package's miner was compiled once (a later rebuild reused the
  cached compilation); not compared. The package's checksum changes
  whenever a file in `integrations/hiveos/` changes, its README included.

## Checks

### lintian

```sh
docker run --rm -v <out>:/dist:ro -v <repo>/deploy/packaging/tests:/t:ro debian:bookworm sh /t/lintian.sh
```

lintian 2.116.3+deb12u1, with `--pedantic --display-info`: **0 errors, 0
warnings, 10 informational tags.**

| Tag | Count | Why it stays |
|---|---:|---|
| `binary-has-unneeded-section .comment` | 2 | The programs are packaged exactly as built, so that the .deb, the .tar.gz and the image hold identical files. Removing the section would change them. |
| `hardening-no-fortify-functions` | 2 | Rust code and one C dependency (`ring`); the programs are position-independent with full RELRO and immediate binding. |
| `package-supports-alternative-init-but-no-init.d-script` | 2 | There is no sysvinit script; systemd only. |
| `spelling-error-in-binary` | 4 | False positives: byte sequences inside the programs. |

The first run reported one error, `description-starts-with-package-name`;
the synopsis was changed and the package rebuilt.

### Install, remove, purge

`deploy/packaging/tests/install-test.sh` in a fresh container of each
distribution:

| | Debian 12 (glibc 2.36, systemd 252) | Ubuntu 24.04 (glibc 2.39, systemd 255) |
|---|---|---|
| Result | 51 passed, 0 failed | 51 passed, 0 failed |
| Installs with its dependencies | PASS | PASS |
| Files, owners, modes; `dpkg --verify` clean; 2 conffiles | PASS | PASS |
| System user `qubiqoin`, home `/var/lib/qubiqoin`, shell `nologin` | PASS (uid 100) | PASS (uid 100) |
| `/var/lib/qubiqoin` is `qubiqoin:qubiqoin 750` | PASS | PASS |
| `qubiqoind --version`, `qubiqoin-miner --version` | `0.1.0`, `0.1.0` | `0.1.0`, `0.1.0` |
| Nothing enabled, nothing started | PASS | PASS |
| `systemd-analyze verify` of both units | PASS, no output | PASS, no output |
| `systemd-analyze security` (lower is better) | node 1.5, miner 3.5 | node 1.3, miner 3.3 |
| The service's command line by hand as `qubiqoin`: starts, SIGTERM, exit 0 | PASS | PASS |
| Mainnet refused with exit status 2; miner without address exits 2 | PASS | PASS |
| `dpkg -i` over the installed package | PASS | PASS |
| `apt-get remove`: programs gone, data directory and settings **kept** | PASS | PASS |
| `apt-get purge`: data directory and settings **removed**, no question | PASS | PASS |
| Installs again after a purge | PASS | PASS |

Two notes on the test environment, both visible in its output:

- `systemd-analyze verify` checks the manual pages named in
  `Documentation=`; the first run failed because the container had no
  `man`. The test now installs `man-db`, which also proves the package ships
  the pages.
- Ubuntu's container image tells dpkg to skip manual pages and
  documentation; the test removes that rule, as a server has none.

### The units under a real systemd

`deploy/packaging/tests/systemd-container.sh` starts a container whose
process 1 is systemd and runs `systemd-run.sh` in it.

| | Debian 12 | Ubuntu 24.04 |
|---|---|---|
| Result | 30 passed, 0 failed | 30 passed, 0 failed |
| Packaged default (mainnet): fails once with status 2, no restart loop | PASS | PASS |
| Devnet: active, runs as `qubiqoin`, API on 127.0.0.1 | PASS | PASS |
| In force on the process: `NoNewPrivs`, empty capability sets, seccomp filter, read-only root | PASS | PASS |
| Miner unit without address: fails once, not restarted | PASS | PASS |
| Miner unit with address: mines through the node unit, as a dynamic user | PASS | PASS |
| SIGKILL of the node: systemd restarts it, same height | PASS | PASS |
| `systemctl stop qubiqoind`: Result=success, exit status 0 | PASS, 0.06 s | PASS, 0.04 s |
| Upgrade while running: node restarted, stays enabled | PASS | PASS |
| Remove while running: node stopped, data kept; purge: data gone | PASS | PASS |

To let systemd run, that container has `CAP_SYS_ADMIN`, no seccomp or
AppArmor profile and a writable cgroup tree. The container image's
`/usr/sbin/policy-rc.d`, which forbids maintainer scripts to stop services,
is removed first; with it in place the package's `prerm` did not stop the
node (first run, one check failed).

### Hive OS package

- `integrations/hiveos/tests/run.sh` (Ubuntu 20.04, bash 5.0, jq 1.6,
  ShellCheck 0.7.0): **63 passed, 0 failed**. ShellCheck finds nothing in
  the package scripts, the build script and the test scripts.
- `integrations/hiveos/tests/live.sh`: the built package, unpacked as on a
  rig, against a real devnet node: **11 passed, 0 failed**. The packaged
  miner runs on glibc 2.31, mines, and `h-stats.sh` reads its figures.
- **Not run on a real Hive OS rig**, with a Hive agent, or on a GPU.

### The seed-host script

`deploy/server/04-node.sh` installs the node on a server from either
package; [running-a-dna.md](running-a-dna.md) says what it does.
`deploy/packaging/tests/seed-host-test.sh <dist-dir>` runs it for real, the
way an operator sends it (on standard input of `bash -s -- <arguments>`), in
two Ubuntu 24.04 containers with systemd as process 1 and ufw active, plus
a third container that plays another machine on the network:
**35 passed, 0 failed.**

| | Result |
|---|---|
| mainnet: refused ("has not launched"), nothing installed, no firewall rule | PASS, from the .deb and from the .tar.gz |
| a package whose SHA-256 is not the one given: refused, nothing changed | PASS |
| devnet from the .deb: all 14 self-checks of the script ok | PASS |
| the node runs as `qubiqoin` with the unit's hardening; archive mode; API on 127.0.0.1 | PASS |
| from the other machine: the P2P port opens, the API port does not, and a web server started on port 8080 of the host does not either | PASS |
| run again: nothing changed, same process, firewall rule not added twice | PASS |
| existing data directory with wrong ownership: ownership fixed, `chain.redb` the same file (same inode), same height after restart | PASS |
| testnet on the same host: runs on its own ports with its own data; the devnet data untouched; the devnet port's firewall rule removed | PASS |
| back to devnet: the old chain is there, at the old height | PASS |
| the .tar.gz on a host installed from the .deb, and the reverse: refused | PASS |
| devnet from the .tar.gz on a second host: programs in `/usr/local/bin`, same unit, all self-checks ok, idempotent | PASS |
| the second host downloads the first host's chain through the allowed P2P port | PASS |

ShellCheck 0.9.0 finds nothing in `04-node.sh`, `build-packages.sh`, the
test scripts of `deploy/packaging/tests` and `deploy/docker/tests`, and the
three maintainer scripts.

Not exercised: the real seed host (the script was run only in containers);
a host where ufw is not active (there the script's own check fails, by
intent); IPv6; a mainnet that has launched.

## Not done

- Signing, publishing, an apt repository, a registry.
- ARM (`aarch64`) and other architectures.
- A `.rpm`.
- A complete inventory of the licenses of the third-party crates linked
  into the programs. The .deb's copyright file names the project's own two
  licenses and points to `Cargo.lock` for the rest.
- A real maintainer address. The package's `Maintainer` field is
  `QUBIQOIN contributors <qubiqoin@users.noreply.github.com>`, a
  placeholder that receives no mail; set `QUBIQOIN_DEB_MAINTAINER` when
  building a release.
- A snapshot-pinned package mirror for the packaging tools.
