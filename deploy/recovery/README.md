# Legacy deposit recovery

The loopback service returns only public QBQ output references and network unlock times. The original Windows wallet checks them against its local receive keys and Full DNA. No order book or trading process is required. There is no write route.

Build with `cargo build -p qubiqoin-recovery --release --locked`. Before retiring an existing relay, stop new listings and save its final public `GET /v1/market/locked/recovery` response as a root-owned, read-only file at `/etc/qubiqoin-recovery/hints.json`. Verify the output count, individual references and unlock times. Keep the prior journal offline for recovery. Never export wallet data. Install the binary under `/usr/local/bin` with the supplied systemd unit. A fresh network with no previous deposits can use `{"network":"mainnet","version":2,"time":0,"outputs":[]}`.

The proxy serves only GET and HEAD for `/v1/recovery` and its compatibility alias. The server drops each hint 24 hours after its lock opens. This discovery window does not change any on-chain spending rule or invalidate a saved descriptor.
