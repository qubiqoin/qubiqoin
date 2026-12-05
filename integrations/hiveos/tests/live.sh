#!/usr/bin/env bash
# Runs the BUILT Hive OS package against a real devnet node, in two containers:
#
#   qbq-hive-node   the node (the runtime image), devnet, --no-seeds, on a Docker
#                   network with no route outside
#   qbq-hive-rig    Ubuntu 20.04 laid out like a Hive OS rig, sharing the node's network
#                   namespace, so the "pool URL" is http://127.0.0.1:42334
#
#   integrations/hiveos/tests/live.sh <package.tar.gz> <node-image>
#
# In the rig container tests/live-run.sh unpacks the package, calls h-config.sh with
# Flight Sheet variables, starts h-run.sh, waits for the miner's reports and reads them
# back through h-stats.sh, exactly as the Hive OS agent would include it.
#
# This is not Hive OS: no Hive agent, no screen session, no GPU. Devnet only.
set -euo pipefail
PKG=${1:?the package, qubiqoin-<version>.tar.gz}
IMAGE=${2:?the node image, e.g. qubiqoin:0.1.0}
abs() { (cd "$1" && { pwd -W 2>/dev/null || pwd; }); }
export MSYS_NO_PATHCONV=1
HERE=$(abs "$(dirname "${BASH_SOURCE[0]}")")
PKGDIR=$(abs "$(dirname "$PKG")")
PKGFILE=$(basename "$PKG")

cleanup() {
	docker rm -f -v qbq-hive-rig qbq-hive-node >/dev/null 2>&1 || true
	docker network rm qbq-hive-net >/dev/null 2>&1 || true
	docker rmi qbq-hive-rig:test >/dev/null 2>&1 || true
}
trap cleanup EXIT
cleanup

docker network create --internal qbq-hive-net >/dev/null
docker run -d --name qbq-hive-node --network qbq-hive-net --cpus 2 "$IMAGE" \
	--network devnet --no-seeds --allow-private-peers >/dev/null

# The rig image needs jq (Hive OS has it); it is installed while the container still has a
# network, then the test runs in the node's network namespace, which has none.
docker build -q -t qbq-hive-rig:test - >/dev/null <<'EOF'
FROM ubuntu:20.04
RUN apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq jq >/dev/null && rm -rf /var/lib/apt/lists/*
EOF

set +e
docker run --name qbq-hive-rig --network container:qbq-hive-node --cpus 2 \
	-v "$PKGDIR:/pkg:ro" -v "$HERE:/t:ro" -e "PKGFILE=$PKGFILE" \
	qbq-hive-rig:test bash /t/live-run.sh
rc=$?
set -e
echo "--- node log (last lines)"
docker logs --tail 5 qbq-hive-node 2>&1 || true
exit "$rc"
