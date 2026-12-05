# Key ceremony: making, keeping, replacing and revoking the release keys

This is the procedure the owner follows, by hand, on the owner's Windows
machine. It needs no programming. Every command is written out; type it as
it stands, with your own values where the text says so. Do the steps in
order and do not skip one because it looks like a formality.

What the keys are and what the formats are is in
`docs/spec/releases-and-upgrades.md` (sections 1, 2, 13 and 14). How a
release is made with the keys is `docs/operations/release-signing.md`.

This document contains no secret and must never contain one. Do not write a
passphrase, a key file or anything read from a key file into it, into an
issue, into a chat, into an e-mail or into a script.

## 1. What you are making, in plain words

Two keys. Each key has a secret half, which signs, and a public half, which
everybody may know and which checks signatures.

| | Release key | Root key |
|---|---|---|
| What it signs | Every release (the manifest) | Only the statement "the release key is now this one" or "the release key is withdrawn" (a key record) |
| How often it is used | Every release, and every three weeks in between | Almost never: when the release key is replaced or revoked |
| Where its secret half lives | On this machine, encrypted, in the secrets folder; two backups offline | **Not on this machine.** On two offline media only |
| What happens if it is stolen | The thief can ship code to wallets until you revoke the key with the root key | The thief can replace the release key. Not recoverable without every user installing by hand |
| What happens if it is lost | You make a new one and introduce it with the root key. Nothing is lost | The release key can never be replaced or revoked for existing wallets. Releases still work |

The secret half of a key is never stored as it is. The tool writes it
encrypted under a **passphrase** that you choose and type. Without the
passphrase the file is useless to whoever copies it; without the file the
passphrase is useless. You need both, so you protect both, and you keep them
in different places.

Each public key has a **fingerprint**: 64 characters (digits and the letters
a to f). It is a short name for the key. The fingerprints are public. What
they are for is in section 7.

## 2. Where every file goes

`<SECRETS>` is `$env:USERPROFILE\QUBIQOIN-secrets\release-keys`. It is outside
the repository and outside OneDrive. `<REPO>` is the repository,
`$env:USERPROFILE\OneDrive\Documents\QUBIQOIN`. `A:` and `B:` stand for the two
offline media (section 5); use the drive letters Windows gives them.

| File | What it is | Where it lives | Secret? |
|---|---|---|---|
| `qubiqoin-release.secret` | Release key, secret half, encrypted | `<SECRETS>`, and a copy on each of `A:` and `B:` | Yes |
| `qubiqoin-release.secret.signing-log` | What the release key has signed | Next to the file above, in all three places | No, but keep it |
| `qubiqoin-root.secret` | Root key, secret half, encrypted | **Only** on `A:` and `B:`, in a folder `qubiqoin-root` | Yes |
| `qubiqoin-root.secret.signing-log` | What the root key has signed (created at the first rotation) | Next to the file above, on both media | No, but keep it |
| `production.pub` | Release key, public half | `<REPO>\release-keys`, committed | No |
| `root.pub` | Root key, public half | `<REPO>\release-keys`, committed | No |
| `rotation.record`, `rotation.record.sig` | Only after a rotation: the newest key record and its signature | `<REPO>\release-keys`, committed | No |
| The two passphrases | | On paper, sealed, in a place that is **not** where a medium is (section 3) | Yes |
| The two fingerprints | | On paper, in your records; published (section 7) | No |

The repository is inside OneDrive. That is fine for the repository and it is
exactly why nothing from the "Yes" rows may ever be put into it. The tool
refuses to overwrite files and the repository refuses to track files that
end in `.secret`, but do not rely on either: look at the path before you
press Enter.

## 3. Before you start

1. Choose a time when you are alone and will not be interrupted for an hour.
2. Have ready: two new, empty USB sticks (or other removable media) that
   will be used for nothing else; two envelopes; pen and paper.
3. Make sure the disk of this machine is encrypted: Settings, Privacy and
   security, Device encryption (or BitLocker) must be **On**.
4. Decide on two passphrases, a different one for each key. A good
   passphrase is six or more unrelated words that you pick with dice or
   that a password manager's word generator gives you, for example in the
   style of `maple-orbit-candle-thirsty-anvil-seven` (do not use this one).
   It must have at least 16 characters; the tool refuses less. It must not
   be a quotation, a song line, or a password you use anywhere else.
5. Write each passphrase on its own sheet of paper, by hand, with the name
   of the key it belongs to. You will type them from these sheets. At the
   end each sheet goes into an envelope (step 5.7). Do not type a passphrase
   into anything except the prompt of the tool: not into a note, not into a
   file, not into a browser.
