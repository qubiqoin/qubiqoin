# QUBIQOIN Mobile for Android

The default is a mainnet QBQ light wallet. The phone signs locally. It does not run a full node or download every block. This new mobile implementation has not been independently audited or published to Google Play. Use an empty wallet for testing. Never use a real recovery phrase in the emulator or test harness.

The app runs on Android 9 or newer (API 28+) on `arm64-v8a` and `x86_64`. The UI uses Kotlin and Jetpack Compose. The [native engine](engine/src/lib.rs) uses this repository’s wallet, client, consensus, crypto and swap crates. It runs inside the app process through [NativeWallet.kt](app/src/main/java/org/qubiqoin/mobile/NativeWallet.kt).

## Verify the Android release

[Download the signed Android 1.2.0 APK](https://github.com/qubiqoin/qubiqoin/releases/download/v1.2.0/QUBIQOIN-1.2.0-android.apk). This is the standalone Android package. The desktop update signature covers separate files. The Google Play upload bundle is kept separate.

| Identifier | Expected value |
| --- | --- |
| Package | `org.qubiqoin.mobile` |
| APK SHA-256 | `7e26e94e6e1bb07b18e436e6568a5d6ecfd4b9e516a94af284e63e1dc8ab9686` |
| Signing certificate SHA-256 | `0e86279ac55c8b7806df83460cddf1bbc52c9827d6c7888ffeaaa1cc1ce96029` |

Compare the APK digest before installing. Verify the certificate using the Android SDK build tools. Future standalone updates should retain this signing identity. Stop if a check fails.

```powershell
Get-FileHash .\QUBIQOIN-1.2.0-android.apk -Algorithm SHA256
& "$env:ANDROID_HOME\build-tools\36.0.0\apksigner.bat" verify --print-certs .\QUBIQOIN-1.2.0-android.apk
```

## What works

| Feature | Behavior and limits |
| --- | --- |
| Local wallet | Create one wallet per installation or restore a 24-token QUBIQOIN recovery phrase. Choose the same network as the original wallet. Recovery uses account 0 with no additional seed passphrase. |
| QBQ | Receive, generate new addresses, scan the chain, view balances and recent activity. Sign and submit ordinary QBQ transfers and multi-recipient Q-Split payments on mainnet or devnet. Check every address and fee before signing. The wallet asks for the password again. |
| Q-Pay and Q-Verify | Generate a QR payment request with an amount, expiry and optional label. Check a saved request or transaction ID against confirmed outputs retained by this wallet. Scan a QR or paste a request. |
| Q-ID | Resolve a name against a verified chain, review the destination address and share an address card. PNG export needs Android 10 or newer. Registration and name transfers are outside this build. |
| Bitcoin | A backed-up QBQ mainnet wallet derives the desktop-compatible native SegWit receiving address offline. An optional balance lookup sends that public address and the device IP to Blockstream. Its balance is a provider report. The app cannot sign or broadcast Bitcoin payments. |
| Exchange | Inspect a public desktop ticket on QBQ devnet and Bitcoin regtest. Quick Swap compares locally imported offers. Refunds displays the script deadlines. The device reconstructs both scripts. Funding, unspent status, chain time, claims and refunds require independent verification and settlement on desktop. |
| Talks | Read the public conversation. A temporary website pairing code enables posting, replying and reacting. Locking clears the local pairing session. Never post recovery words, passwords, pairing codes or swap secrets. |
| Network and Q-Alert | The globe uses mainnet observer totals and approximate country locations, including DB-IP geography. Wallet and network notifications are driven by foreground activity. There is no always-on background monitor. |

## Connect on mainnet

1. Select **Create wallet**. Mainnet is preselected. Write the 24 tokens down offline and complete the backup check. Restoring requires the original network and exact tokens.
2. Keep the app open during the first sync. It checks proof of work from genesis and scans compact filters against the addresses on the phone. The first scan can take several minutes. It locks when you leave the app. Open it again to resume.
3. The automatic endpoint is `https://api.qubiqoin.com`. To choose a different node go to **More → Settings → Light connection**. The public node can observe your IP, requested data and submitted transactions. A single node can omit data or delay a response. Use a full node you control to check an important payment independently.
4. Check the verified block height. The home screen refreshes while open. For a payment, check the final addresses, total and fee, including Q-ID resolution. Confirm with the password. Wait for inclusion in a verified block. A pending or uncertain submission should be checked in history before retrying.

The client rejects wrong-network headers, stale mainnet tips, incomplete header downloads and changed Q-ID destinations during payment. The mobile app does not settle BTC swaps. Read the [timing experiment](../../docs/swap-v2.md) before testing any contract.

## Build on Windows

Use PowerShell from the repository root. Install the JDK (17), Rust via rustup and the Windows C++ build tools for the Rust host toolchain. The repository pins the Rust version in [rust-toolchain.toml](../../rust-toolchain.toml). Install Android SDK Platform 36, Build Tools 36.0.0, Platform Tools and NDK 28.2.13676358. Set `JAVA_HOME` to your JDK and `ANDROID_HOME` to your SDK. The commands below use the default Windows SDK path.

```powershell
$env:ANDROID_HOME = Join-Path $env:LOCALAPPDATA 'Android\Sdk'
rustup target add aarch64-linux-android x86_64-linux-android
Set-Location .\integrations\android
.\engine\build.ps1
.\gradlew.bat :app:assembleDebug :app:assembleRelease :app:bundleRelease
```

[build.ps1](engine/build.ps1) compiles both targets with the standalone [engine lockfile](engine/Cargo.lock) and copies each `libqbq_android.so` to `app/src/main/jniLibs/<abi>/`. It accepts `-Sdk` and `-NdkVersion` overrides. These libraries are generated locally and ignored by Git. **Run the native build first and repeat it whenever Rust sources or dependencies change.** Gradle packages the staged libraries.

| Gradle task | Output under this directory |
| --- | --- |
| `:app:assembleDebug` | `app/build/outputs/apk/debug/app-debug.apk` |
| `:app:assembleRelease` | `app/build/outputs/apk/release/app-release-unsigned.apk` |
| `:app:bundleRelease` | `app/build/outputs/bundle/release/app-release.aab` |

The debug application ID is `org.qubiqoin.mobile.dev`. The release ID is `org.qubiqoin.mobile`. They have separate app storage. The release build has no production signing configuration. Building the APK and app bundle does not sign them with a production key or publish them. Keep signing keys and passwords out of this repository.

## Try the debug build

Use a disposable Android emulator with a supported ABI. From `integrations/android` install the debug app with a single test emulator connected.

```powershell
& "$env:ANDROID_HOME\platform-tools\adb.exe" devices
.\gradlew.bat :app:installDebug
```

1. Choose **Create wallet** and select **Devnet**. Use a unique password of at least 16 characters. The engine also checks password strength.
2. Write down all 24 recovery tokens in order, including each hyphen and two-digit suffix. Complete the backup check. A restored wallet uses the QUBIQOIN phrase format, which differs from BIP-39.
3. In **Settings**, enter a full devnet node URL. For a node listening on the emulator host at `127.0.0.1:42334`, use `http://10.0.2.2:42334` in the standard Android emulator. A physical device needs a reachable endpoint. Use HTTPS for mainnet. Keep credentials out of node URLs.
4. Select **Save and sync**. The first sync derives the address look-ahead and checks headers from genesis, which can take time. Until the first scan finishes, assume the displayed history is incomplete.
5. Receive test coins and sync again. For a payment, inspect every destination, the amount, fee and total. Q-ID payments display the resolved address. Confirm with the wallet password. A submitted transaction remains pending until a later scan sees it in a block.

## Storage and transaction checks

The encrypted `mobile.wallet` lives under Android’s private `noBackupFilesDir`. Wallet files use Argon2id with 64 MiB, three passes and parallelism four, followed by XChaCha20-Poly1305. The app disables Android backup and requests secure display protection. With optional biometrics the Android Keystore protects a wrapped copy of the wallet password. A password is still required for sending.

The wallet locks when the activity stops. A lock invalidates outstanding reviews and prevents a stale operation from restoring its session. A payment already handed to a node can still confirm. Clearing app storage or removing the app erases its local wallet and settings. A recovery phrase restores derived keys. It cannot recover local labels, unpaid requests, stored tickets or contacts with external services.

The native client checks headers, proof of work, compact filters and matched block data. It keeps a verified header file locally. A single node can still withhold data or report a stale chain. Fee estimates are node claims. The app uses a remote light client even when the chosen endpoint is on the emulator host.

Payment reviews are single-use and expire after 120 seconds. Signing requires the same native plan, an unlocked devnet wallet and a matching password. The engine rechecks invoice expiry and Q-ID targets, runs the signed transaction through consensus validation, then saves the pending transaction **before** submitting it. An explicit rejection releases the reserved inputs. If the response is lost, the wallet retains the reservation. Check the transaction ID and sync before considering another payment. An uncertain response is not evidence that the payment failed.

Each invoice gets a dedicated receiving address and leaves the ordinary receiving address unchanged. The default recovery gap is 20 consecutive unused addresses. Sync after receiving payments to extend the range. The UI stores recent public requests and imported public tickets in local app preferences. The snapshot contains up to 250 recent transactions. The wallet core prunes outputs spent more than 288 blocks ago. A missing receipt in that window is inconclusive. Expiry limits wallet submission and cannot prevent a payment sent separately to the same address.

## Tests

From `integrations/android`, run the Rust and Kotlin host checks without external accounts or a live network.

```powershell
cargo fmt --manifest-path .\engine\Cargo.toml --check
cargo clippy --manifest-path .\engine\Cargo.toml --locked --all-targets -- -D warnings
cargo test --manifest-path .\engine\Cargo.toml --locked
.\gradlew.bat :app:testDebugUnitTest
```

The default Rust tests use disposable directories and an in-memory chain. They cover encrypted creation and recovery, locking, backup gating, desktop Bitcoin address compatibility, invoice address isolation and expiry, invalid recipients, uncertain submissions and strict public swap tickets.

### End-to-end native tests

The two optional tests start isolated local processes. From the repository root build the QBQ binaries and point the harness at their release directory.

```powershell
cargo build --locked --release -p qubiqoind -p qubiqoin-miner
$env:QUBIQOIN_BIN_DIR = (Resolve-Path .\target\release).Path
$engine = '.\integrations\android\engine\Cargo.toml'
cargo test --manifest-path $engine --locked loopback_devnet_review_sign_and_confirm -- --ignored
```

The harness starts a loopback-only devnet node without seeds and a CPU test miner. It checks synchronization, a two-recipient payment, failed password authentication, pending-state persistence, single-use review enforcement and confirmation against the mined outputs.

For the Bitcoin test, replace the example path with a directory containing `bitcoind.exe` and `bitcoin-cli.exe`. The test uses a temporary Bitcoin Core regtest data directory with peer connections and DNS seeding disabled.

```powershell
$env:QBQ_REGTEST_BIN = 'C:\path\to\bitcoin\bin'
cargo test --manifest-path $engine --locked recovered_mobile_bitcoin_key_spends_only_on_isolated_regtest -- --ignored
```

The host-only fixture recovers a disposable key, funds its regtest address, checks that changing the signed amount invalidates the transaction and mines the original payment. This signing fixture is excluded from the Android libraries. The optional read-only mainnet test needs a public HTTPS connection. It creates a new empty wallet, checks headers and filters, reopens the stored wallet and tests payment rejection. It never submits a mainnet transaction. From the repository root run the following.

```powershell
$env:QBQ_MAINNET_READ = '1'
cargo test --locked --manifest-path .\integrations\android\engine\Cargo.toml public_mainnet_read_only -- --ignored --nocapture
```

### Android device test

Use only an empty, disposable emulator. The instrumented test creates a wallet, completes the backup challenge, generates an invoice, opens screens and checks locking and unlocking. It refuses to overwrite an existing wallet. Start with a fresh emulator for a repeat run. From `integrations/android` run the following after building the native libraries.

```powershell
.\gradlew.bat :app:connectedDebugAndroidTest
```

Pass `-Pandroid.testInstrumentationRunnerArguments.mainnet=true` for the equivalent test with an empty wallet on the public network. Run it separately on another blank emulator. Local tests cover the mainnet signature domain and isolated devnet submission. They do not move actual funds. Physical biometric enrollment, camera focus and ARM hardware performance still need device testing.
