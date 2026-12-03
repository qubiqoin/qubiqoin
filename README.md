# QUBIQOIN

**Open money. Built to endure.**

QUBIQOIN (QBQ) is a mineable, transparent, post-quantum cryptocurrency with its
own network, the QUBIQOIN Network. Every spend must carry **two** independent
NIST-standardized post-quantum signatures, ML-DSA-87 **and**
SLH-DSA-SHAKE-256s, enforced by consensus, with no weaker fallback path.

> **Status: pre-implementation.** There is no QUBIQOIN node, wallet or network
> yet, and nothing here has been independently audited. This repository
> currently holds the project scaffolding and the pinned upstream baseline.
> See [docs/progress.md](docs/progress.md) for exactly what exists.

## Design goals

- **Post-quantum by rule, not by option.** PQ-DUAL-v1 = ML-DSA-87 AND
  SLH-DSA-SHAKE-256s on every spend. One lattice-based and one hash-based
  signature, so a break of one family alone does not unlock funds.
- **Transparent UTXO chain.** Amounts and transaction relationships are public
  and independently verifiable.
- **Fair, mineable supply.** 21,000,000 QBQ nominal cap, 5 QBQ per block,
  halving every 2,100,000 blocks, 60-second target. No premine, no founder
  allocation, no developer tax.
- **CPU and GPU mining without mandatory pools.** KryptoHash proof of work with
  proportional share-based rewards.
- **No privileged key.** No admin key, no freeze, no confiscation, no founder
  checkpoint. The first seed is a starting address, not an authority.
- **Bitcoin-style contracts only.** Payments, multisig, timelocks, hash
  timelocks for BTC swaps, and inheritance. No general-purpose smart contracts,
  no tokens.

These are goals for the implementation, not claims about software that exists
today. No finite test makes a system unbreakable; the exact algorithms,
assumptions and limits are documented as they are built.

## Derivation

QUBIQOIN is derived from Genoryn Krypton (https://github.com/genoryn/genoryn).
The exact upstream commit, its digest and the baseline build result are in
[docs/source-baseline.md](docs/source-baseline.md). Upstream authorship and
both licenses are retained; see [NOTICE](NOTICE).

Founder of QUBIQOIN: Zarazi Sokani.

## Repository layout

| Path | Contents |
|---|---|
| `docs/` | Baseline, progress, specifications and evidence |
| `deploy/` | Reviewed, secret-free server scripts |
| `tools/` | Repository tooling (secret scanner) |
| `.githooks/` | Pre-commit and pre-push secret checks |

## Contributing safely

Enable the hooks once per clone:

    git config core.hooksPath .githooks

Never commit recovery phrases, wallet files, private keys or tokens. See
[SECURITY.md](SECURITY.md) for how to report a vulnerability privately.

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or
[MIT](LICENSE-MIT), at your option.
