#!/usr/bin/env bash
# Runs deploy/docker/compose.node.yml the way an operator would, on DEVNET
# (mainnet does not exist yet), and checks what docs/operations/running-a-dna.md
# says about it. Needs Docker with the compose plugin, bash and curl on the
# host (on Windows: Git Bash).
#
#   deploy/docker/tests/compose-node-test.sh <image>
#
# It publishes two ports, on 127.0.0.1 of the host only: 42933 (P2P) and
# 42934 (API). Everything it creates is named qbq-node-prod* and is removed
# at the end. The node runs with --no-seeds and is given no peer.
set -uo pipefail
IMAGE=${1:?the image, e.g. qubiqoin:0.1.0}
abs() { (cd "$1" && { pwd -W 2>/dev/null || pwd; }); }
export MSYS_NO_PATHCONV=1
HERE=$(abs "$(dirname "${BASH_SOURCE[0]}")")
COMPOSE="$HERE/../compose.node.yml"
NAME=qbq-node-prod
P2P=42933
API=42934
ADDR=dqbq1qvqdvzn2xfdn9ya5l3f2ewkadhlgwy0txhwxgz2s79js8fz2r25gs7ck39s
BACKUP=$(mktemp -d)
BACKUP_W=$(abs "$BACKUP")

PASS=0
FAIL=0
ok() {
	PASS=$((PASS + 1))
	echo "[PASS] $*"
}
bad() {
	FAIL=$((FAIL + 1))
	echo "[FAIL] $*"
}
check() { if eval "$1"; then ok "$2"; else bad "$2"; fi; }

export QUBIQOIN_NAME=$NAME QUBIQOIN_IMAGE=$IMAGE QUBIQOIN_NETWORK=devnet \
	QUBIQOIN_P2P_PORT=$P2P QUBIQOIN_API_PORT=$API QUBIQOIN_P2P_BIND=127.0.0.1 \
	QUBIQOIN_EXTRA_ARGS="--no-seeds --allow-private-peers" QUBIQOIN_CPUS=2 QUBIQOIN_MEMORY=1g
dc() { docker compose -f "$COMPOSE" "$@"; }
get() { docker exec "$NAME" qubiqoin-healthcheck --print "$1"; }
field() { sed -n "s/.*\"$1\":\"\{0,1\}\([^\",}]*\).*/\1/p"; }
cleanup() {
	docker rm -f -v "$NAME-miner" "$NAME-restore" >/dev/null 2>&1
	dc down -v --timeout 20 >/dev/null 2>&1
	QUBIQOIN_NAME=$NAME-main dc down -v --timeout 5 >/dev/null 2>&1
	docker volume rm "$NAME-restore-data" >/dev/null 2>&1
	docker rmi "$IMAGE-upgrade-test" >/dev/null 2>&1
	rm -rf "$BACKUP"
}
trap cleanup EXIT
cleanup
mkdir -p "$BACKUP"
wait_healthy() {
	local i=0
	while ((i < 90)) && [[ $(docker inspect -f '{{.State.Health.Status}}' "$1" 2>/dev/null) != healthy ]]; do
		sleep 1
		i=$((i + 1))
	done
	[[ $(docker inspect -f '{{.State.Health.Status}}' "$1" 2>/dev/null) == healthy ]]
}

