# Releases and upgrades

Status: describes what is implemented in `crates/qubiqoin-update` (the
library the desktop wallet and the node use), `apps/qubiqoin-release` (the
signing tool), `apps/qubiqoin-setup` (the Windows installer), the desktop
wallet's update path (`apps/qubiqoin-wallet/src/update.rs`, `install.rs`,
`app.rs`) and the node's (`apps/qubiqoind/src/selfupdate/`,
`deploy/systemd/qubiqoin-update.*`). Where something is a design that is not
implemented yet, the section says so. Sections 17 to 19 (schedule, automatic
installation, the node) were added on 2026-12-05 and audited the same day
(`docs/audit/2026-12-05-pre-launch-delta.md`); section 20 (staged rollout,
manifest format 4), the confirmation after a restart in section 19 and the
key record of section 8 are the resolutions of that audit and of
`docs/audit/2026-12-05-pre-launch-delta-2.md` and have not been audited
again. The distribution path was
reviewed once, in the supply-chain audit of 2026-12-04
(`docs/audit/2026-12-04-supply-chain.md`); this document describes the code
after the fixes of that audit, which have not been reviewed again.

Automatic update is the most security-critical part of the wallet outside
consensus: whoever can get a file accepted by the updater can run code on
every machine that updates automatically. The rules below exist so that only
the holder of the release key can do that, so that a stolen release key can
be taken out of use, so that a wallet notices when it is kept from the
release line, and so that a wallet without a release key accepts nothing at
all.

The procedures of the person who holds the keys are
`docs/operations/key-ceremony.md` (making, keeping, replacing and revoking
keys) and `docs/operations/release-signing.md` (making a release).

## 1. The two keys: what each can and cannot do

There are two keys. Both are PQ-DUAL key bundles (ML-DSA-87 and
SLH-DSA-SHAKE-256s) held by the project owner; they are different keys.

**The release key** signs manifests. It is used for every release and every
re-issue (section 9), so it is the key that is taken out most often and the
one most likely to be stolen. It **can**:

- ship code to every wallet that updates automatically. A manifest signed by
  this key, with a newer version than a wallet runs and the highest sequence
  number that wallet has seen, is downloaded and installed by that wallet
  without anybody being asked. Holding this key is equivalent to being able
  to run a program on those machines. That includes a program that steals
  wallet files or asks for the wallet password.
- mark a release as mandatory, which makes wallets with automatic updates
  turned off show a persistent notice, and makes wallets with automatic
  updates on install it sooner (section 18).
- withdraw a release from wallets that see a later manifest (section 8).

**The root key** signs key records (section 13) and nothing else. It **can**:

- replace the release key: wallets that see the record verify manifests with
  the new release key only, from then on;
- revoke the release key without naming a new one: wallets that see the
  record accept no update until a later record names one.

The root key cannot ship code by itself: a manifest signed by the root key is
refused by every wallet. To ship code its holder first has to replace the
release key, which leaves a public, signed record with a new epoch number.
The root key is used a few times in the life of the project and is kept
offline.

Neither key **can**:

- change the consensus rules of the network, create coins, move anybody's
  coins, or decide which chain is valid. The keys have no role in consensus.
  Nodes do not check them and blocks do not mention them. A release can
  carry new node software, but a node runs new rules only because its
  operator installed that software.
- make a wallet accept a file for another network, an older or equal
  version, a manifest that has expired, or a sequence number below one the
  wallet has seen.
- do anything to a wallet whose user installs releases by hand and verifies
  them independently, other than offer it a file.

What cannot be recovered from: the loss of **both** keys, or the theft of the
**root** key (section 13). A user who does not want to extend this trust
turns automatic updates off (`UpdatePolicy::NotifyOnly`). The wallet then
only tells them a release exists.

## 2. Keys, fingerprints, signatures and domain separation

| Item | Definition |
|---|---|
| Public key bundle | `profile (1 byte, 0x01) \|\| ml_pk (2592 bytes) \|\| slh_pk (64 bytes)`, 2657 bytes (`qubiqoin_crypto::pqdual::KeyBundle`) |
| Public key file | The bundle in lower-case hexadecimal, 5314 digits, one line |
| Fingerprint | SHA3-256 of the 2657 bundle bytes, 64 hexadecimal digits |
| Seed | 128 bytes. Bytes 0..32 are the ML-DSA-87 seed, 32..128 the three SLH-DSA seeds |
| Secret key file | The seed encrypted under a passphrase, section 14. Never the seed itself |
| Signature | `ml_sig (4627 bytes) \|\| slh_sig (29792 bytes)`, 34419 bytes, raw |
| ML-DSA-87 context | `Qubiqoin/release/v1/ml-dsa-87` |
| SLH-DSA-SHAKE-256s context | `Qubiqoin/release/v1/slh-dsa-shake-256s` |

Both signature components are over the same message, each under its own
context string. A signature is valid only if the ML-DSA-87 component **and**
the SLH-DSA-SHAKE-256s component verify (`pqdual::verify_release`). There is
no mode, flag or code path that accepts one component. The context strings
differ from those of spend authorizations and peer identities, so a signature
of a release or root key can never be replayed as either, nor the reverse.

Two kinds of message are signed under these context strings. They are kept
apart three ways:

| Message | Signed by | First eight bytes (domain-separation tag) | Section |
|---|---|---|---|
| Manifest | release key | `QBQMANIF` (`51 42 51 4d 41 4e 49 46`) | 3 |
| Key record | root key | `QBQROTAT` (`51 42 51 52 4f 54 41 54`) | 13 |

1. By the tag: the manifest parser refuses every byte string that does not
   begin with `QBQMANIF`, the key record parser every one that does not begin
   with `QBQROTAT`. No byte string is both.
2. By the key: a manifest is verified with the release key only and a key
   record with the root key only.
3. By the rule that the two keys differ: a build whose two key files hold the
   same key has no trust root at all, the signing tool refuses to make a key
   record that names the root key as the release key, and the updater
   refuses such a record.

What is signed is in both cases exactly the bytes of the file, nothing more
and nothing less: no hash of them, no text rendering, no surrounding
envelope. The signature is published as a separate file of 34419 bytes.

## 3. The manifest: canonical encoding, byte by byte

The manifest is a binary record. Integers are little-endian. Text is UTF-8
with a length prefix and no terminator. There is no padding, no optional
field and no alternative encoding: for a given release there is exactly one
valid byte string, the parser accepts only that byte string, and
`encode(parse(bytes)) == bytes`.

| Offset | Size | Field | Value |
|---|---|---|---|
| 0 | 8 | `magic` | ASCII `QBQMANIF` (`51 42 51 4d 41 4e 49 46`) |
| 8 | 2 | `format_version` | `u16`: 4 (what `qubiqoin-release manifest` writes), or 3 (read, never signed by the current tool) |
| 10 | 1 + n | `project_id` | `u8` length, then the text `qubiqoin` |
| 19 | 1 | `network` | `u8`: 1 mainnet, 2 testnet, 3 devnet |
| 20 | 1 | `product` | `u8`: 1 `wallet`, the only product (see below) |
| 21 | 1 | `channel` | `u8`: 1 `stable`, 2 `beta`. Must be 1 for a final version and 2 for a pre-release |
| 22 | 1 + n | `version` | `u8` length, then the canonical version text (section 5) |
| | 1 + n | `min_supported` | `u8` length, then a canonical version text, not newer than `version` |
| | 8 | `sequence` | `u64`, at least 1 (section 8) |
| | 8 | `created` | `u64`, issue time, Unix time in seconds, UTC |
| | 4 | `lifetime` | `u32`, seconds, 3600..=7776000 (one hour to 90 days). The manifest expires at `created + lifetime` (section 9) |
| | 1 | `mandatory` | `u8`: 0 or 1 |
| | 2 + n | `notes_url` | `u16` length (1..=512), then an `https://` URL |
| | 1 | `asset_count` | `u8`, 1..=16 |
| | | assets | `asset_count` records, see below |
| | | rollout | format 4 only, after the last asset: see "The rollout (format 4)" below and section 20 |

Each asset record:

| Size | Field | Value |
|---|---|---|
| 1 | `platform` | `u8`: 1 `windows-x64-setup`, 2 `windows-x64-portable`, 3 `linux-x64-deb`, 4 `linux-x64-tar`, 5 `hiveos-x64` |
| 1 + n | `name` | `u8` length (1..=128), then the exact file name |
| 8 | `length` | `u64`, exact size in bytes, 1..=536870912 (512 MiB) |
| 32 | `sha256` | SHA-256 of the file |
| 32 | `sha3_256` | SHA3-256 of the file |

**The mandatory flag** is the consensus-upgrade flag: `mandatory = 1` says
that nodes and wallets older than this release are expected to stop working
correctly with the network (for example at a scheduled consensus change).
It is one byte, directly after `lifetime`, at offset
`22 + (1 + len(version)) + (1 + len(min_supported)) + 8 + 8 + 4`; in the
191-byte example below that is offset 54. Values other than 0 and 1 are
refused. Format 3 has carried it from the start, so no new field and no new
format were needed, and every format-3 manifest stays valid with its
meaning unchanged. What a program does with it is in sections 11, 18 and
19; a release is also mandatory for a program whose version is below
`min_supported`.

Format 1 was the same record without `lifetime`, format 2 the same record
without `product` and `channel`. No production key ever signed a format 1 or
format 2 manifest; both are refused like every other unknown format.

