# QBQ Mainnet locked quotes and request archive

The relay listens on 127.0.0.1. With no observer configured it accepts cancellations only. Keep V1 in that mode on every replica. Read the [V2 checks and limitations](../../docs/security/market-locked-quotes.md) before enabling observations.

## Observing existing locks

Use a synchronized local QBQ node on loopback port 40334. Set `QBQ_MARKET_OBSERVER=esplora` in a systemd service override for two public Bitcoin data sources. Leave `IPAddressDeny=any` and the localhost allowance in place. Add only reviewed addresses of blockstream.info and mempool.space to `IPAddressAllow`. Keep a local resolver. Recheck the allowlist when upstream addresses change. A missing destination, unavailable observer or conflicting response suppresses listings. No Bitcoin Core wallet or node credential is needed in this mode.

After reloading systemd and restarting the relay, check `GET /v1/market/locked` locally and through the proxy. Expect version 2, both readiness flags true and settlement false. Check the legacy index separately. Keep the entire state directory including `locked-v2` across upgrades, backups and rollbacks. Stop the writer before copying it. Do not delete old journal entries to make a deposit reusable. A rollback to a V1 binary cannot serve V2 records.

## Optional conversion rates

An optional collector gets public spot observations on its own 30-second schedule.
It cannot read wallet data and never receives user requests. The desktop wallet receives
the estimate in the existing public feed. No wallet balance, address or identifier goes
to a price source. This estimate never sets a settlement price, proves liquidity or
changes the amounts in a signed request.

## Install on Linux with systemd

Run these commands from the repository root on a build host with Rust and Python 3.10+
and use the resulting executable on a compatible host. The Python component only uses the
standard library and the system CA store. Keep the existing request database and reverse
proxy. Back up the complete signed journal, service units and overrides before upgrading.
Run a single writer per journal. Replace every old relay instance before allowing traffic.
If the upgrade cannot load the journal, keep writes disabled and restore a consistent
copy with a cancellation-only binary. Never reinstate publication support as a fallback.

```sh
cargo test --release --locked -p qubiqoin-market
cargo build --release --locked -p qubiqoin-market
python3 -B deploy/market/test_market_fx.py
sudo install -Dm755 target/release/qubiqoin-market /usr/local/bin/qubiqoin-market.new
sudo mv /usr/local/bin/qubiqoin-market.new /usr/local/bin/qubiqoin-market
sudo install -Dm755 deploy/market/qubiqoin-market-fx.py /usr/local/libexec/qubiqoin-market-fx.py
sudo install -Dm755 deploy/market/qubiqoin-market-daily.py /usr/local/libexec/qubiqoin-market-daily.py
sudo install -m644 deploy/market/qubiqoin-market*.service deploy/market/qubiqoin-market-fx.timer /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now qubiqoin-market-fx.timer
sudo systemctl start qubiqoin-market-fx.service
sudo systemctl enable qubiqoin-market.service
sudo systemctl restart qubiqoin-market.service
curl --fail --silent http://127.0.0.1:40923/v1/market | python3 -c 'import json,sys; m=json.load(sys.stdin); assert m["mode"]=="cancel_only" and m["settlement"] is False and m["price"] is None and all(m[k]==[] for k in ("requests","orders","trades","history")); print(m["mode"])'
```

Only the collector needs DNS and outbound HTTPS to www.bitstamp.net, api.kraken.com
and api.gemini.com. It follows no redirects. Check its logs with
`journalctl -u qubiqoin-market-fx.service`. The public observations in
`/run/qubiqoin-market-fx/quote.json` are replaced atomically. Do not serve this file
or expose a separate port. The supplied relay unit sets up
a read-only mount of the collector's runtime directory at `/run/qcoin-public-fx`
and `QBQ_MARKET_FX=/run/qcoin-public-fx/quote.json` on the relay. The collector
starts first to provision the mount on boot. This keeps the parent of its
private runtime directory inaccessible to the relay. Check the `fx` field of
`/v1/market` after at least two refreshes.

## Archive contract

The version 1 Mainnet QBQ/BTC feed keeps the existing routes. Serve them through the
[dedicated proxy](../caddy/api.Caddyfile.snippet) and keep node RPC separate.
The front end can see source IPs. Avoid recording signed request bodies.

| Route | Behavior |
| --- | --- |
| `GET /v1/market` | Returns `mode: cancel_only`, `settlement: false`, `price: null` and empty `requests`, `orders`, `trades` and `history` arrays. |
| `GET /v1/market/{id}` | Returns the retained signed publication with any original match and cancellation. A missing or aged-out ID returns HTTP 404. |
| `POST /v1/market` | Accepts a valid signed cancellation from the maker or recorded taker. Publications, matches and check-ins receive HTTP 409, including exact replays of earlier publications and matches. |

The archive separates unexpired open and matched rows in `legacy_requests` from
cancelled and expired rows in `activity`. Every row has `maker_online_until: null`.
The old daily QBQ sampler is disabled. Its `daily-samples-v1` file is neither read
nor overwritten. Do not convert archive terms into quotes, depth or tradable offers.

The 80 KiB body limit, rate budgets and verifier concurrency controls remain in effect.
Malformed messages or invalid cancellation signatures receive HTTP 400. Conflicts
include a changed amount, wrong participant or expired record. For a fresh cancellation,
the relay checks the signed creation time within 90 seconds of its own clock and
requires the original expiry to remain in the future. Keep the host clock synchronized.

## Journal recovery and retention

The original v1 journal needs no migration. On startup the relay revalidates each
record, its filename, signatures, participant roles, timestamps and transitions.
The original signed term can last at most 30 days. The relay stops returning a record
24 hours after its original expiry. This cutoff does not erase journal files or backups.
Protect and retain them according to your data policy.

The server writes a cancellation atomically under the book lock. If an acknowledgment
is lost, an identical signed cancellation can return its original receipt while the
record is retained, even after the original clock tolerance ends. A different cancellation
cannot replace it. Never discard a recorded cancellation during recovery.

## Optional exchange estimates

GET /v1/market can include an optional `fx` object with `version` 1, `pair` BTC/USD,
integer `cents` per BTC, `at` in UTC seconds and two or three distinct `sources`.
The relay uses the median of three values when all are within 2% of each other.
If one clear outlier lies beyond 2% of the median, it can use the rounded mean of the
remaining pair. A pair also has to agree within 2% of the lower price. An ambiguous
spread, a single source or inconsistent timestamps leave the field absent. Every
contributing observation must be less than 120 seconds old. The oldest timestamp
determines expiry and is never renewed by repeating a cached value.

Check that `settlement` stays false and the archive remains readable even when `fx` is missing.
To disable conversion, stop and disable the timer and remove the collector dependency, its read-only mount
and `QBQ_MARKET_FX` from the relay unit. Reload systemd and restart the relay. Existing requests need no migration.

Separately, `btc_usd_days` holds up to 29 completed BTC/USD daily closes
as `{day, cents}`. The collector uses the rounded mean of Bitstamp and Kraken
closes when they agree within 2%. The relay reads the sibling `daily.json`
beside the live quote. A missing, oversized or malformed file leaves that
series unavailable. Only completed dates inside the window appear. This
reference series cannot supply missing QBQ history or live FX estimates.
