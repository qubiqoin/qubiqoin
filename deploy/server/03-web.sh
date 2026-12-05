#!/usr/bin/env bash
# QUBIQOIN seed host: static web origin. Idempotent. Contains no secrets.
#
# Installs Caddy from the distribution, installs the reviewed Caddyfile,
# unpacks a site archive and admits port 443 from Cloudflare only. Creates
# the update mirror's directory /var/www/qubiqoin-updates (root, 755) if it
# is missing; its contents are never touched here (runbook F.8 fills it).
#
# Precondition (made once, see deploy/caddy/Caddyfile): /etc/caddy/origin/
# holds origin.key (generated on this host), origin.pem (the Cloudflare
# Origin CA certificate issued for it) and origin-pull-ca.pem.
#
# Usage (as root):
#   bash 03-web.sh /root/qubiqoin-sites.tar.gz /root/Caddyfile
#
# The archive must contain exactly the directories com/ and org/ produced by
# website/build.py.
set -euo pipefail

ARCHIVE="${1:?path to the site archive}"
CADDYFILE="${2:?path to the Caddyfile}"

if [ "$(id -u)" -ne 0 ]; then
  echo "must run as root" >&2
  exit 1
fi

for f in origin.key origin.pem origin-pull-ca.pem; do
  if [ ! -s "/etc/caddy/origin/$f" ]; then
    echo "/etc/caddy/origin/$f is missing; see deploy/caddy/Caddyfile" >&2
    exit 1
  fi
done

export DEBIAN_FRONTEND=noninteractive
if ! command -v caddy >/dev/null 2>&1; then
  apt-get update -qq
  apt-get install -y -qq --no-install-recommends caddy >/dev/null
fi

# Unpack into a fresh directory, check it, then swap it in, so a broken or
# hostile archive never replaces a working site.
mkdir -p /var/www
STAGE="$(mktemp -d /var/www/.qubiqoin-stage.XXXXXX)"
trap 'rm -rf "$STAGE"' EXIT

# Refuse archives with absolute paths or parent-directory entries.
if tar -tzf "$ARCHIVE" | grep -E '(^/|(^|/)\.\.(/|$))' >/dev/null; then
  echo "archive contains unsafe paths; refusing" >&2
  exit 1
fi
# Refuse every member that is not a regular file or a directory (audit
# finding QBQ-S-20). A symbolic link in the site would make the file server
# publish whatever it points at, the key of Caddy's certificate authority
# for one; a link can also lead a later member out of the staging directory
# while it is unpacked. The first character of a verbose listing is the
# member's type: "-" a file, "d" a directory, anything else is refused
# before a single member is unpacked.
if tar -tvzf "$ARCHIVE" | grep -v -E '^[-d]' >/dev/null; then
  echo "archive contains a link, device or other special member; refusing:" >&2
  tar -tvzf "$ARCHIVE" | grep -v -E '^[-d]' | head -5 >&2
  exit 1
fi
tar -xzf "$ARCHIVE" -C "$STAGE" --no-same-owner --no-same-permissions
# And once more on what was actually unpacked.
if [ -n "$(find "$STAGE" ! -type f ! -type d -print -quit)" ]; then
  echo "the unpacked archive contains something that is not a file or a directory; refusing" >&2
  exit 1
fi
for site in com org; do
  if [ ! -s "$STAGE/$site/index.html" ]; then
    echo "archive is missing $site/index.html; refusing" >&2
    exit 1
  fi
done
chown -R root:root "$STAGE"
find "$STAGE" -type d -exec chmod 755 {} +
find "$STAGE" -type f -exec chmod 644 {} +

# The update mirror (updates.qubiqoin.org in the Caddyfile). Not under
# /var/www/qubiqoin, which the swap below replaces as a whole.
if [ ! -d /var/www/qubiqoin-updates ]; then
  install -d -m 755 -o root -g root /var/www/qubiqoin-updates
fi

install -m 644 -o root -g root "$CADDYFILE" /etc/caddy/Caddyfile.new
if ! caddy validate --config /etc/caddy/Caddyfile.new --adapter caddyfile >/dev/null 2>&1; then
  caddy validate --config /etc/caddy/Caddyfile.new --adapter caddyfile || true
  rm -f /etc/caddy/Caddyfile.new
  echo "Caddyfile did not validate; nothing changed" >&2
  exit 1
fi