**The rollout (format 4).** Format 4 is format 3 with `format_version` 4
and these fields after the last asset record (audit finding QBQ-A2-1;
section 20 says what installations do with them):

| Size | Field | Value |
|---|---|---|
| 1 | `rollout_state` | `u8`: 1 staged, 2 halted |
| 8 | `rollout_start` | staged only: `u64`, Unix seconds the step offsets count from |
| 1 | `step_count` | staged only: `u8`, 1..=8 |
| 6 per step | steps | staged only, `step_count` times: `offset` `u32` (seconds after `rollout_start`, at most 7776000) then `share` `u16` (installations per ten thousand, 1..=10000) |

A halted rollout is the single byte `02`: no start and no steps. Rules, in
addition to those below: offsets strictly ascending, shares strictly
ascending, and `rollout_start <= created + lifetime` (a rollout cannot begin
after its manifest has expired). A start before `created` is allowed: a
re-issue that continues a rollout keeps its start. Unknown state bytes, a
step count of 0 or above 8 and any byte after the rollout are refused.

A **format-3** manifest has no rollout. It is still read and means what it
always meant: every installation from its issue time on (as if it carried
the one step `0 s, 10000` from `created`). The signing tool writes format 4
only and `qubiqoin-release sign` refuses to sign a format-3 manifest, so the
release key does not sign one again; the first mainnet release ships the
format-4 reader, so no build in use reads format 3 only (QBQ-A3-3, section
7).

Rules a manifest must satisfy to be canonical. A manifest that breaks any of
them is refused, even with a valid signature:

- total length at most 16384 bytes, and no byte after the last asset;
- `project_id` is exactly `qubiqoin`; `network`, `product`, `channel`,
  `platform` and `mandatory` hold one of the listed values;
- `version` and `min_supported` are canonical version texts, and
  `min_supported <= version`;
- `channel` is 1 (`stable`) if `version` has no pre-release part and 2
  (`beta`) if it has one;
- `sequence >= 1`;
- `lifetime` is in range, and `created + lifetime` does not exceed the
  largest `u64`;
- `notes_url` passes the URL rules of section 6;
- assets are ordered by `platform` value, strictly ascending. There is
  therefore at most one asset per platform;
- every `name` is a plain file name and carries `version` as a delimited
  part (section 4), and no two names are equal ignoring ASCII case;
- every `length` is in range.

Example: testnet release 1.2.3, sequence 7, issued 1800000000
(2027-01-15 08:00 UTC) for 2592000 seconds (30 days), mandatory, one asset
`qubiqoin_1.2.3_amd64.deb` of 1171 bytes whose SHA-256 is 32 bytes of `ab` and
whose SHA3-256 is 32 bytes of `54`. The manifest is these 191 bytes (test
`manifest::tests::encoding_is_exactly_the_documented_bytes`):

```text
51 42 51 4d 41 4e 49 46                           magic "QBQMANIF"
03 00                                             format_version 3
08 71 75 62 69 71 6f 69 6e                        project_id "qubiqoin"
02                                                network testnet
01                                                product wallet
01                                                channel stable
05 31 2e 32 2e 33                                 version "1.2.3"
05 31 2e 30 2e 30                                 min_supported "1.0.0"
07 00 00 00 00 00 00 00                           sequence 7
00 d2 49 6b 00 00 00 00                           created 1800000000
00 8d 27 00                                       lifetime 2592000
01                                                mandatory
23 00                                             notes_url length 35
68 74 74 70 73 3a 2f 2f 71 75 62 69 71 6f 69 6e   "https://qubiqoin"
2e 6f 72 67 2f 72 65 6c 65 61 73 65 73 2f 31 2e   ".org/releases/1."
32 2e 33                                          "2.3"
01                                                asset_count 1
03                                                platform linux-x64-deb
18                                                name length 24
71 75 62 69 71 6f 69 6e 5f 31 2e 32 2e 33 5f 61   "qubiqoin_1.2.3_a"
6d 64 36 34 2e 64 65 62                           "md64.deb"
93 04 00 00 00 00 00 00                           length 1171
ab (32 times)                                     sha256
54 (32 times)                                     sha3_256
```

The same release in format 4 with a rollout from 1800000000 of 1 % at once,
25 % after one hour and everybody after two hours is these 219 bytes: the
191 above with byte 8 `04` instead of `03`, followed by (test
`manifest::tests::format_4_is_format_3_with_the_documented_rollout_bytes`,
and `website/tests/test_release.py`):

```text
01                                                rollout_state staged
00 d2 49 6b 00 00 00 00                           rollout_start 1800000000
03                                                step_count 3
00 00 00 00 64 00                                 0 s, 100 (1 %)
10 0e 00 00 c4 09                                 3600 s, 2500 (25 %)
20 1c 00 00 10 27                                 7200 s, 10000 (100 %)
```

Halted, the same release is 192 bytes: the 191 with `04` at byte 8 and a
final `02`.

**What the signature covers**: every byte above, and so every field: the
project, the network, the product, the channel, the version, the oldest
supported version, the sequence number, the issue time, the lifetime, the
mandatory flag, the notes URL, for every file its platform, its exact
name, its length and both hashes, and in format 4 the rollout. Nothing the updater acts on comes from
anywhere else: not from a file name on a server, not from a release tag, not
from a header. Mix-and-match is therefore impossible: a file is accepted
only under the one manifest that names it, for the one network, product,
channel, version and platform that manifest names, with the exact length and
both hashes.

**Product.** There is one product, `wallet` (1): the QUBIQOIN wallet
distribution, which is the desktop wallet together with the DNA node and the
miner it runs, released under one version, with one sequence line per
network. The package a program takes is decided by the `platform` value it
asks for: the desktop wallet asks for `windows-x64-setup`, a HiveOS rig for
`hiveos-x64`. A file of another platform of the same release has another
name and other hashes and is refused by the download (section 10). The byte
exists so that a later, separately versioned product can never be taken for
this one: this updater refuses every other product value when it parses a
manifest, before the manifest counts for anything (it does not raise the
stored sequence number). A second product will have its own sequence line
and its own update record.

