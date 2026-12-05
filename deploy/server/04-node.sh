#!/usr/bin/env bash
# QUBIQOIN seed host: the node (qubiqoind, a "DNA"). Idempotent. Contains no secrets.
#
# Installs the node from a release package as a service of its own
# unprivileged user, opens its P2P port and nothing else, and checks the
# result. For Ubuntu 24.04.
#
# Usage (as root):
#   bash 04-node.sh /root/qubiqoin_0.1.0_amd64.deb [network] [sha256]
#   bash 04-node.sh /root/qubiqoin-0.1.0-linux-x86_64.tar.gz [network] [sha256]
#
#   network  mainnet (default), testnet or devnet
#   sha256   the published SHA-256 of the package; checked when given
#
# From an operator's machine, after copying the package to the host:
#   ssh root@host "bash -s -- /root/qubiqoin_0.1.0_amd64.deb devnet" < deploy/server/04-node.sh
#
# What it does, in this order:
#   1. Checks the package and runs the node inside it once, in a scratch
#      directory, as `nobody`, on loopback, to learn whether the network is
#      launched. A network whose genesis block is not frozen is refused by the
#      node itself, and then by this script: NOTHING on the host is changed.
#   2. Installs the package. A .deb brings the user `qubiqoin`, the hardened
#      unit qubiqoind.service and /var/lib/qubiqoin with it; for a .tar.gz
#      this script creates the same things, with the programs in
#      /usr/local/bin and the unit in /etc/systemd/system.
#   3. Writes /etc/qubiqoin/qubiqoind.env: the network, archive mode, P2P on
#      0.0.0.0:<port>, the API on 127.0.0.1:<port> and nowhere else, and the
#      public API mode when PUBLIC_API=on (below).
#   4. Fixes the ownership of /var/lib/qubiqoin. That is all it ever does to
#      an existing data directory: nothing in it is created, moved or deleted
#      by this script.
#   5. Allows the P2P port in ufw, removes this script's rules for the other
#      networks' P2P ports and any rule that allows the API port.
#   6. Enables the service and (re)starts it, only if something changed.
#      Then enables and starts qubiqoin-update.timer, the automatic update
#      (a .deb brings it; for a .tar.gz this script installs it from the
#      archive, with the programs' path of this kind of installation). A
#      package without it is installed as before, and says so.
#   7. Self-checks. Exit status 0 only if all of them pass.
#
# AUTO_UPDATE=off in the environment (AUTO_UPDATE=off bash 04-node.sh ...)
# disables and stops qubiqoin-update.timer instead of enabling it.
#
# PUBLIC_API=on in the environment (PUBLIC_API=on bash 04-node.sh ...) adds
# `--public-api --trusted-proxy 127.0.0.1` to the node's options, for the
# node behind the public API proxy on this host (api.qubiqoin.com in
# deploy/caddy/Caddyfile): no mining work, no list of peers, no
# /v1/node/self. Only the project's seed host needs it. The default, off,
# is an ordinary node, as before this option existed; switching it either
# way rewrites the settings and restarts the node once.
#
# Ports:  mainnet 40333 (P2P) 40334 (API);  testnet 41333 41334;  devnet 42333 42334.
set -euo pipefail

# Everything runs inside main, called on the last line with its standard input
# closed: the script may arrive on standard input itself (ssh host "bash -s"),
# and no command in it may read from there.
main() {
PACKAGE="${1:?path to qubiqoin_<version>_amd64.deb or qubiqoin-<version>-linux-x86_64.tar.gz}"
NETWORK="${2:-mainnet}"
WANT_SHA="${3:-}"
PUBLIC_API="${PUBLIC_API:-off}"

if [ "$(id -u)" -ne 0 ]; then
  echo "must run as root" >&2
  exit 1
fi
case "$PUBLIC_API" in
  on | off) ;;
  *) echo "PUBLIC_API must be on or off, not '$PUBLIC_API'; nothing changed" >&2; exit 1 ;;
esac

