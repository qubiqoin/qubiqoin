#!/usr/bin/env bash
# Checks for the QUBIQOIN Hive OS package, shared by h-config.sh and the tests.
# Derived from Genoryn Krypton (integrations/hiveos/genoryn/genoryn-check.sh); see NOTICE.
#
# Everything a Flight Sheet passes in is checked here before the miner is started; nothing
# from it is ever evaluated as shell code.

# A payout address: qbq1... (mainnet), tqbq1... (testnet) or dqbq1... (devnet) followed by
# 59 Bech32 characters, all lower case or all upper case. Only the shape is checked here;
# the miner checks the checksum and the network itself. A Q-ID name (name.q) is not an
# address and is refused, as the miner refuses it.
qubiqoin_valid_address() {
	local a=$1
	[[ ${#a} -le 100 ]] || return 1
	[[ $a =~ ^(qbq|tqbq|dqbq)1[ac-hj-np-z02-9]{59}$ ]] && return 0
	[[ $a =~ ^(QBQ|TQBQ|DQBQ)1[AC-HJ-NP-Z02-9]{59}$ ]] && return 0
	return 1
}

# The node's API URL: https to any host name or address, or plain http to this computer or
# a private network address only (a node on the farm's own network).
qubiqoin_valid_node() {
	local u=${1%/}
	[[ ${#u} -le 200 ]] || return 1
	if [[ $u =~ ^https://[A-Za-z0-9]([A-Za-z0-9.-]{0,251}[A-Za-z0-9])?(:[0-9]{1,5})?$ ]]; then
		return 0
	fi
	if [[ $u =~ ^http://(localhost|127\.[0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,3}|10\.[0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,3}|192\.168\.[0-9]{1,3}\.[0-9]{1,3}|172\.(1[6-9]|2[0-9]|3[01])\.[0-9]{1,3}\.[0-9]{1,3})(:[0-9]{1,5})?$ ]]; then
		return 0
	fi
	return 1
}

# Extra arguments from the Flight Sheet are passed through to the miner, but only these
# options, each with a value of the right form. Prints the accepted words one per line;
# fails on anything else. The node and the address come from the Flight Sheet's own fields,
# so --node, --address and --address-file are not accepted here, and neither is anything
# that changes what the package reads back (--json, --stdin-control, --list-devices).
qubiqoin_extra_args() {
	local -a words
	read -r -a words <<<"$1"
	local i=0 flag value
	while ((i < ${#words[@]})); do
		flag=${words[i]}
		value=${words[i + 1]-}
		case $flag in
		--backend) [[ $value =~ ^(auto|cpu|cuda|opencl)$ ]] || return 1 ;;
		--devices) [[ $value =~ ^[0-9]{1,2}(,[0-9]{1,2}){0,31}$ ]] || return 1 ;;
		--threads) [[ $value =~ ^[0-9]{1,3}$ ]] && ((10#$value >= 1)) || return 1 ;;
		--max-cpu) [[ $value =~ ^[0-9]{1,3}$ ]] && ((10#$value >= 1 && 10#$value <= 100)) || return 1 ;;
		--batch) [[ $value =~ ^[0-9]{3,10}$ ]] && ((10#$value >= 256 && 10#$value <= 4294967295)) || return 1 ;;
		--report-interval) [[ $value =~ ^[0-9]{1,4}$ ]] && ((10#$value >= 1)) || return 1 ;;
		*) return 1 ;;
		esac
		printf '%s\n%s\n' "$flag" "$value"
		i=$((i + 2))
	done
}
