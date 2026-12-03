# Releases and upgrades

Status: describes what is implemented in `crates/qubiqoin-update` (the
library the desktop wallet uses), `apps/qubiqoin-release` (the signing tool)
and `apps/qubiqoin-setup` (the Windows installer). Where something is a design
that is not implemented yet, the section says so. Nothing here has been
independently reviewed.

Automatic update is the most security-critical part of the wallet outside
consensus: whoever can get a file accepted by the updater can run code on
every machine that updates automatically. The rules below exist so that only
the holder of the release key can do that, and so that a wallet without a
release key accepts nothing at all.

## 1. What the release key can and cannot do

The release key is one PQ-DUAL key bundle (ML-DSA-87 and SLH-DSA-SHAKE-256s)
held by the project owner.

It **can**:

- ship code to every wallet that updates automatically. A manifest signed by
  this key, with a higher version and sequence number than a wallet has seen,
  is downloaded and installed by that wallet without anybody being asked.
  Holding this key is equivalent to being able to run a program on those
  machines. That includes a program that steals wallet files or asks for the
  wallet password.
- mark a release as mandatory, which makes wallets with automatic updates
  turned off show a persistent notice.
- make a release unavailable to wallets that have already seen a later one
  (by never signing anything with a lower sequence number again; see
  section 8).

It **cannot**:

- change the consensus rules of the network, create coins, move anybody's
  coins, or decide which chain is valid. The release key has no role in
  consensus. Nodes do not check it and blocks do not mention it. A release
  can carry new node software, but a node runs new rules only because its
  operator installed that software.
- make a wallet accept a file for another network, an older or equal version,
  or a sequence number the wallet has already passed.
- do anything to a wallet whose user installs releases by hand and verifies
  them independently, other than offer it a file.
- recover from its own loss or theft (section 12).

A user who does not want to extend this trust turns automatic updates off
(`UpdatePolicy::NotifyOnly`). The wallet then only tells them a release
exists.

## 2. Key, fingerprint and signature

| Item | Definition |
|---|---|
| Public key bundle | `profile (1 byte, 0x01) \|\| ml_pk (2592 bytes) \|\| slh_pk (64 bytes)`, 2657 bytes (`qubiqoin_crypto::pqdual::KeyBundle`) |
| Public key file | The bundle in lower-case hexadecimal, 5314 digits, one line |
| Fingerprint | SHA3-256 of the 2657 bundle bytes, 64 hexadecimal digits |
| Secret key file | The 128-byte seed in hexadecimal, 256 digits, one line. Seed bytes 0..32 are the ML-DSA-87 seed, 32..128 the three SLH-DSA seeds |
| Signature | `ml_sig (4627 bytes) \|\| slh_sig (29792 bytes)`, 34419 bytes, raw |
| ML-DSA-87 context | `Qubiqoin/release/v1/ml-dsa-87` |
| SLH-DSA-SHAKE-256s context | `Qubiqoin/release/v1/slh-dsa-shake-256s` |

Both signatures are over the same message, the manifest bytes of section 3,
each under its own context string. A signature is valid only if the ML-DSA-87
component **and** the SLH-DSA-SHAKE-256s component verify
(`pqdual::verify_release`). There is no mode, flag or code path that accepts
one component. The context strings differ from those of spend authorizations
and peer identities, so a release signature can never be replayed as either,
nor the reverse.

## 3. The manifest: canonical encoding, byte by byte

The manifest is a binary record. Integers are little-endian. Text is UTF-8
with a length prefix and no terminator. There is no padding, no optional
field and no alternative encoding: for a given release there is exactly one
valid byte string, the parser accepts only that byte string, and
`encode(parse(bytes)) == bytes`.

| Offset | Size | Field | Value |
|---|---|---|---|
| 0 | 8 | `magic` | ASCII `QBQMANIF` (`51 42 51 4d 41 4e 49 46`) |
| 8 | 2 | `format_version` | `u16`, currently 1 |
| 10 | 1 + n | `project_id` | `u8` length, then the text `qubiqoin` |
| | 1 | `network` | `u8`: 1 mainnet, 2 testnet, 3 devnet |
| | 1 + n | `version` | `u8` length, then the canonical version text (section 5) |
| | 1 + n | `min_supported` | `u8` length, then a canonical version text, not newer than `version` |
| | 8 | `sequence` | `u64`, at least 1 (section 8) |
| | 8 | `created` | `u64`, Unix time in seconds, UTC |
| | 1 | `mandatory` | `u8`: 0 or 1 |
| | 2 + n | `notes_url` | `u16` length (1..=512), then an `https://` URL |
| | 1 | `asset_count` | `u8`, 1..=16 |
| | | assets | `asset_count` records, see below |

Each asset record:

