# Update an installed wallet

If version 1.0.2 says **This is the newest release**, it has checked for an eligible signed release. A GitHub tag by itself cannot trigger an update. The wallet needs a valid manifest for its network, a matching signature and a package for its platform.

The automatic updater never offered 1.3.0. You can go directly to [QBQ 1.3.16]({{com}}/news/#release-1316), which includes [locked quote checks]({{org}}/security/#release-1312), the [earlier request restrictions]({{org}}/security/#release-1311) and [ML-DSA fixes]({{org}}/security/#release-131). You do not need to move coins or enter recovery words to install the update.

## Keep lock records through an update

If you have an active Mainnet lock, keep the encrypted `.qbqlock` file and both transaction IDs. For a QBQ lock, keep the complete descriptor and owner key path too.

Windows 1.3.16 blocks new market deposits and imports earlier return files. Keep any backup made in 1.3.15. Older wallets may reject records containing the `owner_path` field. After restarting, select the original wallet, unlock it and check **Exchanger → Locks and returns**. A QBQ return requires synchronized Full DNA. Follow the [recovery guide]({{doc:visual-backup}}) if the record is missing.

An update cannot shorten a lock or create a signed return for an earlier output you listed manually. Use the original contract and recovery software for those outputs.

## If Windows 1.3.3 stays on the loading screen

1. Close the wallet. Leave the wallet data folder intact.
2. Download the [Windows installer]({{org}}/download/) and [verify the file]({{doc:rel-verify}}). Run it over the existing installation. If you use a portable wallet, download and verify the portable ZIP and extract it into a fresh folder.
3. Start QBQ and unlock your existing wallet. You can skip the steps below for checking updates inside the app.

{{visual:updates}}

## On a Windows installation

1. Confirm you have a usable offline [backup]({{doc:visual-backup}}). Keep the computer connected to power. Finish any open payment review or signing operation.
2. Open **Settings → Updates**. Leave **Automatic updates** enabled for an automatic installation. Use **Check now** for an immediate check. The default schedule checks about every 15 minutes, with up to five additional minutes of random delay.
3. If a newer version is available, the wallet reads the package size and digests from the verified manifest. Let it finish downloading. It checks the file before handing it to Setup.
4. Leave the window idle for two minutes. For an optional update, clicks, scrolling and keystrokes reset that timer. The wallet shows an update notice for ten seconds and checks again that it can close safely. After the restart, check the version under **About**, then verify the selected network and wallet.

Turning automatic installation off lets you review the offered version first. A portable Windows ZIP has no Setup receipt. For a portable installation, extract the verified archive to a fresh folder and keep your wallet data intact. Linux packages and the unpacked Chrome extension also need a separate installation step. Never merge a development profile into a mainnet wallet.

## If the message does not change

Compare the version with [the stable downloads]({{org}}/download/). If your wallet is behind, check the date and time, network access and the result shown for each source. A cached mirror can take time to refresh. Retry after the next check. If an error remains, record the exact version, network and error text with personal details removed.

**Stop on a signature or digest failure.** Keep the current installation. Do not disable checks, delete the saved release sequence or enter recovery words into an installer. Use [manual verification]({{doc:rel-verify}}) before replacing a file yourself.
