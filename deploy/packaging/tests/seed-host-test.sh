#!/usr/bin/env bash
# Tests deploy/server/04-node.sh for real, in throw-away Ubuntu 24.04
# containers whose process 1 is systemd and whose firewall is ufw, the way
# the script is used on a host: piped into `bash -s -- <arguments>`.
#
#   deploy/packaging/tests/seed-host-test.sh <dist-dir>
#
#   <dist-dir>  holds qubiqoin_<version>_amd64.deb and
#               qubiqoin-<version>-linux-x86_64.tar.gz
#
# Two "hosts" (one installed from the .deb, one from the .tar.gz) and a
# third container that plays the outside world, all on a Docker network with
# no route outside. The hosts get CAP_SYS_ADMIN and CAP_NET_ADMIN, no seccomp
# or AppArmor profile and a writable cgroup tree, so that systemd and ufw can
# run in them: a test arrangement, not how a node is run.
#
# It never connects to a real server. Everything it creates is named
# qbq-seed-* and is removed at the end.
set -uo pipefail
DIST=${1:?directory with the .deb and the .tar.gz}
abs() { (cd "$1" && { pwd -W 2>/dev/null || pwd; }); }
export MSYS_NO_PATHCONV=1
HERE=$(abs "$(dirname "${BASH_SOURCE[0]}")")
SCRIPT="$HERE/../../server/04-node.sh"
DIST=$(abs "$DIST")
DEB=$(basename "$(ls "$DIST"/qubiqoin_*_amd64.deb)")
TGZ=$(basename "$(ls "$DIST"/qubiqoin-*-linux-x86_64.tar.gz)")
IMG=qbq-seed-test:ubuntu-24.04
NET=qbq-seed-net
H1=qbq-seed-host-deb
H2=qbq-seed-host-tar
OUT=qbq-seed-outside
ADDR=dqbq1qvqdvzn2xfdn9ya5l3f2ewkadhlgwy0txhwxgz2s79js8fz2r25gs7ck39s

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
cleanup() {
	docker rm -f -v "$H1" "$H2" "$OUT" >/dev/null 2>&1
	docker network rm "$NET" >/dev/null 2>&1
	docker rmi "$IMG" >/dev/null 2>&1
}
trap cleanup EXIT
cleanup

# The image: Ubuntu 24.04 with systemd and what a server has that the
# container image lacks. ufw is set not to touch kernel settings it cannot
# reach from a container; its rules are real.
docker build -q -t "$IMG" - >/dev/null <<'EOF'
FROM ubuntu:24.04
RUN rm -f /etc/dpkg/dpkg.cfg.d/excludes /usr/sbin/policy-rc.d \
    && apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \
        systemd systemd-sysv dbus ufw iptables curl iproute2 procps ca-certificates man-db python3 >/dev/null \
    && rm -rf /var/lib/apt/lists/* \
    && sed -i -e 's/^IPV6=.*/IPV6=no/' -e 's|^IPT_SYSCTL=.*|IPT_SYSCTL=|' /etc/default/ufw \
    && printf '#!/bin/sh\nmount -o remount,rw /sys/fs/cgroup 2>/dev/null\nexec /lib/systemd/systemd\n' >/qbq-init \
    && chmod 755 /qbq-init
STOPSIGNAL SIGRTMIN+3
CMD ["/qbq-init"]
EOF