**Channel.** `stable` (1) is the line of final releases, `beta` (2) the line
of pre-releases. The channel is signed and bound to the version, so a
pre-release cannot be presented as stable nor the reverse. A wallet that
runs a final release follows `stable` only: a `beta` manifest is refused at
step 5 of section 7, like a manifest of another network, so it neither offers
a pre-release nor withdraws a stable release from that wallet. A wallet that
runs a pre-release follows both. Sequence numbers are one line per network
across both channels (the signing tool's log, section 14, enforces it), so
within each channel they increase too. The mirror's `latest.manifest`
(section 6) is the newest **stable** manifest; pre-releases are published on
GitHub only.

A classic `SHA256SUMS` file can be published next to a release for people who
want to compare a checksum by eye (`qubiqoin-release sums`). It is not signed
and the updater never reads it.

## 4. Asset names

An asset name is a plain file name: 1 to 128 characters from
`A-Z a-z 0-9 . _ + -`, starting with a letter or digit, not ending with a dot,
without two dots in a row, and not a Windows device name (`CON`, `PRN`, `AUX`,
`NUL`, `COM0`..`COM9`, `LPT0`..`LPT9`, with or without an extension).

That alphabet excludes `/`, `\`, `:` (drive letters and alternate data
streams), NUL and every control character, spaces and everything outside
ASCII. The check is applied when a manifest is parsed and again by the
download code immediately before the name becomes a path.

The name must carry the version of the manifest as a delimited part
(`manifest::name_carries_version`). The version text must occur in the name
at a place where

- before it is the start of the name, `-` or `_`; and
- after it is the end of the name; or `_`; or `.` followed by a character
  that is not a digit; or `-` followed by `windows`, `linux` or `hiveos`.

So the manifest of 1.2.3 accepts `QUBIQOIN-1.2.3-windows-x64-setup.exe`,
`qubiqoin_1.2.3_amd64.deb` and `miner-1.2.3.tgz`, and refuses
`QUBIQOIN-11.2.3-...`, `QUBIQOIN-1.2.30-...`, `QUBIQOIN-2.1.2.3-...` and
`QUBIQOIN-1.2.3-rc.1-...` (the file of a pre-release): a file name of one
release is never accepted in the manifest of another.

Conventional names, which `qubiqoin-release manifest` recognises without
being told the platform:

| Platform | File name |
|---|---|
| `windows-x64-setup` | `QUBIQOIN-<version>-windows-x64-setup.exe` |
| `windows-x64-portable` | `QUBIQOIN-<version>-windows-x64-portable.zip` |
| `linux-x64-deb` | `qubiqoin_<version>_amd64.deb` |
| `linux-x64-tar` | `qubiqoin-<version>-linux-x64.tar.gz` |
| `hiveos-x64` | `qubiqoin-<version>-hiveos-x64.tar.gz` |

## 5. Versions

A version is `MAJOR.MINOR.PATCH` or `MAJOR.MINOR.PATCH-PRERELEASE`, following
Semantic Versioning 2.0.0 with these restrictions:

- each number has 1 to 9 digits and no leading zero (`01.2.3` is refused);
- pre-release identifiers are separated by dots, are not empty, and consist
  of `0-9 A-Z a-z -`; an all-digit identifier follows the number rule;
- build metadata (`+...`) is not accepted;
- at most 64 bytes, ASCII only, nothing trimmed.

Parsing and printing a version give back the same bytes, so the text in a
manifest is canonical. A leading `v` is not part of a version; it is accepted
only in release tags and on the command line of the signing tool
(`v1.2.3`), and never stored.

Order (never a text comparison): major, minor and patch compare as numbers,
so `1.10.0 > 1.9.0`. A version with a pre-release part is older than the same
version without one (`1.2.0-rc.1 < 1.2.0`). Two pre-release parts compare
identifier by identifier: numbers as numbers, text by ASCII, a number below
text, and a shorter list below a longer one that starts with it
(`alpha < alpha.1 < alpha.beta < beta < beta.2 < beta.11 < rc.1`).

Pre-release policy of the updater: a release whose version has a pre-release
part is on the `beta` channel (section 3) and is offered only to a wallet
that itself runs a pre-release version. A wallet on a final release is never
moved to a pre-release, and a `beta` manifest does not count for it at all:
it does not supersede the stable manifest before it for that wallet
(section 8). A wallet on a pre-release follows both channels and is offered
the final release as soon as it is newer.

## 6. Sources

A source is a place, not an authority. Nothing a source returns is believed
until its signature has verified against a compiled-in key. The default list,
asked in this order, every time:

1. **GitHub Releases** of the repository `qubiqoin/qubiqoin`.
   The wallet requests
   `https://api.github.com/repos/qubiqoin/qubiqoin/releases?per_page=5`.
   From the answer it takes one thing only: which releases that are not
   drafts have a tag of the exact form `v<version>` and carry a file together
   with its signature file. Two pairs of names are looked for:
   `qubiqoin-<network>.manifest` with `qubiqoin-<network>.manifest.sig`, and
   `qubiqoin-release-key.rotation` with `qubiqoin-release-key.rotation.sig`
   (a key record, section 13). Up to three releases with a manifest and up
   to three with a key record are candidates, newest first. Their files are
   fetched from
   `https://github.com/qubiqoin/qubiqoin/releases/download/v<version>/<file>`,
   a URL built by the wallet from the tag; no URL from the answer is used.
2. **The project mirror**:
   `https://updates.qubiqoin.org/<network>/latest.manifest` and
   `https://updates.qubiqoin.org/<network>/latest.manifest.sig`; and, for the
   key record, `https://updates.qubiqoin.org/qubiqoin-release-key.rotation`
   and `https://updates.qubiqoin.org/qubiqoin-release-key.rotation.sig`.

Asset files are fetched from URLs built from signed fields only:

- `https://github.com/qubiqoin/qubiqoin/releases/download/v<version>/<name>`
- `https://updates.qubiqoin.org/<network>/<version>/<name>`

The release page shown to the user is
`https://github.com/qubiqoin/qubiqoin/releases/tag/v<version>`, also built
from the signed version.

URL rules (every URL the wallet requests, including redirect targets): scheme
`https://` exactly; no user information, fragment, backslash, whitespace or
non-ASCII character; host in lower-case letters, digits, hyphens and dots; no
empty, `.` or `..` path segment; no percent-escape that hides a dot, slash,
backslash or control character; at most 2048 bytes.

Redirects are followed by the wallet itself, one hop at a time, at most five.
A hop is allowed if it stays on the same host and port, or, for GitHub URLs
only, if it goes to `objects.githubusercontent.com` or
`release-assets.githubusercontent.com` on the default port. Any other
redirect, including one from the mirror to a GitHub asset host, ends the
request. The HTTP client is configured to follow no redirect on its own.

Limits:

| What | Limit |
|---|---|
| GitHub release list | 2 MiB |
| Manifest | 16384 bytes |
| Key record | 2693 bytes |
| Signature | exactly 34419 bytes |
| Asset | exactly the signed length, itself at most 512 MiB |
| Connection set-up | 15 s |
| One list, manifest, key record or signature | 30 s in total, redirects included |
| One asset download from one source | 30 min in total, redirects included |
| Redirects per fetch | 5 |

"In total": when a fetch begins, one deadline is fixed. Every request of the
redirect chain is granted only the time that is left until that deadline,
and the last request's allowance also covers reading the body. A fetch whose
deadline has passed before the next request ends with an error.

Every body is read through a reader that stops one byte past the limit; a
declared `Content-Length` is never trusted.

**Conditional requests.** An `Updater` keeps, in memory only, the last body
of each release list, manifest, key record and signature URL whose answer
carried an `ETag` or a `Last-Modified` header (at most 64 URLs; validators
of printable ASCII, at most 256 bytes). The next request for that URL
carries `If-None-Match` and `If-Modified-Since` with those values, on every
hop of its redirects. A `304` that ends the chain gives the kept body back;
a `200` replaces it; a `304` to a request without validators is an error.
The kept body is verified exactly like a fetched one, every time: this is a
cache of bytes, never of verdicts, and the worst a source can do with a
`304` is to have the previous bytes verified again, which it could do by
sending them. Asset downloads are never conditional. The wallet and the
node keep one `Updater` for their lifetime, so a check that finds nothing
new costs a few requests answered with `304` and no body.

## 7. Verification order

One check does this, in this order:

1. **Fetch.** Every source is asked for its manifests and their signatures
   (bounded). A source that answered the manifest requests (with a manifest
   or with an HTTP status such as 404) is then asked for a key record and its
   signature; a source that could not be reached, that redirected somewhere
   it may not, or that sent too much is not asked for anything else. A
   missing key record (404) is the normal state and not an error. Nothing
   fetched is interpreted yet. If the build has no release key, the check
   ends before this step with `NoTrustRoot`; no request is made.
2. **Key records.** Each key record is verified with the compiled-in root
   key over its exact bytes (both signature components), then parsed
   (section 13). The record with the highest epoch above the installation's
   epoch is stored at once and decides the release key from here on. If the
   key in force is revoked, the check ends with `ReleaseKeyRevoked`.
3. **Signature.** Both signature components of each manifest are verified
   over its exact bytes with the release key in force. **Until this step has
   succeeded no byte of the manifest is interpreted.**
4. **Parse**: magic, then `format_version` (anything but 3 or 4 is refused
   without reading further), then `project_id` (anything but `qubiqoin` is
   refused), then the remaining fields and the rules of section 3, among
   them: the product is `wallet`, the channel agrees with the version, and
   a format-4 rollout is well formed. A manifest that carries a valid
   signature but does not parse is not release information
   (`signed_manifests` does not count it). If its format is above 4, the
   release key has published something only a newer build can read: the
   check reports it as `newer_format`, and the wallet shows "A newer
   release exists that this version cannot read" with the advice to
   install the current version by hand, never "This is the newest
   release" (audit finding QBQ-A3-3). The node logs the same.
5. **Network and channel**: `network` must be the wallet's network, and the
   channel must be one the wallet follows (`stable`; or either channel when
   the running version is a pre-release). A manifest refused here does not
   count for anything in steps 6 and 7.
6. **Sequence** (section 8). The highest sequence number among all manifests
   that passed steps 3 to 5 in this check, and the stored one, is recorded.
   A manifest is acceptable only if it carries that number and is the
   manifest recorded for it.
7. **Expiry** (section 9): the time must be before `created + lifetime`. A
   manifest that passes this step tells the wallet that its picture of the
   release line is current, whether or not it is an update for it.
   A manifest that passes this step and whose rollout is halted is refused
   here (`Withdrawn`), whatever its version, and reported as `withdrawn`
   (section 20).
8. **Version**: `version` must be strictly greater than the running version.
9. **Platform**: the manifest must have an asset for the wallet's platform.
10. **Rollout** (section 20): the rollout must have reached this
    installation's bucket. A manifest that passes steps 1 to 9 but not this
    one is not returned; the check reports it as `deferred`, with the time
    the rollout reaches this installation, and nothing is downloaded or
    installed automatically.

Every source is asked, whatever the earlier ones answered. The result is the
manifest that passes all ten steps; by step 6 there is at most one. A
source that is unreachable, slow, returns garbage, returns something signed
by another key or returns a validly signed older manifest therefore costs
time but cannot hide a newer release that another source has.

`check_detailed` reports why each rejected manifest and key record was
rejected, and how many manifests carried a valid signature
(`signed_manifests`). That number says that the release key signed
something; it does not say that the wallet is up to date, because a validly
signed manifest can be expired or superseded. The wallet decides between "up
to date" and a warning with `Updater::freshness` (section 9).

## 8. Rollback, withdrawal and the sequence number

Each manifest carries a `sequence` number chosen by the operator. It
increases with every manifest a release key signs for a network and is never
reused, whatever the version numbers do. The signing tool enforces this
(section 14). The numbers of a new release key start again at 1; a key
record separates them (section 13).

Each installation remembers, in the file `update-state` in the wallet's data
directory, the highest sequence number it has **seen** under a valid
signature of the release key in force, for its network, together with the
SHA3-256 of the manifest that carried it. "Seen" does not depend on whether
the wallet could use the manifest: one that is expired, not newer, or
without a file for the wallet's platform counts. A manifest of a channel the
wallet does not follow (a `beta` manifest, for a wallet on a final release)
is not seen: it is not part of that wallet's release line (section 3).

A manifest is acceptable only if no higher number has been seen, in this
check or before, and, at the remembered number, only if it is the remembered
manifest (recognised by its hash). That one may be offered again, which
keeps a release available across restarts until it is installed (a failed
download, or a notice the user has not acted on). After installation the
version rule (step 8) refuses it. If a check meets two different manifests
with the same highest number, the first one it verified is the remembered
one and the other is refused, then and afterwards.

The file (`-` stands for "none"; lines in exactly this order; each ends with
a line feed):

```text
qubiqoin-update-state 3
key-epoch 0
key builtin
key-record-sha3-256 -
sequence 42
manifest-sha3-256 <64 hexadecimal digits>
newest-created 1800000000
first-check 1800000100
last-fresh 1800000100
fresh-until 1802592000
```

| Line | Meaning |
|---|---|
| `key-epoch` | With `key record`: the epoch the key record states. With `builtin`: the epoch of the compiled-in key the sequence line belongs to (0 for the first release key) |
| `key` | `builtin`: the release key of the build. `record`: the key the root-signed key record in `update-state.key-record` states (a replacement or a revocation). No key is ever stored by itself |
| `key-record-sha3-256` | SHA3-256 of that key record; `-` for `builtin` |
| `sequence`, `manifest-sha3-256` | Highest sequence number seen under the key of `key-epoch`, and its manifest; `0` and `-` if none yet |
| `newest-created` | Newest issue time seen in a validly signed manifest, but never later than the clock was at that moment |
| `first-check` | When the first check ran |
| `last-fresh` | When a current, unexpired manifest was last verified; 0 if never (section 9) |
| `fresh-until` | Expiry (`created + lifetime`) of the newest manifest seen, the one of `sequence`, whether or not it was current when it was seen; 0 if none (section 9) |

All numbers are decimal `u64` without sign or leading zeros; times are Unix
seconds. A file in the older format 1 (`qubiqoin-update-state 1`, then
`sequence` and `manifest-sha3-256`) or format 2 (the same ten lines, with
`key` holding `builtin`, `revoked` or a bare key bundle) is read and
rewritten in format 3 at the next change.

**The key record (audit finding QBQ-A3-2).** When a key record is in
force, the record itself is kept, with the root key's signature, in the
file `update-state.key-record`:

```text
qubiqoin-key-record 1
record <the record's bytes, lower-case hexadecimal>
signature <the 34419 signature bytes, lower-case hexadecimal>
```

The epoch and the key are always derived from those bytes, and the updater
verifies the signature with the compiled-in root key (both components,
section 2), parses the record and checks that it does not name the root key
**at every check, before anything else is decided**, exactly as for a record
fetched from a source. Trust is never taken from a file because it is in the
file:

- a format-2 record that names a key or a revocation (format 2 stored the
  bare key, which nothing can verify), a format-3 record whose key record
  file is missing, damaged, of another hash or of another epoch, and a key
  record whose signature does not verify under the compiled-in root key are
  all **ignored**: the key part and the sequence line that belonged to it
  are dropped, the compiled-in keys apply, and the check reports why
  (`CheckReport::ignored_state`; the wallet writes it to its log as
  `update_state_ignored`, the node logs a warning). The next key record a
  source serves is then followed again (section 13);
- a build without a root key cannot verify a stored record and ignores it.

So a process that can write the wallet's data folder cannot choose the key
that verifies updates: it can make the wallet forget a key record (as
deleting the file always could), but it cannot make it trust a key the root
key did not name, nor plant an epoch that keeps the project's genuine
records out.

**Why the rest of the record may stay unauthenticated.** The sequence
number, the manifest hash and the times are not signed and cannot be:
nothing on the user's computer holds a secret that a process with the
user's rights could not also read. What a change to them can do:

- raise the sequence number, change the manifest hash, or raise
  `newest-created`, `first-check`, `last-fresh` or `fresh-until`: the
  wallet refuses manifests it would have accepted, or warns that it is
  stale. A refusal or a warning, never an acceptance;
- lower the sequence number or delete the file (the same thing): the wallet
  forgets what it has seen and can be offered again an older manifest. It
  still accepts only a manifest that carries a valid signature of the
  release key the compiled-in root key vouches for, that has not expired
  (at most 90 days), whose version is newer than the running one, and whose
  rollout is not halted in that manifest. The worst case is therefore the
  installation of an older release that the release key genuinely signed
  and that is still unexpired, including one whose later halt the wallet no
  longer remembers. That is the limit of rollback protection stated below;
  no write to the file can make the wallet accept anything the release key
  did not sign.

The record is written atomically (temporary file, flushed, then renamed)
while a lock is held on the file `update-state.lock` next to it, so two
programs that share a data folder cannot interleave. It never goes back: the
epoch never decreases, except when a stored key record fails verification
and is dropped as above; within an epoch the sequence number never
decreases and its manifest never changes; times never decrease. A record
that cannot be read, or whose lines contradict each other, is an error that
stops the check; it is not silently reset (only the key part is dropped,
and only for the reasons above, and that is reported).

What this gives:

- **Rollback**: an older manifest, even validly signed and even with a higher
  version text, is refused once a later one has been seen.
- **Freeze, then replay**: if an attacker who controls the sources shows a
  wallet nothing for a while and then an old release that is still newer than
  the wallet's version, the wallet refuses it if it has ever seen a later
  sequence number from any source; and whatever it has or has not seen, it
  refuses the old release once that has expired (section 9).
- **Withdrawal**: a faulty release is withdrawn by publishing a new manifest
  with a higher sequence number; a wallet that sees the new one never takes
  the old one, whether or not the new one has a file for it. The new
  manifest is normally the same release with a halted rollout (section 20).

What it does not give, stated plainly:

- A fresh installation has no record. Until its first check it is protected
  by the version rule and by expiry alone.
- The record is a file in the user's profile. Someone who can modify or
  delete the user's files can make the wallet forget what it has seen,
  including a key record; such a person does not need to attack the updater.

## 9. Expiry and freshness

Rollback protection only helps a wallet that has already seen something
newer. A wallet that is kept from the release line from the start (every
source blocked or replaced) would otherwise be held on an old release for
ever and report that it is current. Two rules end that.

**Expiry.** A manifest is believed only until `created + lifetime`. The
lifetime is signed, is at most 90 days and is 30 days unless the operator
chooses otherwise. A manifest is refused when

```text
max(clock, newest-created) >= created + lifetime
```

where `clock` is the system clock in Unix seconds and `newest-created` is
the newest issue time the installation has seen in a validly signed manifest
(capped, when it was recorded, by the clock of that moment). The second term
keeps a clock that was set back from making an expired manifest current
again. An issue time in the future is not a reason to refuse: a wallet whose
clock is behind must still be able to update.

Because a manifest expires, the newest release is **re-issued** before it
runs out when no newer release exists: the same files, the same version, the
next sequence number, a new issue time. For a wallet that already runs that
version the re-issued manifest is not an update, and it tells the wallet that
nothing newer exists as of its issue time.

**Freshness.** Each check records the expiry of the newest manifest it knows
(step 6) in `fresh-until`, and, if that manifest is unexpired (step 7), the
time in `last-fresh`. `Updater::freshness()` reads the record and the clock
and answers, without any request, with the first row that applies:

| State | Condition (`now = max(clock, newest-created)`) | What the wallet shows |
|---|---|---|
| `Stale` | `fresh-until` is set and `now >= fresh-until`: the newest manifest seen has expired, also when no current one ever arrived (a first check that only sees an old manifest) | A warning that stays visible: `Freshness::warning()` |
| `Stale` | `last-fresh` is set and `now - last-fresh > 7 days` | the same warning |
| `Fresh` | `last-fresh` is set and `now - last-fresh <= 7 days` | "Up to date" if the check returned no release |
| `Stale` | `last-fresh` is not set and `now - first-check > 7 days` | the same warning |
| `Unknown` | otherwise: no check yet, or none succeeded and the first was at most 7 days ago | "Not checked yet" or "Could not check" |

The desktop wallet replaces "up to date" and "could not check" with the
warning whenever the state is `Stale` (`apps/qubiqoin-wallet/src/update.rs`,
`look`).

The stated period is `STALE_AFTER`, 7 days. `Stale` means that the wallet has
not been able to obtain current release information for longer than that, or
that the newest information it has is expired: its sources are down, its
clock is wrong, the project has stopped issuing, or somebody is keeping newer
releases from it. The wallet cannot tell these apart and says so. It is a
warning the user sees, not a silent failure and not an error that stops the
wallet.

What an attacker who controls every path to the sources can still do: keep a
wallet on the release it has for at most the rest of that release's manifest
lifetime without a warning, and show it nothing afterwards. They cannot make
it accept an expired manifest and cannot keep the warning from appearing.

## 10. Download

`download(release, dest_dir)`:

1. checks the signed name again (section 4);
2. removes the directories of earlier downloads from `dest_dir`: every entry
   directly in it whose name is 32 lower-case hexadecimal digits. A link or
   junction with such a name is removed as a link and never followed;
   nothing else in `dest_dir` is touched. At most one download is kept;
3. creates a new directory under `dest_dir` whose name is 128 random bits.
   The directory must not exist. On Unix it is created with mode 0700; on
   Windows it inherits the access list of `dest_dir`, which must be a
   directory in the user's profile (the wallet uses
   `%LOCALAPPDATA%\QUBIQOIN\updates`);
