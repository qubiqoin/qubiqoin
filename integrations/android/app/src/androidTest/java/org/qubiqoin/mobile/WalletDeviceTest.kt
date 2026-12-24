package org.qubiqoin.mobile

import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import org.junit.*
import org.junit.Assert.*
import java.util.UUID

/** Only run on a disposable emulator without a wallet. Never remove existing wallet files. */
class WalletDeviceTest {
    @get:Rule val compose = createAndroidComposeRule<MainActivity>()
    private val a get()=compose.activity
    private val useMainnet get()=androidx.test.platform.app.InstrumentationRegistry.getArguments().getString("mainnet")=="true"
    private fun waitFor(pred:()->Boolean)=compose.waitUntil(if(useMainnet)300000 else 90000){compose.runOnUiThread { a.busy.isBlank() && pred() }}
    private fun open(page:String) {compose.runOnIdle{a.open(page)};compose.waitForIdle()}
    // Avoid tapping through the keyboard while the form is being resized.
    private fun finishEntry(){
        val ime=WindowInsetsCompat.Type.ime()
        compose.runOnIdle { WindowInsetsControllerCompat(a.window,a.window.decorView).hide(ime) }
        compose.waitUntil(5000){compose.runOnUiThread{
            ViewCompat.getRootWindowInsets(a.window.decorView)?.isVisible(ime)!=true
        }}
        compose.waitForIdle()
    }
    /** Capture only the empty, disposable wallet created by this test. */
    private fun sample(file:String) {
        compose.waitForIdle()
        compose.runOnIdle {
            check(a.ready && a.wallet.optString("total")=="0.00000000" && a.phrase.isBlank() && a.page in setOf("Wallet","Pay","More","Q-Pay","Network","Q-Split","Wallets","Addresses","Receive","Send"))
            val root=a.window.decorView
            val picture=android.graphics.Bitmap.createBitmap(root.width,root.height,android.graphics.Bitmap.Config.ARGB_8888)
            root.draw(android.graphics.Canvas(picture))
            a.openFileOutput(file+".png",0).use { out -> picture.compress(android.graphics.Bitmap.CompressFormat.PNG,100,out) }
            picture.recycle()
        }
    }
    @Test fun roundTrip(){
        waitFor{a.wallet.has("exists") && !a.showIntro}
        check(!a.wallet.optBoolean("exists")) { "Use an empty, temporary emulator." }
        assertFalse(a.acceptsEndpoint("http://node.example.org"))
        assertFalse(a.acceptsEndpoint("https://user:pass@node.example.org"))
        assertFalse(a.acceptsEndpoint("https://node.example.org?apiKey=example"))
        assertTrue(a.acceptsEndpoint("https://api.qubiqoin.com"))
        val pass=UUID.randomUUID().toString()+"!Mobile7"
        if(!useMainnet){
            compose.onNodeWithText("Settings").performScrollTo().performClick()
            compose.onNodeWithText("Devnet").assertExists()
            compose.onNode(isToggleable()).performClick()
            compose.onNodeWithText("Done").performClick()
        }
        compose.onNodeWithText("Create wallet").performScrollTo().performClick()
        compose.onNodeWithText("Devnet").assertDoesNotExist()
        compose.onNodeWithText("Mainnet").assertDoesNotExist()
        compose.onAllNodes(hasSetTextAction())[0].performTextInput(pass)
        compose.onAllNodes(hasSetTextAction())[1].performTextInput(pass)
        compose.onNodeWithText("Generate recovery phrase").performScrollTo().performClick()
        waitFor{a.phrase.isNotEmpty() || a.notice.isNotEmpty()}
        check(a.phrase.isNotEmpty()) {"Wallet creation failed"}
        val first=a.wallet.getString("address")
        compose.onNodeWithText("Check my backup").performScrollTo().performClick()
        compose.waitForIdle()
        val words=a.phrase.split(" ")
        for(i in 0..2){
            val input=compose.onAllNodes(hasSetTextAction())[i]
            val label=input.fetchSemanticsNode().config[androidx.compose.ui.semantics.SemanticsProperties.Text].first().text
            input.performTextInput(words[label.substringAfter("Word ").toInt()-1])
        }
        compose.onNodeWithText("Confirm backup").performScrollTo().performClick()
        waitFor{a.ready}
        check(a.phrase.isBlank())
        if(useMainnet){
            check(a.network=="mainnet" && a.node.isBlank())
            check(a.wallet.optLong("height",-1)>0 && a.lastSync>0L){"Mainnet did not sync. "+a.notice}
            check(a.wallet.getLong("verifiedTip")==a.wallet.getLong("height"))
            check(a.wallet.getString("lightNode").trimEnd('/')=="https://api.qubiqoin.com")
            println("Verified mainnet height "+a.wallet.getLong("height"))
        }
        if(useMainnet)waitFor{a.watchOk}
        compose.onNodeWithText("Incoming").assertDoesNotExist()
        compose.onNodeWithText("Last confirmed payment",substring=true).assertDoesNotExist()
        compose.onNodeWithText("Bitcoin",substring=true).assertDoesNotExist()
        sample("home")
        val wasDark=a.dark
        compose.onNodeWithContentDescription(if(wasDark)"Switch to light theme" else "Switch to dark theme").performClick()
        compose.waitUntil(5000){a.dark!=wasDark}
        sample("home-alt")
        compose.onNodeWithContentDescription(if(!wasDark)"Switch to light theme" else "Switch to dark theme").performClick()
        compose.waitUntil(5000){a.dark==wasDark}
        open("Q-Split")
        compose.onNodeWithText("Paste a batch").assertExists()
        compose.onNodeWithText("Economy").assertExists()
        compose.onNodeWithText("Standard").assertExists()
        compose.onNodeWithText("Compatible").assertExists()
        sample("batch")
        compose.onNodeWithText("Review payment").performScrollTo()
        compose.onNodeWithText("Economy").assertIsDisplayed()
        compose.onNodeWithText("Standard").assertIsDisplayed()
        compose.onNodeWithText("Compatible").assertIsDisplayed()
        sample("fees")
        // The globe always displays public Mainnet observations, even with a disposable devnet wallet.
        val publicGlobe=androidx.test.platform.app.InstrumentationRegistry.getArguments().getString("publicGlobe")=="true"
        if(useMainnet || publicGlobe){
            open("Network")
            compose.waitUntil(32000){compose.onAllNodesWithText("LIVE").fetchSemanticsNodes().isNotEmpty()}
            sample("network")
        }
        open("Pay")
        sample("payments")
        open("More")
        compose.onNodeWithText("Bitcoin",substring=true).assertDoesNotExist()
        compose.onNodeWithText("Exchange",substring=true).assertDoesNotExist()
        compose.onNodeWithText("Talks").assertDoesNotExist()
        compose.onNodeWithText("Notifications").assertExists()
        compose.onNodeWithText("News").assertExists()
        sample("more")
        open("Q-Pay")
        compose.onAllNodes(hasSetTextAction())[0].performTextInput("0.01000001")
        compose.onAllNodes(hasSetTextAction())[1].performTextInput("Sample invoice")
        compose.onNodeWithText("Create request").performScrollTo().performClick()
        waitFor{a.wallet.has("invoiceAddress") || a.notice.isNotEmpty()}
        check(a.wallet.has("invoiceAddress"))
        sample("invoice")
        val uri=a.prefs.getString("invoices."+a.network,"")!!.lines().first()
        assertEquals(first,a.wallet.getString("address"))
        assertNotEquals(first,Invoice.parse(uri,a.network).address)
        compose.runOnIdle { a.scanned=uri; a.open("Send") }
        compose.onNodeWithText("0.01000001 QBQ").assertExists()
        compose.onNodeWithText("Economy").assertExists()
        compose.onNodeWithText("Standard").assertExists()
        compose.onNodeWithText("Compatible").assertExists()
        for(page in listOf("Wallet","More","Q-ID","Receive","Settings","Q-Verify","Q-Split","History","Network")){
            open(page)
            check(a.ready)
        }
        val primary=a.profile
        open("Addresses")
        compose.onNodeWithText("New address").performScrollTo().performClick()
        waitFor { a.receiving().isNotBlank() && a.receiving()!=first }
        val next=compose.runOnUiThread {a.receiving()}
        compose.onAllNodes(hasSetTextAction()).onLast().performTextInput("Savings")
        finishEntry()
        compose.onNodeWithText("Save label").performScrollTo().performClick()
        waitFor { a.addressLabel(next)=="Savings" }
        compose.runOnIdle { a.notice="";a.saveLabel(first,"Daily spending");a.useReceiving(first);a.notice="" }
        open("Wallet")
        open("Addresses")
        compose.onNodeWithText("Savings").assertExists()
        sample("addresses")
        compose.onNodeWithText("Savings").performScrollTo().performClick()
        sample("label")
        compose.onNodeWithText("Use for receiving").performScrollTo().performClick()
        waitFor { a.page=="Receive" && a.receiving()==next }
        sample("receive")
        open("Send")
        compose.onNodeWithText("Choose address").performScrollTo().performClick()
        compose.onNodeWithText("Auto").performScrollTo()
        sample("source")

        open("Wallet")
        compose.onNodeWithText("Switch  ›").performScrollTo().performClick()
        compose.onNodeWithText("Keep wallets unlocked").assertExists()
        compose.onNode(isToggleable()).performScrollTo().performClick()
        compose.onNode(isToggleable()).assertIsOn()
        compose.onNode(hasSetTextAction()).performScrollTo()
        compose.onNode(hasSetTextAction()).performTextInput("Travel")
        finishEntry()
        compose.onNodeWithText("Add wallet").performScrollTo().performClick()
        waitFor { a.walletName=="Travel" && !a.ready && !a.wallet.optBoolean("exists") }
        val second=a.profile
        val pass2=UUID.randomUUID().toString()+"!Second1"
        check(!a.linked && a.prefs.getString("invoices."+a.network,"").isNullOrBlank())
        compose.runOnIdle { a.engine("create",json("password" to pass2,"network" to if(useMainnet)"mainnet" else "devnet")) }
        waitFor { a.phrase.isNotEmpty() }
        check(a.wallet.optString("address")!=first)
        compose.runOnIdle { a.engine("confirmBackup") }
        waitFor { a.ready && a.phrase.isEmpty() }
        check(a.addressLabel(first).isEmpty())
        check(a.receiving()!=next)
        check(a.unlockedIds.size==2)
        open("Wallets")
        compose.onNodeWithText("Main wallet").performScrollTo().performClick()
        waitFor { a.ready && a.profile.id==primary.id }
        check(a.receiving()==next && a.addressLabel(next)=="Savings" && a.sourceAddress.isEmpty())
        check(a.wallet.optString("address")==next)
        open("Wallets")
        sample("wallets")
        compose.runOnIdle {a.switchWallet(second)}
        waitFor {a.ready && a.profile.id==second.id}
        open("Wallets")
        compose.runOnIdle {a.switchWallet(primary)}
        waitFor {a.ready && a.profile.id==primary.id}
        open("Wallet")
        sample("home")
        val scenario=compose.activityRule.scenario
        scenario.moveToState(androidx.lifecycle.Lifecycle.State.CREATED)
        scenario.moveToState(androidx.lifecycle.Lifecycle.State.RESUMED)
        waitFor{!a.ready && a.wallet.has("exists") && a.unlockedIds.isEmpty() && !a.keepOpen}
        check(!a.wallet.optBoolean("unlocked"))
        compose.runOnIdle{a.engine("unlock",json("password" to pass))}
        waitFor{a.ready}
        assertEquals(next,a.wallet.getString("address"))
        check(a.addressLabel(first)=="Daily spending" && a.receiving()==next)
        if(useMainnet)check(a.lastSync>0L && a.wallet.getLong("height")>0)
        open("Wallets")
        compose.runOnIdle{a.switchWallet(second)}
        waitFor{a.profile.id==second.id && !a.ready && a.wallet.optBoolean("exists")}
        check(a.unlockedIds.isEmpty())
        compose.runOnIdle{a.engine("unlock",json("password" to pass))}
        waitFor{a.notice.isNotBlank()}
        check(!a.ready)
        compose.runOnIdle{a.engine("unlock",json("password" to pass2))}
        waitFor{a.ready}
        compose.runOnIdle{a.lock()}
    }
}