| Size | Field | Value |
|---|---|---|
| 1 | `platform` | `u8`: 1 `windows-x64-setup`, 2 `windows-x64-portable`, 3 `linux-x64-deb`, 4 `linux-x64-tar`, 5 `hiveos-x64` |
| 1 + n | `name` | `u8` length (1..=128), then the exact file name |
| 8 | `length` | `u64`, exact size in bytes, 1..=536870912 (512 MiB) |
| 32 | `sha256` | SHA-256 of the file |
| 32 | `sha3_256` | SHA3-256 of the file |

Rules a manifest must satisfy to be canonical. A manifest that breaks any of
them is refused, even with a valid signature:

- total length at most 16384 bytes, and no byte after the last asset;
- `project_id` is exactly `qubiqoin`; `network`, `platform` and `mandatory`
  hold one of the listed values;
- `version` and `min_supported` are canonical version texts, and
  `min_supported <= version`;
- `sequence >= 1`;
- `notes_url` passes the URL rules of section 6;
- assets are ordered by `platform` value, strictly ascending. There is
  therefore at most one asset per platform;
- every `name` is a plain file name (section 4), contains the text of
  `version`, and no two names are equal ignoring ASCII case;
- every `length` is in range.

Example: testnet release 1.2.3, sequence 7, created 1800000000, mandatory,
one asset `qubiqoin_1.2.3_amd64.deb` of 1171 bytes whose SHA-256 is 32 bytes
of `ab` and whose SHA3-256 is 32 bytes of `54`. The manifest is these 185
bytes (test `manifest::tests::encoding_is_exactly_the_documented_bytes`):

```text
51 42 51 4d 41 4e 49 46                           magic "QBQMANIF"
01 00                                             format_version 1
08 71 75 62 69 71 6f 69 6e                        project_id "qubiqoin"
02                                                network testnet
05 31 2e 32 2e 33                                 version "1.2.3"
05 31 2e 30 2e 30                                 min_supported "1.0.0"
07 00 00 00 00 00 00 00                           sequence 7
00 d2 49 6b 00 00 00 00                           created 1800000000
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

**What is signed** is exactly the bytes of the manifest file, nothing more
and nothing less: no hash of them, no text rendering, no surrounding
envelope. The signature is published as a separate file of 34419 bytes.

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
part is offered only to a wallet that itself runs a pre-release version. A
wallet on a final release is never moved to a pre-release.

## 6. Sources

A source is a place, not an authority. Nothing a source returns is believed
until the signature over the manifest has verified against the compiled-in
key. The default list, asked in this order, every time:

1. **GitHub Releases** of the repository `qubiqoin/qubiqoin`.
   The wallet requests
   `https://api.github.com/repos/qubiqoin/qubiqoin/releases?per_page=5`.
   From the answer it takes one thing only: which releases that are not
   drafts have a tag of the exact form `v<version>` and carry both files
   `qubiqoin-<network>.manifest` and `qubiqoin-<network>.manifest.sig`. Up to
   three such releases are candidates. Their files are fetched from
   `https://github.com/qubiqoin/qubiqoin/releases/download/v<version>/<file>`,
   a URL built by the wallet from the tag; no URL from the answer is used.
2. **The project mirror**:
   `https://updates.qubiqoin.org/<network>/latest.manifest` and
   `https://updates.qubiqoin.org/<network>/latest.manifest.sig`.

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
| Signature | exactly 34419 bytes |
| Asset | exactly the signed length, itself at most 512 MiB |
| Connection set-up | 15 s |
| One list, manifest or signature request | 30 s in total |
| One asset download | 30 min in total |
| Redirects per request | 5 |

Every body is read through a reader that stops one byte past the limit; a
declared `Content-Length` is never trusted.

## 7. Verification order

For each manifest a source offers:

1. Fetch the manifest bytes (bounded) and the signature bytes (bounded). A
   failure here skips this manifest.
2. Verify both signature components over the exact manifest bytes with the
   compiled-in release key. If the build has no release key, the check ends
   before step 1 with `NoTrustRoot`. **Until this step has succeeded no byte
   of the manifest is interpreted.**
3. Parse the manifest: magic, then `format_version` (anything but 1 is
   refused without reading further), then `project_id` (anything but
   `qubiqoin` is refused), then the remaining fields and the rules of
   section 3.
4. `network` must be the wallet's network.
5. `version` must be strictly greater than the running version, and the
   pre-release policy of section 5 must allow it.
6. `sequence` must pass the rule of section 8.
7. The manifest must have an asset for the wallet's platform.

Every source is asked, whatever the earlier ones answered. Among the
manifests that pass all seven steps the one with the highest sequence number
is the result (the higher version breaks a tie, then the earlier source). A
source that is unreachable, slow, returns garbage, returns something signed
by another key or returns a validly signed older manifest therefore costs
time but cannot hide a newer release that another source has.

