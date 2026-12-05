#!/usr/bin/env bash
# Derived from Genoryn Krypton (integrations/hiveos/tests/test.sh); see NOTICE.
#
# Tests of the Hive OS package, in a Linux container laid out like a Hive OS rig
# (/hive/miners/custom/qubiqoin, /var/log/miner/custom). A stand-in miner prints the event
# lines the real one prints (taken from docs/mining/README.md and from a real devnet run),
# so every check runs in seconds; tests/live.sh runs the real package against a devnet node.
#
#   integrations/hiveos/tests/run.sh      (starts this in Docker)
#
# This is not Hive OS. It checks the scripts, not the Hive OS agent that calls them.
set -uo pipefail
SRC=${SRC:-/src/integrations/hiveos}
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
# A config that must be accepted, then checked.
accepted() { # template url extra condition name
	if conf "$1" "$2" "$3"; then check "$4" "$5"; else bad "$5 (h-config.sh refused it)"; fi
}

M=/hive/miners/custom/qubiqoin
rm -rf "$M" /var/log/miner/custom && mkdir -p "$M" /var/log/miner/custom
cp "$SRC"/qubiqoin/* "$M/"
chmod 755 "$M"/*.sh

echo "bash $BASH_VERSION, $(jq --version), $(grep PRETTY_NAME /etc/os-release | cut -d= -f2)"

# Shell lint: every script, as Hive OS runs them.
if command -v shellcheck >/dev/null; then
	echo "shellcheck $(shellcheck --version | sed -n 's/^version: //p')"
	if shellcheck -x -P "$M" -s bash "$M"/*.sh "$SRC"/build-package.sh "$SRC"/tests/*.sh; then ok "shellcheck finds nothing"; else bad "shellcheck"; fi
else
	bad "shellcheck is not installed"
fi

# Addresses of the three networks, of the real shape (59 Bech32 characters). The devnet one
# is a real address with a valid checksum (a public label, no key).
DEV=dqbq1qvqdvzn2xfdn9ya5l3f2ewkadhlgwy0txhwxgz2s79js8fz2r25gs7ck39s
MAIN=qbq1qws005vglja5xj455vavwpk2lwrc3luk6fuh7klz5x985gy62cj0stkwc7u
TEST=tqbq1qws005vglja5xj455vavwpk2lwrc3luk6fuh7klz5x985gy62cj0sqe2xpf
PHRASE="abandon ability able about above absent absorb abstract absurd abuse access accident account accuse achieve acid acoustic acquire across act action actor actress actual"
export CUSTOM_CONFIG_FILENAME=$M/qubiqoin.conf
conf() { # template url extra -> exit status of h-config
	CUSTOM_TEMPLATE=$1 CUSTOM_URL=$2 CUSTOM_USER_CONFIG=$3 bash "$M/h-config.sh" 2>/dev/null
}

# h-config.sh: what is accepted, and what never is.
accepted "$DEV" "http://192.168.1.10:42334" "" "grep -qx 'NODE=http://192.168.1.10:42334' $M/qubiqoin.conf && grep -qx 'ADDRESS=$DEV' $M/qubiqoin.conf && ! grep -q '^ARG=' $M/qubiqoin.conf" "a devnet address and a node on the farm's network over http"
echo "--- the config h-config.sh wrote from that Flight Sheet:"
cat "$M/qubiqoin.conf"
check "[[ \$(stat -c %a $M/qubiqoin.conf) == 600 ]]" "the config is readable by root only"
accepted "$MAIN" "https://node.example.org:40334/" "--backend cuda --devices 0,2 --max-cpu 50" "grep -qx 'NODE=https://node.example.org:40334' $M/qubiqoin.conf && [[ \$(grep -c '^ARG=' $M/qubiqoin.conf) -eq 6 ]]" "a mainnet address, an https node and allowed options"
accepted "$TEST.rig7" "http://10.0.0.5:41334" "" "grep -qx 'ADDRESS=$TEST' $M/qubiqoin.conf" "a worker suffix after the address is dropped"
accepted "${DEV^^}" "http://127.0.0.1:42334" "--threads 8 --report-interval 5" "grep -qx 'ARG=8' $M/qubiqoin.conf && grep -qx 'ARG=--report-interval' $M/qubiqoin.conf" "an upper-case address; a node on the rig itself; --threads and --report-interval"
accepted "$DEV" "http://127.0.0.1:42334" "--backend opencl --batch 2097152" "grep -qx 'ARG=2097152' $M/qubiqoin.conf" "--batch within the miner's range"
if conf "$DEV" "" ""; then bad "accepted an empty pool URL"; else ok "an empty pool URL is refused (there is no default node)"; fi
check "[[ ! -e $M/qubiqoin.conf ]]" "a refused Flight Sheet leaves no config behind"
for t in "$PHRASE" "" "alex.q" "dqbq1short" "0x$(printf 'f%.0s' {1..40})" "bc1qw508d6qejxtdg4y5r3zarvary0c5xw7kv8f3t4" "$DEV;reboot" "\$(reboot)" "$DEV\`reboot\`" "dqbq1$(printf 'b%.0s' {1..59})" "Dqbq1${DEV:5}"; do
	if conf "$t" "http://127.0.0.1:42334" ""; then bad "accepted the wallet '${t:0:30}'"; else ok "refused the wallet '${t:0:30}'"; fi
done
for u in "http://node.example.org:40334" "ftp://node.example.org" "https://node.example.org/x;reboot" "https://\$(reboot)" "stratum+tcp://pool:3333" "http://8.8.8.8:40334" "https://-bad.example" "127.0.0.1:40334"; do
	if conf "$DEV" "$u" ""; then bad "accepted the node '$u'"; else ok "refused the node '$u'"; fi
done
accepted "$DEV" "https://n1.example.org https://n2.example.org" "" "grep -qx 'NODE=https://n1.example.org' $M/qubiqoin.conf" "of several pool URLs the first is used"
for x in "--node https://evil.example" "--address $MAIN" "--address-file /etc/passwd" "--backend gpu" "--devices 0;reboot" "--threads" "--max-cpu 0" "--max-cpu 101" "\$(reboot)" "--json" "--stdin-control" "--list-devices" "--batch 255" "--batch -1" "--private-key x"; do
	if conf "$DEV" "http://127.0.0.1:42334" "$x"; then bad "accepted the options '$x'"; else ok "refused the options '$x'"; fi
done
# A default node in the manifest is used when the Flight Sheet names none.
sed -i 's|^CUSTOM_DEFAULT_NODE=.*|CUSTOM_DEFAULT_NODE=https://node.example.org|' "$M/h-manifest.conf"
accepted "$DEV" "" "" "grep -qx 'NODE=https://node.example.org' $M/qubiqoin.conf" "with CUSTOM_DEFAULT_NODE set, an empty pool URL uses it"
sed -i 's|^CUSTOM_DEFAULT_NODE=.*|CUSTOM_DEFAULT_NODE=|' "$M/h-manifest.conf"

# A stand-in miner: the real one's --version and JSON event lines, then it stays until
# stopped. The lines are qubiqoin-miner 0.1.0's own (docs/mining/README.md), with the
# counters set to known values.
stub() {
	cat >"$M/qubiqoin-miner" <<-EOF
		#!/usr/bin/env bash
		if [[ \${1-} == --version ]]; then echo "qubiqoin-miner $1"; exit 0; fi
		echo "args: \$* address=\$QUBIQOIN_MINER_ADDRESS" >&2
		echo '{"address":"$DEV","backend":"cpu","event":"started","network":"devnet","node":"http://127.0.0.1:42334","pid":4242,"version":"$1"}'
		echo '{"backend":"cpu","event":"device","index":0,"memory_mib":null,"name":"32 logical cores","threads":2}'
		echo '{"backend":"cpu","epoch":0,"event":"state","state":"preparing_dataset"}'
		echo '{"difficulty":"200","epoch":0,"event":"state","height":4242,"job_id":1,"share_difficulty":"6","state":"mining"}'
		echo '{"event":"share","hash":"ebfb15c9826d4dff87a1a949135ff4fe1d0662799297ac994603b84ad63205b4","height":4242,"result":"accepted"}'
		echo '{"accepted_shares":12,"blocks":1,"device":"CPU x2 threads","event":"hashrate","hashes":115000,"hashrate_hs":1520.5,"height":4242,"interval_hashes":15205,"interval_mining_secs":9.96,"interval_secs":10.0,"last_share_at":1796350697,"mining_secs":75.0,"network_fraction":0.5,"network_hashrate_hs":3041.0,"rejected_shares":1,"stale_shares":2,"unpaid":314799766,"uptime_secs":75}'
		echo '{"difficulty":"200","epoch":0,"event":"state","height":4243,"job_id":2,"share_difficulty":"6","state":"mining"}'
		sleep "\${STUB_SLEEP:-0}"
	EOF
	chmod 755 "$M/qubiqoin-miner"
	(cd "$M" && sha256sum qubiqoin-miner >qubiqoin-miner.sha256)
}
export QUBIQOIN_FAIL_WAIT=0 QUBIQOIN_LOCK=/tmp/qubiqoin-test.lock
LOG=/var/log/miner/custom/qubiqoin.log
VER=$(sed -n 's/^CUSTOM_VERSION=//p' "$M/h-manifest.conf")

conf "$DEV" "http://127.0.0.1:42334" "--backend cpu --threads 2"
stub "$VER"
: >"$LOG"
bash "$M/h-run.sh" >/dev/null 2>&1
check "grep -q 'args: --node http://127.0.0.1:42334 --json --backend cpu --threads 2 address=$DEV' $LOG" "h-run starts the miner with exactly the checked settings"
check "grep -q '\"event\":\"hashrate\"' $LOG" "the miner's output goes to the Hive OS log"
check "! grep -q '$DEV' <(grep '^qubiqoin: starting' $LOG)" "the start line shows the address shortened"

# h-stats.sh: the numbers come from the miner's last hashrate event.
khs="" stats=""
# shellcheck source=/dev/null
. "$M/h-stats.sh"
echo "--- khs=$khs"
echo "--- stats=$stats"
check "[[ \$khs == 1.5205 ]]" "khs is the miner's hashrate in kH/s ($khs)"
check "[[ \$(jq -c .ar <<<'$stats') == '[12,1]' && \$(jq -r .uptime <<<'$stats') == 75 && \$(jq -r .algo <<<'$stats') == kryptohash && \$(jq -r .ver <<<'$stats') == $VER ]]" "stats: accepted and rejected shares, uptime, algorithm, version"
check "jq -e '.hs == [1520.5] and .hs_units == \"hs\"' <<<'$stats' >/dev/null" "the hashrate is the miner's total, not split up by guess"
check "jq -e '.stale == 2 and .blocks == 1 and .height == 4242 and .last_share_at == 1796350697' <<<'$stats' >/dev/null" "stale shares, blocks, height and the time of the last share are the miner's"
echo 'garbage {"event":"hashrate" not json' >>"$LOG"
echo 'thread main panicked at somewhere: not a JSON line' >>"$LOG"
# shellcheck source=/dev/null
. "$M/h-stats.sh"
check "[[ \$khs == 1.5205 ]]" "broken and non-JSON lines in the log are ignored"
echo '{"attempt":1,"code":"node_unreachable","event":"state","reason":"the node cannot be reached","retry_in_ms":1000,"state":"checking_node"}' >>"$LOG"
# shellcheck source=/dev/null
. "$M/h-stats.sh"
check "[[ \$khs == 0 ]] && jq -e '.hs == [0] and .ar == [12,1]' <<<'$stats' >/dev/null" "while the miner waits for its node the hashrate is 0; the share counters stay"
echo '{"difficulty":"200","epoch":0,"event":"state","height":4244,"job_id":3,"share_difficulty":"6","state":"mining"}' >>"$LOG"
# shellcheck source=/dev/null
. "$M/h-stats.sh"
check "[[ \$khs == 1.5205 ]]" "back in the mining state the last report counts again"
echo '{"accepted_shares":12,"blocks":1,"clean":true,"event":"stopped","hashes":115000,"height":4244,"last_share_at":1796350697,"mining_secs":75.2,"reason":"stop","rejected_shares":1,"stale_shares":2,"uptime_secs":80}' >>"$LOG"
# shellcheck source=/dev/null
. "$M/h-stats.sh"
check "[[ \$khs == 0 ]]" "a miner that has stopped reports no hashrate"
: >"$LOG"
echo '{"backend":"cpu","epoch":0,"event":"state","state":"preparing_dataset"}' >>"$LOG"
# shellcheck source=/dev/null
. "$M/h-stats.sh"
check "[[ \$khs == 0 && -z \$stats ]]" "before the first hashrate report there are no stats"
stub "$VER"
: >"$LOG"
bash "$M/h-run.sh" >/dev/null 2>&1
touch -d '5 minutes ago' "$LOG"
# shellcheck source=/dev/null
. "$M/h-stats.sh"
check "[[ \$khs == 0 && -z \$stats ]]" "a log that has gone quiet reports nothing rather than old numbers"

# h-run.sh refuses what it must refuse.
printf 'x' >>"$M/qubiqoin-miner"
: >"$LOG"
bash "$M/h-run.sh" >/dev/null 2>&1
check "grep -q 'does not match its checksum' $LOG && ! grep -q 'args:' $LOG" "a changed miner binary is never started"
stub "9.9.9"
: >"$LOG"
bash "$M/h-run.sh" >/dev/null 2>&1
check "grep -q \"is version '9.9.9'\" $LOG" "a miner of another version than the package is not started"
rm -f "$M/qubiqoin-miner"
bash "$M/h-run.sh" >/dev/null 2>&1
check "grep -q 'is missing' $LOG" "a missing miner is reported"
stub "$VER"
rm -f "$CUSTOM_CONFIG_FILENAME"
bash "$M/h-run.sh" >/dev/null 2>&1
check "grep -q 'no checked config' $LOG" "no checked config, no start"
conf "$DEV" "http://127.0.0.1:42334" ""
STUB_SLEEP=5 bash "$M/h-run.sh" >/dev/null 2>&1 &
sleep 2
: >"$LOG"
bash "$M/h-run.sh" >/dev/null 2>&1
if grep -q 'already running' "$LOG"; then ok "a second miner on the same rig is refused"; else
	bad "a second miner on the same rig is refused"
	cat "$LOG"
	jobs -l
fi
wait

echo
echo "passed $PASS, failed $FAIL"
((FAIL == 0))