6. Build the tool from a commit you trust. Open **Windows PowerShell** from
   the Start menu and type:

   ```powershell
   cd $env:USERPROFILE\OneDrive\Documents\QUBIQOIN
   cargo build --release --locked -p qubiqoin-release
   Set-Alias qr .\target\release\qubiqoin-release.exe
   qr --version
   ```

   The last line must print `qubiqoin-release` and a version number. In the
   rest of this document `qr` is that program. The alias lasts until you
   close the window; if you open a new one, type the `cd` and `Set-Alias`
   lines again.
7. Create the secrets folder if it does not exist, and check where it is:

   ```powershell
   New-Item -ItemType Directory -Force $env:USERPROFILE\QUBIQOIN-secrets\release-keys
   (Resolve-Path $env:USERPROFILE\QUBIQOIN-secrets\release-keys).Path
   ```

   The path that is printed must not contain `OneDrive`, `Dropbox`,
   `Google Drive` or `iCloud`. In File Explorer the folder must not show a
   cloud or a green tick next to its name. If it does, stop: the folder is
   being synchronised, and that must be turned off first.
8. Create the folder for the public keys in the repository:

   ```powershell
   New-Item -ItemType Directory -Force release-keys
   ```

9. Disconnect the machine from the network: pull the cable and turn Wi-Fi
   off. It stays disconnected until step 5.9.

## 4. Make the two keys

Keep the PowerShell window from step 3.6 open. When the tool asks for a
passphrase, nothing appears while you type; that is intended. Type it and
press Enter. It asks twice, to catch a typing mistake.

1. **The root key.** Plug in the first medium (here `A:`).

   ```powershell
   New-Item -ItemType Directory -Force A:\qubiqoin-root
   qr keygen --role root `
     --out-secret A:\qubiqoin-root\qubiqoin-root.secret `
     --out-public release-keys\root.pub
   ```

   Type the **root** passphrase twice. After a few seconds (the tool is
   deliberately slow here, and needs 1 GB of free memory) it prints one
   line: the fingerprint of the root key. Write it on paper under the
   heading "root key fingerprint".

   If it prints an error instead, nothing was written; read the message. If
   it says a file exists, a key was already made: stop and find out which,
   do not delete anything. If it says it cannot create the secret key file
   on the medium (some media refuse the access restriction the tool puts on
   the file), make the key in the secrets folder instead and move it to the
   medium at once:

   ```powershell
   qr keygen --role root `
     --out-secret $env:USERPROFILE\QUBIQOIN-secrets\release-keys\qubiqoin-root.secret `
     --out-public release-keys\root.pub
   Move-Item $env:USERPROFILE\QUBIQOIN-secrets\release-keys\qubiqoin-root.secret A:\qubiqoin-root\
   ```

   A file that was on the disk of this machine can sometimes be recovered
   after it was moved away. What protects the root key then is its
   passphrase; this is one more reason never to type that passphrase
   anywhere but at the prompt.

2. **The release key.**

   ```powershell
   qr keygen --role release `
     --out-secret $env:USERPROFILE\QUBIQOIN-secrets\release-keys\qubiqoin-release.secret `
     --out-public release-keys\production.pub
   ```

   Type the **release** passphrase twice. Write the fingerprint it prints on
   paper under the heading "release key fingerprint".

3. Check that the two fingerprints on your paper are different, and that
   the tool gives the same ones again from the public files:

   ```powershell
   qr fingerprint --public release-keys\root.pub
   qr fingerprint --public release-keys\production.pub
   ```

Never open a `.secret` file in an editor, never print it, and never show it
with `type`, `cat` or `Get-Content`. There is nothing in it for you to read.

## 5. Back up, check every copy, and take the root key off the machine

A key that exists in one place is one accident away from being lost. A
backup that was never opened is not a backup.

1. Copy the root key to the second medium. Plug in `B:` as well.

   ```powershell
   New-Item -ItemType Directory -Force B:\qubiqoin-root
   Copy-Item A:\qubiqoin-root\qubiqoin-root.secret B:\qubiqoin-root\
   ```

2. Copy the release key to both media.

   ```powershell
   New-Item -ItemType Directory -Force A:\qubiqoin-release, B:\qubiqoin-release
   Copy-Item $env:USERPROFILE\QUBIQOIN-secrets\release-keys\qubiqoin-release.secret A:\qubiqoin-release\
   Copy-Item $env:USERPROFILE\QUBIQOIN-secrets\release-keys\qubiqoin-release.secret B:\qubiqoin-release\
   ```

