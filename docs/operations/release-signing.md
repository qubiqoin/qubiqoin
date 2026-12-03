# Release signing: the operator's procedure

This is the step-by-step procedure for the person who holds the QUBIQOIN
release key. The format and the rules it relies on are in
`docs/spec/releases-and-upgrades.md`. Read section 1 of that document first:
the release key can ship code to every wallet that updates automatically.
Treat it like the keys of a wallet that holds everybody's money.

This document contains no secret and must never contain one. Do not paste key
material, fingerprints of secret files, passwords or tokens into it, into an
issue, into a chat or into a script.

## 0. Rules that do not bend

- The secret key is generated on the owner's own machine and never leaves the
  owner's control. Nobody else generates it, holds a copy or "keeps it safe".
- The secret key is never inside the repository, never inside a folder that
  is synchronised to a cloud service (OneDrive, Dropbox, Google Drive,
  iCloud), never in an e-mail, a chat or a password manager shared with
  anybody, and never on a build server or in CI.
  **The repository itself may be inside a synchronised folder. The secret
  must not be.**
- Only the public key (`release-keys/production.pub`) is committed.
- A sequence number is used once. It never goes down and is never reused,
  not even for a manifest that was signed and then not published.
- A release is verified before it is published, with the committed public
  key, preferably on a second machine.
- There is no emergency path with one signature and no spare key with weaker
  rules. If the key is lost, see section 8.

## 1. Build the tool

From a checkout whose commit you have reviewed:

```powershell
cargo build --release -p qubiqoin-release
```

The program is `target\release\qubiqoin-release.exe`. Every command below
exits with a non-zero status if anything is wrong; check it
(`$LASTEXITCODE` in PowerShell, `$?` in a Unix shell).

## 2. Generate the key (once, at launch)

Do this on the owner's machine, offline if possible (network cable out, Wi-Fi
off), with nobody watching the screen.

1. Choose a folder for the secret that is **outside** the repository and
   **outside** every synchronised folder, on an encrypted disk. Create it and
   make sure only your account can open it. In the commands below it is
   written `<SECRETS>`.
2. Create the folder for the public key in the repository:

   ```powershell
   New-Item -ItemType Directory release-keys
   ```

3. Generate:

   ```powershell
   qubiqoin-release keygen `
     --out-secret <SECRETS>\qubiqoin-release.secret `
     --out-public release-keys\production.pub
   ```

   The tool takes 128 bytes from the operating system's random number
   generator, tests that the new key signs and verifies, writes the secret
   file so that only its owner can read it (on Windows an access list with a
   single entry for the owner; on Unix mode 0600), writes the public file,
   and prints one line: the **fingerprint** of the public key. It prints
   nothing else. It refuses to overwrite an existing file.

4. Write the fingerprint down by hand as well. It is public. Check it:

   ```powershell
   qubiqoin-release fingerprint --public release-keys\production.pub
   ```

Never open the secret file in an editor, never print it, never `type` or
`cat` it in a terminal whose history or scrollback is kept.

## 3. Back up the secret, offline

A lost key cannot be replaced (section 8), so make backups before the first
release:

1. Copy `<SECRETS>\qubiqoin-release.secret` to at least two encrypted
   removable media (for example BitLocker To Go or VeraCrypt volumes) that
   are otherwise empty and are never plugged into another machine.
2. Store them in two different physical places that only the owner can reach.
3. Test each backup once: from the backup copy, sign a throwaway **devnet**
   manifest (section 5 with `--network devnet` and a dummy file) and verify
   it with `release-keys\production.pub` (section 6). A backup that has not
   been restored once is not a backup. Delete the throwaway manifest and
   signature afterwards and never publish them. Use a devnet sequence number
   for this, from the devnet column of your sequence log.
4. Do not keep further copies. Every copy is a place the key can be stolen
   from.

## 4. Put the public key into the build

1. Commit `release-keys/production.pub` (and nothing else from this
   procedure).
2. Rebuild the updater from clean once, because cargo does not notice a file
   that appears for the first time:

   ```powershell
   cargo clean -p qubiqoin-update
   cargo test -p qubiqoin-update
   ```

   The test `the_build_matches_the_key_file` fails if the build and the file
   disagree.
3. Publish the fingerprint where users can find it independently of the
   download: the website, the repository README, the release notes, and at
   least one channel that does not depend on the same account as the others.
4. Builds that are shipped to mainnet users are made with
   `QUBIQOIN_BUILD_NETWORK=mainnet` in the environment. Such a build fails if
   the production key is missing or if the `test-trust-root` feature is on.

## 5. Make and sign a release

Keep a **sequence log**: a plain list of every sequence number ever signed,
per network, with date, version and the SHA3-256 of the manifest. It is
public information; keep it somewhere it cannot silently be lost. The next
number is the last one plus one.

