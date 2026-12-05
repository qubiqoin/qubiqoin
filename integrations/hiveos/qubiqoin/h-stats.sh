#!/usr/bin/env bash
# shellcheck disable=SC2034  # khs and stats are read by the agent that includes this
# Derived from Genoryn Krypton (integrations/hiveos/genoryn/h-stats.sh); see NOTICE.
#
# Hive OS's agent includes this to read the miner's stats. It must set $khs (total
# hashrate in kH/s) and $stats (JSON). Everything comes from the miner's own JSON event
# lines: nothing is estimated or made up.
#
# The numbers are those of the miner's last `hashrate` event (it writes one every 10
# seconds while it is searching). The miner reports no hashrate while it is not searching
# (it is waiting for the node, or preparing a dataset), and neither does this script: when
# the last `state` event after that report is anything but `mining`, or the miner has
# stopped, the hashrate is 0 and the share counters stay those of the last report. What
# the miner does not report (a hashrate per GPU, a worker name) is left out, not guessed.

qbq_dir=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=/dev/null
. "$qbq_dir/h-manifest.conf"
qbq_log="$CUSTOM_LOG_BASENAME.log"
khs=0
stats=""
qbq_out=""
# Only a log that was written to within the last minute says anything about now.
if [[ -r $qbq_log ]] && (($(date +%s) - $(stat -c %Y "$qbq_log") < 60)); then
	qbq_out=$(tail -n 600 "$qbq_log" | grep -a '^{"' | jq -c -R -s --arg ver "$CUSTOM_VERSION" '
		[split("\n")[] | fromjson? | select(type == "object")] as $e
		| ([$e | to_entries[] | select(.value.event == "hashrate") | .key] | last) as $i
		| if $i == null then empty else
			$e[$i] as $h
			| $e[($i + 1):] as $after
			| ([$after[] | select(.event == "state")] | last) as $state
			| ([$after[] | select(.event == "stopped" or (.event == "error" and .fatal == true))] | length) as $ended
			| (if $ended == 0 and ($state == null or $state.state == "mining")
				then ($h.hashrate_hs // 0) else 0 end) as $hs
			| {
				khs: ($hs / 1000),
				stats: {
					hs: [$hs],
					hs_units: "hs",
					uptime: ($h.uptime_secs // 0),
					ver: $ver,
					ar: [($h.accepted_shares // 0), ($h.rejected_shares // 0)],
					algo: "kryptohash",
					stale: ($h.stale_shares // 0),
					blocks: ($h.blocks // 0),
					height: ($h.height // 0),
					last_share_at: ($h.last_share_at // 0)
				}
			}
		end' 2>/dev/null)
fi
if [[ -n $qbq_out ]]; then
	khs=$(jq -r '.khs' <<<"$qbq_out")
	stats=$(jq -c '.stats' <<<"$qbq_out")
fi
