package org.qubiqoin.mobile

import android.content.ContextWrapper
import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.test.platform.app.InstrumentationRegistry
import org.json.JSONArray
import org.junit.Assume.assumeTrue
import org.junit.BeforeClass
import org.junit.Rule
import org.junit.Test
import java.nio.file.Files
import java.util.UUID

/**
 * Opt-in only. The host fixture starts a peerless devnet, mines to the
 * disposable sender and supplies a fingerprint at the three named prompts.
 * Never run against an existing wallet. Never emit credentials or phrases.
 */
class BiometricPaymentDeviceTest {
    companion object {
        private val args get() = InstrumentationRegistry.getArguments()

        @BeforeClass @JvmStatic fun requireDisposableDevice() {
            assumeTrue(args.getString("qbqRun")?.matches(Regex("[a-f0-9]{32}")) == true)
            val context = InstrumentationRegistry.getInstrumentation().targetContext
            check(context.packageName == "org.qubiqoin.mobile.dev")
            check(Build.HARDWARE in setOf("ranchu", "goldfish")) { "Use a disposable emulator." }
            check(!context.noBackupFilesDir.resolve("mobile.wallet").exists()) {
                "This debug app already has a wallet. Use an empty disposable emulator."
            }
            check(!context.getSharedPreferences("device", 0).contains("wrapped")) {
                "This debug app has an existing biometric credential."
            }
        }
    }

    @get:Rule val compose = createAndroidComposeRule<MainActivity>()
    private lateinit var host: MainActivity

    private fun signal(step: String) {
        val data = Bundle().apply { putString("qbqStep", args.getString("qbqRun") + ":" + step) }
        InstrumentationRegistry.getInstrumentation().sendStatus(2, data)
    }

    private fun await(stage: String, seconds: Int = 90, ready: () -> Boolean) {
        val deadline = SystemClock.elapsedRealtime() + seconds * 1000L
        while (SystemClock.elapsedRealtime() < deadline) {
            if (compose.runOnUiThread(ready)) return
            compose.mainClock.advanceTimeBy(100)
            SystemClock.sleep(100)
        }
        error("Timed out waiting for $stage")
    }

    private fun prompt(step: String) {
        await("$step prompt", 30) { host.bio.prompting }
        signal(step)
        await("$step authentication", 35) { !host.bio.prompting && host.busy.isBlank() }
    }

    private fun review(address: String): String {
        compose.runOnUiThread {
            host.open("Send")
            host.sourceAddress=host.receiving()
            val rows = JSONArray().put(json("address" to address, "amount" to "0.0004"))
            host.engine("review", json("recipients" to rows, "feeTier" to "economy","sourceAddress" to host.sourceAddress))
        }
        await("payment review") { host.page == "Review" && host.review != null }
        val r = compose.runOnUiThread { checkNotNull(host.review) }
        check(r.getString("network") == "devnet")
        check(r.getString("sourceAddress")==host.sourceAddress)
        check(r.getJSONArray("sourceAddresses").length()==1)
        check(r.getJSONArray("sourceAddresses").getString(0)==host.sourceAddress)
        check(r.getString("feeTier") == "economy" && r.getLong("feeRate") == 1L)
        check(r.getJSONArray("recipients").getJSONObject(0).getString("address") == address)
        check(r.getString("sent") == "0.00040000")
        // One mature mining reward pays the recipient and returns change.
        // Economy rounds 37,244 signed bytes up to 38 qubits.
        check(r.getLong("bytes") == 37_244L)
        check(qubits(r.getString("fee")) == 38L)
        check(qubits(r.getString("debit")) == 40_038L)
        compose.onNodeWithText("Approve with biometrics").performScrollTo().performClick()
        return r.getString("reviewId")
    }

