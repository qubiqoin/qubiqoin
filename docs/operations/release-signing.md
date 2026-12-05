# Release signing: the operator's procedure

This is the step-by-step procedure for the person who holds the QUBIQOIN
release key. The format and the rules it relies on are in
`docs/spec/releases-and-upgrades.md`. Read section 1 of that document first:
the release key can ship code to every wallet that updates automatically.
Treat it like the keys of a wallet that holds everybody's money.

How the keys are made, where they are kept, how a backup is checked, and how
the release key is replaced or revoked is a document of its own:
`docs/operations/key-ceremony.md`. This document is about making a release
with keys that exist.

This document contains no secret and must never contain one. Do not paste key
material, passphrases, passwords or tokens into it, into an issue, into a
chat or into a script.

## 0. Rules that do not bend

- The secret keys are generated on the owner's own machine and never leave
  the owner's control. Nobody else generates them, holds a copy or "keeps
  them safe".
- A secret key is never on a disk in the clear. The tool writes it encrypted
  under a passphrase, and the passphrase is typed on the terminal, each time
  the key is used. It is never given as an argument, in an environment
  variable, in a file or through a pipe, and it is never written down next
  to the key file.
- The key files, encrypted as they are, are never inside the repository,
  never inside a folder that is synchronised to a cloud service (OneDrive,
  Dropbox, Google Drive, iCloud), never in an e-mail, a chat or a password
  manager shared with anybody, and never on a build server or in CI.
  **The repository itself may be inside a synchronised folder. The key files
  must not be.**
- Only the public keys (`release-keys/production.pub`, `release-keys/root.pub`)
  and, after a rotation, the key record are committed.
- A sequence number is used once. It never goes down and is never reused.
  The tool keeps the log and refuses a number that is not above the last one.
- A release is verified before it is published, with the committed public
  key, preferably on a second machine.
- A manifest expires. The newest release is re-issued before its manifest
  runs out (section 8), or every wallet starts to warn its user.
- There is no emergency path with one signature and no spare key with weaker
  rules. If a key is lost or stolen, see `key-ceremony.md`, sections 8 to 10.

## 1. Build the tool

From a checkout whose commit you have reviewed:

```powershell
cargo build --release --locked -p qubiqoin-release
```

The program is `target\release\qubiqoin-release.exe`. Every command below
exits with a non-zero status if anything is wrong; check it
(`$LASTEXITCODE` in PowerShell, `$?` in a Unix shell). Warnings are printed
to standard error and begin with `qubiqoin-release: warning:`; read them.

In the commands below, `<SECRETS>` is the folder that holds the key files:
`$env:USERPROFILE\QUBIQOIN-secrets\release-keys`.

## 2. Build the release files

Release files are built on a machine that serves nothing to the public: not
on the host that runs the website and the seed node
(`deploy/server/02-build-env.sh` refuses to run there). Build from the tagged
commit, with `--locked`.

1. Give the files their conventional names (the specification, section 4)
   and put them in one folder, here `dist`.
2. The Windows installer carries the programs as a payload, and a shipped
   installer is linked with the static C runtime, so that it starts on a
   machine without the Visual C++ runtime. The build fails if the payload is
   given without it:

   ```powershell
   $env:QUBIQOIN_SETUP_PAYLOAD = "<path>\payload.zip"
   $env:QUBIQOIN_BUILD_NETWORK = "mainnet"
   $env:RUSTFLAGS = "-C target-feature=+crt-static"
   cargo build --release --locked -p qubiqoin-setup
   cargo test --release --locked -p qubiqoin-setup --test loader
   ```

   The test reads the built installer and fails unless it is linked to load
   its DLLs from the Windows system folder only and without the C runtime
   DLL. Close the console afterwards, so that the three variables do not
   stay set for other builds.
3. `QUBIQOIN_BUILD_NETWORK=mainnet` makes every build that contains the
   updater fail unless `release-keys/production.pub` and
   `release-keys/root.pub` exist and the test key feature is off.

## 3. Make the manifest

All of these are required except `--lifetime-days`:

