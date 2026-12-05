#!/usr/bin/env bash
# QUBIQOIN build host: build environment. Idempotent. Contains no secrets.
#
# Creates an unprivileged build user and installs the pinned Rust toolchain
# for that user only. Linux binaries are built on Linux, from the public
# repository, by a user that has no access to service data or keys.
#
# NOT on the web and seed host (audit finding QBQ-S-27). Release files are
# signed by the owner and installed by every wallet; the machine that builds
# them must not be the one with the largest attack surface. Whoever gains
# root on a host that serves the website, the P2P seed and SSH controls the
# compiler, the sources and the output of a build on that host. This script
# therefore refuses to run where a web server or a QUBIQOIN node is
# installed. Use a machine (or a fresh virtual machine) that serves nothing
# and is reachable only by the operator.
#
# Run as root:  bash 02-build-env.sh
set -euo pipefail

RUST_TOOLCHAIN="1.98.0"
BUILD_USER="qbqbuild"
# The rustup installer is pinned by version and checked by SHA-256 before it
# is run. The checksum is the one published next to the file at
# https://static.rust-lang.org/rustup/archive/<version>/<target>/rustup-init.sha256
RUSTUP_VERSION="1.29.3"
RUSTUP_TARGET="x86_64-unknown-linux-gnu"
RUSTUP_SHA256="b1c8cb14e30889e7e2999e6b69e62d9e9b9ffc0f4df8180564d306d9680e6c55"

if [ "$(id -u)" -ne 0 ]; then
  echo "must run as root" >&2
  exit 1
fi

# A host that serves the public is not a build host.
for service in caddy nginx apache2 qubiqoind; do
  if command -v "$service" >/dev/null 2>&1 \
    || systemctl list-unit-files "$service.service" 2>/dev/null | grep -q "^$service\.service"; then
    echo "refusing: $service is installed on this host. Release files are not built on" >&2
    echo "a machine that serves the website or runs a seed node (QBQ-S-27)." >&2
    exit 1
  fi
done
if [ "$(uname -m)" != x86_64 ]; then
  echo "this script installs the toolchain for x86_64 only" >&2
  exit 1
fi

export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq --no-install-recommends \
  build-essential pkg-config ca-certificates curl git >/dev/null

if ! id "$BUILD_USER" >/dev/null 2>&1; then
  useradd --create-home --shell /bin/bash "$BUILD_USER"
fi
# The build user can never log in with a password and has no sudo rights.
passwd -l "$BUILD_USER" >/dev/null

sudo -u "$BUILD_USER" -H bash -s <<EOF
set -euo pipefail
if [ ! -x "\$HOME/.cargo/bin/rustup" ]; then
  curl --proto '=https' --tlsv1.2 -sSf -o "\$HOME/rustup-init" \
    "https://static.rust-lang.org/rustup/archive/$RUSTUP_VERSION/$RUSTUP_TARGET/rustup-init"
  # Not run unless it is exactly the pinned file.
  if ! echo "$RUSTUP_SHA256  \$HOME/rustup-init" | sha256sum -c - >/dev/null; then
    rm -f "\$HOME/rustup-init"
    echo "rustup-init does not have the pinned SHA-256; nothing was installed" >&2
    exit 1
  fi
  chmod 700 "\$HOME/rustup-init"
  "\$HOME/rustup-init" -y --profile minimal --default-toolchain "$RUST_TOOLCHAIN" >/dev/null
  rm -f "\$HOME/rustup-init"
fi
"\$HOME/.cargo/bin/rustup" toolchain install "$RUST_TOOLCHAIN" --profile minimal >/dev/null 2>&1
"\$HOME/.cargo/bin/rustup" default "$RUST_TOOLCHAIN" >/dev/null
EOF

echo "--- build user"
id "$BUILD_USER"
echo "--- toolchain"
sudo -u "$BUILD_USER" -H bash -lc 'rustc -V; cargo -V'
echo "--- compiler"
gcc --version | head -1
exit 0