docker network create --internal "$NET" >/dev/null
host() { # name
	docker run -d --name "$1" --hostname "$1" --network "$NET" --cgroupns=private \
		--cap-add SYS_ADMIN --cap-add NET_ADMIN \
		--security-opt seccomp=unconfined --security-opt apparmor=unconfined \
		--tmpfs /run --tmpfs /run/lock --tmpfs /tmp:exec --cpus 4 \
		-v "$DIST:/dist:ro" "$IMG" >/dev/null
	local i=0 state=""
	while ((i < 60)); do
		state=$(docker exec "$1" systemctl is-system-running 2>/dev/null || true)
		if [[ $state == running || $state == degraded ]]; then break; fi
		sleep 1
		i=$((i + 1))
	done
	echo "== $1: systemd $state"
	# What deploy/server/01-harden.sh leaves behind: default deny, SSH allowed, ufw on.
	docker exec "$1" sh -c 'ufw default deny incoming && ufw default allow outgoing && ufw limit 22/tcp && ufw --force enable' >/dev/null 2>&1
	echo "== $1: $(docker exec "$1" ufw status | head -n 1)"
}
on() { docker exec "$@"; } # container command...
# The script, as an operator sends it: on standard input of `bash -s`.
deploy() { # container, arguments of the script
	local c=$1
	shift
	docker exec -i "$c" bash -s -- "$@" <"$SCRIPT" >"$TMP/out.txt" 2>&1
	RC=$?
	sed 's/^/    | /' "$TMP/out.txt"
}
ip_of() { docker inspect -f '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}' "$1"; }
# From the outside container: does a TCP connection to host:port open?
outside_tcp() { docker exec "$OUT" timeout 4 bash -c "exec 3<>/dev/tcp/$1/$2" 2>/dev/null; }
height() { on "$1" curl -s -m 5 "http://127.0.0.1:$2/v1/info" | sed -n 's/.*"height":\([0-9]*\).*/\1/p'; }
TMP=$(mktemp -d)

host "$H1"
host "$H2"
docker run -d --name "$OUT" --network "$NET" --entrypoint sleep "$IMG" infinity >/dev/null
IP1=$(ip_of "$H1")
IP2=$(ip_of "$H2")
check "on $H1 ufw status | grep -q '^Status: active'" "ufw is active in the test host (as after 01-harden.sh)"
SHA=$(sha256sum "$DIST/$DEB" | cut -d' ' -f1)

echo
echo "===== 1. mainnet, from the .deb: must be refused, with nothing changed"
deploy "$H1" "/dist/$DEB" mainnet
check "[[ $RC -ne 0 ]] && grep -q 'has not launched' $TMP/out.txt && grep -q 'nothing on this host was changed' $TMP/out.txt" "the script refuses mainnet (exit status $RC) and says why"
check "! on $H1 dpkg-query -W qubiqoin >/dev/null 2>&1 && ! on $H1 id qubiqoin >/dev/null 2>&1 && ! on $H1 test -e /etc/qubiqoin && ! on $H1 test -e /var/lib/qubiqoin" "nothing was installed: no package, no user, no settings, no data directory"
check "! on $H1 ufw status | grep -q 4033" "no firewall rule was added"

echo
echo "===== 2. a wrong checksum: must be refused"
deploy "$H1" "/dist/$DEB" devnet 0000000000000000000000000000000000000000000000000000000000000000
check "[[ $RC -ne 0 ]] && grep -q 'nothing changed' $TMP/out.txt && ! on $H1 dpkg-query -W qubiqoin >/dev/null 2>&1" "a package with another SHA-256 than the one given is refused (exit status $RC)"

echo
echo "===== 3. devnet, from the .deb, with the right checksum"
deploy "$H1" "/dist/$DEB" devnet "$SHA"
check "[[ $RC -eq 0 ]] && ! grep -q '^FAIL' $TMP/out.txt" "the script ends with exit status $RC and every self-check ok ($(grep -c '^ok ' "$TMP/out.txt") of them)"
PID1=$(on "$H1" systemctl show -p MainPID --value qubiqoind.service)
check "[[ \$(on $H1 ps -o user= -p $PID1) == qubiqoin ]]" "seen from the test: the node runs as qubiqoin (process $PID1)"
check "on $H1 grep -q -- '--mode archive --listen 0.0.0.0:42333 --rpc 127.0.0.1:42334' /etc/qubiqoin/qubiqoind.env" "settings: archive mode, P2P on 0.0.0.0:42333, API on 127.0.0.1:42334"
check "on $H1 grep -q '^NoNewPrivs:.1' /proc/$PID1/status && on $H1 grep -q '^CapEff:.0000000000000000' /proc/$PID1/status && on $H1 grep -q '^Seccomp:.2' /proc/$PID1/status" "the unit's hardening is in force on the process (NoNewPrivs, no capabilities, seccomp filter)"
check "outside_tcp $IP1 42333" "from another machine on the network: the P2P port 42333 opens"
check "! outside_tcp $IP1 42334" "from another machine on the network: the API port 42334 does NOT open"
docker exec -d "$H1" python3 -m http.server 8080 --bind 0.0.0.0
sleep 2
check "on $H1 curl -s -m 3 -o /dev/null http://$IP1:8080/ && ! outside_tcp $IP1 8080" "ufw is filtering: a web server on port 8080 of the host answers on the host itself and does NOT open from another machine"
check "on $H1 ufw status | grep -Eq '^42333/tcp +ALLOW' && ! on $H1 ufw status | grep -q 42334" "ufw: 42333/tcp allowed, no rule for 42334"