```powershell
qubiqoin-release manifest `
  --version 1.2.3 `
  --network mainnet `
  --mandatory false `
  --notes-url https://github.com/qubiqoin/qubiqoin/releases/tag/v1.2.3 `
  --min-supported 1.0.0 `
  --sequence 42 `
  --lifetime-days 30 `
  --out dist\qubiqoin-mainnet.manifest `
  dist\QUBIQOIN-1.2.3-windows-x64-setup.exe `
  dist\QUBIQOIN-1.2.3-windows-x64-portable.zip `
  dist\qubiqoin_1.2.3_amd64.deb `
  dist\qubiqoin-1.2.3-linux-x64.tar.gz `
  dist\qubiqoin-1.2.3-hiveos-x64.tar.gz
```

A file with another name is given as `PLATFORM=FILE`; its name must still
carry the version as a part of its own (`name-1.2.3.ext`). The tool prints
every field and every hash. **Read them.** In particular:

- the network, the version and `mandatory`. Set `--mandatory true` only for a
  release that old wallets really cannot do without; it puts a persistent
  warning into every wallet with automatic updates off;
- the sequence number: the last number in the signing log of this network
  plus one (`<SECRETS>\qubiqoin-release.secret.signing-log`). Numbers start
  again at 1 after the release key was replaced;
- `created` and `expires`. The manifest is issued now and wallets believe it
  for `--lifetime-days` days (1 to 90, default 30). Write the expiry date
  into your calendar: section 8;
- that there is a file for every platform you support. A wallet that sees
  this manifest never takes an older one, so a manifest without a file for a
  platform leaves the wallets of that platform with nothing. The tool warns
  when a platform of the last manifest is missing;
- `format 4` and the `rollout` lines (specification, section 20). Without
  `--rollout` the tool writes the default staged rollout from the issue
  time: 1 % at once, everybody after 12 hours, or with `--mandatory true`
  everybody after 2 hours. `--rollout immediate` reaches everybody at once;
  `--rollout 0=1,1h=10,6h=100` is any other schedule; `--rollout-start`
  moves the start. `--halt` (with the same version and files and the next
  sequence number) makes the manifest that halts the rollout of that
  release: installations that have not installed it do not install it, those
  that run it keep it. `docs/operations/mainnet-launch.md`, I.6, is the
  procedure. `sign` refuses a format-3 manifest, which every installation
  would take at once.

Do not sign a pre-release for mainnet: it would supersede the final release
for every mainnet wallet. Pre-releases are for testnet and devnet.

## 4. Sign

Connect the medium with the key file only for this step, in a console window
you opened yourself, without a pipe or a redirection.

```powershell
qubiqoin-release sign `
  --secret <SECRETS>\qubiqoin-release.secret `
  --manifest dist\qubiqoin-mainnet.manifest `
  --out dist\qubiqoin-mainnet.manifest.sig
```

The tool

1. refuses anything that is not a canonical manifest;
2. reads the signing log next to the key file and refuses a sequence number
   that is not above the last one signed for this network (signing exactly
   the same manifest again is allowed);
3. asks for the passphrase of the release key. Nothing is shown while you
   type;
4. signs, verifies its own signature, adds the line to the signing log, and
   writes the signature file (34419 bytes);
5. prints the manifest again, the fingerprint of the key it used and the
   path of the signing log.

If the passphrase is wrong, nothing is signed and nothing is logged; run the
command again.

`--secret -` reads the bare hexadecimal seed from standard input instead of
a key file, for a key that is kept on an offline medium or device and never
stored on the signing machine; then `--log FILE` names the signing log. This
is not the normal way and is not needed with the key files of
`key-ceremony.md`.

Back up the signing log with your other records after each release
(`key-ceremony.md`, section 5). It holds nothing secret.

## 5. Verify before publishing

On a second machine if you have one, with the public key from the
repository, not from the signing machine:

