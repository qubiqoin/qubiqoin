#!/usr/bin/env bash
# Countries for the network map of a public node (seed host): installs the
# DB-IP "IP to Country Lite" table (CC BY 4.0, attribution shown with the
# map), points qubiqoind at it and refreshes it monthly. The node reads the
# file once at start and never sends an address anywhere.
#
#   bash 05-geo.sh            install or refresh now, then restart qubiqoind if the table changed
#   bash 05-geo.sh --refresh  what the monthly timer runs
set -euo pipefail

DIR=/var/lib/qubiqoin/geo
DB="$DIR/dbip-country-lite.csv"
ENV=/etc/qubiqoin/qubiqoind.env
ATTRIBUTION='IP Geolocation by DB-IP (https://db-ip.com)'

install -d -m 755 -o qubiqoin -g qubiqoin "$DIR"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

got=""
for month in "$(date -u +%Y-%m)" "$(date -u -d "$(date -u +%Y-%m-01) -1 month" +%Y-%m)"; do
    if curl -fsS --max-time 120 -o "$tmp/db.csv.gz" "https://download.db-ip.com/free/dbip-country-lite-$month.csv.gz"; then
        got="$month"
        break
    fi
done
[ -n "$got" ] || { echo "FAIL  no DB-IP country table for this or last month"; exit 1; }
gunzip -c "$tmp/db.csv.gz" > "$tmp/db.csv"
lines=$(wc -l < "$tmp/db.csv")
# Sanity: hundreds of thousands of ranges, the expected layout on the first line.
[ "$lines" -gt 100000 ] || { echo "FAIL  the table has only $lines lines"; exit 1; }
head -1 "$tmp/db.csv" | grep -Eq '^"?[0-9a-f.:]+"?,"?[0-9a-f.:]+"?,"?[A-Z]{2}"?' || { echo "FAIL  unexpected layout: $(head -1 "$tmp/db.csv")"; exit 1; }

changed=1
if [ -f "$DB" ] && cmp -s "$tmp/db.csv" "$DB"; then changed=0; fi
if [ "$changed" = 1 ]; then
    install -m 644 -o qubiqoin -g qubiqoin "$tmp/db.csv" "$DB.new"
    mv -f "$DB.new" "$DB"
fi
echo "ok    DB-IP country table $got: $lines ranges in $DB"

grep -q '^QUBIQOIN_GEO_DB=' "$ENV" || { echo "QUBIQOIN_GEO_DB=$DB" >> "$ENV"; changed=1; }
grep -q '^QUBIQOIN_GEO_ATTRIBUTION=' "$ENV" || { echo "QUBIQOIN_GEO_ATTRIBUTION=\"$ATTRIBUTION\"" >> "$ENV"; changed=1; }

if [ "${1:-}" != "--refresh" ]; then
    cat > /etc/systemd/system/qubiqoin-geo.service <<UNIT
[Unit]
Description=Refresh the country table of the QUBIQOIN network map

[Service]
Type=oneshot
ExecStart=/bin/bash /usr/local/sbin/qubiqoin-geo.sh --refresh
UNIT
    cat > /etc/systemd/system/qubiqoin-geo.timer <<UNIT
[Unit]
Description=Monthly refresh of the QUBIQOIN network map's country table

[Timer]
OnCalendar=*-*-05 04:00:00
RandomizedDelaySec=6h
Persistent=true

[Install]
WantedBy=timers.target
UNIT
    install -m 755 "$0" /usr/local/sbin/qubiqoin-geo.sh
    systemctl daemon-reload
    systemctl enable --now qubiqoin-geo.timer >/dev/null
    echo "ok    qubiqoin-geo.timer enabled (monthly)"
fi

if [ "$changed" = 1 ]; then
    systemctl restart qubiqoind
    for _ in $(seq 1 60); do
        curl -fs http://127.0.0.1:40334/v1/info >/dev/null 2>&1 && break
        sleep 1
    done
    echo "ok    qubiqoind restarted with the country table"
fi
geo=$(curl -fs http://127.0.0.1:40334/v1/netmap | grep -o '"geography":"[a-z]*"' || true)
echo "ok    netmap $geo"