4. creates the file exclusively, under exactly the signed name, inside that
   directory;
5. streams the body into it, stopping one byte past the signed length, and
   requires exactly the signed length, the signed SHA-256 and the signed
   SHA3-256. One matching hash is not enough;
6. flushes the file, reads it back from disk and hashes it again;
7. tries the next source if a source fails any of this; a rejected file is
   deleted, and so is the directory if no source delivered the file.

An interrupted download therefore leaves nothing, and the release is offered
again by the next check.

**From verification to execution.** The result (`VerifiedFile`) is started
through `hold()`: it requires the path to be a regular file (not a link),
opens it, hashes it through that handle, compares with the signed values,
and returns the open handle. The caller starts the installer while it holds
the handle and drops it afterwards. On Windows the handle is opened for
shared reading only, so until it is dropped nobody can write to the file,
rename it, delete it, or rename the directory it is in: what is started is
what was verified. On other systems there is no such lock; there the
protection is the mode of the download directory. `reverify()` hashes the
file once more without holding it.

The library itself never starts anything.

## 11. Mandatory releases and the user's choice

`UpdatePolicy` has two values: `Automatic` (the default) and `NotifyOnly`.

A release is mandatory for a wallet if the manifest's `mandatory` flag is set,
or if the wallet's running version is older than the manifest's
`min_supported`. Mandatory means: wallets older than this release are
expected to stop working correctly with the network, for example because of a
scheduled consensus change.