```powershell
qubiqoin-release verify `
  --public release-keys\production.pub `
  --expect-fingerprint <the fingerprint you published> `
  --manifest dist\qubiqoin-mainnet.manifest `
  --sig dist\qubiqoin-mainnet.manifest.sig `
  --asset dist\QUBIQOIN-1.2.3-windows-x64-setup.exe `
  --asset dist\QUBIQOIN-1.2.3-windows-x64-portable.zip `
  --asset dist\qubiqoin_1.2.3_amd64.deb `
  --asset dist\qubiqoin-1.2.3-linux-x64.tar.gz `
  --asset dist\qubiqoin-1.2.3-hiveos-x64.tar.gz
```

It must print `OK:` for the signature and for every file and exit with
status 0. It checks both signature components, and for each file its exact
name, length, SHA-256 and SHA3-256. A line that begins with `NOTE:` says that
the manifest is old, issued in the future or expired by this machine's clock;
find out why before you publish. If anything fails, do not publish.

Then install the release on a clean machine from exactly these files and
start the wallet.

Optionally, for people who compare checksums by eye:

```powershell
qubiqoin-release sums dist
```

This writes `dist\SHA256SUMS`. It is not signed and the wallet never reads
it.

## 6. Publish

Upload the release files first and the manifest and signature **last**, so
that no wallet ever sees a manifest whose files are not there yet.

GitHub, repository `qubiqoin/qubiqoin`, tag `v1.2.3` (exactly `v` and the
version):

- the release files, under exactly the names in the manifest;
- `qubiqoin-mainnet.manifest` and `qubiqoin-mainnet.manifest.sig`;
- if a key record exists (`key-ceremony.md`, section 8):
  `qubiqoin-release-key.rotation` and `qubiqoin-release-key.rotation.sig`,
  with **every** release from then on. Wallets look for the record in the
  five newest releases.

Mirror `updates.qubiqoin.org`:

- `/mainnet/1.2.3/<each release file>`;
- then `/mainnet/latest.manifest` and `/mainnet/latest.manifest.sig`
  (copies of the two files above);
- if a key record exists: `/qubiqoin-release-key.rotation` and
  `/qubiqoin-release-key.rotation.sig`, at the top of the site, not under a
  network.

Use `testnet` or `devnet` in the file names and paths for those networks; a
manifest is valid for one network only.

After publishing, fetch the manifest and signature back from both places and
run section 5 on what you downloaded. Check with a wallet of the previous
version that it finds the release.

## 7. Withdraw a faulty release

Do not delete or replace files under the same sequence number. Build the fix
(or the previous good version under a new version number), make a manifest
with the **next** sequence number, sign, verify, publish. A wallet that sees
the new manifest never takes the old one.

## 8. Re-issue before a manifest expires

Wallets believe a manifest until its `expires` time and warn their users
when they have had no current manifest for seven days. If no new release
came out, the newest one is issued again **at least ten days before its
manifest expires**:

1. Run section 3 again with the **same** files, the same version, the next
   sequence number, and no `--created` (the issue time is now).
2. Sign (section 4), verify (section 5).
3. Replace the manifest and its signature at both sources (section 6); the
   release files stay as they are.

For a wallet that already runs this version nothing changes except that it
knows its information is current. With the default lifetime of 30 days this
is a task for every third week. A shorter lifetime means a shorter time in
which a wallet can be held on an old release unnoticed, and more frequent
signing; 30 days is the balance chosen here.

If you miss it: wallets refuse the expired manifest and show "the newest
release information this wallet has received expired on ...". Nothing is
lost; re-issue and the warning goes away at each wallet's next check.

## 9. Never

- Never sign something you did not build and read the manifest of.
- Never sign on a machine you do not control, in CI, or over a remote
  session.
- Never type a passphrase into anything but the prompt of this tool, in a
  console you opened yourself.
- Never edit or delete the signing log to get a number through.
- Never commit, upload, e-mail or paste a key file, a seed or a passphrase.
- Never use a TEST key (`keygen --test-only`, the `test-trust-root` feature,
  the seeds in the test code) for anything users receive. Anyone can sign
  with the seeds in the code, and the tool refuses to sign for mainnet with a
  TEST key file.
