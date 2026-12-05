#!/bin/bash
# Runs the package's units under a real systemd, inside a container whose
# process 1 is systemd (see systemd-container.sh, which starts it and calls
# this script with `docker exec`).
#
# Devnet only, --no-seeds, no peers; the node's API stays on 127.0.0.1 of the
# container. Needs the distribution's package mirror once, for the package's
# dependencies.
set -u
exec 2>&1
export DEBIAN_FRONTEND=noninteractive LC_ALL=C SYSTEMD_PAGER=cat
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
show() { systemctl show -p "$2" --value "$1"; }
wait_state() { # unit state seconds
	local i=0
	while ((i < $3 * 5)) && [[ $(systemctl is-active "$1") != "$2" ]]; do
		sleep 0.2
		i=$((i + 1))
	done
	[[ $(systemctl is-active "$1") == "$2" ]]
}
api() { curl -s -m 5 "http://127.0.0.1:42334$1"; }
field() { sed -n "s/.*\"$1\":\"\{0,1\}\([^\",}]*\).*/\1/p"; }

. /etc/os-release
echo "== $PRETTY_NAME, systemd $(systemctl --version | head -n 1), state: $(systemctl is-system-running)"
DEB=$(ls /dist/qubiqoin_*_amd64.deb)
cp "$DEB" /tmp/qubiqoin.deb
# Two things container images add that a server does not have: dpkg rules
# that leave out documentation, and a policy-rc.d that forbids maintainer
# scripts to start or stop services (the package's prerm stops the node
# through deb-systemd-invoke, which obeys it).
rm -f /etc/dpkg/dpkg.cfg.d/excludes
if [[ -e /usr/sbin/policy-rc.d ]]; then
	echo "== removing the container image's /usr/sbin/policy-rc.d (it answers $(/usr/sbin/policy-rc.d qubiqoind stop >/dev/null 2>&1; echo $?): no service action allowed)"
	rm -f /usr/sbin/policy-rc.d
fi
apt-get update -qq
apt-get install -y -qq --no-install-recommends /tmp/qubiqoin.deb >/tmp/install.log 2>&1 || cat /tmp/install.log

echo "--- after installation"
check "[[ \$(systemctl is-enabled qubiqoind.service) == disabled && \$(systemctl is-enabled qubiqoin-miner.service) == disabled ]]" "both units are disabled"
check "[[ \$(systemctl is-active qubiqoind.service) == inactive && \$(systemctl is-active qubiqoin-miner.service) == inactive ]]" "both units are inactive: nothing was started"
check "[[ \$(systemctl is-enabled qubiqoin-update.timer) == enabled && \$(systemctl is-active qubiqoin-update.timer) == active ]]" "the automatic update timer is enabled and active: $(systemctl is-enabled qubiqoin-update.timer) $(systemctl is-active qubiqoin-update.timer)"
systemctl list-timers --all --no-pager qubiqoin-update.timer | sed -n '1,2p'

echo "--- the automatic update, run once under its hardened unit"
systemctl start qubiqoin-update.service
journalctl -u qubiqoin-update.service --no-pager -n 3 | cut -c1-220
check "[[ \$(show qubiqoin-update.service Result) == success && \$(show qubiqoin-update.service ExecMainStatus) == 0 ]]" "qubiqoin-update.service runs and ends cleanly: Result=$(show qubiqoin-update.service Result), status $(show qubiqoin-update.service ExecMainStatus)"
check "journalctl -u qubiqoin-update.service --no-pager | grep -q 'qubiqoind self-update: '" "it says what it did: $(journalctl -u qubiqoin-update.service --no-pager -o cat | grep -m1 'qubiqoind self-update: ')"
check "[[ \$(stat -c '%U %a' /var/lib/qubiqoin-update) == 'root 700' ]]" "its state folder is /var/lib/qubiqoin-update, root 700"

echo "--- the packaged default (mainnet): systemctl start qubiqoind"
systemctl start qubiqoind.service
sleep 7
systemctl status qubiqoind.service --no-pager -n 3 | sed -n '1,12p'
check "[[ \$(show qubiqoind.service Result) == exit-code && \$(show qubiqoind.service ExecMainStatus) == 2 ]]" "mainnet is refused: Result=$(show qubiqoind.service Result), ExecMainStatus=$(show qubiqoind.service ExecMainStatus)"
check "[[ \$(show qubiqoind.service NRestarts) == 0 && \$(systemctl is-active qubiqoind.service) == failed ]]" "no restart loop: NRestarts=$(show qubiqoind.service NRestarts), state $(systemctl is-active qubiqoind.service) (RestartPreventExitStatus=2)"
check "journalctl -u qubiqoind.service --no-pager | grep -q 'has not been launched'" "the journal says why: $(journalctl -u qubiqoind.service --no-pager | grep -o 'QUBIQOIN has not been launched[^.]*' | head -n 1)"
systemctl reset-failed qubiqoind.service