- With `Automatic` (the default), the wallet downloads and verifies the
  release, mandatory or not, and installs it by itself at a safe moment
  (section 18); a mandatory release sooner. The node installs it by itself
  (section 19).
- With `NotifyOnly`, the wallet downloads nothing by itself. It still checks,
  still reports that a newer version exists and whether it is mandatory,
  shows it on every screen with one button that downloads, verifies and
  installs it, and for a mandatory release says that this wallet will fall
  behind the network until it is updated. The notice stays until the
  release is installed. The node's equivalent is `--auto-update notify`.

The release key cannot force an installation on a wallet with `NotifyOnly`
or a node with `notify` or `off`, mandatory or not. The staleness warning of
section 9 is shown under either policy.

## 12. The trust root in a build

The public keys are compiled into the library. There is no function,
parameter, environment variable or configuration file through which the
wallet, or anything else at run time, can supply a different key, and none
through which it can supply the time the updater compares expiry with. The
files are in `release-keys/` at the repository root:

| File | Content |
|---|---|
| `production.pub` | The release key in force: public key file |
| `root.pub` | The root key: public key file |
| `rotation.record`, `rotation.record.sig` | Only after a key rotation: the newest key record, which names the key in `production.pub`, and the root key's signature over it |

- If `production.pub` exists when `qubiqoin-update` is built, it is the
  release key of the build. Its epoch is 0, or, if the two `rotation.record`
  files exist, the epoch of that record. The build ignores every key record
  whose epoch is not above its own, so a wallet built after a rotation cannot
  be taken back to an earlier key by an old record.
- The build script refuses, and the build fails, if: a key file is not a key
  bundle; `root.pub` and `production.pub` hold the same key; a record exists
  without its signature, without `root.pub`, or does not name exactly the
  key in `production.pub`; any of the other files exists without
  `production.pub`. When the library first uses the trust root it verifies
  the record's signature with the root key; if that fails, or anything else
  about the embedded files is not exactly right, the build has **no** trust
  root. A build never trusts half of what it was given.
- Without `root.pub` the build never asks for a key record and never follows
  one. A build made with `QUBIQOIN_BUILD_NETWORK=mainnet` in the environment
  fails to compile without `production.pub` or without `root.pub`.
- If `production.pub` does not exist, the library is built without a trust
  root: `updates_available()` is false, every check returns
  `UpdateError::NoTrustRoot`, and no request is made. This is the state of
  the repository until the owner generates the keys at launch.
- The cargo feature `test-trust-root` replaces the trust root with TEST keys
  whose seeds are public constants in the source. It is never a default
  feature. A build with it refuses every check and every download on mainnet
  (`UpdateError::TestTrustRootOnMainnet`) before any request is made, and a
  build made with `QUBIQOIN_BUILD_NETWORK=mainnet` fails to compile if the
  feature is on. Its real HTTPS transport cannot be created
  (`HttpTransport::new` returns an error), so it sends no request to the
  real sources on any network: it can accept nothing that is really
  published, and its tests use an in-memory transport. Only such a build, and
  the crate's own tests, can replace the system clock.

The first time a key file appears, cargo does not notice by itself: run
`cargo clean -p qubiqoin-update` once. A test
(`trust::tests::the_build_matches_the_key_file`) fails while a build and the
key files disagree.

## 13. Key records: replacing and revoking the release key

A key record is a statement of the root key about the release key. It is a
binary record, integers little-endian:

| Offset | Size | Field | Value |
|---|---|---|---|
| 0 | 8 | `magic` | ASCII `QBQROTAT` (`51 42 51 52 4f 54 41 54`) |
| 8 | 2 | `format_version` | `u16`, currently 1 |
| 10 | 1 + 8 | `project_id` | `u8` length 8, then the text `qubiqoin` |
| 19 | 8 | `epoch` | `u64`, at least 1 |
| 27 | 8 | `created` | `u64`, Unix time in seconds, UTC. Informational |
| 35 | 1 | `action` | `u8`: 1 replace, 2 revoke |
| 36 | 2657 | `release_key` | Only if `action` is 1: the public key bundle of the release key from this epoch on |

A replace record is exactly 2693 bytes, a revoke record exactly 36. The
encoding is canonical like the manifest's: the parser accepts only these
bytes, with no byte after the last field, `project_id` exactly `qubiqoin`,
`epoch >= 1`, `action` 1 or 2, and a `release_key` that is a key bundle
(profile byte `0x01`, the stated lengths). The record is signed by the root
key with both components over exactly its bytes; the signature is a separate
file of 34419 bytes.

Example: the revoke record of epoch 3, created 1800000000 (test
`rotation::tests::encoding_is_exactly_the_documented_bytes`):

```text
51 42 51 52 4f 54 41 54                           magic "QBQROTAT"
01 00                                             format_version 1
08 71 75 62 69 71 6f 69 6e                        project_id "qubiqoin"
03 00 00 00 00 00 00 00                           epoch 3
00 d2 49 6b 00 00 00 00                           created 1800000000
02                                                action revoke
```

A replace record has `01` as its action byte, followed by the 2657 bytes of
the new release key.

**Epochs.** The release key compiled into the first builds has epoch 0. Each
key record has an epoch above every epoch the root key has signed before
(the signing tool enforces it). Records do not chain: each one is a complete
statement by the root key, so an installation that missed several follows
the newest directly.

**What the updater does with a record** (step 2 of section 7). Its
installation is at an epoch: that of its build, or a higher one it has
stored. A record is used only if

1. both signature components verify under the compiled-in root key, over the
   exact bytes. A record signed by anything else, the release key included,
   is refused;
2. it parses as a canonical key record;
3. it does not name the root key itself as the release key;
4. its epoch is **above** the installation's epoch. A record with the same
   or a lower epoch is ignored: an old record never brings back the key it
   named, and a revocation is never undone by the record before it.

Among the records of one check that pass, the highest epoch wins. The
installation then stores the record itself with its signature (section 8,
"The key record"; never the bare key), and starts a new sequence line
(sequence 0, no manifest). This is written before anything else in the
check is evaluated. At every later check the stored record is verified
again with the compiled-in root key before it decides anything.
From then on:

- after a **replace**, manifests are verified with the new key only. What
  the earlier key signed, before or after, with any sequence number, fails
  step 3;
- after a **revoke**, every check ends with `ReleaseKeyRevoked` and nothing
  is accepted, until a record with a higher epoch names a key.

The new sequence line matters: a thief of a release key can sign a manifest
with the highest possible sequence number, and wallets that see it could
never accept anything from that key again. A rotation gives them a line that
starts at 1.

A build made after a rotation carries the new key and the record
(section 12). Its installation starts at that epoch, with a new sequence
line, whatever an earlier build left in `update-state`. If `update-state`
was written at a higher epoch than the running build has and holds
`key builtin` (a later build ran there before), the running build cannot
know that key and every check ends with `NewerInstallationRecord`: it does
not guess.

**What this gives, and what it does not.**

- A **stolen release key** can be retired without a new trust root being
  distributed out of band: the owner signs a revoke or replace record with
  the root key and publishes it at both sources. Every wallet that receives
  the record stops trusting the stolen key at its next check.
- A wallet that is **kept from receiving the record** keeps trusting the old
  key. A thief who holds the release key **and** controls every path of a
  wallet to the sources can still ship code to that wallet. There is no
  expiry of the release key itself that would end this; the staleness
  warning does not appear either if the thief keeps issuing manifests. What
  limits it: the thief has to block or replace both sources for each victim,
  and every build made after the rotation carries the new epoch.
- A **lost release key** is replaced the same way (a replace record); nothing
  is lost.
- A **lost root key** means the release key can never be replaced or revoked
  for existing installations. Updates keep working with the release key.
  Changing the root key needs a new build that users install by hand.
- A **stolen root key** is not recoverable by any record: its holder can
  replace the release key. The owner then tells users through every channel
  to turn automatic updates off, and publishes a new version with new keys
  that users install by hand, built from source or downloaded and checked
  against fingerprints and checksums published through several independent
  channels. This document does not pretend there is another way. It is the
  reason the root key is kept offline and used so rarely.
- There is one root key and one holder. No threshold of several holders is
  implemented.

## 14. The secret key file and the signing log

