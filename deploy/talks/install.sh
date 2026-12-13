#!/usr/bin/env bash
# Run on the Ubuntu 24.04 x86_64 web origin. No package registry or build step.
set -euo pipefail
node="${1:?path to verified Node v24.24.0 linux-x64 binary}"
license="$(dirname "$node")/LICENSE"
src="$(cd "$(dirname "$0")" && pwd)"
dst=/opt/qubiqoin-talks
user=qubiqoin-talks
if [[ "$(id -u)" != 0 || "$(uname -m)" != x86_64 ]]; then
  echo 'Run as root on Linux x86_64.' >&2
  exit 1
fi
check_sha() {
  if [[ "$(sha256sum < "$1" | cut -d' ' -f1)" != "$2" ]]; then
    echo "Unexpected SHA-256 for $1" >&2
    exit 1
  fi
}
check_sha "$node" 33a44002e9325102d5c6b62ded489d780fa5de598991538bc3c83187718ce48f
check_sha "$license" 0d3371e921ea91519c5fb046f169eb2fb3ac3a9cee53d06a7e87604425dc491b
if ! id "$user" >/dev/null 2>&1; then
  useradd --system --user-group --home-dir /var/lib/qubiqoin-talks --no-create-home --shell /usr/sbin/nologin "$user"
fi
install -d -m 0755 "$dst"
install -m 0755 "$node" "$dst/node.new"
install -m 0644 "$license" "$dst/LICENSE"
for file in api.mjs main.mjs store.mjs admin.mjs; do
  install -m 0644 "$src/$file" "$dst/$file.new"
done
for file in node api.mjs main.mjs store.mjs admin.mjs; do
  mv -f "$dst/$file.new" "$dst/$file"
done
install -m 0644 "$src/qubiqoin-talks.service" /etc/systemd/system/qubiqoin-talks.service
systemctl daemon-reload
systemctl enable qubiqoin-talks.service
systemctl restart qubiqoin-talks.service
curl --retry 5 --retry-connrefused --retry-delay 1 --max-time 4 -fsS \
  -H 'Host: qubiqoin.com' -H 'X-Real-IP: 127.0.0.1' http://127.0.0.1:40921/api/talks/messages >/dev/null
systemctl is-active qubiqoin-talks.service
