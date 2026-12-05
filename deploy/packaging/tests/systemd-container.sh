#!/usr/bin/env bash
# Starts a container whose process 1 is systemd, installs the .deb in it and
# runs systemd-run.sh there. Needs Docker and bash on the host.
#
#   deploy/packaging/tests/systemd-container.sh <dist-dir> <base-image>
#
#   <dist-dir>    holds qubiqoin_<version>_amd64.deb
#   <base-image>  debian:12 or ubuntu:24.04
#
# To let systemd run, the container gets CAP_SYS_ADMIN, no seccomp or AppArmor
# profile, its own cgroup namespace and a writable cgroup tree. That is a
# test arrangement for a throw-away container; it is not how the node is run.
# Everything created here is named qbq-systemd-* and removed at the end.
set -euo pipefail
DIST=${1:?directory with the .deb}
BASE=${2:?base image, debian:12 or ubuntu:24.04}
abs() { (cd "$1" && { pwd -W 2>/dev/null || pwd; }); }
export MSYS_NO_PATHCONV=1
HERE=$(abs "$(dirname "${BASH_SOURCE[0]}")")
DIST=$(abs "$DIST")
TAG=qbq-systemd-test:$(echo "$BASE" | tr -c 'a-z0-9\n' '-')
NAME=qbq-systemd-$(echo "$BASE" | tr -c 'a-z0-9\n' '-')

cleanup() {
	docker rm -f "$NAME" >/dev/null 2>&1 || true
	docker rmi "$TAG" >/dev/null 2>&1 || true
}
trap cleanup EXIT
cleanup

docker build -q -t "$TAG" --build-arg "BASE=$BASE" - >/dev/null <<'EOF'
ARG BASE
FROM ${BASE}
RUN apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \
        systemd systemd-sysv dbus curl procps ca-certificates >/dev/null && rm -rf /var/lib/apt/lists/* \
    && printf '#!/bin/sh\nmount -o remount,rw /sys/fs/cgroup 2>/dev/null\nexec /lib/systemd/systemd\n' >/qbq-init \
    && chmod 755 /qbq-init
STOPSIGNAL SIGRTMIN+3
CMD ["/qbq-init"]
EOF

docker run -d --name "$NAME" --cgroupns=private --cap-add SYS_ADMIN \
	--security-opt seccomp=unconfined --security-opt apparmor=unconfined \
	--tmpfs /run --tmpfs /run/lock --tmpfs /tmp:exec \
	--cpus 4 -v "$DIST:/dist:ro" -v "$HERE:/t:ro" "$TAG" >/dev/null

# Wait for systemd to finish starting.
i=0
state=""
while ((i < 60)); do
	state=$(docker exec "$NAME" systemctl is-system-running 2>/dev/null || true)
	if [[ $state == running || $state == degraded ]]; then break; fi
	sleep 1
	i=$((i + 1))
done
echo "systemd in the container: $state (after $i s)"
if [[ $state != running && $state != degraded ]]; then
	echo "[NOT RUN] systemd did not start in this container"
	docker logs "$NAME" 2>&1 | tail -n 20
	exit 2
fi
docker exec "$NAME" bash /t/systemd-run.sh