# The swap. From here on the staging directory is the new site and must not
# be removed by the exit trap; if the new site cannot be put in place, the
# old one is put back. Between the two renames the site does not exist for
# an instant (a request in that instant gets a 404); a symbolic-link flip
# would close that, at the cost of a layout change on the server.
trap - EXIT
rm -rf /var/www/qubiqoin.old
if [ -d /var/www/qubiqoin ]; then
  mv /var/www/qubiqoin /var/www/qubiqoin.old
fi
if ! mv "$STAGE" /var/www/qubiqoin; then
  echo "could not put the new site in place; restoring the previous one" >&2
  if [ -d /var/www/qubiqoin.old ]; then
    mv /var/www/qubiqoin.old /var/www/qubiqoin
  fi
  rm -rf "$STAGE"
  rm -f /etc/caddy/Caddyfile.new
  exit 1
fi
chmod 755 /var/www/qubiqoin
mv /etc/caddy/Caddyfile.new /etc/caddy/Caddyfile

systemctl enable caddy >/dev/null 2>&1
# The Caddyfile turns the admin endpoint off, so a reload (which goes
# through it) cannot work: the server is restarted.
systemctl restart caddy

# Port 443 is admitted from Cloudflare's published address ranges only, and
# port 80 not at all (audit finding QBQ-S-4). The ranges are fetched fresh;
# if they cannot be fetched, the existing rules are left as they are.
CF4="$(curl -fsS --max-time 20 https://www.cloudflare.com/ips-v4 || true)"
CF6="$(curl -fsS --max-time 20 https://www.cloudflare.com/ips-v6 || true)"
if [ -n "$CF4" ] && [ -n "$CF6" ]; then
  while ufw status numbered | grep -qE '\] +(80|443)/tcp'; do
    n="$(ufw status numbered | grep -E '\] +(80|443)/tcp' | head -1 | sed -E 's/^\[ *([0-9]+)\].*/\1/')"
    ufw --force delete "$n" >/dev/null
  done
  for r in $CF4 $CF6; do
    ufw allow proto tcp from "$r" to any port 443 comment 'web: cloudflare' >/dev/null
  done
else
  echo "could not fetch Cloudflare's address ranges; firewall rules for the web left unchanged" >&2
fi

sleep 3
echo "--- caddy"
systemctl is-active caddy || true
caddy version | head -1
echo "--- checks"
failed=0
# Through Cloudflare, as a visitor sees it.
for h in qubiqoin.com qubiqoin.org; do
  code=$(curl -s -o /dev/null -w '%{http_code}' --max-time 20 "https://$h/" || true)
  echo "https $h through Cloudflare -> ${code:-none} (expect 200)"
  [ "$code" = 200 ] || failed=1
done
code=$(curl -s -o /dev/null -w '%{http_code}' --max-time 20 "https://qubiqoin.com/this-page-does-not-exist" || true)
echo "missing page -> ${code:-none} (expect 404)"
[ "$code" = 404 ] || failed=1
# The update mirror and the API, if this Caddyfile serves them: answered by
# this origin, not a Cloudflare 52x error. The mirror has no manifest before
# the first release (404); the API has no node before the seed runs (503).
if grep -q '^https://updates\.qubiqoin\.org' /etc/caddy/Caddyfile; then
  code=$(curl -s -o /dev/null -w '%{http_code}' --max-time 20 "https://updates.qubiqoin.org/mainnet/latest.manifest" || true)
  echo "update mirror manifest -> ${code:-none} (expect 200, or 404 before the first release)"
  case "$code" in 200 | 404) ;; *) failed=1 ;; esac
fi
if grep -q '^https://api\.qubiqoin\.com' /etc/caddy/Caddyfile; then
  code=$(curl -s -o /dev/null -w '%{http_code}' --max-time 20 "https://api.qubiqoin.com/v1/info" || true)
  echo "api /v1/info -> ${code:-none} (expect 200, or 503 while no node runs)"
  case "$code" in 200 | 503) ;; *) failed=1 ;; esac
fi
# Directly, without Cloudflare's client certificate: refused.
code=$(curl -sk -o /dev/null -w '%{http_code}' --max-time 10 --resolve "qubiqoin.com:443:127.0.0.1" "https://qubiqoin.com/" || true)
echo "https without Cloudflare's client certificate -> ${code:-none} (expect 000: refused)"
[ "$code" = 000 ] || failed=1
if ss -tlnH | awk '{print $4}' | grep -qE ':80$'; then
  echo "something listens on port 80" >&2
  failed=1
fi
echo "--- listening"
ss -tlnH | awk '{print $4}' | sort -u
echo "--- ufw"
ufw status | sed -n '1,12p'
if [ "$failed" -ne 0 ]; then
  echo "one or more local checks failed" >&2
  exit 1
fi
exit 0
