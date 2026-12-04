#!/usr/bin/env bash
# QUBIQOIN seed host: static web origin. Idempotent. Contains no secrets.
#
# Installs Caddy from the distribution, installs the reviewed Caddyfile,
# unpacks a site archive and opens ports 80 and 443.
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
tar -xzf "$ARCHIVE" -C "$STAGE" --no-same-owner --no-same-permissions
for site in com org; do
  if [ ! -s "$STAGE/$site/index.html" ]; then
    echo "archive is missing $site/index.html; refusing" >&2
    exit 1
  fi
done
chown -R root:root "$STAGE"
find "$STAGE" -type d -exec chmod 755 {} +
find "$STAGE" -type f -exec chmod 644 {} +

install -m 644 -o root -g root "$CADDYFILE" /etc/caddy/Caddyfile.new
if ! caddy validate --config /etc/caddy/Caddyfile.new --adapter caddyfile >/dev/null 2>&1; then
  caddy validate --config /etc/caddy/Caddyfile.new --adapter caddyfile || true
  rm -f /etc/caddy/Caddyfile.new
  echo "Caddyfile did not validate; nothing changed" >&2
  exit 1
fi

rm -rf /var/www/qubiqoin.old
if [ -d /var/www/qubiqoin ]; then
  mv /var/www/qubiqoin /var/www/qubiqoin.old
fi
mv "$STAGE" /var/www/qubiqoin
chmod 755 /var/www/qubiqoin
trap - EXIT
mv /etc/caddy/Caddyfile.new /etc/caddy/Caddyfile

systemctl enable caddy >/dev/null 2>&1
systemctl restart caddy

ufw allow 80/tcp comment 'web' >/dev/null
ufw allow 443/tcp comment 'web' >/dev/null

sleep 3
echo "--- caddy"
systemctl is-active caddy || true
caddy version | head -1
echo "--- local checks (Host header set, served from this machine)"
failed=0
for h in qubiqoin.com qubiqoin.org; do
  # Plain HTTP is never served (QBQ-S-1): it is redirected to HTTPS ...
  code=$(curl -s -o /dev/null -w '%{http_code}' -H "Host: $h" http://127.0.0.1/ || true)
  echo "http  $h -> ${code:-none} (expect 301)"
  [ "$code" = 301 ] || failed=1
  # ... except when Cloudflare states that the visitor's connection was HTTPS
  # (its "Flexible" mode reaches the origin over plain HTTP).
  code=$(curl -s -o /dev/null -w '%{http_code}' -H "Host: $h" -H 'Cf-Visitor: {"scheme":"https"}' http://127.0.0.1/ || true)
  echo "http  $h as an HTTPS visitor behind Cloudflare -> ${code:-none} (expect 200)"
  [ "$code" = 200 ] || failed=1
  code=$(curl -sk -o /dev/null -w '%{http_code}' --resolve "$h:443:127.0.0.1" "https://$h/" || true)
  echo "https $h -> ${code:-none} (expect 200)"
  [ "$code" = 200 ] || failed=1
done
code=$(curl -sk -o /dev/null -w '%{http_code}' --resolve "qubiqoin.com:443:127.0.0.1" "https://qubiqoin.com/this-page-does-not-exist" || true)
echo "missing page -> ${code:-none} (expect 404)"
[ "$code" = 404 ] || failed=1
echo "--- listening"
ss -tlnH | awk '{print $4}' | sort -u
echo "--- ufw"
ufw status | sed -n '1,12p'
if [ "$failed" -ne 0 ]; then
  echo "one or more local checks failed" >&2
  exit 1
fi
exit 0
