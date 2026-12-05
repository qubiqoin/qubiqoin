#!/bin/sh
# Installs, checks, removes and purges the .deb in a fresh container.
#
#   docker run --rm --network <a network with access to the distribution's
#       package mirror> -v <dist-dir>:/dist:ro \
#       -v <repo>/deploy/packaging/tests:/t:ro debian:12 sh /t/install-test.sh
#
# The same script is used for Debian 12 and Ubuntu 24.04. It needs the
# distribution's mirror once, to install the package's dependencies
# (adduser) and systemd (for systemd-analyze). The node is started on devnet
# with --no-seeds and no peers, for a few seconds, on loopback only.
#
# There is no systemd running in such a container, so the units are checked
# with systemd-analyze and the service's command line is run by hand as the
# service user; systemd-run.sh runs the units under a real systemd.
set -u
exec 2>&1
export DEBIAN_FRONTEND=noninteractive LC_ALL=C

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
check() { # condition description
	if eval "$1"; then ok "$2"; else bad "$2"; fi
}

. /etc/os-release
echo "== $PRETTY_NAME, $(uname -m), kernel $(uname -r)"
DEB=$(ls /dist/qubiqoin_*_amd64.deb)
VERSION=$(dpkg-deb -f "$DEB" Version)
echo "== package $(basename "$DEB") version $VERSION sha256 $(sha256sum "$DEB" | cut -d' ' -f1)"
cp "$DEB" /tmp/qubiqoin.deb

# Ubuntu's container image tells dpkg to leave out manual pages and most of
# /usr/share/doc. A real installation has no such rule; drop it so that the
# package is unpacked here as it is on a server.
if [ -f /etc/dpkg/dpkg.cfg.d/excludes ]; then
	echo "== removing the container image's dpkg path excludes (/etc/dpkg/dpkg.cfg.d/excludes)"
	rm -f /etc/dpkg/dpkg.cfg.d/excludes
fi

apt-get update -qq
check "! getent passwd qubiqoin >/dev/null" "before installation there is no user qubiqoin"

echo "+ apt-get install -y --no-install-recommends /tmp/qubiqoin.deb"
if apt-get install -y -qq --no-install-recommends /tmp/qubiqoin.deb >/tmp/install.log 2>&1; then
	ok "the package installs with its dependencies ($(dpkg-deb -f "$DEB" Depends))"
else
	bad "the package installs"
	cat /tmp/install.log
fi

echo "--- dpkg -L qubiqoin"
dpkg -L qubiqoin | sort
for f in /usr/bin/qubiqoind /usr/bin/qubiqoin-miner; do
	check "[ -x $f ] && [ \"\$(stat -c '%U:%G %a' $f)\" = 'root:root 755' ]" "$f is root:root 755"
done
for f in /usr/lib/systemd/system/qubiqoind.service /usr/lib/systemd/system/qubiqoin-miner.service \
	/usr/lib/systemd/system/qubiqoin-update.service /usr/lib/systemd/system/qubiqoin-update.timer \
	/etc/qubiqoin/qubiqoind.env /etc/qubiqoin/miner.env \
	/usr/share/doc/qubiqoin/copyright /usr/share/doc/qubiqoin/changelog.gz \
	/usr/share/doc/qubiqoin/NOTICE /usr/share/doc/qubiqoin/README.Debian \
	/usr/share/man/man1/qubiqoind.1.gz /usr/share/man/man1/qubiqoin-miner.1.gz; do
	check "[ -f $f ] && [ \"\$(stat -c '%U:%G %a' $f)\" = 'root:root 644' ]" "$f is root:root 644"
done
check "[ -z \"\$(dpkg --verify qubiqoin)\" ]" "dpkg --verify finds every file as packaged"
check "[ \"\$(dpkg-query -W -f='\${Conffiles}' qubiqoin | grep -c /etc/qubiqoin/)\" = 2 ]" "the two files in /etc/qubiqoin are conffiles"

echo "--- user"
getent passwd qubiqoin
getent group qubiqoin
uid=$(id -u qubiqoin 2>/dev/null || echo 99999)
check "[ $uid -ge 100 ] && [ $uid -lt 1000 ]" "qubiqoin is a system user (uid $uid)"
check "[ \"\$(getent passwd qubiqoin | cut -d: -f6)\" = /var/lib/qubiqoin ]" "its home is /var/lib/qubiqoin"
check "getent passwd qubiqoin | cut -d: -f7 | grep -q nologin" "it cannot log in (shell nologin)"
check "[ \"\$(stat -c '%U:%G %a' /var/lib/qubiqoin)\" = 'qubiqoin:qubiqoin 750' ]" "/var/lib/qubiqoin is qubiqoin:qubiqoin 750"

