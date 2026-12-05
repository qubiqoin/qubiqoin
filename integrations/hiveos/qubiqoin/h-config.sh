#!/usr/bin/env bash
# Derived from Genoryn Krypton (integrations/hiveos/genoryn/h-config.sh); see NOTICE.
#
# Hive OS calls this before every start of the miner, with the Flight Sheet in scope:
#   CUSTOM_TEMPLATE     wallet and worker template: your QUBIQOIN address (%WAL%)
#   CUSTOM_URL          pool URL: the API URL of the QUBIQOIN node to mine through
#   CUSTOM_USER_CONFIG  extra config arguments, passed through to the miner:
#                       --backend, --devices, --threads, --max-cpu, --batch, --report-interval
# It checks them and writes the miner's config. Recovery phrases and keys are never asked
# for: mining needs only a public address.

DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=/dev/null
. "$DIR/h-manifest.conf"
# shellcheck source=qubiqoin-check.sh
. "$DIR/qubiqoin-check.sh"

qubiqoin_config() {
	# A Flight Sheet that does not pass leaves no config behind: the miner then does not
	# start with the settings of an earlier one.
	rm -f "$CUSTOM_CONFIG_FILENAME"
	# The address is the first word of the template (a worker suffix such as
	# "%WAL%.%WORKER_NAME%" is dropped: the network knows miners by address).
	local address node args word
	address=${CUSTOM_TEMPLATE%%[[:space:]]*}
	address=${address%%.*}
	address=${address%%/*}
	if ! qubiqoin_valid_address "$address"; then
		echo "qubiqoin: the wallet in the Flight Sheet is not a QUBIQOIN address (qbq1..., tqbq1... or dqbq1...; not a Q-ID name, and never a recovery phrase or a key)" >&2
		return 1
	fi
	node=${CUSTOM_URL%%[[:space:]]*}
	node=${node%/}
	[[ -n $node ]] || node=${CUSTOM_DEFAULT_NODE-}
	if [[ -z $node ]]; then
		echo "qubiqoin: the pool URL is empty: put the API URL of a QUBIQOIN node there, for example http://192.168.1.10:40334" >&2
		return 1
	fi
	if ! qubiqoin_valid_node "$node"; then
		echo "qubiqoin: the pool URL must be https://<node> or http:// to a node on this computer or the local network (got: ${node:0:80})" >&2
		return 1
	fi
	if ! args=$(qubiqoin_extra_args "${CUSTOM_USER_CONFIG-}"); then
		echo "qubiqoin: extra config arguments may only be --backend, --devices, --threads, --max-cpu, --batch and --report-interval, each with a value" >&2
		return 1
	fi
	local conf=$CUSTOM_CONFIG_FILENAME tmp
	mkdir -p "$(dirname "$conf")" || return 1
	tmp=$(mktemp "$conf.XXXXXX") || return 1
	chmod 600 "$tmp"
	{
		printf 'NODE=%s\n' "$node"
		printf 'ADDRESS=%s\n' "$address"
		while IFS= read -r word; do
			if [[ -n $word ]]; then printf 'ARG=%s\n' "$word"; fi
		done <<<"$args"
	} >"$tmp" && mv -f "$tmp" "$conf"
}

qubiqoin_config