`check` reports why each rejected manifest was rejected, and how many
manifests carried a valid signature, so the wallet can tell "up to date" from
"could not check".

## 8. Rollback and freeze-then-replay protection

Each manifest carries a `sequence` number chosen by the operator. It
increases with every manifest the release key signs for a network and is
never reused, whatever the version numbers do.

Each installation stores the highest sequence number it has accepted,
together with the SHA3-256 of the manifest that carried it, in the file
`update-state` in the wallet's data directory:

```text
qubiqoin-update-state 1
sequence 42
manifest-sha3-256 <64 hexadecimal digits>
```

A manifest is acceptable only if its sequence number is **strictly greater**
than the stored one. There is one exception: the very manifest that was
accepted last, recognised by its hash, may be offered again. That keeps a
release available across restarts until it is installed (a failed download,
or a notice the user has not acted on). After installation the version rule
(step 5) refuses it.

"Accepted" means: passed all seven steps and was returned by `check`. The
record is raised at that moment, before any download.

The record is written atomically (temporary file, then rename) and never goes
down. A record that cannot be read is an error that stops the check; it is
not silently reset to zero.

What this gives:

- **Rollback**: an older manifest, even validly signed and even with a higher
  version text, is refused once a later one has been accepted.
- **Freeze, then replay**: if an attacker who controls the sources shows a
  wallet nothing for a while and then an old release that is still newer than
  the wallet's version, the wallet refuses it if it has ever accepted a later
  sequence number from any source.
- **Withdrawal**: a faulty release is withdrawn by publishing a new manifest
  with a higher sequence number; wallets that see the new one never take the
  old one.

What it does not give, stated plainly:

- A wallet that has never seen a later manifest cannot know one exists. If
  every source is controlled by an attacker from the start, the wallet can be
  kept on an old release, or offered any release the key ever signed that is
  newer than its version. Manifests carry a creation time but no expiry, so
  pure withholding is not detected. Two independent sources make this harder,
  not impossible.
- A fresh installation has no record. Only the version rule protects it until
  its first accepted release.
- The record is a file in the user's profile. Someone who can modify the
  user's files does not need to attack the updater.

## 9. Download

`download(release, dest_dir)`:

1. checks the signed name again (section 4);
2. creates a new directory under `dest_dir` whose name is 128 random bits.
   The directory must not exist. On Unix it is created with mode 0700; on
   Windows it inherits the access list of `dest_dir`, which should be a
   directory in the user's profile;
3. creates the file exclusively, under exactly the signed name, inside that
   directory;
4. streams the body into it, stopping one byte past the signed length, and
   requires exactly the signed length, the signed SHA-256 and the signed
   SHA3-256. One matching hash is not enough;
5. reads the file back from disk and hashes it again;
6. tries the next source if a source fails any of this; a rejected file is
   deleted.

The result (`VerifiedFile`) has a `reverify()` method that hashes the file
from disk once more. The wallet calls it immediately before it starts the
installer. The library itself never starts anything.

## 10. Mandatory releases and the user's choice

`UpdatePolicy` has two values: `Automatic` (the default) and `NotifyOnly`.

A release is mandatory for a wallet if the manifest's `mandatory` flag is set,
or if the wallet's running version is older than the manifest's
`min_supported`. Mandatory means: wallets older than this release are
expected to stop working correctly with the network, for example because of a
scheduled consensus change.

- With `Automatic`, the wallet downloads, verifies and installs the release,
  mandatory or not.
- With `NotifyOnly`, the wallet installs nothing by itself. It still checks,
  still reports that a newer version exists and whether it is mandatory, and
  for a mandatory release shows a **persistent** notice that this wallet will
  fall behind the network until it is updated. The notice stays until the
  release is installed.

The release key cannot force an installation on a wallet with `NotifyOnly`.

## 11. The trust root in a build

The release public key is compiled into the library. There is no function,
parameter, environment variable or configuration file through which the
wallet, or anything else at run time, can supply a different key.

- If `release-keys/production.pub` exists at the repository root when
  `qubiqoin-update` is built, that key is the trust root.
- If it does not exist, the library is built without a trust root:
  `updates_available()` is false, every check returns
  `UpdateError::NoTrustRoot`, and no request is made. This is the state of
  the repository until the owner generates the key at launch.
- The cargo feature `test-trust-root` replaces the trust root with a TEST key
  whose seed is a public constant in the source. It is never a default
  feature. A build with it refuses every check and every download on mainnet
  (`UpdateError::TestTrustRootOnMainnet`) before any request is made. A build
  made with `QUBIQOIN_BUILD_NETWORK=mainnet` in the environment fails to
  compile if the feature is on, and fails to compile if the production key is
  missing.

