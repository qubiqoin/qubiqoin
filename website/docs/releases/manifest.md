# The release manifest format

The manifest is the one file a release is built around. It is binary, it has exactly one valid encoding, and its parser accepts only that encoding. This page describes it for people who want to check a release without the project's tools, or write their own verifier.

## Why binary and canonical

A signature covers bytes. If the same release could be written as two different byte strings, an attacker could look for a second encoding that a parser reads differently from what the signer meant. Text formats such as JSON have many equivalent forms: key order, white space, number formats, escapes.

So the manifest has one encoding. Fields come in a fixed order, integers have a fixed width and strings carry their length. The parser rejects anything else, and re-encoding a parsed manifest gives back the same bytes.

## The encoding, byte by byte

{{include:docs/spec/releases-and-upgrades.md#3. The manifest: canonical encoding, byte by byte}}

## Asset names

{{include:docs/spec/releases-and-upgrades.md#4. Asset names}}

## Versions

{{include:docs/spec/releases-and-upgrades.md#5. Versions}}

## What a manifest tells a wallet

| Field | Used for |
|---|---|
| Magic and format version | Recognising a manifest, and refusing a format the wallet does not know |
| Project id | Refusing a manifest of another project signed by mistake or by trick |
| Network | A release is for mainnet, testnet or devnet, never for "any" |
| Version | Must be strictly newer than the running one |
| Sequence | Rollback protection: only ever rises |
| Mandatory flag and minimum supported version | Whether older wallets are expected to stop working correctly |
| Assets | For each file: name, length, SHA-256, SHA3-256 |

## What it does not contain

- **No signature.** The signature is a separate file next to the manifest, so that the signed bytes are exactly the manifest's bytes.
- **No executable content, scripts or instructions** beyond the fields above.
- **No key.** The key that verifies it is in the software that reads it.

## The signature file

Both components sign the exact bytes of the manifest under context strings of their own, different from those of a spend. A release signature can therefore never be presented as an authorization to move coins, and the other way round. See [the domain tag registry]({{doc:tags}}).

## How this site uses it

The [download page]({{org}}/download/) lists Windows, Linux and Hive OS packages from the mainnet manifest. The build verifies the manifest's signature with the project's release tool before it reads a single field and stops if verification fails. Without a manifest, the page omits those packages. The [Android APK]({{org}}/download/#android) has its own signing certificate and SHA-256 checksum.

## Checking a manifest yourself

1. Get the manifest and its signature file.
2. Verify the signature against the release key's fingerprint. See [verifying a download by hand]({{doc:rel-verify}}).
3. Only then read the fields.
4. Check the file you downloaded against the length and both checksums of its asset entry.

## Related

- [How updates are verified]({{doc:rel}})
- [Releases and upgrades specification]({{doc:spec-releases}})