**The secret key file.** `qubiqoin-release keygen` never writes a seed in the
clear. The file is one line of 448 lower-case hexadecimal digits and a line
feed, which encode these 224 bytes:

| Offset | Size | Field | Value |
|---|---|---|---|
| 0 | 8 | `magic` | ASCII `QBQSKENC` (`51 42 51 53 4b 45 4e 43`) |
| 8 | 1 | `format` | 1 |
| 9 | 1 | `class` | 1 production, 2 TEST |
| 10 | 1 | `role` | 1 release key, 2 root key |
| 11 | 1 | `kdf` | 1: Argon2id, version 0x13 |
| 12 | 4 | `memory` | `u32` little-endian, KiB |
| 16 | 4 | `passes` | `u32` little-endian |
| 20 | 4 | `lanes` | `u32` little-endian |
| 24 | 32 | `salt` | random |
| 56 | 24 | `nonce` | random |
| 80 | 144 | `sealed` | XChaCha20-Poly1305: 128 bytes of ciphertext of the seed, then the 16-byte tag |

- The encryption key is the 32-byte output of Argon2id (RFC 9106, version
  0x13, no secret, no associated data) over the passphrase with `salt`,
  `memory`, `passes` and `lanes`. The passphrase is the bytes that were
  typed, without the line end and without any normalisation.
- The seed is encrypted with XChaCha20-Poly1305 under that key and `nonce`.
  The associated data is bytes 0..80 of the file, so class, role, cost, salt
  and nonce cannot be changed without the tag failing. A wrong passphrase and
  a changed file give the same error.
- Production files are written with 1048576 KiB (1 GiB), 3 passes, 4 lanes.
  A production file with less than 262144 KiB or fewer than 3 passes is
  refused before any work is done, and so is any file that asks for more than
  4 GiB, 16 passes or 16 lanes. TEST files are written with 8192 KiB, 1 pass,
  1 lane.
- The passphrase of a **production** file is typed on the terminal, without
  echo, and comes from nowhere else: the tool has no option and reads no
  environment variable or file for it, and if standard input is not a
  terminal it refuses. A new passphrase is typed twice and has at least 16
  characters. Passphrase, derived key and seed are held in buffers that are
  overwritten when they are dropped.
- A **TEST** file (`keygen --test-only`) may take its passphrase as one line
  of standard input, so that automatic tests can run the tool. The tool
  refuses to sign a mainnet manifest with it.
- The role keeps the keys apart in use: `sign` refuses a root key file,
  `rotate` and `revoke` refuse a release key file.
- The file is created readable by its owner only (Unix mode 0600; on Windows
  a protected access list with one entry for the owner) and never over an
  existing file. `keygen` refuses to run if either output file exists, before
  it asks for anything. Before the file is written the tool opens its own
  output with the passphrase and compares the key.
- The file says nothing about which key it holds. `check-key` opens it and
  compares the key with a public key file.
- The old format (the bare seed as 256 hexadecimal digits) is not read from a
  file. It is still what `--secret -` and `--root-secret -` read from
  standard input: the way in for a key that is kept on an offline medium or
  device and is never stored on the signing machine.

Test vector (`keyfile::tests::the_layout_is_the_documented_one`): seed 128
bytes of `54`; passphrase `TEST-ONLY passphrase, public` (28 bytes); TEST
class, root role, 8192 KiB, 1 pass, 1 lane; salt 32 bytes of `07`; nonce 24
bytes of `09`. The Argon2id output is

```text
c6d5e8a1a9c8ff430fac413b31e20807627c8a4fc09c678dccc98828c6076bd3
```

and the file is this one line (shown in seven pieces), followed by a line
feed:

```text
514251534b454e43010202010020000001000000010000000707070707070707
0707070707070707070707070707070707070707070707070909090909090909
09090909090909090909090909090909dbeeb3edfa2a5bebb59675ed5f91ee5c
940b5d81c615599ce105c608d5954de4fcd33d47015e4b04298e168816e70ad4
b4036958fcee96d6933d7a31a4a3a2acfc8d41ef5122ffabd0baee701a475376
a23bb7b1baffb7bcd08661ffb1f5d2a6a2853aabf896e448cc89f8da8123f4cb
4e58f6699983e930a48ed4520d20078e4371d7d481e16dd25d2bce3cb0b2cf9d
```

**The signing log.** The tool keeps, for each key, a text file of what the
key has signed: `<secret key file>.signing-log` next to the key file, or the
file given with `--log` (required when the key comes from standard input).
It holds nothing secret.

```text
qubiqoin-signing-log 1
manifest testnet 7 <manifest sha3-256> 1800000000 1.2.3 windows-x64-setup,linux-x64-tar
key-record 1 <record sha3-256> 1800000000 replace <fingerprint of the new key>
key-record 2 <record sha3-256> 1800000000 revoke -
```

Before `sign` asks for a passphrase it reads the log and refuses a manifest
whose sequence number is not above the last one signed for the manifest's
network, unless exactly that manifest is already in the log (signing it again
adds no line). `rotate` and `revoke` apply the same rule to the epoch. The
new line is written, and flushed, after the signature was made and verified
and before the signature file is written, so a signature never exists
without its line. A log that cannot be read as it was written stops the tool.
The sequence rule is per network across both channels. `sign` warns when a
manifest has no file for a platform that the last manifest of the same
network and channel had, when its issue time is more than a day from
the clock, and when it is already expired.

## 15. The Windows installer

`qubiqoin-setup` is what the `windows-x64-setup` asset is.

- Product name `QUBIQOIN Wallet`. Per-user, no administrator rights.
- Default folder `%LOCALAPPDATA%\Programs\QUBIQOIN`. A chosen folder that is
  not empty and not an existing installation gets a `QUBIQOIN Wallet`
  subfolder, so a drive or a documents folder is never treated as the
  program's own.
- The install folder gets an access list of its own, whatever the folder
  above it allows: nothing inherited, and full access, inherited by
  everything inside, for the owner of the folder (the installing account),
  the system and administrators (`icacls /inheritance:r /grant:r`). Other
  accounts of the computer cannot replace the programs. If the access list
  cannot be set (a drive without access lists), the install goes on and says
  so in its result.
- Data folder `%APPDATA%\QUBIQOIN` (wallets, chain data). The installer never
  writes to it and the uninstaller never removes it. Installing into it,
  below it or above it is refused.
- Start Menu folder `QUBIQOIN Wallet` with the wallet and uninstall
  shortcuts, a desktop shortcut, and an uninstall entry under
  `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\QUBIQOINWallet`.
- Every installed file is listed in `installed-files.txt` in the install
  folder.
- Unattended mode: `--silent [--dir PATH] [--no-shortcuts] [--launch]` and
  `--silent --uninstall [--dir PATH]`. Exit status 0 done, 1 failed, 2 wrong
  arguments or a build without payload. The result is written to
  `%TEMP%\qubiqoin-setup.log` (or `--log FILE`): one line `ok <folder>` or
  `error <reason>`, then one line `note <text>` for each thing that did not
  stop the work.
- The programs are a zip embedded at packaging time
  (`QUBIQOIN_SETUP_PAYLOAD`). A build without it says so and exits with
  status 2 without changing anything. A build with it must be linked with
  the static C runtime, or the build fails.
- The payload is checked completely before anything is written. It is
  refused as a whole if any entry has an absolute path, a drive letter, a
  backslash, a `.` or `..` component, a character outside printable ASCII, a
  Windows device name, is a symbolic link or another special file, is
  encrypted, appears twice, does not have its declared size and checksum, or
  has one of the installer's own working names (`installed-files.txt`,
  `upgrade-journal.txt`, a name that ends in `.new` or `.old-<digits>`).
  Nothing is written through a link or junction that already exists inside
  the install folder.

**Installing over an existing installation.** An upgrade does not replace the
files one after the other. It works in two phases:

1. *Staging.* Every file of the payload (and the installer's copy of itself,
   the uninstaller) is written next to its destination as `<name>.new` and
   flushed to the disk. Nothing of the installed version changes. If
   anything fails here, the staged files are removed and the installed
   version is exactly as it was.
2. *Switch.* The journal `upgrade-journal.txt` is written and flushed: a
   header line `qubiqoin-setup-journal 1`, a line `tag <digits>`, then one
   line per file, `= <path>` for a file that replaces an installed one and
   `+ <path>` for a new one. Then, for each file, the installed file is
   renamed to `<name>.old-<tag>` and the staged one takes its name. If a
   rename fails (a file in use), every file that was switched is switched
   back, the staged files are removed and the installer reports that the
   previous version was put back. When all files are switched the journal is
   removed, and then the backups.

If the switch is cut off (power loss, a killed process), the journal is still
there. The next run of the installer, install or uninstall, finds it and
puts the previous version back before it does anything else: for a `=` line
whose backup exists, the backup takes the place of the file; for a `+` line
whose staged file is gone, the file is removed; staged files are removed.
Paths in the journal that are not plain relative paths or that lead through
a link are ignored. While `upgrade-journal.txt` exists the installation is
incomplete.

Before staging, leftovers of earlier runs next to the program's own files
(`<name>.new`, `<name>.old-<digits>`, and the same with the file's stem
instead of its name) are removed. If something under such a name cannot be
removed, the install stops before it changes anything.

What is not done: the new version is not started and checked before the
previous one is discarded, and no previous version is kept to fall back to
if the new wallet does not start. (The node on Linux and a node that
replaces itself do both: section 19.)