case "$NETWORK" in
  mainnet) P2P=40333; API=40334 ;;
  testnet) P2P=41333; API=41334 ;;
  devnet)  P2P=42333; API=42334 ;;
  *) echo "unknown network '$NETWORK': use mainnet, testnet or devnet" >&2; exit 1 ;;
esac
ALL_P2P="40333 41333 42333"
ALL_API="40334 41334 42334"

if [ ! -s "$PACKAGE" ]; then
  echo "no such package: $PACKAGE" >&2
  exit 1
fi
case "$PACKAGE" in
  *.deb) KIND=deb ;;
  *.tar.gz) KIND=tar ;;
  *) echo "the package must be a .deb or a .tar.gz" >&2; exit 1 ;;
esac

HAVE_SHA="$(sha256sum "$PACKAGE" | cut -d' ' -f1)"
if [ -n "$WANT_SHA" ] && [ "$WANT_SHA" != "$HAVE_SHA" ]; then
  echo "refusing: the package's SHA-256 is $HAVE_SHA, not the one given; nothing changed" >&2
  exit 1
fi

# --- 1. look at the package before anything on the host changes ---------------

STAGE="$(mktemp -d /tmp/.qubiqoin-stage.XXXXXX)"
trap 'rm -rf "$STAGE"' EXIT
chmod 755 "$STAGE"
mkdir "$STAGE/pkg" "$STAGE/probe"

if [ "$KIND" = deb ]; then
  if [ "$(dpkg-deb -f "$PACKAGE" Package 2>/dev/null)" != qubiqoin ] ||
     [ "$(dpkg-deb -f "$PACKAGE" Architecture 2>/dev/null)" != "$(dpkg --print-architecture)" ]; then
    echo "refusing: not a qubiqoin package for this architecture; nothing changed" >&2
    exit 1
  fi
  dpkg-deb -x "$PACKAGE" "$STAGE/pkg"
  NEW_BIN="$STAGE/pkg/usr/bin/qubiqoind"
  NEW_UNIT="$STAGE/pkg/usr/lib/systemd/system/qubiqoind.service"
  if dpkg-query -W -f='${Status}' qubiqoin 2>/dev/null | grep -q 'install ok installed'; then :; elif [ -e /usr/local/bin/qubiqoind ]; then
    echo "refusing: this host has the node from a .tar.gz in /usr/local/bin; give a .tar.gz again, or remove that installation first; nothing changed" >&2
    exit 1
  fi
else
  # Refuse archives with absolute paths or parent-directory entries.
  if tar -tzf "$PACKAGE" | grep -E '(^/|(^|/)\.\.(/|$))' >/dev/null; then
    echo "refusing: the archive contains unsafe paths; nothing changed" >&2
    exit 1
  fi
  tar -xzf "$PACKAGE" -C "$STAGE/pkg" --no-same-owner --no-same-permissions
  TOP="$(find "$STAGE/pkg" -mindepth 1 -maxdepth 1 -type d | head -n 1)"
  if [ -z "$TOP" ] || [ ! -f "$TOP/qubiqoind" ] || [ ! -f "$TOP/SHA256SUMS" ] ||
     [ ! -f "$TOP/systemd/qubiqoind.service" ]; then
    echo "refusing: the archive is not a qubiqoin Linux package; nothing changed" >&2
    exit 1
  fi
  if ! (cd "$TOP" && sha256sum -c SHA256SUMS >/dev/null 2>&1); then
    echo "refusing: the programs in the archive do not match its SHA256SUMS; nothing changed" >&2
    exit 1
  fi
  chmod 755 "$TOP/qubiqoind" "$TOP/qubiqoin-miner"
  NEW_BIN="$TOP/qubiqoind"
  NEW_UNIT="$TOP/systemd/qubiqoind.service"
  if dpkg-query -W -f='${Status}' qubiqoin 2>/dev/null | grep -q 'install ok installed'; then
    echo "refusing: this host has the qubiqoin .deb installed; give a .deb again, or remove the package first; nothing changed" >&2
    exit 1
  fi