The first time the key file appears, cargo does not notice by itself: run
`cargo clean -p qubiqoin-update` once. A test
(`trust::tests::the_build_matches_the_key_file`) fails while a build and the
key file disagree.

## 12. Key rotation

**Design. Not implemented.** The first eight bytes `QBQROTAT` are reserved
for it, and the manifest parser refuses them.

A rotation statement introduces the next release key. It is signed by the
**current** key with both components, under the same context strings as a
manifest:

```text
magic             8 bytes   "QBQROTAT"
format_version    u16       1
project_id        u8 n, n bytes   "qubiqoin"
rotation_number   u64       1 for the first rotation, then +1 each time
created           u64       Unix seconds, UTC
current_key       32 bytes  fingerprint of the key that signs this statement
next_key          2657 bytes  key bundle of the next key
first_sequence    u64       manifests with this sequence number or a higher
                            one must be signed by the next key
```

A wallet that verifies a statement with its current key, whose
`current_key` is that key's fingerprint and whose `rotation_number` is one
more than the last it accepted, stores the statement, and from then on
verifies manifests with `sequence >= first_sequence` against `next_key` and
refuses the old key for them. Statements chain: a wallet that was offline for
several rotations follows them in order. A new build is compiled with the
latest key and needs no statement.

Rules that are part of the design:

- A rotation needs both components of the current key, like every other
  release signature. There is **no** emergency path with one signature, no
  second "recovery" key with weaker rules, and no way for anybody other than
  the holder of the current key to rotate.
- Rotation protects against wear and against a key that might be exposed in
  the future. It does **not** recover from a key that is already stolen: the
  thief can sign a rotation too.
- If the release key is **lost**, nobody can sign a release or a rotation
  that existing wallets accept. Automatic update stops for every existing
  installation, permanently. Users then install the next version by hand:
  built from source, or downloaded and verified out of band (for example
  against a fingerprint and checksums published through several independent
  channels). That next version carries a new key. There is no other way, and
  this document does not pretend there is.
- If the release key is **stolen**, the same applies, and in addition users
  must be told through every channel to turn automatic updates off until they
  have installed a version with a new key by hand.

Until rotation is implemented, changing the key means exactly that manual
step for every user.

## 13. The Windows installer

`qubiqoin-setup` is what the `windows-x64-setup` asset is.

- Product name `QUBIQOIN Wallet`. Per-user, no administrator rights.
- Default folder `%LOCALAPPDATA%\Programs\QUBIQOIN`. A chosen folder that is
  not empty and not an existing installation gets a `QUBIQOIN Wallet`
  subfolder, so a drive or a documents folder is never treated as the
  program's own.
- Data folder `%APPDATA%\QUBIQOIN` (wallets, chain data). The installer never
  writes to it and the uninstaller never removes it. Installing into it,
  below it or above it is refused.
- Start Menu folder `QUBIQOIN Wallet` with the wallet and uninstall
  shortcuts, a desktop shortcut, and an uninstall entry under
  `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\QUBIQOINWallet`.
- Every installed file is listed in `installed-files.txt` in the install
  folder. Uninstalling removes exactly the listed files, the shortcuts and
  the registry entry, and then the folder only if it is empty.
- Unattended mode: `--silent [--dir PATH] [--no-shortcuts] [--launch]` and
  `--silent --uninstall [--dir PATH]`. Exit status 0 done, 1 failed, 2 wrong
  arguments or a build without payload. One line is written to
  `%TEMP%\qubiqoin-setup.log` (or `--log FILE`).
- The programs are a zip embedded at packaging time
  (`QUBIQOIN_SETUP_PAYLOAD`). A build without it says so and exits with
  status 2 without changing anything.
- The payload is checked completely before anything is written. It is
  refused as a whole if any entry has an absolute path, a drive letter, a
  backslash, a `.` or `..` component, a character outside printable ASCII, a
  Windows device name, is a symbolic link or another special file, is
  encrypted, appears twice, or does not have its declared size and checksum.
  Nothing is written through a link or junction that already exists inside
  the install folder.
- Helper programs (`powershell.exe`, `cmd.exe`, `ping.exe`) are started by
  their full path in the Windows system folder, and DLLs are loaded from the
  system folder only.

The installer does not verify a signature of its own payload: it is the file
whose hashes the signed manifest carries, and the wallet verifies it before
starting it. A user who downloads the installer by hand verifies it with
`qubiqoin-release verify --asset` or by comparing a published checksum.

## 14. Not implemented

- Key rotation (section 12).
- An expiry time in manifests.
- A proxy setting for the HTTPS transport (it uses the system's settings).
- Automatic update on Linux and HiveOS: the manifest describes those assets
  and the library verifies and downloads them, but nothing installs them.
- Windows code signing (Authenticode) of the installer. SmartScreen will warn
  about an unknown publisher.
