# Licensing and third-party code

QUBIQOIN is open source under two licences, at your option: **MIT OR Apache-2.0**. This page says what that permits, what must travel with the code, and what is in the repository that the project did not write.

## The two licences

| | MIT | Apache-2.0 |
|---|---|---|
| File | `LICENSE-MIT` | `LICENSE-APACHE` |
| Use, copy, modify, distribute, sell | Yes | Yes |
| Must keep the copyright and licence notice | Yes | Yes |
| Must state changes | No | Yes, in changed files |
| Explicit patent grant | No | Yes, with termination if you sue over patents |
| Warranty | None | None |

You choose one. You do not have to comply with both. Many projects in the Rust ecosystem use this pair so that the code can be combined with as much other software as possible.

## What that permits

- Running the software for any purpose, commercial or not.
- Reading, changing and redistributing it, in source or binary form.
- Building other software on it, including closed software, as long as the notices are kept.
- Forking it. A fork that changes consensus rules is a different network, and it should not present itself as QUBIQOIN.

## What must travel with the code

- The licence text of the licence you chose.
- The copyright notices.
- The `NOTICE` file, which records that QUBIQOIN is derived from Genoryn Krypton and keeps the upstream copyright.

## No warranty

Both licences disclaim all warranty. The software is provided as it is. It is internally reviewed, not independently audited. Nobody is liable for coins lost through a bug, a mistake or a stolen key. This is the legal form of what the rest of these pages say in plain words.

## Where QUBIQOIN comes from

QUBIQOIN is derived from Genoryn Krypton, [github.com/genoryn/genoryn]({{upstream}}), which is licensed under Apache-2.0 or MIT at the user's option. The derivation is at a pinned commit recorded in `docs/source-baseline.md`. The upstream copyright is retained, and QUBIQOIN's own changes are under the same pair of licences. See [derivation from Genoryn Krypton]({{doc:proj-derivation}}).

## Fonts

{{include:docs/third-party-licenses.md#Fonts}}

## Design files adapted from the upstream project

{{include:docs/third-party-licenses.md#Upstream project: Genoryn Krypton}}

## Build-time tools

{{include:docs/third-party-licenses.md#Build-time tools}}

## Rust dependencies

The libraries the Rust code depends on are listed with exact versions in `Cargo.lock`, and each carries its own licence. Builds use `--locked`, so a build uses exactly those versions. The signature algorithms ML-DSA-87 and SLH-DSA-SHAKE-256s come from such libraries; QUBIQOIN did not write its own implementations of them.

## The websites

The two sites are part of the repository and under the same licences. They use no third-party JavaScript, no npm packages, no web fonts from other hosts and no analytics. The world map on the network page is drawn from coarse outlines written for this project, not from a map service or a geographic dataset.

## What the licences do not cover

**The name and the logo.** A software licence grants rights in code. It does not grant the right to present yourself as the project. The name QUBIQOIN, the mark and the wordmark identify this project, and using them in a way that suggests endorsement, or on a modified wallet, misleads users. The brand files may be used to refer to QUBIQOIN accurately. See [brand and community]({{doc:proj-brand}}).

**The coins.** A licence to the software is not a claim on any QBQ, and holding QBQ gives no rights in the software.

**Other people's patents.** The Apache licence grants the contributors' patent rights in their contributions. It cannot grant rights that third parties hold.

## For contributors

Contributions are accepted under MIT OR Apache-2.0, the same terms as the project. By contributing you state that you have the right to do so. See [contribution rules]({{doc:dev-contrib}}).

## SPDX

The licence expression is `MIT OR Apache-2.0`.

## Related

- [Repository layout]({{doc:dev-repo}})
- [About the project and its founder]({{doc:proj-about}})