fi
if [ ! -x "$NEW_BIN" ] || [ ! -s "$NEW_UNIT" ]; then
  echo "refusing: the package holds no qubiqoind or no unit file; nothing changed" >&2
  exit 1
fi
VERSION="$("$NEW_BIN" --version 2>/dev/null | awk '{print $2}')"
if [ -z "$VERSION" ]; then
  echo "refusing: the node in the package does not run on this host; nothing changed" >&2
  exit 1
fi
if ! "$NEW_BIN" --help 2>/dev/null | grep -q -- '--mode'; then
  echo "refusing: this node has no --mode option; this script expects one (archive); nothing changed" >&2
  exit 1
fi
EXTRA_ARGS="--mode archive --listen 0.0.0.0:$P2P --rpc 127.0.0.1:$API"
if [ "$PUBLIC_API" = on ]; then
  for opt in --public-api --trusted-proxy; do
    if ! "$NEW_BIN" --help 2>/dev/null | grep -q -- "$opt"; then
      echo "refusing: PUBLIC_API=on, but this node has no $opt option; nothing changed" >&2
      exit 1
    fi
  done
  EXTRA_ARGS="$EXTRA_ARGS --public-api --trusted-proxy 127.0.0.1"
fi

# Is the network launched? The node says so itself: on a network whose genesis
# block is not frozen it ends at once with status 2 and "has not been
# launched". Otherwise it starts; here that is for a few seconds, without
# privileges, in a scratch directory, on loopback, with no seeds.
chown nobody:nogroup "$STAGE/probe"
set +e
timeout -s TERM 8 setpriv --reuid nobody --regid nogroup --clear-groups \
  "$NEW_BIN" --network "$NETWORK" --data-dir "$STAGE/probe" --no-seeds \
  --listen 127.0.0.1:0 --rpc 127.0.0.1:0 >"$STAGE/probe.out" 2>&1
probe=$?
set -e
if grep -q 'has not been launched' "$STAGE/probe.out"; then
  echo "refusing: qubiqoind $VERSION says that $NETWORK has not launched:" >&2
  sed -n '1,2p' "$STAGE/probe.out" >&2
  echo "nothing on this host was changed" >&2
  exit 1
fi
if [ "$probe" -ne 124 ] && [ "$probe" -ne 0 ]; then
  echo "refusing: qubiqoind $VERSION did not start on $NETWORK in a scratch directory (status $probe):" >&2
  sed -n '1,5p' "$STAGE/probe.out" >&2
  echo "nothing on this host was changed" >&2
  exit 1
fi
if ! grep -q '^qubiqoind ready' "$STAGE/probe.out"; then
  echo "refusing: qubiqoind $VERSION did not report ready on $NETWORK within 8 s; nothing changed" >&2
  exit 1
fi
echo "--- package"
echo "$(basename "$PACKAGE")  sha256 $HAVE_SHA"
echo "qubiqoind $VERSION, network $NETWORK: launched; P2P $P2P, API 127.0.0.1:$API"
[ "$PUBLIC_API" = off ] || echo "public API mode: --public-api --trusted-proxy 127.0.0.1"

# What decides whether the service has to be restarted at the end.
state_of() {
  {
    sha256sum "$1" 2>/dev/null || true
    sha256sum /etc/qubiqoin/qubiqoind.env 2>/dev/null || true
    systemctl cat qubiqoind.service 2>/dev/null || true
  } | sha256sum | cut -d' ' -f1
}

export DEBIAN_FRONTEND=noninteractive
# Ubuntu's apt hook needrestart would otherwise restart whichever services it
# finds on old libraries (the web server, sshd) while the node is installed.
export NEEDRESTART_SUSPEND=1
need=()
for tool in curl ss ufw ps; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    case "$tool" in
      ss) need+=(iproute2) ;;
      ps) need+=(procps) ;;
      *) need+=("$tool") ;;
    esac
  fi