echo "== docker compose up -d (devnet, ports on 127.0.0.1 only)"
dc up -d 2>&1 | tail -n 4
check "wait_healthy $NAME" "the container becomes healthy (Docker health check, the node's own API)"
docker inspect -f 'user={{.Config.User}} readonly_rootfs={{.HostConfig.ReadonlyRootfs}} cap_drop={{.HostConfig.CapDrop}} security_opt={{.HostConfig.SecurityOpt}} restart={{.HostConfig.RestartPolicy.Name}} pids_limit={{.HostConfig.PidsLimit}} memory={{.HostConfig.Memory}} nano_cpus={{.HostConfig.NanoCpus}}' "$NAME"
check "[[ \$(docker inspect -f '{{.Config.User}} {{.HostConfig.ReadonlyRootfs}} {{.HostConfig.CapDrop}} {{.HostConfig.SecurityOpt}} {{.HostConfig.RestartPolicy.Name}}' $NAME) == '40333:40333 true [ALL] [no-new-privileges:true] unless-stopped' ]]" "non-root user, read-only root, all capabilities dropped, no-new-privileges, restart unless-stopped"
docker port "$NAME"
check "[[ \$(docker port $NAME | sort | tr '\n' ' ') == '$P2P/tcp -> 127.0.0.1:$P2P $API/tcp -> 127.0.0.1:$API ' ]]" "both ports are published on 127.0.0.1 only in this test (P2P is 0.0.0.0 by default)"
check "docker exec $NAME sh -c 'touch /probe 2>/dev/null; test ! -e /probe'" "the root filesystem cannot be written"
check "docker exec $NAME sh -c 'touch /var/lib/qubiqoin/.probe && rm /var/lib/qubiqoin/.probe'" "the data volume can be written"
check "docker exec $NAME sh -c 'grep -q \"^CapEff:.0000000000000000\" /proc/1/status && grep -q \"^NoNewPrivs:.1\" /proc/1/status'" "the node process has no capabilities and NoNewPrivs is set"

echo "== the API"
info=$(curl -s -m 10 "http://127.0.0.1:$API/v1/info")
echo "host -> http://127.0.0.1:$API/v1/info: ${info:0:200}"
check "[[ \$(field network <<<'$info') == devnet ]]" "the API answers on the host's 127.0.0.1:$API"
code=$(curl -s -m 10 -o /dev/null -w '%{http_code}' "http://127.0.0.1:$API/v1/node/self")
check "[[ $code == 404 ]]" "/v1/node/self through the published port answers $code: the host is a remote client to the node"
self=$(get /v1/node/self)
echo "docker exec -> /v1/node/self: $self"
check "[[ \$(field mode <<<'$self') == full && \$(field listen_port <<<'$self') == $P2P ]]" "/v1/node/self from inside the container answers: mode full, listening on $P2P"

echo "== a few blocks, so that there is data to keep (a miner in the node's network namespace)"
docker run -d --name "$NAME-miner" --network "container:$NAME" --init --cpus 2 --entrypoint qubiqoin-miner "$IMAGE" \
	--node "http://127.0.0.1:$API" --address "$ADDR" --backend cpu --threads 2 --json >/dev/null
i=0
while ((i < 120)) && [[ $(get /v1/info | field height) -lt 12 ]]; do
	sleep 1
	i=$((i + 1))
done
docker rm -f -v "$NAME-miner" >/dev/null
sleep 1
before=$(get /v1/info)
h=$(field height <<<"$before")
tip=$(field tip <<<"$before")
check "[[ $h -ge 12 ]]" "the node is at height $h, tip ${tip:0:16}"
ident=$(docker exec "$NAME" sha256sum /var/lib/qubiqoin/node-identity.key | cut -d' ' -f1)

echo "== stop and start: docker compose stop / up -d"
t0=$(date +%s)
dc stop 2>&1 | tail -n 1
t1=$(date +%s)
check "[[ \$(docker inspect -f '{{.State.ExitCode}}' $NAME) == 0 ]]" "docker compose stop: exit status $(docker inspect -f '{{.State.ExitCode}}' "$NAME") within $((t1 - t0)) s (the grace period is 90 s)"
docker logs --tail 3 "$NAME" 2>&1
check "docker logs --tail 3 $NAME 2>&1 | grep -q '^qubiqoind stopped'" "the node logged a clean shutdown"

echo "== backup of the stopped node's volume"
docker run --rm --network none --user 0:0 --entrypoint tar -v "$NAME-data:/data:ro" -v "$BACKUP_W:/backup" "$IMAGE" \
	-C /data -czf /backup/qubiqoin-devnet-data.tar.gz .
ls -l "$BACKUP"
check "[[ -s $BACKUP/qubiqoin-devnet-data.tar.gz ]]" "the backup archive was written"

