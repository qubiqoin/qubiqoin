package org.qubiqoin.mobile

import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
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
    /** Capture only the empty, disposable wallet created by this test. */
    private fun sample(file:String) {
        compose.waitForIdle()
        compose.runOnIdle {
            check(a.ready && a.wallet.optString("total")=="0.00000000" && a.phrase.isBlank() && a.page in setOf("Wallet","Pay","More","Q-Pay","Network","Q-Split"))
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
        compose.onNodeWithText("Incoming").assertExists()
        compose.onNodeWithText("Bitcoin",substring=true).assertDoesNotExist()
        sample("home")
        val wasDark=a.dark
        compose.onNodeWithContentDescription(if(wasDark)"Switch to light theme" else "Switch to dark theme").performClick()
        compose.waitUntil(5000){a.dark!=wasDark}
        compose.onNodeWithContentDescription(if(!wasDark)"Switch to light theme" else "Switch to dark theme").performClick()
        compose.waitUntil(5000){a.dark==wasDark}
        open("Q-Split")
        compose.onNodeWithText("Paste a batch").assertExists()
        compose.onNodeWithText("Q-Express").assertExists()
        sample("batch")
        if(useMainnet){
            open("Network")
            compose.waitUntil(32000){compose.onAllNodesWithText("LIVE").fetchSemanticsNodes().isNotEmpty()}
            sample("network")
        }
        open("Pay")
        sample("payments")
        open("More")
        compose.onNodeWithText("Bitcoin",substring=true).assertDoesNotExist()
        compose.onNodeWithText("Exchange",substring=true).assertDoesNotExist()
        sample("more")
        open("Q-Pay")
        compose.onAllNodes(hasSetTextAction())[0].performTextInput("0.01000001")
        compose.onAllNodes(hasSetTextAction())[1].performTextInput("Private devnet test")
        compose.onNodeWithText("Create request").performScrollTo().performClick()
        waitFor{a.wallet.has("invoiceAddress") || a.notice.isNotEmpty()}
        check(a.wallet.has("invoiceAddress"))
        sample("invoice")
        val uri=a.prefs.getString("invoices."+a.network,"")!!.lines().first()
        assertEquals(first,a.wallet.getString("address"))
        assertNotEquals(first,Invoice.parse(uri,a.network).address)
        compose.runOnIdle { a.scanned=uri; a.open("Send") }
        compose.onNodeWithText("0.01000001 QBQ").assertExists()
        compose.onNodeWithText("Q-Express").assertExists()
        for(page in listOf("Wallet","More","Q-ID","Receive","Settings","Q-Verify","Q-Split","History","Network")){
            open(page)
            check(a.ready)
        }
        val scenario=compose.activityRule.scenario
        scenario.moveToState(androidx.lifecycle.Lifecycle.State.CREATED)
        scenario.moveToState(androidx.lifecycle.Lifecycle.State.RESUMED)
        waitFor{!a.ready}
        check(!a.wallet.optBoolean("unlocked"))
        compose.runOnIdle{a.engine("unlock",json("password" to pass))}
        waitFor{a.ready}
        assertEquals(first,a.wallet.getString("address"))
        if(useMainnet)check(a.lastSync>0L && a.wallet.getLong("height")>0)
        compose.runOnIdle{a.lock()}
    }
}
