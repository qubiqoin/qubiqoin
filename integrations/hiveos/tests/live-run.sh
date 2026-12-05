#!/usr/bin/env bash
# The inside of tests/live.sh: runs in the "rig" container. See there.
set -uo pipefail
exec 2>&1
PASS=0
FAIL=0
ok() {
	PASS=$((PASS + 1))
	echo "ok   $*"
}
bad() {
	FAIL=$((FAIL + 1))
	echo "FAIL $*"
}
check() { if eval "$1"; then ok "$2"; else bad "$2"; fi; }

echo "$(grep PRETTY_NAME /etc/os-release | cut -d= -f2), $(ldd --version | head -n 1), $(jq --version)"
PKG=/pkg/${PKGFILE:?}
echo "package $PKGFILE sha256 $(sha256sum "$PKG" | cut -d' ' -f1)"
if [[ -r $PKG.sha256 ]]; then
	check "(cd /pkg && sha256sum -c $PKGFILE.sha256 >/dev/null)" "the package matches its published checksum file"
fi

# Install as Hive OS does: unpack into /hive/miners/custom.
mkdir -p /hive/miners/custom /var/log/miner/custom
tar -xzf "$PKG" -C /hive/miners/custom
M=/hive/miners/custom/qubiqoin
ls -l "$M"
# shellcheck source=/dev/null
. "$M/h-manifest.conf"
echo "CUSTOM_NAME=$CUSTOM_NAME CUSTOM_VERSION=$CUSTOM_VERSION"
check "[[ \$($M/qubiqoin-miner --version) == 'qubiqoin-miner $CUSTOM_VERSION' ]]" "the packaged miner runs on this C library and is version $CUSTOM_VERSION"
check "(cd $M && sha256sum -c qubiqoin-miner.sha256 >/dev/null)" "the packaged miner matches qubiqoin-miner.sha256"

# The Flight Sheet: wallet template with a worker suffix, the node as the pool URL, extra
# arguments. The address is a devnet address derived from a public label; it has no key.
ADDR=dqbq1qvqdvzn2xfdn9ya5l3f2ewkadhlgwy0txhwxgz2s79js8fz2r25gs7ck39s
export CUSTOM_TEMPLATE="$ADDR.rig01" CUSTOM_URL="http://127.0.0.1:42334" CUSTOM_USER_CONFIG="--backend cpu --threads 2 --report-interval 2"
if bash "$M/h-config.sh"; then ok "h-config.sh accepts the Flight Sheet"; else bad "h-config.sh accepts the Flight Sheet"; fi
echo "--- $CUSTOM_CONFIG_FILENAME"
cat "$CUSTOM_CONFIG_FILENAME"

export QUBIQOIN_FAIL_WAIT=0
bash "$M/h-run.sh" >/tmp/h-run.out 2>&1 &
RUN=$!
LOG=$CUSTOM_LOG_BASENAME.log

# Wait for the miner's hashrate reports (it writes one every 2 seconds here).
i=0
while ((i < 90)) && [[ $(grep -c '"event":"hashrate"' "$LOG" 2>/dev/null) -lt 3 ]]; do
	sleep 1
	i=$((i + 1))
done
check "[[ \$(grep -c '\"event\":\"hashrate\"' $LOG) -ge 3 ]]" "the real miner mines against the real node and reports (after $i s)"
echo "--- first lines of the Hive OS log"
head -n 6 "$LOG" | cut -c1-240
echo "--- last hashrate event"
grep '"event":"hashrate"' "$LOG" | tail -n 1

khs="" stats=""
# shellcheck source=/dev/null
. "$M/h-stats.sh"
echo "--- h-stats.sh: khs=$khs"
echo "--- h-stats.sh: stats=$stats"
check "jq -e . <<<'$stats' >/dev/null" "stats is valid JSON"
check "awk -v k='$khs' 'BEGIN { exit !(k > 0) }'" "khs is greater than zero ($khs)"
check "jq -e '.ar[0] > 0 and .ar[1] == 0 and .algo == \"kryptohash\" and .ver == \"$CUSTOM_VERSION\" and .hs_units == \"hs\" and .height >= 1' <<<'$stats' >/dev/null" "accepted shares counted, none rejected, algorithm and version right"
last=$(grep '"event":"hashrate"' "$LOG" | tail -n 1)
check "[[ \$(jq -r '.hs[0]' <<<'$stats') == \$(jq -r .hashrate_hs <<<'$last') ]]" "the hashrate in stats is the miner's own last figure"

# A second start while the first runs is refused.
QUBIQOIN_FAIL_WAIT=0 bash "$M/h-run.sh" >/tmp/h-run2.out 2>&1
check "grep -q 'already running' /tmp/h-run2.out" "a second h-run.sh is refused while the miner runs"

# Hive OS ends the miner by ending its screen session; here the process is sent SIGTERM.
miner_pids() {
	local p
	for p in /proc/[0-9]*; do
		if [[ $(cat "$p/comm" 2>/dev/null) == qubiqoin-miner ]]; then echo "${p#/proc/}"; fi
	done
}
for pid in $(miner_pids); do kill -TERM "$pid"; done
wait "$RUN" 2>/dev/null
check "[[ -z \$(miner_pids) ]]" "the miner ends when it is sent SIGTERM"

echo
echo "passed $PASS, failed $FAIL"
((FAIL == 0))