3. Check **each** of the five files: that it opens with its passphrase and
   holds the key it should. Run these five commands one after the other and
   type the passphrase each asks for (the root passphrase for the first two,
   the release passphrase for the other three):

   ```powershell
   qr check-key --secret A:\qubiqoin-root\qubiqoin-root.secret --public release-keys\root.pub
   qr check-key --secret B:\qubiqoin-root\qubiqoin-root.secret --public release-keys\root.pub
   qr check-key --secret A:\qubiqoin-release\qubiqoin-release.secret --public release-keys\production.pub
   qr check-key --secret B:\qubiqoin-release\qubiqoin-release.secret --public release-keys\production.pub
   qr check-key --secret $env:USERPROFILE\QUBIQOIN-secrets\release-keys\qubiqoin-release.secret --public release-keys\production.pub
   ```

   Each must print two lines that begin with `OK:`, and the fingerprint in
   the first line must be the one on your paper. `wrong passphrase, or the
   secret key file is damaged` means you mistyped (try again) or the copy is
   bad (copy it again and check again). `MISMATCH` means the file holds
   another key than the public file: stop and find out why.

4. The root key is now on the two media and nowhere else. Confirm that it is
   not on this machine:

   ```powershell
   Get-ChildItem $env:USERPROFILE -Recurse -Filter qubiqoin-root.secret -ErrorAction SilentlyContinue
   ```

   This must print nothing.

5. Remove both media safely (the "Safely Remove Hardware" icon), then pull
   them out. Label them `QUBIQOIN keys A` and `QUBIQOIN keys B` and the date.
   They are never plugged into another machine and are used for nothing
   else.

6. Store the two media in two different physical places that only you can
   reach (for example a safe at home and a bank deposit box). One fire, one
   burglary or one flood must not be able to reach both.

7. Put the sheet with the root passphrase into one envelope and the sheet
   with the release passphrase into another, seal them and write on each
   what it is. Store them in a place that is **not** one of the two places
   of the media. Whoever finds a medium must not find its passphrase with
   it. If you can, keep a second copy of each sheet in yet another place: a
   forgotten passphrase is a lost key.

8. Tell the secret scanner of the repository what the release key file
   looks like, so that the commit hooks refuse it if it ever gets into the
   repository by accident:

   ```powershell
   git config core.hooksPath .githooks
   git config --local --add qubiqoin.secretfile $env:USERPROFILE\QUBIQOIN-secrets\release-keys\qubiqoin-release.secret
   ```

9. Connect the machine to the network again.

Once a year, and after any incident with a medium, repeat step 3 for the
files on both media. A medium that fails the check is replaced by a new copy
from the other one, checked the same way.

The signing log of the release key
(`qubiqoin-release.secret.signing-log`, next to the key file in `<SECRETS>`)
comes into being at the first release and grows with every signature. It is
not secret, but it is what stops the tool from reusing a sequence number.
After every signing session, copy it to both media next to the release key
file (`Copy-Item ... -Force`). If the copy in `<SECRETS>` is ever lost, take
the newest copy from a medium before signing again, never start a new log.

## 6. Put the public keys into the software

1. Look at what is about to be committed. It must be exactly two files, both
   in `release-keys`, both ending in `.pub`:

   ```powershell
   git status --short release-keys
   ```

2. Commit them (and nothing else from this procedure):

   ```powershell
   git add release-keys\production.pub release-keys\root.pub
   git commit -m "Release keys: public halves of the release key and the root key"
   ```

   If the commit is refused with a message from `secret-scan`, do not force
   it: read which file it names.

3. Rebuild the updater from clean once, because the build does not notice a
   file that appears for the first time, and run its tests:

   ```powershell
   cargo clean -p qubiqoin-update
   cargo test --release --locked -p qubiqoin-update
   ```

   The test `the_build_matches_the_key_file` fails if the build and the two
   files disagree.

4. Builds that are shipped to mainnet users are made with
   `QUBIQOIN_BUILD_NETWORK=mainnet` in the environment
   (`release-signing.md`, section 2). Such a build fails if either public
   key is missing.

## 7. The fingerprints: what they are for and where they go

The fingerprint of a key is how anybody, you included, can tell that a copy
of the public key is the right one without comparing 5314 characters.

- **A user** who builds the wallet from source, or who wants to know that a
  wallet they were given trusts the project's keys and not somebody else's,
  compares the fingerprints the wallet shows with the published ones.
- **You** compare them every time you verify a release (`--expect-fingerprint`
  in `release-signing.md`, section 5), so that a public key file that was
  swapped on the way is noticed.