echo "--- devnet: edit /etc/qubiqoin/qubiqoind.env, systemctl start qubiqoind"
sed -i -e 's/^QUBIQOIN_NETWORK=.*/QUBIQOIN_NETWORK=devnet/' \
	-e 's/^QUBIQOIN_EXTRA_ARGS=.*/QUBIQOIN_EXTRA_ARGS=--no-seeds --allow-private-peers/' /etc/qubiqoin/qubiqoind.env
grep -v '^#' /etc/qubiqoin/qubiqoind.env | grep .
systemctl start qubiqoind.service
check "wait_state qubiqoind.service active 20" "qubiqoind.service is active"
i=0
while ((i < 50)) && ! api /v1/info | grep -q devnet; do
	sleep 0.2
	i=$((i + 1))
done
PID=$(show qubiqoind.service MainPID)
ps -o user=,pid=,args= -p "$PID"
check "[[ \$(ps -o user= -p $PID) == qubiqoin ]]" "it runs as user qubiqoin"
info=$(api /v1/info)
check "[[ \$(field network <<<'$info') == devnet ]]" "the API answers on 127.0.0.1:42334: network $(field network <<<"$info"), height $(field height <<<"$info")"
check "[[ -s /var/lib/qubiqoin/devnet/chain.redb ]]" "the chain database is in /var/lib/qubiqoin/devnet: $(find /var/lib/qubiqoin/devnet -mindepth 1 -maxdepth 1 -printf '%f ')"
check "[[ \$(stat -c '%U:%G %a' /var/lib/qubiqoin) == 'qubiqoin:qubiqoin 750' ]]" "/var/lib/qubiqoin is $(stat -c '%U:%G %a' /var/lib/qubiqoin)"
grep -E '^(NoNewPrivs|CapEff|CapBnd|Seccomp):' "/proc/$PID/status" | tr '\n' ' '
echo
check "grep -q '^NoNewPrivs:.1' /proc/$PID/status && grep -q '^CapEff:.0000000000000000' /proc/$PID/status && grep -q '^CapBnd:.0000000000000000' /proc/$PID/status && grep -q '^Seccomp:.2' /proc/$PID/status" "the hardening is in force: NoNewPrivs, no capabilities, seccomp filter"
check "grep -q ' / / ro' /proc/$PID/mountinfo || grep -qE ' / ro[, ]' /proc/$PID/mountinfo" "the service sees a read-only root filesystem (ProtectSystem=strict)"
check "! journalctl -u qubiqoind.service --no-pager | grep -q \$'\\x1b'" "no terminal colour codes in the journal"
journalctl -u qubiqoind.service --no-pager -n 4 | cut -c1-200

echo "--- the miner: no address yet"
systemctl start qubiqoin-miner.service
sleep 3
check "[[ \$(show qubiqoin-miner.service ExecMainStatus) == 2 && \$(show qubiqoin-miner.service NRestarts) == 0 && \$(systemctl is-active qubiqoin-miner.service) == failed ]]" "without an address the miner unit fails once (status $(show qubiqoin-miner.service ExecMainStatus)) and is not restarted"
systemctl reset-failed qubiqoin-miner.service

echo "--- the miner: with a devnet address (a public label, no key) and the local node"
sed -i -e 's|^QUBIQOIN_NODE=.*|QUBIQOIN_NODE=http://127.0.0.1:42334|' \
	-e 's|^QUBIQOIN_MINER_ADDRESS=.*|QUBIQOIN_MINER_ADDRESS=dqbq1qvqdvzn2xfdn9ya5l3f2ewkadhlgwy0txhwxgz2s79js8fz2r25gs7ck39s|' \
	-e 's|^QUBIQOIN_MINER_ARGS=.*|QUBIQOIN_MINER_ARGS=--backend cpu --threads 2|' /etc/qubiqoin/miner.env
systemctl start qubiqoin-miner.service
check "wait_state qubiqoin-miner.service active 10" "qubiqoin-miner.service is active"
i=0
while ((i < 60)) && [[ $(api /v1/info | field height) -lt 5 ]]; do
	sleep 1
	i=$((i + 1))
