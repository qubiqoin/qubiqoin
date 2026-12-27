# QBQ market relay and public BTC/USD estimates

The request relay listens on 127.0.0.1 and keeps its original loopback-only network policy.
An optional collector gets public spot observations on its own 30-second schedule.
It cannot read wallet data and never receives user requests. The desktop wallet receives
the estimate in the existing public feed. No wallet balance, address or identifier goes
to a price source. This estimate never sets a settlement price, proves liquidity or
changes the amounts in a signed request.

## Install on Linux with systemd

Run these commands from the repository root on a build host with Rust and Python 3.10+
and use the resulting executable on a compatible host. The Python component only uses the
standard library and the system CA store. Keep the existing request database and reverse
proxy. Back up the existing executable, service units and overrides before upgrading.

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
curl --fail --silent http://127.0.0.1:40923/v1/market | python3 -c 'import json,sys; print(json.load(sys.stdin).get("fx"))'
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

## Feed contract and fallback

### Optional maker availability

The relay checks availability again under the same lock used to accept a new match. If a previously observed maker signal has expired, it refuses the match. It still accepts a valid participant cancellation or an exact retry of a recorded event. It never reopens the order on a retry. Availability remains ephemeral and resets to unknown on a service restart. Both parties can manage matches through the active request list during the original term.

Deploy the updated relay before enabling presence in wallets. No journal
migration, extra ports, Caddy rules or background service are required.
The existing `POST /v1/market` endpoint accepts a separate signed heartbeat
under the same 80 KiB body limit, verifier concurrency and request quotas.
It uses the dedicated market identity and a separate signature domain.
Only an active maker can update their own requests. A browser reading the
feed, a publication, a match or a duplicate delivery cannot renew presence.

In `requests` and `activity`, `maker_online_until` is a Unix timestamp in
seconds. Null or absent means unknown, including after a relay restart.
For a fresh feed, show an active maker as online only if the deadline is
later than both the feed timestamp and the current clock and no more than
90 seconds beyond the feed timestamp. An elapsed deadline means offline.
Ignore invalid values and stale feeds. The deadline comes from the signed
time, so a replay never adds time. An expired observed signal blocks a new match. The relay can still
accept a cancellation. Availability does not affect request terms, funding,
settlement or the journal. Windows 1.3.8 renews signals automatically for
verified maker requests while the active wallet is unlocked.

The relay keeps presence in memory. The public feed contains no IP addresses,
and the signed heartbeat is never attached to a public proof. As with any
request the network front end sees the sender's IP. Avoid logging request
bodies. The public status can reveal when a market ID is active.

### Optional exchange estimates

GET /v1/market can include an optional `fx` object with `version` 1, `pair` BTC/USD,
integer `cents` per BTC, `at` in UTC seconds and two or three distinct `sources`.
The relay uses the median of three values when all are within 2% of each other.
If one clear outlier lies beyond 2% of the median, it can use the rounded mean of the
remaining pair. A pair also has to agree within 2% of the lower price. An ambiguous
spread, a single source or inconsistent timestamps leave the field absent. Every
contributing observation must be less than 120 seconds old. The oldest timestamp
determines expiry and is never renewed by repeating a cached value.

Check that `settlement` stays false and requests remain readable even when `fx` is missing.
To disable conversion, stop and disable the timer and remove the collector dependency, its read-only mount
and `QBQ_MARKET_FX` from the relay unit. Reload systemd and restart the relay. Existing requests need no migration.

## Reading 30 days of market activity

`GET /v1/market` returns `history` in ascending date order. The window covers today
and the previous 29 UTC dates. Today's snapshot is live. For each earlier date,
the relay shows the last observation it recorded on that date. The first samples
start with this upgrade. A gap means the relay missed a date. A missing side
means it observed no open request on that side. Neither means a price of zero.

| Field | Interpretation |
| --- | --- |
| `day` | UTC midnight, in Unix seconds |
| `at` | Time the relay observed the book, in Unix seconds |
| `ask` | Cheapest open sell request, or `null` |
| `bid` | Highest open buy request, or `null` |
| `fx_cents`, `fx_at` | Optional contemporaneous BTC/USD cents and oldest source timestamp, or two nulls |

Each side contains the original `btc_sats` and `qbq_qubits` amounts. The relay
compares exact ratios and excludes matched, cancelled and expired requests.
To display satoshis per QBQ, calculate `btc_sats × 100000000 / qbq_qubits`.
To display an indicative dollar amount per QBQ, calculate
`btc_sats × fx_cents / (100 × qbq_qubits)` using that same sample.
Unfunded requests may be misleading. They cannot set the verified price,
prove a sale or authorize payments.

Separately, `btc_usd_days` holds up to 29 completed BTC/USD daily closes
as `{day, cents}`. The collector uses the rounded mean of Bitstamp and Kraken
closes when they agree within 2%. The relay reads the sibling `daily.json`
beside the live quote. A missing, oversized or malformed file leaves that
series unavailable. Only completed dates inside the window appear. This
reference series cannot supply missing QBQ history or live FX estimates.

The relay samples the open book at startup and every five minutes, even with
no visitors. It atomically replaces `daily-samples-v1` under `QBQ_MARKET_DATA`.
This separate, bounded cache contains no participant or request identifiers.
Retain it with the signed journals when backing up the service. If the cache
is unreadable, the relay still loads valid journals and starts a new series.

## Upgrading the request lifetime

Deploy the 1.3.3 relay before accepting 30-day publications. Existing requests
keep their signed expiry. The maximum interval is 2,592,000 seconds, independent
of local time zones. The relay keeps proof records, including cancellations,
until 24 hours after the original expiry. Back up the complete journal before
upgrading. A 1.3.2 binary rejects signed publications lasting over 24 hours
when loading the journal. Once a longer request is accepted, use a compatible
relay to recover. Never discard or rewind cancellation records to make an older
binary load. The settlement flag stays false.

Each maker can have up to 64 retained publications, including expired,
matched and cancelled requests within the retention period. This limits
the space one signing identity can occupy in the 1,024-record journal.
Cancelling closes a request immediately. The journal slot becomes available
24 hours after its original expiry. The relay continues to accept valid
cancellations and keeps earlier records intact even when a maker has reached
the cap. The separate limits of eight active requests per participant and
32 publications per maker in a rolling 24 hours still apply. These limits
apply to signing identities. One person can control several identities.