- **After a rotation** the fingerprint of the root key is what stays the
  same. It is the anchor: a new release key is believed because the root key
  with that fingerprint signed for it.

Publish both fingerprints, each with its name ("release key", "root key"),
in all of these places, so that changing them in one place is not enough:

1. the website: the download page and the security page of `qubiqoin.org`;
2. the `README.md` of the repository;
3. the notes of every release;
4. at least one channel that does not depend on the same accounts as the
   three above (a second code host, a signed post on a social account, a
   printed statement).

Keep the paper from step 4 with your records. The fingerprints are not
secret; what matters is that you can always say which ones are yours.

## 8. Replace the release key (rotation)

Do this when the release key file or its passphrase may have been exposed,
when the release key is lost, or on a schedule you set yourself (for example
every two years). If the key was **stolen**, do section 9 first, today, and
come back here when the new key is ready.

You need: this machine, the medium `A:` (the root key), the root passphrase,
and a new passphrase for the new release key, written on a new sheet.

1. Do steps 3.6 and 3.9 (build the tool, go offline). Decide the **epoch**:
   1 for the first key record ever, otherwise one more than the last line of
   `A:\qubiqoin-root\qubiqoin-root.secret.signing-log`. The tool refuses a
   wrong one.
2. Make the new release key. The old files stay where they are for now; the
   new ones get the epoch in their names (here epoch 1):

   ```powershell
   qr keygen --role release `
     --out-secret $env:USERPROFILE\QUBIQOIN-secrets\release-keys\qubiqoin-release-epoch1.secret `
     --out-public $env:USERPROFILE\QUBIQOIN-secrets\release-keys\production-epoch1.pub
   ```

   Type the new passphrase twice. Write the new fingerprint on paper.
3. If `release-keys\rotation.record` exists from an earlier rotation, move it
   and its `.sig` out of the way (the tool never overwrites):

   ```powershell
   New-Item -ItemType Directory -Force $env:USERPROFILE\QUBIQOIN-secrets\release-keys\old-records
   Move-Item release-keys\rotation.record* $env:USERPROFILE\QUBIQOIN-secrets\release-keys\old-records\
   ```

4. Plug in `A:` and sign the key record with the root key:

   ```powershell
   qr rotate `
     --root-secret A:\qubiqoin-root\qubiqoin-root.secret `
     --epoch 1 `
     --new-public $env:USERPROFILE\QUBIQOIN-secrets\release-keys\production-epoch1.pub `
     --out release-keys\rotation.record
   ```

   Type the **root** passphrase. The tool prints the record: check the epoch
   and that "release key" is the new fingerprint on your paper, and "root
   key" the root fingerprint. It wrote `release-keys\rotation.record` and
   `release-keys\rotation.record.sig`, and a line in the root key's signing
   log on `A:`.
5. Verify the record against the root public key in the repository:

   ```powershell
   qr verify-key-record `
     --root-public release-keys\root.pub `
     --expect-fingerprint <the root key fingerprint from your paper> `
     --record release-keys\rotation.record `
     --sig release-keys\rotation.record.sig
   ```

   It must print `OK:`.
6. Bring the second medium up to date: plug in `B:` and copy the root key's
   signing log to it. Then remove both media and return them to their
   places.

   ```powershell
   Copy-Item A:\qubiqoin-root\qubiqoin-root.secret.signing-log B:\qubiqoin-root\ -Force
   ```

7. Put the new public key into the repository in the place of the old one,
   and commit the three files together. A build refuses a record that does
   not name the key in `production.pub`, so the three always change in one
   commit:

   ```powershell
   Copy-Item $env:USERPROFILE\QUBIQOIN-secrets\release-keys\production-epoch1.pub release-keys\production.pub -Force
   git add release-keys\production.pub release-keys\rotation.record release-keys\rotation.record.sig
   git commit -m "Release keys: key record of epoch 1, new release key"
   cargo clean -p qubiqoin-update
   cargo test --release --locked -p qubiqoin-update
   ```

8. Back up the new release key file to both media and check all three
   copies, exactly as in steps 5.2, 5.3 and 5.7, with the new file name and
   the new passphrase. Update the secret scanner (step 5.8) with the new
   file name.
9. Connect to the network and publish, in this order:
   1. the key record, at both sources, under the names
      `qubiqoin-release-key.rotation` and `qubiqoin-release-key.rotation.sig`
      (they are copies of `rotation.record` and `rotation.record.sig`; where
      exactly is in `release-signing.md`, section 6);
   2. the current release, issued again with the **new** key: a manifest
      with sequence number **1** (a new release key starts a new line),
      signed with `--secret ...\qubiqoin-release-epoch1.secret`
      (`release-signing.md`, sections 3 to 6). Until this is published,
      wallets that have seen the record accept nothing, because the only
      manifests on offer are signed by the old key;
   3. the new release key fingerprint, in all the places of section 7, with
      the date and the epoch. The root key fingerprint does not change.
