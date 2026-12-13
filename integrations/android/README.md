# QUBIQOIN Mobile 1.2.2 for Android

This standalone QBQ light wallet signs on your phone. It opens on mainnet and requires no online account. The four tabs are **Wallet**, **Pay**, **Network** and **More**. The app has no Bitcoin, markets or chat. See [Android privacy](https://qubiqoin.org/privacy/#android) for permissions, network requests and storage.

The app runs on Android 9 or newer (API 28+) on `arm64-v8a` and `x86_64`. Kotlin and Jetpack Compose call the [native Rust engine](engine/src/lib.rs) through [NativeWallet.kt](app/src/main/java/org/qubiqoin/mobile/NativeWallet.kt). The software has no independent audit. Never use a real recovery phrase in an emulator or test harness.

## Payments and History

Choose **Standard** or **Q-Express** and check the exact fee and total. The wallet can reuse its own verified pending change up to the eight-transaction chain limit. If a parent is missing or a quote changes, check the payment before trying again. The recipient must still wait for confirmation. [Q-Express examples and limits](../../docs/q-express.md).

Paste up to 1,000 distinct recipients in **Q-Split**, one `address, amount` per line. Use at most 32 Q-ID names. Review each page before approving the single public transaction. Never paste a recovery phrase. In **History**, copy an ID or a mainnet link, or open the explorer in your browser. Copying uses the device clipboard. Opening the explorer sends the lookup to qubiqoin.com.

The theme control is in the top right. Open **Network** to view the globe and select a country. Counts reflect the reporting node’s observations.

## Verify the Android release

[Standalone Android 1.2.2 APK](https://github.com/qubiqoin/qubiqoin/releases/download/v1.2.2/QUBIQOIN-1.2.2-android.apk). The desktop update signature covers separate files. There is no Google Play listing for this release.

| Identifier | Expected value |
| --- | --- |
| Package | `org.qubiqoin.mobile` |
| APK SHA-256 | `fb97a00266834e43078d4147deea4cd895f424b3681cae2245bf523321e82b77` |
| Signing certificate SHA-256 | `0e86279ac55c8b7806df83460cddf1bbc52c9827d6c7888ffeaaa1cc1ce96029` |

Before installing, compare the complete APK digest and verify the signing certificate using the Android SDK build tools. This is the same signing identity as 1.2.0. Stop if either value is missing, incomplete or different. Keep an offline recovery backup before updating.

```powershell
Get-FileHash .\QUBIQOIN-1.2.2-android.apk -Algorithm SHA256
& "$env:ANDROID_HOME\build-tools\36.0.0\apksigner.bat" verify --print-certs .\QUBIQOIN-1.2.2-android.apk
```

## What works

| Feature | Behavior and limits |
| --- | --- |
| Local wallet | Create one wallet per installation or restore the original 24-token QUBIQOIN phrase. Recovery uses account 0 with no additional seed passphrase. Existing wallets keep their saved network. |
| QBQ | Generate addresses, receive QBQ, review activity and sign ordinary or multi-recipient Q-Split payments locally. Pending incoming transfers appear separately from spendable funds. |
| Q-Pay and Q-Verify | Generate a QR payment request with an amount, expiry and optional label. Check a saved request or transaction ID against confirmed outputs retained by this wallet. Scan a QR or paste a request. |
| Q-ID | Resolve a name against a verified chain, review the destination address and share an address card. PNG export needs Android 10 or newer. Registration and name transfers are outside this build. |
| Network and Q-Alert | The globe uses mainnet observer totals and approximate country locations, including DB-IP geography. Wallet and network notifications are driven by foreground activity. There is no always-on background monitor. |

## Connect on mainnet

1. Select **Create wallet**. Mainnet is automatic, with no network prompt. Write down all 24 recovery tokens offline and complete the backup check. If restoring, use the original network and exact tokens.
2. Keep the app open during the first sync. It checks proof of work from genesis and scans compact filters against the addresses on the phone. The first scan can take several minutes. It locks when you leave the app. Open it again to resume.
3. The automatic endpoint is `https://api.qubiqoin.com`. To choose a different node go to **More → Settings → Light connection**. The public node can observe your IP, requested data and submitted transactions. A single node can omit data or delay a response. Use a full node you control to check an important payment independently.
4. Check the verified block height. The wallet refreshes while open and unlocked. For a payment, inspect every address, amount, total and fee, including Q-ID resolution. Approve only after checking the review. If submission is uncertain, sync and check the transaction ID in History before retrying.

The client rejects wrong-network headers, stale mainnet tips, incomplete header downloads and changed Q-ID destinations during payment. The app checks a limited number of pending transactions and matches outputs locally. A node may omit a transfer, or the transaction can be dropped or replaced. Pending incoming QBQ does not increase the spendable balance. Check History for confirmations.

## Biometric security and sounds

In **More → Settings → Biometric security**, enable unlocking with a supported fingerprint or another strong biometric. New enrollments also enable **Approve payments**. You can turn this off or opt in separately for an earlier enrollment. After you review a payment, approval uses a fresh system prompt. Unlocking the app cannot authorize a later payment. Use the wallet password if a biometric check fails. Keep the password and recovery tokens even when biometrics are enabled.

The opening screen and optional welcome and lock sounds provide feedback. Check the visible transaction status to confirm a payment.

## Recover a Bitcoin address from Android 1.2.0

Removing the Bitcoin screen does not change your recovery phrase or move BTC. Keep your original 24 QUBIQOIN tokens offline. If you used a 1.2.0 Bitcoin receiving address, restore the same phrase in a [verified Windows mainnet wallet](../../docs/wallet-guide.md#bitcoin-on-mainnet). Open **Bitcoin → Add Bitcoin**. Compare the complete address with the previous one and stop if it differs. No transfer from the phone is needed. Never paste recovery words into a website, support message or generic Bitcoin tool.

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

1. Before creating a wallet, open **Settings** and choose **Devnet**. Return to **Create wallet**. Use a unique password of at least 16 characters. The engine also checks password strength.
2. Write down all 24 recovery tokens in order, including each hyphen and two-digit suffix. Complete the backup check. A restored wallet uses the QUBIQOIN phrase format, which differs from BIP-39.
3. In **Settings**, enter a full devnet node URL. The release app requires HTTPS for both networks. In the debug app only, use `http://10.0.2.2:42334` for an isolated devnet on the standard Android emulator host. Keep credentials out of node URLs.
4. Select **Save and sync**. The first sync derives the address look-ahead and checks headers from genesis, which can take time. Until the first scan finishes, assume the displayed history is incomplete.
5. Receive test coins and sync again. For a payment, inspect every destination, the amount, fee and total. Q-ID payments display the resolved address. Confirm with the wallet password. A submitted transaction remains pending until a later scan sees it in a block.

## Storage and transaction checks

The encrypted `mobile.wallet` lives under Android’s private `noBackupFilesDir`. Wallet files use Argon2id with 64 MiB, three passes and parallelism four, followed by XChaCha20-Poly1305. The app disables Android backup and requests secure display protection. Optional biometrics use an Android Keystore key to protect a wrapped copy of the wallet password. Each use requires a fresh biometric check.

The wallet locks when the activity stops. A lock invalidates outstanding reviews and prevents a stale operation from restoring its session. A payment already handed to a node can still confirm. Clearing app storage or removing the app erases its local wallet and settings. A recovery phrase restores derived keys but cannot recover local labels and unpaid requests.

The native client checks headers, proof of work, compact filters and matched block data. It keeps a verified header file locally. A single node can still withhold data or report a stale chain. Fee estimates are node claims. The app uses a remote light client even when the chosen endpoint is on the emulator host.

Payment reviews are single-use and expire after 120 seconds. Signing requires the same native plan, an unlocked wallet and fresh authorization. The engine rechecks invoice expiry and Q-ID targets, runs the signed transaction through consensus validation, then saves the pending transaction **before** submitting it. An explicit rejection releases the reserved inputs. If the response is lost, the wallet retains the reservation. Check the transaction ID and sync before considering another payment.

Each invoice gets a dedicated receiving address and leaves the ordinary receiving address unchanged. The default recovery gap is 20 consecutive unused addresses. Sync after receiving payments to extend the range. The UI stores recent public requests in local app preferences. The snapshot contains up to 250 recent transactions. The wallet core prunes outputs spent more than 288 blocks ago. A missing receipt in that window is inconclusive. Expiry limits wallet submission and cannot prevent a payment sent separately to the same address.

## Google Play preparation

The [listing, privacy worksheet and reviewer instructions](play/README.md) accompany the signed AAB. The direct APK is distributed separately. No Play submission or approval is implied.

## Tests

From `integrations/android`, run the Rust and Kotlin host checks without external accounts or a live network.

```powershell
cargo fmt --manifest-path .\engine\Cargo.toml --check
cargo clippy --manifest-path .\engine\Cargo.toml --locked --all-targets -- -D warnings
cargo test --manifest-path .\engine\Cargo.toml --locked
.\gradlew.bat :app:testDebugUnitTest
```

The default Rust tests use disposable directories and an in-memory chain. They cover encrypted creation and recovery, locking, backup gating, invoice address isolation and expiry, invalid recipients and uncertain submissions.

### Biometric payment on a disposable Windows-hosted emulator

Build the debug and test APKs with `gradlew.bat :app:assembleDebug :app:assembleDebugAndroidTest`. Start a clean Android emulator, enroll test fingerprint 1 and set `ANDROID_HOME` to the SDK. Use a separate test device because the harness creates two disposable wallets. From the repository root, run the following with the emulator serial and the directory containing the node and miner binaries.

```powershell
$env:QUBIQOIN_WALLET_TEST_BIN_DIR = (Resolve-Path 'target/release').Path
python -B integrations/android/tests/biometric_payment.py --serial emulator-5582 --finger-id 1 --install
```

The fixture uses a private devnet and refuses an existing debug wallet. It tests biometric enrollment and unlock, cancellation with no transfer, a fresh approval for one payment, the pending balance and the mined receipt. It does not erase the debug sender. Discard the emulator after testing.

### End-to-end native tests

The optional devnet test starts isolated local processes. From the repository root build the QBQ binaries and point the harness at their release directory.

```powershell
cargo build --locked --release -p qubiqoind -p qubiqoin-miner
$env:QUBIQOIN_BIN_DIR = (Resolve-Path .\target\release).Path
$engine = '.\integrations\android\engine\Cargo.toml'
cargo test --manifest-path $engine --locked loopback_devnet_review_sign_and_confirm -- --ignored
```

The harness starts a loopback-only devnet node without seeds and a CPU test miner. It checks synchronization, a two-recipient payment, failed password authentication, pending-state persistence, single-use review enforcement and confirmation against the mined outputs.

The optional read-only mainnet test needs a public HTTPS connection. It creates a new empty wallet, checks headers and filters, reopens the stored wallet and tests payment rejection. It never submits a mainnet transaction. From the repository root run the following.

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
