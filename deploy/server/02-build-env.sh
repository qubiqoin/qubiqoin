#!/usr/bin/env bash
# QUBIQOIN seed host: build environment. Idempotent. Contains no secrets.
#
# Creates an unprivileged build user and installs the pinned Rust toolchain
# for that user only. Linux binaries are built on Linux, from the public
# repository, by a user that has no access to service data or keys.
#
# Run as root:  bash 02-build-env.sh
set -euo pipefail

RUST_TOOLCHAIN="1.98.0"
BUILD_USER="qbqbuild"

if [ "$(id -u)" -ne 0 ]; then
  echo "must run as root" >&2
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
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs -o "\$HOME/rustup-init.sh"
  sh "\$HOME/rustup-init.sh" -y --profile minimal --default-toolchain "$RUST_TOOLCHAIN" >/dev/null
  rm -f "\$HOME/rustup-init.sh"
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