done
if [ "${#need[@]}" -gt 0 ]; then
  apt-get update -qq
  apt-get install -y -qq --no-install-recommends "${need[@]}" >/dev/null
fi

# --- 2. install ---------------------------------------------------------------

if [ "$KIND" = deb ]; then
  BIN=/usr/bin/qubiqoind
  before="$(state_of "$BIN")"
  # The settings file is this script's (step 3): keep it over the package's.
  cp "$PACKAGE" "$STAGE/qubiqoin.deb"
  chmod 644 "$STAGE/qubiqoin.deb"
  apt-get install -y -qq --no-install-recommends \
    -o Dpkg::Options::=--force-confold "$STAGE/qubiqoin.deb" >/dev/null
  # apt skips a package whose version is the one installed even when it is
  # another build (a rehearsal build, then the release, both 0.1.0).
  same_programs() {
    cmp -s "$STAGE/pkg/usr/bin/qubiqoind" /usr/bin/qubiqoind &&
      cmp -s "$STAGE/pkg/usr/bin/qubiqoin-miner" /usr/bin/qubiqoin-miner
  }
  if ! same_programs; then
    echo "another build of the same version is installed: reinstalling from this package"
    apt-get install -y -qq --no-install-recommends --reinstall \
      -o Dpkg::Options::=--force-confold "$STAGE/qubiqoin.deb" >/dev/null
  fi
  if ! same_programs; then
    echo "the programs in /usr/bin are not the package's after installing it" >&2
    exit 1
  fi
else
  BIN=/usr/local/bin/qubiqoind
  before="$(state_of "$BIN")"
  if ! id qubiqoin >/dev/null 2>&1; then
    useradd --system --user-group --home-dir /var/lib/qubiqoin --no-create-home \
      --shell /usr/sbin/nologin qubiqoin
  fi
  # The unit of the package, with the programs' path of this kind of
  # installation. Checked before it replaces the one in place.
  sed 's#^ExecStart=/usr/bin/qubiqoind#ExecStart=/usr/local/bin/qubiqoind#' "$NEW_UNIT" >"$STAGE/qubiqoind.service"
  if ! grep -q '^ExecStart=/usr/local/bin/qubiqoind ' "$STAGE/qubiqoind.service"; then
    echo "the unit in the archive is not the expected one; nothing changed" >&2
    exit 1
  fi
  # Swap in: the new program under a new name, then one rename each.
  for p in qubiqoind qubiqoin-miner; do
    install -m 755 -o root -g root "$TOP/$p" "/usr/local/bin/$p.new"
    mv -f "/usr/local/bin/$p.new" "/usr/local/bin/$p"
  done
  install -m 644 -o root -g root "$STAGE/qubiqoind.service" /etc/systemd/system/qubiqoind.service.new
  mv -f /etc/systemd/system/qubiqoind.service.new /etc/systemd/system/qubiqoind.service
  install -d -m 755 /etc/qubiqoin
  # The automatic update, if the archive has it: the same path change.
  if [ -f "$TOP/systemd/qubiqoin-update.service" ] && [ -f "$TOP/systemd/qubiqoin-update.timer" ]; then
    sed 's#^ExecStart=/usr/bin/qubiqoind #ExecStart=/usr/local/bin/qubiqoind #' \
      "$TOP/systemd/qubiqoin-update.service" >"$STAGE/qubiqoin-update.service"
    if grep -q '^ExecStart=/usr/local/bin/qubiqoind self-update ' "$STAGE/qubiqoin-update.service"; then
      for u in qubiqoin-update.service qubiqoin-update.timer; do
        src="$STAGE/$u"
        [ -f "$src" ] || src="$TOP/systemd/$u"
        install -m 644 -o root -g root "$src" "/etc/systemd/system/$u.new"
        mv -f "/etc/systemd/system/$u.new" "/etc/systemd/system/$u"
      done
    else
      echo "the update unit in the archive is not the expected one; it was not installed"
    fi
  fi
fi

# --- 3. settings --------------------------------------------------------------

