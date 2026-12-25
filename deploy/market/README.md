# QCoin market relay and public BTC/USD estimates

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