echo
echo "===== 4. the same again: idempotent, no restart"
deploy "$H1" "/dist/$DEB" devnet "$SHA"
check "[[ $RC -eq 0 ]] && grep -q 'nothing changed: qubiqoind.service keeps running' $TMP/out.txt" "second run: exit status $RC, nothing changed"
check "[[ \$(on $H1 systemctl show -p MainPID --value qubiqoind.service) == $PID1 ]]" "the node was not restarted (still process $PID1)"
check "[[ \$(on $H1 ufw status | grep -c '^42333/tcp') == 1 ]]" "the firewall rule was not added twice"

echo
echo "===== 5. an existing data directory: kept, only its ownership fixed"
on "$H1" timeout 8 /usr/bin/qubiqoin-miner --node http://127.0.0.1:42334 --address "$ADDR" --backend cpu --threads 1 --json >/dev/null 2>&1
H_BEFORE=$(height "$H1" 42334)
on "$H1" systemctl stop qubiqoind.service
on "$H1" chown -R root:root /var/lib/qubiqoin
INODE=$(on "$H1" stat -c %i /var/lib/qubiqoin/devnet/chain.redb)
SUM=$(on "$H1" sha256sum /var/lib/qubiqoin/devnet/chain.redb | cut -d' ' -f1)
FILES=$(on "$H1" sh -c 'cd /var/lib/qubiqoin && find . | sort | tr "\n" " "')
echo "    before: height $H_BEFORE; files: $FILES"
deploy "$H1" "/dist/$DEB" devnet
check "[[ $RC -eq 0 ]] && grep -q 'fixing the ownership of /var/lib/qubiqoin' $TMP/out.txt" "the script fixes the ownership and starts the node (exit status $RC)"
check "[[ \$(on $H1 stat -c %i /var/lib/qubiqoin/devnet/chain.redb) == $INODE ]]" "chain.redb is the same file (inode $INODE): not recreated, not moved"
check "[[ \$(height $H1 42334) == $H_BEFORE && $H_BEFORE -ge 1 ]]" "the node is back at height $H_BEFORE: the chain it had was kept"
check "[[ -z \$(on $H1 find /var/lib/qubiqoin ! -user qubiqoin) ]]" "everything in /var/lib/qubiqoin belongs to qubiqoin again"
echo "    (sha256 of chain.redb while stopped: $SUM)"

echo
echo "===== 6. another network on the same host: testnet"
on "$H1" systemctl stop qubiqoind.service
DEV_SUM=$(on "$H1" sha256sum /var/lib/qubiqoin/devnet/chain.redb | cut -d' ' -f1)
deploy "$H1" "/dist/$DEB" testnet
check "[[ $RC -eq 0 ]] && ! grep -q '^FAIL' $TMP/out.txt" "testnet: exit status $RC, every self-check ok"
check "on $H1 curl -s -m 5 http://127.0.0.1:41334/v1/info | grep -q '\"network\":\"testnet\"'" "the node now runs testnet, API on 127.0.0.1:41334"
check "[[ \$(on $H1 sha256sum /var/lib/qubiqoin/devnet/chain.redb | cut -d' ' -f1) == $DEV_SUM ]] && on $H1 test -s /var/lib/qubiqoin/testnet/chain.redb" "the devnet data directory is untouched; testnet has its own"
check "on $H1 ufw status | grep -Eq '^41333/tcp +ALLOW' && ! on $H1 ufw status | grep -q '^42333'" "ufw: 41333/tcp allowed, the devnet port's rule is gone"
check "outside_tcp $IP1 41333 && ! outside_tcp $IP1 41334 && ! outside_tcp $IP1 42333" "from outside: 41333 opens; 41334 and 42333 do not"