cat >/etc/qubiqoin/qubiqoind.env.new <<EOF
# Managed by QUBIQOIN deploy/server/04-node.sh. Read by systemd, not by a shell.
# This file holds no secret; the node has none that belongs here.
QUBIQOIN_NETWORK=$NETWORK
QUBIQOIN_EXTRA_ARGS=$EXTRA_ARGS
EOF
chmod 644 /etc/qubiqoin/qubiqoind.env.new
mv -f /etc/qubiqoin/qubiqoind.env.new /etc/qubiqoin/qubiqoind.env

systemctl daemon-reload
if ! out="$(systemd-analyze verify --man=no qubiqoind.service 2>&1)" || [ -n "$out" ]; then
  echo "$out" >&2
  echo "the unit did not verify; the service was not started" >&2
  exit 1
fi

# --- 4. the data directory: ownership only --------------------------------------

if [ ! -d /var/lib/qubiqoin ]; then
  install -d -m 750 -o qubiqoin -g qubiqoin /var/lib/qubiqoin
fi
if [ -n "$(find /var/lib/qubiqoin \( ! -user qubiqoin -o ! -group qubiqoin \) -print -quit)" ]; then
  echo "fixing the ownership of /var/lib/qubiqoin"
  chown -R qubiqoin:qubiqoin /var/lib/qubiqoin
fi

# --- 5. firewall: the P2P port and nothing else of the node ---------------------

for port in $ALL_API; do
  ufw --force delete allow "$port/tcp" >/dev/null 2>&1 || true
  ufw --force delete allow "$port" >/dev/null 2>&1 || true
done
for port in $ALL_P2P; do
  [ "$port" = "$P2P" ] || ufw --force delete allow "$port/tcp" >/dev/null 2>&1 || true
done
ufw allow "$P2P/tcp" comment "qubiqoin p2p ($NETWORK)" >/dev/null

# --- 6. the service ---------------------------------------------------------------

systemctl enable qubiqoind.service >/dev/null 2>&1
after="$(state_of "$BIN")"
if [ "$before" != "$after" ] || ! systemctl is-active --quiet qubiqoind.service; then
  echo "starting qubiqoind.service"
  systemctl reset-failed qubiqoind.service >/dev/null 2>&1 || true
  systemctl restart qubiqoind.service
else
  echo "nothing changed: qubiqoind.service keeps running"
fi

# The automatic update: on, unless AUTO_UPDATE=off. A package without it
# changes nothing here.
UPDATE_TIMER=none
if systemctl cat qubiqoin-update.timer >/dev/null 2>&1; then
  if [ "${AUTO_UPDATE:-on}" = off ]; then
    systemctl disable --now qubiqoin-update.timer >/dev/null 2>&1 || true
    UPDATE_TIMER=off
    echo "automatic update: off (AUTO_UPDATE=off), qubiqoin-update.timer disabled"
  elif out="$(systemd-analyze verify --man=no qubiqoin-update.service qubiqoin-update.timer 2>&1)" && [ -z "$out" ]; then
    systemctl enable --now qubiqoin-update.timer >/dev/null 2>&1 || true
    UPDATE_TIMER=on
    echo "automatic update: qubiqoin-update.timer enabled"
  else
    echo "$out" >&2
    UPDATE_TIMER=bad
    echo "automatic update: the update units did not verify; the timer was not enabled" >&2
  fi
else
  echo "automatic update: this package has no qubiqoin-update.timer"
fi

# --- 7. self-checks -----------------------------------------------------------------

failed=0
check() { # description, then the test as a command
  local what="$1"
  shift
  if "$@" >/dev/null 2>&1; then echo "ok    $what"; else echo "FAIL  $what"; failed=1; fi
}

info=""
for _ in $(seq 1 60); do
  info="$(curl -s -m 3 "http://127.0.0.1:$API/v1/info" || true)"
  case "$info" in *'"network"'*) break ;; esac
  sleep 0.5