10. From now on every release is signed with the new file. Attach the key
    record to every GitHub release from now on.
11. The old release key file: if it was replaced on schedule, delete the
    copy in `<SECRETS>` and on both media once a release signed by the new
    key has reached users. If it was exposed, it does not matter what you do
    with it; it signs nothing that wallets which have the record accept.

## 9. Revoke the release key (it was stolen, and no new key is ready yet)

Use this when you have reason to believe somebody else can sign with the
release key, and you cannot do section 8 within the hour. It tells every
wallet that receives it to accept **no** update until you name a new key.

1. Do steps 3.6 and 3.9. Decide the epoch as in step 8.1.
2. Plug in `A:` and sign the revocation (here epoch 1):

   ```powershell
   qr revoke `
     --root-secret A:\qubiqoin-root\qubiqoin-root.secret `
     --epoch 1 `
     --out $env:USERPROFILE\QUBIQOIN-secrets\release-keys\revocation-epoch1.rotation
   ```

   Type the root passphrase. The tool wrote that file and the same name with
   `.sig`.
3. Verify it as in step 8.5, with those two files.
4. Copy the root key's signing log to `B:` as in step 8.6, remove the media.
5. Connect to the network and publish the two files at both sources under
   the names `qubiqoin-release-key.rotation` and
   `qubiqoin-release-key.rotation.sig`. Remove the manifests signed by the
   stolen key from both sources if you still control them.
6. Tell users through every channel what happened, and that wallets will say
   "the release key was revoked" and stay on their version until a new key is
   announced. Tell them not to install anything from a link in a message.
7. Do not build or ship anything until section 8 is done. Then do section 8
   with the next epoch (here 2). Wallets accept the new key because its
   record has a higher epoch than the revocation.

What a revocation cannot do: reach a wallet whose connection to both sources
is controlled by the thief. Such a wallet keeps trusting the stolen key until
it gets through to a source or is reinstalled. This is the limit of the
design; see the specification, section 13.

## 10. If a key is lost, or the root key is stolen

**The release key is lost** (all three copies or the passphrase). Do section
8. Nothing else is needed.

**The root key is lost** (both media, or its passphrase). Releases go on as
before; the release key can no longer be replaced or revoked for existing
wallets. Treat it as an emergency in slow motion: make a new root key and a
new release key (sections 3 to 6, which now replace both public files and
remove any `rotation.record`), and ship them in a version that users are
asked to install by hand over time, checked against the new fingerprints.
Until then, guard the release key as if it could not be replaced, because it
cannot.

**The root key is stolen** (a medium **and** its passphrase are in somebody
else's hands, or you cannot rule it out). The thief can replace the release
key for every wallet they can reach. There is no record that fixes this.
Immediately: tell users through every channel to turn automatic updates off
and to install nothing until they hear from you through several independent
channels; take the sources down if you can; make new keys (sections 3 to 6);
publish a new version that users install by hand, built from source or
downloaded and checked against fingerprints and checksums that you publish
in all the places of section 7. Say openly what happened.

**A medium is lost or stolen without its passphrase.** The file on it is
encrypted, and guessing the passphrase costs 1 GB of memory and seconds of
computing per guess; with a passphrase as in step 3.4 that is out of reach.
Still: make a new medium from the other one (check it, step 5.3), and replace
the release key on schedule soon (section 8). If the lost medium held the
root key and you have any doubt about the passphrase, treat it as stolen.

## 11. Never

- Never make a key on a machine you do not control, in CI, in a virtual
  machine somebody else runs, or over a remote session.
- Never type a passphrase anywhere but at the prompt of the tool, in a
  console window you opened yourself. The tool has no option for a
  passphrase and does not read one from a file or a pipe; anything that asks
  you to supply it that way is not this tool.
- Never copy and paste a passphrase. Windows can keep what was copied
  (clipboard history, Win+V) and send it to your other devices (clipboard
  sync). Type it from the sheet.
- Never keep a passphrase with the medium it opens, and never in a file.
- Never copy a `.secret` file to a place that is not in the table of
  section 2.
- Never use the same passphrase for both keys.
- Never plug the key media into another machine.
- Never use `keygen --test-only` for a key users depend on: it makes a TEST
  key, with a light encryption and a passphrase that scripts can supply, and
  the tool refuses to sign for mainnet with it.