    @Test fun fingerprintApprovesOnePayment() {
        val port = requireNotNull(args.getString("qbqPort")).toInt()
        require(port in 1024..65535)
        val endpoint = "http://127.0.0.1:$port"
        host = compose.activity
        await("initial screen") { host.busy.isBlank() && host.wallet.has("exists") && !host.showIntro }
        check(compose.runOnUiThread { !host.wallet.getBoolean("exists") && !host.linked })
        val receiverDir = Files.createTempDirectory(host.cacheDir.toPath(), "qbq-payee-").toFile()
        val receiver = object : ContextWrapper(host) {
            override fun getNoBackupFilesDir() = receiverDir
        }
        fun auth(password: String) = json("password" to password, "network" to "devnet")
        val payeePassword = UUID.randomUUID().toString() + "!Qa9"
        val password = UUID.randomUUID().toString() + "!Qa7"
        val node = json("node" to endpoint)
        try {
            NativeWallet.call(receiver, "create", auth(payeePassword))
            val destination = NativeWallet.call(receiver, "confirmBackup").getString("address")
            NativeWallet.lock()
            check(destination.startsWith("dqbq1"))
            compose.runOnUiThread {
                host.node = ""
                host.engine("create", auth(password))
            }
            await("disposable wallet") { host.busy.isBlank() && host.phrase.isNotEmpty() }
            compose.runOnUiThread { host.engine("confirmBackup") }
            await("disposable backup") { host.ready && host.phrase.isEmpty() && host.busy.isBlank() }
            val sender = compose.runOnUiThread { host.wallet.getString("address") }
            check(sender.startsWith("dqbq1") && sender != destination)
            signal("FUND:$sender")
            compose.runOnUiThread {
                host.saveEndpoint(endpoint)
            }
            await("devnet funding", 180) {
                host.network == "devnet" && host.busy.isBlank() && !host.polling &&
                    host.wallet.optString("available").toBigDecimalOrNull()?.signum() == 1
            }
            compose.runOnUiThread {
                host.open("Settings")
                host.enroll(password)
            }
            prompt("ENROLL")
            check(compose.runOnUiThread { host.linked && host.payBiometric && host.bio.payments() })
            val primary=compose.runOnUiThread{host.profile}
            compose.runOnUiThread{
                host.open("Wallets")
                host.setKeepWallets(true)
                host.addWallet("Spare")
            }
            await("separate biometric scope"){host.busy.isBlank() && host.walletName=="Spare"}
            check(compose.runOnUiThread{!host.linked && !host.payBiometric && !host.bio.enabled() && host.node.isEmpty()})
            compose.runOnUiThread{host.open("Wallets");host.switchWallet(primary)}
            await("resume primary"){host.ready && host.profile==primary && host.busy.isBlank() && host.linked && host.node==endpoint}
            compose.runOnUiThread { host.lock() }
            await("locked wallet") { !host.ready && host.busy.isBlank() }
            compose.onNodeWithText("Unlock with biometrics").performScrollTo().performClick()
            prompt("UNLOCK")
            await("biometric unlock") { host.ready && host.lastSync > 0 && !host.polling }
            check(compose.runOnUiThread { host.wallet.getString("address") == sender })

            val cancelled = review(destination)
            await("first payment prompt", 20) { host.bio.prompting }
            SystemClock.sleep(500)
            // Leaving the review must cancel the running CryptoObject.
            compose.runOnUiThread { host.open("Pay") }
            await("cancelled review") { !host.bio.prompting && host.review == null && host.busy.isBlank() }
            SystemClock.sleep(700)
            check(compose.runOnUiThread {
                host.wallet.optJSONArray("history").objects().none { it.optString("status") == "pending" }
            })
            signal("CANCELLED")
            val before = compose.runOnUiThread { host.wallet.getString("available").toBigDecimal() }
            val approved = review(destination)
            val debit = compose.runOnUiThread { checkNotNull(host.review).getString("debit").toBigDecimal() }
            check(approved != cancelled)
            prompt("PAYMENT")
            await("signed submission") {
                host.ready && host.page == "History" && host.review == null && !host.polling &&
                    host.wallet.optJSONArray("history").objects().any { it.optString("status") == "pending" }
            }
            await("immediately spendable change") {
                host.wallet.getString("available").toBigDecimal()==before-debit &&
                    host.wallet.getString("spendableChange").toBigDecimal().signum()==1
            }
            compose.onAllNodesWithText("Copy ID")[0].performScrollTo().assertExists()
            compose.onNodeWithText("Explorer").assertDoesNotExist()
            val id = compose.runOnUiThread {
                host.wallet.getJSONArray("history").objects()
                    .single { it.getString("status") == "pending" }.getString("txid")
            }
            check(id.matches(Regex("[a-f0-9]{64}")))
            compose.runOnUiThread { host.lock() }
            await("sender lock") { !host.ready && host.busy.isBlank() }
            NativeWallet.call(receiver, "unlock", auth(payeePassword))
            val pending = NativeWallet.call(receiver, "watch", node)
            check(pending.incoming().single().getString("txid") == id)
            check(pending.getString("incomingTotal") == "0.00040000")
            check(pending.getString("available") == "0.00000000")
            signal("MINE:$id")
            val deadline = SystemClock.elapsedRealtime() + 90_000L
            while (true) {
                check(SystemClock.elapsedRealtime() < deadline) { "No confirmation on the private devnet" }
                SystemClock.sleep(1200)
                val received = NativeWallet.call(receiver, "sync", node)
                val tx = received.getJSONArray("history").objects().singleOrNull { it.getString("txid") == id }
                    ?: continue
                check(tx.getString("status") == "confirmed" && tx.getString("kind") == "received")
                check(tx.getJSONArray("outputs").getJSONObject(0).getString("address") == destination)
                check(received.getString("available") == "0.00040000" && received.incoming().isEmpty())
                break
            }
            signal("CONFIRMED")
        } finally {
            compose.runOnUiThread { host.bio.cancel() }
            NativeWallet.lock()
            // Only the test-owned payee directory is temporary. The disposable
            // sender remains in the debug installation for manual inspection.
            receiverDir.deleteRecursively()
        }
    }
}