1. Build the release files and give them their conventional names (see the
   specification, section 4). Put them in one folder, here `dist`.
   For the Windows installer, the programs are embedded at build time:

   ```powershell
   $env:QUBIQOIN_SETUP_PAYLOAD = "<path>\payload.zip"
   $env:QUBIQOIN_BUILD_NETWORK = "mainnet"
   cargo build --release -p qubiqoin-setup
   ```

2. Build the manifest. All of these are required:

   ```powershell
   qubiqoin-release manifest `
     --version 1.2.3 `
     --network mainnet `
     --mandatory false `
     --notes-url https://github.com/qubiqoin/qubiqoin/releases/tag/v1.2.3 `
     --min-supported 1.0.0 `
     --sequence 42 `
     --out dist\qubiqoin-mainnet.manifest `
     dist\QUBIQOIN-1.2.3-windows-x64-setup.exe `
     dist\QUBIQOIN-1.2.3-windows-x64-portable.zip `
     dist\qubiqoin_1.2.3_amd64.deb `
     dist\qubiqoin-1.2.3-linux-x64.tar.gz `
     dist\qubiqoin-1.2.3-hiveos-x64.tar.gz
   ```

   A file with another name is given as `PLATFORM=FILE`. The tool prints
   every field and every hash. **Read them.** In particular: the network, the
   version, the sequence number, and `mandatory`. Set `--mandatory true` only
   for a release that old wallets really cannot do without; it puts a
   persistent warning into every wallet with automatic updates off.
   Include a file for every platform you support in every manifest: a wallet
   takes the highest sequence number it is offered, and a manifest without a
   file for its platform gives it nothing.

3. Sign. Connect the medium with the secret only for this step.

   ```powershell
   qubiqoin-release sign `
     --secret <SECRETS>\qubiqoin-release.secret `
     --manifest dist\qubiqoin-mainnet.manifest `
     --out dist\qubiqoin-mainnet.manifest.sig
   ```

   `--secret -` reads the hexadecimal seed from standard input instead, so
   that it never has to be stored on the signing machine. The tool refuses to
   sign anything that is not a canonical manifest, verifies its own signature
   before writing it, and prints the fingerprint of the key it used. The
   signature file is 34419 bytes.

4. Add the line to the sequence log.

## 6. Verify before publishing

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
name, length, SHA-256 and SHA3-256. If anything fails, do not publish; find
out why.

Then install the release on a clean machine from exactly these files and
start the wallet.

Optionally, for people who compare checksums by eye:

```powershell
qubiqoin-release sums dist
```

This writes `dist\SHA256SUMS`. It is not signed and the wallet never reads
it.

## 7. Publish

Upload the release files first and the manifest and signature **last**, so
that no wallet ever sees a manifest whose files are not there yet.

GitHub, repository `qubiqoin/qubiqoin`, tag `v1.2.3` (exactly `v` and the
version):

- the release files, under exactly the names in the manifest;
- `qubiqoin-mainnet.manifest` and `qubiqoin-mainnet.manifest.sig`.

Mirror `updates.qubiqoin.org`:

- `/mainnet/1.2.3/<each release file>`;
- then `/mainnet/latest.manifest` and `/mainnet/latest.manifest.sig`
  (copies of the two files above).

Use `testnet` or `devnet` in the file names and paths for those networks; a
manifest is valid for one network only.

After publishing, fetch the manifest and signature back from both places and
run section 6 on what you downloaded. Check with a wallet of the previous
version that it finds the release.

If a published release is faulty: do not delete or replace files under the
same sequence number. Build the fix (or the previous good version under a new
version number), make a manifest with the **next** sequence number, sign,
verify, publish. Wallets that see the new manifest never take the old one.

## 8. If the key is lost or stolen

**Lost** (all copies gone): nobody can sign a release that existing wallets
accept. Automatic update stops for every existing installation, for good.
Generate a new key (section 2), put it into the build, and publish a new
version that users must install by hand, built from source or downloaded and
checked against a fingerprint and checksums that you publish through several
independent channels. Say this openly; there is no technical way around it.

**Stolen or possibly copied**: assume the thief can ship code to every wallet
that updates automatically. Immediately tell users through every channel to
turn automatic updates off and not to install anything until they hear
otherwise from several independent channels; take the sources down if you
can; then proceed as for a lost key. A key rotation would not help: whoever
holds the key can rotate it too.

Key rotation for a healthy key (introducing the next key with a statement
signed by the current one) is designed in the specification, section 12, and
is not implemented yet.

## 9. Never

- Never sign something you did not build and read the manifest of.
- Never sign on a machine you do not control, in CI, or over a remote
  session.
- Never reuse or lower a sequence number.
- Never commit, upload, e-mail or paste the secret file or its content.
- Never use a TEST key (`test-trust-root`, the seeds in the test code) for
  anything users receive. Anyone can sign with those.