done
self="$(curl -s -m 3 "http://127.0.0.1:$API/v1/node/self" || true)"
pid="$(systemctl show -p MainPID --value qubiqoind.service)"

echo "--- qubiqoind"
systemctl is-active qubiqoind.service || true
echo "$("$BIN" --version), process $pid, user $(ps -o user= -p "$pid" 2>/dev/null || echo '?')"
echo "$info" | grep -o '"network":"[a-z]*"\|"height":[0-9]*\|"peers":[0-9]*\|"synced":[a-z]*\|"genesis":"[0-9a-f]\{16\}' | tr '\n' ' '
echo
echo "--- checks"
check "the service is active" systemctl is-active --quiet qubiqoind.service
check "the service is enabled" systemctl is-enabled --quiet qubiqoind.service
check "it runs as the user qubiqoin" test "$(ps -o user= -p "$pid" 2>/dev/null)" = qubiqoin
check "the API answers on 127.0.0.1:$API for network $NETWORK" \
  grep -q "\"network\":\"$NETWORK\"" <<<"$info"
# /v1/info names the mode since --public-api exists; /v1/node/self, which an
# older node has instead, is turned off by --public-api.
check "the node is in archive mode" grep -q '"mode":"archive"' <<<"$info$self"
if [ "$PUBLIC_API" = on ]; then
  check "the node serves the public API only (--public-api)" grep -q '"public_api":true' <<<"$info"
  check "/v1/node/self is turned off" bash -c '! grep -q "\"mode\"" <<<"$1"' _ "$self"
else
  check "the node is not in public API mode" bash -c '! grep -q "\"public_api\":true" <<<"$1"' _ "$info"
fi
check "the P2P port $P2P is listening on every address" \
  bash -c "ss -tlnH 'sport = :$P2P' | grep -Eq '(0\.0\.0\.0|\*):$P2P '"
check "the API port $API listens on 127.0.0.1 only" \
  bash -c "[ \"\$(ss -tlnH 'sport = :$API' | awk '{print \$4}' | sort -u)\" = 127.0.0.1:$API ]"
addrs="$(ip -4 -o addr show scope global 2>/dev/null | awk '{print $4}' | cut -d/ -f1)"
if [ -z "$addrs" ]; then
  echo "FAIL  this host has no global IPv4 address to test the API port on"
  failed=1
fi
for a in $addrs; do
  check "the API port is NOT reachable on $a" \
    bash -c "! curl -s -m 3 -o /dev/null http://$a:$API/v1/info"
  check "the P2P port is reachable on $a" bash -c "exec 3<>/dev/tcp/$a/$P2P"
done
check "ufw is active" bash -c "ufw status | grep -q '^Status: active'"
check "ufw allows $P2P/tcp" bash -c "ufw status | grep -Eq '^$P2P/tcp +ALLOW'"
check "ufw has no rule for the API ports" bash -c "! ufw status | grep -Eq '^(40334|41334|42334)(/tcp)? '"
check "the data directory belongs to qubiqoin" \
  bash -c "[ -z \"\$(find /var/lib/qubiqoin \( ! -user qubiqoin -o ! -group qubiqoin \) -print -quit)\" ]"
check "the chain database is in /var/lib/qubiqoin/$NETWORK" test -s "/var/lib/qubiqoin/$NETWORK/chain.redb"
case "$UPDATE_TIMER" in
  on | bad)
    check "the automatic update timer is enabled" systemctl is-enabled --quiet qubiqoin-update.timer
    check "the automatic update timer is active" systemctl is-active --quiet qubiqoin-update.timer
    ;;
esac

echo "--- listening"
ss -tlnH | awk '{print $4}' | sort -u
echo "--- ufw (the node's rules)"
ufw status | grep -E '^Status:|qubiqoin|^(40334|41334|42334)(/tcp)? ' || true
if [ "$failed" -ne 0 ]; then
  echo "one or more checks failed" >&2
  journalctl -u qubiqoind.service --no-pager -n 15 >&2 || true
  exit 1
fi
exit 0
}

main "$@" </dev/null