echo "--- programs"
check "[ \"\$(qubiqoind --version)\" = 'qubiqoind $VERSION' ]" "qubiqoind --version says: $(qubiqoind --version)"
check "[ \"\$(qubiqoin-miner --version)\" = 'qubiqoin-miner $VERSION' ]" "qubiqoin-miner --version says: $(qubiqoin-miner --version)"
ldd /usr/bin/qubiqoind
check "! ldd /usr/bin/qubiqoind /usr/bin/qubiqoin-miner | grep -q 'not found'" "every shared library is found"
echo "glibc here: $(ldd --version | head -n 1)"

echo "--- nothing is enabled or started"
check "[ ! -e /etc/systemd/system/multi-user.target.wants/qubiqoind.service ] && [ ! -e /etc/systemd/system/multi-user.target.wants/qubiqoin-miner.service ]" "no unit is enabled after installation"
check "! cat /proc/[0-9]*/comm 2>/dev/null | grep -qE '^qubiqoin(d|-miner)\$'" "no qubiqoind or miner process was started"

echo "--- systemd-analyze"
# man-db: `systemd-analyze verify` looks up the manual pages the units name
# in Documentation=, so this also checks that the package ships them.
if apt-get install -y -qq --no-install-recommends systemd man-db >/tmp/systemd-install.log 2>&1; then
	echo "systemd $(systemd-analyze --version | head -n 1)"
	check "man -w qubiqoind >/dev/null 2>&1 && man -w qubiqoin-miner >/dev/null 2>&1" "man finds qubiqoind(1) and qubiqoin-miner(1)"
	for u in qubiqoind.service qubiqoin-miner.service qubiqoin-update.service qubiqoin-update.timer; do
		echo "+ systemd-analyze verify /usr/lib/systemd/system/$u"
		out=$(systemd-analyze verify "/usr/lib/systemd/system/$u" 2>&1)
		rc=$?
		[ -n "$out" ] && echo "$out"
		check "[ $rc -eq 0 ] && [ -z \"\$out\" ]" "systemd-analyze verify $u: exit status $rc, $(printf '%s' "$out" | grep -c .) lines of output"
	done
	check "[ \"\$(systemctl is-enabled qubiqoind.service 2>/dev/null)\" = disabled ]" "systemctl is-enabled qubiqoind.service: $(systemctl is-enabled qubiqoind.service 2>&1)"
	check "[ \"\$(systemctl is-enabled qubiqoin-miner.service 2>/dev/null)\" = disabled ]" "systemctl is-enabled qubiqoin-miner.service: $(systemctl is-enabled qubiqoin-miner.service 2>&1)"
	for u in qubiqoind.service qubiqoin-miner.service; do
		echo "+ systemd-analyze security --offline=true $u (last line)"
		systemd-analyze security --offline=true "/usr/lib/systemd/system/$u" 2>&1 | tail -n 1
	done
else
	echo "[NOT RUN] systemd could not be installed here; systemd-analyze was not run"
	cat /tmp/systemd-install.log
fi

echo "--- the service's command line, by hand, as the service user (devnet, no peers)"
# What ExecStart expands to with QUBIQOIN_NETWORK=devnet and
# QUBIQOIN_EXTRA_ARGS=--no-seeds --allow-private-peers.
NO_COLOR=1 QUBIQOIN_NETWORK=devnet setpriv --reuid qubiqoin --regid qubiqoin --init-groups \
	/usr/bin/qubiqoind --data-dir /var/lib/qubiqoin/devnet --no-seeds --allow-private-peers \
	>/tmp/node.log 2>&1 &
pid=$!
i=0
while [ $i -lt 100 ] && ! grep -q '^qubiqoind ready' /tmp/node.log; do
	sleep 0.2
	i=$((i + 1))
done
check "grep -q '^qubiqoind ready api=127.0.0.1:42334 p2p=0.0.0.0:42333' /tmp/node.log" "the node starts as user qubiqoin: $(grep '^qubiqoind ready' /tmp/node.log)"
check "[ \"\$(stat -c %U /proc/$pid)\" = qubiqoin ]" "the process runs as qubiqoin, not root"
kill -TERM "$pid"
wait "$pid"
rc=$?
check "[ $rc -eq 0 ] && grep -q '^qubiqoind stopped' /tmp/node.log" "SIGTERM stops it cleanly: exit status $rc, it prints 'qubiqoind stopped'"
cat /tmp/node.log
check "[ -s /var/lib/qubiqoin/devnet/chain.redb ] && [ -f /var/lib/qubiqoin/devnet/peers.dat ]" "chain database and peer book are in /var/lib/qubiqoin/devnet: $(find /var/lib/qubiqoin/devnet -mindepth 1 -maxdepth 1 -printf '%f ')"