done
MPID=$(show qubiqoin-miner.service MainPID)
ps -o user=,pid=,args= -p "$MPID" | cut -c1-160
check "[[ \$(api /v1/info | field height) -ge 5 ]]" "the node is at height $(api /v1/info | field height): the miner unit mines through the node unit"
check "[[ \$(ps -o user= -p $MPID) != root && \$(ps -o user= -p $MPID) != qubiqoin ]]" "the miner runs as a dynamic user ($(ps -o user= -p "$MPID")), neither root nor qubiqoin"
t0=$(date +%s.%N)
systemctl stop qubiqoin-miner.service
t1=$(date +%s.%N)
check "[[ \$(systemctl is-active qubiqoin-miner.service) == inactive && \$(show qubiqoin-miner.service Result) == success ]]" "systemctl stop qubiqoin-miner: $(awk -v a="$t0" -v b="$t1" 'BEGIN {printf "%.2f", b - a}') s, state $(systemctl is-active qubiqoin-miner.service), Result=$(show qubiqoin-miner.service Result)"

echo "--- Restart=on-failure: SIGKILL the node"
h=$(api /v1/info | field height)
kill -KILL "$PID"
sleep 8
check "wait_state qubiqoind.service active 20 && [[ \$(show qubiqoind.service NRestarts) == 1 ]]" "systemd started the node again: NRestarts=$(show qubiqoind.service NRestarts)"
i=0
while ((i < 50)) && ! api /v1/info | grep -q devnet; do
	sleep 0.2
	i=$((i + 1))
done
check "[[ \$(api /v1/info | field height) == $h ]]" "after the kill the node is back at height $(api /v1/info | field height) (was $h)"

echo "--- graceful stop: systemctl stop qubiqoind"
t0=$(date +%s.%N)
systemctl stop qubiqoind.service
t1=$(date +%s.%N)
check "[[ \$(systemctl is-active qubiqoind.service) == inactive && \$(show qubiqoind.service Result) == success && \$(show qubiqoind.service ExecMainStatus) == 0 ]]" "systemctl stop qubiqoind: $(awk -v a="$t0" -v b="$t1" 'BEGIN {printf "%.2f", b - a}') s, Result=$(show qubiqoind.service Result), exit status $(show qubiqoind.service ExecMainStatus)"
check "journalctl -u qubiqoind.service --no-pager -n 5 | grep -q 'qubiqoind stopped'" "the journal ends with a clean shutdown"
check "[[ -f /var/lib/qubiqoin/devnet/peers.dat ]]" "the peer book was written"
journalctl -u qubiqoind.service --no-pager -n 3 | cut -c1-200

echo "--- enable, upgrade while the node runs, then remove the package while it runs"
systemctl enable --now qubiqoind.service 2>&1 | tail -n 1
check "wait_state qubiqoind.service active 20 && [[ \$(systemctl is-enabled qubiqoind.service) == enabled ]]" "systemctl enable --now qubiqoind: enabled and active"
old=$(show qubiqoind.service MainPID)
dpkg -i /tmp/qubiqoin.deb >/tmp/upgrade.log 2>&1 || cat /tmp/upgrade.log
sleep 2
new=$(show qubiqoind.service MainPID)
check "wait_state qubiqoind.service active 20 && [[ $old != \"$new\" && $new != 0 ]]" "installing the package over itself restarted the running node (process $old, then $new) and left it enabled: $(systemctl is-enabled qubiqoind.service)"
i=0
while ((i < 50)) && ! api /v1/info | grep -q devnet; do
	sleep 0.2
	i=$((i + 1))
done
check "[[ \$(api /v1/info | field height) == $h ]]" "after the upgrade the node is at height $(api /v1/info | field height) (was $h)"
check "[[ \$(systemctl is-active qubiqoin-miner.service) == inactive ]]" "the miner, which was stopped, was not started by the upgrade"
apt-get remove -y -qq qubiqoin >/tmp/remove.log 2>&1 || cat /tmp/remove.log
check "[[ ! -e /usr/bin/qubiqoind ]] && ! systemctl is-active --quiet qubiqoind.service" "apt-get remove stopped the node and removed the programs"
check "[[ -s /var/lib/qubiqoin/devnet/chain.redb ]] && grep -q '^QUBIQOIN_NETWORK=devnet' /etc/qubiqoin/qubiqoind.env" "remove kept the data directory and the edited settings"
apt-get purge -y -qq qubiqoin >/tmp/purge.log 2>&1 || cat /tmp/purge.log
check "[[ ! -e /var/lib/qubiqoin && ! -e /etc/qubiqoin && ! -e /etc/systemd/system/multi-user.target.wants/qubiqoind.service ]]" "purge removed the data directory, the settings and the enable link"

echo
echo "$PRETTY_NAME under systemd: $PASS passed, $FAIL failed"
((FAIL == 0))