echo
echo "===== 7. back to devnet: the old chain is still there"
deploy "$H1" "/dist/$DEB" devnet
check "[[ $RC -eq 0 ]] && [[ \$(height $H1 42334) == $H_BEFORE ]]" "devnet again: exit status $RC, height $H_BEFORE as before"

echo
echo "===== 8. the .tar.gz on a host that has the .deb: refused"
deploy "$H1" "/dist/$TGZ" devnet
check "[[ $RC -ne 0 ]] && grep -q 'has the qubiqoin .deb installed' $TMP/out.txt" "mixing the two kinds of installation is refused (exit status $RC)"

echo
echo "===== 9. a second host, from the .tar.gz: mainnet refused, devnet installed"
deploy "$H2" "/dist/$TGZ" mainnet
check "[[ $RC -ne 0 ]] && grep -q 'has not launched' $TMP/out.txt && ! on $H2 id qubiqoin >/dev/null 2>&1 && ! on $H2 test -e /usr/local/bin/qubiqoind" "mainnet refused (exit status $RC), nothing installed"
deploy "$H2" "/dist/$TGZ" devnet
check "[[ $RC -eq 0 ]] && ! grep -q '^FAIL' $TMP/out.txt" "devnet from the .tar.gz: exit status $RC, every self-check ok ($(grep -c '^ok ' "$TMP/out.txt") of them)"
PID2=$(on "$H2" systemctl show -p MainPID --value qubiqoind.service)
check "on $H2 test -x /usr/local/bin/qubiqoind && on $H2 grep -q '^ExecStart=/usr/local/bin/qubiqoind ' /etc/systemd/system/qubiqoind.service && [[ \$(on $H2 ps -o user= -p $PID2) == qubiqoin ]]" "programs in /usr/local/bin, unit in /etc/systemd/system, running as qubiqoin"
check "on $H2 grep -q '^NoNewPrivs:.1' /proc/$PID2/status && on $H2 grep -q '^CapEff:.0000000000000000' /proc/$PID2/status" "the same hardening is in force"
check "outside_tcp $IP2 42333 && ! outside_tcp $IP2 42334" "from outside: P2P opens, the API does not"
deploy "$H2" "/dist/$TGZ" devnet
check "[[ $RC -eq 0 ]] && [[ \$(on $H2 systemctl show -p MainPID --value qubiqoind.service) == $PID2 ]]" "second run: exit status $RC, no restart"
deploy "$H2" "/dist/$DEB" devnet
check "[[ $RC -ne 0 ]] && grep -q 'from a .tar.gz' $TMP/out.txt" "the .deb on a host installed from the .tar.gz is refused (exit status $RC)"

echo
echo "===== 10. two nodes find each other across the test network (devnet)"
on "$H2" sh -c "sed -i 's|^QUBIQOIN_EXTRA_ARGS=.*|& --allow-private-peers --peer $IP1:42333|' /etc/qubiqoin/qubiqoind.env && systemctl restart qubiqoind.service"
on "$H1" sh -c "sed -i 's|^QUBIQOIN_EXTRA_ARGS=.*|& --allow-private-peers|' /etc/qubiqoin/qubiqoind.env && systemctl restart qubiqoind.service"
i=0
while ((i < 60)) && [[ $(height "$H2" 42334) != "$H_BEFORE" ]]; do
	sleep 1
	i=$((i + 1))
done
check "[[ \$(height $H2 42334) == $H_BEFORE ]]" "the second host downloaded the first host's chain through the allowed P2P port (height $H_BEFORE, after $i s)"

rm -rf "$TMP"
echo
echo "$PASS passed, $FAIL failed"
((FAIL == 0))