**Uninstalling** removes the files listed in `installed-files.txt`, the files
of the embedded payload, the icon, the leftovers named above, the journal,
the list, the shortcuts and the registry entry, and then the folder only if
it is empty. A listed path that leads through a link or junction is left
alone, and a link is never removed as if it were an emptied folder.

**How Windows loads the installer.** The DLLs a program imports are loaded
before any of its code runs. The installer is linked with
`/DEPENDENTLOADFLAG:0x800` (`LOAD_LIBRARY_SEARCH_SYSTEM32`), so the loader
looks for every imported DLL in the Windows system folder only, never in the
folder the installer was started from; at start the program sets the same
rule for everything loaded later (`SetDefaultDllDirectories`). Helper
programs (`powershell.exe`, `cmd.exe`, `ping.exe`, `icacls.exe`) are started
by their full path in the Windows system folder.

The installer does not verify a signature of its own payload: it is the file
whose hashes the signed manifest carries, and the wallet verifies it before
starting it. A user who downloads the installer by hand verifies it with
`qubiqoin-release verify --asset` or by comparing a published checksum.

## 16. Not implemented, and known limits

- A threshold of several key holders, and hardware-held keys.
- An expiry of the release key itself (a delegation that the root key would
  have to renew): see section 13 for what follows from its absence.
- Staged rollout (section 20) bounds how many installations a faulty
  release reaches before it is halted; it cannot undo an installation that
  happened before the halt arrived, and an installation that runs a halted
  release is not rolled back (it takes the corrected release). A second
  product (section 3) is defined by the format but not implemented.
- A beta manifest on the mirror: the mirror serves one `latest.manifest` per
  network, the newest stable one; a wallet on a pre-release finds newer
  pre-releases on GitHub only.