dc up -d 2>&1 | tail -n 2
check "wait_healthy $NAME" "the node is healthy again after docker compose up -d"
after=$(get /v1/info)
check "[[ \$(field height <<<'$after') == $h && \$(field tip <<<'$after') == $tip ]]" "same height and tip after the restart ($h, ${tip:0:16})"
check "docker logs $NAME 2>&1 | grep 'chain loaded' | tail -n 1 | grep -q 'height=$h '" "the log says: $(docker logs "$NAME" 2>&1 | grep 'chain loaded' | tail -n 1 | sed 's/.*INFO //' | cut -c1-80)"

echo "== upgrade: the same compose file with another image tag"
docker tag "$IMAGE" "$IMAGE-upgrade-test"
QUBIQOIN_IMAGE="$IMAGE-upgrade-test" dc up -d 2>&1 | tail -n 2
check "wait_healthy $NAME" "the recreated container is healthy"
check "[[ \$(docker inspect -f '{{.Config.Image}}' $NAME) == '$IMAGE-upgrade-test' ]]" "the container now runs the new image tag"
after=$(get /v1/info)
check "[[ \$(field height <<<'$after') == $h && \$(field tip <<<'$after') == $tip ]]" "the chain survived the upgrade: height $h, same tip"
check "[[ \$(docker exec $NAME sha256sum /var/lib/qubiqoin/node-identity.key | cut -d' ' -f1) == $ident ]]" "the node identity is the same file"

echo "== restore the backup into a new volume and start a second node on it"
docker volume create "$NAME-restore-data" >/dev/null
docker run --rm --network none --user 0:0 --entrypoint tar -v "$NAME-restore-data:/data" -v "$BACKUP_W:/backup:ro" "$IMAGE" \
	-C /data -xzf /backup/qubiqoin-devnet-data.tar.gz
docker run -d --name "$NAME-restore" --network none -v "$NAME-restore-data:/var/lib/qubiqoin" "$IMAGE" \
	--network devnet --no-seeds --allow-private-peers >/dev/null
check "wait_healthy $NAME-restore" "a node started on the restored volume is healthy"
restored=$(docker exec "$NAME-restore" qubiqoin-healthcheck --print /v1/info)
check "[[ \$(field height <<<'$restored') == $h && \$(field tip <<<'$restored') == $tip ]]" "the restored node has the same chain: height $h, same tip"
sup=$(docker exec "$NAME-restore" qubiqoin-healthcheck --print /v1/supply)
echo "restored /v1/supply: $sup"
docker rm -f -v "$NAME-restore" >/dev/null

echo "== docker compose down keeps the volume"
dc down --timeout 30 2>&1 | tail -n 2
check "docker volume inspect $NAME-data >/dev/null 2>&1" "after docker compose down the volume $NAME-data still exists"

echo "== the default (mainnet) is refused until launch"
QUBIQOIN_NAME=$NAME-main QUBIQOIN_NETWORK=mainnet QUBIQOIN_EXTRA_ARGS="" QUBIQOIN_P2P_PORT=42943 QUBIQOIN_API_PORT=42944 dc up -d 2>&1 | tail -n 2
sleep 8
docker logs "$NAME-main" 2>&1 | tail -n 2
echo "restart count: $(docker inspect -f '{{.RestartCount}}' "$NAME-main"), last exit status: $(docker inspect -f '{{.State.ExitCode}}' "$NAME-main")"
check "docker logs $NAME-main 2>&1 | grep -q 'has not been launched'" "mainnet: the node refuses to start"
check "[[ \$(docker inspect -f '{{.State.ExitCode}}' $NAME-main) == 2 && \$(docker inspect -f '{{.RestartCount}}' $NAME-main) -ge 1 ]]" "exit status 2, and Docker keeps restarting it (restart: unless-stopped)"
QUBIQOIN_NAME=$NAME-main dc down -v --timeout 5 >/dev/null 2>&1

echo
echo "$PASS passed, $FAIL failed"
((FAIL == 0))