echo "+ qubiqoind with the packaged default (mainnet)"
setpriv --reuid qubiqoin --regid qubiqoin --init-groups /usr/bin/qubiqoind --data-dir /var/lib/qubiqoin/mainnet
rc=$?
check "[ $rc -eq 2 ]" "mainnet is refused with exit status $rc (the unit does not restart on status 2)"

echo "+ the miner with the packaged /etc/qubiqoin/miner.env (no address yet)"
addr=$(sed -n 's/^QUBIQOIN_MINER_ADDRESS=//p' /etc/qubiqoin/miner.env)
node=$(sed -n 's/^QUBIQOIN_NODE=//p' /etc/qubiqoin/miner.env)
args=$(sed -n 's/^QUBIQOIN_MINER_ARGS=//p' /etc/qubiqoin/miner.env)
# shellcheck disable=SC2086  # the arguments are meant to be split, as systemd does
QUBIQOIN_MINER_ADDRESS="$addr" QUBIQOIN_NODE="$node" /usr/bin/qubiqoin-miner --json $args
rc=$?
check "[ $rc -eq 2 ]" "without an address the miner exits with status $rc (the unit does not restart on status 2)"

echo "--- upgrade path: installing the same package again"
if dpkg -i /tmp/qubiqoin.deb >/tmp/reinstall.log 2>&1; then ok "dpkg -i over the installed package works"; else
	bad "dpkg -i over the installed package"
	cat /tmp/reinstall.log
fi
check "[ -s /var/lib/qubiqoin/devnet/chain.redb ]" "the data directory is untouched by the upgrade"

echo "--- remove"
echo "operator edit" >>/etc/qubiqoin/qubiqoind.env
before=$(sha256sum /var/lib/qubiqoin/devnet/chain.redb | cut -d' ' -f1)
echo "+ apt-get remove -y qubiqoin"
if apt-get remove -y -qq qubiqoin >/tmp/remove.log 2>&1; then ok "apt-get remove succeeds"; else
	bad "apt-get remove"
	cat /tmp/remove.log
fi
check "[ ! -e /usr/bin/qubiqoind ] && [ ! -e /usr/bin/qubiqoin-miner ] && [ ! -e /usr/lib/systemd/system/qubiqoind.service ]" "programs and units are gone"
check "[ \"\$(sha256sum /var/lib/qubiqoin/devnet/chain.redb | cut -d' ' -f1)\" = $before ]" "remove KEEPS /var/lib/qubiqoin (chain.redb unchanged, sha256 $before)"
check "grep -q 'operator edit' /etc/qubiqoin/qubiqoind.env && [ -f /etc/qubiqoin/miner.env ]" "remove keeps /etc/qubiqoin with the operator's edit"
check "getent passwd qubiqoin >/dev/null" "remove keeps the user"
check "[ \"\$(dpkg-query -W -f='\${Status}' qubiqoin)\" = 'deinstall ok config-files' ]" "dpkg status: $(dpkg-query -W -f='${Status}' qubiqoin 2>&1)"

echo "--- purge"
echo "+ apt-get purge -y qubiqoin"
if apt-get purge -y -qq qubiqoin >/tmp/purge.log 2>&1; then ok "apt-get purge succeeds, without a question"; else
	bad "apt-get purge"
	cat /tmp/purge.log
fi
check "[ ! -e /var/lib/qubiqoin ]" "purge REMOVES /var/lib/qubiqoin"
check "[ ! -e /etc/qubiqoin ]" "purge removes /etc/qubiqoin"
check "! dpkg-query -W qubiqoin >/dev/null 2>&1" "dpkg no longer knows the package"
check "getent passwd qubiqoin >/dev/null" "purge keeps the system user (by design; see postrm)"

echo "--- install again after a purge"
if apt-get install -y -qq --no-install-recommends /tmp/qubiqoin.deb >/tmp/install2.log 2>&1; then
	ok "the package installs again (the user already exists)"
else
	bad "the package installs again"
	cat /tmp/install2.log
fi
check "[ \"\$(stat -c '%U:%G %a' /var/lib/qubiqoin)\" = 'qubiqoin:qubiqoin 750' ]" "/var/lib/qubiqoin is back, empty: $(find /var/lib/qubiqoin -mindepth 1 | wc -l) entries"

echo
echo "$PRETTY_NAME: $PASS passed, $FAIL failed"
[ "$FAIL" -eq 0 ]
