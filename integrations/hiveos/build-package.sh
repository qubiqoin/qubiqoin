#!/usr/bin/env bash
# Derived from Genoryn Krypton (integrations/hiveos/build-package.sh); see NOTICE.
#
# Builds the Hive OS package qubiqoin-<version>.tar.gz and its checksum file:
#
#   integrations/hiveos/build-package.sh <version> <out-dir> [<source-dir>]
#
# <source-dir> is the build context: a clean checkout of the repository
# (default: the repository this script is in). Everything happens inside
# Docker (integrations/hiveos/Dockerfile): the miner is compiled against
# Ubuntu 20.04's C library with the pinned Rust toolchain, so it runs on every
# Hive OS image from 20.04 on. The package carries the miner's SHA-256, which
# h-run.sh checks before every start. Needs only Docker and bash.
#
# Environment: CARGO_BUILD_JOBS (parallel compilations; default: all CPUs),
# SOURCE_DATE_EPOCH (timestamp of the files in the archive; default: the
# commit time of <source-dir> when it is a git checkout, else 0).
set -euo pipefail
VER=${1:?version, e.g. 0.1.0}
OUT=${2:?output directory}
[[ $VER =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || {
	echo "bad version: $VER" >&2
	exit 1
}
mkdir -p "$OUT"
# Absolute paths Docker understands (on Windows' Git Bash: C:/..., and no path rewriting).
abs() { (cd "$1" && { pwd -W 2>/dev/null || pwd; }); }
export MSYS_NO_PATHCONV=1
OUT=$(abs "$OUT")
SRC=$(abs "${3:-$(dirname "${BASH_SOURCE[0]}")/../..}")
[[ -f $SRC/integrations/hiveos/Dockerfile && -f $SRC/Cargo.lock ]] || {
	echo "$SRC is not a QUBIQOIN checkout with integrations/hiveos" >&2
	exit 1
}
if [[ -z ${SOURCE_DATE_EPOCH-} ]]; then
	SOURCE_DATE_EPOCH=$(git -C "$SRC" log -1 --format=%ct 2>/dev/null || echo 0)
fi

docker build --progress=plain \
	-f "$SRC/integrations/hiveos/Dockerfile" \
	--build-arg "VERSION=$VER" \
	--build-arg "SOURCE_DATE_EPOCH=$SOURCE_DATE_EPOCH" \
	--build-arg "CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS-}" \
	--target out --output "type=local,dest=$OUT" \
	"$SRC"

cd "$OUT"
sha256sum -c "qubiqoin-$VER.tar.gz.sha256"
ls -l "qubiqoin-$VER.tar.gz" "qubiqoin-$VER.tar.gz.sha256"