- A proxy setting for the HTTPS transport (it uses the system's settings).
  Certificates are checked against the compiled-in Mozilla roots.
- Automatic update of the desktop wallet on Linux (it has no installer
  there) and on Hive OS (Hive OS installs the miner package from the Flight
  Sheet's URL and checks it itself). The node on Linux updates from the
  `linux-x64-tar` asset (section 19); the `linux-x64-deb` and `hiveos-x64`
  assets are verified and downloaded by the library but installed by
  nothing.
- Windows code signing (Authenticode) of the installer. SmartScreen will warn
  about an unknown publisher.
- Reproducible builds: a user cannot check that a signed file was built from
  the tagged source; the signature says that the key holder published it.
- The GitHub source looks at the five newest releases only. If five or more
  newer releases carry no manifest for a wallet's network, that network's
  manifest is found through the mirror alone.
- Release tooling: `deploy/packaging/build-packages.sh` names the Linux
  archive `qubiqoin-<version>-linux-x86_64.tar.gz`, while
  `qubiqoin-release manifest` recognises `qubiqoin-<version>-linux-x64.tar.gz`
  by name (section 4). The x86_64 name is valid in a manifest; the signer
  gives its platform explicitly (`linux-x64-tar=<file>`). No
  `windows-x64-portable` archive is built yet, so a node unpacked by hand on
  Windows finds no file for its platform and installs nothing.

## 17. When programs look for a release

The wallet and the node share one rule (`qubiqoin_update::schedule`):

- The first look runs 10 seconds after the program started
  (`STARTUP_DELAY`).
- After a look that obtained signed release information (and, if there was
  a newer release to fetch, downloaded and verified its file), the next one
  runs `interval + jitter` later. `interval` is `CHECK_INTERVAL`, 15
  minutes, unless the user chose a longer one; `jitter` is drawn uniformly
  from 0 to `CHECK_JITTER`, 5 minutes, at millisecond resolution, from the
  operating system's random source, anew for every look.
- After `f` failed looks in a row (no signed manifest from any source, or a
  failed download) the delay is
  `min(interval * 2^(f-1), max(interval, MAX_RETRY_DELAY)) + jitter`, with
  `MAX_RETRY_DELAY` 4 hours: 15, 30, 60, 120, then 240 minutes with the
  default interval. A success resets `f` to 0.
- The interval is a setting: at least 15 minutes, at most 24 hours
  (`MAX_CHECK_INTERVAL`), or off. The wallet offers 15, 30, 60, 240 and 1440
  minutes and "Never by itself" (Settings, Updates; `update_check_minutes`
  in `settings.json`); the node takes `--update-interval MINUTES|off`
  (`QUBIQOIN_UPDATE_INTERVAL`). A changed interval takes effect at once: the
  next look is one new interval away, or earlier if one was due earlier.
  With looks off, the staleness warning of section 9 appears after 7 days.
- At most one look-and-download runs at a time in a program (`Gate`): the
  scheduled one, one the person started, and the start of an installer
  share it, and whoever does not get in does not wait. Two programs that
  share a state folder (a node and `qubiqoind self-update`) are kept apart
  by the lock file `update.lock`.
- On Linux the root timer (section 19) applies the same numbers with
  systemd: `OnBootSec=2min`, `OnUnitActiveSec=15min`,
  `RandomizedDelaySec=5min` (redrawn for every run), and the command skips
  runs while the back-off of earlier failures lasts (state file `backoff`).
- A look is cheap: conditional requests (section 6), a manifest of a few
  hundred bytes, and its signature of 34419 bytes only when it changed.

## 18. The desktop wallet installs by itself

With automatic updates on (the default), in a wallet that the QUBIQOIN
installer put in place and whose build has the production release key
(`install::offer`):

1. A look (section 17) that returns a verified release downloads and
   verifies its file in the background (section 10). The page says
   "Ready to install".
2. Every two seconds the wallet evaluates the **safe-moment rule**
   (`update::safe_moment`), while it holds the lock of the open wallet so
   that no operation can begin in between. Now is a safe moment only if
   all of these hold:
   - the wallet is not closing;
   - no transaction is being signed;
   - no payment or Q-ID plan waits for the person's decision;
   - no wallet operation is running (the lock of the open wallet was free);
   - nobody has clicked, pressed a key or turned the wheel in the window
     for 2 minutes (`QUIET_BEFORE_INSTALL`), or 20 seconds for a mandatory
     release (`QUIET_BEFORE_MANDATORY`).
   Mining is no obstacle: it is stopped before the installer starts and
   resumed by the new version.
3. When the moment is safe, the wallet sets its `updating` flag under that
   lock (every wallet operation that begins afterwards is refused with "The
   wallet is installing an update and restarts in a moment") and shows
   "Updating to x.y.z." on every screen, for a mandatory release "Updating
   to x.y.z now: it is a mandatory release, and a wallet that stays on
   version v falls behind the network." If the moment ends during the next
   10 seconds (`NOTICE_BEFORE_INSTALL`: the person clicks, a plan appears),
   the notice is withdrawn and the flag cleared.
4. After the 10 seconds, with the moment still safe, `install::run`: the
   file must still be where the download put it and have the signed length
   and hashes; then the miner stops (and `mining.resume_after_update` is
   set if it ran), the open wallet is saved and locked, the DNA is asked to
   stop and flushes and closes its chain database; then the file is opened
   so that nobody can change it, verified once more through that handle,
   and started with `--silent --launch --dir <install folder>`
   (section 15); the wallet closes. The installer replaces wallet, DNA and
   miner together and starts the new wallet, which starts its DNA on the
   same data, resumes mining once if it was running, and asks for the
   password again (keys never outlive the process).
5. If the installer cannot be started, the DNA is started again, mining
   resumes, the page shows the release again, and the next automatic
   attempt waits 15 minutes (`INSTALL_RETRY_AFTER`).

With automatic updates off, steps 1 to 5 run only when the person presses
"Download, verify and install" or "Install and restart", without the safe-
moment rule (the person chose the moment). A mandatory release differs only
in the shorter quiet time and the words; it is never installed when
automatic updates are off.

The DNA the wallet starts gets `--auto-update off`, and a node next to an
`installed-files.txt` never replaces itself: on Windows the wallet's
installer is the only thing that replaces the DNA.

## 19. The node installs by itself

`qubiqoind` uses the same library, sources, key, rules and schedule. It
updates from the `linux-x64-tar` asset on Linux and from
`windows-x64-portable` on Windows. From the verified archive it takes
exactly one regular file named `qubiqoind` (`qubiqoind.exe`), at the top of
the archive or in one folder, into a new folder `.qubiqoind-update-<128
random bits>` next to the program (mode 0700), and records its length and
both hashes. Before every start of that file, and before it replaces the
program, the file is verified against them again (on Windows through a
handle that forbids writing, renaming and deleting while the program
starts). The new node must pass a **trial start** before anything is
replaced: `--version` must print `qubiqoind <signed version>`, and a start
on the same network in a new scratch folder, on loopback, without seeds,
with `--auto-update off`, must print `qubiqoind ready` within 60 seconds and
stop cleanly on `stop`.

**Confirmation after the restart (audit finding QBQ-A2-2).** An answer on
the API port proves nothing by itself: any local process can bind the port
while the node restarts. The restarter arms the restart it waits for and
accepts only a proof from that process, on the local-only route
`GET /v1/node/restart-proof?challenge=<64 hex>` (answered only to a direct
loopback request without `X-Real-IP`, also in public mode, never cached):

```json
{"version": "qubiqoind/<version>", "pid": <process id>, "proof": "<64 hex>" | null}
```

- The node that restarts itself starts the new program with a one-time
  random token of 32 bytes in `QUBIQOIN_RESTART_TOKEN` (64 hexadecimal
  digits; the environment of a process is readable only by its own account
  and administrators). It accepts only an answer with the new version, the
  process id of the child it started and
  `proof = SHA3-256("QBQ-RESTART-PROOF-1" || token || challenge)` for a
  fresh random challenge of 32 bytes.
- The root updater under systemd has no secret channel into the unit (an
  `Environment=` of a unit is readable by every user through D-Bus). It
  reads the unit's `MainPID` before and after `systemctl restart`, requires
  a new, non-zero one, and accepts only an answer with the new version and
  that process id **and**, from `/proc/net/tcp`, `/proc/net/tcp6` and
  `/proc/<MainPID>/fd`, every socket listening on the API port belonging to
  that process. Where the owner of the socket cannot be read, nothing
  without a token confirms.
- On Linux the token path checks the owner of the socket as well.

**Failures.** A trial start that fails, and a restart that is not confirmed
within 180 seconds (the previous programs are put back), are failed
attempts of that manifest, recorded in `failed-version`
(`qubiqoin-failed-version 2`, then `version`, `manifest` (its SHA3-256),
`failures` and `last`, one per line). The manifest is tried again one hour
after the first failure and six hours after the second; after the third it
is held for seven days. A newer signed manifest, a re-issue of the same
version included, ends the hold at once, and so does a successful
installation. A mandatory release is never held for longer than six hours.
The one-line file of earlier builds reads as one failure long ago. The
download failing is not an attempt (the schedule's back-off applies).

`--auto-update` (`QUBIQOIN_AUTO_UPDATE`): `install` (default), `notify`
(check and log only), `off`. Three kinds of installation:

- **Linux, from the .deb or from `deploy/server/04-node.sh`.** The program
  (`/usr/bin/qubiqoind` or `/usr/local/bin/qubiqoind`) belongs to root and
  the node runs as the unprivileged `qubiqoin`, which gets no write access to
  it; the node logs that it cannot replace its own program and does not
  look. The root-owned `qubiqoin-update.timer` (enabled by the package's
  postinst and by `04-node.sh`) starts `qubiqoin-update.service`, which runs
  `qubiqoind self-update --service qubiqoind.service --miner-service
  qubiqoin-miner.service` with `STATE_DIRECTORY=/var/lib/qubiqoin-update`
  and the settings of `/etc/qubiqoin/qubiqoind.env`. It replaces
  `qubiqoind`, and `qubiqoin-miner` from the same archive if it is
  installed, atomically (a second name `<name>.previous` for the current
  program, then a rename of the new one over it); restarts the node service
  if it was running and waits up to 180 seconds for the confirmation above
  on the node's API (`--rpc` of `QUBIQOIN_EXTRA_ARGS`, else the network's
  default); if it does not come, it renames the
  previous programs back, restarts the service and exits with status 1;
  otherwise it restarts a running miner service. Exit status 0: nothing to
  do, or installed; 1: the installation failed. The service runs with
  `ProtectSystem=strict` and write access to `/usr/bin`, `/usr/local/bin`
  and its state folder only.
- **A program the node may replace** (its folder is writable by the account
  it runs under, and it is not part of a wallet installation). A thread of
  the node looks, downloads, extracts and runs the trial start. Then the
  node stops cleanly: P2P, API, the chain database flushed and closed, the
  data folder unlocked. It replaces its program the same way and then:
  under systemd (`INVOCATION_ID` is set), exits with status 75
  (`UPDATE_RESTART_EXIT`), on which `qubiqoind.service` restarts it
  (`RestartForceExitStatus=75`, `SuccessExitStatus=75`); otherwise it
  starts the new program with its own arguments and a one-time token, waits
  up to 180 seconds for the confirmation above, and ends with status 0; if
  it does not come, it stops the new program, renames the previous
  program back and starts the node again in-process in the version it was.
- **Part of the desktop wallet on Windows**: section 18.

A mandatory release is installed by the node like any other (as soon as its
rollout reaches the node, it is verified and has passed its trial start);
its log lines say that it is mandatory and why. `--update-first`
(`QUBIQOIN_UPDATE_FIRST=1`, read by the node and by `qubiqoind self-update`)
puts the node at the first step of every staged rollout, for the project's
own nodes (section 20).

The previous programs stay as `<name>.previous` until the next update, for
an operator who wants to go back by hand.

## 20. Staged rollout

A signed release used to reach every installation with automatic updates
within the 15 to 20 minutes of one check (section 17), so one release
mistake that the trial start cannot see (a consensus difference, a crash
at a later block, a leak) would reach the whole network before anybody
could act (audit finding QBQ-A2-1). A format-4 manifest says which share of
the installations may install it when.

**The bucket.** Each installation has an identifier of 32 random bytes,
made on its first check that needs it and kept in
`update-state.installation-id` (`qubiqoin-installation-id 1`, a line feed,
64 lower-case hexadecimal digits, a line feed) next to the update record of
section 8. It never leaves the computer: no request carries it or anything
derived from it. A missing or damaged file is replaced by a new identifier,
which only moves the installation to another place in later rollouts. For
a release of `version` on `network` its bucket is

```text
h      = SHA3-256("QBQ-ROLLOUT-BUCKET-1" || id (32 bytes) || network id (1 byte)
                  || len(version) (1 byte) || version text)
bucket = floor(u64_le(h[0..8]) * 10000 / 2^64)          (0..=9999)
```

so that the first installations are a different random set for every
release. Vector (test `rollout::tests::the_bucket_is_the_documented_hash`):
id 32 bytes of `42`, mainnet, version `1.2.3`: `h[0..8]` =
`79cbbe263808f44a`, bucket 2927.

**When an installation may install.** Let `t = max(clock, newest-created,
created)`, the time of section 9 with the manifest's own issue time as a
further lower bound (a clock that is behind can delay an installation at
most until the next re-issue, never for ever). For a staged rollout the
share at `t` is the `share` of the last step with
`rollout_start + offset <= t`, or 0 before the first step. The installation
may install when `bucket < share`; it learns when: at `rollout_start +
offset` of the first step whose share is above its bucket, or never under
this manifest if no step is (a rollout held at a share). Until then step 10
of section 7 reports the release as deferred: the wallet shows "QUBIQOIN
x.y.z is being released in stages" with the time, offers no installation and
downloads nothing; the node logs it. A format-3 manifest admits everybody
from `created` on, and a schedule whose share is 10000 at `t` admits
everybody without reading the identifier. The identifier is not needed
before then.

**Defaults.** `qubiqoin-release manifest` writes, unless told otherwise
(`--rollout default`), with `rollout_start` the issue time:

| Release | Steps (time after the start: share) | Everybody after |
|---|---|---|
| not mandatory | 0: 1 %, 1 h: 5 %, 2 h: 10 %, 4 h: 25 %, 8 h: 50 %, 12 h: 100 % | 12 h |
| mandatory | 0: 5 %, 15 min: 10 %, 30 min: 25 %, 1 h: 50 %, 2 h: 100 % | 2 h |

With the check schedule of section 17 an installation installs at its first
check after its step, so at most 20 minutes later. A non-mandatory release
reaches about 1 % of the fleet in its first hour (test
`audit2_schedule::a_release_that_is_not_mandatory_reaches_at_most_a_tenth_of_the_fleet_in_its_first_hour`),
everybody within 12 h 20 min; a mandatory one about 5 % in 15 minutes,
everybody within 2 h 20 min (`every_node_still_installs_a_release_within_half_a_day`).
`--rollout immediate` (one step, 100 % at once) is the explicit way to reach
everybody at once; `--rollout 0=1,1h=10,6h=100` gives any other schedule.
The shares are those of the manifest for every installation, whether or not
the release is mandatory for it because of `min_supported`.

**The project's own nodes first.** A node started with `--update-first`
(`QUBIQOIN_UPDATE_FIRST=1`) counts as bucket 0 for every rollout, so it
installs at the first step together with the first share of the fleet. It
changes when a verified release is installed, never what is verified, and
a halted rollout stays halted for it.

**Halting a rollout.** The release key holder signs a new manifest of the
same release (same version and files) with the next sequence number and
`rollout_state` 2 (`qubiqoin-release manifest ... --halt`). Every
installation sees it at its next check, within 20 minutes:

- one that has not installed the release does not install it (step 7 of
  section 7 refuses a halted manifest before the version step; the earlier
  manifest of the release is refused by the sequence rule of section 8). A
  desktop wallet that had downloaded the file drops it at that check; the
  node stages, replaces and restarts within one check, so the window is the
  20 minutes of the check schedule;
- one that runs the release keeps running it. It is not rolled back: an
  automatic downgrade could meet data that the new version already wrote,
  and rollback protection forbids taking an older version. The check
  reports `withdrawn`; the wallet shows "The publisher halted QUBIQOIN
  x.y.z, which this wallet runs; a corrected release follows", the node logs
  a warning. It installs the corrected release (a higher version, with its
  own rollout, `--rollout immediate` if it must go fast) like any other.

A halted manifest is current release information (it counts for freshness
and for the sequence number) and expires like any manifest. **Resuming** is
a further manifest of the same release with the next sequence number and a
staged rollout; to continue where the rollout was, it keeps the original
`--rollout-start`. **Holding** at a share is a manifest whose last step is
below 100 %.
