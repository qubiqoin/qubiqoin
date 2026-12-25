# Verifying a download by hand

For Windows, Linux and Hive OS packages you download yourself, check the release key, the manifest and the file in that order. The Windows updater performs these checks automatically.

For the [standalone Android APK]({{org}}/download/#android), follow the [Android verification guide]({{repo}}/tree/v1.3.2/integrations/android#verify-and-upgrade). Compare the APK’s SHA-256 checksum and verify the signing certificate before installing. The desktop manifest cannot authenticate the APK.

For [Chrome]({{org}}/chrome/), compare the SHA-256 hash of the downloaded ZIP with the published value before extraction. The desktop manifest excludes the extension. Chrome updates require a new verified ZIP.

## Before anything else

{{#prelaunch}}**No release has been published, and the production release key does not exist yet.** There is nothing to download and nothing to verify today. If someone offers you a "QUBIQOIN wallet" now, it is not from this project. This page describes the procedure so that it is known before the first release.{{/prelaunch}}{{#launched}}The current release is listed on the download page.{{/launched}}

Use the [download page]({{org}}/download/) on qubiqoin.org. Its Windows, Linux and Hive OS packages come from the signed release manifest.

## Check 1: the key

The release public key is a file in the repository, and its fingerprint is a short value that identifies it. Everything else depends on having the right key, so compare the fingerprint through more than one channel:

- the repository on GitHub;
- this site;
- a copy you or someone you trust recorded earlier.

A single web page is one channel. An attacker who can change the file you download can often change the page that tells you its fingerprint. Two independent channels that agree are much harder to fake.

## Check 2: the manifest

Verify the signature of the manifest with the project's release tool. The tool refuses to continue if the public key's fingerprint is not the one you expect, checks both signature components over the exact bytes of the manifest, and only then reads it.

The operator's procedure shows the command, with example file names:

{{include:docs/operations/release-signing.md#5. Verify before publishing}}

For a user the same command applies, with the manifest and signature files from the download page and the file you downloaded as the asset.

It must print `OK:` for the signature and for every file, and end with status 0. If it prints anything else, do not install.

## Check 3: the file

The same command checks each file you name against the manifest: exact name, length, SHA-256 and SHA3-256. All four must match.

If you cannot run the tool, you can compare checksums by eye. That is weaker, because it trusts whatever shows you the expected checksum:

| System | Command for SHA-256 |
|---|---|
| Windows, PowerShell | `Get-FileHash .\file -Algorithm SHA256` |
| Linux | `sha256sum file` |

Compare every character with the checksum on the download page. A checksum copied from the same server as the file protects against a broken download. It does not protect against an attacker who controls that server.

## Where the tool comes from

The release tool is part of the repository and is built from source. See [building from source]({{doc:dev-build}}). Building the verifier yourself is the point: a verifier downloaded from the same place as the file it checks proves little.

## What a successful verification tells you

- The files are exactly the ones the holder of the release key signed.
- Nobody changed them on the way.

## What it does not tell you

- That the software is free of bugs. The project is internally reviewed, not independently audited.
- That the release key is still under the project's control. See [what the release key can and cannot do]({{doc:rel-key}}).
- That your computer is clean. Malware that is already there can change what you see.

## Signs that something is wrong

- A download link that is not on the download page of qubiqoin.org.
- A "new version" announced by a message, an advertisement or a stranger.
- A file for macOS or iOS, or a desktop wallet for Linux. None of those is released.
- A checksum that differs in even one character.
- A site that looks like this one at a slightly different address.
- Anyone asking for your recovery phrase "to verify your wallet".

Stop, and check through a second channel. Losing an hour is cheap.

## After installing

The wallet shows its version. From then on the updater performs these checks itself for every update, in the order described on [how updates are verified]({{doc:rel}}).

## Related

- [The release manifest format]({{doc:rel-manifest}})
- [How to report, and never share your phrase]({{doc:sec-report}})
